//! Tramas: descobre a posição das linhas e dos pontos e a área que cada trama enche.
//!
//! O programa de desenho começa todas as tramas de um símbolo no mesmo ponto do papel. Basta
//! por isso uma fase para o mapa inteiro: com ela sabe-se onde cada linha ou ponto deve cair,
//! e vê-se um a um se lá está.

use crate::areas::vetorizar;
use crate::curvas::*;
use crate::imagem::{Grelha, Mascara};
use crate::morfologia::manchas;
use rayon::prelude::*;

/// Fase de um conjunto de posições com este período: (fase, concordância entre 0 e 1).
pub fn fase(p: &[f64], periodo: f64) -> (f64, f64) {
    let w = std::f64::consts::TAU / periodo;
    let (s, c) = p.iter().fold((0.0, 0.0), |(s, c), x| (s + (x * w).sin(), c + (x * w).cos()));
    let n = p.len().max(1) as f64;
    ((s.atan2(c) / w).rem_euclid(periodo), s.hypot(c) / n)
}

/// Passo e fase que melhor servem as posições, até 1% do passo da norma: (passo, fase, concordância).
///
/// Num mapa largo um erro de um milésimo no passo já se nota do outro lado. O resultado fica
/// num número inteiro de micrómetros, como no ficheiro.
pub fn acertar_passo(p: &[f64], passo: f64, um: f64) -> (f64, f64, f64) {
    let n = (0.01 * passo * um) as i64;
    let centro = (passo * um).round() as i64;
    (centro - n..=centro + n)
        .map(|q| {
            let q = q as f64 / um;
            let (f, c) = fase(p, q);
            // Havendo empate, fica o passo da norma.
            (q, f, c - 0.02 * (q / passo - 1.0).abs() * 100.0)
        })
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .unwrap()
}

/// Estado de um elemento da trama.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ha {
    Sim,
    Nao,
    /// Tapado por outra coisa.
    Talvez,
}

/// Troços de uma linha da trama: posições (início, fim), em píxeis, onde a tinta está presente.
///
/// `estado` diz o que há em cada posição; um intervalo tapado liga os dois lados.
fn trocos(n: usize, estado: impl Fn(usize) -> Ha, minimo: usize, salto: usize) -> Vec<(f64, f64)> {
    let mut s: Vec<(f64, f64)> = vec![];
    let (mut inicio, mut ultimo, mut faltas, mut vistos) = (None, 0, 0, 0);
    let fechar = |a: Option<usize>, b: usize, vistos: usize, s: &mut Vec<(f64, f64)>| {
        if let Some(a) = a {
            if vistos >= minimo {
                s.push((a as f64 - 0.5, b as f64 + 0.5));
            }
        }
    };
    for i in 0..n {
        match estado(i) {
            Ha::Sim => {
                if inicio.is_none() {
                    inicio = Some(i);
                    vistos = 0;
                }
                ultimo = i;
                faltas = 0;
                vistos += 1;
            }
            e => {
                if e == Ha::Nao {
                    faltas += 1;
                }
                if faltas > 0 && inicio.is_some() || inicio.is_some() && i - ultimo > salto {
                    fechar(inicio.take(), ultimo, vistos, &mut s);
                }
            }
        }
    }
    fechar(inicio, ultimo, vistos, &mut s);
    s
}

/// Área cujas linhas de trama começam e acabam nestes sítios.
///
/// Cada linha tem uma lista de troços. Entre linhas interpola-se, e o contorno passa assim
/// exatamente pela ponta de cada traço.
fn area_das_linhas(linhas: &[(f64, Vec<(f64, f64)>)], passo: f64, w: usize, h: usize, deitada: bool, a: &Ajuste) -> Vec<Vec<Anel>> {
    // Numa orla pouco inclinada as pontas avançam muito de uma fila para a outra: com um alcance
    // curto o contorno faria um degrau em cada fila.
    let alcance = if deitada { 4.0 * passo } else { passo };
    let valor = |t: &[(f64, f64)], x: f64| {
        let d = t.iter().map(|&(p, q)| (x - p).min(q - x)).fold(f64::MIN, f64::max);
        d.clamp(-alcance, alcance)
    };
    let mut g = Grelha::nova(w, h, 0f32);
    let (compr, larg) = if deitada { (w, h) } else { (h, w) };
    for j in 0..larg {
        // Linhas da trama de cada lado desta posição.
        let k = linhas.partition_point(|l| l.0 <= j as f64);
        let antes = k.checked_sub(1).map(|k| &linhas[k]);
        let depois = linhas.get(k);
        let vazia = |l: Option<&(f64, Vec<(f64, f64)>)>| l.map_or(true, |l| l.1.is_empty());
        if vazia(antes) && vazia(depois) {
            continue;
        }
        let f = antes.map_or(0.0, |l| (j as f64 - l.0) / passo).clamp(0.0, 1.0);
        for i in 0..compr {
            let v = |l: Option<&(f64, Vec<(f64, f64)>)>| l.map_or(-alcance, |l| valor(&l.1, i as f64));
            let d = v(antes) * (1.0 - f) + v(depois) * f;
            let c = (0.5 + d).clamp(0.0, 1.0) as f32;
            if c > 0.0 {
                if deitada {
                    g.por(i, j, c)
                } else {
                    g.por(j, i, c)
                }
            }
        }
    }
    vetorizar(&g, 4.0, a)
}

