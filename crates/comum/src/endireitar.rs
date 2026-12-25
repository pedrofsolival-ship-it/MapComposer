//! Tira os vértices que a imagem não pede: um traço torcido onde um traço direito serve quase tão bem.
//!
//! O acerto fino desloca vértices e a conferência acrescenta-os, mas nenhum os retira. Um ziguezague de
//! poucos píxeis baixa o erro e nunca foi desenhado por ninguém: fica o traço mais simples. O mesmo com os
//! bicos entre duas curvas seguidas.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rayon::prelude::*;

use crate::conferir::Comparador;
use crate::geometria::*;
use crate::mapa::{escura, Mapa, Peca, Vista};
use crate::medida::erro_do_pixel;
use crate::omap::Tipo;
use crate::progresso::Conta;
use crate::refino::Fixo;
use crate::simbolos::Simbolo;
use crate::vetor::{cruzamento, uma_curva};

/// Área de erro, em mm², que se aceita por cada vértice a menos.
const POR_VERTICE: f64 = 0.005;
/// E por cada volta desnecessária de 60 graus, nas linhas e nos contornos das áreas.
const POR_TORCAO: [f64; 2] = [0.05, 0.012];
/// Um ziguezague não se afasta do traço direito mais do que esta parte da espessura dele. As ondas
/// maiores do que isso foram desenhadas de propósito.
const AMPLITUDE: f64 = 0.7;
/// O que um contorno se pode afastar, em mm, e o que se pode afastar onde a imagem não conta.
const DESVIO: [f64; 2] = [0.1, 0.04];
/// Área, em mm², que pode mudar para outro tom parecido quando um contorno se afasta mais do que isso: ao todo e por
/// cada vértice a menos.
const OUTRO_TOM: [f64; 2] = [0.06, 0.01];
/// Lados mais compridos do que isto, em mm, não fazem um ziguezague.
const LADO_CURTO: f64 = 0.9;
/// Parte do que se aceita por cada torção em cada passagem: primeiro o que quase não custa, para uma
/// curva ondulada passar a curva lisa e não a duas retas.
const FOLGAS: [f64; 4] = [0.0, 0.1, 0.4, 1.0];
/// Vértices que se tiram de uma só vez.
const MAIOR_JANELA: usize = 7;
/// Uma ponta de linha que vira mais do que isto, em graus, num troço mais curto do que a espessura dela é
/// um gancho: encheu um canto que faltava e nunca foi desenhado.
const GANCHO: f64 = 40.0;

/// Um vértice e o lado que começa nele.
#[derive(Clone, Copy, Debug)]
pub(crate) struct No {
    pub p: Ponto,
    pub marca: u8,
    pub curva: Option<[Ponto; 2]>,
}

pub(crate) fn abrir(anel: &[Vertice]) -> Vec<No> {
    vertices(anel).into_iter().map(|v| {
        let curva = anel[v].curvo().then(|| { let c = curva_em(anel, v); [c[1], c[2]] });
        No { p: anel[v].p(), marca: anel[v].marca & !CURVA, curva }
    }).collect()
}

pub(crate) fn fechar(nos: &[No]) -> Anel {
    nos.iter().flat_map(|n| {
        let inicio = Vertice::em(n.p, n.marca | if n.curva.is_some() { CURVA } else { 0 });
        std::iter::once(inicio).chain(n.curva.into_iter().flatten().map(|c| Vertice::em(c, 0)))
    }).collect()
}

/// Direções de saída e de chegada do lado entre dois nós.
pub(crate) fn direcoes(a: &No, b: &No) -> [Ponto; 2] {
    let corda = unitario(menos(b.p, a.p));
    let Some([c, d]) = a.curva else { return [corda; 2] };
    let seguro = |v: Ponto| if norma(v) > 0.1 { unitario(v) } else { corda };
    [seguro(menos(c, a.p)), seguro(menos(b.p, d))]
}

/// Comprimento de cada lado e soma das viragens que se desfazem umas às outras, em graus.
///
/// Um ressalto de fachada também vira para um lado e para o outro, mas em ângulo reto: não conta.
fn torcao(nos: &[No]) -> (f64, f64) {
    let (mut comprido, mut total, mut liquido) = (0.0, 0.0, 0.0);
    let mut chegada: Option<Ponto> = None;
    let mut retos = true;
    for w in nos.windows(2) {
        let [saida, fim] = direcoes(&w[0], &w[1]);
        let viragens = [chegada.map_or(0.0, |c| viragem(c, saida)), viragem(saida, fim)];
        for v in viragens {
            total += v.abs();
            liquido += v;
            retos &= v.abs() < 4.0 || (v.abs() - 90.0).abs() < 10.0;
        }
        chegada = Some(fim);
        comprido += norma(menos(w[1].p, w[0].p));
    }
    (comprido, if retos { 0.0 } else { total - f64::abs(liquido) })
}

