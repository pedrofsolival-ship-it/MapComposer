//! Operações sobre máscaras: distâncias, aberturas, manchas e esqueletos.

use crate::imagem::{Grelha, Mascara};
use rayon::prelude::*;

/// Distância (ao quadrado) de cada píxel ao verdadeiro mais próximo, e o índice dele.
pub fn distancias(m: &Mascara) -> (Grelha<f32>, Grelha<u32>) {
    let (w, h) = (m.w, m.h);
    let longe = 1i64 << 40;
    // Primeiro na vertical: a linha do verdadeiro mais próximo em cada coluna.
    let mut linha = vec![-1i32; w * h];
    let mut ultimo = vec![-1i32; w];
    for y in 0..h {
        for x in 0..w {
            if m.v[y * w + x] {
                ultimo[x] = y as i32;
            }
            linha[y * w + x] = ultimo[x];
        }
    }
    ultimo.fill(-1);
    for y in (0..h).rev() {
        for x in 0..w {
            if m.v[y * w + x] {
                ultimo[x] = y as i32;
            }
            let (a, b) = (linha[y * w + x], ultimo[x]);
            if b >= 0 && (a < 0 || b - (y as i32) < y as i32 - a) {
                linha[y * w + x] = b;
            }
        }
    }
    let mut d = Grelha::nova(w, h, f32::INFINITY);
    let mut q = Grelha::nova(w, h, u32::MAX);
    // Depois na horizontal: a menor das parábolas de cada linha.
    d.v.par_chunks_mut(w).zip(q.v.par_chunks_mut(w)).enumerate().for_each(|(y, (d, q))| {
        let f = |x: usize| {
            let l = linha[y * w + x];
            if l < 0 {
                longe
            } else {
                (l as i64 - y as i64).pow(2)
            }
        };
        let (mut v, mut z): (Vec<usize>, Vec<f64>) = (vec![], vec![]);
        for x in 0..w {
            if f(x) >= longe {
                continue;
            }
            loop {
                let Some(&p) = v.last() else {
                    v.push(x);
                    z.push(f64::NEG_INFINITY);
                    break;
                };
                let s = ((f(x) + (x * x) as i64) - (f(p) + (p * p) as i64)) as f64 / (2 * (x - p)) as f64;
                if s <= *z.last().unwrap() {
                    v.pop();
                    z.pop();
                } else {
                    v.push(x);
                    z.push(s);
                    break;
                }
            }
        }
        if v.is_empty() {
            return;
        }
        let mut k = 0;
        for x in 0..w {
            while k + 1 < v.len() && z[k + 1] < x as f64 {
                k += 1;
            }
            d[x] = (f(v[k]) + (x as i64 - v[k] as i64).pow(2)) as f32;
            q[x] = (linha[y * w + v[k]] as usize * w + v[k]) as u32;
        }
    });
    (d, q)
}

pub fn nao(m: &Mascara) -> Mascara {
    m.mapa(|x| !x)
}

/// Alarga a máscara com um disco deste raio.
pub fn dilatar(m: &Mascara, r: f64) -> Mascara {
    let r2 = (r * r) as f32 + 1e-3;
    distancias(m).0.mapa(|d| d <= r2)
}

pub fn erodir(m: &Mascara, r: f64) -> Mascara {
    let r2 = (r * r) as f32 + 1e-3;
    distancias(&nao(m)).0.mapa(|d| d > r2)
}

pub fn abertura(m: &Mascara, r: f64) -> Mascara {
    dilatar(&erodir(m, r), r)
}

pub fn fecho(m: &Mascara, r: f64) -> Mascara {
    erodir(&dilatar(m, r), r)
}