pub struct Riscas {
    pub fase: f64,
    pub passo: f64,
    pub areas: Vec<Vec<Anel>>,
    /// Píxeis das riscas aceites.
    pub mascara: Mascara,
}

/// Riscas verdes verticais, com este passo e esta largura.
///
/// `tapa` são os píxeis de outras cores impressas por cima. Devolve as áreas das riscas largas
/// (passo inteiro) e das densas (meio passo).
pub fn verticais(verde: &Mascara, tapa: &Mascara, passo: f64, largura: f64, um: f64, certeza: f64, a: &Ajuste) -> Option<(Riscas, Riscas)> {
    let (w, h) = (verde.w, verde.h);
    // Píxeis verdes estreitos na horizontal.
    let maximo = (largura * 2.2).ceil() as usize;
    let mut fino = Grelha::nova(w, h, false);
    // Destes, os que têm as duas beiras à vista: entre duas linhas, uma mancha cheia também parece estreita.
    let mut inteiro = Grelha::nova(w, h, false);
    for y in 0..h {
        let mut x = 0;
        while x < w {
            let mut b = x;
            while b < w && verde.em(b, y) {
                b += 1;
            }
            if b > x && b - x <= maximo {
                (x..b).for_each(|x| fino.por(x, y, true));
                let (a, d) = (x as i64, b as i64);
                if ![a - 2, a - 1, d, d + 1].iter().any(|&x| tapa.ou(x, y as i64, false)) {
                    (x..b).for_each(|x| inteiro.por(x, y, true));
                }
            }
            x = b.max(x) + 1;
        }
    }
    let altas: Vec<_> = manchas(&fino, true)
        .0
        .into_iter()
        .filter(|k| k.y1 - k.y0 + 1 >= 14 && k.x1 - k.x0 < maximo)
        .collect();
    if altas.len() < 6 {
        return None;
    }
    let centros: Vec<f64> = altas.iter().map(|k| k.pixeis.iter().map(|&p| (p as usize % w) as f64).sum::<f64>() / k.area() as f64).collect();
    let (meio, f, c) = acertar_passo(&centros, passo / 2.0, um);
    let passo = 2.0 * meio;
    if std::env::var("VER").is_ok() {
        eprintln!("riscas: {} troços, meio passo {meio:.2}, certeza {c:.2}", altas.len());
    }
    if c < certeza {
        return None;
    }
    // Cada coluna possível: onde há verde estreito nos píxeis centrais.
    let n = ((w as f64 - f) / meio) as usize + 1;
    let colunas: Vec<Vec<(f64, f64)>> = (0..n)
        .into_par_iter()
        .map(|i| {
            let x = f + i as f64 * meio;
            let (a, b) = ((x - 0.75).round() as i64, (x + 0.75).round() as i64);
            let e = |y: usize| {
                let y = y as i64;
                if (a..=b).any(|x| inteiro.ou(x, y, false)) {
                    Ha::Sim
                } else if (a..=b).any(|x| fino.ou(x, y, false)) || (a..=b).all(|x| tapa.ou(x, y, false)) {
                    Ha::Talvez
                } else {
                    Ha::Nao
                }
            };
            // A ponta encostada a uma linha não tem as beiras à vista, mas é ainda a mesma risca.
            let verde = |y: i64| (a..=b).any(|x| fino.ou(x, y, false));
            let mut t = trocos(h, e, 3, 14);
            for t in &mut t {
                while verde((t.0 - 0.5) as i64) && t.0 > 0.0 {
                    t.0 -= 1.0;
                }
                while verde((t.1 + 0.5) as i64) {
                    t.1 += 1.0;
                }
            }
            t
        })
        .collect();
    // Um troço curto, entre duas linhas que o tapam, só é de uma risca se houver outra comprida ao pé.
    let comprido = |t: &(f64, f64)| t.1 - t.0 >= 7.0;
    let perto = 0.75 * passo;
    let colunas: Vec<Vec<(f64, f64)>> = (0..n).map(|i| {
        colunas[i].iter().copied().filter(|t| comprido(t) || (i.saturating_sub(2)..=(i + 2).min(n - 1)).any(|j| {
            colunas[j].iter().any(|q| comprido(q) && q.0 < t.1 + perto && t.0 < q.1 + perto)
        })).collect()
    }).collect();
    // A paridade das riscas largas é a mais comum entre as que não têm vizinhas a meio passo.
    let junto = |i: usize, t: (f64, f64)| {
        [i.wrapping_sub(1), i + 1].iter().any(|&j| {
            colunas.get(j).is_some_and(|c| c.iter().any(|q| q.1.min(t.1) - q.0.max(t.0) > 0.5 * (t.1 - t.0).min(q.1 - q.0)))
        })
    };
    let mut soma = [0.0; 2];
    for (i, c) in colunas.iter().enumerate() {
        soma[i % 2] += c.iter().filter(|&&t| !junto(i, t)).map(|t| t.1 - t.0).sum::<f64>();
    }
    let par = (soma[1] > soma[0]) as usize;
    let (mut largas, mut densas) = (vec![], vec![]);
    for (i, c) in colunas.iter().enumerate() {
        let x = f + i as f64 * meio;
        let (d, l): (Vec<_>, Vec<_>) = c.iter().partition(|&&t| i % 2 != par || junto(i, t));
        densas.push((x, d));
        if i % 2 == par {
            largas.push((x, l));
        }
    }
    let mascara = |v: &[(f64, Vec<(f64, f64)>)]| {
        let mut m = Grelha::nova(w, h, false);
        for (x, t) in v {
            for &(p, q) in t {
                for y in p.max(0.0) as usize..=(q as usize).min(h - 1) {
                    let c = x.round() as i64;
                    for x in c - 3..=c + 3 {
                        if fino.ou(x, y as i64, false) {
                            m.por(x as usize, y, true);
                        }
                    }
                }
            }
        }
        m
    };
    let feito = |v: Vec<(f64, Vec<(f64, f64)>)>, passo: f64, fase: f64| Riscas {
        fase: fase.rem_euclid(passo),
        passo,
        mascara: mascara(&v),
        areas: area_das_linhas(&v, passo, w, h, false, a),
    };
    Some((feito(largas, passo, f + par as f64 * meio), feito(densas, meio, f)))
}

