//! Converte a imagem de um mapa, de sprint ou de floresta, em .omap e em .ocd.

use std::path::{Path, PathBuf};

use mapcomposer_comum::ajuste::Ajuste;
use mapcomposer_comum::desenho::Janela;
use mapcomposer_comum::geometria::{achatar, ao_segmento, Caixa, Ponto};
use mapcomposer_comum::mapa::Imagem;
use mapcomposer_comum::omap::{Ficheiro, Resultado, Tipo};
use mapcomposer_comum::reler::Ciclo;
use mapcomposer_comum::{ocd, progresso, recorte, resolucao};

const SPRINT: &[u8] = mapcomposer_issprom::SIMBOLOS;
const FLORESTA: &[u8] = include_bytes!("../simbolos/isom-2017-2-15000.omap");
/// O que se lê a mais à volta da zona, em milímetros do mapa: um objeto cortado pela margem lê-se mal.
const FOLGA: f64 = 4.0;
/// Parte da conversão que fica para gravar o resultado.
pub const GRAVAR: f64 = 0.02;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Norma {
    Sprint,
    Floresta,
}

impl Norma {
    pub const TODAS: [Norma; 2] = [Norma::Sprint, Norma::Floresta];

    pub fn nome(self) -> &'static str {
        match self {
            Norma::Sprint => "Sprint (ISSprOM 2019)",
            Norma::Floresta => "Floresta (ISOM 2017-2)",
        }
    }

    pub fn escalas(self) -> &'static [u32] {
        match self {
            Norma::Sprint => &[4000],
            Norma::Floresta => &[15000, 10000, 7500, 5000, 4000],
        }
    }
}

/// O que a pessoa ajusta no ciclo que volta a ler as zonas com mais erro. O resto fica como o conversor o tem.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Repasse {
    /// Quantas vezes, no máximo, se procuram e releem essas zonas.
    pub voltas: u32,
    /// Quantas se releem em cada volta, a começar pelas piores.
    pub zonas: u32,
    /// Erro do mapa, em percentagem, em que já se pode parar.
    pub meta: f64,
    /// Soluções diferentes que se experimentam para cada objeto.
    pub hipoteses: u32,
    /// Até quantas partes de lado se divide cada píxel; com zero, a imagem não se volta a ler.
    pub divisoes: u32,
}

impl Repasse {
    pub fn da_norma(norma: Norma) -> Self {
        let c = ciclo(norma);
        Repasse { voltas: c.voltas as u32, zonas: c.zonas as u32, meta: c.meta, hipoteses: c.hipoteses as u32, divisoes: c.niveis.iter().max().map_or(0, |&n| n as u32) }
    }

    /// Tal como o conversor lê os ajustes.
    pub fn escrever(&self) -> String {
        let niveis = if self.divisoes == 0 { "0".into() } else { (1..=self.divisoes).map(|n| n.to_string()).collect::<Vec<_>>().join(",") };
        format!("voltas={} zonas={} meta={} hipoteses={} niveis={niveis}", self.voltas, self.zonas, self.meta, self.hipoteses)
    }
}

pub fn ciclo(norma: Norma) -> Ciclo {
    if norma == Norma::Sprint { Ciclo::default() } else { mapcomposer_isom::ciclo() }
}

/// O que se converte.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Definicoes {
    pub norma: Norma,
    pub escala: u32,
    /// Com zero, descobre-se na imagem.
    pub ppp: f64,
    /// Um rascunho, sem o que mais demora para o que melhora.
    pub rapido: bool,
    pub repasse: Repasse,
    /// Fica só com as curvas de nível.
    pub so_curvas: bool,
    /// O que se faz à imagem do ficheiro antes de a converter.
    pub ajuste: Ajuste,
    /// Em píxeis da imagem já ajustada; sem zona, converte-se a imagem inteira.
    pub zona: Option<Janela>,
}

impl Definicoes {
    pub fn novas(norma: Norma, escala: u32, ppp: f64) -> Self {
        Definicoes { norma, escala, ppp, rapido: false, repasse: Repasse::da_norma(norma), so_curvas: false, ajuste: Ajuste::default(), zona: None }
    }
}

/// O que fica na pasta de uma conversão.
pub fn ficheiro(pasta: &Path, extensao: &str) -> PathBuf {
    pasta.join(format!("mapa.{extensao}"))
}