fn com_no(a: &No, b: &No, mm: f64) -> bool {
    a.curva.is_some_and(|[c, d]| embaracada([a.p, c, d, b.p], mm))
}

impl Mapa {
    /// Uma passagem por todo o mapa. Devolve quantos vértices saíram e os objetos em que mexeu, para os refinar.
    pub fn endireitar(&mut self, fixo: &Fixo) -> (usize, HashSet<usize>) {
        self.um_a_um(false, fixo, endireitada)
    }

    /// Tira os bicos onde uma curva continua noutra. `natural` diz os códigos do que nunca os tem, como as curvas
    /// de nível. Devolve quantos saíram e os objetos em que mexeu.
    pub fn alisar(&mut self, fixo: &Fixo, natural: &(dyn Fn(&str) -> bool + Sync)) -> (usize, HashSet<usize>) {
        self.um_a_um(false, fixo, |vista, i| alisada(vista, i, natural))
    }

    /// Troca cada objeto pelo que a função devolver, já com os vizinhos trocados. Soma o que ela contar.
    pub(crate) fn um_a_um(&mut self, pontos: bool, fixo: &Fixo, trocar: impl Fn(&Vista, usize) -> Option<(Peca, usize)> + Sync) -> (usize, HashSet<usize>) {
        let todos: HashSet<usize> = (0..self.pecas.len()).filter(|&i| {
            self.pecas[i].as_ref().is_some_and(|p| (pontos || p.tipo != Tipo::Ponto) && !fixo(p) && self.janela(p.caixa).is_some())
        }).collect();
        let (mut tirados, mut mexidos) = (0, HashSet::new());
        let zonas = self.zonas(&todos, 0);
        let conta = Conta::nova(zonas.iter().map(Vec::len).sum());
        for lotes in zonas {
            let resultados: Vec<_> = lotes.par_iter().map(|lote| {
                let mut vista = self.vista();
                let mut n = 0;
                for &i in lote {
                    if let Some((peca, menos)) = trocar(&vista, i) {
                        vista.mudadas.insert(i, Some(Arc::new(peca)));
                        n += menos;
                    }
                }
                conta.mais_um();
                (vista.mudadas, n)
            }).collect();
            for (mudadas, n) in resultados {
                tirados += n;
                for (i, peca) in mudadas {
                    mexidos.insert(i);
                    self.trocar(i, peca.map(|p| (*p).clone()));
                }
            }
        }
        (tirados, mexidos)
    }
}

/// Viragem, em graus, a partir da qual há um bico; a mais aberta de um muro, que pode ser uma quina dele; e a
/// das linhas naturais.
const BICO: [f64; 3] = [4.0, 30.0, 130.0];
/// Área de erro, em mm², que se aceita para tirar um bico de uma linha natural.
const POR_BICO: f64 = 0.006;

/// O objeto sem bicos entre curvas e quantos tinha.
fn alisada(vista: &Vista, i: usize, natural: &(dyn Fn(&str) -> bool + Sync)) -> Option<(Peca, usize)> {
    let mapa = vista.mapa;
    let mut peca = (**vista.peca(i)?).clone();
    let natural = natural(&peca.codigo);
    let comparador = Comparador::novo(vista, Some(i), None);
    let mut contados = 0;
    for k in 0..peca.aneis.len() {
        let mut nos = abrir(&peca.aneis[k]);
        let volta = peca.tipo == Tipo::Linha && nos.len() > 2 && norma(menos(nos[0].p, nos[nos.len() - 1].p)) < 1e-6;
        for j in 0..nos.len() {
            if let Some((novos, nova)) = sem_bico(&comparador, &peca, k, &nos, j, volta, natural) {
                (nos, peca) = (novos, nova);
                contados += 1;
            }
        }
    }
    (contados > 0).then(|| (peca.com_aneis(&mapa.desenhador, peca.aneis.clone()), contados))
}