/// Linhas horizontais seguidas, com este passo e esta largura: os pântanos sem falhas.
///
/// Os traços soltos, com menos do que o comprimento mínimo, não contam: são de outro pântano.
pub fn horizontais(tinta: &Mascara, tapa: &Mascara, passo: f64, largura: f64, minimo: f64, um: f64, a: &Ajuste) -> Option<Riscas> {
    let (w, h) = (tinta.w, tinta.h);
    let deitar = |m: &Mascara| {
        let mut t = Grelha::nova(m.h, m.w, false);
        for y in 0..m.h {
            for x in 0..m.w {
                t.v[x * m.h + y] = m.v[y * m.w + x];
            }
        }
        t
    };
    // Só interessam os traços com mais ou menos esta largura.
    let mut certos = tinta.clone();
    for x in 0..w {
        let mut y = 0;
        while y < h {
            let b = y + (y..h).take_while(|&y| tinta.em(x, y)).count();
            let preso = |y: i64| tapa.ou(x as i64, y, false);
            let n = (b - y) as f64;
            if n > 1.7 * largura + 1.0 || n < 0.6 * largura - 0.5 && !preso(y as i64 - 1) && !preso(b as i64) {
                (y..b).for_each(|y| certos.por(x, y, false));
            }
            y = b + 1;
        }
    }
    let tinta = &certos;
    let mut linhas = Grelha::nova(w, h, false);
    for y in 0..h {
        let mut x = 0;
        while x < w {
            let b = x + (x..w).take_while(|&x| tinta.em(x, y)).count();
            let preso = |x: i64| (-2..=2).any(|d| tapa.ou(x + d, y as i64, false));
            if (b - x) as f64 >= minimo || b > x + 3 && (preso(x as i64) || preso(b as i64)) {
                (x..b).for_each(|x| linhas.por(x, y, true));
            }
            x = b + 1;
        }
    }
    let r = verticais(&deitar(&linhas), &deitar(tapa), 2.0 * passo, largura, um, 0.45, a)?.1;
    let areas = r.areas.into_iter().map(|a| a.into_iter().map(|a| {
        a.into_iter().rev().map(|v| No { p: [v.p[1], v.p[0]], m: v.m }).collect()
    }).collect()).collect();
    Some(Riscas { mascara: deitar(&r.mascara), areas, ..r })
}

