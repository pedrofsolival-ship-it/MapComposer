//! Grelhas de píxeis e leitura de imagens.

use rayon::prelude::*;
use std::path::Path;

pub type Cor = [u8; 3];

/// Grelha retangular de valores, guardada linha a linha.
#[derive(Clone)]
pub struct Grelha<T> {
    pub w: usize,
    pub h: usize,
    pub v: Vec<T>,
}

impl<T: Copy> Grelha<T> {
    pub fn nova(w: usize, h: usize, x: T) -> Self {
        Grelha { w, h, v: vec![x; w * h] }
    }

    #[inline]
    pub fn em(&self, x: usize, y: usize) -> T {
        self.v[y * self.w + x]
    }

    #[inline]
    pub fn por(&mut self, x: usize, y: usize, t: T) {
        self.v[y * self.w + x] = t;
    }

    /// Valor numa posição que pode estar fora da grelha.
    #[inline]
    pub fn ou(&self, x: i64, y: i64, fora: T) -> T {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            fora
        } else {
            self.v[y as usize * self.w + x as usize]
        }
    }

    pub fn mapa<U>(&self, f: impl Fn(T) -> U) -> Grelha<U> {
        Grelha { w: self.w, h: self.h, v: self.v.iter().map(|&x| f(x)).collect() }
    }

    pub fn com<U: Copy, V>(&self, o: &Grelha<U>, f: impl Fn(T, U) -> V) -> Grelha<V> {
        Grelha { w: self.w, h: self.h, v: self.v.iter().zip(&o.v).map(|(&a, &b)| f(a, b)).collect() }
    }
}

pub type Mascara = Grelha<bool>;
pub type Imagem = Grelha<Cor>;

impl Mascara {
    pub fn contar(&self) -> usize {
        self.v.iter().filter(|&&x| x).count()
    }
    pub fn e(&self, o: &Mascara) -> Mascara {
        self.com(o, |a, b| a && b)
    }
    pub fn ou_tambem(&self, o: &Mascara) -> Mascara {
        self.com(o, |a, b| a || b)
    }
    pub fn menos(&self, o: &Mascara) -> Mascara {
        self.com(o, |a, b| a && !b)
    }
}

/// Valor interpolado de uma grelha numa posição (x, y), com os centros dos píxeis nos inteiros.
pub fn interpolar(g: &Grelha<f32>, x: f64, y: f64) -> f64 {
    let (i, j) = (x.floor(), y.floor());
    let (f, k) = (x - i, y - j);
    let (i, j) = (i as i64, j as i64);
    let q = |a, b| g.ou(a, b, 0.0) as f64;
    (q(i, j) * (1.0 - f) + q(i + 1, j) * f) * (1.0 - k) + (q(i, j + 1) * (1.0 - f) + q(i + 1, j + 1) * f) * k
}

/// Abre uma imagem; a transparência fica sobre papel branco.
pub fn abrir(p: &Path) -> Result<Imagem, String> {
    let i = image::open(p).map_err(|e| format!("Não foi possível abrir a imagem {}: {e}", p.display()))?.to_rgba8();
    let (w, h) = i.dimensions();
    let v = i
        .pixels()
        .map(|p| {
            let a = p[3] as u32;
            [0, 1, 2].map(|k| ((p[k] as u32 * a + 255 * (255 - a) + 127) / 255) as u8)
        })
        .collect();
    Ok(Grelha { w: w as usize, h: h as usize, v })
}

pub fn gravar(i: &Imagem, p: &Path) -> Result<(), String> {
    let v: Vec<u8> = i.v.iter().flatten().copied().collect();
    image::save_buffer(p, &v, i.w as u32, i.h as u32, image::ColorType::Rgb8)
        .map_err(|e| format!("Não foi possível gravar {}: {e}", p.display()))
}

