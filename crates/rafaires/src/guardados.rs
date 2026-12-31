//! Os ajustes de cada imagem, guardados na conta de quem usa o computador, para se retomarem ao abri-la outra vez.
//!
//! A imagem reconhece-se pelo conteúdo do ficheiro, que nunca se altera; pode mudar de nome ou de pasta.

use std::path::{Path, PathBuf};

use mapcomposer_comum::ajuste::Ajuste;
use mapcomposer_comum::leitura::RESOLUCOES;
use serde::{Deserialize, Serialize};

/// Até onde se pode esticar a imagem: larguras entre metade e o dobro.
pub const PROPORCOES: std::ops::RangeInclusive<f64> = 0.5..=2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Guardado {
    pub quartos: u8,
    pub proporcao: f64,
    pub angulo: f64,
    /// A área a usar, em píxeis da imagem ajustada, se o resto estiver escondido.
    pub recorte_px: Option<[f64; 4]>,
    /// A resolução, se não for a que o ficheiro diz.
    pub ppp: Option<f64>,
}

impl Guardado {
    pub fn novo(a: Ajuste, recorte_px: Option<[f64; 4]>, ppp: Option<f64>) -> Self {
        Guardado { quartos: a.quartos, proporcao: a.proporcao, angulo: a.angulo, recorte_px, ppp }
    }

    pub fn ajuste(&self) -> Ajuste {
        Ajuste { quartos: self.quartos, proporcao: self.proporcao, angulo: self.angulo }
    }

    fn vazio(&self) -> bool {
        self.ajuste() == Ajuste::default() && self.recorte_px.is_none() && self.ppp.is_none()
    }

    /// O ficheiro pode ter sido mexido à mão.
    fn valido(&self) -> bool {
        self.quartos < 4 && PROPORCOES.contains(&self.proporcao) && (-45.0..=45.0).contains(&self.angulo)
            && self.ppp.is_none_or(|p| RESOLUCOES.contains(&p)) && self.recorte_px.is_none_or(|r| r[0] < r[2] && r[1] < r[3])
    }
}

/// Onde se guardam os ajustes desta imagem.
fn caminho(pasta: &Path, imagem: &Path) -> Option<PathBuf> {
    let dados = std::fs::read(imagem).ok()?;
    let marca = dados.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    Some(pasta.join(format!("{marca:016x}-{}.json", dados.len())))
}

pub fn ler(pasta: &Path, imagem: &Path) -> Option<Guardado> {
    let texto = std::fs::read_to_string(caminho(pasta, imagem)?).ok()?;
    serde_json::from_str::<Guardado>(&texto).ok().filter(|g| g.valido() && !g.vazio())
}

/// Sem nada a guardar, apaga o que houvesse.
pub fn guardar(pasta: &Path, imagem: &Path, g: &Guardado) -> Result<(), String> {
    let Some(c) = caminho(pasta, imagem) else { return Ok(()) };
    let erro = |e: std::io::Error| format!("{}: {e}", c.display());
    if g.vazio() {
        return if c.exists() { std::fs::remove_file(&c).map_err(erro) } else { Ok(()) };
    }
    std::fs::create_dir_all(pasta).map_err(erro)?;
    let novo = c.with_extension("novo");
    std::fs::write(&novo, serde_json::to_string_pretty(g).map_err(|e| e.to_string())?).map_err(erro)?;
    std::fs::rename(&novo, &c).map_err(erro)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn os_ajustes_voltam_com_a_mesma_imagem_e_so_com_ela() {
        let pasta = std::env::temp_dir().join(format!("rafaires-guardados-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let (a, b, onde) = (pasta.join("a.png"), pasta.join("b.png"), pasta.join("ajustes"));
        std::fs::write(&a, "uma imagem").unwrap();
        std::fs::write(&b, "outra").unwrap();
        let g = Guardado::novo(Ajuste { quartos: 1, proporcao: 1.02, angulo: -1.25 }, Some([1.0, 2.0, 300.0, 400.0]), Some(254.0));
        guardar(&onde, &a, &g).unwrap();
        assert_eq!((ler(&onde, &a), ler(&onde, &b)), (Some(g), None));
        std::fs::rename(&a, &b).unwrap();
        assert_eq!(ler(&onde, &b), Some(g));
        // Um valor impossível não se usa.
        guardar(&onde, &b, &Guardado { proporcao: 0.0, ..g }).unwrap();
        assert_eq!(ler(&onde, &b), None);
        guardar(&onde, &b, &Guardado::novo(Ajuste::default(), None, None)).unwrap();
        assert_eq!(std::fs::read_dir(&onde).unwrap().count(), 0);
        std::fs::remove_dir_all(pasta).unwrap();
    }
}
