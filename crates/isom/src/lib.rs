//! Conversão de imagens de mapas de floresta, com os símbolos da norma ISOM 2017-2.
//!
//! As medidas são as da norma, na escala base de 1:15 000. `u` é o número de píxeis por
//! milímetro da norma: num mapa a 1:7500 os símbolos são ampliados a 200% e `u` duplica.

pub mod acerto;
pub mod areas;
pub mod converter;
pub mod curvas;
pub mod desenho;
pub mod grafo;
pub mod imagem;
pub mod linhas;
pub mod morfologia;
pub mod omap;
pub mod origem;
pub mod tintas;
pub mod tramas;

pub const ESCALA_BASE: f64 = 15000.0;

pub fn pixeis_por_unidade(ppp: f64, escala: f64) -> f64 {
    ppp / 25.4 * ESCALA_BASE / escala
}
