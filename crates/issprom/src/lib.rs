//! Regras dos mapas de sprint, segundo a norma ISSprOM 2019.
//!
//! Os códigos com algarismos a mais (513.7, 515.9 e outros) são símbolos auxiliares, acrescentados
//! ao ficheiro pelo reconhecimento.

pub mod passos;
pub mod reconhecer;
pub mod resolucao;
pub mod simbolos;

use mapcomposer_comum::conferir::Norma;
use mapcomposer_comum::mapa::{Mapa, Peca};
use mapcomposer_comum::medida::medir;
use mapcomposer_comum::omap::{com_filhos_mut, Ficheiro};

pub use simbolos::completar;
use simbolos::{ABERTO_CLARO, trocar_cores, ARVORE_ESCURA, BORDO_DE_CAMINHO, IMPENETRAVEL, TALUDE_SEM_RISCOS};

/// O conjunto de símbolos do OpenOrienteering Mapper que vem com o conversor.
pub const SIMBOLOS: &[u8] = include_bytes!("../simbolos/issprom-2019-4000.omap");

pub fn norma() -> Norma {
    Norma {
        familias: vec![
            vec!["101", "102", "103", "104", TALUDE_SEM_RISCOS],
            vec!["305", "306"],
            vec!["515", "515.9", "513.7", "513.1", "513.2", "501.1", BORDO_DE_CAMINHO],
            vec!["408.3", "406.2", "410.1"],
            vec!["417", "418", ARVORE_ESCURA, "419"],
        ],
        com_pontos: vec![vec!["513.7", "513.1", "513.2", "516"], vec!["515", "518"]],
        tracejar_pelo_erro: false,
        trocos: vec![vec!["104", TALUDE_SEM_RISCOS, "101"], vec!["515", "515.9"]],
        lisos: vec!["101", "102", "103", "305", "306", "601.5", "302.6"],
        areas: vec![
            "521.3", "522.3", "501.11", "501.5", "301.3", "301.1", "302.1", "214", "520", IMPENETRAVEL, "410", "408", "406", "401", ABERTO_CLARO, "403", "405",
        ],
        linhas: vec!["501.1", "513.7", "515", "101", "102", "305", "410.1", "408.3", "406.2"],
        pontos: vec!["204.9", "513.8", "204", "205", "524", "109"],
        pedras: vec!["204", "204.9", "205", "207", "207.1"],
        inteiros: vec!["522.1"],
        contornados: vec![["521", "521.3", "521.4"], ["522", "522.3", "522.4"]],
    }
}

/// As escadas com quebras têm os degraus certos à partida: não se mexe nelas.
pub fn fixo(peca: &Peca) -> bool {
    peca.codigo.starts_with("532.") && peca.codigo.len() == 7 && peca.aneis[0].len() > 2 && !peca.aneis[0][0].curvo()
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
            if s.attributes.get("code").is_some_and(|c| ["417", "418", ARVORE_ESCURA, "419"].contains(&c.as_str())) {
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
