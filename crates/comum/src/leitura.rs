//! Leitura das imagens recebidas: PNG e JPEG, com a resolução que o ficheiro diz e na posição em que se devem ver.

use std::io::Cursor;
use std::path::Path;

use image::metadata::Orientation;
use image::{imageops, ImageDecoder, ImageFormat, ImageReader, RgbImage};
use rayon::prelude::*;

use crate::mapa::Imagem;
use crate::omap::Resultado;

/// Limites da resolução com que se trabalha, em pontos por polegada.
pub const RESOLUCOES: std::ops::RangeInclusive<f64> = 50.0..=5000.0;
/// Até esta diferença, as duas resoluções são a mesma: há programas que as arredondam.
const IGUAIS: f64 = 0.005;

pub struct Lida {
    /// Sem transparências, de pé e com píxeis quadrados.
    pub imagem: Imagem,
    /// Pontos por polegada, se o ficheiro os disser.
    pub ppp: Option<f64>,
    /// As resoluções do ficheiro, de lado e de alto, se eram diferentes e a imagem foi esticada para as igualar.
    pub esticada: Option<[f64; 2]>,
}

/// Lê uma imagem de um ficheiro.
pub fn abrir(caminho: &Path) -> Resultado<Lida> {
    let erro = |e: &dyn std::fmt::Display| format!("Não foi possível abrir a imagem {}.\n{e}", caminho.file_name().unwrap_or_default().to_string_lossy());
    ler(&std::fs::read(caminho).map_err(|e| erro(&e))?).map_err(|e| erro(&e))
}

pub fn ler(dados: &[u8]) -> Resultado<Lida> {
    let mut leitor = ImageReader::new(Cursor::new(dados)).with_guessed_format().map_err(|e| e.to_string())?;
    let formato = leitor.format().filter(|f| matches!(f, ImageFormat::Png | ImageFormat::Jpeg)).ok_or("São aceites imagens PNG e JPEG.")?;
    leitor.no_limits();
    let mut decifrador = leitor.into_decoder().map_err(|e| e.to_string())?;
    let exif = decifrador.exif_metadata().ok().flatten();
    let rotacao = decifrador.orientation().unwrap_or(Orientation::NoTransforms);
    let mut lida = image::DynamicImage::from_decoder(decifrador).map_err(|e| e.to_string())?;
    lida.apply_orientation(rotacao);
    let (largura, altura) = (lida.width() as usize, lida.height() as usize);
    // O que for transparente fica com a cor do papel.
    let rgb = if lida.color().has_alpha() {
        lida.into_rgba8().as_raw().par_chunks_exact(4).map(|p| {
            let a = p[3] as u32;
            [0, 1, 2].map(|i| ((p[i] as u32 * a + 255 * (255 - a) + 127) / 255) as u8)
        }).collect()
    } else {
        lida.into_rgb8().as_raw().par_chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect()
    };
    let imagem = Imagem { largura, altura, rgb };
    let ppp = if formato == ImageFormat::Png { do_png(dados) } else { do_jfif(dados) };
    let Some(mut ppp) = ppp.and_then(credivel).or_else(|| exif.as_deref().and_then(do_exif).and_then(credivel)) else {
        return Ok(Lida { imagem, ppp: None, esticada: None });
    };
    use Orientation::*;
    if matches!(rotacao, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) {
        ppp.reverse();
    }
    let maior = ppp[0].max(ppp[1]);
    if (ppp[0] / ppp[1] - 1.0).abs() < IGUAIS {
        return Ok(Lida { imagem, ppp: Some(ppp[0]), esticada: None });
    }
    // Só se acrescentam píxeis, para não perder pormenor.
    let [l, a] = [(largura, ppp[0]), (altura, ppp[1])].map(|(n, p)| (n as f64 * maior / p).round() as usize);
    Ok(Lida { imagem: esticar(imagem, l, a), ppp: Some(maior), esticada: Some(ppp) })
}

/// A mesma imagem com outro número de píxeis.
pub fn esticar(i: Imagem, largura: usize, altura: usize) -> Imagem {
    let de = RgbImage::from_raw(i.largura as u32, i.altura as u32, i.rgb.into_flattened()).expect("tamanho certo");
    let nova = imageops::resize(&de, largura as u32, altura as u32, imageops::FilterType::Triangle);
    Imagem { largura, altura, rgb: nova.as_raw().as_chunks::<3>().0.to_vec() }
}

