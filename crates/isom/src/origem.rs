//! Origem das coordenadas do mapa, deduzida das tramas.
//!
//! O formato OCAD não guarda a posição das riscas e dos pontos das áreas: contam-se sempre da
//! origem das coordenadas. As tramas da imagem dizem, por isso, onde essa origem estava.

use crate::curvas::{dot, som, sub, vezes, P};

/// Uma família de riscas ou de filas de pontos: passam onde `n · p` é `fase` mais um múltiplo de `passo`.
#[derive(Clone, Copy, Debug)]
pub struct Fase {
    pub n: P,
    pub fase: f64,
    pub passo: f64,
}

impl Fase {
    /// O que falta para a família passar neste ponto.
    fn resto(&self, p: P) -> f64 {
        (self.fase - dot(self.n, p) + self.passo / 2.0).rem_euclid(self.passo) - self.passo / 2.0
    }
}

/// Até onde se procura, em píxeis, à volta do centro da imagem.
const ALCANCE: f64 = 12000.0;
/// Maior desvio aceite em cada família, em píxeis.
const DESVIO: f64 = 0.35;

/// O ponto mais perto de `centro` por onde passam todas as famílias.
///
/// Só há resposta se for muito improvável que coincidam ali por acaso.
pub fn origem(fases: &[Fase], centro: P) -> Option<P> {
    let mut f = fases.to_vec();
    f.sort_by(|a, b| b.passo.total_cmp(&a.passo));
    // Uma família que divide o passo de outra na mesma direção não traz nada de novo.
    let mut unicas: Vec<Fase> = vec![];
    for a in f {
        let inteiro = |k: f64| (k - k.round()).abs() < 0.01;
        if !unicas.iter().any(|b| dot(a.n, b.n).abs() > 0.99 && inteiro(b.passo / a.passo)) {
            unicas.push(a);
        }
    }
    let mut f = unicas;
    let a = *f.first()?;
    let j = f.iter().position(|b| dot(a.n, b.n).abs() < 0.5)?;
    let b = f.remove(j);
    f.remove(0);
    let nos = (2.0 * ALCANCE / a.passo) * (2.0 * ALCANCE / b.passo);
    let acaso = f.iter().fold(nos, |s, f| s * 2.0 * DESVIO / f.passo);
    if acaso > 0.05 {
        return None;
    }
    let det = a.n[0] * b.n[1] - a.n[1] * b.n[0];
    let cruzamento = |s: f64, t: f64| [(s * b.n[1] - t * a.n[1]) / det, (a.n[0] * t - b.n[0] * s) / det];
    let perto = cruzamento(dot(a.n, centro) + a.resto(centro), dot(b.n, centro) + b.resto(centro));
    let (na, nb) = ((ALCANCE / a.passo) as i64, (ALCANCE / b.passo) as i64);
    let (da, db) = (cruzamento(a.passo, 0.0), cruzamento(0.0, b.passo));
    let mut melhor: Option<(f64, P)> = None;
    for i in -na..=na {
        for j in -nb..=nb {
            let p = som(perto, som(vezes(da, i as f64), vezes(db, j as f64)));
            let d = dot(sub(p, centro), sub(p, centro));
            // As duas primeiras também têm erro: aceita-se o dobro e depois afina-se.
            if melhor.is_none_or(|m| d < m.0) && f.iter().all(|f| f.resto(p).abs() < 2.0 * DESVIO) {
                let todas: Vec<Fase> = f.iter().copied().chain([a, b]).collect();
                let q = afinar(&todas, p);
                if todas.iter().all(|f| f.resto(q).abs() < DESVIO) {
                    melhor = Some((d, q));
                }
            }
        }
    }
    melhor.map(|m| m.1)
}

/// Mínimos quadrados dos desvios.
fn afinar(f: &[Fase], p: P) -> P {
    let (mut xx, mut xy, mut yy, mut x, mut y) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for f in f {
        let r = f.resto(p);
        xx += f.n[0] * f.n[0];
        xy += f.n[0] * f.n[1];
        yy += f.n[1] * f.n[1];
        x += f.n[0] * r;
        y += f.n[1] * r;
    }
    let det = xx * yy - xy * xy;
    som(p, [(x * yy - y * xy) / det, (y * xx - x * xy) / det])
}

#[cfg(test)]
mod testes {
    use super::*;

    fn familias(o: P) -> Vec<Fase> {
        let r = std::f64::consts::FRAC_1_SQRT_2;
        [([1.0, 0.0], 19.843), ([0.0, 1.0], 7.087), ([r, r], 28.346), ([-r, r], 28.346), ([r, r], 16.535), ([-r, r], 16.535), ([r, r], 18.898), ([-r, r], 18.898)]
            .map(|(n, passo): (P, f64)| Fase { n, fase: dot(n, o).rem_euclid(passo) + 0.05, passo })
            .to_vec()
    }

    #[test]
    fn encontra_a_origem() {
        let o = [5321.4, -812.7];
        let q = origem(&familias(o), [1800.0, 1200.0]).unwrap();
        // Pode ser outro ponto equivalente, mas todas as famílias passam nele.
        assert!(familias(o).iter().all(|f| f.resto(q).abs() < DESVIO), "{q:?}");
    }

    #[test]
    fn poucas_tramas_nao_chegam() {
        assert!(origem(&familias([10.0, 20.0])[..3], [0.0, 0.0]).is_none());
    }
}
