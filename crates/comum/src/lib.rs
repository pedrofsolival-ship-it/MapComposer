//! Partes do conversor que não dependem da norma do mapa.
//!
//! Coordenadas em píxeis da imagem recebida, com o centro do primeiro píxel em (0, 0).

pub mod calibrar;
pub mod caneta;
mod completar;
pub mod conferir;
pub mod cores;
pub mod desenho;
pub mod endireitar;
pub mod escolha;
pub mod geometria;
pub mod grelha;
pub mod icone;
mod emendar;
mod juntar;
pub mod lote;
pub mod manchas;
pub mod mapa;
mod mascara;
pub mod medida;
pub mod nitidez;
pub mod ocd;
pub mod omap;
pub mod regras;
mod pedras;
pub mod refino;
pub mod reler;
pub mod resolucao;
mod riscos;
pub mod simbolos;
mod unir;
pub mod vetor;
