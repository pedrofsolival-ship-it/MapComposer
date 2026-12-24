//! Da imagem aos objetos do mapa.

pub mod areas;
pub mod cores;

use mapcomposer_comum::geometria::Anel;
use mapcomposer_comum::manchas::Mascara;
use mapcomposer_comum::mapa::Imagem;
use mapcomposer_comum::omap::{Objeto, Tipo};

use cores::{ampliar, classificar, Paleta};

/// Resolução abaixo da qual a imagem se amplia para separar os traços finos.
const PPP_MINIMO: f64 = 450.0;

/// Os objetos reconhecidos na imagem, em píxeis dela.
pub fn reconhecer(imagem: &Imagem, ppp: f64) -> Vec<Objeto> {
    let k = (PPP_MINIMO / ppp).ceil().max(1.0) as usize;
    let mm = ppp / 25.4 * k as f64;
    let paleta = Paleta::aprender(imagem);
    let cores = classificar(&ampliar(imagem, k), &paleta);
    let escondido = Mascara::nova(cores.largura, cores.altura, false);
    let mapa = areas::mapa_de_areas(&cores, &escondido, mm);
    let mut objetos: Vec<Objeto> = areas::extrair_areas(&mapa, mm).into_iter()
        .filter(|a| a.0 != "405") // o papel já é branco
        .map(|(codigo, aneis)| Objeto { codigo: codigo.into(), tipo: Tipo::Area, aneis, angulo: 0.0 }).collect();
    objetos.iter_mut().flat_map(|o| &mut o.aneis).for_each(|a| reduzir(a, k));
    objetos
}

/// Passa da imagem ampliada para a original.
fn reduzir(anel: &mut Anel, k: usize) {
    let k = k as f64;
    anel.iter_mut().for_each(|v| (v.x, v.y) = ((v.x + 0.5) / k - 0.5, (v.y + 0.5) / k - 0.5));
}