/// Muitos programas escrevem 72 ou 96 sem saberem a resolução.
fn credivel(ppp: [f64; 2]) -> Option<[f64; 2]> {
    ppp.iter().all(|p| *p > 100.0 && *p <= *RESOLUCOES.end()).then(|| ppp.map(|p| (p * 10.0).round() / 10.0))
}

/// Pontos por polegada, de lado e de alto, do bloco pHYs de um PNG.
fn do_png(dados: &[u8]) -> Option<[f64; 2]> {
    let mut i = 8;
    loop {
        let bloco = dados.get(i..)?;
        let numero = |onde: usize| Some(u32::from_be_bytes(bloco.get(onde..onde + 4)?.try_into().ok()?));
        match bloco.get(4..8)? {
            b"pHYs" => return (*bloco.get(16)? == 1).then_some([numero(8)?, numero(12)?].map(|v| v as f64 * 0.0254)),
            b"IDAT" => return None,
            _ => i += 12 + numero(0)? as usize,
        }
    }
}

/// Pontos por polegada, de lado e de alto, do cabeçalho JFIF de um JPEG.
fn do_jfif(dados: &[u8]) -> Option<[f64; 2]> {
    let j = dados.windows(5).take(1024).position(|w| w == b"JFIF\0")?;
    let v = dados.get(j + 7..j + 12)?;
    let polegada = match v[0] {
        1 => 1.0,
        2 => 2.54,
        _ => return None,
    };
    Some([[v[1], v[2]], [v[3], v[4]]].map(|v| u16::from_be_bytes(v) as f64 * polegada))
}

/// Pontos por polegada, de lado e de alto, do primeiro diretório de um EXIF.
fn do_exif(d: &[u8]) -> Option<[f64; 2]> {
    let direto = match d.get(..4)? {
        b"II*\0" => false,
        b"MM\0*" => true,
        _ => return None,
    };
    let curto = |onde: usize| {
        let v = d.get(onde..onde + 2)?.try_into().ok()?;
        Some(if direto { u16::from_be_bytes(v) } else { u16::from_le_bytes(v) })
    };
    let longo = |onde: usize| {
        let v = d.get(onde..onde + 4)?.try_into().ok()?;
        Some(if direto { u32::from_be_bytes(v) } else { u32::from_le_bytes(v) } as usize)
    };
    let lista = longo(4)?;
    let campo = |numero: u16| (0..curto(lista)? as usize).map(|n| lista + 2 + 12 * n).find(|&c| curto(c) == Some(numero)).map(|c| c + 8);
    let fracao = |onde: usize| Some(longo(longo(onde)?)? as f64 / longo(longo(onde)? + 4)? as f64);
    let polegada = match campo(0x0128).and_then(curto) {
        Some(3) => 2.54,
        Some(1) => return None,
        _ => 1.0,
    };
    Some([fracao(campo(0x011A)?)?, fracao(campo(0x011B)?)?].map(|v| v * polegada))
}

#[cfg(test)]
mod testes {
    use super::*;
    use image::codecs::jpeg::{JpegEncoder, PixelDensity, PixelDensityUnit};
    use image::ImageEncoder;

    /// Dados EXIF com a rotação e a resolução em cada direção.
    fn exif(rotacao: u16, ppp: [u32; 2]) -> Vec<u8> {
        let mut d = b"II*\0\x08\0\0\0\x04\0".to_vec();
        let mut campo = |numero: u16, tipo: u16, valor: u32| {
            d.extend([numero.to_le_bytes(), tipo.to_le_bytes()].concat());
            d.extend([1u32.to_le_bytes(), valor.to_le_bytes()].concat());
        };
        campo(0x0112, 3, rotacao as u32);
        campo(0x011A, 5, 62);
        campo(0x011B, 5, 70);
        campo(0x0128, 3, 2);
        d.extend([0; 4]);
        for v in ppp {
            d.extend([v.to_le_bytes(), 1u32.to_le_bytes()].concat());
        }
        d
    }

