//! Áreas de cor lisa: contornos por ordem de impressão, contínuos por baixo das linhas.

use crate::curvas::*;
use crate::imagem::{Grelha, Mascara};
use crate::morfologia::{distancias, manchas};
use crate::omap::Objeto;
use crate::tintas::{Tinta, Tinta::*, Tintas};
use rayon::prelude::*;

/// Tintas de área, da primeira a ser impressa para a última.
pub const ORDEM: [Tinta; 10] =
    [Branco, Amarelo50, Amarelo, Verde30, Verde60, Verde, Cinza, Interdita, Azul70, Castanho50];

fn ordem(c: u8) -> i32 {
    ORDEM.iter().position(|&t| t as u8 == c).map_or(-1, |p| p as i32)
}

/// Tinta de área em cada píxel; por baixo do que está tapado, a mais próxima.
pub fn fundo(t: &Tintas, tapado: &Mascara) -> Grelha<u8> {
    let mut livre = t.classe.com(tapado, |c, k| !k && ordem(c) >= 0);
    // Restos de meios-tons entre linhas não são áreas.
    for tinta in ORDEM {
        for k in manchas(&livre.com(&t.classe, |l, c| l && c == tinta as u8), false).0 {
            if k.area() < 6 {
                k.pixeis.iter().for_each(|&p| livre.v[p as usize] = false);
            }
        }
    }
    let (_, q) = distancias(&livre);
    let mut f = t.classe.clone();
    for i in 0..f.v.len() {
        if !livre.v[i] {
            f.v[i] = if q.v[i] == u32::MAX { Branco as u8 } else { t.classe.v[q.v[i] as usize] };
        }
    }
    f
}

/// Agrupa os anéis de um contorno: cada exterior com os seus buracos.
pub fn agrupar(mut aneis: Vec<Vec<P>>, minimo: f64) -> Vec<Vec<Vec<P>>> {
    aneis.retain(|a| area(a).abs() >= minimo);
    let Some(maior) = aneis.iter().map(|a| area(a)).max_by(|a, b| a.abs().total_cmp(&b.abs())) else { return vec![] };
    let (fora, buracos): (Vec<_>, Vec<_>) = aneis.into_iter().partition(|a| (area(a) > 0.0) == (maior > 0.0));
    let caixa = |a: &[P]| a.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |c, p| [c[0].min(p[0]), c[1].min(p[1]), c[2].max(p[0]), c[3].max(p[1])]);
    let mut s: Vec<Vec<Vec<P>>> = fora.into_iter().map(|a| vec![a]).collect();
    let caixas: Vec<[f64; 4]> = s.iter().map(|a| caixa(&a[0])).collect();
    for b in buracos {
        let p = b[0];
        let dono = (0..s.len())
            .filter(|&i| {
                let c = caixas[i];
                p[0] >= c[0] && p[0] <= c[2] && p[1] >= c[1] && p[1] <= c[3] && dentro(p, &s[i][0])
            })
            .min_by(|&i, &j| area(&s[i][0]).abs().total_cmp(&area(&s[j][0]).abs()));
        if let Some(i) = dono {
            s[i].push(b);
        }
    }
    s
}

/// Contornos ajustados de uma cobertura, já agrupados em áreas com buracos.
pub fn vetorizar(c: &Grelha<f32>, minimo: f64, a: &Ajuste) -> Vec<Vec<Anel>> {
    let m = c.mapa(|v| v > 0.0);
    let (ks, e) = manchas(&m, true);
    ks.par_iter()
        .enumerate()
        .filter(|(_, k)| k.area() as f64 >= minimo)
        .flat_map_iter(|(i, k)| {
            // Cada mancha numa grelha só sua, para que as vizinhas não se misturem.
            let (w, h) = (k.x1 - k.x0 + 1, k.y1 - k.y0 + 1);
            let mut g = Grelha::nova(w, h, 0f32);
            for &p in &k.pixeis {
                let p = p as usize;
                debug_assert_eq!(e.v[p] as usize, i + 1);
                g.por(p % c.w - k.x0, p / c.w - k.y0, c.v[p]);
            }
            let r = contornos(&g, 0, 0, w - 1, h - 1);
            let desloca = |p: P| [p[0] + k.x0 as f64, p[1] + k.y0 as f64];
            agrupar(r, minimo)
                .into_iter()
                .map(|grupo| {
                    grupo
                        .into_iter()
                        .map(|r| {
                            let mut r: Vec<P> = r.into_iter().map(desloca).collect();
                            r.push(r[0]);
                            let mut l = reamostrar(&r, 1.0);
                            l.pop();
                            ajustar(&l, true, a)
                        })
                        .filter(|r| r.len() >= 3)
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        })
        .filter(|g| !g.is_empty())
        .collect()
}

/// Cobertura de uma tinta de área, estendida um pouco por baixo das que se imprimem depois.
pub fn cobertura(t: &Tintas, f: &Grelha<u8>, tapado: &Mascara, tinta: Tinta) -> Grelha<f32> {
    let n = ordem(tinta as u8);
    let perto = distancias(&f.mapa(|c| c == tinta as u8)).0;
    let v = (0..f.v.len())
        .into_par_iter()
        .map(|i| {
            if perto.v[i] > 9.0 {
                return 0.0;
            }
            let conta = |c: u8| {
                let c = if ordem(c) < 0 { f.v[i] } else { c };
                (c == tinta as u8 || ordem(c) > n && perto.v[i] <= 6.5) as u8 as f32
            };
            if tapado.v[i] {
                return conta(f.v[i]);
            }
            let p = t.parte.v[i];
            // Um meio-tom só conta quando a segunda tinta também está ali ao lado.
            conta(t.classe.v[i]) * (1.0 - p) + conta(t.outra.v[i]) * p
        })
        .collect();
    Grelha { w: f.w, h: f.h, v }
}

pub fn objetos(codigo: &str, areas: Vec<Vec<Anel>>) -> impl Iterator<Item = Objeto> + '_ {
    areas.into_iter().map(move |a| Objeto::area(codigo, a))
}
