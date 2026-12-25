//! Discos cheios: pedras e pontos dos muros, mesmo quando tocam noutros símbolos ou uma linha os atravessa.

use crate::curvas::*;
use crate::imagem::{interpolar, Grelha, Mascara};
use crate::morfologia::{distancias, nao};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug)]
pub struct Disco {
    pub c: P,
    pub r: f64,
    /// Parte da volta em que a orla do disco se vê no sítio certo.
    pub visto: f64,
}

const DIRECOES: usize = 48;

fn direcao(i: usize) -> P {
    let (s, c) = (i as f64 / DIRECOES as f64 * TAU).sin_cos();
    [c, s]
}

/// Distância do centro à orla da tinta em cada direção, até ao alcance dado.
fn orla(tinta: &Grelha<f32>, c: P, alcance: f64) -> Vec<f64> {
    (0..DIRECOES).map(|i| {
        let d = direcao(i);
        let em = |r: f64| interpolar(tinta, c[0] + r * d[0], c[1] + r * d[1]);
        let (mut r, mut antes) = (0.0, em(0.0));
        while r < alcance {
            let v = em(r + 0.5);
            if v < 0.5 {
                return r + 0.5 * ((antes - 0.5) / (antes - v)).clamp(0.0, 1.0);
            }
            (r, antes) = (r + 0.5, v);
        }
        f64::INFINITY
    }).collect()
}

/// O disco com raio entre estes limites que melhor serve a orla à volta de um ponto.
pub fn ajustar_disco(tinta: &Grelha<f32>, mut c: P, raios: (f64, f64)) -> Option<Disco> {
    let mut melhor: Option<(f64, Disco)> = None;
    for _ in 0..8 {
        let o = orla(tinta, c, 1.5 * raios.1);
        // O raio que mais direções confirmam.
        let folga = (0.05 * raios.1).max(0.4);
        let perto = |r: f64| o.iter().filter(|&&x| (x - r).abs() < folga).count();
        let r = o.iter().copied().filter(|r| r.is_finite()).max_by_key(|&r| perto(r))?;
        let certos: Vec<usize> = (0..DIRECOES).filter(|&i| (o[i] - r).abs() < folga).collect();
        let r = certos.iter().map(|&i| o[i]).sum::<f64>() / certos.len() as f64;
        let visto = certos.len() as f64 / DIRECOES as f64;
        // Num traço grosso ou num canto, a orla afasta-se aos poucos; de um disco, sai de repente.
        let aos_poucos = o.iter().filter(|&&x| x > r + folga && x < 1.35 * r).count() as f64 / DIRECOES as f64;
        let desvio = (certos.iter().map(|&i| (o[i] - r).powi(2)).sum::<f64>() / certos.len() as f64).sqrt();
        let nota = visto - 0.3 * desvio / folga - if aos_poucos > 0.12 { 1.0 } else { 0.0 };
        if melhor.is_none_or(|m| nota > m.0) {
            melhor = Some((nota, Disco { c, r, visto }));
        }
        // Mínimos quadrados: o desvio de cada direção, projetado nela.
        let (mut a, mut b, mut e, mut f, mut g) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for &i in &certos {
            let (d, x) = (direcao(i), o[i] - r);
            (a, b, e) = (a + d[0] * d[0], b + d[0] * d[1], e + d[1] * d[1]);
            (f, g) = (f + d[0] * x, g + d[1] * x);
        }
        let det = a * e - b * b;
        if det < 1.0 {
            break;
        }
        let passo = [(f * e - g * b) / det, (g * a - f * b) / det];
        if norma(passo) > 0.3 * raios.1 {
            break;
        }
        c = som(c, passo);
        if norma(passo) < 0.02 {
            break;
        }
    }
    melhor.filter(|m| m.0 > 0.0).map(|m| m.1).filter(|d| d.r >= raios.0 && d.r <= raios.1)
}