/// A mesma linha com as curvas de um e do outro lado do nó `j` na mesma direção. Numa linha com `volta`, o último
/// nó repete o primeiro.
fn sem_bico(c: &Comparador, peca: &Peca, k: usize, nos: &[No], j: usize, volta: bool, natural: bool) -> Option<(Vec<No>, Peca)> {
    let mapa = c.mapa();
    let (n, mm) = (nos.len(), mapa.mm);
    let (antes, depois) = match peca.tipo {
        Tipo::Area if n > 1 => ((j + n - 1) % n, (j + 1) % n),
        Tipo::Linha if j > 0 && j + 1 < n => (j - 1, j + 1),
        Tipo::Linha if volta && j == 0 => (n - 2, 1),
        _ => return None,
    };
    let (chega, sai) = (nos[antes].curva.map(|c| c[1]), nos[j].curva.map(|c| c[0]));
    if chega.is_none() && sai.is_none() || nos[j].marca & TRACO != 0 {
        return None;
    }
    let p = nos[j].p;
    let (u, v) = (direcoes(&nos[antes], &nos[j])[1], direcoes(&nos[j], &nos[depois])[0]);
    let bico = viragem(u, v).abs();
    if bico < BICO[0] || bico > BICO[if natural { 2 } else { 1 }] {
        return None;
    }
    // Uma reta manda na direção da curva que lhe pega.
    let direcoes = match (chega, sai) {
        (None, _) => vec![u],
        (_, None) => vec![v],
        _ => vec![unitario(soma(u, v)), u, v],
    };
    let toques: &[f64] = if chega.is_some() && sai.is_some() && !volta { &[0.0, 0.5, -0.5, 1.0, -1.0] } else { &[0.0] };
    let zona = mapa.janela(Caixa::de([antes, j, depois].into_iter().flat_map(|i| std::iter::once(nos[i].p).chain(nos[i].curva.into_iter().flatten())))
        .alargar(1.2 * mm + 3.0))?;
    let local = c.na_zona(zona);
    let limite = local.custo(peca).0 + if natural { POR_BICO * mm * mm } else { 0.0 };
    let mut melhor: Option<(f64, Vec<No>, Peca)> = None;
    for t in direcoes {
        for toque in toques {
            for escala in [1.0, 0.7, 1.4] {
                let mut novos = nos.to_vec();
                let p = soma(p, vezes([-t[1], t[0]], *toque));
                novos[j].p = p;
                if volta && j == 0 {
                    novos[n - 1].p = p;
                }
                if let (Some(q), Some(curva)) = (chega, novos[antes].curva.as_mut()) {
                    curva[1] = menos(p, vezes(t, escala * norma(menos(nos[j].p, q)).max(1.0)));
                }
                if let (Some(q), Some(curva)) = (sai, novos[j].curva.as_mut()) {
                    curva[0] = soma(p, vezes(t, escala * norma(menos(q, nos[j].p)).max(1.0)));
                }
                if com_no(&novos[antes], &novos[j], mm) || com_no(&novos[j], &novos[depois], mm) {
                    continue;
                }
                let mut aneis = peca.aneis.clone();
                aneis[k] = fechar(&novos);
                let nova = peca.com_aneis(&mapa.desenhador, aneis);
                let custo = local.custo(&nova).0;
                if custo <= melhor.as_ref().map_or(limite, |m| m.0) {
                    melhor = Some((custo, novos, nova));
                }
            }
        }
    }
    melhor.map(|m| (m.1, m.2))
}

/// O objeto com menos vértices e quantos perdeu.
fn endireitada(vista: &Vista, i: usize) -> Option<(Peca, usize)> {
    let mapa = vista.mapa;
    let mut peca = (**vista.peca(i)?).clone();
    let comparador = Comparador::novo(vista, Some(i), None);
    let area = peca.tipo == Tipo::Area;
    let (mut tirados, mut mudou) = (0, false);
    for k in 0..peca.aneis.len() {
        let mut nos = abrir(&peca.aneis[k]);
        if let Some(novos) = (!area && peca.simbolo.linha_simples()).then(|| a_meio_de_um_lado(&nos)).flatten() {
            let mut aneis = peca.aneis.clone();
            aneis[k] = fechar(&novos);
            (nos, peca, mudou) = (novos, peca.com_aneis(&mapa.desenhador, aneis), true);
        }
        let desatados;
        (nos, peca, desatados) = desatada(&comparador, peca, k, nos);
        tirados += desatados;
        for (volta, parte) in FOLGAS.into_iter().enumerate() {
            let antes = nos.len();
            if area && volta > 0 {
                nos.rotate_left(antes / 2); // para tratar também do sítio onde o contorno fecha
            }
            let minimo = if area { 3 } else { 2 };
            let mut a = 0;
            while a + 2 < nos.len() && nos.len() > minimo {
                match simplificar(&comparador, &peca, k, &nos, a, minimo, parte) {
                    Some((novos, nova)) => {
                        (nos, peca) = (novos, nova);
                        a = a.saturating_sub(1);
                    }
                    None => a += 1,
                }
            }
            tirados += antes - nos.len();
        }
        // Com menos vértices, veem-se ganchos que estavam enrolados.
        let desatados;
        (_, peca, desatados) = desatada(&comparador, peca, k, nos);
        tirados += desatados;
    }
    let nova = (mudou || tirados > 0).then(|| peca.com_aneis(&mapa.desenhador, peca.aneis.clone()))?;
    Some((nova, tirados))
}

