//! Regras dos mapas de sprint, segundo a norma ISSprOM 2019.
//!
//! Os códigos com algarismos a mais (513.7, 515.9 e outros) são símbolos auxiliares, acrescentados
//! ao ficheiro pelo reconhecimento.

use mapcomposer_comum::conferir::Norma;
use mapcomposer_comum::mapa::Peca;

pub fn norma() -> Norma {
    Norma {
        familias: vec![
            vec!["101", "102", "103"],
            vec!["305", "306"],
            vec!["515", "515.9", "513.7", "513.1", "513.2", "501.1"],
            vec!["408.3", "406.2", "410.1"],
            vec!["417", "418", "419"],
        ],
        lisos: vec!["101", "102", "103", "305", "306", "601.5", "302.6"],
        areas: vec![
            "521.3", "522.3", "501.11", "501.5", "301.3", "301.1", "302.1", "214", "520", "410", "408", "406", "401", "403", "405",
        ],
        linhas: vec!["501.1", "513.7", "515", "101", "102", "305", "410.1", "408.3", "406.2"],
        pontos: vec!["204.9", "513.8", "204", "205", "524", "109"],
    }
}

/// As escadas com quebras têm os degraus certos à partida: não se mexe nelas.
pub fn fixo(peca: &Peca) -> bool {
    peca.codigo.starts_with("532.") && peca.codigo.len() == 7 && peca.aneis[0].len() > 2
}