pub struct Pantano {
    /// Fase das filas e fase dos traços nas filas pares e ímpares.
    pub fila: f64,
    pub ao_longo: [f64; 2],
    pub passo: f64,
    pub distancia: f64,
    pub areas: Vec<Vec<Anel>>,
    pub mascara: Mascara,
}

/// Alinha as pontas das filas com as das filas vizinhas, dentro da folga de cada uma.
///
/// Só se sabe ao certo onde a orla corta um traço; num intervalo entre traços pode passar em
/// qualquer sítio, e o mais provável é que siga a direito.
fn endireitar(linhas: &mut [(f64, Vec<(f64, f64)>)], folgas: &[Vec<(f64, f64)>], perto: f64) {
    let certas = linhas.to_vec();
    let ponta = |t: &(f64, f64), fim: bool| if fim { t.1 } else { t.0 };
    for _ in 0..60 {
        let antes = linhas.to_vec();
        for i in 1..linhas.len().saturating_sub(1) {
            for (j, folga) in folgas[i].iter().enumerate() {
                for fim in [false, true] {
                    let x = ponta(&antes[i].1[j], fim);
                    let vizinha = |k: usize| {
                        let d = antes[k].1.iter().map(|t| ponta(t, fim)).min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs()));
                        d.filter(|v| (v - x).abs() < perto)
                    };
                    let (Some(a), Some(b)) = (vizinha(i - 1), vizinha(i + 1)) else { continue };
                    let (c, f) = (ponta(&certas[i].1[j], fim), ponta(folga, fim));
                    let novo = ((a + b) / 2.0).clamp(c - f, c + f);
                    let t = &mut linhas[i].1[j];
                    *(if fim { &mut t.1 } else { &mut t.0 }) = novo;
                }
            }
        }
    }
}