/// Uma linha que acaba onde começa, se isso for numa quina, passa a começar a meio do maior lado direito: nas pontas não
/// há união, e a quina ficava com um dente.
fn a_meio_de_um_lado(nos: &[No]) -> Option<Vec<No>> {
    let n = nos.len() - 1;
    if n < 3 || norma(menos(nos[0].p, nos[n].p)) > 1e-3 || viragem(direcoes(&nos[n - 1], &nos[n])[1], direcoes(&nos[0], &nos[1])[0]).abs() < 15.0 {
        return None;
    }
    let lado = |j: usize| norma(menos(nos[j + 1].p, nos[j].p));
    let maior = (0..n).filter(|&j| nos[j].curva.is_none()).max_by(|&a, &b| lado(a).total_cmp(&lado(b)))?;
    let meio = No { p: vezes(soma(nos[maior].p, nos[maior + 1].p), 0.5), marca: 0, curva: None };
    Some([&[meio], &nos[maior + 1..n], &nos[..=maior], &[meio]].concat())
}

/// Área que se aceita, em píxeis, para desfazer uma torção completa.
fn por_torcao(peca: &Peca, mm: f64) -> f64 {
    POR_TORCAO[usize::from(peca.tipo == Tipo::Area)] * mm * mm
}

/// O objeto sem ganchos nas pontas e com retas no lugar das curvas embaraçadas. Devolve também quantos eram.
fn desatada(c: &Comparador, mut peca: Peca, k: usize, mut nos: Vec<No>) -> (Vec<No>, Peca, usize) {
    let mapa = c.mapa();
    let aceita = por_torcao(&peca, mapa.mm);
    let mut contados = 0;
    let trocar = |peca: &Peca, novos: &[No]| {
        let mut aneis = peca.aneis.clone();
        aneis[k] = fechar(novos);
        let nova = peca.com_aneis(&mapa.desenhador, aneis);
        (c.custo(&nova).0, nova)
    };
    let area = peca.tipo == Tipo::Area;
    for a in 0..nos.len() - usize::from(!area) {
        if !com_no(&nos[a], &nos[(a + 1) % nos.len()], mapa.mm) {
            continue;
        }
        let mut novos = nos.clone();
        novos[a].curva = None;
        let (custo, nova) = trocar(&peca, &novos);
        if custo - c.custo(&peca).0 <= aceita {
            (nos, peca) = (novos, nova);
            contados += 1;
        }
    }
    if area || volta_ao_inicio(&peca.aneis[k]) {
        return (nos, peca, contados);
    }
    // Os redemoinhos: a linha dá uma volta curta e regressa ao mesmo sítio. Troca-se cada um por um lado direito.
    loop {
        let (mut p, mut lado) = (Vec::new(), Vec::new());
        for (i, w) in nos.windows(2).enumerate() {
            let pontos = achatar(&fechar(&[w[0], No { curva: None, ..w[1] }]));
            lado.extend(std::iter::repeat_n(i, pontos.len() - 1));
            p.extend_from_slice(&pontos[..pontos.len() - 1]);
        }
        p.push(nos[nos.len() - 1].p);
        lado.push(nos.len() - 1);
        let ficam = sem_lacos(&p, mapa.mm);
        let desfeita = ficam.windows(2).filter(|w| w[1] > w[0] + 1).find_map(|w| {
            let meio = No { p: p[w[0]], marca: 0, curva: None };
            // Os nós até ao laço, o sítio dele se não for um nó, e os nós a partir do fim dele.
            let mut antes = nos[..=lado[w[0]]].to_vec();
            if let Some(n) = antes.last_mut().filter(|n| norma(menos(n.p, meio.p)) > 1e-6) {
                n.curva = None;
                antes.push(meio);
            } else if let Some(n) = antes.last_mut() {
                n.curva = None;
            }
            let depois = lado[w[1]] + usize::from(norma(menos(nos[lado[w[1]]].p, p[w[1]])) > 1e-6);
            let novos = [&antes[..], &nos[depois..]].concat();
            let (custo, nova) = (novos.len() > 1 && novos.len() < nos.len()).then(|| trocar(&peca, &novos))?;
            (custo - c.custo(&peca).0 <= aceita).then_some((novos, nova))
        });
        let Some((novos, nova)) = desfeita else { break };
        contados += nos.len() - novos.len();
        (nos, peca) = (novos, nova);
    }
    for do_fim in [false, true] {
        let virada = |nos: &[No]| if do_fim { invertida(nos) } else { nos.to_vec() };
        let atual = c.custo(&peca).0;
        let peso = |m: &(f64, Vec<No>, Peca)| m.0 + 0.5 * aceita * m.1.len() as f64;
        let melhor = sem_gancho(&peca, &virada(&nos), mapa.mm).into_iter().map(|novos| {
            let novos = virada(&novos);
            let (custo, nova) = trocar(&peca, &novos);
            (custo, novos, nova)
        }).filter(|m| m.0 - atual <= aceita).min_by(|x, y| peso(x).total_cmp(&peso(y)));
        if let Some((_, novos, nova)) = melhor {
            contados += nos.len() - novos.len();
            (nos, peca) = (novos, nova);
        }
    }
    (nos, peca, contados)
}

