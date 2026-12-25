//! Que símbolo tem cada traço.

use mapcomposer_comum::desenho::falhas_em;
use mapcomposer_comum::escolha::Molde;
use mapcomposer_comum::geometria::*;
use mapcomposer_comum::manchas::{Grelha, Mascara};
use mapcomposer_comum::mapa::{Mapa, Peca, Rgb};
use mapcomposer_comum::omap::{com_filhos_mut, Ficheiro, Objeto, Resultado, Tipo};
use mapcomposer_comum::simbolos::Simbolo;
use mapcomposer_comum::vetor::{vetorizar, Ajuste};
use rayon::prelude::*;

use super::blocos::{self, Bloco, Pontilhado};
use super::cores::Cor;
use super::escadas;
use super::taludes;
use super::tracos::{caminho_liso, continuar, continuar_aos_bocados, mediana, tracar, Traco};
use super::vedacoes::{cortes, Linha};
use super::Observada;
use crate::simbolos::{espacar, BORDO_DE_CAMINHO, MURALHA, MURO_LISO, TALUDE_SEM_RISCOS, TRIANGULO};

/// Símbolos de linha com pontos ou riscos, e até onde estes chegam, em mm.
const COM_RISCOS: [(&str, f64); 6] = [("513.1", 0.42), ("513.2", 0.42), ("518", 0.85), ("516", 0.7), ("201", 0.8), ("202.1", 0.7)];

/// Os píxeis de uma tinta e que parte de cada um está pintada.
struct Pintura {
    mascara: Mascara,
    cobertura: Grelha<f32>,
}

impl Pintura {
    fn de(o: &Observada, superficies: &Grelha<Cor>, tinta: Cor) -> Self {
        let t = o.paleta.de(tinta);
        let cobertura = o.rgb.com(superficies, |c, s| {
            let f = o.paleta.de(s);
            let v = [0, 1, 2].map(|e| t[e] - f[e]);
            let n = v.iter().map(|v| v * v).sum::<f32>().max(1.0);
            let parte = ((0..3).map(|e| (c[e] - f[e]) * v[e]).sum::<f32>() / n).clamp(0.0, 1.0);
            let resto = (0..3).map(|e| (c[e] - f[e] - parte * v[e]).abs()).fold(0.0, f32::max);
            parte * ((70.0 - resto) / 30.0).clamp(0.0, 1.0)
        });
        // O meio de um traço muito fino pode não chegar a metade: segue-se a linha mais carregada.
        let certos = o.cores.com(&cobertura, |c, p| c == tinta && p > 0.4);
        let (l, a) = (o.largura(), o.altura());
        let fracos = Grelha { largura: l, altura: a, v: (0..l * a).into_par_iter().map(|k| {
            let (x, y, p) = ((k % l) as i32, (k / l) as i32, cobertura.v[k]);
            p > 0.34 && [(1, 0), (0, 1), (1, 1), (1, -1)].iter().any(|&(dx, dy)| {
                let em = |d: i32| cobertura.em(x + d * dx, y + d * dy).unwrap_or(0.0);
                p >= em(1) && p >= em(-1) && p > em(2) + 0.1 && p > em(-2) + 0.1
            })
        }).collect() };
        let juntos = certos.ou(&fracos);
        let (etiquetas, manchas) = juntos.manchas(true);
        let mut tem = vec![0usize; manchas.len() + 1];
        etiquetas.v.iter().zip(&certos.v).filter(|(_, c)| **c).for_each(|(e, _)| tem[*e as usize] += 1);
        Pintura { mascara: etiquetas.de(|e| e > 0 && tem[e as usize] >= 3), cobertura }
    }
}

/// Pontos contados ao longo de um muro, em píxeis a partir do início do traço.
struct PontosDoMuro {
    pontos: Vec<f64>,
    /// 1 se estão à direita, −1 à esquerda, 0 dos dois lados.
    lado: f64,
    /// Distâncias do símbolo: entre pontos, e do primeiro à ponta.
    passo: f64,
    fim: f64,
    caminho: Vec<f64>,
    /// Tinta à direita e à esquerda em cada píxel do traço.
    lados: Vec<[bool; 2]>,
}

struct Procura<'a> {
    o: &'a Observada,
    mm: f64,
    ajuste: Ajuste,
}

fn escuro(c: &Rgb) -> bool {
    c[0].max(c[1]).max(c[2]) < 90.0
}

/// Junta ao mapa os traços de todas as tintas, dos de cima para os de baixo.
pub fn acrescentar(o: &Observada, superficies: &Grelha<Cor>, passagens: &Mascara, contornos_roxos: &Mascara, mapa: &mut Mapa, ficheiro: &mut Ficheiro) -> Resultado<()> {
    let mm = o.mm;
    let p = Procura { o, mm, ajuste: Ajuste { braco: 0.36 * mm, tolerancia: 0.045 * mm, angulo: 38.0, natural: false, eixo: true } };
    let preto = Pintura::de(o, superficies, Cor::Preto);
    escadas::acrescentar(&preto.mascara, mapa, mm, ficheiro)?;
    // As escadas e os contornos dos edifícios.
    let contornos = p.explicado(mapa);
    p.campos_de_blocos(&preto, passagens, mapa);
    p.grossos(&preto, &contornos, mapa);
    p.finos(&preto, mapa, ficheiro);
    p.roxos(contornos_roxos, mapa, ficheiro);
    p.castanhos(superficies, mapa, ficheiro);
    p.azuis(superficies, mapa);
    p.sebes(superficies, mapa);
    Ok(())
}

/// O roxo-escuro mais largo do que as riscas da zona proibida e do que o contorno fino das áreas roxas.
pub fn contornos_roxos(o: &Observada) -> Mascara {
    let mm = o.mm;
    let roxo = o.cores.de(|c| c == Cor::RoxoEscuro);
    if (roxo.conta() as f64) < 0.3 * mm * mm {
        return Mascara::nova(o.largura(), o.altura(), false);
    }
    // Onde duas riscas se cruzam também cabe um círculo destes, mas a mancha é pequena.
    let grosso = roxo.abrir(0.12 * mm).so_manchas(true, |m| m.area as f64 > 0.3 * mm * mm);
    // Riscas grossas também passam daqui, mas deixam buracos pequenos entre elas, e um contorno não.
    let (etiquetas, manchas) = grosso.fechar(0.65 * mm).manchas(false);
    let mut cheias = vec![0usize; manchas.len() + 1];
    etiquetas.v.iter().zip(&grosso.v).filter(|(_, g)| **g).for_each(|(&e, _)| cheias[e as usize] += 1);
    let contorno: std::collections::HashSet<u32> = manchas.iter().filter(|m| cheias[m.etiqueta as usize] as f64 > 0.7 * m.area as f64).map(|m| m.etiqueta).collect();
    grosso.e(&etiquetas.de(|e| contorno.contains(&e)))
}

