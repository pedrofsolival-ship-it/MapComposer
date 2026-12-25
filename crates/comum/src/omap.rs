//! Leitura e escrita de mapas no formato OMAP (OpenOrienteering Mapper).

use std::collections::{HashMap, HashSet};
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

#[derive(Clone)]
pub struct Ficheiro {
    raiz: Element,
    pub conjunto: Arc<Conjunto>,
    pub escala: u32,
    /// Símbolos acrescentados: só se gravam os que tiverem objetos.
    acrescentados: Vec<String>,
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

/// Atualiza o número de elementos escrito numa lista.
fn contar(lista: &mut Element, nome: &str) {
    let n = lista.children.iter().filter(|c| c.as_element().is_some_and(|e| e.name == nome)).count();
    if lista.attributes.contains_key("count") {
        lista.attributes.insert("count".into(), n.to_string());
    }
}

/// Desce uma posição todas as cores a partir da prioridade dada, em todo o ficheiro.
fn abrir_lugar(e: &mut Element, prioridade: i32) {
    for (nome, valor) in e.attributes.iter_mut() {
        if nome == "priority" || nome.ends_with("color") {
            if let Some(p) = valor.parse::<i32>().ok().filter(|&p| p >= prioridade) {
                *valor = (p + 1).to_string();
            }
        }
    }
    e.children.iter_mut().filter_map(XMLNode::as_mut_element).for_each(|f| abrir_lugar(f, prioridade));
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
        Self::ler(BufReader::new(ficheiro)).map_err(|e| erro(&e))
    }

    /// O mesmo, de um mapa que já está em memória.
    pub fn ler(dados: impl std::io::Read) -> Resultado<Self> {
        let raiz = Element::parse(dados).map_err(|e| e.to_string())?;
        let escala = filho(&raiz, "georeferencing").and_then(|g| g.attributes.get("scale")?.parse().ok()).ok_or("falta a escala")?;
        Ok(Ficheiro { conjunto: Arc::new(Conjunto::ler(&raiz)), raiz, escala, acrescentados: Vec::new() })
    }

    pub fn raiz(&self) -> &Element {
        &self.raiz
    }

    /// Uma cópia só com as cores e os símbolos.
    pub fn so_simbolos(&self) -> Self {
        let mut copia = self.clone();
        com_filhos_mut(&mut copia.raiz, "objects", &mut |o| o.children.clear());
        copia
    }

    /// Altera cores ou símbolos do ficheiro.
    pub fn alterar(&mut self, alteracao: impl FnOnce(&mut Element)) {
        alteracao(&mut self.raiz);
        self.conjunto = Arc::new(Conjunto::ler(&self.raiz));
    }

    /// Acrescenta um símbolo tirado de outro, se ainda não existir.
    pub fn acrescentar_simbolo(&mut self, base: &str, codigo: &str, nome: &str, alteracao: impl FnOnce(&mut Element)) -> Resultado<()> {
        if self.conjunto.por_codigo.contains_key(codigo) {
            return Ok(());
        }
        let ids = simbolos_do_mapa(&self.raiz).filter_map(|s| s.attributes.get("id")?.parse::<u32>().ok());
        let id = ids.max().unwrap_or(0) + 1;
        let mut novo = simbolos_do_mapa(&self.raiz).find(|s| s.attributes.get("code").is_some_and(|c| c == base))
            .ok_or_else(|| format!("Símbolo inexistente no modelo: {base}"))?.clone();
        novo.attributes.insert("id".into(), id.to_string());
        novo.attributes.insert("code".into(), codigo.into());
        novo.attributes.insert("name".into(), nome.into());
        novo.children.retain(|c| c.as_element().is_none_or(|e| e.name != "description" && e.name != "icon"));
        alteracao(&mut novo);
        self.acrescentados.push(codigo.into());
        self.alterar(|raiz| com_filhos_mut(raiz, "symbols", &mut |lista| {
            lista.children.push(XMLNode::Element(novo.clone()));
            contar(lista, "symbol");
        }));
        Ok(())
    }