/// A mesma linha, do fim para o princípio.
pub(crate) fn invertida(nos: &[No]) -> Vec<No> {
    (0..nos.len()).rev().map(|i| No { curva: i.checked_sub(1).and_then(|a| nos[a].curva).map(|[c, d]| [d, c]), ..nos[i] }).collect()
}

/// As linhas possíveis sem o gancho do princípio, se ele existir: mais curtas, iguais ou mais compridas.
fn sem_gancho(peca: &Peca, nos: &[No], mm: f64) -> Vec<Vec<No>> {
    let Simbolo::Linha(l) = &*peca.simbolo else { return Vec::new() };
    let espessura = l.largura / 1000.0 * mm;
    let (mut comprido, mut saida) = (0.0, Vec::new());
    for j in 1..nos.len().saturating_sub(1) {
        comprido += norma(menos(nos[j].p, nos[j - 1].p));
        // Um gancho enrolado é mais comprido do que largo.
        if norma(menos(nos[j].p, nos[0].p)) > espessura || comprido > 3.0 * espessura {
            break;
        }
        let segue = direcoes(&nos[j], &nos[j + 1])[0];
        let vira = |v: Ponto| norma(v) > 0.01 && viragem(unitario(v), segue).abs() > GANCHO;
        if !vira(menos(nos[j].p, nos[0].p)) && !vira(menos(nos[j].p, nos[j - 1].p)) {
            continue;
        }
        for t in [-0.5, -0.25, 0.0, 0.25] {
            let mut novos = nos[j..].to_vec();
            novos[0].p = soma(novos[0].p, vezes(segue, t * espessura));
            novos[0].marca &= !TRACO;
            // Um ponto de traço no gancho impedia um risco na ponta: fica no sítio onde a linha passa a ser direita.
            if t < 0.0 && nos[1..=j].iter().any(|n| n.marca & TRACO != 0) && j > 1 {
                let marcado = No { marca: nos[j].marca | TRACO, ..nos[j] };
                saida.push([&[No { curva: None, ..novos[0] }, marcado], &nos[j + 1..]].concat());
            }
            saida.push(novos);
        }
    }
    saida
}

