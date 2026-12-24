//! Tira os vértices que a imagem não pede: um traço torcido onde um traço direito serve quase tão bem.
//!
//! O acerto fino desloca vértices e a conferência acrescenta-os, mas nenhum os retira. Um ziguezague de
//! poucos píxeis baixa o erro e nunca foi desenhado por ninguém: fica o traço mais simples.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rayon::prelude::*;

use crate::conferir::Comparador;
use crate::geometria::*;
use crate::mapa::{Mapa, Peca, Vista};
use crate::medida::erro_do_pixel;
use crate::omap::Tipo;
use crate::refino::Fixo;
use crate::simbolos::Simbolo;
use crate::vetor::uma_curva;

/// Área de erro, em mm², que se aceita por cada vértice a menos.
const POR_VERTICE: f64 = 0.005;
/// E por cada volta desnecessária de 60 graus, nas linhas e nos contornos das áreas.
const POR_TORCAO: [f64; 2] = [0.05, 0.012];
/// Um ziguezague não se afasta do traço direito mais do que esta parte da espessura dele. As ondas
/// maiores do que isso foram desenhadas de propósito.
const AMPLITUDE: f64 = 0.7;
/// O que um contorno se pode afastar, em mm, e o que se pode afastar onde a imagem não conta.
const DESVIO: [f64; 2] = [0.1, 0.04];
/// Lados mais compridos do que isto, em mm, não fazem um ziguezague.
const LADO_CURTO: f64 = 0.9;
/// Parte do que se aceita por cada torção em cada passagem: primeiro o que quase não custa, para uma
/// curva ondulada passar a curva lisa e não a duas retas.
const FOLGAS: [f64; 4] = [0.0, 0.1, 0.4, 1.0];
/// Vértices que se tiram de uma só vez.
const MAIOR_JANELA: usize = 7;

/// Um vértice e o lado que começa nele.
#[derive(Clone, Copy, Debug)]
struct No {
    p: Ponto,
    marca: u8,
    curva: Option<[Ponto; 2]>,
}

fn abrir(anel: &[Vertice]) -> Vec<No> {
    vertices(anel).into_iter().map(|v| {
        let curva = anel[v].curvo().then(|| { let c = curva_em(anel, v); [c[1], c[2]] });
        No { p: anel[v].p(), marca: anel[v].marca & !CURVA, curva }
    }).collect()
}

fn fechar(nos: &[No]) -> Anel {
    nos.iter().flat_map(|n| {
        let inicio = Vertice::em(n.p, n.marca | if n.curva.is_some() { CURVA } else { 0 });
        std::iter::once(inicio).chain(n.curva.into_iter().flatten().map(|c| Vertice::em(c, 0)))
    }).collect()
}

/// Direções de saída e de chegada do lado entre dois nós.
fn direcoes(a: &No, b: &No) -> [Ponto; 2] {
    let corda = unitario(menos(b.p, a.p));
    let Some([c, d]) = a.curva else { return [corda; 2] };
    let seguro = |v: Ponto| if norma(v) > 0.1 { unitario(v) } else { corda };
    [seguro(menos(c, a.p)), seguro(menos(b.p, d))]
}

