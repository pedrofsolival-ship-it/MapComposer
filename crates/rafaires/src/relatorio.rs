//! Relatório dos erros que a pessoa assinala no mapa convertido.
//!
//! Cada ponto leva tudo o que é preciso para se encontrar e repetir o erro noutro computador: o sítio, o que lá está
//! desenhado, como o mapa foi convertido e um recorte da imagem e do mapa. Grava-se em JSON.

use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use base64::prelude::{Engine, BASE64_STANDARD};
use eframe::egui::ColorImage;
use mapcomposer_comum::ajuste::Ajuste;
use mapcomposer_comum::desenho::{Forma, Janela as Retangulo, Tela, VAZIO};
use mapcomposer_comum::geometria::{Caixa, Ponto};
use mapcomposer_comum::omap::Resultado;
use serde::{Deserialize, Serialize};

use crate::abrir::{ImagemAberta, MapaAberto, BASE};
use crate::alinhar::Encaixe;
use crate::conversao::{Definicoes, Norma};
use crate::desenhar::{desenhar, Pedido};

const FORMATO: &str = "rafaires-relatorio-de-erros";
const VERSAO: u32 = 1;
const UNIDADES: &str = "Os valores em px são píxeis da imagem inteira, contados do canto de cima, à esquerda. Os valores em mm são os do mapa impresso, \
    contados da origem do ficheiro .omap, com y para baixo. As caixas são [x mínimo, y mínimo, x máximo, y máximo]. Os recortes são PNG em base64.";
/// Do ponto até à margem do recorte, em milímetros do mapa.
const RECORTE: f64 = 6.0;
/// Até onde se procuram os símbolos à volta do ponto, em milímetros do mapa.
const PERTO: f64 = 1.5;
/// Símbolos que se guardam em cada ponto, no máximo.
const SIMBOLOS: usize = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TipoDeErro {
    #[default]
    PorIndicar,
    Falta,
    AMais,
    SimboloErrado,
    PosicaoOuForma,
    CorErrada,
    Outro,
}

impl TipoDeErro {
    pub const TODOS: [TipoDeErro; 7] = [Self::PorIndicar, Self::Falta, Self::AMais, Self::SimboloErrado, Self::PosicaoOuForma, Self::CorErrada, Self::Outro];

    pub fn nome(self) -> &'static str {
        match self {
            Self::PorIndicar => "Por indicar",
            Self::Falta => "Falta",
            Self::AMais => "Está a mais",
            Self::SimboloErrado => "Símbolo errado",
            Self::PosicaoOuForma => "Forma ou posição",
            Self::CorErrada => "Cor errada",
            Self::Outro => "Outro",
        }
    }
}

/// A imagem a que os pontos se referem.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DaImagem {
    pub nome: String,
    pub largura: usize,
    pub altura: usize,
    /// Tamanho do ficheiro, para distinguir versões da mesma imagem.
    pub bytes: Option<u64>,
    pub ppp_do_ficheiro: Option<f64>,
    /// Quartos de volta, proporção e ângulo com que a pessoa pôs a imagem direita, por esta ordem; sem eles, é a do ficheiro.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ajuste: Option<[f64; 3]>,
}

fn do_ajuste(a: &Ajuste) -> Option<[f64; 3]> {
    (*a != Ajuste::default()).then_some([a.quartos as f64, a.proporcao, a.angulo])
}

impl DaImagem {
    pub fn de(i: &ImagemAberta) -> Self {
        let n = &i.niveis[0];
        DaImagem { nome: i.nome.clone(), largura: n.largura, altura: n.altura, bytes: std::fs::metadata(&i.caminho).ok().map(|m| m.len()), ppp_do_ficheiro: i.ppp, ajuste: do_ajuste(&i.ajuste) }
    }