    /// Papel branco com o canto de cima, à esquerda, a preto.
    fn desenho(l: u32, a: u32) -> RgbImage {
        RgbImage::from_fn(l, a, |x, y| image::Rgb(if x < l / 2 && y < a / 2 { [0; 3] } else { [255; 3] }))
    }

    fn jpeg(densidade: Option<PixelDensity>, exif: Option<Vec<u8>>) -> Vec<u8> {
        let mut saida = Vec::new();
        let mut e = JpegEncoder::new_with_quality(&mut saida, 100);
        if let Some(d) = densidade {
            e.set_pixel_density(d);
        }
        if let Some(x) = exif {
            e.set_exif_metadata(x).unwrap();
        }
        e.encode_image(&desenho(80, 40)).unwrap();
        saida
    }

    /// Um PNG com o bloco pHYs, em píxeis por metro.
    fn png(x: u32, y: u32) -> Vec<u8> {
        let mut d = Vec::new();
        desenho(80, 40).write_to(&mut Cursor::new(&mut d), ImageFormat::Png).unwrap();
        let corpo = [b"pHYs".as_slice(), &x.to_be_bytes(), &y.to_be_bytes(), &[1]].concat();
        let soma = corpo.iter().fold(!0u32, |c, &b| (0..8).fold(c ^ b as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }));
        let bloco = [&9u32.to_be_bytes(), corpo.as_slice(), &(!soma).to_be_bytes()].concat();
        d.splice(33..33, bloco); // a seguir ao cabeçalho
        d
    }

    fn preto(i: &Imagem, x: usize, y: usize) -> bool {
        i.rgb[y * i.largura + x][0] < 60
    }

    #[test]
    fn a_resolucao_de_um_png() {
        let l = ler(&png(11811, 11811)).unwrap();
        assert_eq!((l.ppp, l.imagem.largura, l.imagem.altura, l.esticada), (Some(300.0), 80, 40, None));
        assert_eq!(ler(&png(2835, 2835)).unwrap().ppp, None, "72 ppp é o que muitos programas escrevem sem saberem");
    }

    #[test]
    fn pixeis_que_nao_sao_quadrados_passam_a_ser() {
        // 254 ppp de lado e 127 de alto: a folha tem 8 mm por 8 mm.
        let l = ler(&png(10000, 5000)).unwrap();
        assert_eq!((l.ppp, l.imagem.largura, l.imagem.altura, l.esticada), (Some(254.0), 80, 80, Some([254.0, 127.0])));
        assert!(preto(&l.imagem, 20, 30) && !preto(&l.imagem, 20, 50) && !preto(&l.imagem, 60, 20));
    }

    #[test]
    fn a_resolucao_de_um_jpeg() {
        let com = |x, unit| jpeg(Some(PixelDensity { density: (x, x), unit }), None);
        assert_eq!(ler(&com(300, PixelDensityUnit::Inches)).unwrap().ppp, Some(300.0));
        assert_eq!(ler(&com(100, PixelDensityUnit::Centimeters)).unwrap().ppp, Some(254.0));
        assert_eq!(ler(&com(1, PixelDensityUnit::PixelAspectRatio)).unwrap().ppp, None);
    }

    #[test]
    fn a_resolucao_que_so_vem_no_exif() {
        assert_eq!(ler(&jpeg(None, Some(exif(1, [400, 400])))).unwrap().ppp, Some(400.0));
    }

    #[test]
    fn uma_imagem_deitada_fica_de_pe() {
        // 6: rodar um quarto de volta no sentido dos ponteiros do relógio.
        let l = ler(&jpeg(None, Some(exif(6, [300, 300])))).unwrap();
        assert_eq!((l.imagem.largura, l.imagem.altura), (40, 80));
        assert!(preto(&l.imagem, 30, 20) && !preto(&l.imagem, 10, 20) && !preto(&l.imagem, 30, 60));
    }

    #[test]
    fn dados_estragados_dao_um_erro() {
        for d in [&b""[..], b"nada", &png(11811, 11811)[..50], b"GIF89a\x01\0\x01\0\0\0\0"] {
            assert!(ler(d).is_err());
        }
        // Um EXIF cortado a meio não impede a leitura.
        for n in 0..exif(6, [300, 300]).len() {
            let _ = do_exif(&exif(6, [300, 300])[..n]);
        }
    }
}
