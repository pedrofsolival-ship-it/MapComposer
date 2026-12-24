//! Símbolos pequenos e cheios: pilares, triângulos, pedras e pontos, e as linhas feitas de pontos.

use mapcomposer_comum::escolha::Molde;
use mapcomposer_comum::geometria::*;
use mapcomposer_comum::manchas::{Grelha, Mascara};
use mapcomposer_comum::mapa::{Mapa, Peca};
use mapcomposer_comum::omap::{Objeto, Tipo};
use mapcomposer_comum::vetor::{vetorizar, Ajuste};
use rayon::prelude::*;

use crate::simbolos::{PILAR_ALONGADO, PONTO_REDONDO, TRIANGULO};

/// Uma mancha de tinta quase tão comprida como larga. Medidas em mm.
pub struct Bloco {
    pub centro: Ponto,
    pub area: f64,
    /// O menor retângulo que o cerca: centro, lados (o maior primeiro) e direção do maior.
    pub meio: Ponto,
    pub lados: [f64; 2],
    pub giro: f64,
    /// Para onde aponta, se for um triângulo.
    bico: f64,
}

impl Bloco {
    /// Que parte do retângulo está cheia: 1 num quadrado, 0,79 num disco e 0,5 num triângulo.
    pub fn cheio(&self) -> f64 {
        self.area / (self.lados[0] * self.lados[1])
    }

    fn redondo(&self) -> bool {
        self.lados[0] < 1.4 * self.lados[1]
    }
}

/// As manchas que não passam de `maior` mm, medidas com os meios-tons à volta delas.
pub fn blocos(mascara: &Mascara, cobertura: &Grelha<f32>, mm: f64, maior: f64) -> Vec<Bloco> {
    let (etiquetas, manchas) = mascara.manchas(true);
    manchas.par_iter().filter(|m| {
        let j = m.janela;
        let maximo = (maior * mm) as i32 + 1;
        j.x1 - j.x0 <= maximo && j.y1 - j.y0 <= maximo && m.area as f64 > 0.015 * mm * mm
            && j.x0 > 1 && j.y0 > 1 && j.x1 < mascara.largura as i32 - 1 && j.y1 < mascara.altura as i32 - 1
    }).filter_map(|m| {
        let j = m.janela;
        let mut pontos: Vec<(Ponto, f64)> = Vec::new();
        for y in j.y0 - 1..=j.y1 {
            for x in j.x0 - 1..=j.x1 {
                let propria = |dx: i32, dy: i32| etiquetas.em(x + dx, y + dy) == Some(m.etiqueta);
                let peso = cobertura.em(x, y).unwrap_or(0.0) as f64;
                // A orla da mancha só conta com a parte pintada; a de outras, nada.
                if peso > 0.0 && (propria(0, 0) || etiquetas.em(x, y) == Some(0) && (-1..=1).any(|dy| (-1..=1).any(|dx| propria(dx, dy)))) {
                    pontos.push(([x as f64, y as f64], if propria(0, 0) { peso } else { peso.min(0.5) }));
                }
            }
        }
        let area: f64 = pontos.iter().map(|p| p.1).sum();
        let centro = pontos.iter().fold([0.0; 2], |s, (p, w)| soma(s, vezes(*p, w / area)));
        let dentro: Vec<Ponto> = pontos.iter().filter(|p| p.1 > 0.5).map(|p| p.0).collect();
        if dentro.len() < 4 {
            return None;
        }
        let (mut melhor, mut meio, mut lados, mut giro) = (f64::MAX, centro, [0.0; 2], 0.0);
        for k in 0..45 {
            let t = (2.0 * k as f64).to_radians();
            let (u, v) = ([t.cos(), t.sin()], [-t.sin(), t.cos()]);
            let extremos = |e: Ponto| dentro.iter().map(|&p| escalar(p, e)).fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
            let ((a0, a1), (b0, b1)) = (extremos(u), extremos(v));
            let folga = u[0].abs().max(u[1].abs()); // cada píxel tem dimensão
            let (a, b) = (a1 - a0 + folga, b1 - b0 + folga);
            if a * b < melhor {
                melhor = a * b;
                meio = soma(vezes(u, (a0 + a1) / 2.0), vezes(v, (b0 + b1) / 2.0));
                (lados, giro) = if a >= b { ([a / mm, b / mm], t) } else { ([b / mm, a / mm], t + std::f64::consts::FRAC_PI_2) };
            }
        }
        // Os três bicos de um triângulo pesam mais do que os lados na soma de cubos.
        let (c, s) = pontos.iter().fold((0.0, 0.0), |(c, s), (p, w)| {
            let d = menos(*p, centro);
            let (r, t) = (norma(d).powi(3) * w, 3.0 * d[1].atan2(d[0]));
            (c + r * t.cos(), s + r * t.sin())
        });
        Some(Bloco { centro, area: area / (mm * mm), meio, lados, giro, bico: s.atan2(c) / 3.0 })
    }).collect()
}