/// Pântano indistinto: filas de traços azuis desencontrados.
pub fn pantano(azul: &Mascara, tapa: &Mascara, passo: f64, traco: f64, distancia: f64, largura: f64, um: f64, a: &Ajuste) -> Option<Pantano> {
    let (w, h) = (azul.w, azul.h);
    let c: Vec<_> = manchas(azul, true)
        .0
        .into_iter()
        .filter(|k| k.y1 - k.y0 < (largura + 2.0) as usize && k.x1 - k.x0 >= 7 && ((k.x1 - k.x0) as f64) < traco * 1.3)
        .collect();
    if c.len() < 8 {
        return None;
    }
    let media = |k: &crate::morfologia::Mancha, f: &dyn Fn(usize) -> f64| k.pixeis.iter().map(|&p| f(p as usize)).sum::<f64>() / k.area() as f64;
    let ys: Vec<f64> = c.iter().map(|k| media(k, &|p| (p / w) as f64)).collect();
    let (passo, f, conc) = acertar_passo(&ys, passo, um);
    if conc < 0.6 {
        return None;
    }
    let mut ao_longo = [0.0; 2];
    let mut distancia = distancia;
    for (par, fase_x) in ao_longo.iter_mut().enumerate() {
        let xs: Vec<f64> = c
            .iter()
            .zip(&ys)
            .filter(|(k, &y)| {
                ((y - f) / passo).round() as i64 % 2 == par as i64 && ((k.x1 - k.x0 + 1) as f64 - traco).abs() < 1.6
            })
            .map(|(k, _)| media(k, &|p| (p % w) as f64))
            .collect();
        let (g, conc) = if par == 0 {
            let q = acertar_passo(&xs, distancia, um);
            // Um número par de micrómetros: as duas filas ficam desencontradas exatamente meio
            // passo, a única disposição que o formato OCAD sabe guardar.
            distancia = 2.0 * (q.0 * um / 2.0).round() / um;
            fase(&xs, distancia)
        } else {
            fase(&xs, distancia)
        };
        if xs.len() < 3 || conc < 0.6 {
            return None;
        }
        *fase_x = g;
    }
    let meio = distancia / 2.0;
    let desvio = (ao_longo[1] - ao_longo[0]).rem_euclid(distancia) - meio;
    if desvio.abs() < 1.5 {
        ao_longo[0] = ((ao_longo[0] + desvio / 2.0) * um).round() / um;
        ao_longo[1] = ao_longo[0] + meio;
    }
    let n = ((h as f64 - f) / passo) as usize + 1;
    let (mut linhas, folgas): (Vec<(f64, Vec<(f64, f64)>)>, Vec<Vec<(f64, f64)>>) = (0..n)
        .into_par_iter()
        .map(|i| {
            let y = f + i as f64 * passo;
            let c = y.round() as i64;
            let g = ao_longo[i % 2];
            let e = |x: usize| {
                let d = (x as f64 - g + distancia / 2.0).rem_euclid(distancia) - distancia / 2.0;
                // Um traço tem azul no eixo e nenhum por cima nem por baixo.
                let eixo = azul.ou(x as i64, c, false);
                let grosso = [-4, 4].iter().any(|&d| azul.ou(x as i64, c + d, false));
                if d.abs() > distancia / 2.0 - 1.0 && eixo {
                    // Azul a meio do intervalo: é uma linha, não um traço.
                    Ha::Nao
                } else if d.abs() > traco / 2.0 - 2.0 {
                    Ha::Talvez
                } else if eixo && !grosso {
                    Ha::Sim
                } else if eixo || tapa.ou(x as i64, c, false) {
                    Ha::Talvez
                } else {
                    Ha::Nao
                }
            };
            let mut t = trocos(w, e, 3, (distancia * 1.6) as usize);
            let mut folgas = vec![(0.5, 0.5); t.len()];
            for (q, livre) in t.iter_mut().zip(&mut folgas) {
                // A ponta de um traço inteiro fica a meio do intervalo seguinte.
                let folga = (distancia - traco) / 2.0;
                let inteiro = |x: f64, s: f64| {
                    let d = (x - g + distancia / 2.0).rem_euclid(distancia) - distancia / 2.0;
                    d * s > traco / 2.0 - 2.6
                };
                if inteiro(q.0, -1.0) {
                    q.0 -= folga + 1.0;
                    livre.0 = folga - 0.5;
                }
                if inteiro(q.1, 1.0) {
                    q.1 += folga + 1.0;
                    livre.1 = folga - 0.5;
                }
            }
            ((y, t), folgas)
        })
        .unzip();
    endireitar(&mut linhas, &folgas, distancia);
    let mut m = Grelha::nova(w, h, false);
    for (y, t) in &linhas {
        for &(p, q) in t {
            for x in p.max(0.0) as usize..=(q as usize).min(w - 1) {
                for y in y.round() as i64 - 2..=y.round() as i64 + 2 {
                    if azul.ou(x as i64, y, false) {
                        m.por(x, y as usize, true);
                    }
                }
            }
        }
    }
    Some(Pantano { fila: f, passo, distancia, ao_longo, areas: area_das_linhas(&linhas, passo, w, h, true, a), mascara: m })
}

pub struct Pontos {
    pub passo: f64,
    /// Fases nos dois eixos a 45 graus: ao longo (x+y) e de través (y-x).
    pub fase: (f64, f64),
    pub raio: f64,
    /// Nós da malha: posição e presença.
    pub nos: Vec<(P, Ha)>,
}

