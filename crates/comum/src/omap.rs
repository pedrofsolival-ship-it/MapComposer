//! Leitura e escrita de mapas no formato OMAP (OpenOrienteering Mapper).

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::sync::Arc;

use xmltree::{Element, XMLNode};

use crate::geometria::{Anel, Vertice, CURVA, TRACO};
use crate::simbolos::{filho, simbolos_do_mapa, Conjunto, Simbolo};

const FECHO: u32 = 2 | 16; // ponto de fecho e fim de anel
const FIM_DE_ANEL: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    Ponto,
    Linha,
    Area,
}

/// Um objeto do mapa, em píxeis da imagem. Num ponto há um só vértice.
#[derive(Clone, Debug)]
pub struct Objeto {
    pub codigo: String,
    pub tipo: Tipo,
    pub aneis: Vec<Anel>,
    /// Rotação dos símbolos pontuais, em radianos, no sentido dos ponteiros do relógio.
    pub angulo: f64,
}

pub struct Ficheiro {
    raiz: Element,
    pub conjunto: Arc<Conjunto>,
    pub escala: u32,
}

pub type Resultado<T> = Result<T, String>;

/// Divide o texto das coordenadas em anéis, com as marcas de curva e de ponto de traço.
pub fn ler_coordenadas(texto: &str) -> Vec<Anel> {
    let (mut aneis, mut atual) = (Vec::new(), Anel::new());
    for item in texto.split(';') {
        let mut v = item.split_whitespace().filter_map(|n| n.parse::<i64>().ok());
        let (Some(x), Some(y)) = (v.next(), v.next()) else { continue };
        let marca = v.next().unwrap_or(0) as u32;
        atual.push(Vertice { x: x as f64, y: y as f64, marca: marca as u8 & (CURVA | TRACO) });
        if marca & FIM_DE_ANEL != 0 {
            aneis.push(std::mem::take(&mut atual));
        }
    }
    if !atual.is_empty() {
        aneis.push(atual);
    }
    aneis
}

/// Aplica uma alteração a todos os elementos com este nome, estejam onde estiverem.
pub fn com_filhos_mut<'a>(e: &'a mut Element, nome: &str, fazer: &mut dyn FnMut(&mut Element)) {
    for filho in e.children.iter_mut().filter_map(XMLNode::as_mut_element) {
        if filho.name == nome {
            fazer(filho);
        } else {
            com_filhos_mut(filho, nome, fazer);
        }
    }
}

fn descendentes<'a>(e: &'a Element, nome: &str, saida: &mut Vec<&'a Element>) {
    for filho in e.children.iter().filter_map(XMLNode::as_element) {
        if filho.name == nome {
            saida.push(filho);
        }
        descendentes(filho, nome, saida);
    }
}

impl Ficheiro {
    pub fn abrir(caminho: impl AsRef<Path>) -> Resultado<Self> {
        let caminho = caminho.as_ref();
        let erro = |e: &dyn std::fmt::Display| format!("Não foi possível ler {}: {e}", caminho.display());
        let ficheiro = File::open(caminho).map_err(|e| erro(&e))?;
        let raiz = Element::parse(BufReader::new(ficheiro)).map_err(|e| erro(&e))?;
        let escala = filho(&raiz, "georeferencing").and_then(|g| g.attributes.get("scale")?.parse().ok())
            .ok_or_else(|| erro(&"falta a escala"))?;
        Ok(Ficheiro { conjunto: Arc::new(Conjunto::ler(&raiz)), raiz, escala })
    }

    /// Altera cores ou símbolos do ficheiro.
    pub fn alterar(&mut self, alteracao: impl FnOnce(&mut Element)) {
        alteracao(&mut self.raiz);
        self.conjunto = Arc::new(Conjunto::ler(&self.raiz));
    }