/// Uma mancha de píxeis ligados.
#[derive(Clone, Debug)]
pub struct Mancha {
    pub pixeis: Vec<u32>,
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

impl Mancha {
    pub fn area(&self) -> usize {
        self.pixeis.len()
    }
    pub fn largura(&self) -> usize {
        self.x1 - self.x0 + 1
    }
    pub fn altura(&self) -> usize {
        self.y1 - self.y0 + 1
    }
    pub fn centro(&self, w: usize) -> [f64; 2] {
        let n = self.pixeis.len() as f64;
        let (mut x, mut y) = (0.0, 0.0);
        for &p in &self.pixeis {
            x += (p as usize % w) as f64;
            y += (p as usize / w) as f64;
        }
        [x / n, y / n]
    }
}

/// Manchas ligadas (por 8 ou 4 vizinhos) e a etiqueta de cada píxel (0: nenhuma).
pub fn manchas(m: &Mascara, oito: bool) -> (Vec<Mancha>, Grelha<u32>) {
    let (w, h) = (m.w, m.h);
    let mut e = Grelha::nova(w, h, 0u32);
    let mut saida = vec![];
    let viz: &[(i64, i64)] = if oito {
        &[(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)]
    } else {
        &[(1, 0), (-1, 0), (0, 1), (0, -1)]
    };
    for i in 0..w * h {
        if !m.v[i] || e.v[i] != 0 {
            continue;
        }
        let n = saida.len() as u32 + 1;
        let mut k = Mancha { pixeis: vec![i as u32], x0: i % w, x1: i % w, y0: i / w, y1: i / w };
        e.v[i] = n;
        let mut j = 0;
        while j < k.pixeis.len() {
            let p = k.pixeis[j] as usize;
            let (x, y) = (p % w, p / w);
            k.x0 = k.x0.min(x);
            k.x1 = k.x1.max(x);
            k.y0 = k.y0.min(y);
            k.y1 = k.y1.max(y);
            for &(a, b) in viz {
                let (u, t) = (x as i64 + a, y as i64 + b);
                if u >= 0 && t >= 0 && u < w as i64 && t < h as i64 {
                    let q = t as usize * w + u as usize;
                    if m.v[q] && e.v[q] == 0 {
                        e.v[q] = n;
                        k.pixeis.push(q as u32);
                    }
                }
            }
            j += 1;
        }
        saida.push(k);
    }
    (saida, e)
}

/// Retira as manchas com menos píxeis do que o mínimo.
pub fn sem_pequenas(m: &Mascara, minimo: usize, oito: bool) -> Mascara {
    let mut s = m.clone();
    for k in manchas(m, oito).0 {
        if k.area() < minimo {
            for p in k.pixeis {
                s.v[p as usize] = false;
            }
        }
    }
    s
}

/// Eixo de uma máscara, com um píxel de espessura (Guo e Hall).
pub fn esqueleto(m: &Mascara) -> Mascara {
    let mut s = m.clone();
    let (w, h) = (m.w, m.h);
    // A margem fica vazia, para não haver vizinhos fora da imagem.
    for x in 0..w {
        s.v[x] = false;
        s.v[(h - 1) * w + x] = false;
    }
    for y in 0..h {
        s.v[y * w] = false;
        s.v[y * w + w - 1] = false;
    }
    let mut vivos: Vec<usize> = (0..w * h).filter(|&i| s.v[i]).collect();
    loop {
        let mut mudou = false;
        for volta in 0..2 {
            let tirar: Vec<usize> = vivos
                .par_iter()
                .copied()
                .filter(|&i| {
                    let g = |d: i64| s.v[(i as i64 + d) as usize];
                    let l = w as i64;
                    let (p2, p3, p4, p5) = (g(-l), g(-l + 1), g(1), g(l + 1));
                    let (p6, p7, p8, p9) = (g(l), g(l - 1), g(-1), g(-l - 1));
                    let c = (!p2 && (p3 || p4)) as u8
                        + (!p4 && (p5 || p6)) as u8
                        + (!p6 && (p7 || p8)) as u8
                        + (!p8 && (p9 || p2)) as u8;
                    let n1 = (p9 || p2) as u8 + (p3 || p4) as u8 + (p5 || p6) as u8 + (p7 || p8) as u8;
                    let n2 = (p2 || p3) as u8 + (p4 || p5) as u8 + (p6 || p7) as u8 + (p8 || p9) as u8;
                    let n = n1.min(n2);
                    let k = if volta == 0 { (p6 || p7 || !p9) && p8 } else { (p2 || p3 || !p5) && p4 };
                    c == 1 && (2..=3).contains(&n) && !k
                })
                .collect();
            mudou |= !tirar.is_empty();
            for i in tirar {
                s.v[i] = false;
            }
            vivos.retain(|&i| s.v[i]);
        }
        if !mudou {
            return s;
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn distancia_ao_mais_proximo() {
        let mut m = Grelha::nova(20, 10, false);
        m.por(3, 4, true);
        m.por(15, 1, true);
        let (d, q) = distancias(&m);
        for y in 0..10i64 {
            for x in 0..20i64 {
                let a = (x - 3).pow(2) + (y - 4).pow(2);
                let b = (x - 15).pow(2) + (y - 1).pow(2);
                assert_eq!(d.em(x as usize, y as usize), a.min(b) as f32);
                if a != b {
                    let p = if a < b { 4 * 20 + 3 } else { 20 + 15 };
                    assert_eq!(q.em(x as usize, y as usize), p);
                }
            }
        }
    }

    #[test]
    fn eixo_de_uma_faixa() {
        let mut m = Grelha::nova(60, 20, false);
        for y in 7..12 {
            for x in 5..55 {
                m.por(x, y, true);
            }
        }
        let e = esqueleto(&m);
        assert!((20..60).all(|x| x > 45 || e.em(x, 9)));
        assert!(e.contar() < 56);
    }
}
