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

/// Erro atribuído a cada símbolo: (código, percentagem do mapa, objetos), do maior para o menor.
///
/// Cada píxel errado conta para o objeto mais pequeno que lhe toca; as áreas só contam se não houver outro.
pub fn por_simbolo(mapa: &Mapa, desenho: &Imagem) -> Vec<(String, f64, usize)> {
    let dif = diferencas(mapa, desenho);
    let l = mapa.imagem.largura;
    let mut dono: Vec<(f64, u32)> = vec![(f64::MAX, u32::MAX); dif.len()];
    for (i, p) in mapa.pecas.iter().enumerate() {
        let Some(p) = p else { continue };
        let Some(j) = mapa.janela(p.caixa.alargar(1.5)) else { continue };
        let peso = p.caixa.tamanho() * if p.tipo == crate::omap::Tipo::Area { 1e6 } else { 1.0 };
        // Por faixas, para os objetos grandes não pedirem telas enormes.
        for y0 in (j.y0..j.y1).step_by(64) {
            let faixa = Janela { y0, y1: (y0 + 64).min(j.y1), ..j };
            let mut tela = crate::desenho::Tela::vazia(Janela { y0: (faixa.y0 - 1).max(0), y1: (faixa.y1 + 1).min(mapa.imagem.altura as i32), ..faixa }, 1);
            p.formas.iter().for_each(|f| tela.pintar(f));
            let largura = tela.largura();
            for (k, _) in tela.v.iter().enumerate().filter(|(_, v)| **v != crate::desenho::VAZIO) {
                let (x, y) = (tela.janela.x0 + (k % largura) as i32, tela.janela.y0 + (k / largura) as i32);
                for (u, v) in [(x, y), (x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                    if u >= 0 && v >= 0 && (u as usize) < l && (v as usize) < mapa.imagem.altura {
                        let q = v as usize * l + u as usize;
                        if dif[q] & 3 != 0 && dono[q].0 > peso {
                            dono[q] = (peso, i as u32);
                        }
                    }
                }
            }
        }
    }
    let total = medir(mapa, desenho).erro;
    let errados = dif.iter().filter(|d| **d & 3 != 0).count().max(1) as f64;
    let mut contas: std::collections::HashMap<String, (usize, usize)> = std::collections::HashMap::new();
    for p in mapa.pecas.iter().flatten() {
        contas.entry(p.codigo.to_string()).or_default().1 += 1;
    }
    for (d, _) in dono.iter().zip(&dif).filter(|(_, d)| **d & 3 != 0) {
        let codigo = mapa.pecas.get(d.1 as usize).and_then(|p| p.as_ref()).map_or("nenhum".into(), |p| p.codigo.to_string());
        contas.entry(codigo).or_default().0 += 1;
    }
    let mut lista: Vec<_> = contas.into_iter().map(|(c, (n, objetos))| (c, total * n as f64 / errados, objetos)).collect();
    lista.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    lista
}