/// Malha de pontos de uma cor sobre outra, a 45 graus.
pub fn pontos(ponto: &Mascara, base: &Mascara, tapa: &Mascara, passo: f64, raio: f64, um: f64) -> Option<Pontos> {
    let r2 = std::f64::consts::SQRT_2;
    let (w, h) = (ponto.w, ponto.h);
    let area = std::f64::consts::PI * raio * raio;
    let c: Vec<P> = manchas(ponto, false)
        .0
        .into_iter()
        .filter(|k| {
            let (a, b) = (k.x1 - k.x0 + 1, k.y1 - k.y0 + 1);
            let cx = (k.x0 + k.x1) as i64 / 2;
            (k.area() as f64 - area).abs() < 0.25 * area
                && a.abs_diff(b) <= 1
                && (a as f64 - 2.0 * raio).abs() < 2.0
                && [k.y0 as i64 - 2, k.y1 as i64 + 2].iter().any(|&y| base.ou(cx, y, false))
        })
        .map(|k| {
            let n = k.area() as f64;
            let s = k.pixeis.iter().fold([0.0, 0.0], |s, &p| [s[0] + (p as usize % w) as f64, s[1] + (p as usize / w) as f64]);
            [s[0] / n, s[1] / n]
        })
        .collect();
    if c.len() < 6 {
        return None;
    }
    let (passo, fu, a) = acertar_passo(&c.iter().map(|p| (p[0] + p[1]) / r2).collect::<Vec<_>>(), passo, um);
    let (fv, b) = fase(&c.iter().map(|p| (p[1] - p[0]) / r2).collect::<Vec<_>>(), passo);
    if a.min(b) < 0.55 {
        return None;
    }
    let (mut nos, mut margem) = (vec![], vec![]);
    let n = ((w + h) as f64 / r2 / passo) as i64 + 2;
    for i in -1..n {
        for j in -n..n {
            let (u, v) = (fu + i as f64 * passo, fv + j as f64 * passo);
            let p = [(u - v) / r2, (u + v) / r2];
            if p[0] < 0.0 || p[1] < 0.0 || p[0] >= w as f64 || p[1] >= h as f64 {
                continue;
            }
            let (mut dentro, mut livres, mut total) = (0, 0, 0);
            let (mut orla, mut orla_livre) = (0, 0);
            let r = raio.ceil() as i64 + 3;
            let (cx, cy) = (p[0].round() as i64, p[1].round() as i64);
            for y in cy - r..=cy + r {
                for x in cx - r..=cx + r {
                    let d = dist([x as f64, y as f64], p);
                    let t = tapa.ou(x, y, false);
                    if d < raio - 1.0 {
                        total += 1;
                        livres += !t as i32;
                        dentro += ponto.ou(x, y, false) as i32;
                    } else if d > raio + 1.0 && d < raio + 2.6 && !t {
                        orla_livre += 1;
                        orla += base.ou(x, y, false) as i32;
                    }
                }
            }
            // Só interessam os nós que tocam na cor de fundo.
            if orla == 0 {
                continue;
            }
            let cheio = dentro * 100 >= livres * 85;
            let e = if livres * 5 < total || orla_livre == 0 {
                Ha::Talvez
            } else if dentro * 10 < livres * 6 {
                Ha::Nao
            } else if cheio && orla * 100 >= orla_livre * 45 {
                Ha::Sim
            } else {
                Ha::Talvez
            };
            // Um ponto na margem da área confunde-se com o papel: decidem os vizinhos.
            margem.push(e == Ha::Talvez && cheio && orla * 10 >= orla_livre);
            nos.push((p, e));
        }
    }
    let certos: Vec<(P, Ha)> = nos.iter().copied().filter(|n| n.1 != Ha::Talvez).collect();
    for (n, m) in nos.iter_mut().zip(&margem) {
        let perto = |e: Ha| certos.iter().filter(|c| c.1 == e && dist(c.0, n.0) < 1.5 * passo).count();
        if *m && perto(Ha::Sim) > perto(Ha::Nao) {
            n.1 = Ha::Sim;
        }
    }
    Some(Pontos { passo, fase: (fu, fv), raio, nos })
}

impl Pontos {
    /// Nó da malha mais próximo de uma posição.
    pub fn no(&self, p: P) -> (i64, i64) {
        let r2 = std::f64::consts::SQRT_2;
        (
            (((p[0] + p[1]) / r2 - self.fase.0) / self.passo).round() as i64,
            (((p[1] - p[0]) / r2 - self.fase.1) / self.passo).round() as i64,
        )
    }
}

/// Fase de riscas a direito em qualquer direção, pelos píxeis da tinta.
pub fn fase_das_riscas(m: &Mascara, angulo: f64, passo: f64, um: f64) -> (f64, f64, f64) {
    let (s, c) = angulo.sin_cos();
    let v: Vec<f64> = (0..m.v.len()).filter(|&i| m.v[i]).map(|i| (i / m.w) as f64 * c - (i % m.w) as f64 * s).collect();
    acertar_passo(&v, passo, um)
}