/// Discos com um raio entre estes limites, do mais certo para o menos. Nenhum se sobrepõe muito a outro.
pub fn discos(m: &Mascara, tinta: &Grelha<f32>, raios: (f64, f64)) -> Vec<Disco> {
    let d = distancias(&nao(m)).0;
    let mut v: Vec<Disco> = vec![];
    for y in 1..m.h - 1 {
        for x in 1..m.w - 1 {
            let q = d.em(x, y);
            let r = (q as f64).sqrt();
            if r < 0.8 * raios.0 || r > 1.15 * raios.1 + 1.0 {
                continue;
            }
            let maior = (0..9).all(|k| d.em(x + k % 3 - 1, y + k / 3 - 1) <= q);
            if maior {
                v.extend(ajustar_disco(tinta, [x as f64, y as f64], raios).filter(|d| d.visto >= 0.5));
            }
        }
    }
    v.sort_by(|a, b| b.visto.total_cmp(&a.visto));
    let mut s: Vec<Disco> = vec![];
    for d in v {
        if s.iter().all(|e| dist(e.c, d.c) > 0.75 * d.r.max(e.r)) {
            s.push(d);
        }
    }
    s
}

/// Tira um disco. As linhas que saem dele, até esta meia largura, seguem até ao centro.
pub fn tirar_disco(m: &mut Mascara, tinta: &mut Grelha<f32>, d: &Disco, meia_largura: f64) {
    let r = d.r + 2.0;
    let n = 72;
    let em = |i: usize| (i as f64 / n as f64 * TAU).sin_cos();
    let preto: Vec<bool> = (0..n).map(|i| interpolar(tinta, d.c[0] + r * em(i).1, d.c[1] + r * em(i).0) > 0.5).collect();
    let mut lados = vec![];
    for i in (0..n).filter(|&i| preto[i] && !preto[(i + n - 1) % n]) {
        let k = (0..n).take_while(|k| preto[(i + k) % n]).count() as f64;
        let largura = r * (k / n as f64 * TAU / 2.0).sin();
        if k < n as f64 / 3.0 && largura <= meia_largura {
            let (s, o) = ((i as f64 + (k - 1.0) / 2.0) / n as f64 * TAU).sin_cos();
            lados.push(([d.c[0] + (r + 2.0) * o, d.c[1] + (r + 2.0) * s], largura));
        }
    }
    let fora = d.r + 1.2;
    for y in (d.c[1] - fora).max(0.0) as usize..=((d.c[1] + fora) as usize + 1).min(m.h - 1) {
        for x in (d.c[0] - fora).max(0.0) as usize..=((d.c[0] + fora) as usize + 1).min(m.w - 1) {
            let p = [x as f64, y as f64];
            if dist(p, d.c) <= fora {
                let v = lados.iter().map(|&(q, l)| l + 0.5 - ao_segmento(p, d.c, q)).fold(0.0, f64::max).min(1.0) as f32;
                let v = v.min(tinta.em(x, y));
                tinta.por(x, y, v);
                m.por(x, y, v > 0.5);
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pintar(dentro: impl Fn(P) -> bool) -> Grelha<f32> {
        let mut g = Grelha::nova(80, 60, 0f32);
        for y in 0..60 {
            for x in 0..80 {
                let n = (0..16).filter(|k| dentro([x as f64 + (k % 4) as f64 / 4.0 - 0.375, y as f64 + (k / 4) as f64 / 4.0 - 0.375])).count();
                g.por(x, y, n as f32 / 16.0);
            }
        }
        g
    }

    fn achar(g: &Grelha<f32>) -> Vec<Disco> {
        discos(&g.mapa(|v| v > 0.5), g, (4.2, 8.0))
    }

    #[test]
    fn um_disco_atravessado_por_uma_linha() {
        let g = pintar(|p| dist(p, [40.3, 29.6]) < 5.0 || (p[1] - 29.6).abs() < 1.7);
        let v = achar(&g);
        assert_eq!(v.len(), 1);
        assert!(dist(v[0].c, [40.3, 29.6]) < 0.2 && (v[0].r - 5.0).abs() < 0.25, "{v:?}");
        let (mut m, mut t) = (g.mapa(|v| v > 0.5), g);
        tirar_disco(&mut m, &mut t, &v[0], 4.0);
        assert!(m.em(40, 30) && !m.em(40, 26) && !m.em(40, 33));
    }

    #[test]
    fn dois_discos_encostados_e_um_traco_grosso() {
        let g = pintar(|p| dist(p, [20.0, 20.0]) < 5.0 || dist(p, [28.5, 23.0]) < 5.0 || (p[1] - 45.0).abs() < 4.6 && p[0] > 10.0 && p[0] < 60.0);
        assert_eq!(achar(&g).len(), 2);
    }
}
