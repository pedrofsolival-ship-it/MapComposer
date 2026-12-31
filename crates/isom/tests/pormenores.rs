//! Pormenores que o reconhecimento já trocou: vedações, pontos de pedra, limites a verde-escuro e orlas de curvas.

use mapcomposer_isom::{ciclo, converter_com, imagem::Imagem};
use std::path::Path;

const LADO: usize = 420;

/// Pinta os píxeis a menos de meia largura de um segmento, com a orla esbatida.
fn traco(i: &mut Imagem, [a, b]: [[f64; 2]; 2], largura: f64, cor: [u8; 3]) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    for y in 0..i.h {
        for x in 0..i.w {
            let (px, py) = (x as f64 - a[0], y as f64 - a[1]);
            let t = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            let cobre = (largura / 2.0 + 0.5 - (px - t * dx).hypot(py - t * dy)).clamp(0.0, 1.0);
            let v = &mut i.v[y * i.w + x];
            for (c, n) in v.iter_mut().zip(cor) {
                *c = (*c as f64 * (1.0 - cobre) + n as f64 * cobre).round() as u8;
            }
        }
    }
}

#[test]
fn pormenores_pequenos_ficam_com_o_simbolo_certo() {
    // 300 ppp a 1:15 000: 11,8 píxeis por milímetro.
    let mm = 300.0 / 25.4;
    let mut i = Imagem { w: LADO, h: LADO, v: vec![[255; 3]; LADO * LADO] };
    let (preto, castanho, verde, escuro) = ([0; 3], [190, 85, 5], [70, 170, 80], [0, 88, 45]);
    traco(&mut i, [[60.0, 380.0], [120.0, 380.0]], 40.0, verde);
    traco(&mut i, [[20.0, 40.0], [400.0, 60.0]], 0.4 * mm, preto);
    for y in [100.0, 130.0] {
        traco(&mut i, [[20.0, y], [400.0, y + 10.0]], 0.14 * mm, castanho);
    }
    // Uma vedação com um dente inclinado de 2 em 2 mm.
    traco(&mut i, [[40.0, 200.0], [230.0, 200.0]], 0.14 * mm, preto);
    for k in 0..8 {
        let x = 40.0 + (1.0 + 2.0 * k as f64) * mm;
        traco(&mut i, [[x, 200.0], [x + 0.25 * mm, 200.0 - 0.45 * mm]], 0.14 * mm, preto);
    }
    // Um limite de vegetação a verde-escuro.
    for k in 0..16 {
        let x = 40.0 + k as f64 * 0.8 * mm;
        traco(&mut i, [[x, 260.0], [x + 0.45 * mm, 260.0]], 0.18 * mm, escuro);
    }
    for k in 0..5 {
        let x = 60.0 + 40.0 * k as f64;
        traco(&mut i, [[x, 310.0], [x + 0.01, 310.0]], 0.2 * mm, preto);
    }
    let simbolos = Path::new(env!("CARGO_MANIFEST_DIR")).join("../conversor/simbolos/isom-2017-2-15000.omap");
    let c = converter_com(&i, &simbolos, 300.0, 15000.0, "", &ciclo(), &std::env::temp_dir().join("pormenores.omap")).unwrap();
    let conta = |codigo: &str| c.objetos.iter().filter(|o| o.codigo == codigo).count();
    let todos: Vec<_> = c.objetos.iter().map(|o| &o.codigo).collect();
    assert_eq!((conta("516"), conta("416.1"), conta("210.1"), conta("501.1")), (1, 1, 5, 0), "{todos:?}");
}
