//! Taludes de terra (104): uma linha castanha com riscos a distâncias regulares do lado que desce.

use std::collections::{HashMap, HashSet};

use mapcomposer_comum::geometria::*;

use super::tracos::{mediana, Traco};

/// Distância entre os riscos do símbolo e do primeiro risco à ponta da linha, em mm.
const PASSO: f64 = 0.75;
const PONTA: f64 = 0.1;
/// Comprimento de um risco, medido até ao eixo da linha.
const RISCO: std::ops::Range<f64> = 0.3..1.15;
/// Espessura a partir da qual é o 104.1 (0,37 mm, em vez de 0,27 mm).
const ALTO: f64 = 0.33;
/// Riscos seguidos de que se precisa para reconhecer um talude.
const MINIMO: usize = 4;

pub struct Talude {
    pub codigo: &'static str,
    /// Os riscos ficam à direita de quem segue a linha (y para baixo).
    pub linha: Traco,
    pub riscos: Vec<Traco>,
}

/// Separa os taludes dos outros traços.
pub fn separar(tracos: Vec<Traco>, mm: f64) -> (Vec<Talude>, Vec<Traco>) {
    let comprimentos: Vec<f64> = tracos.iter().map(Traco::comprimento).collect();
    let compridas: Vec<usize> = (0..tracos.len()).filter(|&i| comprimentos[i] > 1.6 * mm).collect();
    // Os riscos de cada linha e de cada lado dela: posição ao longo da linha e índice do traço.
    let mut riscos: HashMap<(usize, bool), Vec<(usize, usize)>> = HashMap::new();
    for i in (0..tracos.len()).filter(|&i| RISCO.contains(&(comprimentos[i] / mm))) {
        let p = &tracos[i].pontos;
        let (a, b) = (p[0], p[p.len() - 1]);
        let mut melhor: Option<(f64, (usize, bool), usize)> = None;
        for (base, fim) in [(a, b), (b, a)] {
            let u = unitario(menos(fim, base));
            for &j in &compridas {
                let q = &tracos[j].pontos;
                let perto = |de: Ponto| q.iter().map(|&x| norma(menos(x, de))).enumerate().min_by(|x, y| x.1.total_cmp(&y.1)).unwrap();
                let (_, d) = perto(base);
                let (k, _) = perto(p[p.len() / 2]); // junto à linha, o risco desvia-se para o nó do esqueleto
                if d > 0.35 * mm || melhor.is_some_and(|m| m.0 <= d) {
                    continue;
                }
                let v = unitario(menos(q[(k + 5).min(q.len() - 1)], q[k.saturating_sub(5)]));
                if escalar(u, v).abs() < 0.6 {
                    melhor = Some((d, (j, v[0] * u[1] - v[1] * u[0] > 0.0), k));
                }
            }
        }
        if let Some((_, linha, k)) = melhor {
            riscos.entry(linha).or_default().push((k, i));
        }
    }
    let mut ordem: Vec<_> = riscos.into_iter().filter(|r| r.1.len() >= MINIMO).collect();
    ordem.sort_by_key(|(k, r)| (std::cmp::Reverse(r.len()), *k));
    let (mut taludes, mut usados, mut restos) = (Vec::new(), HashSet::new(), Vec::new());
    for ((j, direita), mut lista) in ordem {
        if usados.contains(&j) {
            continue;
        }
        lista.sort_unstable();
        // Um traço solto mais adiante não é do talude: fica o maior grupo de riscos seguidos.
        lista = lista.chunk_by(|a, b| ((b.0 - a.0) as f64) < 2.6 * PASSO * mm).max_by_key(|g| g.len()).unwrap().to_vec();
        if lista.len() < MINIMO {
            continue;
        }
        let passos: Vec<f64> = lista.windows(2).map(|w| (w[1].0 - w[0].0) as f64 / (PASSO * mm)).collect();
        // Alguns riscos podem faltar ou estar a mais: quem confirma é o desenho.
        if !(0.7..1.35).contains(&mediana(&passos)) {
            continue;
        }
        let linha = &tracos[j];
        let n = linha.pontos.len();
        let ponta = (PONTA * mm).round() as usize;
        // Só o troço com riscos é um talude; o resto continua a ser uma curva de nível.
        let (a, b) = (lista[0].0.saturating_sub(ponta), (lista[lista.len() - 1].0 + ponta).min(n - 1));
        let mut troco = entre_riscos(linha, a, b, &lista.iter().map(|r| r.0).collect::<Vec<_>>(), (0.2 * mm) as usize);
        if !direita {
            troco.inverter();
        }
        usados.insert(j);
        usados.extend(lista.iter().map(|r| r.1));
        taludes.push(Talude {
            codigo: if troco.largura() > ALTO { "104.1" } else { "104" },
            linha: troco,
            riscos: lista.iter().map(|r| tracos[r.1].clone()).collect(),
        });
        for (de, ate) in [(0, a), (b, n - 1)] {
            if (ate - de) as f64 > 0.5 * mm {
                restos.push(linha.parte(de, ate + 1));
            }
        }
    }
    restos.extend(tracos.into_iter().enumerate().filter(|(i, _)| !usados.contains(i)).map(|t| t.1));
    (taludes, restos)
}

/// O troço da linha de a a b, direito onde cada risco puxa o eixo para o lado dele.
fn entre_riscos(linha: &Traco, a: usize, b: usize, riscos: &[usize], folga: usize) -> Traco {
    let limpo = |k: usize| riscos.iter().all(|&r| r.abs_diff(k) > folga);
    let bons: Vec<usize> = (a..=b).filter(|&k| k == a || k == b || limpo(k)).collect();
    let largura = mediana(&(a..=b).filter(|&k| limpo(k)).map(|k| linha.larguras[k]).collect::<Vec<_>>());
    let mut pontos = Vec::with_capacity(b - a + 1);
    for w in bons.windows(2) {
        let (p, q) = (linha.pontos[w[0]], linha.pontos[w[1]]);
        let n = w[1] - w[0];
        pontos.extend((0..n).map(|k| soma(p, vezes(menos(q, p), k as f64 / n as f64))));
    }
    pontos.push(linha.pontos[b]);
    Traco { larguras: vec![largura; pontos.len()], pontos, fechado: false, divisoes: Vec::new() }
}