impl Procura<'_> {
    /// Os contornos grossos das zonas proibidas e das construções temporárias.
    fn roxos(&self, contornos: &Mascara, mapa: &mut Mapa, ficheiro: &mut Ficheiro) {
        if !contornos.v.contains(&true) {
            return;
        }
        let tracos: Vec<Traco> = tracar(contornos, &contornos.de(|c| if c { 1.0 } else { 0.0 }), self.mm).into_iter()
            .filter(|t| t.comprimento() > 0.6 * self.mm).collect();
        // Há mapas em que o contorno 709.1 é mais grosso do que na norma. O acerto não o descobre sozinho, porque
        // primeiro encosta a linha fina a um dos lados.
        let mut finos: Vec<(f64, f64)> = tracos.iter().map(|t| (t.largura(), t.comprimento())).filter(|t| t.0 <= 0.65).collect();
        finos.sort_by(|a, b| a.0.total_cmp(&b.0));
        let meio = finos.iter().map(|t| t.1).sum::<f64>() / 2.0;
        let mut soma = 0.0;
        let larga = finos.iter().find(|t| { soma += t.1; soma >= meio }).map(|t| t.0);
        if let Some(larga) = larga.filter(|l| *l > 0.31) {
            ficheiro.alterar(|raiz| com_filhos_mut(raiz, "symbol", &mut |s| {
                if s.attributes.get("code").is_some_and(|c| c == "709.1") {
                    com_filhos_mut(s, "line_symbol", &mut |l| {
                        l.attributes.insert("line_width".into(), format!("{:.0}", larga * 1000.0));
                    });
                }
            }));
            mapa.trocar_conjunto(ficheiro.conjunto.clone());
        }
        let lista = tracos.into_iter().map(|t| (if t.largura() > 0.65 { vec!["708", "709.1"] } else { vec!["709.1"] }, t)).collect();
        self.escolher(mapa, lista);
    }

    fn linha(&self, t: &Traco) -> Anel {
        let mut anel = vetorizar(&t.pontos, t.fechado, &self.ajuste);
        if !t.divisoes.is_empty() {
            let linha = Linha::nova(anel);
            let mut cortes: Vec<f64> = t.divisoes.iter().map(|&p| linha.pe(p).0).collect();
            cortes.sort_by(f64::total_cmp);
            anel = linha.dividida(&cortes);
        }
        if t.fechado {
            let primeiro = Vertice::em(anel[0].p(), 0);
            anel.push(primeiro);
        }
        anel
    }

    /// Uma hipótese por símbolo; os que têm lados, também com a linha ao contrário.
    fn hipoteses(&self, mapa: &Mapa, t: &Traco, codigos: &[&str]) -> Vec<Peca> {
        let direita = self.linha(t);
        // As curvas de nível raramente têm quinas: experimenta-se também sem nenhuma.
        let sem_quinas = Procura { ajuste: Ajuste { angulo: 181.0, tolerancia: 0.5 * self.ajuste.tolerancia, ..self.ajuste }, ..*self }.linha(t);
        let natural = Procura { ajuste: Ajuste { natural: true, ..self.ajuste }, ..*self }.linha(t);
        let mut contrario = t.clone();
        contrario.inverter();
        let esquerda = self.linha(&contrario);
        // De que lado estão os meios pontos, quando se conseguiram contar.
        let meios = Some(t.meios_pontos).filter(|&m| m != 0.0);
        codigos.iter().flat_map(|&codigo| {
            let dois = !matches!(codigo, "513.1" | "104.9") && (COM_RISCOS.iter().any(|c| c.0 == codigo) || codigo == "104");
            let nivel = matches!(codigo, "101" | "102" | "103");
            let (curva, menos_quinas) = (nivel && sem_quinas.len() != direita.len(), nivel && natural != direita);
            [Some((&direita, 1.0)), dois.then_some((&esquerda, -1.0)), curva.then_some((&sem_quinas, 1.0)), menos_quinas.then_some((&natural, 1.0))]
                .into_iter().flatten().map(move |(a, sentido)| {
                    let mut a = a.clone();
                    if !codigo.starts_with("513.") {
                        a.iter_mut().for_each(|v| v.marca &= !TRACO);
                    }
                    (codigo, a, sentido)
                })
        }).filter_map(|(codigo, anel, sentido)| {
            let peca = mapa.peca_de(Objeto { codigo: codigo.into(), tipo: Tipo::Linha, aneis: vec![anel], angulo: 0.0 }).ok()?;
            Some((peca, sentido))
        }).filter(|(p, sentido)| {
            // Os pontos e os riscos têm de ficar do lado em que se vê mais tinta.
            let Simbolo::Linha(s) = &*p.simbolo else { return true };
            let Some((_, alcance)) = COM_RISCOS.iter().find(|c| *c.0 == *p.codigo).filter(|_| s.lado() != 0.0) else { return true };
            if let Some(lado) = meios.filter(|_| &*p.codigo == "513.2") {
                return s.lado() * lado * sentido > 0.0;
            }
            let linha = achatar(&p.aneis[0]);
            let [direita, esquerda] = self.tinta_ao_lado(&linha, 0.62 * alcance * self.mm, if &*p.codigo == "513.2" { 0.7 } else { 0.4 } * self.mm);
            let ((deste, riscos), (outro, _)) = if s.lado() > 0.0 { (direita, esquerda) } else { (esquerda, direita) };
            // Os riscos de uma escarpa são tantos, a cada 0,75 mm, que têm de se ver.
            let comprido: f64 = linha.windows(2).map(|w| norma(menos(w[1], w[0]))).sum();
            if matches!(&*p.codigo, "201" | "202.1") && (riscos as f64) < 0.55 * comprido / (0.75 * self.mm) {
                return false;
            }
            deste >= outro || deste.max(outro) < 0.04 || deste > 0.5 * outro
        }).map(|(p, _)| p).collect()
    }

    /// Divide um muro com pontos nas partes com e sem eles. A que os tem fica com as pontas onde os pontos do
    /// símbolo caem nos que se veem: delas depende o lugar de todos, e podem estar escondidas noutro traço.
    fn separar_pontos(&self, mapa: &Mapa, t: Traco) -> Vec<(Option<&'static str>, Traco)> {
        let Some(partes) = ["513.2", "513.1"].into_iter().find_map(|c| self.muro_com_pontos(mapa, &t, c)) else { return vec![(None, t)] };
        // O resto pode ser outro muro, com os pontos para o outro lado.
        partes.into_iter().flat_map(|(codigo, p)| if codigo.is_none() && p.pontos.len() < t.pontos.len() { self.separar_pontos(mapa, p) } else { vec![(codigo, p)] }).collect()
    }

    /// Se um traço acabar dentro de uma mancha mais larga do que ele, como um ponto do muro, a ponta fugiu para lá:
    /// segue-se a direito, desde antes dela, até onde houver tinta.
    fn endireitar_pontas(&self, mut t: Traco) -> Traco {
        if t.fechado {
            return t;
        }
        let largura = t.largura();
        for _ in 0..2 {
            t.inverter();
            let n = t.pontos.len();
            let largo = |i: usize| t.larguras[i] > 1.25 * largura;
            let Some(ultimo) = (n.saturating_sub((0.2 * self.mm) as usize + 1)..n).rev().find(|&i| largo(i)) else { continue };
            let Some(ate) = (0..ultimo).rev().find(|&i| !largo(i)) else { continue };
            let falta = n - 1 - ate;
            if falta as f64 > 0.9 * self.mm || (ate as f64) < 0.8 * self.mm {
                continue;
            }
            // Já perto da mancha a linha começa a fugir.
            let certo = ate - (0.12 * self.mm) as usize;
            let base = t.parte(0, certo + 1);
            let p = base.pontos[certo];
            // A direção certa é a que deixa a linha dentro da tinta e com a beira limpa do lado contrário ao do ponto.
            let escuro = |q: Ponto| self.o.claridade.valor(q) <= 120.0;
            let tentar = |alcance: f64| {
                let u = base.direcao(true, (alcance * self.mm) as usize + 1);
                let lado = [-u[1], u[0]];
                let mais: Vec<Ponto> = (1..=(falta as f64 + 0.8 * self.mm) as usize).map(|d| soma(p, vezes(u, d as f64)))
                    .take_while(|&q| escuro(q)).collect();
                let beira = |k: f64| mais.iter().filter(|&&q| {
                    escuro(soma(q, vezes(lado, 0.25 * k * largura * self.mm))) && !escuro(soma(q, vezes(lado, k * (0.5 * largura * self.mm + 1.2))))
                }).count();
                (beira(1.0).max(beira(-1.0)), mais)
            };
            let (limpos, mais) = [0.35, 0.6, 1.0].into_iter().map(tentar).rev().max_by_key(|m| m.0).expect("há três");
            if (mais.len() as f64) < 0.4 * (n - certo) as f64 || (limpos as f64) < 0.7 * mais.len() as f64 {
                continue;
            }
            t = base;
            t.larguras.extend(mais.iter().map(|_| largura));
            t.pontos.extend(mais);
        }
        t
    }

    /// Conta os pontos de um muro: os meios pontos têm tinta de um só lado; os inteiros, dos dois.
    fn pontos_do_muro(&self, mapa: &Mapa, t: &Traco, codigo: &str) -> Option<PontosDoMuro> {
        let alcance = COM_RISCOS.iter().find(|c| c.0 == codigo)?.1;
        // Entre a beira do traço e a dos pontos: a meio, ou um pouco mais perto se houver contornos encostados.
        let longe = (t.largura() / 2.0 + 0.11).clamp(0.5 * alcance, 0.7 * alcance);
        let [a, b] = [longe, 0.5 * alcance].map(|d| self.pontos_a_distancia(mapa, t, codigo, d * self.mm));
        match (a, b) {
            (Some(a), Some(b)) => Some(if b.pontos.len() > a.pontos.len() { b } else { a }),
            (a, b) => a.or(b),
        }
    }

    fn pontos_a_distancia(&self, mapa: &Mapa, t: &Traco, codigo: &str, longe: f64) -> Option<PontosDoMuro> {
        let Simbolo::Linha(s) = &**mapa.conjunto.por_codigo.get(codigo)? else { return None };
        let meio = s.meio.as_ref()?;
        let (passo, fim) = (meio.passo / 1000.0 * self.mm, meio.fim / 1000.0 * self.mm);
        if t.fechado || t.comprimento() < 1.3 * self.mm {
            return None;
        }
        let (caminho, n) = (caminho_liso(&t.pontos), t.pontos.len());
        // De que lados há tinta, ao longo do traço.
        let braco = (0.5 * self.mm) as usize + 1;
        let corda = |i: usize, j: usize| {
            let (p, q) = (t.pontos[i], t.pontos[j]);
            let u = unitario(menos(q, p));
            let fuga = t.pontos[i..=j].iter().map(|&r| { let d = menos(r, p); (u[0] * d[1] - u[1] * d[0]).abs() }).fold(0.0, f64::max);
            (u, fuga)
        };
        let mut lados: Vec<[bool; 2]> = (0..n).map(|k| {
            // Junto a um ponto, o meio do traço foge para o lado dele: conta-se a partir de um pouco mais longe.
            let b = braco.min(k).min(n - 1 - k).max(1);
            let (i, j) = (k.saturating_sub(b), (k + b).min(n - 1));
            let (mut u, fuga) = corda(i, j);
            let mut meio = vezes(soma(t.pontos[i], t.pontos[j]), 0.5);
            // Numa curva, o meio da corda fica para dentro: a flecha cresce com o quadrado do comprimento.
            let maior = braco * 5 / 3;
            let mut curva = false;
            if b == braco && k >= maior && k + maior < n {
                let outro = vezes(soma(t.pontos[k - maior], t.pontos[k + maior]), 0.5);
                let flecha = vezes(menos(meio, outro), (b * b) as f64 / (maior * maior - b * b) as f64);
                let certo = soma(meio, flecha);
                curva = norma(menos(certo, t.pontos[k])) < 0.06 * self.mm;
                if curva || norma(flecha) < 0.12 * self.mm {
                    meio = certo;
                }
            }
            // Perto de uma quina segue-se só o lado em que se está. Antes e depois de um ponto, o traço tem a
            // mesma direção; antes e depois de uma quina, não.
            let (antes, depois) = (i.saturating_sub(braco), (j + braco).min(n - 1));
            let quina = !curva && fuga > 0.06 * self.mm && i - antes > 2 && depois - j > 2 && escalar(corda(antes, i).0, corda(j, depois).0) < 0.9;
            if quina {
                // A reta que passa pelo traço já para lá do ponto, se este lá estiver, prolongada até aqui.
                let (perto, longe) = (braco, braco * 5 / 3);
                let retas = [k.checked_sub(longe).map(|a| (a, k - perto)), (k + longe < n).then_some((k + perto, k + longe))];
                let melhor = retas.into_iter().flatten().filter_map(|(a, b)| {
                    let (v, fuga) = corda(a, b);
                    let d = menos(t.pontos[k], t.pontos[a]);
                    let salto = (v[0] * d[1] - v[1] * d[0]).abs();
                    (fuga < 0.06 * self.mm && salto < 0.16 * self.mm).then(|| (v, soma(t.pontos[a], vezes(v, escalar(d, v))), fuga + salto))
                }).min_by(|a, b| a.2.total_cmp(&b.2));
                (u, meio) = match melhor {
                    Some((v, p, _)) => (v, p),
                    // Sem reta, o lado mais direito dos dois.
                    None => {
                        let (a, b) = (corda(i, k), corda(k, j));
                        (if a.1 <= b.1 { a.0 } else { b.0 }, t.pontos[k])
                    }
                };
            }
            let lado = vezes([-u[1], u[0]], longe);
            [1.0, -1.0].map(|s| self.o.claridade.valor(soma(meio, vezes(lado, s))) < 100.0)
        }).collect();
        // O serrilhado da imagem abre falhas de um ou dois píxeis dentro de um ponto.
        for lado in [0, 1] {
            for k in 1..n {
                let ate = (k..n.min(k + (0.12 * self.mm) as usize + 1)).find(|&j| lados[j][lado]).unwrap_or(k);
                if lados[k - 1][lado] {
                    lados[k..ate].iter_mut().for_each(|l| l[lado] = true);
                }
            }
        }
        // A corda do círculo (raio de 0,3 mm) a esta distância do centro, com folga: um risco é mais estreito.
        let corda_minima = 0.55 * 2.0 * (0.09 - (longe / self.mm).powi(2)).max(0.012).sqrt();
        // Um triângulo encostado ao muro não é um ponto dele.
        let blocos: Vec<Ponto> = mapa.pecas.iter().flatten().filter(|p| p.codigo.starts_with("208") || &*p.codigo == TRIANGULO).map(|p| p.caixa.centro()).collect();
        let de_bloco = |p: Ponto| blocos.iter().any(|&b| norma(menos(b, p)) < 0.55 * self.mm);
        let centros = |serve: &dyn Fn([bool; 2]) -> bool| -> (Vec<f64>, Vec<f64>) {
            let (mut saida, mut inicio, mut riscos) = (Vec::new(), None, Vec::new());
            for k in 0..=n {
                match (inicio, k < n && serve(lados[k])) {
                    (None, true) => inicio = Some(k),
                    (Some(mut a), false) => {
                        let mut k = k;
                        // Onde o muro curva, parte do ponto só tem tinta de um dos lados.
                        if lados[a] == [true; 2] && k - a > 2 && (caminho[k - 1] - caminho[a]) / self.mm < corda_minima {
                            let algum = |l: &[bool; 2]| l[0] || l[1];
                            a -= lados[..a].iter().rev().take_while(|l| algum(l)).count();
                            k += lados[k..].iter().take_while(|l| algum(l)).count();
                        }
                        let largura = (caminho[k - 1] - caminho[a]) / self.mm;
                        if (corda_minima..0.7).contains(&largura) && a > 0 && k < n && !de_bloco(t.pontos[(a + k) / 2]) {
                            saida.push((caminho[a] + caminho[k - 1]) / 2.0);
                        }
                        if largura < corda_minima {
                            riscos.push((caminho[a] + caminho[k - 1]) / 2.0);
                        }
                        inicio = None;
                    }
                    _ => {}
                }
            }
            (saida, riscos)
        };
        // A maior série de pontos à distância certa: numa linha curta, o símbolo encolhe ou estica mais.
        let certa = if caminho[n - 1] < 2.7 * passo { 0.72..1.3 } else { 0.8..1.25 };
        let serie = |(c, riscos): (Vec<f64>, Vec<f64>)| -> Vec<f64> {
            let melhor = (0..c.len()).map(|i| {
                let mut esta = vec![c[i]];
                for &x in &c[i + 1..] {
                    let d = (x - esta[esta.len() - 1]) / passo;
                    // Entre dois pontos à distância certa pode faltar um que não se reconheceu.
                    if (1.85..2.15).contains(&d) {
                        esta.push(x - d * passo / 2.0);
                    }
                    if certa.contains(&d) || (1.85..2.15).contains(&d) {
                        esta.push(x);
                    }
                }
                esta
            }).max_by_key(Vec::len).unwrap_or_default();
            // Com muitos riscos por perto, é uma escarpa.
            let (Some(a), Some(b)) = (melhor.first(), melhor.last()) else { return melhor };
            let riscos = riscos.iter().filter(|&&r| r > a - passo && r < b + passo).count();
            if riscos > 3 && riscos > 2 * melhor.len() {
                return Vec::new();
            }
            // Se entre eles houver vários mais, também.
            let (dentro, fora): (Vec<f64>, Vec<f64>) = c.iter()
                .filter(|x| melhor.first() <= Some(x) && Some(x) <= melhor.last().as_ref()).partition(|x| melhor.contains(x));
            if fora.len() > 1 && fora.len() as f64 > 0.4 * dentro.len() as f64 { Vec::new() } else { melhor }
        };
        let series = if codigo == "513.1" {
            vec![(0.0, serie(centros(&|l| l[0] && l[1])))]
        } else {
            vec![(1.0, serie(centros(&|l| l[0] && !l[1]))), (-1.0, serie(centros(&|l| l[1] && !l[0])))]
        };
        let (lado, pontos) = series.into_iter().max_by_key(|s| s.1.len())?;
        // Um só ponto basta num muro em que não caibam dois.
        if pontos.len() < 2 && (pontos.is_empty() || caminho[n - 1] > 2.2 * passo) {
            return None;
        }
        Some(PontosDoMuro { pontos, lado, passo, fim, caminho, lados })
    }

    fn muro_com_pontos(&self, mapa: &Mapa, t: &Traco, codigo: &'static str) -> Option<Vec<(Option<&'static str>, Traco)>> {
        let visto = self.pontos_do_muro(mapa, t, codigo);
        let PontosDoMuro { mut pontos, lado, passo, fim, caminho, lados } = visto?;
        let (n, total) = (t.pontos.len(), caminho[caminho.len() - 1]);
        let distancia = if pontos.len() > 1 { (pontos[pontos.len() - 1] - pontos[0]) / (pontos.len() - 1) as f64 } else { passo };
        let fim = fim * distancia / passo;
        let folga = (0.08 * self.mm) as usize;
        let tapado = |s: f64| s <= 0.0 || s >= total || caminho.iter().position(|&c| c >= s)
            .is_some_and(|k| lados[k.saturating_sub(folga)..n.min(k + folga + 1)].iter().all(|l| l[0] || l[1]));
        let perto = 0.4 * self.mm;
        while pontos[0] - fim > perto && tapado(pontos[0] - distancia) {
            pontos.insert(0, pontos[0] - distancia);
        }
        while total - pontos[pontos.len() - 1] - fim > perto && tapado(pontos[pontos.len() - 1] + distancia) {
            pontos.push(pontos[pontos.len() - 1] + distancia);
        }
        // As pontas podem estar escondidas: prolonga-se a linha por baixo de outra tinta, até onde for preciso.
        let prolongar = |falta: f64, fim: bool| -> Vec<Ponto> {
            if falta > 1.3 * self.mm {
                return Vec::new();
            }
            let u = t.direcao(fim, (0.5 * self.mm) as usize + 1);
            let p = if fim { t.pontos[n - 1] } else { t.pontos[0] };
            (1..=falta.max(0.0).round() as usize).map(|d| soma(p, vezes(u, d as f64)))
                .take_while(|&q| self.o.claridade.valor(q) <= 120.0).collect()
        };
        let antes = prolongar(fim - pontos[0], false);
        let depois = prolongar(pontos[pontos.len() - 1] + fim - total, true);
        // Um troço mais curto do que meio intervalo não tem pontos: um resto em que não caibam mais de dois troços
        // desses continua a ser o mesmo muro, a não ser que lá se vejam pontos de outro.
        let resto = f64::min(0.9 * passo, 1.7 * self.mm);
        let limpo = |de: f64, ate: f64| {
            let tinta: f64 = (1..n).filter(|&k| caminho[k] > de && caminho[k] < ate && lados[k] != [false; 2]).map(|k| caminho[k] - caminho[k - 1]).sum();
            tinta < 0.2 * self.mm
        };
        let (mut a, mut b) = (pontos.first()? - fim, pontos.last()? + fim);
        if a <= resto && limpo(0.12 * self.mm, a) {
            a = a.min(0.0);
        }
        if total - b <= resto && limpo(b, total - 0.12 * self.mm) {
            b = b.max(total);
        }
        let corte = |s: f64| caminho.iter().position(|&c| c >= s).unwrap_or(n);
        // Em cada ponto, o meio do traço foge da linha do muro: passa-se a direito, ou pela quina se lá houver uma.
        let mut t = t.clone();
        for &c in &pontos {
            let (i, j) = (corte(c - 0.45 * self.mm), corte(c + 0.45 * self.mm));
            if i > 0 && j < n {
                let (p, q) = (t.pontos[i], t.pontos[j]);
                let (antes, depois) = (t.pontos[corte(c - 0.95 * self.mm)], t.pontos[corte(c + 0.95 * self.mm).min(n - 1)]);
                let (u, v, d) = (unitario(menos(p, antes)), unitario(menos(q, depois)), menos(q, p));
                let seno = u[0] * v[1] - u[1] * v[0];
                let ate = [(d[0] * v[1] - d[1] * v[0]) / seno, (d[0] * u[1] - d[1] * u[0]) / seno];
                let quina = (seno.abs() > 0.35 && ate.iter().all(|a| (0.0..norma(d)).contains(a))).then(|| soma(p, vezes(u, ate[0])));
                let caminho_novo = [Some(p), quina, Some(q)].into_iter().flatten().collect::<Vec<_>>();
                let novos: Vec<f64> = caminho_novo.windows(2).map(|w| norma(menos(w[1], w[0]))).collect();
                let comprido: f64 = novos.iter().sum();
                for k in i + 1..j {
                    let mut s = (caminho[k] - caminho[i]) / (caminho[j] - caminho[i]) * comprido;
                    let mut m = 0;
                    while m + 1 < novos.len() && s > novos[m] {
                        s -= novos[m];
                        m += 1;
                    }
                    t.pontos[k] = soma(caminho_novo[m], vezes(unitario(menos(caminho_novo[m + 1], caminho_novo[m])), s));
                }
            }
        }
        let (ka, kb) = (if a > 0.0 { corte(a) } else { 0 }, if b < total { corte(b) + 1 } else { n });
        if pontos.len() < 2 && (a > perto || total - b > perto) {
            return None;
        }
        let mut novo = t.parte(ka, kb);
        for (mais, fim) in [(antes, false), (depois, true)] {
            for q in mais {
                let onde = if fim { novo.pontos.len() } else { 0 };
                novo.pontos.insert(onde, q);
                novo.larguras.insert(onde, t.largura());
            }
        }
        // O símbolo distribui os pontos por igual entre dois pontos de traço.
        let linha = Linha::nova(self.linha(&novo));
        let vistos: Vec<f64> = pontos.iter().filter_map(|&c| t.pontos.get(corte(c))).map(|&p| linha.pe(p).0).collect();
        novo.meios_pontos = lado;
        novo.divisoes = cortes(codigo, &linha, &vistos, self.mm).into_iter().map(|s| linha.em(s).0).collect();
        let mut partes = vec![(Some(codigo), novo)];
        if a > perto {
            partes.push((None, t.parte(0, ka + 1)));
        }
        if total - b > perto {
            partes.push((None, t.parte(kb - 1, n)));
        }
        Some(partes)
    }

    /// Divide um traço grosso onde começam e acabam os riscos de uma escarpa, a cada 0,75 mm.
    fn separar_riscos(&self, t: &Traco) -> Vec<Traco> {
        let (mm, n) = (self.mm, t.pontos.len());
        if t.fechado || t.comprimento() < 3.0 * mm {
            return vec![t.clone()];
        }
        let braco = (0.3 * mm) as usize + 1;
        let maior = [0.38, -0.38].into_iter().filter_map(|lado| {
            let preto: Vec<bool> = (0..n).map(|k| {
                let u = unitario(menos(t.pontos[(k + braco).min(n - 1)], t.pontos[k.saturating_sub(braco)]));
                self.o.claridade.valor(soma(t.pontos[k], vezes([-u[1], u[0]], lado * mm))) < 100.0
            }).collect();
            let mut centros: Vec<usize> = Vec::new();
            for k in (1..n).filter(|&k| preto[k] && !preto[k - 1]) {
                let fim = (k..n).find(|&j| !preto[j]).unwrap_or(n);
                if ((0.05 * mm)..(0.42 * mm)).contains(&((fim - k) as f64)) {
                    centros.push((k + fim) / 2);
                }
            }
            centros.chunk_by(|a, b| (0.5..1.15).contains(&((b - a) as f64 / mm)) || (1.35..1.75).contains(&((b - a) as f64 / mm)))
                .map(|g| (g.len(), g[0], g[g.len() - 1])).max()
        }).max();
        let Some((_, primeiro, ultimo)) = maior.filter(|m| m.0 > 3) else { return vec![t.clone()] };
        let folga = (0.35 * mm) as usize;
        let (a, b) = (primeiro.saturating_sub(folga), (ultimo + folga).min(n));
        let resto = (1.3 * mm) as usize;
        let (a, b) = (if a > resto { a } else { 0 }, if n - b > resto { b } else { n });
        // Um símbolo não acaba logo a seguir a uma quina: acaba nela.
        let [a, b] = [a, b].map(|k| if k == 0 || k == n { k } else { t.quina_perto(k, resto, (0.45 * mm) as usize).unwrap_or(k) });
        [(0, (a + 1).min(n)), (a, b), (b.saturating_sub(1), n)].into_iter().filter(|(i, j)| j - i > 2).map(|(i, j)| t.parte(i, j)).collect()
    }

    /// Que parte da linha tem riscos ou pontos à direita e à esquerda, à distância dada, e quantos. Um troço de
    /// preto mais comprido do que `maior` é outro traço, ao lado deste.
    fn tinta_ao_lado(&self, linha: &[Ponto], distancia: f64, maior: f64) -> [(f64, usize); 2] {
        let (mut tinta, mut trocos, mut seguido, mut total) = ([0.0; 2], [0; 2], [0.0; 2], 0.0f64);
        let mut acabar = |i: usize, seguido: &mut [f64; 2]| {
            if seguido[i] > 0.0 && seguido[i] <= maior {
                tinta[i] += seguido[i];
                trocos[i] += 1;
            }
            seguido[i] = 0.0;
        };
        for w in linha.windows(2) {
            let d = menos(w[1], w[0]);
            let n = norma(d).ceil().max(1.0) as usize;
            let passo = norma(d) / n as f64;
            let u = unitario(d);
            let lado = vezes([-u[1], u[0]], distancia);
            for k in 0..n {
                let p = soma(w[0], vezes(d, k as f64 / n as f64));
                for (i, q) in [soma(p, lado), menos(p, lado)].into_iter().enumerate() {
                    if self.o.claridade.valor(q) < 100.0 {
                        seguido[i] += passo;
                    } else {
                        acabar(i, &mut seguido);
                    }
                }
                total += passo;
            }
        }
        acabar(0, &mut seguido);
        acabar(1, &mut seguido);
        [0, 1].map(|i| (tinta[i] / total.max(1.0), trocos[i]))
    }

    /// Escolhe os símbolos dos traços, dos mais compridos para os mais curtos. Devolve os que ficaram sem nenhum.
    fn escolher(&self, mapa: &mut Mapa, mut lista: Vec<(Vec<&'static str>, Traco)>) -> Vec<Traco> {
        lista.sort_by(|a, b| b.1.comprimento().total_cmp(&a.1.comprimento()));
        // Num traço fino, o afastamento que o ajuste aceita já o tira do sítio: o que falhar tenta-se outra
        // vez, mais junto aos pontos.
        for tolerancia in [self.ajuste.tolerancia, 0.4 * self.ajuste.tolerancia] {
            let procura = Procura { ajuste: Ajuste { tolerancia, ..self.ajuste }, ..*self };
            let grupos: Vec<Vec<Peca>> = lista.par_iter().map(|(codigos, t)| procura.hipoteses(mapa, t, codigos)).collect();
            let feitos = mapa.escolher(&grupos, |p| (0.12 * p.caixa.tamanho().sqrt()).clamp(3.0, 12.0));
            lista = lista.into_iter().zip(feitos).filter(|(_, f)| f.is_none()).map(|(l, _)| l).collect();
        }
        lista.into_iter().map(|(_, t)| t).collect()
    }

    /// Se um traço preto passa pelo meio da mancha: é um ponto de um muro, não um bloco encostado a um traço.
    fn atravessado(&self, centro: Ponto) -> bool {
        const PASSOS: usize = 72;
        // As pontas de um triângulo de blocos chegam a 0,64 mm do centro; um traço continua para lá delas.
        [0.45, 0.5, 0.55, 0.6, 0.7].iter().all(|raio| {
            let preto: Vec<bool> = (0..PASSOS).map(|k| {
                let (s, c) = (k as f64 / PASSOS as f64 * std::f64::consts::TAU).sin_cos();
                self.o.claridade.valor(soma(centro, vezes([c, s], raio * self.mm))) < 100.0
            }).collect();
            let arcos: Vec<(usize, usize)> = (0..PASSOS).filter(|&k| preto[k] && !preto[(k + PASSOS - 1) % PASSOS]).map(|k| {
                (k, (0..PASSOS).take_while(|d| preto[(k + d) % PASSOS]).count())
            }).collect();
            if arcos.len() != 2 || arcos.iter().any(|a| a.1 > PASSOS / 9) {
                return false;
            }
            let meio = |a: (usize, usize)| a.0 as f64 + (a.1 - 1) as f64 / 2.0;
            let d = (meio(arcos[1]) - meio(arcos[0])).rem_euclid(PASSOS as f64) / PASSOS as f64;
            (0.335..0.665).contains(&d)
        })
    }

    fn campos_de_blocos(&self, preto: &Pintura, passagens: &Mascara, mapa: &mut Mapa) {
        for separar in [false, true] {
            let mut livre = preto.mascara.menos(&self.explicado(mapa));
            if separar {
                // Os que tocam num traço fino.
                livre = livre.abrir(0.1 * self.mm).dilatar(0.08 * self.mm).e(&livre);
            }
            let achados = blocos::campos_de_blocos(&livre, &preto.cobertura, self.mm);
            let grupos: Vec<Vec<Peca>> = achados.into_iter().filter_map(|o| mapa.peca_de(o).ok()).filter(|p| {
                !self.atravessado(p.caixa.centro())
            }).map(|p| vec![p]).collect();
            mapa.escolher(&grupos, |p| 0.82 * blocos::area_do_triangulo(&p.codigo).unwrap_or(0.0) * self.mm * self.mm);
        }
        let livre = preto.mascara.menos(&self.explicado(mapa));
        let ja: Vec<Objeto> = mapa.pecas.iter().flatten().filter(|p| p.tipo == Tipo::Ponto).map(|p| {
            Objeto { codigo: p.codigo.to_string(), tipo: p.tipo, aneis: p.aneis.clone(), angulo: p.angulo }
        }).collect();
        let grupos: Vec<Vec<Peca>> = blocos::filas_de_triangulos(&livre, &preto.cobertura, &ja, passagens, self.mm).into_iter().filter_map(|o| mapa.peca_de(o).ok()).map(|p| vec![p]).collect();
        mapa.escolher(&grupos, |p| 0.2 * p.caixa.tamanho());
    }

    /// Muros e muralhas: o preto em que cabe um disco com 0,28 mm.
    fn grossos(&self, preto: &Pintura, contornos: &Mascara, mapa: &mut Mapa) {
        let mm = self.mm;
        // Uma mancha pouco comprida é um símbolo cheio, que se procura depois.
        // As escadas e os contornos são só de traços finos: o que houver de grosso junto deles é um muro encostado.
        let nucleo = preto.mascara.menos(&self.explicado(mapa).menos(contornos)).abrir(0.14 * mm).so_manchas(true, |m| {
            let j = m.janela;
            f64::from(j.x1 - j.x0).hypot((j.y1 - j.y0).into()) > 1.25 * mm
        });
        // A abertura arredonda os bicos dos traços: devolve-se o preto encostado a eles, sem juntar dois muros próximos.
        let grosso = nucleo.engrossar(&preto.mascara, 0.1 * mm);
        let raio = grosso.distancia();
        let tracos = tracar(&grosso, &preto.cobertura, mm);
        let mut lista = Vec::new();
        for t in tracos {
            let comprido = t.comprimento();
            // Um ponto de muro é mais largo do que um muro e quase tão comprido como largo.
            let maior = t.pontos.iter().map(|&p| raio.perto(p)).fold(0.0, f32::max) as f64;
            if comprido < 0.7 * mm || comprido < 1.3 * mm && maior > 0.25 * mm {
                continue;
            }
            for (classe, parte) in t.por_largura(&[0.31, 0.56], 1.6, mm) {
                let comprido = parte.comprimento();
                if classe > 1 && comprido > 0.6 * mm {
                    lista.push((vec![MURALHA, "515"], parte));
                } else if classe == 1 && comprido > 0.6 * mm {
                    lista.extend(self.separar_riscos(&parte).into_iter().map(|p| (vec!["515", "201", "202.1"], p)));
                }
            }
        }
        self.escolher(mapa, lista);
    }

    /// O preto que os objetos do mapa já explicam.
    fn explicado(&self, mapa: &Mapa) -> Mascara {
        let mut e = mapa.onde(escuro).dilatar(0.075 * self.mm);
        for p in mapa.pecas.iter().flatten() {
            let (Some((_, alcance)), Simbolo::Linha(s)) = (COM_RISCOS.iter().find(|c| *c.0 == *p.codigo), &*p.simbolo) else { continue };
            // Os riscos podem não estar bem no sítio, mas só ficam de um lado.
            let (lado, raio) = if s.lado() == 0.0 { (0.0, alcance * self.mm) } else { (s.lado() * alcance / 2.0 * self.mm, alcance / 2.0 * self.mm) };
            for w in achatar(&p.aneis[0]).windows(2) {
                let u = unitario(menos(w[1], w[0]));
                let desvio = vezes([-u[1], u[0]], lado);
                e.risco(&[soma(w[0], desvio), soma(w[1], desvio)], raio);
            }
        }
        e
    }

    /// Os traços finos que passam por entre os riscos de uma escarpa. Os riscos cortam-nos aos bocados.
    /// `resto`: o preto fora do alcance deles, que se segue à parte. Devolve também onde estão os riscos.
    fn por_entre_riscos(&self, preto: &Pintura, resto: &Mascara, mapa: &Mapa) -> (Vec<Traco>, Mascara) {
        let mm = self.mm;
        let mut faixa = Mascara::nova(self.o.largura(), self.o.altura(), false);
        let mut riscos = faixa.clone();
        for p in mapa.pecas.iter().flatten() {
            let (true, Simbolo::Linha(s)) = (matches!(&*p.codigo, "201" | "202.1"), &*p.simbolo) else { continue };
            let Some((_, alcance)) = COM_RISCOS.iter().find(|c| *c.0 == *p.codigo) else { continue };
            // Do fim do traço da escarpa até um pouco depois da ponta dos riscos.
            let (perto, longe) = (0.24 * mm, (alcance + 0.1) * mm);
            for w in achatar(&p.aneis[0]).windows(2) {
                let d = menos(w[1], w[0]);
                let u = unitario(d);
                let lado = vezes([-u[1], u[0]], s.lado());
                let desvio = vezes(lado, (perto + longe) / 2.0);
                faixa.risco(&[soma(w[0], desvio), soma(w[1], desvio)], (longe - perto) / 2.0);
                // Há um risco onde o preto vai de uma ponta à outra.
                let sitios = (perto as usize + 1)..=((alcance - 0.12) * mm) as usize;
                let passos = (2.0 * norma(d)).ceil() as usize;
                for k in 0..=passos {
                    let p = soma(w[0], vezes(d, k as f64 / passos.max(1) as f64));
                    let pretos = sitios.clone().filter(|&r| preto.mascara.perto(soma(p, vezes(lado, r as f64)))).count();
                    if pretos as f64 > 0.8 * sitios.clone().count() as f64 {
                        riscos.risco(&[p, soma(p, vezes(lado, longe))], 1.0);
                    }
                }
            }
        }
        if !faixa.v.contains(&true) {
            return (Vec::new(), riscos);
        }
        let bocados = tracar(&preto.mascara.e(&faixa).menos(&riscos).menos(resto), &preto.cobertura, mm);
        let compridos = continuar(bocados, &riscos, mm, 0.1, 0.45).into_iter().filter(|t| t.comprimento() > 1.8 * mm).collect();
        (compridos, riscos)
    }

    fn finos(&self, preto: &Pintura, mapa: &mut Mapa, ficheiro: &mut Ficheiro) {
        let mm = self.mm;
        for volta in 0..3 {
            let mut explicado = self.explicado(mapa);
            if volta == 1 {
                self.cheios(preto, &explicado, mapa, ficheiro);
                explicado = self.explicado(mapa);
            }
            let resto = preto.mascara.menos(&explicado).so_manchas(true, |m| m.area as f64 >= 0.015 * mm * mm);
            let mut tracos = tracar(&resto, &preto.cobertura, mm);
            if volta == 0 {
                let mais = self.por_entre_riscos(preto, &resto, mapa);
                if !mais.0.is_empty() {
                    tracos.extend(mais.0);
                    tracos = continuar(tracos, &mais.1, mm, 0.1, 0.45);
                }
            }
            tracos.iter_mut().for_each(|t| self.ate_ao_traco(t, &explicado, preto));
            let mut lista: Vec<(Vec<&'static str>, Traco)> = Vec::new();
            if volta == 0 {
                let (series, resto) = self.tracejados(tracos);
                tracos = resto;
                for (mut t, membros) in series {
                    let codigos = if t.largura() < 0.175 { vec![BORDO_DE_CAMINHO, "506"] } else { vec!["506", BORDO_DE_CAMINHO] };
                    self.com_tantos_riscos(&mut t, membros.len(), codigos[0], mapa);
                    // Se não for um caminho tracejado, os traços voltam a ser cada um por si.
                    if !self.escolher(mapa, vec![(codigos, t)]).is_empty() {
                        tracos.extend(membros);
                    }
                }
            }
            let minimo = [2.0, 0.8, 0.25][volta] * mm;
            for t in tracos {
                for (classe, parte) in t.por_largura(&[0.178, 0.31], 0.9, mm) {
                    if parte.comprimento() < minimo {
                        continue;
                    }
                    let mut codigos = match classe {
                        0 if parte.largura() < 0.14 => vec!["501.1"],
                        0 => vec!["501.1", MURO_LISO],
                        1 => vec![MURO_LISO, "513.1", "513.2", "518", "516", "501.1", "202.3", "202.1"],
                        _ => vec!["515", MURO_LISO, "513.1", "513.2", "202.3", "202.1", "201"],
                    };
                    // Mais comprido do que os traços de um caminho tracejado, é um muro.
                    if classe == 1 && parte.comprimento() < 1.7 * mm {
                        codigos.push("506");
                    }
                    // Fora da espessura dos muros com pontos, nem vale a pena contá-los.
                    if !(0.16..0.37).contains(&parte.largura()) {
                        lista.push((codigos, parte));
                        continue;
                    }
                    for (pontos, parte) in self.separar_pontos(mapa, self.endireitar_pontas(parte)) {
                        // Estes símbolos têm sempre pelo menos um ponto: só servem se os pontos se virem.
                        let mut codigos: Vec<&str> = codigos.iter().copied().filter(|d| !d.starts_with("513.") || *d == MURO_LISO).collect();
                        // Com um só ponto não se sabe se é inteiro ou meio: decide a imagem.
                        let outro = pontos.filter(|_| parte.comprimento() < 4.0 * mm).map(|c| if c == "513.1" { "513.2" } else { "513.1" });
                        codigos.splice(0..0, pontos.into_iter().chain(outro));
                        lista.push((codigos, parte));
                    }
                }
            }
            self.escolher(mapa, lista);
        }
        self.finos_junto_a_muros(preto, mapa);
    }

    /// Os traços finos ao lado de um muro ou de uma vedação, no espaço que se guarda para os pontos e riscos deles.
    fn finos_junto_a_muros(&self, preto: &Pintura, mapa: &mut Mapa) {
        let mm = self.mm;
        let explicado = self.explicado(mapa);
        let por_desenhar = preto.mascara.menos(&mapa.onde(escuro).dilatar(0.075 * mm)).e(&explicado);
        let lista = tracar(&por_desenhar, &preto.cobertura, mm).into_iter().filter(|t| {
            // Mais comprido do que um risco, e mais largo do que a beira de um traço um pouco fora do sítio.
            t.comprimento() > 0.9 * mm && (0.07..0.178).contains(&t.largura())
        }).map(|t| (vec!["501.1"], t)).collect();
        self.escolher(mapa, lista);
    }

    /// Pilares, triângulos, pedras e linhas de pontos.
    fn cheios(&self, preto: &Pintura, explicado: &Mascara, mapa: &mut Mapa, ficheiro: &mut Ficheiro) {
        let mm = self.mm;
        let livre = preto.mascara.menos(explicado);
        let soltos = blocos::blocos(&livre, &preto.cobertura, mm, 2.0);
        self.pontilhados(&soltos, &Pontilhado { codigo: "512.2", passo: [0.34, 0.62], lado: [0.12, 0.36] }, preto, 6.0, mapa, ficheiro);
        // Os que tocam em traços finos separam-se deles pela espessura.
        let presos = blocos::blocos(&livre.abrir(0.12 * mm), &preto.cobertura, mm, 2.0);
        blocos::acrescentar(&presos, mapa, mm);
        let explicado = self.explicado(mapa);
        blocos::acrescentar(&blocos::blocos(&preto.mascara.menos(&explicado), &preto.cobertura, mm, 1.4), mapa, mm);
    }

    /// Linhas de pontos, com a distância entre eles que o mapa tiver.
    fn pontilhados(&self, soltos: &[Bloco], tipo: &Pontilhado, tinta: &Pintura, exige: f64, mapa: &mut Mapa, ficheiro: &mut Ficheiro) {
        let (linhas, passo) = blocos::pontilhados(soltos, tipo, &tinta.cobertura, &self.o.apagado.dilatar(0.3 * self.mm), self.mm);
        if passo.is_some_and(|passo| espacar(ficheiro, tipo.codigo, passo)) {
            mapa.trocar_conjunto(ficheiro.conjunto.clone());
        }
        let grupos: Vec<Vec<Peca>> = linhas.into_iter().map(|l| l.into_iter().filter_map(|o| mapa.peca_de(o).ok()).collect()).collect();
        mapa.escolher(&grupos, |_| exige);
    }

    /// Leva as pontas até ao traço já desenhado que está logo a seguir.
    fn ate_ao_traco(&self, t: &mut Traco, explicado: &Mascara, preto: &Pintura) {
        if t.fechado {
            return;
        }
        for fim in [false, true] {
            let u = t.direcao(fim, (0.2 * self.mm) as usize + 1);
            let p = if fim { t.pontos[t.pontos.len() - 1] } else { t.pontos[0] };
            let em = |d: usize| soma(p, vezes(u, d as f64));
            let Some(d) = (1..=(0.3 * self.mm) as usize).take_while(|&d| preto.cobertura.perto(em(d)) > 0.15 || d <= 2)
                .find(|&d| explicado.perto(em(d))) else { continue };
            let ate = d + (0.075 * self.mm).round() as usize;
            for k in 1..=ate {
                let largura = if fim { t.larguras[t.larguras.len() - 1] } else { t.larguras[0] };
                if fim {
                    t.pontos.push(em(k));
                    t.larguras.push(largura);
                } else {
                    t.pontos.insert(0, em(k));
                    t.larguras.insert(0, largura);
                }
            }
        }
    }

    /// Junta os traços curtos, alinhados e seguidos: (linhas inteiras e os traços de cada uma, os
    /// que não são de nenhuma).
    fn tracejados(&self, tracos: Vec<Traco>) -> (Vec<(Traco, Vec<Traco>)>, Vec<Traco>) {
        let mm = self.mm;
        let curto = |t: &Traco| {
            let n = t.comprimento();
            n > 0.7 * mm && n < 2.6 * mm && t.largura() < 0.3 && norma(menos(t.pontos[0], t.pontos[t.pontos.len() - 1])) > 0.8 * n
        };
        let livres: Vec<usize> = (0..tracos.len()).filter(|&i| curto(&tracos[i])).collect();
        let mut usados = vec![false; tracos.len()];
        let mut series = Vec::new();
        for &i in &livres {
            if usados[i] {
                continue;
            }
            usados[i] = true;
            let mut cadeia = tracos[i].clone();
            let mut membros = vec![i];
            for _ in 0..2 {
                loop {
                    let p = cadeia.pontos[cadeia.pontos.len() - 1];
                    let u = cadeia.direcao(true, (0.8 * mm) as usize);
                    let seguinte = livres.iter().copied().filter(|&j| !usados[j]).flat_map(|j| [(j, false), (j, true)]).filter_map(|(j, fim)| {
                        let t = &tracos[j];
                        let q = if fim { t.pontos[t.pontos.len() - 1] } else { t.pontos[0] };
                        let d = menos(q, p);
                        let n = norma(d);
                        let v = vezes(t.direcao(fim, (0.8 * mm) as usize), -1.0);
                        (n > 0.1 * mm && n < 0.75 * mm && escalar(d, u) > 0.85 * n && escalar(u, v) > 0.8
                            && (t.largura() - cadeia.largura()).abs() < 0.07).then_some((n, j, fim))
                    }).min_by(|a, b| a.0.total_cmp(&b.0));
                    let Some((_, j, fim)) = seguinte else { break };
                    usados[j] = true;
                    membros.push(j);
                    let mut t = tracos[j].clone();
                    if fim {
                        t.inverter();
                    }
                    // As pontas dos traços são cortadas a direito e desviam o eixo: não contam na união.
                    let apara = (0.12 * mm) as usize;
                    cadeia.pontos.truncate(cadeia.pontos.len() - apara);
                    cadeia.larguras.truncate(cadeia.pontos.len());
                    let (a, b) = (cadeia.pontos[cadeia.pontos.len() - 1], t.pontos[apara]);
                    let n = norma(menos(b, a)).round() as usize;
                    let largura = cadeia.largura();
                    for k in 1..n {
                        cadeia.pontos.push(soma(a, vezes(menos(b, a), k as f64 / n as f64)));
                        cadeia.larguras.push(largura);
                    }
                    cadeia.pontos.extend(&t.pontos[apara..]);
                    cadeia.larguras.extend(&t.larguras[apara..]);
                }
                cadeia.inverter();
            }
            let tamanhos: Vec<f64> = membros.iter().map(|&j| tracos[j].comprimento()).collect();
            let (menor, maior) = tamanhos.iter().fold((f64::MAX, 0.0f64), |(a, b), &t| (a.min(t), b.max(t)));
            // Só dois traços: têm de ser iguais e ter a medida da norma. Os das pontas podem ter metade dos outros.
            let minimo = if cadeia.largura() < 0.175 { 0.85 } else { 1.1 };
            if membros.len() >= 3 && maior < 2.4 * mediana(&tamanhos) || membros.len() == 2 && maior < 1.25 * menor && menor > minimo * mm {
                let largura = mediana(&membros.iter().map(|&j| tracos[j].largura()).collect::<Vec<_>>());
                cadeia.larguras.fill(largura);
                series.push((cadeia, membros.iter().map(|&j| tracos[j].clone()).collect()));
            } else {
                membros[1..].iter().for_each(|&j| usados[j] = false);
                usados[i] = false;
            }
        }
        let resto = tracos.into_iter().zip(usados).filter(|(_, u)| !u).map(|(t, _)| t).collect();
        (series, resto)
    }

    /// O número de riscos de uma linha tracejada sai do comprimento dela: se por um píxel ou dois o símbolo ficar
    /// com mais ou menos riscos do que os que se veem, acerta-se nas pontas.
    fn com_tantos_riscos(&self, t: &mut Traco, riscos: usize, codigo: &str, mapa: &Mapa) {
        let Some(Simbolo::Linha(s)) = mapa.conjunto.por_codigo.get(codigo).map(|s| &**s) else { return };
        let Some(d) = s.tracejado else { return };
        let (traco, falha) = (d.traco / 1000.0 * self.mm, d.falha / 1000.0 * self.mm);
        let comprimento = caminho_liso(&t.pontos).last().copied().unwrap_or(0.0);
        let falta = (0..=(0.35 * self.mm) as i32).flat_map(|k| [f64::from(k), -f64::from(k)])
            .find(|k| falhas_em(comprimento + k, traco, falha, d.meias_pontas) + 1.0 == riscos as f64);
        if let Some(falta) = falta.filter(|f| *f != 0.0) {
            let braco = (0.4 * self.mm) as usize;
            t.esticar(true, (falta / 2.0).ceil() + falta.signum(), braco);
            t.esticar(false, (falta / 2.0).floor(), braco);
        }
    }

    /// Onde a tinta de cima não deixa ver as que lá passam por baixo.
    fn tapado(&self, tintas: &[Cor]) -> Mascara {
        let mut m = self.o.cores.de(|c| tintas.contains(&c));
        for t in tintas {
            m = m.ou(&self.o.tinta(*t, 30.0, 90.0).de(|v| v > 0.4));
        }
        m.ou(&self.o.apagado).dilatar(1.5)
    }

    /// Junta ao mapa os taludes que se confirmem no desenho e devolve os traços que não são deles.
    fn taludes(&self, tracos: Vec<Traco>, mapa: &mut Mapa) -> Vec<Traco> {
        let mm = self.mm;
        let (taludes, mut resto) = taludes::separar(tracos, mm);
        let liso = Procura { ajuste: Ajuste { angulo: 50.0, tolerancia: 0.06 * mm, ..self.ajuste }, ..*self };
        let grupos: Vec<Vec<Peca>> = taludes.iter().map(|t| {
            // A posição dos riscos depende do sítio onde a linha começa.
            [0.0, 0.08, -0.08].iter().filter_map(|d| {
                let mut linha = t.linha.clone();
                let n = (d * mm).abs().round() as usize;
                if *d > 0.0 {
                    linha = linha.parte(n.min(linha.pontos.len() - 2), linha.pontos.len());
                } else {
                    let u = linha.direcao(false, (0.4 * mm) as usize);
                    (1..=n).for_each(|k| {
                        linha.pontos.insert(0, soma(t.linha.pontos[0], vezes(u, k as f64)));
                        linha.larguras.insert(0, linha.larguras[0]);
                    });
                }
                mapa.peca_de(Objeto { codigo: t.codigo.into(), tipo: Tipo::Linha, aneis: vec![liso.linha(&linha)], angulo: 0.0 }).ok()
            }).collect()
        }).collect();
        for (t, feito) in taludes.into_iter().zip(mapa.escolher(&grupos, |_| 6.0)) {
            if feito.is_none() {
                resto.push(t.linha);
                resto.extend(t.riscos);
            }
        }
        resto
    }

    fn castanhos(&self, superficies: &Grelha<Cor>, mapa: &mut Mapa, ficheiro: &mut Ficheiro) {
        let mm = self.mm;
        let castanho = Pintura::de(self.o, superficies, Cor::Castanho);
        let tapado = self.tapado(&[Cor::Preto, Cor::Verde, Cor::Azul, Cor::RoxoEscuro]).ou(&mapa.onde(escuro));
        let soltos = blocos::blocos(&castanho.mascara, &castanho.cobertura, mm, 0.7);
        self.pontilhados(&soltos, &Pontilhado { codigo: "108", passo: [0.42, 0.72], lado: [0.10, 0.56] }, &castanho, 4.0, mapa, ficheiro);
        let feito = mapa.onde(|c| c[0] - c[2] > 120.0 && c[1] < 0.72 * c[0]).dilatar(0.12 * mm);
        let mascara = castanho.mascara.menos(&feito).so_manchas(true, |m| m.area as f64 >= 0.02 * mm * mm);
        let tracos = continuar(tracar(&mascara, &castanho.cobertura, mm), &tapado, mm, 0.3, 1.1);
        let mut tracos = self.taludes(tracos, mapa);
        tracos.retain(|t| t.comprimento() > 0.2 * mm);
        let (compridos, mut curtos): (Vec<_>, Vec<_>) = tracos.into_iter().partition(|t| t.comprimento() > 1.2 * mm);
        // Entre os triângulos de um campo de blocos só se veem bocados da curva que lá passa.
        let antes = compridos.len();
        let mut compridos = continuar_aos_bocados(compridos, &tapado.ou(&castanho.mascara), &castanho.mascara, mm);
        if compridos.len() < antes {
            let perto = |t: &Traco| { let p = t.pontos[t.pontos.len() / 2]; compridos.iter().any(|c| c.pontos.iter().any(|&q| norma(menos(p, q)) < 0.22 * mm)) };
            let junto = tapado.dilatar(1.5);
            curtos.retain(|t| !junto.perto(t.pontos[0]) || !junto.perto(t.pontos[t.pontos.len() - 1]) || !perto(t));
        }
        // Um traço curto encostado a uma curva mostra o lado que desce. No encontro dos dois, o meio do traço da
        // curva foge para o lado dele: passa-se a direito.
        let declives: Vec<Option<Declive>> = curtos.iter().map(|t| declive(t, &compridos, mm)).collect();
        for d in declives.iter().flatten() {
            compridos[d.curva].endireitar_em(d.lugar, 0.5 * mm, 0.12 * mm);
        }
        let liso = Procura { ajuste: Ajuste { angulo: 65.0, tolerancia: 0.04 * mm, ..self.ajuste }, ..*self };
        let codigos = |t: &Traco| {
            // Uma linha tracejada tem falhas à vista, e uma contínua, nenhuma.
            let vistos: Vec<f32> = t.pontos.iter().filter(|p| !tapado.perto(**p)).map(|&p| castanho.cobertura.valor(p)).collect();
            let falhas = vistos.windows(2).filter(|w| w[0] >= 0.35 && w[1] < 0.35).count() as f64;
            if falhas > 0.5 && falhas * 4.5 * mm > t.comprimento() {
                return vec!["103"];
            }
            match t.largura() {
                w if w < 0.26 => vec!["101", TALUDE_SEM_RISCOS, "102"],
                _ => vec!["102", "101", TALUDE_SEM_RISCOS],
            }
        };
        liso.escolher(mapa, compridos.iter().map(|t| (codigos(t), t.clone())).collect());
        // Os montes procuram-se no que as linhas não explicam, para não ficarem com bocados delas.
        let castanhos = mapa.onde(|c| c[0] - c[2] > 120.0 && c[1] < 0.72 * c[0]).dilatar(0.12 * mm);
        let mut montes = blocos::blocos(&castanho.mascara.menos(&castanhos), &castanho.cobertura, mm, 1.4);
        // O que está encostado a outros símbolos é o que se vê de uma curva por entre eles.
        montes.retain(|b| (0..24).filter(|&k| tapado.perto(b.na_beira(f64::from(k) * std::f64::consts::TAU / 24.0, 0.08, mm))).count() < 8);
        blocos::acrescentar_castanhos(&montes, mapa, mm);
        let feito = mapa.onde(|c| c[0] - c[2] > 120.0 && c[1] < 0.72 * c[0]).dilatar(0.05 * mm);
        let mut lista = Vec::new();
        let mut moldes = Vec::new();
        for (t, declive) in curtos.into_iter().zip(declives) {
            if let Some(d) = declive {
                let p = compridos[d.curva].pontos[d.lugar];
                moldes.push(Molde {
                    valores: vec![p[0], p[1], d.angulo], passos: vec![0.05 * mm, 0.05 * mm, 0.1],
                    fazer: Box::new(|v: &[f64]| Some(Objeto {
                        codigo: "101.1".into(), tipo: Tipo::Ponto, aneis: vec![vec![Vertice::em([v[0], v[1]], 0)]], angulo: v[2],
                    })),
                });
            } else if t.comprimento() > 0.4 * mm && !feito.perto(t.pontos[t.pontos.len() / 2]) {
                lista.push((codigos(&t), t));
            }
        }
        liso.escolher(mapa, lista);
        let declives: Vec<Vec<Peca>> = mapa.afinar(&moldes, 3).into_iter().map(|m| m.map(|m| m.1).into_iter().collect()).collect();
        mapa.escolher(&declives, |_| 2.0);
    }

    /// O contorno das águas pouco fundas, que podem ser quase tão estreitas como ele.
    fn margens(&self, superficies: &Grelha<Cor>, azul: &Pintura, mapa: &mut Mapa) {
        let mm = self.mm;
        let grosso = 0.18 * mm;
        let agua = superficies.de(|c| c == Cor::AguaPouca);
        let cheio = azul.mascara.ou(&agua);
        // O que está cercado de azul e é azulado.
        let (etiquetas, manchas) = azul.mascara.nao().manchas(false);
        let mut claros = vec![0usize; manchas.len() + 1];
        etiquetas.v.iter().zip(&self.o.rgb.v).filter(|(_, c)| c[2] - c[0] > 15.0).for_each(|(e, _)| claros[*e as usize] += 1);
        let (l, a) = (self.o.largura() as i32, self.o.altura() as i32);
        let poca: Vec<bool> = std::iter::once(false).chain(manchas.iter().map(|m| {
            let j = m.janela;
            j.x0 > 0 && j.y0 > 0 && j.x1 < l && j.y1 < a && m.area as f64 > 0.05 * mm * mm && claros[m.etiqueta as usize] as f64 > 0.7 * m.area as f64
        })).collect();
        let dentro = etiquetas.de(|e| poca[e as usize]).ou(&agua);
        if !dentro.v.contains(&true) {
            return;
        }
        let zona = dentro.dilatar(0.5 * grosso).e(&cheio.dilatar(1.0)).ou(&dentro);
        let (_, zonas) = zona.manchas(false);
        let etiquetas = zona.manchas(false).0;
        let grupos: Vec<Vec<Peca>> = zonas.par_iter().filter(|m| m.area as f64 > 0.1 * mm * mm).flat_map_iter(|m| {
            let forma = etiquetas.recortar(m.janela).de(|e| e == m.etiqueta);
            forma.contornos().into_iter().map(|c| {
                let pontos: Vec<Ponto> = c.iter().map(|p| [p[0] + m.janela.x0 as f64, p[1] + m.janela.y0 as f64]).collect();
                let mut anel = vetorizar(&pontos, true, &self.ajuste);
                let primeiro = Vertice::em(anel[0].p(), 0);
                anel.push(primeiro);
                anel
            }).collect::<Vec<_>>()
        }).filter_map(|anel| {
            mapa.peca_de(Objeto { codigo: "302.6".into(), tipo: Tipo::Linha, aneis: vec![anel], angulo: 0.0 }).ok().map(|p| vec![p])
        }).collect();
        mapa.escolher(&grupos, |_| 8.0);
    }

    /// Onde começa e acaba cada parte de um meridiano. Continua por baixo do que o tapa, e só se interrompe
    /// onde se vê que não está lá.
    fn seguir_meridiano(&self, x: f64, azul: &Mascara, tapado: &Mascara) -> Vec<[f64; 2]> {
        let mm = self.mm;
        let mut partes: Vec<[f64; 2]> = Vec::new();
        // Desde o último píxel azul: quantos sem nada à vista, e quantos ao todo.
        let (mut vazios, mut sem_azul) = (f64::MAX, f64::MAX);
        for y in 0..self.o.altura() {
            let y = y as f64;
            if [-1.0, 0.0, 1.0].iter().any(|d| azul.perto([x + d, y])) {
                match partes.last_mut() {
                    Some(p) if vazios < 0.35 * mm && sem_azul < 4.0 * mm => p[1] = y,
                    _ => partes.push([y, y]),
                }
                (vazios, sem_azul) = (0.0, 0.0);
            } else {
                sem_azul += 1.0;
                vazios += f64::from(u8::from(!tapado.perto([x, y])));
            }
        }
        partes.retain(|p| p[1] - p[0] > 0.5 * mm);
        partes
    }

    fn azuis(&self, superficies: &Grelha<Cor>, mapa: &mut Mapa) {
        let mm = self.mm;
        let azul = Pintura::de(self.o, superficies, Cor::Azul);
        self.margens(superficies, &azul, mapa);
        let ja = mapa.onde(|c| c[2] > 180.0 && c[0] < 60.0).dilatar(0.1 * mm);
        let mascara = azul.mascara.menos(&ja).so_manchas(true, |m| m.area as f64 >= 0.05 * mm * mm);
        let tapado = self.tapado(&[Cor::Preto, Cor::Verde, Cor::RoxoEscuro]).ou(&mapa.onde(escuro));
        let tracos = continuar(tracar(&mascara, &azul.cobertura, mm), &tapado, mm, 0.3, 1.2);
        let mut norte: Vec<[f64; 3]> = Vec::new();
        let mut agua: Vec<(Vec<&'static str>, Traco)> = Vec::new();
        for t in tracos {
            let (p, q) = (t.pontos[0], t.pontos[t.pontos.len() - 1]);
            let mut xs: Vec<f64> = t.pontos.iter().map(|p| p[0]).collect();
            xs.sort_by(f64::total_cmp);
            let dispersao = xs[xs.len() * 9 / 10] - xs[xs.len() / 10];
            let alto = (q[1] - p[1]).abs();
            if alto > 0.8 * mm && dispersao < 0.08 * mm && (q[0] - p[0]).abs() < (0.12 * mm).max(0.03 * alto) {
                norte.push([xs[xs.len() / 2], p[1].min(q[1]), p[1].max(q[1])]);
            } else if t.comprimento() > 0.6 * mm {
                agua.push((vec!["305", "306"], t));
            }
        }
        // O mesmo meridiano, interrompido por outros traços, é uma só linha.
        norte.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut meridianos: Vec<Vec<[f64; 3]>> = Vec::new();
        for n in norte {
            match meridianos.last_mut() {
                Some(m) if n[0] - m[m.len() - 1][0] < 0.12 * mm => m.push(n),
                _ => meridianos.push(vec![n]),
            }
        }
        let mut linhas = Vec::new();
        for mut m in meridianos {
            let alto: f64 = m.iter().map(|t| t[2] - t[1]).sum();
            if alto > 6.0 * mm {
                // É de certeza um meridiano: segue-se a coluna toda, e o que lá houver de azul é dele.
                let x = m.iter().map(|t| t[0] * (t[2] - t[1])).sum::<f64>() / alto;
                let partes = self.seguir_meridiano(x, &mascara, &tapado);
                agua = agua.into_iter().flat_map(|(codigos, t)| fora_da_coluna(t, x, &partes, mm).into_iter().map(move |t| (codigos.clone(), t))).collect();
                linhas.extend(partes.into_iter().map(|p| vec![Vertice::em([x, p[0]], 0), Vertice::em([x, p[1]], 0)]));
                continue;
            }
            let x = m.iter().max_by(|a, b| (a[2] - a[1]).total_cmp(&(b[2] - b[1]))).unwrap()[0];
            m.sort_by(|a, b| a[1].total_cmp(&b[1]));
            let mut partes: Vec<[f64; 2]> = Vec::new();
            for t in m {
                let livres = |de: f64, ate: f64| {
                    let n = (ate - de).max(1.0) as usize;
                    (0..n).filter(|&k| !tapado.perto([x, de + k as f64])).count() as f64
                };
                match partes.last_mut() {
                    Some(p) if t[1] - p[1] < 0.35 * mm || livres(p[1], t[1]) < 0.25 * mm => p[1] = p[1].max(t[2]),
                    _ => partes.push([t[1], t[2]]),
                }
            }
            linhas.extend(partes.into_iter().map(|p| vec![Vertice::em([x, p[0]], 0), Vertice::em([x, p[1]], 0)]));
        }
        let grupos: Vec<Vec<Peca>> = linhas.into_iter().filter_map(|anel| {
            mapa.peca_de(Objeto { codigo: "601.5".into(), tipo: Tipo::Linha, aneis: vec![anel], angulo: 0.0 }).ok().map(|p| vec![p])
        }).collect();
        mapa.escolher(&grupos, |_| 8.0);
        let liso = Procura { ajuste: Ajuste { angulo: 55.0, ..self.ajuste }, ..*self };
        liso.escolher(mapa, agua);
    }

    /// Sebes tão estreitas que não chegam a ser uma área.
    fn sebes(&self, superficies: &Grelha<Cor>, mapa: &mut Mapa) {
        let mm = self.mm;
        let verde = Pintura::de(self.o, superficies, Cor::Verde);
        // O que já está desenhado: áreas e árvores, com as orlas.
        let ja = mapa.onde(|c| c[1] > c[0] + 40.0 && c[1] > c[2] + 25.0).dilatar(0.12 * mm);
        let mascara = verde.mascara.menos(&ja).so_manchas(true, |m| m.area as f64 >= 0.1 * mm * mm);
        let tapado = self.tapado(&[Cor::Preto, Cor::Castanho, Cor::Azul]).ou(&mapa.onde(escuro));
        let lista = continuar(tracar(&mascara, &verde.cobertura, mm), &tapado, mm, 0.3, 1.0).into_iter()
            .filter(|t| {
                // Um bocado do anel de uma árvore também é um traço verde estreito, mas dobra-se; e uma risca de uma
                // trama é sempre vertical.
                let (comprido, d) = (t.comprimento(), menos(t.pontos[t.pontos.len() - 1], t.pontos[0]));
                comprido > 0.9 * mm && norma(d) > 0.85 * comprido.min(2.0 * mm) && d[0].abs() > 0.06 * d[1].abs()
            }).map(|t| (vec!["410.1", "408.3"], t)).collect();
        self.escolher(mapa, lista);
    }
}

/// O que resta de um traço de água depois de tirado o que vai ao longo de um meridiano. Só cruzá-lo não conta.
fn fora_da_coluna(t: Traco, x: f64, partes: &[[f64; 2]], mm: f64) -> Vec<Traco> {
    let n = t.pontos.len();
    let na_coluna = |k: usize| {
        let p = t.pontos[k];
        (p[0] - x).abs() < 0.14 * mm && partes.iter().any(|a| a[0] - 1.0 <= p[1] && p[1] <= a[1] + 1.0)
    };
    let (mut saida, mut inicio, mut k) = (Vec::new(), 0, 0);
    while k < n {
        let fim = (k..n).find(|&i| !na_coluna(i)).unwrap_or(n);
        if fim - k > (0.7 * mm) as usize {
            saida.push((inicio, k));
            inicio = fim;
        }
        k = fim.max(k + 1);
    }
    if saida.is_empty() {
        return vec![t];
    }
    saida.push((inicio, n));
    saida.into_iter().filter(|(a, b)| (b - a) as f64 > 0.6 * mm).map(|(a, b)| t.parte(a, b)).collect()
}

/// Traço que mostra o lado que desce: em que curva está, em que ponto dela, e o ângulo.
struct Declive {
    curva: usize,
    lugar: usize,
    angulo: f64,
}

/// O traço de declive, se o traço curto sair de lado de uma curva.
fn declive(t: &Traco, curvas: &[Traco], mm: f64) -> Option<Declive> {
    let n = t.comprimento();
    if !(0.2 * mm..0.9 * mm).contains(&n) {
        return None;
    }
    let (a, b) = (t.pontos[0], t.pontos[t.pontos.len() - 1]);
    let mut melhor: Option<(f64, Declive)> = None;
    for (base, fim) in [(a, b), (b, a)] {
        let u = unitario(menos(fim, base));
        for (curva, c) in curvas.iter().enumerate() {
            let Some((lugar, d)) = c.pontos.iter().map(|&p| norma(menos(p, base))).enumerate().min_by(|x, y| x.1.total_cmp(&y.1)) else { continue };
            if d > 0.3 * mm || lugar <= 4 || lugar + 5 >= c.pontos.len() || melhor.as_ref().is_some_and(|m| m.0 <= d) {
                continue;
            }
            let v = unitario(menos(c.pontos[lugar + 4], c.pontos[lugar - 4]));
            if escalar(u, v).abs() < 0.5 {
                melhor = Some((d, Declive { curva, lugar, angulo: u[1].atan2(u[0]) + std::f64::consts::FRAC_PI_2 }));
            }
        }
    }
    melhor.map(|m| m.1)
}