/// O canto da imagem de onde contam as coordenadas do mapa convertido.
pub fn canto(d: &Definicoes, largura: usize, altura: usize) -> [f64; 2] {
    com_folga(d, largura, altura).map_or([0.0; 2], |j| [j.x0 as f64, j.y0 as f64])
}

pub fn com_folga(d: &Definicoes, largura: usize, altura: usize) -> Option<Janela> {
    let folga = (FOLGA / 25.4 * d.ppp).ceil() as i32;
    d.zona.map(|z| Janela {
        x0: (z.x0 - folga).max(0), y0: (z.y0 - folga).max(0),
        x1: (z.x1 + folga).min(largura as i32), y1: (z.y1 + folga).min(altura as i32),
    })
}

/// A resolução da imagem, de onde veio e um aviso, se houver dúvidas.
pub fn descobrir(imagem: &Imagem, escrita: Option<f64>, d: &Definicoes) -> Resultado<(f64, &'static str, String)> {
    if d.norma == Norma::Sprint {
        return mapcomposer_issprom::resolucao::descobrir(imagem, escrita);
    }
    if let Some(ppp) = escrita {
        return Ok((ppp, "do ficheiro", String::new()));
    }
    let passo = resolucao::passo(imagem).ok_or("A imagem não diz a resolução e não se encontraram três linhas de norte: indique-a.")?;
    Ok((pontos_por_polegada(passo, d.norma, d.escala), "das linhas de norte", String::new()))
}

/// Curvas de nível, mestras e auxiliares (101, 102 e 103, e os sinais de declive delas), iguais nas duas normas.
pub fn e_curva_de_nivel(codigo: &str) -> bool {
    matches!(codigo.split('.').next(), Some("101" | "102" | "103"))
}

/// Bocados de curva desenhados por cima de outra maior, que no mapa inteiro o olho não separa, mas que à parte só estorvam.
fn repetidas(linhas: &[Vec<Ponto>], ppp: f64) -> Vec<bool> {
    // Mais perto do que isto, em milímetros no papel, os dois traços tocam-se. É uma tolerância deste programa, não um valor da norma.
    let perto = 0.15 * ppp / 25.4;
    let caixas: Vec<Caixa> = linhas.iter().map(|l| Caixa::de(l.iter().copied())).collect();
    let lado = |c: &Caixa| (c.0[2] - c.0[0]).hypot(c.0[3] - c.0[1]);
    (0..linhas.len()).map(|i| !linhas[i].is_empty() && (0..linhas.len()).any(|j| {
        lado(&caixas[j]) > lado(&caixas[i]) && caixas[j].alargar(perto).toca(&caixas[i])
            && linhas[i].iter().all(|&p| linhas[j].windows(2).any(|s| ao_segmento(p, s[0], s[1]) <= perto))
    })).collect()
}

/// Tira o que não é curva de nível e os bocados repetidos.
fn ficar_com_curvas<T>(objetos: &mut Vec<T>, ppp: f64, codigo: impl Fn(&T) -> &str, linha: impl Fn(&T) -> Vec<Ponto>) {
    objetos.retain(|o| e_curva_de_nivel(codigo(o)));
    let mut fora = repetidas(&objetos.iter().map(linha).collect::<Vec<_>>(), ppp).into_iter();
    objetos.retain(|_| !fora.next().unwrap());
}

