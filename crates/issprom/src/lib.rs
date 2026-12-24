//! Regras dos mapas de sprint, segundo a norma ISSprOM 2019.
//!
//! Os códigos com algarismos a mais (513.7, 515.9 e outros) são símbolos auxiliares, acrescentados
//! ao ficheiro pelo reconhecimento.

pub mod reconhecer;

use mapcomposer_comum::conferir::Norma;
use mapcomposer_comum::mapa::{Mapa, Peca};
use mapcomposer_comum::medida::medir;
use mapcomposer_comum::omap::{com_filhos_mut, Ficheiro, Resultado};
use xmltree::Element;

/// Bordo tracejado dos caminhos não pavimentados (505), quando o caminho não é uma linha só.
pub const BORDO_DE_CAMINHO: &str = "505.9";
/// Vegetação impenetrável da edição 2019-2, que falta no conjunto de símbolos do Mapper.
pub const IMPENETRAVEL: &str = "411";

/// Talude em que os riscos foram omitidos, como a norma permite; quem desenha usa-o nas partes da linha sem riscos.
pub const TALUDE_SEM_RISCOS: &str = "104.9";

/// Acrescenta ao ficheiro os símbolos de que as regras precisam e que ele não tenha.
pub fn completar(ficheiro: &mut Ficheiro) -> Resultado<()> {
    // Cor medida em duas exportações do OCAD: (0, 115, 74) e (0, 128, 83).
    let verde = ficheiro.acrescentar_cor("Brown 100%", "Dark green", [1.0, 0.0, 0.2, 0.52])?;
    ficheiro.acrescentar_simbolo("410", IMPENETRAVEL, "Vegetation: impassable (ISSprOM 2019-2)", |s| {
        com_filhos_mut(s, "area_symbol", &mut |a| por(a, "inner_color", verde));
    })?;
    ficheiro.acrescentar_simbolo("104", TALUDE_SEM_RISCOS, "Earth bank, tags omitted", |s| {
        com_filhos_mut(s, "line_symbol", &mut |l| l.children.retain(|c| c.as_element().is_none_or(|c| c.name != "mid_symbol")));
    })?;
    ficheiro.acrescentar_simbolo("501.1", BORDO_DE_CAMINHO, "Unpaved footpath or track, edge", |s| {
        com_filhos_mut(s, "line_symbol", &mut |l| por(l, "line_width", 140));
    })
}

fn por(e: &mut Element, atributo: &str, valor: impl ToString) {
    e.attributes.insert(atributo.into(), valor.to_string());
}

pub fn norma() -> Norma {
    Norma {
        familias: vec![
            vec!["101", "102", "103", "104", TALUDE_SEM_RISCOS],
            vec!["305", "306"],
            vec!["515", "515.9", "513.7", "513.1", "513.2", "501.1", BORDO_DE_CAMINHO],
            vec!["408.3", "406.2", "410.1"],
            vec!["417", "418", "419"],
        ],
        trocos: vec![vec!["104", TALUDE_SEM_RISCOS, "101"], vec!["515", "515.9"]],
        lisos: vec!["101", "102", "103", "305", "306", "601.5", "302.6"],
        areas: vec![
            "521.3", "522.3", "501.11", "501.5", "301.3", "301.1", "302.1", "214", "520", IMPENETRAVEL, "410", "408", "406", "401", "403", "405",
        ],
        linhas: vec!["501.1", "513.7", "515", "101", "102", "305", "410.1", "408.3", "406.2"],
        pontos: vec!["204.9", "513.8", "204", "205", "524", "109"],
    }
}

/// As escadas com quebras têm os degraus certos à partida: não se mexe nelas.
pub fn fixo(peca: &Peca) -> bool {
    peca.codigo.starts_with("532.") && peca.codigo.len() == 7 && peca.aneis[0].len() > 2
}

/// Brancos que as árvores podem usar, conforme o que tapam: tudo, o pavimento, ou só o verde e o amarelo.
const BRANCOS: [&str; 3] = ["White for railway", "White over light brown", "White over green"];

/// Escolhe o branco das árvores que mais aproxima o desenho da imagem e grava-o nos símbolos.
///
/// Os mapas não estão todos feitos da mesma maneira: nuns, o branco à volta e no meio das árvores
/// tapa as curvas de nível e o pavimento; noutros, não.
pub fn escolher_brancos(mapa: &mut Mapa, ficheiro: &mut Ficheiro) -> Option<&'static str> {
    let brancas: Vec<String> = ficheiro.conjunto.cores.iter().filter(|(_, c)| **c == [255; 3]).map(|(p, _)| p.to_string()).collect();
    let mut aplicar = |mapa: &mut Mapa, nome: &str| {
        let nova = ficheiro.conjunto.nomes_das_cores.iter().find(|(_, n)| *n == nome).map(|(p, _)| p.to_string())?;
        ficheiro.alterar(|raiz| com_filhos_mut(raiz, "symbol", &mut |s| {
            if s.attributes.get("code").is_some_and(|c| ["417", "418", "419"].contains(&c.as_str())) {
                trocar_cores(s, &brancas, &nova);
            }
        }));
        mapa.trocar_conjunto(ficheiro.conjunto.clone());
        mapa.aprender_cores();
        Some(medir(mapa, &mapa.desenhar()).sem_folga)
    };
    let provas: Vec<(f64, &str)> = BRANCOS.iter().filter_map(|&nome| Some((aplicar(mapa, nome)?, nome))).collect();
    let (_, nome) = provas.into_iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
    aplicar(mapa, nome).map(|_| nome)
}

/// Troca algumas cores por outra, num símbolo e em tudo o que ele tem dentro.
fn trocar_cores(e: &mut Element, antigas: &[String], nova: &str) {
    for (nome, valor) in e.attributes.iter_mut() {
        if nome.ends_with("color") && antigas.contains(valor) {
            *valor = nova.to_string();
        }
    }
    e.children.iter_mut().filter_map(|c| c.as_mut_element()).for_each(|f| trocar_cores(f, antigas, nova));
}
