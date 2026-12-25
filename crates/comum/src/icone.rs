//! Ícones dos símbolos: o próprio símbolo, desenhado em 22 por 22 píxeis.

use std::sync::Arc;

use xmltree::Element;

use crate::geometria::{Anel, Vertice};
use crate::mapa::{Imagem, Mapa};
use crate::omap::{tipo_do_simbolo, Objeto, Tipo};
use crate::simbolos::{elementos, filho, numero, Conjunto};

const LADO: usize = 22;
/// Largura do ícone, em mm; os símbolos maiores são reduzidos até caberem.
const LARGURA: f64 = 2.2;

/// O ícone de um símbolo como o OCAD o guarda. `alcance`: o que o símbolo se afasta do centro, em mm.
pub fn icone(simbolo: &Element, conjunto: &Arc<Conjunto>, alcance: f64) -> Vec<u8> {
    // De um tracejado vê-se pelo menos uma falha.
    let tracejado = filho(simbolo, "line_symbol").filter(|l| l.attributes.get("dashed").is_some_and(|d| d == "true"))
        .map_or(0.0, |l| 1.2 * (numero(l, "dash_length") + numero(l, "break_length")) / 1000.0);
    let largura = LARGURA.max(2.1 * alcance).max(tracejado);
    let codigo = simbolo.attributes.get("code").cloned().unwrap_or_default();
    let (meio, fim) = ((LADO - 1) as f64 / 2.0, LADO as f64 - 0.5);
    let anel = |p: &[[f64; 2]]| -> Anel { p.iter().map(|p| Vertice::novo(p[0], p[1])).collect() };
    let mut imagem = Imagem { largura: LADO, altura: LADO, rgb: vec![[255; 3]; LADO * LADO] };
    if let Some(s) = conjunto.por_codigo.get(&codigo) {
        let tipo = tipo_do_simbolo(s);
        let forma = match tipo {
            Tipo::Ponto => anel(&[[meio, meio]]),
            Tipo::Linha => anel(&[[-0.5, meio], [fim, meio]]),
            Tipo::Area => anel(&[[-0.5, -0.5], [fim, -0.5], [fim, fim], [-0.5, fim]]),
        };
        let objeto = Objeto { codigo, tipo, aneis: vec![forma], angulo: 0.0 };
        if let Ok(m) = Mapa::novo(Imagem { rgb: imagem.rgb.clone(), ..imagem }, None, conjunto.clone(), &[objeto], LADO as f64 / largura * 25.4) {
            imagem = m.desenhar_simples();
        } else {
            imagem = Imagem { largura: LADO, altura: LADO, rgb: vec![[255; 3]; LADO * LADO] };
        }
    }
    if let Some(a) = filho(simbolo, "area_symbol") {
        tramas(a, conjunto, largura * 1000.0 / LADO as f64, &mut imagem);
    }
    // De baixo para cima.
    imagem.rgb.chunks_exact(LADO).rev().flatten().map(|&c| paleta(c)).collect()
}

/// As riscas e os pontos de uma área. `um`: tamanho do píxel, em milésimos de milímetro.
fn tramas(area: &Element, conjunto: &Conjunto, um: f64, imagem: &mut Imagem) {
    let cor = |e: &Element, nome: &str| e.attributes.get(nome).and_then(|c| c.parse().ok()).and_then(|c: u8| conjunto.cores.get(&c).copied());
    // O branco, sozinho, só se vê sobre outra cor.
    if area.attributes.get("inner_color").is_none_or(|c| c == "-1") && elementos(area, "pattern").all(|p| cor(p, "color") == Some([255; 3])) {
        imagem.rgb.fill([191; 3]);
    }
    for p in elementos(area, "pattern") {
        let (sen, cos) = numero(p, "angle").sin_cos();
        let passo = numero(p, "line_spacing").max(1.0);
        // De um desenho composto mostra-se só o primeiro ponto.
        let ponto = filho(p, "symbol").and_then(|s| filho(s, "point_symbol")).map(|s| {
            filho(s, "element").and_then(|e| filho(filho(e, "symbol")?, "point_symbol")).filter(|_| cor(s, "inner_color").is_none()).unwrap_or(s)
        });
        for (k, pixel) in imagem.rgb.iter_mut().enumerate() {
            let (x, y) = ((k % LADO) as f64 * um, (k / LADO) as f64 * um);
            let ao_lado = (x * sen + y * cos - numero(p, "line_offset") + passo / 2.0).rem_euclid(passo) - passo / 2.0;
            let tinta = match ponto {
                None => cor(p, "color").filter(|_| ao_lado.abs() <= (numero(p, "line_width") / 2.0).max(um / 2.0)),
                Some(s) => {
                    let entre = numero(p, "point_distance").max(1.0);
                    let ao_longo = (x * cos - y * sen - numero(p, "offset_along_line") + entre / 2.0).rem_euclid(entre) - entre / 2.0;
                    cor(s, "inner_color").filter(|_| ao_lado.hypot(ao_longo) <= numero(s, "inner_radius").max(0.6 * um))
                }
            };
            *pixel = tinta.unwrap_or(*pixel);
        }
    }
}

/// O OCAD tem 125 cores para os ícones: cinco níveis de cada uma das três.
fn paleta(cor: [u8; 3]) -> u8 {
    cor.iter().fold(0, |soma, &c| soma * 5 + (c as f64 / 63.75).round() as u8)
}

#[cfg(test)]
mod testes {
    use super::paleta;

    #[test]
    fn as_cores_dos_icones_sao_as_do_ocad() {
        assert_eq!([[0, 0, 0], [255; 3], [255, 186, 54], [255, 219, 153], [128; 3]].map(paleta), [0, 124, 116, 117, 62]);
    }
}
