//! Símbolos e cores de um mapa .omap, prontos a desenhar. Medidas em milésimos de milímetro.

use std::collections::HashMap;
use std::sync::Arc;

use xmltree::Element;

use crate::geometria::{achatar, volta_ao_inicio, Ponto};
use crate::omap::ler_coordenadas;

/// Cor de um símbolo: a prioridade com que se imprime (as menores ficam por cima).
pub type Cor = Option<u8>;

#[derive(Debug)]
pub enum Simbolo {
    Ponto(SimboloPonto),
    Linha(SimboloLinha),
    Area(SimboloArea),
    Composto(Vec<Arc<Simbolo>>),
    Outro,
}

#[derive(Debug, Default)]
pub struct SimboloPonto {
    pub raio: f64,
    pub cor: Cor,
    pub borda: f64,
    pub cor_da_borda: Cor,
    pub elementos: Vec<(Simbolo, Vec<Traco>)>,
}

/// Pontos já sem curvas de um elemento de um símbolo.
#[derive(Clone, Debug)]
pub struct Traco {
    pub pontos: Vec<Ponto>,
    pub fechado: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Ponta {
    #[default]
    Reta,
    Redonda,
    Quadrada,
}

#[derive(Debug, Default)]
pub struct SimboloLinha {
    pub cor: Cor,
    pub largura: f64,
    pub ponta: Ponta,
    pub uniao_redonda: bool,
    /// Comprimento do traço e do intervalo.
    pub tracejado: Option<Tracejado>,
    /// Cor, largura e distância do eixo da linha ao da borda, com sinal.
    pub bordas: Vec<(Cor, f64, f64)>,
    pub meio: Option<Meio>,
    /// Símbolos no início e no fim da linha.
    pub pontas: [Option<SimboloPonto>; 2],
    /// Símbolo em cada ponto de traço, como os postes de uma linha elétrica.
    pub no_traco: Option<SimboloPonto>,
}

impl SimboloLinha {
    /// De que lado da linha estão os símbolos repetidos: positivo à direita de quem a segue (y para
    /// baixo), negativo à esquerda e zero se for dos dois.
    pub fn lado(&self) -> f64 {
        let ys: Vec<f64> = self.meio.iter().flat_map(|m| &m.ponto.elementos).flat_map(|e| &e.1).flat_map(|t| &t.pontos).map(|p| p[1]).collect();
        let media = ys.iter().sum::<f64>() / ys.len().max(1) as f64;
        if media.abs() > 0.02 * self.largura { media.signum() } else { 0.0 }
    }
}

/// Medidas de uma linha tracejada.
#[derive(Debug, Clone, Copy)]
pub struct Tracejado {
    pub traco: f64,
    pub falha: f64,
    /// O primeiro e o último traço têm metade do comprimento.
    pub meias_pontas: bool,
}

/// Símbolo repetido ao longo de uma linha.
#[derive(Debug)]
pub struct Meio {
    pub ponto: SimboloPonto,
    pub passo: f64,
    pub fim: f64,
    pub sempre: bool,
}

#[derive(Debug, Default)]
pub struct SimboloArea {
    pub cor: Cor,
    pub tem_padroes: bool,
    /// As tramas da área. O conversor não as desenha; servem para mostrar o mapa.
    pub padroes: Vec<Padrao>,
}

/// Uma trama: linhas paralelas, contadas desde a origem das coordenadas.
#[derive(Debug)]
pub struct Padrao {
    /// Em radianos, no sentido contrário ao dos ponteiros do relógio.
    pub angulo: f64,
    /// Distância entre linhas.
    pub passo: f64,
    pub desvio: f64,
    pub motivo: Motivo,
}

#[derive(Debug)]
pub enum Motivo {
    Riscas { cor: Cor, largura: f64 },
    /// Símbolos ao longo de cada linha: distância entre eles e desvio do primeiro.
    Pontos { ponto: SimboloPonto, entre: f64, desvio: f64 },
}

impl Simbolo {
    /// Prioridade da cor, se o símbolo for uma área cheia e mais nada.
    pub fn so_cor(&self) -> Cor {
        match self {
            Simbolo::Area(a) if !a.tem_padroes => a.cor,
            _ => None,
        }
    }

    pub fn tem_padroes(&self) -> bool {
        match self {
            Simbolo::Area(a) => a.tem_padroes,
            Simbolo::Composto(p) => p.iter().any(|s| s.tem_padroes()),
            _ => false,
        }
    }

    pub fn e_area(&self) -> bool {
        match self {
            Simbolo::Area(_) => true,
            Simbolo::Composto(partes) => partes.iter().any(|p| p.e_area()),
            _ => false,
        }
    }

    /// Linha contínua sem bordos nem símbolos ao longo dela: pode desenhar-se por partes.
    pub fn traco_simples(&self) -> bool {
        matches!(self, Simbolo::Linha(l) if l.tracejado.is_none() && l.bordas.is_empty() && l.meio.is_none())
    }