/// Tira os vértices a seguir a `a`, tantos quantos se puder.
fn simplificar(c: &Comparador, peca: &Peca, k: usize, nos: &[No], a: usize, minimo: usize, parte: f64) -> Option<(Vec<No>, Peca)> {
    let mapa = c.mapa();
    let mm = mapa.mm;
    let area = peca.tipo == Tipo::Area;
    let largura = match &*peca.simbolo {
        Simbolo::Linha(l) => l.largura / 1000.0,
        _ => 0.0,
    };
    let mut custos: HashMap<usize, f64> = HashMap::new();
    for n in (1..=MAIOR_JANELA).rev() {
        let b = a + n + 1;
        if b >= nos.len() || nos.len() - n < minimo {
            continue;
        }
        let contagem = nos[a + 1..b].iter().any(|v| v.marca & TRACO != 0);
        let (comprido, voltas) = torcao(&nos[a..=b]);
        let curtos = comprido < LADO_CURTO * mm * (n + 1) as f64;
        let torcido = curtos && voltas > 30.0;
        if (n > 1 || contagem) && !torcido {
            continue;
        }
        let caminho = achatar(&fechar(&[&nos[a..b], &[No { curva: None, ..nos[b] }]].concat()));
        let pontos = a_passo(&caminho);
        let contraste = if area { contraste(mapa, &pontos) } else { 1.0 };
        let aceita = contraste * mm * mm * (POR_VERTICE * n as f64 + if torcido { parte * POR_TORCAO[usize::from(area)] * (voltas / 60.0).min(4.0) } else { 0.0 });
        let (p, q) = (nos[a].p, nos[b].p);
        let (l, h) = (mapa.imagem.largura as i32, mapa.imagem.altura as i32);
        let cego = caminho.iter().map(|q| (q[0].round() as i32, q[1].round() as i32))
            .any(|(x, y)| x >= 0 && y >= 0 && x < l && y < h && !mapa.conta(x, y));
        let desvio = if cego { DESVIO[1] } else if torcido { DESVIO[0].max(AMPLITUDE * largura) } else { DESVIO[0] } * mm;
        // Uma reta, uma curva com as direções das pontas, outra que siga o que vem antes e depois e um
        // arco que passe a meio do caminho: as direções das pontas podem também estar torcidas.
        let corda = unitario(menos(q, p));
        let pontas = [direcoes(&nos[a], &nos[a + 1])[0], direcoes(&nos[b - 1], &nos[b])[1]];
        let vizinhas = [
            a.checked_sub(1).map_or(pontas[0], |x| direcoes(&nos[x], &nos[a])[1]),
            nos.get(b + 1).map_or(pontas[1], |x| direcoes(&nos[b], x)[0]),
        ];
        let meio = pontos[pontos.len() / 2];
        let arco = [menos(meio, p), menos(q, meio)].map(|v| if norma(v) > 0.1 { refletido(corda, unitario(v)) } else { corda });
        // Entre retas, uma curva é pouco provável: uma fachada não fica abaulada por uma fração de píxel.
        let por_curva = mm * mm * POR_VERTICE * if nos[a..b].iter().any(|v| v.curva.is_some()) { 0.2 } else { 1.5 };
        // O que fica entre os dois: uma reta, uma curva ou duas retas com uma quina.
        let mut formas = vec![(None, None)];
        for [u, v] in [pontas, vizinhas, arco] {
            if escalar(u, corda) > 0.3 && escalar(v, corda) > 0.3 {
                let (c, _) = uma_curva(&pontos, u, v);
                formas.push((Some([c[1], c[2]]), None));
            }
        }
        if n > 1 {
            let perto = Caixa::de(caminho.iter().copied()).alargar(desvio);
            for (u, v) in [(pontas[0], pontas[1]), (vizinhas[0], vizinhas[1]), (pontas[0], vizinhas[1]), (vizinhas[0], pontas[1])] {
                let quina = cruzamento((p, u), (q, v))
                    .filter(|&x| escalar(menos(x, p), u) > 1.0 && escalar(menos(q, x), v) > 1.0 && perto.toca(&Caixa::de([x])));
                formas.extend(quina.map(|x| (None, Some(x))));
            }
        }
        // Sem um ponto de traço, os riscos e os pontos mudam de lugar em toda a linha.
        let zona = if contagem { mapa.janela(peca.caixa.alargar(mm)) } else { mapa.janela(Caixa::de(nos[a..=b].iter().flat_map(|v| std::iter::once(v.p).chain(v.curva.into_iter().flatten()))).alargar(1.2 * mm + 3.0)) };
        let Some(zona) = zona else { continue }; // fora da imagem não há com que comparar
        let local = c.na_zona(zona);
        let atual = *custos.entry(n).or_insert_with(|| local.custo(peca).0);
        // O ponto de traço que sai pode passar para um dos vértices que ficam.
        let marcas: &[[u8; 3]] = if contagem { &[[0; 3], [TRACO, 0, 0], [0, TRACO, 0], [0, 0, TRACO]] } else { &[[0; 3]] };
        let melhor = formas.into_iter().flat_map(|f| marcas.iter().map(move |m| (f, m))).filter_map(|((curva, quina), marca)| {
            if curva.is_some_and(|[c, d]| embaracada([p, c, d, q], mm)) {
                return None;
            }
            if a == 0 && marca[0] != 0 || b + 1 == nos.len() && marca[2] != 0 || quina.is_none() && marca[1] != 0 {
                return None; // nas pontas já começa uma contagem
            }
            let meio = quina.map(|p| No { p, marca: marca[1], curva: None });
            let ficam = [Some(No { curva, marca: nos[a].marca | marca[0], ..nos[a] }), meio].into_iter().flatten();
            let depois = No { marca: nos[b].marca | marca[2], ..nos[b] };
            let novo = achatar(&fechar(&ficam.clone().chain([No { curva: None, ..depois }]).collect::<Vec<_>>()));
            let perto = caminho.iter().all(|&q| novo.windows(2).any(|w| distancia(q, w[0], w[1]) <= desvio));
            if cego && !perto {
                return None;
            }
            let novos: Vec<No> = nos[..a].iter().copied().chain(ficam).chain([depois]).chain(nos[b + 1..].iter().copied()).collect();
            let mut aneis = peca.aneis.clone();
            aneis[k] = fechar(&novos);
            let nova = peca.com_aneis(&mapa.desenhador, aneis);
            let mais = if curva.is_some() { por_curva } else if quina.is_some() { mm * mm * POR_VERTICE } else { 0.0 };
            let sobe = local.custo(&nova).0 - atual + mais;
            // Se o desenho ficar igual ou melhor, não importa quanto a linha se desviou. Entre duas áreas de cores
            // parecidas o erro mal se nota, mas a mudança vê-se.
            let serve = sobe <= if perto { aceita } else { 0.0 };
            let tons = || { let c = local.em_tons(); c.custo(&nova).0 - c.custo(peca).0 };
            (serve && (perto || !area || tons() < mm * mm * (OUTRO_TOM[0] + OUTRO_TOM[1] * n as f64))).then_some((sobe, novos, nova))
        }).min_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((_, novos, nova)) = melhor {
            return Some((novos, nova));
        }
    }
    None
}