    /// Objetos do mapa, exceto os textos. ppp: resolução da imagem a que passam as coordenadas.
    pub fn objetos(&self, ppp: f64) -> Vec<Objeto> {
        let k = ppp / 25400.0;
        let codigos: HashMap<&str, &str> = simbolos_do_mapa(&self.raiz)
            .filter_map(|s| Some((s.attributes.get("id")?.as_str(), s.attributes.get("code")?.as_str()))).collect();
        let mut listas = Vec::new();
        descendentes(&self.raiz, "objects", &mut listas);
        let mut saida = Vec::new();
        for o in listas.iter().flat_map(|l| l.children.iter().filter_map(XMLNode::as_element)) {
            let Some(codigo) = o.attributes.get("symbol").and_then(|id| codigos.get(id.as_str())) else { continue };
            let Some(simbolo) = self.conjunto.por_codigo.get(*codigo) else { continue };
            let Some(texto) = filho(o, "coords").and_then(|c| c.get_text()) else { continue };
            let tipo = match (o.attributes.get("type").map(String::as_str), simbolo.e_area()) {
                (Some("0"), _) => Tipo::Ponto,
                (Some("1"), true) => Tipo::Area,
                (Some("1"), false) => Tipo::Linha,
                _ => continue,
            };
            let mut aneis = ler_coordenadas(&texto);
            for anel in &mut aneis {
                if tipo == Tipo::Area && anel.len() > 2 && anel[0].p() == anel[anel.len() - 1].p() {
                    anel.pop(); // o anel fecha por si
                }
                for v in anel.iter_mut() {
                    v.x *= k;
                    v.y *= k;
                }
            }
            aneis.retain(|a| !a.is_empty());
            if aneis.is_empty() {
                continue;
            }
            let angulo = -o.attributes.get("rotation").and_then(|r| r.parse().ok()).unwrap_or(0.0);
            saida.push(Objeto { codigo: codigo.to_string(), tipo, aneis, angulo });
        }
        saida
    }

    /// Grava uma cópia do ficheiro com outros objetos.
    pub fn gravar(&self, caminho: impl AsRef<Path>, objetos: &[Objeto], ppp: f64) -> Resultado<()> {
        let ids: HashMap<&str, &str> = simbolos_do_mapa(&self.raiz)
            .filter_map(|s| Some((s.attributes.get("code")?.as_str(), s.attributes.get("id")?.as_str()))).collect();
        let mut nos = Vec::with_capacity(objetos.len());
        for o in objetos {
            let id = ids.get(o.codigo.as_str()).ok_or_else(|| format!("Símbolo inexistente no modelo: {}", o.codigo))?;
            nos.push(XMLNode::Element(escrever_objeto(o, id, 25400.0 / ppp)));
        }
        let mut raiz = self.raiz.clone();
        let mut nos = Some(nos);
        com_filhos_mut(&mut raiz, "objects", &mut |parte| {
            parte.children = nos.take().unwrap_or_default();
            parte.attributes.insert("count".into(), parte.children.len().to_string());
        });
        // Alguns programas recusam o nome antigo das coordenadas locais.
        com_filhos_mut(&mut raiz, "projected_crs", &mut |p| {
            if p.attributes.get("id").map(String::as_str) == Some("Local coordinates") {
                p.attributes.insert("id".into(), "Local".into());
            }
        });
        let erro = |e: &dyn std::fmt::Display| format!("Não foi possível gravar {}: {e}", caminho.as_ref().display());
        let ficheiro = File::create(&caminho).map_err(|e| erro(&e))?;
        raiz.write(BufWriter::new(ficheiro)).map_err(|e| erro(&e))
    }
}

fn elemento(nome: &str, atributos: &[(&str, String)]) -> Element {
    let mut e = Element::new(nome);
    e.attributes.extend(atributos.iter().map(|(n, v)| (n.to_string(), v.clone())));
    e
}

fn escrever_objeto(o: &Objeto, id: &str, um: f64) -> Element {
    let ponto = o.tipo == Tipo::Ponto;
    let mut e = elemento("object", &[("type", if ponto { "0" } else { "1" }.into()), ("symbol", id.into())]);
    if ponto && o.angulo != 0.0 {
        e.attributes.insert("rotation".into(), format!("{:.4}", -o.angulo));
    }
    let mut coordenadas: Vec<(i64, i64, u32)> = Vec::new();
    for anel in &o.aneis {
        let inicio = coordenadas.len();
        coordenadas.extend(anel.iter().map(|v| ((v.x * um).round() as i64, (v.y * um).round() as i64, v.marca as u32)));
        if o.tipo == Tipo::Area {
            let (x, y, _) = coordenadas[inicio];
            coordenadas.push((x, y, FECHO));
        }
    }
    let texto: String = coordenadas.iter()
        .map(|&(x, y, m)| if m == 0 { format!("{x} {y};") } else { format!("{x} {y} {m};") }).collect();
    let mut c = elemento("coords", &[("count", coordenadas.len().to_string())]);
    c.children.push(XMLNode::Text(texto));
    e.children.push(XMLNode::Element(c));
    if !ponto {
        let mut padrao = elemento("pattern", &[("rotation", "0".into())]);
        padrao.children.push(XMLNode::Element(elemento("coord", &[("x", "0".into()), ("y", "0".into())])));
        e.children.push(XMLNode::Element(padrao));
    }
    e
}

/// Tipo dos objetos de um símbolo que não seja pontual.
pub fn tipo_do_simbolo(s: &Simbolo) -> Tipo {
    match s {
        Simbolo::Ponto(_) => Tipo::Ponto,
        s if s.e_area() => Tipo::Area,
        _ => Tipo::Linha,
    }
}
