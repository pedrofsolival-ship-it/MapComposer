//! Medida do erro entre o mapa desenhado e a imagem.

use rayon::prelude::*;

use crate::desenho::Janela;
use crate::mapa::{Imagem, Mapa};

/// Diferença de cor a partir da qual dois píxeis são diferentes.
pub const LIMIAR: i32 = 48;
/// Desvio aceite, em píxeis.
pub const FOLGA: i32 = 1;

/// Percentagens dos píxeis do mapa, sem contar o papel nem as tramas.
#[derive(Clone, Copy, Debug, Default)]
pub struct Medida {
    pub erro: f64,
    pub so_na_imagem: f64,
    pub so_no_desenho: f64,
    pub sem_folga: f64,
}

fn distancia(a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..3).map(|i| (a[i] as i32 - b[i] as i32).abs()).max().unwrap()
}

/// Em cada píxel: 1 se a cor da imagem não estiver no desenho, 2 se a do desenho não estiver na imagem, 4 sem folga.
pub fn diferencas(mapa: &Mapa, desenho: &Imagem) -> Vec<u8> {
    let (l, a) = (mapa.imagem.largura as i32, mapa.imagem.altura as i32);
    let ler = |i: &Imagem, x: i32, y: i32| i.rgb[(y * l + x) as usize];
    let falta = |de: &Imagem, em: &Imagem, x: i32, y: i32| {
        let c = ler(de, x, y);
        !(-FOLGA..=FOLGA).any(|dy| (-FOLGA..=FOLGA).any(|dx| {
            let (u, v) = (x + dx, y + dy);
            u >= 0 && v >= 0 && u < l && v < a && distancia(c, ler(em, u, v)) <= LIMIAR
        }))
    };
    (0..a).into_par_iter().flat_map_iter(|y| (0..l).map(move |x| {
        if !mapa.conta(x, y) || distancia(ler(&mapa.imagem, x, y), ler(desenho, x, y)) <= LIMIAR {
            return 0;
        }
        4 | u8::from(falta(&mapa.imagem, desenho, x, y)) | (u8::from(falta(desenho, &mapa.imagem, x, y)) << 1)
    })).collect()
}

pub fn medir(mapa: &Mapa, desenho: &Imagem) -> Medida {
    let dif = diferencas(mapa, desenho);
    let papel = |c: [u8; 3]| c.iter().all(|&v| v > 250);
    let mut n = [0usize; 5];
    for (i, d) in dif.iter().enumerate() {
        if mapa.conta[i] {
            n[0] += usize::from(d & 3 != 0);
            n[1] += usize::from(d & 1 != 0);
            n[2] += usize::from(d & 2 != 0);
            n[3] += usize::from(d & 4 != 0);
            n[4] += usize::from(!(papel(mapa.imagem.rgb[i]) && papel(desenho.rgb[i])));
        }
    }
    let p = |i: usize| 100.0 * n[i] as f64 / n[4].max(1) as f64;
    Medida { erro: p(0), so_na_imagem: p(1), so_no_desenho: p(2), sem_folga: p(3) }
}

/// Imagem esbatida, com o que só ela tem a vermelho e o que só o desenho tem a azul.
pub fn comparacao(mapa: &Mapa, desenho: &Imagem) -> Imagem {
    let dif = diferencas(mapa, desenho);
    let rgb = mapa.imagem.rgb.iter().zip(&dif).map(|(c, d)| match d & 3 {
        0 => c.map(|v| v / 4 + 190),
        d if d & 1 != 0 && d & 2 == 0 => [220, 0, 0],
        _ => [0, 0, 220],
    }).collect();
    Imagem { largura: mapa.imagem.largura, altura: mapa.imagem.altura, rgb }
}

/// Erro de um píxel, de 0 (mesma cor) a 1 (claramente outra).
pub fn erro_do_pixel(a: [f32; 3], b: [f32; 3]) -> f32 {
    const LIMITE: f32 = 96.0;
    let d = (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f32::max);
    (d.min(LIMITE) / LIMITE).powi(2)
}

/// Janela com tudo.
pub fn tudo(mapa: &Mapa) -> Janela {
    Janela { x0: 0, y0: 0, x1: mapa.imagem.largura as i32, y1: mapa.imagem.altura as i32 }
}