    /// Afastamento máximo entre a linha e o que ela pinta para cada lado, sem contar os símbolos ao longo dela, em
    /// milésimos de milímetro.
    pub fn meia_largura(&self) -> f64 {
        match self {
            Simbolo::Linha(l) => l.bordas.iter().map(|(_, largura, desvio)| desvio.abs() + largura / 2.0).fold(l.largura / 2.0, f64::max),
            Simbolo::Composto(s) => s.iter().map(|s| s.meia_largura()).fold(0.0, f64::max),
            _ => 0.0,
        }
    }

    pub fn tem_meio(&self) -> bool {
        matches!(self, Simbolo::Linha(l) if l.meio.is_some())
    }

    /// A mesma linha sem os símbolos ao longo dela, se os tiver e no resto for um traço contínuo.
    pub fn sem_riscos(&self) -> Option<Simbolo> {
        let Simbolo::Linha(l) = self else { return None };
        (l.meio.is_some() && l.tracejado.is_none() && l.bordas.is_empty())
            .then(|| Simbolo::Linha(SimboloLinha { cor: l.cor, largura: l.largura, ponta: l.ponta, uniao_redonda: l.uniao_redonda, ..Default::default() }))
    }

    /// Linha contínua, sem nada que dependa do comprimento dela.
    pub fn linha_simples(&self) -> bool {
        matches!(self, Simbolo::Linha(l) if l.meio.is_none() && l.tracejado.is_none())
    }

