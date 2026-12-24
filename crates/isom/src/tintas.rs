//! Que tinta há em cada píxel, com os meios-tons das orlas.
//!
//! Cada píxel de uma orla é uma mistura de duas tintas vizinhas. Guardam-se as duas e a parte
//! de cada uma, para que os contornos se possam traçar com precisão inferior ao píxel.

use crate::imagem::{Cor, Grelha, Imagem, Mascara};
use crate::morfologia::distancias;
use rayon::prelude::*;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(u8)]
pub enum Tinta {
    Branco,
    Amarelo50,
    Amarelo,
    Verde30,
    Verde60,
    Verde,
    Interdita,
    Castanho50,
    Azul70,
    Azul,
    Castanho,
    Roxo,
    Preto,
}
use Tinta::*;

pub const TINTAS: [Tinta; 13] =
    [Branco, Amarelo50, Amarelo, Verde30, Verde60, Verde, Interdita, Castanho50, Azul70, Azul, Castanho, Roxo, Preto];

/// Cores medidas numa exportação digital com símbolos ISOM.
const MEDIDAS: [Cor; 13] = [
    [255, 255, 255],
    [255, 215, 156],
    [251, 185, 83],
    [201, 225, 182],
    [144, 196, 129],
    [52, 165, 64],
    [169, 157, 54],
    [225, 167, 125],
    [64, 178, 222],
    [0, 159, 214],
    [186, 94, 47],
    [171, 72, 140],
    [0, 0, 0],
];

/// Desvio aceite para um píxel ser só desta tinta. Num traço fino o avivamento da imagem escurece-a.
fn folga(t: Tinta) -> i32 {
    match t {
        Azul | Roxo | Verde => 34,
        Castanho => 48,
        Preto => 70,
        _ => 12,
    }
}

/// Uma mistura de duas tintas pode imitar estas cores, mas nunca numa zona lisa.
fn so_lisa(t: Tinta) -> bool {
    !matches!(t, Verde | Azul | Castanho | Roxo | Preto)
}

pub type Paleta = [Cor; 13];

fn desvio(a: Cor, b: Cor) -> i32 {
    (0..3).map(|k| (a[k] as i32 - b[k] as i32).abs()).max().unwrap()
}

fn luz(c: Cor) -> f32 {
    c.iter().map(|&v| v as f32).sum()
}

/// Troca cada cor medida pela cor mais frequente da imagem que lhe seja próxima.
pub fn ajustar_paleta(i: &Imagem) -> Paleta {
    let mut conta: HashMap<Cor, usize> = HashMap::new();
    // Só contam as zonas lisas: a cor de uma orla não é a de nenhuma tinta.
    for y in 1..i.h - 1 {
        for x in 1..i.w - 1 {
            let c = i.em(x, y);
            if [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)].iter().all(|&(a, b)| i.em(a, b) == c) {
                *conta.entry(c).or_default() += 1;
            }
        }
    }
    let mut frequentes: Vec<(Cor, usize)> =
        conta.into_iter().filter(|&(_, n)| n as f64 > 2e-4 * i.v.len() as f64).collect();
    frequentes.sort_by_key(|&(c, n)| (std::cmp::Reverse(n), c));
    let mut p = MEDIDAS;
    for (k, cor) in MEDIDAS.iter().enumerate() {
        let propria = |c: Cor| {
            let d = desvio(c, *cor);
            d <= 30 && MEDIDAS.iter().enumerate().all(|(j, m)| j == k || desvio(c, *m) > d)
        };
        if let Some(&(c, _)) = frequentes.iter().find(|&&(c, _)| propria(c)) {
            p[k] = c;
        }
    }
    p
}

const VAZIO: u8 = 255;

pub struct Tintas {
    /// A tinta que mais cobre cada píxel.
    pub classe: Grelha<u8>,
    pub outra: Grelha<u8>,
    /// Quanto cobre a segunda tinta, até metade.
    pub parte: Grelha<f32>,
    pub paleta: Paleta,
}

impl Tintas {
    pub fn mascara(&self, t: &[Tinta]) -> Mascara {
        self.classe.mapa(|c| t.iter().any(|&x| x as u8 == c))
    }

    /// Parte de cada píxel coberta por alguma destas tintas.
    pub fn cobertura(&self, t: &[Tinta]) -> Grelha<f32> {
        let e = |c: u8| t.iter().any(|&x| x as u8 == c);
        let v = (0..self.classe.v.len())
            .into_par_iter()
            .map(|i| match (e(self.classe.v[i]), e(self.outra.v[i])) {
                (true, true) => 1.0,
                (true, false) => 1.0 - self.parte.v[i],
                (false, true) => self.parte.v[i],
                _ => 0.0,
            })
            .collect();
        Grelha { w: self.classe.w, h: self.classe.h, v }
    }

