//! A resolução de uma imagem de um mapa de sprint, quando o ficheiro não a diz ou se desconfia do que ele diz.

use mapcomposer_comum::desenho::Janela;
use mapcomposer_comum::mapa::{Imagem, Mapa};
use mapcomposer_comum::medida::medir;
use mapcomposer_comum::omap::{Ficheiro, Resultado};
use mapcomposer_comum::resolucao;

use crate::{fixo, reconhecer, simbolos, SIMBOLOS};

/// Milímetros entre duas linhas de norte num mapa de sprint: os da ISSprOM (símbolo 601) e os que se veem noutros mapas.
const ENTRE_LINHAS: [f64; 2] = [30.0, 50.0];
/// Duas resoluções são a mesma até esta diferença.
const IGUAL: f64 = 0.03;
/// Se outra resolução der um erro só um pouco maior do que a escolhida, avisa-se.
const DUVIDA: f64 = 1.4;
const HABITUAIS: [f64; 9] = [150.0, 200.0, 250.0, 254.0, 300.0, 350.0, 400.0, 500.0, 600.0];
/// Lado, em píxeis, da parte da imagem em que se experimentam as resoluções, e passo com que se procura.
const ZONA: i32 = 700;
const PASSO: i32 = 100;

/// A resolução da imagem, de onde veio, e um aviso se houver dúvidas. `escrita` é a que o ficheiro diz.
pub fn descobrir(imagem: &Imagem, escrita: Option<f64>) -> Resultado<(f64, &'static str, String)> {
    let linhas: Vec<f64> = resolucao::passo(imagem).map(|passo| ENTRE_LINHAS.map(|mm| redonda(passo / mm * 25.4))).into_iter().flatten().collect();
    let concordam = |a: f64, b: f64| (a / b - 1.0).abs() < IGUAL;
    match escrita {
        Some(e) if linhas.is_empty() || concordam(e, linhas[0]) => return Ok((e, "do ficheiro", String::new())),
        None if linhas.is_empty() => return Err("A imagem não diz a resolução e não se encontraram três linhas de norte: indique-a com --ppp.".into()),
        _ => {}
    }
    // Nem todos os mapas têm as linhas de norte à mesma distância: fica a resolução com que os símbolos se reconhecem melhor.
    let zona = imagem.recortar(zona_cheia(imagem));
    let mut ensaios: Vec<(f64, f64)> = escrita.into_iter().chain(linhas).filter(|p| (100.0..1300.0).contains(p)).map(|p| (erro_com(&zona, p), p)).collect();
    ensaios.sort_by(|a, b| a.0.total_cmp(&b.0));
    let &(melhor, ppp) = ensaios.first().filter(|m| m.0.is_finite()).ok_or("Não se conseguiu calcular a resolução: indique-a com --ppp.")?;
    let duvida = ensaios.iter().find(|e| !concordam(e.1, ppp) && e.0 < DUVIDA * melhor)
        .map(|e| format!("ATENÇÃO: a resolução é duvidosa; se o mapa sair com símbolos errados, repita com --ppp {}.", e.1));
    Ok((ppp, if escrita.is_some_and(|e| concordam(e, ppp)) { "do ficheiro" } else { "das linhas de norte" }, duvida.unwrap_or_default()))
}

/// As resoluções habituais, se a medida lhes ficar muito perto.
fn redonda(ppp: f64) -> f64 {
    HABITUAIS.into_iter().find(|h| (ppp / h - 1.0).abs() < 0.004).unwrap_or((10.0 * ppp).round() / 10.0)
}

/// A parte da imagem com mais desenho, onde se experimentam as resoluções.
fn zona_cheia(i: &Imagem) -> Janela {
    let (w, h) = (i.largura as i32, i.altura as i32);
    let (l, a) = (ZONA.min(w), ZONA.min(h));
    let cheia = |x0: i32, y0: i32| {
        (y0..y0 + a).step_by(3).flat_map(|y| (x0 + 1..x0 + l).step_by(3).map(move |x| (x, y))).filter(|&(x, y)| {
            let k = (y * w + x) as usize;
            (0..3).any(|c| i.rgb[k][c].abs_diff(i.rgb[k - 1][c]) > 60)
        }).count()
    };
    let sitios = |total: i32, lado: i32| (0..=(total - lado) / PASSO).map(move |n| n * PASSO);
    let (x0, y0) = sitios(h, a).flat_map(|y| sitios(w, l).map(move |x| (x, y))).max_by_key(|&(x, y)| cheia(x, y)).unwrap_or((0, 0));
    Janela { x0, y0, x1: x0 + l, y1: y0 + a }
}

/// O erro com que se reconhece uma imagem com uma resolução; infinito se não se reconhecer nada.
fn erro_com(imagem: &Imagem, ppp: f64) -> f64 {
    let medido = || -> Resultado<f64> {
        let mut ficheiro = Ficheiro::ler(SIMBOLOS)?;
        simbolos::preparar(&mut ficheiro)?;
        let achado = reconhecer::reconhecer(imagem, ppp, &mut ficheiro)?;
        let conta = achado.tramas.v.iter().map(|t| !t).collect();
        let copia = Imagem { largura: imagem.largura, altura: imagem.altura, rgb: imagem.rgb.clone() };
        let mut mapa = Mapa::novo(copia, Some(conta), ficheiro.conjunto.clone(), &achado.objetos, ppp)?;
        mapa.aprender_cores();
        mapa.refinar(1, None, &fixo);
        Ok(medir(&mapa, &mapa.desenhar()).erro)
    };
    // Com uma resolução absurda, o reconhecimento pode parar a meio.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(medido)).ok().and_then(Result::ok).unwrap_or(f64::INFINITY)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn uma_resolucao_quase_redonda_e_redonda() {
        assert_eq!([299.9, 300.2, 496.04, 190.52].map(redonda), [300.0, 300.0, 496.0, 190.5]);
    }
}