    /// Cor que ocupa mais o símbolo, para o associar a uma cor da imagem.
    pub fn cor_principal(&self) -> Cor {
        match self {
            Simbolo::Ponto(p) => p.cor.or(p.cor_da_borda),
            Simbolo::Linha(l) => l.cor,
            Simbolo::Area(a) => a.cor,
            Simbolo::Composto(partes) => partes.iter().find_map(|p| p.cor_principal()),
            Simbolo::Outro => None,
        }
    }
}

/// Símbolos e cores de um ficheiro.
pub struct Conjunto {
    pub por_codigo: HashMap<String, Arc<Simbolo>>,
    /// Cor RGB de cada prioridade.
    pub cores: HashMap<u8, [u8; 3]>,
    pub nomes_das_cores: HashMap<u8, String>,
}

pub fn elementos<'a>(e: &'a Element, nome: &'a str) -> impl Iterator<Item = &'a Element> {
    e.children.iter().filter_map(|c| c.as_element()).filter(move |c| c.name == nome)
}

pub fn filho<'a>(e: &'a Element, nome: &'a str) -> Option<&'a Element> {
    elementos(e, nome).next()
}

pub fn numero(e: &Element, nome: &str) -> f64 {
    e.attributes.get(nome).and_then(|v| v.parse().ok()).unwrap_or(0.0)
}

fn cor(e: &Element, nome: &str) -> Cor {
    e.attributes.get(nome).and_then(|v| v.parse::<i32>().ok()).and_then(|v| u8::try_from(v).ok())
}

impl Conjunto {
    pub fn ler(raiz: &Element) -> Self {
        let (mut cores, mut nomes_das_cores) = (HashMap::new(), HashMap::new());
        for c in filho(raiz, "colors").into_iter().flat_map(|e| elementos(e, "color")) {
            let Some(prioridade) = cor(c, "priority") else { continue };
            let k = numero(c, "k");
            let rgb = ["c", "m", "y"].map(|t| (255.0 * (1.0 - (numero(c, t) + k).min(1.0))).round() as u8);
            cores.insert(prioridade, rgb);
            nomes_das_cores.insert(prioridade, c.attributes.get("name").cloned().unwrap_or_default());
        }
        let mut por_id: HashMap<&str, Arc<Simbolo>> = HashMap::new();
        let mut por_codigo = HashMap::new();
        let lista: Vec<&Element> = simbolos_do_mapa(raiz).collect();
        // Os compostos referem outros símbolos: ficam para o fim, que podem apontar para a frente.
        for composto in [false, true] {
            for s in &lista {
                if (s.attributes.get("type").map(String::as_str) == Some("16")) != composto {
                    continue;
                }
                let simbolo = Arc::new(ler_simbolo(s, &por_id));
                if let Some(id) = s.attributes.get("id") {
                    por_id.insert(id, simbolo.clone());
                }
                if let Some(codigo) = s.attributes.get("code").filter(|c| !c.is_empty()) {
                    por_codigo.entry(codigo.clone()).or_insert(simbolo);
                }
            }
        }
        Conjunto { por_codigo, cores, nomes_das_cores }
    }
}

/// Os símbolos do mapa, sem os que estão dentro de outros.
pub fn simbolos_do_mapa(raiz: &Element) -> impl Iterator<Item = &Element> {
    let dentro = filho(raiz, "barrier").unwrap_or(raiz);
    filho(raiz, "symbols").or_else(|| filho(dentro, "symbols")).into_iter().flat_map(|e| elementos(e, "symbol"))
}

/// Um símbolo que não refere outros.
pub fn simbolo_isolado(s: &Element) -> Simbolo {
    ler_simbolo(s, &HashMap::new())
}

fn ler_simbolo(s: &Element, por_id: &HashMap<&str, Arc<Simbolo>>) -> Simbolo {
    if let Some(e) = filho(s, "point_symbol") {
        return Simbolo::Ponto(ler_ponto(e, por_id));
    }
    if let Some(e) = filho(s, "line_symbol") {
        return Simbolo::Linha(ler_linha(e, por_id));
    }
    if let Some(e) = filho(s, "area_symbol") {
        let padroes = elementos(e, "pattern").filter_map(|p| ler_padrao(p, por_id)).collect();
        return Simbolo::Area(SimboloArea { cor: cor(e, "inner_color"), tem_padroes: filho(e, "pattern").is_some(), padroes });
    }
    if let Some(e) = filho(s, "combined_symbol") {
        let partes = elementos(e, "part").filter_map(|p| match p.attributes.get("symbol") {
            Some(id) => por_id.get(id.as_str()).cloned(),
            None => filho(p, "symbol").map(|s| Arc::new(ler_simbolo(s, por_id))),
        });
        return Simbolo::Composto(partes.collect());
    }
    Simbolo::Outro
}

fn ler_padrao(e: &Element, por_id: &HashMap<&str, Arc<Simbolo>>) -> Option<Padrao> {
    let motivo = if e.attributes.get("type").map(String::as_str) == Some("1") {
        Motivo::Riscas { cor: cor(e, "color"), largura: numero(e, "line_width") }
    } else {
        let ponto = ler_ponto(filho(filho(e, "symbol")?, "point_symbol")?, por_id);
        Motivo::Pontos { ponto, entre: numero(e, "point_distance"), desvio: numero(e, "offset_along_line") }
    };
    Some(Padrao { angulo: numero(e, "angle"), passo: numero(e, "line_spacing"), desvio: numero(e, "line_offset"), motivo })
}

fn ler_ponto(e: &Element, por_id: &HashMap<&str, Arc<Simbolo>>) -> SimboloPonto {
    let elementos = elementos(e, "element").filter_map(|parte| {
        let simbolo = ler_simbolo(filho(parte, "symbol")?, por_id);
        let texto = filho(filho(parte, "object")?, "coords")?.get_text()?;
        let tracos = ler_coordenadas(&texto).iter()
            .map(|a| Traco { pontos: achatar(a), fechado: volta_ao_inicio(a) }).collect();
        Some((simbolo, tracos))
    });
    SimboloPonto {
        raio: numero(e, "inner_radius"),
        cor: cor(e, "inner_color"),
        borda: numero(e, "outer_width"),
        cor_da_borda: cor(e, "outer_color"),
        elementos: elementos.collect(),
    }
}

fn ler_linha(e: &Element, por_id: &HashMap<&str, Arc<Simbolo>>) -> SimboloLinha {
    let largura = numero(e, "line_width");
    let verdadeiro = |nome: &str| e.attributes.get(nome).map(String::as_str) == Some("true");
    let lidas: Vec<&Element> = filho(e, "borders").into_iter().flat_map(|b| elementos(b, "border")).collect();
    let mut bordas = Vec::new();
    for (i, b) in lidas.iter().enumerate() {
        let desvio = (largura + numero(b, "width")) / 2.0 + numero(b, "shift");
        for lado in if lidas.len() == 1 { vec![1.0, -1.0] } else if i == 0 { vec![1.0] } else { vec![-1.0] } {
            bordas.push((cor(b, "color"), numero(b, "width"), lado * desvio));
        }
    }
    let ponto = |n: &str| filho(e, n).and_then(|m| filho(m, "symbol")).and_then(|s| filho(s, "point_symbol")).map(|p| ler_ponto(p, por_id));
    let meio = filho(e, "mid_symbol").and_then(|m| filho(m, "symbol")).and_then(|s| filho(s, "point_symbol")).map(|p| Meio {
        ponto: ler_ponto(p, por_id),
        passo: numero(e, "segment_length"),
        fim: numero(e, "end_length"),
        sempre: verdadeiro("show_at_least_one_symbol"),
    }).filter(|m| m.passo > 0.0 && (m.ponto.cor.is_some() || m.ponto.cor_da_borda.is_some() || !m.ponto.elementos.is_empty()));
    SimboloLinha {
        cor: cor(e, "color"),
        largura,
        ponta: match numero(e, "cap_style") as i32 {
            1 => Ponta::Redonda,
            2 => Ponta::Quadrada,
            _ => Ponta::Reta,
        },
        uniao_redonda: numero(e, "join_style") as i32 == 2,
        tracejado: verdadeiro("dashed").then(|| Tracejado {
            traco: numero(e, "dash_length"),
            falha: numero(e, "break_length"),
            meias_pontas: verdadeiro("half_outer_dashes"),
        }),
        bordas,
        meio,
        pontas: ["start_symbol", "end_symbol"].map(ponto),
        no_traco: ponto("dash_symbol"),
    }
}
