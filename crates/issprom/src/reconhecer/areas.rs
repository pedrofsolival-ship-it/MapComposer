//! As áreas: cada píxel fica com uma cor, mesmo por baixo dos traços, e cada mancha dá um polígono.

use mapcomposer_comum::geometria::*;
use mapcomposer_comum::manchas::{Grelha, Mascara};
use mapcomposer_comum::vetor::{cruzamento, reta, vetorizar, Ajuste};
use rayon::prelude::*;

use super::cores::Cor::{self, *};

/// Da cor impressa por cima para a de baixo, com o símbolo da área.
const ORDEM: [(Cor, &str); 17] = [
    (Roxo, "714"), (Edificio, "521"), (Cobertura, "522"), (Transito, "501.11"), (Pavimento, "501.5"), (Agua, "301.3"),
    (Azul, "301.1"), (AguaPouca, "302.1"), (Rocha, "214"), (Interdita, "520"), (VerdeEscuro, "411"), (Verde, "410"),
    (Verde60, "408"), (Verde30, "406"), (TerrenoAberto, "401"), (TerrenoIrregular, "403"), (Branco, "405"),
];

/// A cor da área em cada píxel. `escondido`: onde há símbolos que não deixam ver a área.
pub fn mapa_de_areas(cores: &Grelha<Cor>, escondido: &Mascara, mm: f64) -> Grelha<Cor> {
    let mut mapa = Grelha::nova(cores.largura, cores.altura, Preto);
    // Do que fica quase todo debaixo de um símbolo só se veem bocadinhos.
    let junto = escondido.dilatar(2.0);
    let partes: Vec<Mascara> = ORDEM.par_iter().map(|&(cor, _)| {
        let mut m = cores.com(escondido, |c, e| c == cor && !e);
        if cor.de_traco() {
            m = m.abrir(0.25 * mm).dilatar(1.5).e(&m); // o que é estreito é um traço
        }
        // Os meios-tons entre duas cores fazem fios com um ou dois píxeis.
        let m = if cor.de_traco() { m.abrir(0.06 * mm) } else { m.abrir(0.06 * mm).ou(&m.e(&junto)) };
        let minimo = mm * mm * match cor {
            Edificio | Cobertura | Interdita => 0.05,
            Branco => 0.08,
            Rocha => 0.4,
            _ => 0.12,
        };
        let (etiquetas, manchas) = m.manchas(false);
        let mut a_vista = vec![0usize; manchas.len() + 1];
        etiquetas.v.iter().zip(&junto.v).filter(|(_, j)| **j).for_each(|(e, _)| a_vista[*e as usize] += 1);
        let fica: Vec<bool> = std::iter::once(false).chain(manchas.iter().map(|m| {
            let minimo = if a_vista[m.etiqueta as usize] > 2 { 0.012 * mm * mm } else { minimo };
            m.area as f64 >= minimo
        })).collect();
        etiquetas.de(|e| fica[e as usize])
    }).collect();
    for (m, (cor, _)) in partes.iter().zip(ORDEM) {
        mapa.v.par_iter_mut().zip(&m.v).filter(|(_, m)| **m).for_each(|(c, _)| *c = cor);
    }
    let falta = mapa.de(|c| c == Preto);
    if falta.v.iter().all(|&f| f) { mapa.de(|_| Branco) } else { mapa.preencher(&falta) }
}

/// Os polígonos, de baixo para cima: símbolo e anéis, com o de fora primeiro.
pub fn extrair_areas(mapa: &Grelha<Cor>, escondido: &Mascara, mm: f64) -> Vec<(&'static str, Vec<Anel>)> {
    let ajuste = Ajuste { braco: 0.36 * mm, tolerancia: 0.045 * mm, angulo: 38.0 };
    // As cores de baixo continuam um pouco por baixo das de cima, para não ficarem frestas.
    let mut acima = Grelha::nova(mapa.largura, mapa.altura, false);
    let mascaras: Vec<Mascara> = ORDEM.iter().map(|&(cor, _)| {
        let propria = mapa.de(|c| c == cor);
        // As que têm contorno acabam no limite certo: ele também se desenharia por cima das outras.
        let inteira = if matches!(cor, Branco | Edificio | Cobertura | Roxo) { propria.clone() } else { propria.ou(&propria.dilatar(0.15 * mm).e(&acima)) };
        acima = acima.ou(&propria);
        inteira
    }).collect();
    mascaras.par_iter().zip(ORDEM).rev().flat_map_iter(|(m, (_, codigo))| {
        poligonos(m, escondido, mm, &ajuste).into_iter().map(move |p| (codigo, p))
    }).collect()
}