/// Converte a imagem, já ajustada, e grava o mapa em .omap e em .ocd. Devolve o erro, o número de objetos e um aviso, se houver algum a dar.
pub fn converter(imagem: Imagem, d: &Definicoes, pasta: &Path) -> Resultado<(f64, usize, Option<String>)> {
    let (largura, altura) = (imagem.largura, imagem.altura);
    let lida = com_folga(d, largura, altura);
    let imagem = match lida {
        Some(j) => imagem.recortar(j),
        None => imagem,
    };
    // Os objetos contam do centro do primeiro píxel da parte lida.
    let caixa = lida.zip(d.zona).map(|(j, z)| {
        Caixa([z.x0 - j.x0, z.y0 - j.y0, z.x1 - j.x0, z.y1 - j.y0].map(|v| v as f64 - 0.5))
    });
    let simbolos = pasta.join("simbolos.omap");
    let erro = |e: std::io::Error| format!("Não foi possível escrever na pasta temporária: {e}");
    std::fs::write(&simbolos, if d.norma == Norma::Sprint { SPRINT } else { FLORESTA }).map_err(erro)?;
    let (omap, ocad) = (ficheiro(pasta, "omap"), ficheiro(pasta, "ocd"));
    let ciclo = ciclo(d.norma).com(&d.repasse.escrever())?;
    let nada = || match d.so_curvas {
        true => "Não se encontraram curvas de nível. Confirme a norma, a escala e a resolução.".to_string(),
        false => "Não se reconheceu nenhum símbolo. Confirme a norma, a escala e a resolução.".to_string(),
    };
    match d.norma {
        Norma::Sprint => {
            let mut f = Ficheiro::abrir(&simbolos)?;
            use mapcomposer_issprom::passos;
            let (mut objetos, erro) = passos::converter(imagem, d.ppp, &mut f, if d.rapido { passos::PASSOS_RAPIDOS } else { passos::PASSOS }, &ciclo)?;
            progresso::etapa("Gravar o mapa", 1.0 - GRAVAR, 1.0);
            if let Some(c) = caixa {
                objetos = recorte::recortar(objetos, &c);
            }
            if d.so_curvas {
                ficar_com_curvas(&mut objetos, d.ppp, |o| &o.codigo, |o| if o.tipo == Tipo::Linha { o.aneis.iter().flat_map(|a| achatar(a)).collect() } else { Vec::new() });
            }
            if objetos.is_empty() {
                return Err(nada());
            }
            f.gravar(&omap, &objetos, d.ppp)?;
            f.gravar(&ocad, &objetos, d.ppp)?;
            Ok((erro, objetos.len(), None))
        }
        Norma::Floresta => {
            use mapcomposer_isom as isom;
            let meio = [imagem.largura as f64 / 2.0, imagem.altura as f64 / 2.0];
            let i = isom::imagem::Grelha { w: imagem.largura, h: imagem.altura, v: imagem.rgb };
            let mut c = isom::converter_com(&i, &simbolos, d.ppp, d.escala as f64, if d.rapido { isom::PASSOS_RAPIDOS } else { isom::PASSOS }, &ciclo, &omap)?;
            progresso::etapa("Gravar o mapa", 1.0 - GRAVAR, 1.0);
            if let Some(caixa) = &caixa {
                c.recortar(caixa);
            }
            if d.so_curvas {
                ficar_com_curvas(&mut c.objetos, d.ppp, |o| &o.codigo, |o| if let isom::omap::Forma::Linha(a) = &o.forma { isom::curvas::achatar(a) } else { Vec::new() });
            }
            if c.objetos.is_empty() {
                return Err(nada());
            }
            let raiz = c.modelo.preencher(&c.objetos)?;
            isom::omap::gravar(&raiz, &omap)?;
            let certa = c.modelo.para_ocad(&c.objetos, meio, false)?;
            ocd::gravar(certa.as_ref().unwrap_or(&raiz), &ocad)?;
            let aviso = (certa.is_none() && !d.so_curvas).then(|| "No ficheiro .ocd, as riscas e os pontos das áreas podem ficar um pouco deslocados.".into());
            Ok((c.erro, c.objetos.len(), aviso))
        }
    }
}

/// Milímetros entre duas linhas de norte no papel (símbolo 601): 300 m no terreno na ISOM, 30 mm na ISSprOM.
pub fn entre_linhas(norma: Norma, escala: u32) -> f64 {
    match norma {
        Norma::Floresta => 300_000.0 / escala as f64,
        Norma::Sprint => 30.0,
    }
}

pub fn pontos_por_polegada(passo: f64, norma: Norma, escala: u32) -> f64 {
    (passo / entre_linhas(norma, escala) * 25.4 * 10.0).round() / 10.0
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_as_curvas_de_nivel_e_os_sinais_delas() {
        assert!(["101", "101.1", "102", "103", "103.1"].iter().all(|c| e_curva_de_nivel(c)));
        assert!(["104", "104.1", "105", "1010", "201", "515.9", ""].iter().all(|c| !e_curva_de_nivel(c)));
    }

    #[test]
    fn um_bocado_por_cima_de_outra_curva_e_repetido() {
        let longa: Vec<Ponto> = (0..100).map(|x| [x as f64, 0.0]).collect();
        let l = [longa.clone(), vec![[20.0, 0.5], [30.0, 0.5]], vec![[20.0, 5.0], [30.0, 5.0]], vec![[95.0, 0.0], [120.0, 0.0]], Vec::new()];
        assert_eq!(repetidas(&l, 254.0), [false, true, false, false, false]);
        // Duas iguais não se apagam uma à outra.
        assert_eq!(repetidas(&[longa.clone(), longa], 254.0), [false, false]);
    }
}