const CRUZ: [(i64, i64); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Aviva uma imagem: cada píxel afasta-se dos quatro vizinhos com este peso.
pub fn avivar(i: &Imagem, k: f32) -> Imagem {
    let mut s = i.clone();
    for y in 0..i.h {
        for x in 0..i.w {
            let c = i.em(x, y);
            let v = CRUZ.map(|(a, b)| i.ou(x as i64 + a, y as i64 + b, c));
            if v.iter().all(|&q| q == c) {
                continue;
            }
            s.por(x, y, [0, 1, 2].map(|e| {
                let d: f32 = v.iter().map(|q| c[e] as f32 - q[e] as f32).sum();
                (c[e] as f32 + k * d).round().clamp(0.0, 255.0) as u8
            }));
        }
    }
    s
}

/// Mede quanto a imagem foi avivada ao ser gravada: zero, se não o foi.
///
/// Numa orla a direito, que coincida com a divisão dos píxeis, cada lado desvia-se da sua cor
/// lisa na proporção do salto entre as duas cores.
pub fn avivamento(i: &Imagem) -> f32 {
    let mut n = vec![];
    for y in 3..i.h.saturating_sub(3) {
        for x in 3..i.w.saturating_sub(3) {
            for (a, b) in CRUZ {
                let em = |ao_longo: i64, fora: i64| i.em((x as i64 + ao_longo * a + fora * b) as usize, (y as i64 + ao_longo * b + fora * a) as usize);
                let (p, lisa, outra) = (em(0, 0), em(-1, 0), em(2, 0));
                let iguais = |k: i64| (-1..=1).all(|f| em(k, f) == em(k, 0));
                if lisa == outra || em(-2, 0) != lisa || em(3, 0) != outra || !(-1..=1).all(iguais) || !iguais(2) {
                    continue;
                }
                let q = em(1, 0);
                for e in 0..3 {
                    let falta = lisa[e] as f32 - outra[e] as f32;
                    let desvio = |c: Cor, l: Cor| c[e] as f32 - l[e] as f32;
                    // Junto ao preto e ao branco o avivamento fica cortado.
                    if falta.abs() > 60.0 && desvio(p, lisa).abs() < 0.3 * falta.abs() && desvio(q, outra).abs() < 0.3 * falta.abs() && (30..=225).contains(&lisa[e]) {
                        n.push(desvio(p, lisa) / falta);
                    }
                }
            }
        }
    }
    if n.len() < 50 {
        return 0.0;
    }
    n.sort_by(f32::total_cmp);
    let k = n[n.len() / 2];
    if k > 0.03 && k < 0.4 { k } else { 0.0 }
}

/// Desfaz o avivamento, para os meios-tons voltarem a dizer que parte do píxel está coberta.
pub fn desavivar(i: &Imagem, k: f32) -> Imagem {
    if k == 0.0 {
        return i.clone();
    }
    let original = i.mapa(|c| c.map(|v| v as f32));
    let mut s = original.clone();
    for _ in 0..12 {
        let v = (0..s.v.len())
            .map(|p| {
                let (x, y) = ((p % s.w) as i64, (p / s.w) as i64);
                let c = original.v[p];
                let v = CRUZ.map(|(a, b)| s.ou(x + a, y + b, s.v[p]));
                [0, 1, 2].map(|e| {
                    // Um valor no extremo pode ter sido cortado: fica como está.
                    if c[e] <= 0.0 || c[e] >= 255.0 {
                        c[e]
                    } else {
                        let soma: f32 = v.iter().map(|q| q[e]).sum();
                        ((c[e] + k * soma) / (1.0 + 4.0 * k)).clamp(0.0, 255.0)
                    }
                })
            })
            .collect();
        s = Grelha { w: s.w, h: s.h, v };
    }
    s.mapa(|c| c.map(|v| v.round() as u8))
}

/// Amplia uma imagem f vezes; o píxel (0, 0) fica no mesmo sítio.
pub fn ampliar(i: &Imagem, f: f64) -> Imagem {
    let (w, h) = ((i.w as f64 * f) as usize, (i.h as f64 * f) as usize);
    // Peso dos quatro píxeis vizinhos (Catmull-Rom).
    let pesos = |x: usize| {
        let x = x as f64 / f;
        let (k, t) = (x.floor(), (x - x.floor()) as f32);
        let (q, c) = (t * t, t * t * t);
        (k as i64 - 1, [-t + 2.0 * q - c, 2.0 - 5.0 * q + 3.0 * c, t + 4.0 * q - 3.0 * c, c - q].map(|v| v / 2.0))
    };
    let colunas: Vec<_> = (0..w).map(pesos).collect();
    let lim = |v: i64, n: usize| v.clamp(0, n as i64 - 1) as usize;
    let v = (0..h).into_par_iter().flat_map_iter(|y| {
        let (l, p) = pesos(y);
        let linha: Vec<[f32; 3]> = (0..i.w).map(|x| {
            let mut s = [0.0; 3];
            for (b, p) in p.iter().enumerate() {
                let c = i.em(x, lim(l + b as i64, i.h));
                (0..3).for_each(|e| s[e] += p * c[e] as f32);
            }
            s
        }).collect();
        colunas.iter().map(|(k, p)| {
            let mut s = [0.0; 3];
            for (a, p) in p.iter().enumerate() {
                let c = linha[lim(k + a as i64, i.w)];
                (0..3).for_each(|e| s[e] += p * c[e]);
            }
            s.map(|v| v.round().clamp(0.0, 255.0) as u8)
        }).collect::<Vec<_>>()
    }).collect();
    Grelha { w, h, v }
}

/// Uma máscara da imagem ampliada nos píxeis da original.
pub fn reduzir(m: &Mascara, f: f64, w: usize, h: usize) -> Mascara {
    if f == 1.0 {
        return m.clone();
    }
    let mut s = Grelha::nova(w, h, false);
    for y in 0..m.h {
        for x in 0..m.w {
            if m.em(x, y) {
                s.por(((x as f64 / f).round() as usize).min(w - 1), ((y as f64 / f).round() as usize).min(h - 1), true);
            }
        }
    }
    s
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mede_o_avivamento() {
        let mut i = Grelha::nova(80, 80, [186u8, 94, 47]);
        for y in 0..80 {
            for x in 40..80 {
                i.por(x, y, [201, 225, 182]);
            }
        }
        assert!((avivamento(&avivar(&i, 0.11)) - 0.11).abs() < 0.01);
        assert_eq!(avivamento(&i), 0.0);
    }

    #[test]
    fn desfaz_o_avivamento() {
        let mut i = Grelha::nova(60, 60, [186u8, 94, 47]);
        for y in 0..60 {
            for x in 0..60 {
                if x > 20 + y / 3 {
                    i.por(x, y, [201, 225, 182]);
                }
            }
        }
        let d = desavivar(&avivar(&i, 0.11), 0.11);
        assert!(i.v.iter().zip(&d.v).all(|(a, b)| (0..3).all(|e| a[e].abs_diff(b[e]) <= 2)));
    }
}