fn poligonos(mascara: &Mascara, escondido: &Mascara, mm: f64, ajuste: &Ajuste) -> Vec<Vec<Anel>> {
    let limpa = mascara.tapar(|b| (b.area as f64) < 0.05 * mm * mm);
    let (_, manchas) = limpa.manchas(false);
    let etiquetas = limpa.manchas(false).0;
    manchas.par_iter().filter(|m| m.area as f64 >= 0.05 * mm * mm).filter_map(|m| {
        let j = m.janela;
        let forma = etiquetas.recortar(j).de(|e| e == m.etiqueta);
        let mut aneis: Vec<(f64, Anel)> = forma.contornos().iter().map(|c| {
            let pontos: Vec<Ponto> = c.iter().map(|p| [p[0] + j.x0 as f64, p[1] + j.y0 as f64]).collect();
            let pontos = continuar_por_baixo(pontos, escondido, mm);
            (area(&pontos).abs(), vetorizar(&pontos, true, ajuste))
        }).filter(|(a, anel)| *a > 0.03 * mm * mm && vertices(anel).len() >= if anel.iter().any(|v| v.curvo()) { 2 } else { 3 }).collect();
        aneis.sort_by(|a, b| b.0.total_cmp(&a.0));
        (!aneis.is_empty()).then(|| aneis.into_iter().map(|a| a.1).collect())
    }).collect()
}

/// Onde uma árvore tapa o contorno, os lados que se veem continuam a direito até se cruzarem.
fn continuar_por_baixo(mut p: Vec<Ponto>, escondido: &Mascara, mm: f64) -> Vec<Ponto> {
    let tapado = |q: Ponto| escondido.em(q[0].round() as i32, q[1].round() as i32).unwrap_or(false);
    let n = p.len();
    // Começa-se num ponto à vista, para nenhum troço tapado passar pelo fim da lista.
    let Some(inicio) = (0..n).find(|&k| !tapado(p[k]) && tapado(p[(k + n - 1) % n])) else { return p };
    p.rotate_left(inicio);
    let mut trocos: Vec<(usize, usize)> = Vec::new();
    for (k, &q) in p.iter().enumerate() {
        if tapado(q) {
            match trocos.last_mut() {
                // Um ponto ou dois à vista entre dois troços não chegam para saber a direção.
                Some(t) if k - t.1 <= (0.12 * mm) as usize + 1 => t.1 = k + 1,
                _ => trocos.push((k, k + 1)),
            }
        }
    }
    let braco = (0.5 * mm) as usize;
    let mut saida: Vec<Ponto> = Vec::with_capacity(n);
    let mut feito = 0;
    for (i, &(a, b)) in trocos.iter().enumerate() {
        saida.extend(&p[feito..a]);
        feito = b;
        let antes = &p[if i > 0 { trocos[i - 1].1 } else { 0 }.max(a.saturating_sub(braco))..a];
        let depois = &p[b..trocos.get(i + 1).map_or(n, |t| t.0).min(b + braco)];
        let lado = |q: &[Ponto]| (q.len() >= 4).then(|| reta(q)).filter(|r| r.2 < 1.2).map(|r| (r.0, r.1));
        let (Some(r), Some(s)) = (lado(antes), lado(depois)) else {
            saida.extend(&p[a..b]);
            continue;
        };
        let (de, ate) = (antes[antes.len() - 1], depois[0]);
        let quina = cruzamento(r, s).filter(|&x| {
            escalar(menos(x, de), r.1) > -1.5 && escalar(menos(ate, x), s.1) > -1.5 && escondido.em(x[0].round() as i32, x[1].round() as i32).unwrap_or(true)
        });
        // Sem cruzamento à vista, só se vai a direito se os dois lados forem o mesmo.
        let mesmo = escalar(r.1, s.1) > 0.97 && escalar(unitario(menos(ate, de)), r.1) > 0.97;
        match quina {
            Some(x) => [(de, x), (x, ate)].into_iter().for_each(|(p, q)| saida.extend(a_direito(p, q))),
            None if mesmo => saida.extend(a_direito(de, ate)),
            None => saida.extend(&p[a..b]),
        }
    }
    saida.extend(&p[feito..]);
    saida
}

/// Pontos de p a q, sem os extremos, a um píxel uns dos outros.
fn a_direito(p: Ponto, q: Ponto) -> impl Iterator<Item = Ponto> {
    let n = norma(menos(q, p)).round().max(1.0) as usize;
    (1..n).map(move |k| soma(p, vezes(menos(q, p), k as f64 / n as f64)))
}

fn area(p: &[Ponto]) -> f64 {
    (0..p.len()).map(|i| { let q = p[(i + 1) % p.len()]; p[i][0] * q[1] - q[0] * p[i][1] }).sum::<f64>() / 2.0
}