    pub fn separar(img: &Imagem) -> Tintas {
        let paleta = ajustar_paleta(img);
        let (w, h) = (img.w, img.h);
        // Zonas lisas de cada cor de área: o píxel e quase todos os vizinhos.
        let perto: Vec<Grelha<bool>> =
            TINTAS.par_iter().map(|&t| img.mapa(|c| desvio(c, paleta[t as usize]) <= folga(t))).collect();
        let lisas: Vec<Option<Grelha<bool>>> = TINTAS
            .par_iter()
            .map(|&t| {
                if !so_lisa(t) {
                    return None;
                }
                let p = &perto[t as usize];
                let mut cheio = Grelha::nova(w, h, false);
                for y in 0..h {
                    for x in 0..w {
                        if p.em(x, y) {
                            let n = vizinhos(x, y).filter(|&(a, b)| p.ou(a, b, true)).count();
                            cheio.por(x, y, n >= 7);
                        }
                    }
                }
                Some(cheio)
            })
            .collect();
        let certos: Vec<u8> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let mut melhor = (i32::MAX, VAZIO);
                for t in TINTAS {
                    if !perto[t as usize].v[i] {
                        continue;
                    }
                    if let Some(l) = &lisas[t as usize] {
                        let exata = desvio(img.v[i], paleta[t as usize]) <= 4;
                        if !exata && !vizinhos(x, y).any(|(a, b)| l.ou(a, b, false)) {
                            continue;
                        }
                    }
                    let d = desvio(img.v[i], paleta[t as usize]);
                    // A orla de um traço preto sobre amarelo parece castanha.
                    let orla = |&f: &Tinta| {
                        let q = |a: i64, b: i64| perto[f as usize].ou(a, b, false);
                        let escuro = 1.0 - luz(img.v[i]) / luz(paleta[f as usize]);
                        let m = paleta[f as usize].map(|v| (v as f32 * (1.0 - escuro)).round() as u8);
                        desvio(m, img.v[i]) <= 14 && vizinhos(x, y).any(|(a, b)| q(a, b))
                    };
                    if t == Castanho
                        && d > 20
                        && vizinhos(x, y).any(|(a, b)| perto[Preto as usize].ou(a, b, false))
                        && [Amarelo, Amarelo50, Castanho50].iter().any(orla)
                    {
                        continue;
                    }
                    if d < melhor.0 {
                        melhor = (d, t as u8);
                    }
                }
                melhor.1
            })
            .collect();
        let certos = Grelha { w, h, v: certos };
        // Os restantes são misturas de duas tintas que estejam perto.
        let c = paleta.map(|p| p.map(|v| v as f32));
        let mistura: Vec<(u8, u8, f32)> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                if certos.v[i] != VAZIO {
                    return (certos.v[i], certos.v[i], 0.0);
                }
                let (x, y) = ((i % w) as i64, (i / w) as i64);
                let mut ha = [false; 14];
                for b in -2..=2 {
                    for a in -2..=2 {
                        let q = certos.ou(x + a, y + b, VAZIO);
                        if q != VAZIO {
                            ha[q as usize] = true;
                        }
                    }
                }
                let p = img.v[i].map(|v| v as f32);
                let mut melhor = (f32::MAX, VAZIO, VAZIO, 0.0);
                for a in 0..13 {
                    for b in a + 1..13 {
                        if !ha[a] || !ha[b] {
                            continue;
                        }
                        let v = [0, 1, 2].map(|k| c[b][k] - c[a][k]);
                        let d = [0, 1, 2].map(|k| p[k] - c[a][k]);
                        let n: f32 = v.iter().map(|x| x * x).sum();
                        let f = (d.iter().zip(&v).map(|(x, y)| x * y).sum::<f32>() / n).clamp(0.0, 1.0);
                        let fora = (0..3).map(|k| (d[k] - f * v[k]).abs()).fold(0.0, f32::max);
                        if fora < melhor.0 {
                            melhor = (fora, a as u8, b as u8, f);
                        }
                    }
                }
                let (_, a, b, f) = melhor;
                if f > 0.5 {
                    (b, a, 1.0 - f)
                } else {
                    (a, b, f)
                }
            })
            .collect();
        let mut classe = Grelha { w, h, v: mistura.iter().map(|m| m.0).collect::<Vec<_>>() };
        let mut outra = Grelha { w, h, v: mistura.iter().map(|m| m.1).collect::<Vec<_>>() };
        let parte = Grelha { w, h, v: mistura.iter().map(|m| m.2).collect::<Vec<_>>() };
        let sabidos = classe.mapa(|c| c != VAZIO);
        let (_, q) = distancias(&sabidos);
        for i in 0..w * h {
            if !sabidos.v[i] && q.v[i] != u32::MAX {
                classe.v[i] = classe.v[q.v[i] as usize];
                outra.v[i] = classe.v[i];
            }
        }
        Tintas { classe, outra, parte, paleta }
    }
}

fn vizinhos(x: usize, y: usize) -> impl Iterator<Item = (i64, i64)> {
    (-1..=1).flat_map(move |b| (-1..=1).map(move |a| (x as i64 + a, y as i64 + b)))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn orla_de_um_traco() {
        // Traço preto sobre amarelo com uma coluna a 25% de preto.
        let mut i = Grelha::nova(30, 12, MEDIDAS[Amarelo as usize]);
        for y in 0..12 {
            for x in 10..14 {
                i.por(x, y, [0, 0, 0]);
            }
            i.por(14, y, [188, 139, 62]);
        }
        let t = Tintas::separar(&i);
        let c = t.cobertura(&[Preto]);
        assert_eq!(c.em(12, 6), 1.0);
        assert!((c.em(14, 6) - 0.25).abs() < 0.02);
        assert_eq!(c.em(20, 6), 0.0);
        assert_eq!(t.classe.em(14, 6), Amarelo as u8);
    }
}