    /// Acrescenta uma cor logo por baixo de outra, se ainda não existir. Devolve a prioridade dela.
    pub fn acrescentar_cor(&mut self, por_baixo_de: &str, nome: &str, cmyk: [f64; 4]) -> Resultado<u8> {
        let procurar = |nome: &str| self.conjunto.nomes_das_cores.iter().find(|(_, n)| *n == nome).map(|(&p, _)| p);
        if let Some(p) = procurar(nome) {
            return Ok(p);
        }
        let nova = procurar(por_baixo_de).ok_or_else(|| format!("Cor inexistente no modelo: {por_baixo_de}"))? + 1;
        let rgb = [0, 1, 2].map(|e| 1.0 - (cmyk[e] + cmyk[3]).min(1.0));
        let mut cor = elemento("color", &[("priority", nova.to_string()), ("name", nome.into()), ("c", cmyk[0].to_string()),
            ("m", cmyk[1].to_string()), ("y", cmyk[2].to_string()), ("k", cmyk[3].to_string()), ("opacity", "1".into())]);
        cor.children.push(XMLNode::Element(elemento("cmyk", &[("method", "custom".into())])));
        cor.children.push(XMLNode::Element(elemento("rgb", &[("method", "cmyk".into()), ("r", rgb[0].to_string()),
            ("g", rgb[1].to_string()), ("b", rgb[2].to_string())])));
        self.alterar(|raiz| {
            abrir_lugar(raiz, nova as i32);
            com_filhos_mut(raiz, "colors", &mut |cores| {
                let lugar = cores.children.iter().position(|c| {
                    c.as_element().and_then(|c| c.attributes.get("priority")).is_some_and(|p| p.parse() == Ok(nova as i32 + 1))
                }).unwrap_or(cores.children.len());
                cores.children.insert(lugar, XMLNode::Element(cor.clone()));
                contar(cores, "color");
            });
        });
        Ok(nova)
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

    /// Grava uma cópia do ficheiro com outros objetos: em OCAD, se o nome acabar em .ocd; se não, em OMAP.
    pub fn gravar(&self, caminho: impl AsRef<Path>, objetos: &[Objeto], ppp: f64) -> Resultado<()> {
        let raiz = self.com_objetos(objetos, ppp)?;
        if caminho.as_ref().extension().is_some_and(|e| e.eq_ignore_ascii_case("ocd")) {
            return crate::ocd::gravar(&raiz, caminho);
        }
        let erro = |e: &dyn std::fmt::Display| format!("Não foi possível gravar {}: {e}", caminho.as_ref().display());
        let ficheiro = File::create(&caminho).map_err(|e| erro(&e))?;
        raiz.write(BufWriter::new(ficheiro)).map_err(|e| erro(&e))
    }

    fn com_objetos(&self, objetos: &[Objeto], ppp: f64) -> Resultado<Element> {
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
        let usados: HashSet<&str> = objetos.iter().map(|o| o.codigo.as_str()).collect();
        com_filhos_mut(&mut raiz, "symbols", &mut |lista| {
            lista.children.retain(|s| s.as_element().and_then(|s| s.attributes.get("code"))
                .is_none_or(|c| usados.contains(c.as_str()) || !self.acrescentados.contains(c)));
            contar(lista, "symbol");
        });
        // Alguns programas recusam o nome antigo das coordenadas locais.
        com_filhos_mut(&mut raiz, "projected_crs", &mut |p| {
            if p.attributes.get("id").map(String::as_str) == Some("Local coordinates") {
                p.attributes.insert("id".into(), "Local".into());
            }
        });
        Ok(raiz)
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

#[cfg(test)]
mod testes {
    use super::*;

    const MAPA: &str = r#"<map><georeferencing scale="4000"/><colors count="2">
        <color priority="0" name="Preto" c="0" m="0" y="0" k="1"/><color priority="1" name="Verde" c="1" m="0" y="1" k="0"/></colors>
        <symbols count="2"><symbol type="4" id="0" code="410"><area_symbol inner_color="1"/></symbol>
        <symbol type="2" id="7" code="515"><line_symbol color="0" line_width="400"/></symbol></symbols>
        <parts><part><objects count="1"><object type="1" symbol="7"><coords>0 0;100 0;</coords></object></objects></part></parts></map>"#;

    fn ficheiro() -> Ficheiro {
        let raiz = Element::parse(MAPA.as_bytes()).unwrap();
        Ficheiro { conjunto: Arc::new(Conjunto::ler(&raiz)), raiz, escala: 4000, acrescentados: Vec::new() }
    }

    #[test]
    fn uma_cor_nova_empurra_as_de_baixo() {
        let mut f = ficheiro();
        assert_eq!(f.acrescentar_cor("Preto", "Verde-escuro", [0.8, 0.0, 0.9, 0.4]), Ok(1));
        assert_eq!(f.acrescentar_cor("Preto", "Verde-escuro", [0.8, 0.0, 0.9, 0.4]), Ok(1));
        assert_eq!(f.conjunto.nomes_das_cores[&2], "Verde");
        assert_eq!(f.conjunto.por_codigo["410"].cor_principal(), Some(2));
        assert_eq!(f.conjunto.por_codigo["515"].cor_principal(), Some(0));
    }

    #[test]
    fn os_simbolos_acrescentados_so_se_gravam_se_forem_usados() {
        let mut f = ficheiro();
        for codigo in ["515.1", "515.2"] {
            f.acrescentar_simbolo("515", codigo, "Muro", |s| com_filhos_mut(s, "line_symbol", &mut |l| {
                l.attributes.insert("line_width".into(), "700".into());
            })).unwrap();
        }
        let mut objetos = f.objetos(300.0);
        assert_eq!(objetos.len(), 1);
        objetos[0].codigo = "515.1".into();
        let caminho = std::env::temp_dir().join(format!("mapcomposer-{}.omap", std::process::id()));
        f.gravar(&caminho, &objetos, 300.0).unwrap();
        let lido = Ficheiro::abrir(&caminho).unwrap();
        std::fs::remove_file(&caminho).unwrap();
        assert!(lido.conjunto.por_codigo.contains_key("515.1") && !lido.conjunto.por_codigo.contains_key("515.2"));
        assert_eq!(lido.objetos(300.0)[0].codigo, "515.1");
    }
}