fn ponto(codigo: &'static str, p: Ponto, angulo: f64) -> Objeto {
    Objeto { codigo: codigo.into(), tipo: Tipo::Ponto, aneis: vec![vec![Vertice::em(p, 0)]], angulo }
}

/// Um símbolo pontual, que se pode mover e, se `rodar`, também rodar.
fn molde(codigo: &'static str, p: Ponto, angulo: f64, rodar: bool) -> Molde<'static> {
    Molde {
        valores: vec![p[0], p[1], angulo],
        passos: vec![1.0, 1.0, if rodar { 0.12 } else { 0.0 }],
        fazer: Box::new(move |v| Some(ponto(codigo, [v[0], v[1]], v[2]))),
    }
}

/// Os símbolos que podem ter esta forma, do mais certo para o menos certo.
fn moldes(b: &Bloco, mm: f64) -> Vec<Molde<'static>> {
    let mut lista = Vec::new();
    let [a, c] = b.lados;
    if b.redondo() && b.area < 0.1 {
        lista.push(molde("210.3", b.centro, 0.0, false));
        return lista;
    }
    if b.redondo() && b.cheio() > 0.86 && a < 0.8 {
        lista.push(molde("522.1", b.meio, b.giro, true));
    }
    if b.redondo() && b.cheio() > 0.68 && a < 1.2 {
        lista.push(molde(PONTO_REDONDO, b.centro, 0.0, false));
        lista.push(molde("204", b.centro, 0.0, false));
        lista.push(molde("205", b.centro, 0.0, false));
        lista.push(molde("522.1", b.meio, b.giro, true));
    }
    if b.cheio() < 0.8 && b.redondo() {
        let lado = (4.0 * b.area / 3f64.sqrt()).sqrt() * mm;
        lista.push(Molde {
            valores: vec![b.centro[0], b.centro[1], b.bico, lado],
            passos: vec![1.0, 1.0, 0.1, 1.0],
            fazer: Box::new(|v| {
                let raio = v[3] / 3f64.sqrt();
                let canto = |k: usize| {
                    let t = v[2] + std::f64::consts::TAU / 3.0 * k as f64;
                    Vertice::novo(v[0] + raio * t.cos(), v[1] + raio * t.sin())
                };
                (v[3] > 1.0).then(|| Objeto { codigo: TRIANGULO.into(), tipo: Tipo::Area, aneis: vec![(0..3).map(canto).collect()], angulo: 0.0 })
            }),
        });
        lista.push(molde("207", b.centro, 0.0, false));
    }
    if b.cheio() < 0.78 && (0.13..0.45).contains(&b.area) {
        // O lado comprido do triângulo fica para o lado do centro de massa.
        let lado = [b.giro.cos(), b.giro.sin()];
        let mut u = [-lado[1], lado[0]];
        if escalar(menos(b.centro, b.meio), u) < 0.0 {
            u = vezes(u, -1.0);
        }
        for codigo in ["208.1", "208.2"] {
            lista.push(molde(codigo, b.centro, u[1].atan2(u[0]), true));
        }
    }
    if a > 1.25 * c && b.cheio() > 0.8 && (0.28..0.58).contains(&c) {
        let meio = b.meio;
        lista.push(Molde {
            valores: vec![meio[0], meio[1], b.giro, a * mm],
            passos: vec![1.0, 1.0, 0.1, 1.0],
            fazer: Box::new(|v| {
                let u = vezes([v[2].cos(), v[2].sin()], v[3] / 2.0);
                let c = [v[0], v[1]];
                Some(Objeto { codigo: PILAR_ALONGADO.into(), tipo: Tipo::Linha, aneis: vec![vec![Vertice::em(menos(c, u), 0), Vertice::em(soma(c, u), 0)]], angulo: 0.0 })
            }),
        });
    }
    lista
}

/// Junta ao mapa os símbolos cheios que se parecerem com alguma mancha.
pub fn acrescentar(lista: &[Bloco], mapa: &mut Mapa, mm: f64) {
    let (donos, todos): (Vec<usize>, Vec<Molde>) = lista.iter().enumerate().flat_map(|(i, b)| moldes(b, mm).into_iter().map(move |m| (i, m))).unzip();
    let mut grupos: Vec<Vec<Peca>> = lista.iter().map(|_| Vec::new()).collect();
    for (i, feito) in donos.into_iter().zip(mapa.afinar(&todos, 3)) {
        // A forma certa explica quase toda a mancha.
        if let Some((_, peca)) = feito.filter(|f| f.0 > 0.62 * lista[i].area * mm * mm) {
            grupos[i].push(peca);
        }
    }
    mapa.escolher(&grupos, |_| 3.0);
}