fn viragem(u: Ponto, v: Ponto) -> f64 {
    (u[0] * v[1] - u[1] * v[0]).atan2(escalar(u, v)).to_degrees()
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

impl Mapa {
    /// Uma passagem por todo o mapa. Devolve quantos vértices saíram e os objetos em que mexeu, para os refinar.
    pub fn endireitar(&mut self, fixo: &Fixo) -> (usize, HashSet<usize>) {
        let todos: HashSet<usize> = (0..self.pecas.len()).filter(|&i| {
            self.pecas[i].as_ref().is_some_and(|p| p.tipo != Tipo::Ponto && !fixo(p) && self.janela(p.caixa).is_some())
        }).collect();
        let (mut tirados, mut mexidos) = (0, HashSet::new());
        for lotes in self.zonas(&todos, 0) {
            let resultados: Vec<_> = lotes.par_iter().map(|lote| {
                let mut vista = self.vista();
                let mut n = 0;
                for &i in lote {
                    if let Some((peca, menos)) = endireitada(&vista, i) {
                        vista.mudadas.insert(i, Some(Arc::new(peca)));
                        n += menos;
                    }
                }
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

/// O objeto com menos vértices e quantos perdeu.
fn endireitada(vista: &Vista, i: usize) -> Option<(Peca, usize)> {
    let mapa = vista.mapa;
    let mut peca = (**vista.peca(i)?).clone();
    let comparador = Comparador::novo(vista, Some(i), None);
    let area = peca.tipo == Tipo::Area;
    let mut tirados = 0;
    for k in 0..peca.aneis.len() {
        let mut nos = abrir(&peca.aneis[k]);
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
    }
    let nova = (tirados > 0).then(|| peca.com_aneis(&mapa.desenhador, peca.aneis.clone()))?;
    Some((nova, tirados))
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
        if b >= nos.len() || nos.len() - n < minimo || nos[a + 1..b].iter().any(|v| v.marca & TRACO != 0) {
            continue;
        }
        let (comprido, voltas) = torcao(&nos[a..=b]);
        let curtos = comprido < LADO_CURTO * mm * (n + 1) as f64;
        let torcido = curtos && voltas > 30.0;
        if n > 1 && !torcido {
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
        let mut formas = vec![None];
        for [u, v] in [pontas, vizinhas, arco] {
            if escalar(u, corda) > 0.3 && escalar(v, corda) > 0.3 {
                let (c, _) = uma_curva(&pontos, u, v);
                formas.push(Some([c[1], c[2]]));
            }
        }
        let zona = mapa.janela(Caixa::de(nos[a..=b].iter().flat_map(|v| std::iter::once(v.p).chain(v.curva.into_iter().flatten()))).alargar(1.2 * mm + 3.0));
        let Some(zona) = zona else { continue }; // fora da imagem não há com que comparar
        let local = c.na_zona(zona);
        let atual = *custos.entry(n).or_insert_with(|| local.custo(peca).0);
        let melhor = formas.into_iter().filter_map(|curva| {
            let novo = achatar(&fechar(&[No { curva, ..nos[a] }, No { curva: None, ..nos[b] }]));
            let perto = caminho.iter().all(|&q| novo.windows(2).any(|w| distancia(q, w[0], w[1]) <= desvio));
            if cego && !perto {
                return None;
            }
            let mut novos = nos[..=a].to_vec();
            novos[a].curva = curva;
            novos.extend_from_slice(&nos[b..]);
            let mut aneis = peca.aneis.clone();
            aneis[k] = fechar(&novos);
            let nova = peca.com_aneis(&mapa.desenhador, aneis);
            let sobe = local.custo(&nova).0 - atual + if curva.is_some() { 0.2 * POR_VERTICE * mm * mm } else { 0.0 };
            // Se o desenho ficar igual ou melhor, não importa quanto a linha se desviou.
            (sobe <= if perto { aceita } else { 0.0 }).then_some((sobe, novos, nova))
        }).min_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((_, novos, nova)) = melhor {
            return Some((novos, nova));
        }
    }
    None
}

/// Quanto pesa no erro um píxel do lado errado do caminho: pouco, entre duas cores parecidas.
fn contraste(mapa: &Mapa, pontos: &[Ponto]) -> f64 {
    let cor = |p: Ponto| {
        let (x, y) = (p[0].round() as i32, p[1].round() as i32);
        (x >= 0 && y >= 0 && x < mapa.imagem.largura as i32 && y < mapa.imagem.altura as i32).then(|| mapa.alvo(x, y))
    };
    let pesos: Vec<f64> = pontos.windows(2).filter_map(|w| {
        let d = unitario(menos(w[1], w[0]));
        let lado = vezes([-d[1], d[0]], 2.5);
        Some(erro_do_pixel(cor(soma(w[0], lado))?, cor(menos(w[0], lado))?) as f64)
    }).collect();
    pesos.iter().sum::<f64>() / pesos.len().max(1) as f64
}

/// O vetor do outro lado do eixo, que é unitário.
fn refletido(v: Ponto, eixo: Ponto) -> Ponto {
    menos(vezes(eixo, 2.0 * escalar(v, eixo)), v)
}

/// Os pontos do caminho, a cerca de um píxel uns dos outros.
fn a_passo(caminho: &[Ponto]) -> Vec<Ponto> {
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
    fn um_traco_torcido_fica_direito() {
        let torcido = [[5.0, 30.0], [20.0, 32.0], [30.0, 28.0], [40.0, 32.0], [50.0, 28.5], [60.0, 32.0], [115.0, 30.0]];
        assert_eq!(vertices_depois(&torcido, |_| 30), 2);
    }

    #[test]
    fn uma_quina_verdadeira_fica() {
        let quina = [[5.0, 20.0], [60.0, 20.0], [115.0, 45.0]];
        assert_eq!(vertices_depois(&quina, |x| if x < 60 { 20 } else { 20 + (x - 60) * 25 / 55 }), 3);
    }
}