    /// O nome e o tamanho chegam: o ficheiro pode ter sido gravado outra vez.
    pub fn e_a_mesma(&self, o: &DaImagem) -> bool {
        self.nome == o.nome && self.largura == o.largura && self.altura == o.altura && self.ajuste == o.ajuste
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DoMapa {
    pub nome: String,
    pub norma: String,
    pub escala: u32,
    pub ppp: f64,
    /// Onde a origem do mapa fica na imagem.
    pub desvio_px: Ponto,
}

/// Como o mapa foi convertido; não se sabe se veio de um ficheiro.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DaConversao {
    pub norma: String,
    pub escala: u32,
    pub ppp: f64,
    /// Sem zona, converteu-se a imagem inteira.
    pub zona_px: Option<[i32; 4]>,
    /// Rápido ou final, e os ajustes do ciclo; os relatórios antigos não os dizem.
    #[serde(default)]
    pub modo: Option<String>,
    #[serde(default)]
    pub ciclo: Option<String>,
    /// Gravaram-se só as curvas de nível.
    #[serde(default)]
    pub so_curvas: bool,
}

impl DaConversao {
    pub fn de(d: &Definicoes) -> Self {
        DaConversao {
            norma: if d.norma == Norma::Sprint { "sprint" } else { "floresta" }.into(),
            escala: d.escala,
            ppp: d.ppp,
            zona_px: d.zona.map(|z| [z.x0, z.y0, z.x1, z.y1]),
            modo: Some(if d.rapido { "rapido" } else { "final" }.into()),
            ciclo: Some(d.repasse.escrever()),
            so_curvas: d.so_curvas,
        }
    }
}

/// Um objeto do mapa junto do ponto.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoLocal {
    pub codigo: String,
    pub nome: String,
    /// Do ponto ao desenho do objeto; zero se o ponto estiver em cima dele.
    pub distancia_mm: f64,
    pub caixa_px: [f64; 4],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recorte {
    pub caixa_px: [f64; 4],
    pub imagem_png: String,
    pub mapa_png: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PontoDeErro {
    /// Não muda quando se apagam outros pontos.
    pub numero: u32,
    pub tipo: TipoDeErro,
    pub descricao: String,
    #[serde(default)]
    pub como_devia_ser: String,
    /// Código e nome do símbolo da norma que devia lá estar.
    #[serde(default)]
    pub simbolo_certo: Option<String>,
    pub posicao_px: Ponto,
    pub posicao_no_mapa_mm: Ponto,
    /// Versão do programa que mostrava o mapa.
    pub programa: String,
    pub mapa: DoMapa,
    pub conversao: Option<DaConversao>,
    /// Do mais próximo para o mais distante.
    pub simbolos_no_local: Vec<NoLocal>,
    pub recorte: Recorte,
}

#[derive(Serialize, Deserialize)]
struct Ficheiro {
    formato: String,
    versao_do_formato: u32,
    unidades: String,
    imagem: DaImagem,
    pontos: Vec<PontoDeErro>,
    /// Zonas em que a imagem se dividiu para a rever, e as que já foram vistas.
    #[serde(default)]
    zonas: usize,
    #[serde(default)]
    zonas_vistas_px: Vec<[f64; 4]>,
}

#[derive(Default)]
pub struct Relatorio {
    pub imagem: Option<DaImagem>,
    pub pontos: Vec<PontoDeErro>,
    pub zonas: usize,
    pub vistas: Vec<[f64; 4]>,
    /// Há alterações que a pessoa ainda não exportou.
    pub por_exportar: bool,
    /// Há alterações que ainda não estão no rascunho.
    pub por_guardar: bool,
}

fn arredondar(v: f64, casas: i32) -> f64 {
    let k = 10f64.powi(casas);
    (v * k).round() / k
}

impl Relatorio {
    /// Junta um ponto e devolve o número dele.
    pub fn assinalar(&mut self, em: Ponto, imagem: &Arc<ImagemAberta>, mapa: &Arc<MapaAberto>, encaixe: Encaixe, conversao: Option<DaConversao>) -> Resultado<u32> {
        let recorte = recortar(em, imagem, mapa, encaixe)?;
        let numero = self.pontos.iter().map(|p| p.numero).max().unwrap_or(0) + 1;
        self.imagem = Some(DaImagem::de(imagem));
        self.pontos.push(PontoDeErro {
            numero,
            tipo: TipoDeErro::default(),
            descricao: String::new(),
            como_devia_ser: String::new(),
            simbolo_certo: None,
            posicao_px: em.map(|v| arredondar(v, 1)),
            posicao_no_mapa_mm: no_mapa(em, encaixe).map(|v| arredondar(v / BASE * 25.4, 2)),
            programa: format!("Rafaires {}", env!("CARGO_PKG_VERSION")),
            mapa: DoMapa { nome: mapa.nome.clone(), norma: mapa.norma.clone(), escala: mapa.escala, ppp: encaixe.ppp, desvio_px: encaixe.desvio },
            conversao,
            simbolos_no_local: no_local(em, mapa, encaixe),
            recorte,
        });
        self.mudou();
        Ok(numero)
    }

    pub fn mudou(&mut self) {
        (self.por_exportar, self.por_guardar) = (true, true);
    }

    pub fn apagar(&mut self, numero: u32) {
        self.pontos.retain(|p| p.numero != numero);
        self.mudou();
        self.por_exportar = !self.pontos.is_empty();
    }

    pub fn exportar(&mut self, destino: &Path) -> Resultado<()> {
        self.escrever(destino)?;
        self.por_exportar = false;
        Ok(())
    }

    /// Guarda o trabalho por acabar. Uma falha a meio não estraga o rascunho anterior.
    pub fn guardar(&mut self, rascunho: &Path) -> Resultado<()> {
        let erro = |e: std::io::Error| format!("{}\n{e}", rascunho.display());
        std::fs::create_dir_all(rascunho.parent().unwrap_or(rascunho)).map_err(erro)?;
        let novo = rascunho.with_extension("novo");
        self.escrever(&novo)?;
        std::fs::rename(&novo, rascunho).map_err(erro)?;
        self.por_guardar = false;
        Ok(())
    }

    fn escrever(&self, destino: &Path) -> Resultado<()> {
        let imagem = self.imagem.clone().ok_or("O relatório não tem pontos.")?;
        let f = Ficheiro { formato: FORMATO.into(), versao_do_formato: VERSAO, unidades: UNIDADES.into(), imagem, pontos: self.pontos.clone(),
            zonas: self.zonas, zonas_vistas_px: self.vistas.clone() };
        let texto = serde_json::to_string_pretty(&f).map_err(|e| e.to_string())?;
        std::fs::write(destino, texto).map_err(|e| format!("{}\n{e}", destino.display()))
    }

    pub fn abrir(caminho: &Path) -> Resultado<Self> {
        let nome = caminho.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let texto = std::fs::read_to_string(caminho).map_err(|e| format!("{nome}\n{e}"))?;
        let v: serde_json::Value = serde_json::from_str(&texto).map_err(|e| format!("O ficheiro {nome} está incompleto ou estragado.\n{e}"))?;
        if v["formato"] != FORMATO {
            return Err(format!("O ficheiro {nome} não é um relatório de erros do Rafaires."));
        }
        if v["versao_do_formato"].as_u64().is_none_or(|n| n > VERSAO as u64) {
            return Err(format!("O relatório {nome} foi feito por uma versão mais recente do Rafaires."));
        }
        let f: Ficheiro = serde_json::from_value(v).map_err(|e| format!("O ficheiro {nome} está incompleto ou estragado.\n{e}"))?;
        Ok(Relatorio { imagem: Some(f.imagem), pontos: f.pontos, zonas: f.zonas, vistas: f.zonas_vistas_px, por_exportar: false, por_guardar: true })
    }
}

/// O ponto nas coordenadas em que o mapa está guardado.
pub fn no_mapa(em: Ponto, e: Encaixe) -> Ponto {
    // O mapa conta do centro do primeiro píxel; a vista, do canto.
    [0, 1].map(|i| (em[i] - 0.5 - e.desvio[i]) / e.escala())
}

fn no_local(em: Ponto, mapa: &MapaAberto, encaixe: Encaixe) -> Vec<NoLocal> {
    const POR_MM: f64 = 10.0;
    const FINO: usize = 4;
    let (m, k) = (no_mapa(em, encaixe), POR_MM * 25.4 / BASE);
    let desvio = m.map(|v| -v * k); // o ponto fica na origem
    let raio = (PERTO * POR_MM) as i32;
    let janela = Retangulo { x0: -raio, y0: -raio, x1: raio + 1, y1: raio + 1 };
    let volta = Caixa::de([m]).alargar(PERTO / 25.4 * BASE);
    let mut perto: Vec<NoLocal> = mapa.objetos.iter().filter(|o| o.caixa.toca(&volta)).filter_map(|o| {
        let mut tela = Tela::vazia(janela, FINO);
        let formas = o.formas.iter().chain(o.tramas.iter().map(|t| &t.limite)); // numa trama conta a área toda
        formas.for_each(|f: &Forma| tela.pintar(&f.ampliada(k, desvio)));
        let (l, meio) = (tela.largura(), (tela.largura() as f64 - 1.0) / 2.0);
        let d = tela.v.iter().enumerate().filter(|(_, &t)| t != VAZIO).map(|(i, _)| {
            ((i % l) as f64 - meio).hypot((i / l) as f64 - meio) / FINO as f64 / POR_MM
        }).fold(f64::INFINITY, f64::min);
        let s = &mapa.simbolos[o.simbolo];
        (d <= PERTO).then(|| NoLocal {
            codigo: s.codigo.clone(),
            nome: s.nome.clone(),
            // A menos de meia casa, o ponto está em cima do desenho.
            distancia_mm: if d < 0.05 { 0.0 } else { arredondar(d, 1) },
            caixa_px: [0, 1, 2, 3].map(|i| arredondar(o.caixa.0[i] * encaixe.escala() + encaixe.desvio[i % 2] + 0.5, 1)),
        })
    }).collect();
    let tamanho = |n: &NoLocal| Caixa(n.caixa_px).tamanho();
    // À mesma distância, o objeto mais pequeno é o que mais provavelmente se quis indicar.
    perto.sort_by(|a, b| a.distancia_mm.total_cmp(&b.distancia_mm).then(tamanho(a).total_cmp(&tamanho(b))));
    perto.truncate(SIMBOLOS);
    perto
}

/// A imagem e o mapa à volta do ponto, com os píxeis da imagem.
fn recortar(em: Ponto, imagem: &Arc<ImagemAberta>, mapa: &Arc<MapaAberto>, encaixe: Encaixe) -> Resultado<Recorte> {
    let n = &imagem.niveis[0];
    let inteira = [n.largura as f64, n.altura as f64];
    let margem = (RECORTE / 25.4 * encaixe.ppp).round();
    let (de, ate) = ([0, 1].map(|e| (em[e].floor() - margem).max(0.0)), [0, 1].map(|e| (em[e].floor() + margem + 1.0).min(inteira[e])));
    let r = desenhar(&Pedido {
        imagem: Some(imagem.clone()), mapa: Some(mapa.clone()), encaixe, ocultos: Default::default(), origem: de, ampliacao: 1.0,
        largura: (ate[0] - de[0]) as usize, altura: (ate[1] - de[1]) as usize, papel: Caixa([0.0, 0.0, inteira[0], inteira[1]]),
    });
    Ok(Recorte { caixa_px: [de[0], de[1], ate[0], ate[1]], imagem_png: png(r.imagem)?, mapa_png: png(r.mapa)? })
}

fn png(c: Option<ColorImage>) -> Resultado<String> {
    let c = c.ok_or("Falta o recorte.")?;
    let rgb = c.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
    let i = image::RgbImage::from_raw(c.resolution()[0] as u32, c.resolution()[1] as u32, rgb).ok_or("O recorte tem um tamanho inesperado.")?;
    let mut dados = Cursor::new(Vec::new());
    i.write_to(&mut dados, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(BASE64_STANDARD.encode(dados.into_inner()))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::abrir::testes::mapa_de_ensaio;
    use mapcomposer_comum::mapa::Imagem;

    /// A 254 ppp, 1 mm são 10 píxeis.
    fn com_um_ponto(em: Ponto) -> Relatorio {
        let rgb = (0..200 * 150).map(|i| [(i % 200) as u8, (i / 200) as u8, 7]).collect();
        let imagem = ImagemAberta { nome: "a.png".into(), caminho: Default::default(), niveis: vec![Imagem { largura: 200, altura: 150, rgb }], ppp: None, passo: None, ..Default::default() };
        let mut r = Relatorio::default();
        let d = Definicoes { zona: Some(Retangulo { x0: 1, y0: 2, x1: 3, y1: 4 }), ..Definicoes::novas(Norma::Floresta, 7500, 254.0) };
        let n = r.assinalar(em, &Arc::new(imagem), &Arc::new(mapa_de_ensaio()), Encaixe { ppp: 254.0, desvio: [20.0, 10.0] }, Some(DaConversao::de(&d))).unwrap();
        assert_eq!(n, 1);
        r
    }

    #[test]
    fn o_ponto_diz_onde_esta_e_o_que_la_ha() {
        // O pântano vai de (2, 2) a (4, 4) mm; o ponto fica no meio dele, entre as riscas ou não.
        let p = &com_um_ponto([50.5, 40.5]).pontos[0];
        assert_eq!((p.posicao_px, p.posicao_no_mapa_mm), ([50.5, 40.5], [3.0, 3.0]));
        assert_eq!((p.simbolos_no_local[0].codigo.as_str(), p.simbolos_no_local[0].distancia_mm), ("308", 0.0));
        assert_eq!(p.simbolos_no_local[0].caixa_px, [40.5, 30.5, 60.5, 50.5]);
        // O muro de cima passa a 1 mm da origem, com 0,4 mm de largura.
        let p = &com_um_ponto([70.5, 30.5]).pontos[0];
        assert_eq!((p.simbolos_no_local[0].codigo.as_str(), p.simbolos_no_local[0].distancia_mm), ("515", 0.8));
        assert_eq!(p.conversao.as_ref().unwrap().zona_px, Some([1, 2, 3, 4]));
    }

    #[test]
    fn o_recorte_tem_os_pixeis_da_imagem_e_nao_sai_dela() {
        let p = &com_um_ponto([10.5, 80.5]).pontos[0];
        assert_eq!(p.recorte.caixa_px, [0.0, 20.0, 71.0, 141.0]);
        let ler = |t: &str| image::load_from_memory(&BASE64_STANDARD.decode(t).unwrap()).unwrap().into_rgb8();
        let (i, m) = (ler(&p.recorte.imagem_png), ler(&p.recorte.mapa_png));
        assert_eq!((i.dimensions(), m.dimensions()), ((71, 121), (71, 121)));
        assert_eq!(i.get_pixel(10, 60).0, [10, 80, 7]);
        assert_eq!(m.get_pixel(30, 20).0, [0; 3]); // muro da esquerda, em x = 1 mm
    }

    #[test]
    fn os_numeros_nao_mudam_e_o_ficheiro_volta_igual() {
        let mut r = com_um_ponto([50.5, 40.5]);
        r.pontos[0].numero = 4;
        r.pontos[0].descricao = "Falta o muro \"grande\"\nà direita".into();
        r.pontos[0].tipo = TipoDeErro::AMais;
        let c = std::env::temp_dir().join(format!("rafaires-relatorio-{}.json", std::process::id()));
        r.exportar(&c).unwrap();
        assert!(!r.por_exportar && std::fs::read_to_string(&c).unwrap().contains("\"a-mais\""));
        let lido = Relatorio::abrir(&c).unwrap();
        assert_eq!((&lido.pontos, &lido.imagem), (&r.pontos, &r.imagem));
        let texto = std::fs::read_to_string(&c).unwrap();
        for (mau, diz) in [(texto.replace("\"versao_do_formato\": 1", "\"versao_do_formato\": 2"), "mais recente"), ("{}".into(), "não é um relatório"), (texto[..200].into(), "estragado")] {
            std::fs::write(&c, mau).unwrap();
            assert!(Relatorio::abrir(&c).err().unwrap().contains(diz));
        }
        std::fs::remove_file(&c).unwrap();
        assert!(r.exportar(Path::new("/pasta/que/nao/existe/a.json")).is_err());
        r.apagar(4);
        assert!(r.pontos.is_empty() && !r.por_exportar);
    }
}