/// Quanto pesa no erro um píxel do lado errado do caminho: pouco, entre duas cores parecidas. Um contorno que passa por
/// baixo de um muro separa as cores que se veem para lá dele, e não uma delas do preto; os pontos de uma trama também não contam.
fn contraste(mapa: &Mapa, pontos: &[Ponto]) -> f64 {
    let cor = |p: Ponto| {
        let (x, y) = (p[0].round() as i32, p[1].round() as i32);
        let dentro = x >= 0 && y >= 0 && x < mapa.imagem.largura as i32 && y < mapa.imagem.altura as i32;
        (dentro && mapa.conta(x, y)).then(|| mapa.alvo(x, y)).filter(|c| !escura(c))
    };
    let longe = (0.8 * mapa.mm / 2.5).ceil() as usize;
    let pesos: Vec<f64> = pontos.windows(2).filter_map(|w| {
        let d = unitario(menos(w[1], w[0]));
        let [a, b] = [2.5, -2.5].map(|l| (1..=longe).find_map(|k| cor(soma(w[0], vezes([-d[1], d[0]], l * k as f64)))));
        Some(erro_do_pixel(a?, b?) as f64)
    }).collect();
    pesos.iter().sum::<f64>() / pesos.len().max(1) as f64
}

/// O vetor do outro lado do eixo, que é unitário.
fn refletido(v: Ponto, eixo: Ponto) -> Ponto {
    menos(vezes(eixo, 2.0 * escalar(v, eixo)), v)
}

/// Os pontos do caminho, a cerca de um píxel uns dos outros.
pub(crate) fn a_passo(caminho: &[Ponto]) -> Vec<Ponto> {
    let mut saida = vec![caminho[0]];
    for w in caminho.windows(2) {
        let n = norma(menos(w[1], w[0])).ceil().max(1.0) as usize;
        saida.extend((1..=n).map(|k| soma(w[0], vezes(menos(w[1], w[0]), k as f64 / n as f64))));
    }
    saida
}