/// Linhas de pontos: símbolo, distância entre pontos e lado de cada um, em mm.
pub struct Pontilhado {
    pub codigo: &'static str,
    pub passo: [f64; 2],
    pub lado: [f64; 2],
}

/// Encadeia os pontos iguais e à mesma distância. Devolve as linhas que passam por eles.
pub fn pontilhados(lista: &[Bloco], p: &Pontilhado, cobertura: &Grelha<f32>, mm: f64) -> Vec<Objeto> {
    const MINIMO: usize = 4;
    let livres: Vec<&Bloco> = lista.iter().filter(|b| {
        b.lados[0] <= p.lado[1] && b.lados[1] >= p.lado[0] && b.lados[0] <= 1.8 * b.lados[1]
    }).collect();
    let par = |i: usize, j: usize| {
        let d = norma(menos(livres[i].centro, livres[j].centro)) / mm;
        let (a, b) = (livres[i].area, livres[j].area);
        i != j && d >= p.passo[0] && d <= p.passo[1] && a.max(b) < 2.2 * a.min(b)
    };
    let pares: Vec<Vec<usize>> = (0..livres.len()).map(|i| (0..livres.len()).filter(|&j| par(i, j)).collect()).collect();
    let mut usados = vec![false; livres.len()];
    let mut saida = Vec::new();
    for i in 0..livres.len() {
        if usados[i] {
            continue;
        }
        let mut melhor: Vec<usize> = Vec::new();
        for &j in pares[i].iter().filter(|&&j| !usados[j]) {
            let mut serie = vec![i, j];
            for _ in 0..2 {
                while let Some(c) = {
                    let (a, b) = (serie[serie.len() - 2], serie[serie.len() - 1]);
                    let u = unitario(menos(livres[b].centro, livres[a].centro));
                    pares[b].iter().copied().filter(|&c| !usados[c] && !serie.contains(&c))
                        .map(|c| (escalar(u, unitario(menos(livres[c].centro, livres[b].centro))), c))
                        .filter(|c| c.0 > 0.8).max_by(|a, b| a.0.total_cmp(&b.0)).map(|c| c.1)
                } {
                    serie.push(c);
                }
                serie.reverse();
            }
            if serie.len() > melhor.len() {
                melhor = serie;
            }
        }
        if melhor.len() < MINIMO {
            continue;
        }
        let mut pontos: Vec<Ponto> = melhor.iter().map(|&k| livres[k].centro).collect();
        let passos: Vec<f64> = pontos.windows(2).map(|w| norma(menos(w[1], w[0]))).collect();
        let medio = passos.iter().sum::<f64>() / passos.len() as f64;
        let desvio = (passos.iter().map(|d| (d - medio).powi(2)).sum::<f64>() / passos.len() as f64).sqrt();
        if desvio > 0.16 * medio + 0.3 {
            continue;
        }
        melhor.iter().for_each(|&k| usados[k] = true);
        for _ in 0..2 {
            prolongar(&mut pontos, cobertura);
            pontos.reverse();
        }
        // O símbolo conta os pontos a partir do meio do primeiro: a linha tem de o passar um pouco.
        let n = pontos.len();
        let (a, b) = (menos(pontos[0], pontos[1]), menos(pontos[n - 1], pontos[n - 2]));
        let (inicio, fim) = (soma(pontos[0], vezes(a, 0.1)), soma(pontos[n - 1], vezes(b, 0.1)));
        pontos.insert(0, inicio);
        pontos.push(fim);
        let densos: Vec<Ponto> = pontos.windows(2).flat_map(|w| {
            let k = norma(menos(w[1], w[0])).round().max(1.0) as usize;
            (0..k).map(move |i| soma(w[0], vezes(menos(w[1], w[0]), i as f64 / k as f64)))
        }).chain(pontos.last().copied()).collect();
        let anel = vetorizar(&densos, false, &Ajuste { braco: 0.6 * mm, tolerancia: 0.08 * mm, angulo: 65.0 });
        saida.push(Objeto { codigo: p.codigo.into(), tipo: Tipo::Linha, aneis: vec![anel], angulo: 0.0 });
    }
    saida
}

/// Acrescenta no fim os pontos encostados a outro traço: há tinta no sítio previsto e um intervalo antes.
fn prolongar(p: &mut Vec<Ponto>, cobertura: &Grelha<f32>) {
    for _ in 0..12 {
        let n = p.len();
        let k = n.min(4);
        let passo = vezes(menos(p[n - 1], p[n - k]), 1.0 / (k - 1) as f64);
        let (cheio, vazio) = (soma(p[n - 1], passo), soma(p[n - 1], vezes(passo, 0.5)));
        if cobertura.valor(cheio) < 0.7 || cobertura.valor(vazio) > 0.4 {
            break;
        }
        p.push(cheio);
    }
}