fn distancia(p: Ponto, a: Ponto, b: Ponto) -> f64 {
    let d = menos(b, a);
    let t = (escalar(menos(p, a), d) / escalar(d, d).max(1e-9)).clamp(0.0, 1.0);
    norma(menos(p, soma(a, vezes(d, t))))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::mapa::Imagem;
    use crate::omap::Objeto;
    use crate::simbolos::{Conjunto, SimboloLinha};

    fn nos(p: &[Ponto]) -> Vec<No> {
        p.iter().map(|&p| No { p, marca: 0, curva: None }).collect()
    }

    #[test]
    fn so_o_ziguezague_e_torcido() {
        assert!(torcao(&nos(&[[0.0, 0.0], [5.0, 3.0], [10.0, 0.0], [15.0, 3.0], [20.0, 0.0]])).1 > 120.0);
        // Um ressalto em ângulo reto e uma curva sempre para o mesmo lado.
        assert_eq!(torcao(&nos(&[[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [20.0, 4.0]])).1, 0.0);
        assert!(torcao(&nos(&[[0.0, 0.0], [10.0, 0.0], [18.0, 5.0], [22.0, 14.0]])).1 < 1e-9);
    }

    /// Uma faixa preta horizontal, com 8 píxeis, e uma linha com os vértices dados por cima dela.
    fn vertices_depois(p: &[Ponto], faixa: impl Fn(i32) -> i32) -> usize {
        let rgb = (0..120 * 60).map(|k| if (k / 120 - faixa(k % 120)).abs() < 4 { [0; 3] } else { [255; 3] }).collect();
        let linha = SimboloLinha { cor: Some(0), largura: 400.0, ..Default::default() };
        let conjunto = Conjunto {
            por_codigo: [("515".to_string(), Arc::new(Simbolo::Linha(linha)))].into(), cores: [(0, [0; 3])].into(), nomes_das_cores: HashMap::new()
        };
        let objeto = Objeto { codigo: "515".into(), tipo: Tipo::Linha, aneis: vec![p.iter().map(|&p| Vertice::em(p, 0)).collect()], angulo: 0.0 };
        let imagem = Imagem { largura: 120, altura: 60, rgb };
        let mut mapa = Mapa::novo(imagem, None, Arc::new(conjunto), &[objeto], 495.3).unwrap();
        mapa.endireitar(&|_| false);
        mapa.objetos()[0].aneis[0].len()
    }

    #[test]
    fn uma_linha_fechada_nao_comeca_numa_quina() {
        let quadro = nos(&[[0.0, 0.0], [30.0, 0.0], [30.0, 40.0], [0.0, 30.0], [0.0, 0.0]]);
        let novos = a_meio_de_um_lado(&quadro).unwrap();
        assert_eq!(novos.iter().map(|n| n.p).collect::<Vec<_>>(), [[30.0, 20.0], [30.0, 40.0], [0.0, 30.0], [0.0, 0.0], [30.0, 0.0], [30.0, 20.0]]);
        assert!(a_meio_de_um_lado(&novos).is_none());
        assert!(a_meio_de_um_lado(&quadro[..4]).is_none());
    }

    #[test]
    fn um_gancho_na_ponta_e_uma_curva_com_um_no_desaparecem() {
        let gancho = [[8.0, 33.0], [5.0, 30.0], [115.0, 30.0]];
        assert_eq!(vertices_depois(&gancho, |_| 30), 2);
        let enrolado = [[1.0, 34.5], [4.0, 33.0], [2.5, 29.5], [5.0, 30.5], [115.0, 30.5]];
        assert_eq!(vertices_depois(&enrolado, |_| 30), 2);
        let no = |c, d| No { p: [0.0, 0.0], marca: 0, curva: Some([c, d]) };
        let b = No { p: [4.0, 0.0], marca: 0, curva: None };
        assert!(com_no(&no([-4.0, 1.0], [2.0, 5.0]), &b, 19.5));
        assert!(!com_no(&no([1.5, 0.5], [3.0, 0.5]), &b, 19.5));
    }

    #[test]
    fn um_redemoinho_a_meio_da_linha_desaparece() {
        let com_laco = [[5.0, 30.5], [50.0, 30.5], [52.0, 33.5], [53.0, 34.0], [52.5, 33.0], [50.5, 30.3], [115.0, 30.5]];
        assert_eq!(vertices_depois(&com_laco, |_| 30), 2);
    }

    #[test]
    fn um_traco_torcido_fica_direito() {
        let torcido = [[5.0, 30.0], [20.0, 32.0], [30.0, 28.0], [40.0, 32.0], [50.0, 28.5], [60.0, 32.0], [115.0, 30.0]];
        assert_eq!(vertices_depois(&torcido, |_| 30), 2);
    }

    /// Um arco preto feito de duas curvas que se encontram num bico de 25 graus.
    #[test]
    fn duas_curvas_seguidas_ficam_sem_bico() {
        let raio = |x: f64, y: f64| (x - 60.0).hypot(y - 70.0);
        let rgb = (0..120 * 60).map(|k| if (raio((k % 120) as f64, (k / 120) as f64) - 50.0).abs() < 2.0 { [0; 3] } else { [255; 3] }).collect();
        let linha = SimboloLinha { cor: Some(0), largura: 210.0, ..Default::default() };
        let conjunto = Conjunto {
            por_codigo: [("101".to_string(), Arc::new(Simbolo::Linha(linha)))].into(), cores: [(0, [0; 3])].into(), nomes_das_cores: HashMap::new()
        };
        let em = |graus: f64, r: f64| [60.0 + r * graus.to_radians().cos(), 70.0 - r * graus.to_radians().sin()];
        let (a, b, d) = (em(150.0, 50.0), em(90.0, 50.0), em(30.0, 50.0));
        let anel = vec![
            Vertice::em(a, CURVA), Vertice::em(em(130.0, 52.5), 0), Vertice::em([46.0, 23.0], 0),
            Vertice::em(b, CURVA), Vertice::em([74.0, 23.0], 0), Vertice::em(em(50.0, 52.5), 0), Vertice::em(d, 0),
        ];
        let objeto = Objeto { codigo: "101".into(), tipo: Tipo::Linha, aneis: vec![anel], angulo: 0.0 };
        let mut mapa = Mapa::novo(Imagem { largura: 120, altura: 60, rgb }, None, Arc::new(conjunto), &[objeto], 495.3).unwrap();
        assert_eq!(mapa.alisar(&|_| false, &|_| true).0, 1);
        let nos = abrir(&mapa.objetos()[0].aneis[0]);
        assert!(viragem(direcoes(&nos[0], &nos[1])[1], direcoes(&nos[1], &nos[2])[0]).abs() < 1.0);
    }

    #[test]
    fn uma_quina_verdadeira_fica() {
        let quina = [[5.0, 20.0], [60.0, 20.0], [115.0, 45.0]];
        assert_eq!(vertices_depois(&quina, |x| if x < 60 { 20 } else { 20 + (x - 60) * 25 / 55 }), 3);
    }
}
