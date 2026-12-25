//! Conjunto de símbolos e gravação do mapa no formato OMAP (OpenOrienteering Mapper).

use crate::curvas::{sub, Anel, No, CURVA, P};
use crate::origem::{origem, Fase};
use crate::tintas::{Paleta, Tinta};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use xmltree::{Element, XMLNode};

const FECHO: u8 = 2 | 16;

#[derive(Clone, Debug, PartialEq)]
pub enum Forma {
    /// Anel exterior e buracos.
    Area(Vec<Anel>),
    Linha(Anel),
    /// Posição e ângulo, em radianos, com o y para baixo.
    Ponto(P, f64),
}

/// Lugar das linhas de uma trama, em píxeis: desvio e passo, de través e ao longo.
#[derive(Clone, Copy, Debug, Default)]
pub struct Lugar {
    pub linha: f64,
    pub passo: f64,
    pub ao_longo: f64,
    /// Distância entre pontos; zero numa trama de linhas.
    pub distancia: f64,
}

/// Um objeto do mapa, em píxeis da imagem.
#[derive(Clone, Debug, PartialEq)]
pub struct Objeto {
    pub codigo: String,
    pub forma: Forma,
}

impl Objeto {
    /// Passa o objeto para píxeis f vezes maiores.
    pub fn deslocar(&mut self, d: P) {
        let mover = |p: &mut P| *p = [p[0] + d[0], p[1] + d[1]];
        match &mut self.forma {
            Forma::Ponto(p, _) => mover(p),
            Forma::Linha(a) => a.iter_mut().for_each(|n| mover(&mut n.p)),
            Forma::Area(a) => a.iter_mut().flatten().for_each(|n| mover(&mut n.p)),
        }
    }

    pub fn reduzir(&mut self, f: f64) {
        let anel = |a: &mut Anel| a.iter_mut().for_each(|n| n.p = n.p.map(|v| v / f));
        match &mut self.forma {
            Forma::Ponto(p, _) => *p = p.map(|v| v / f),
            Forma::Linha(a) => anel(a),
            Forma::Area(a) => a.iter_mut().for_each(anel),
        }
    }

    pub fn area(c: &str, a: Vec<Anel>) -> Self {
        Objeto { codigo: c.into(), forma: Forma::Area(a) }
    }
    pub fn linha(c: &str, a: Anel) -> Self {
        Objeto { codigo: c.into(), forma: Forma::Linha(a) }
    }
    pub fn ponto(c: &str, p: P, g: f64) -> Self {
        Objeto { codigo: c.into(), forma: Forma::Ponto(p, g) }
    }
}

/// Modelo de símbolos, já ampliado para a escala do mapa.
#[derive(Clone)]
pub struct Modelo {
    pub raiz: Element,
    /// Micrómetros no papel por píxel.
    pub um: f64,
    /// Tramas acertadas pela imagem: símbolo, ângulo e lugar.
    tramas: Vec<(String, f64, Lugar)>,
}

fn percorrer(e: &mut Element, f: &mut impl FnMut(&mut Element)) {
    f(e);
    for c in &mut e.children {
        if let XMLNode::Element(c) = c {
            percorrer(c, f);
        }
    }
}

pub fn filhos<'a>(e: &'a Element, nome: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
    e.children.iter().filter_map(|c| c.as_element()).filter(move |c| c.name == nome)
}

/// Encontra o primeiro elemento com este nome, a qualquer profundidade.
pub fn achar<'a>(e: &'a Element, nome: &str) -> Option<&'a Element> {
    if e.name == nome {
        return Some(e);
    }
    e.children.iter().filter_map(|c| c.as_element()).find_map(|c| achar(c, nome))
}

fn achar_mut<'a>(e: &'a mut Element, nome: &str) -> Option<&'a mut Element> {
    if e.name == nome {
        return Some(e);
    }
    e.children.iter_mut().filter_map(|c| c.as_mut_element()).find_map(|c| achar_mut(c, nome))
}

pub fn num(e: &Element, a: &str, omissao: f64) -> f64 {
    e.attributes.get(a).and_then(|v| v.parse().ok()).unwrap_or(omissao)
}

pub fn por(e: &mut Element, a: &str, v: impl ToString) {
    e.attributes.insert(a.into(), v.to_string());
}

/// Medidas que crescem com a ampliação dos símbolos, por elemento.
const MEDIDAS: [(&str, &[&str]); 4] = [
    (
        "line_symbol",
        &[
            "line_width", "segment_length", "end_length", "dash_length", "break_length", "in_group_break_length",
            "minimum_length", "pointed_cap_length", "start_offset", "end_offset", "mid_symbol_distance",
        ],
    ),
    ("point_symbol", &["inner_radius", "outer_width"]),
    ("pattern", &["line_spacing", "line_width", "line_offset", "offset_along_line", "point_distance"]),
    ("border", &["width", "shift"]),
];

/// Cor da imagem que corresponde a cada cor do conjunto de símbolos.
fn tinta_da_cor(nome: &str) -> Option<Tinta> {
    use Tinta::*;
    Some(match nome {
        "Black 100%" | "Black for open land" => Preto,
        n if n.starts_with("Black below") => Preto,
        "Green 100%" | "Green 100% for area features" | "Green 100% for undergrowth" => Verde,
        n if n.starts_with("Green 60%") => Verde60,
        n if n.starts_with("Green 30%") => Verde30,
        "Blue 100%" | "Blue 100% for area features" => Azul,
        "Blue 70%" => Azul70,
        "Black 25% (Grey)" => Cinza,
        "Brown 100%" => Castanho,
        "Upper brown 50%" | "Lower brown 50%" => Castanho50,
        "Yellow" | "Yellow 100% for area features" | "Yellow 100% for narrow ride" => Amarelo,
        "Yellow 50%" => Amarelo50,
        "Yellow 100%/Green 50%" => Interdita,
        "Purple for course overprint" | "Purple for track symbols" => Roxo,
        n if n.starts_with("White") => Branco,
        _ => return None,
    })
}

impl Modelo {
    /// Abre um conjunto de símbolos ISOM e amplia-o para a escala do mapa.
    pub fn abrir(p: &Path, escala: f64, ppp: f64) -> Result<Modelo, String> {
        let texto = std::fs::read(p).map_err(|e| format!("Não foi possível abrir {}: {e}", p.display()))?;
        let mut raiz = Element::parse(&texto[..]).map_err(|e| format!("Conjunto de símbolos inválido: {e}"))?;
        let geo = achar_mut(&mut raiz, "georeferencing").ok_or("O conjunto de símbolos não indica a escala.")?;
        let k = num(geo, "scale", 0.0) / escala;
        if !(k > 0.0) {
            return Err("O conjunto de símbolos não indica a escala.".into());
        }
        por(geo, "scale", escala);
        // Um nome antigo das coordenadas locais, que alguns programas recusam.
        percorrer(geo, &mut |e| {
            if e.attributes.get("id").is_some_and(|v| v == "Local coordinates") {
                por(e, "id", "Local");
            }
        });
        let s = achar_mut(&mut raiz, "symbols").ok_or("O ficheiro não tem símbolos.")?;
        errata(s);
        percorrer(s, &mut |e| ampliar(e, k));
        Ok(Modelo { raiz, um: 25400.0 / ppp, tramas: vec![] })
    }

    /// O mesmo modelo com as larguras dos traços num número inteiro de meios píxeis.
    ///
    /// Quem desenhou a imagem arredondou-as assim; só serve para comparar com ela.
    pub fn como_na_imagem(&self) -> Modelo {
        let mut m = self.clone();
        let grao = self.um / 2.0;
        let simbolos = achar_mut(&mut m.raiz, "symbols").map(|s| &mut s.children);
        for s in simbolos.into_iter().flatten().filter_map(|c| c.as_mut_element()) {
            // O bordo das estradas é a diferença entre dois traços, a dividir por dois lados.
            let grao = if s.attributes.get("code").is_some_and(|c| c == "501.2") { grao / 2.0 } else { grao };
            percorrer(s, &mut |e| {
                let a = match e.name.as_str() {
                    "line_symbol" | "pattern" => "line_width",
                    "border" => "width",
                    _ => return,
                };
                let v = num(e, a, 0.0);
                if v > 0.0 {
                    por(e, a, ((v / grao).round().max(1.0) * grao).round());
                }
            });
        }
        m
    }

    /// Passa a usar os símbolos de outro documento com as mesmas unidades.
    pub fn trocar(&mut self, raiz: Element) {
        self.raiz = raiz;
    }

    /// Passa as posições das tramas para píxeis f vezes maiores.
    pub fn reduzir(&mut self, f: f64) {
        self.um *= f;
        for (_, _, l) in &mut self.tramas {
            for v in [&mut l.linha, &mut l.passo, &mut l.ao_longo, &mut l.distancia] {
                *v /= f;
            }
        }
    }

    pub fn simbolo(&mut self, codigo: &str) -> Option<&mut Element> {
        achar_mut(&mut self.raiz, "symbols")?
            .children
            .iter_mut()
            .filter_map(|c| c.as_mut_element())
            .find(|s| s.attributes.get("code").is_some_and(|c| c == codigo))
    }

    /// Põe as linhas ou os pontos de uma trama onde a imagem os tem.
    pub fn acertar_trama(&mut self, codigo: &str, lugares: &[Lugar]) {
        let um = self.um;
        let mut tramas = vec![];
        if let Some(s) = self.simbolo(codigo) {
            let mut i = 0;
            percorrer(s, &mut |e| {
                if e.name == "pattern" && e.attributes.contains_key("line_spacing") {
                    if let Some(l) = lugares.get(i) {
                        // O Mapper reduz o ângulo a meia volta e, nas tramas inclinadas, conta ao contrário
                        // a distância ao longo da linha.
                        let angulo = num(e, "angle", 0.0).rem_euclid(std::f64::consts::TAU);
                        tramas.push((codigo.to_string(), angulo, *l));
                        let mut l = *l;
                        if angulo >= std::f64::consts::PI {
                            l.linha = (-l.linha).rem_euclid(l.passo);
                            l.ao_longo = -l.ao_longo;
                        }
                        if (2.0 * angulo).sin().abs() > 1e-6 {
                            l.ao_longo = -l.ao_longo;
                        }
                        if l.distancia > 0.0 {
                            l.ao_longo = l.ao_longo.rem_euclid(l.distancia);
                        }
                        por(e, "line_offset", (l.linha * um).round());
                        por(e, "line_spacing", (l.passo * um).round());
                        por(e, "offset_along_line", (l.ao_longo * um).round());
                        if l.distancia > 0.0 {
                            por(e, "point_distance", (l.distancia * um).round());
                        }
                    }
                    i += 1;
                }
            });
        }
        self.tramas.retain(|t| t.0 != codigo);
        self.tramas.extend(tramas);
    }

    /// O mapa preparado para passar ao formato OCAD, que conta as tramas a partir da origem das
    /// coordenadas. Não há resposta se as tramas não chegarem para saber onde ela está.
    ///
    /// `pelo_mapper`: o Mapper troca os dois desvios dos traços do pântano ao gravar, e por isso vão trocados.
    pub fn para_ocad(&self, objetos: &[Objeto], centro: P, pelo_mapper: bool) -> Result<Option<Element>, String> {
        let normal = |g: f64| [g.sin(), g.cos()];
        let mut fases = vec![];
        for (codigo, g, l) in &self.tramas {
            // As duas filas do pântano estão desencontradas: contam como uma família com meio passo.
            let passo = if codigo == "310" { l.passo / 2.0 } else { l.passo };
            fases.push(Fase { n: normal(*g), fase: l.linha.rem_euclid(passo), passo });
            if l.distancia > 0.0 && codigo != "310" {
                fases.push(Fase { n: [g.cos(), -g.sin()], fase: l.ao_longo, passo: l.distancia });
            }
        }
        let Some(o) = origem(&fases, centro) else { return Ok(None) };
        // Um número inteiro de centésimos de milímetro.
        let decimo = |v: f64| (v * self.um / 10.0).round() * 10.0 / self.um;
        let o = o.map(decimo);
        let mut m = self.clone();
        let codigos: BTreeSet<String> = self.tramas.iter().map(|t| t.0.clone()).collect();
        for c in codigos {
            let l: Vec<Lugar> = self.tramas.iter().filter(|t| t.0 == c).map(|t| t.2).collect();
            let novos: Vec<Lugar> = if c == "310" && l.len() == 2 {
                // O passo fica arredondado: os traços acertam-se a meio do mapa.
                let distancia = decimo(l[0].distancia);
                let longe = (l[0].linha - o[1] + l[0].passo / 4.0).rem_euclid(l[0].passo) > l[0].passo / 2.0;
                let ao_longo = l[longe as usize].ao_longo;
                let k = ((centro[0] - ao_longo) / l[0].distancia).round();
                let x = (ao_longo + k * l[0].distancia - o[0]).rem_euclid(distancia);
                let meio = l[0].passo / 2.0;
                if pelo_mapper {
                    vec![Lugar { linha: x, ao_longo: 0.0, distancia, ..l[0] }, Lugar { linha: x + meio, ao_longo: distancia / 2.0, distancia, ..l[1] }]
                } else {
                    vec![Lugar { linha: 0.0, ao_longo: x, distancia, ..l[0] }, Lugar { linha: meio, ao_longo: x + distancia / 2.0, distancia, ..l[1] }]
                }
            } else {
                l.iter().map(|l| Lugar { linha: 0.0, ao_longo: 0.0, ..*l }).collect()
            };
            m.acertar_trama(&c, &novos);
        }
        let mover = |a: &Anel| -> Anel { a.iter().map(|v| No { p: sub(v.p, o), m: v.m }).collect() };
        let movidos: Vec<Objeto> = objetos
            .iter()
            .map(|x| Objeto {
                codigo: x.codigo.clone(),
                forma: match &x.forma {
                    Forma::Ponto(p, g) => Forma::Ponto(sub(*p, o), *g),
                    Forma::Linha(a) => Forma::Linha(mover(a)),
                    Forma::Area(a) => Forma::Area(a.iter().map(mover).collect()),
                },
            })
            .collect();
        m.preencher(&movidos).map(Some)
    }

    /// Cores do conjunto: prioridade e RGB, com as da imagem onde há correspondência.
    pub fn cores(&self, paleta: &Paleta) -> HashMap<i32, [u8; 3]> {
        let Some(l) = achar(&self.raiz, "colors") else { return HashMap::new() };
        filhos(l, "color")
            .map(|c| {
                let rgb = tinta_da_cor(c.attributes.get("name").map_or("", |s| s)).map(|t| paleta[t as usize]);
                let k = num(c, "k", 0.0);
                let q = |a| (255.0 * (1.0 - (num(c, a, 0.0) + k).min(1.0))).round() as u8;
                (num(c, "priority", 0.0) as i32, rgb.unwrap_or([q("c"), q("m"), q("y")]))
            })
            .collect()
    }

    /// Preenche o mapa com os objetos e devolve o documento.
    pub fn preencher(&self, objetos: &[Objeto]) -> Result<Element, String> {
        let mut raiz = self.raiz.clone();
        let ids: HashMap<String, String> = filhos(achar(&raiz, "symbols").unwrap(), "symbol")
            .filter_map(|s| Some((s.attributes.get("code")?.clone(), s.attributes.get("id")?.clone())))
            .collect();
        let falta: BTreeSet<&str> =
            objetos.iter().map(|o| o.codigo.as_str()).filter(|c| !ids.contains_key(*c)).collect();
        if !falta.is_empty() {
            return Err(format!("Símbolos inexistentes no conjunto: {}", falta.into_iter().collect::<Vec<_>>().join(", ")));
        }
        let mut primeira = true;
        percorrer(&mut raiz, &mut |e| {
            if e.name == "objects" && std::mem::take(&mut primeira) {
                e.children = objetos.iter().map(|o| XMLNode::Element(self.elemento(o, &ids[&o.codigo]))).collect();
                por(e, "count", objetos.len());
            } else if e.name == "objects" {
                e.children.clear();
                por(e, "count", 0);
            }
        });
        Ok(raiz)
    }

    fn elemento(&self, o: &Objeto, id: &str) -> Element {
        let q = |v: f64| (v * self.um).round() as i64;
        let mut e = Element::new("object");
        por(&mut e, "symbol", id);
        let mut texto = String::new();
        let mut n = 0;
        match &o.forma {
            Forma::Ponto(p, g) => {
                por(&mut e, "type", 0);
                if g.abs() > 1e-4 {
                    por(&mut e, "rotation", format!("{:.4}", -g));
                }
                texto = format!("{} {};", q(p[0]), q(p[1]));
                n = 1;
            }
            Forma::Area(_) | Forma::Linha(_) => {
                por(&mut e, "type", 1);
                let (aneis, fechado): (&[Anel], bool) = match &o.forma {
                    Forma::Area(a) => (a, true),
                    Forma::Linha(l) => (std::slice::from_ref(l), false),
                    _ => unreachable!(),
                };
                for a in aneis {
                    for v in a {
                        texto += &match v.m {
                            0 => format!("{} {};", q(v.p[0]), q(v.p[1])),
                            m => format!("{} {} {m};", q(v.p[0]), q(v.p[1])),
                        };
                    }
                    if fechado {
                        texto += &format!("{} {} {FECHO};", q(a[0].p[0]), q(a[0].p[1]));
                    }
                    n += a.len() + fechado as usize;
                }
            }
        }
        let mut c = Element::new("coords");
        por(&mut c, "count", n);
        c.children.push(XMLNode::Text(texto));
        e.children.push(XMLNode::Element(c));
        if !matches!(o.forma, Forma::Ponto(..)) {
            let mut p = Element::new("pattern");
            por(&mut p, "rotation", 0);
            let mut c = Element::new("coord");
            por(&mut c, "x", 0);
            por(&mut c, "y", 0);
            p.children.push(XMLNode::Element(c));
            e.children.push(XMLNode::Element(p));
        }
        e
    }
}

pub fn gravar(raiz: &Element, p: &Path) -> Result<(), String> {
    let f = std::fs::File::create(p).map_err(|e| format!("Não foi possível criar {}: {e}", p.display()))?;
    raiz.write(std::io::BufWriter::new(f)).map_err(|e| format!("Não foi possível gravar {}: {e}", p.display()))
}

/// Correções à norma posteriores ao conjunto de símbolos do Mapper (IOF, 2020 a 2022).
fn errata(simbolos: &mut Element) {
    for s in simbolos.children.iter_mut().filter_map(|c| c.as_mut_element()) {
        match s.attributes.get("code").map_or("", |c| c.as_str()) {
            // Largura medida: 0,13 mm em vez de 0,12.
            "407" => percorrer(s, &mut |e| {
                if e.name == "pattern" && e.attributes.contains_key("line_width") {
                    por(e, "line_width", 130);
                }
            }),
            // Asas medidas: as do conjunto são mais do dobro.
            "512" => percorrer(s, &mut |e| {
                if e.name == "coords" {
                    let t = e.get_text().unwrap_or_default().replace("-300 -436", "-135 -196").replace("300 -436", "135 -196");
                    e.children = vec![XMLNode::Text(t)];
                }
            }),
            // Largura medida: 0,34 mm em vez de 0,35.
            "503" | "504" => percorrer(s, &mut |e| {
                if e.name == "line_symbol" {
                    por(e, "line_width", 340);
                }
            }),
            // Medido: traços de 1,6 mm com falhas de 0,38, em vez de 2,0 com 0,35.
            "106" => percorrer(s, &mut |e| {
                if e.name == "line_symbol" {
                    por(e, "dash_length", 1600);
                    por(e, "break_length", 380);
                }
            }),
            "415" => percorrer(s, &mut |e| {
                if e.name == "line_symbol" {
                    por(e, "line_width", 100);
                }
            }),
            "601.3" => percorrer(s, &mut |e| {
                if e.name == "line_symbol" {
                    por(e, "line_width", 120);
                }
            }),
            // O centro do arbusto passou a ver-se bem (medido numa exportação de 2026).
            "418" => percorrer(s, &mut |e| {
                if e.name == "point_symbol" {
                    por(e, "inner_radius", 60);
                    por(e, "outer_width", 205);
                }
            }),
            "709" => {
                s.attributes.shift_remove("is_hidden");
                percorrer(s, &mut |e| {
                    if e.name == "pattern" && e.attributes.contains_key("line_width") {
                        por(e, "line_width", 200);
                        por(e, "line_spacing", 1200);
                    }
                })
            }
            _ => {}
        }
    }
}

fn ampliar(e: &mut Element, k: f64) {
    for (nome, medidas) in MEDIDAS {
        if e.name == nome {
            for m in medidas {
                if let Some(v) = e.attributes.get_mut(*m) {
                    if let Ok(x) = v.parse::<f64>() {
                        *v = ((x * k).round() as i64).to_string();
                    }
                }
            }
        }
    }
    if e.name == "area_symbol" {
        let v = num(e, "min_area", 0.0);
        por(e, "min_area", (v * k * k).round() as i64);
    }
    if e.name == "font" && e.attributes.contains_key("size") {
        let v = num(e, "size", 0.0);
        por(e, "size", (v * k).round() as i64);
    }
    if e.name == "coords" {
        let t = e.get_text().unwrap_or_default().to_string();
        let novo: String = ler_coordenadas(&t)
            .iter()
            .map(|&(x, y, m)| {
                let (x, y) = ((x as f64 * k).round() as i64, (y as f64 * k).round() as i64);
                if m == 0 {
                    format!("{x} {y};")
                } else {
                    format!("{x} {y} {m};")
                }
            })
            .collect();
        e.children = vec![XMLNode::Text(novo)];
    }
}

/// Lê "x y marcas;x y;..." em micrómetros.
pub fn ler_coordenadas(t: &str) -> Vec<(i64, i64, u8)> {
    t.split(';')
        .filter_map(|c| {
            let mut v = c.split_whitespace().map(|n| n.parse::<i64>().unwrap_or(0));
            Some((v.next()?, v.next()?, v.next().unwrap_or(0) as u8))
        })
        .collect()
}

/// Divide as coordenadas em anéis, sem o ponto de fecho repetido.
pub fn aneis(c: &[(i64, i64, u8)]) -> Vec<(Anel, bool)> {
    let mut saida = vec![];
    let mut a: Anel = vec![];
    for (i, &(x, y, m)) in c.iter().enumerate() {
        let fim = m & 16 != 0 || i + 1 == c.len();
        if fim && m & 2 != 0 {
            saida.push((std::mem::take(&mut a), true));
        } else {
            a.push(crate::curvas::No { p: [x as f64, y as f64], m: m & (CURVA | crate::curvas::TRACO) });
            if fim {
                saida.push((std::mem::take(&mut a), false));
            }
        }
    }
    saida.retain(|(a, _)| !a.is_empty());
    saida
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn coordenadas_com_buraco() {
        let c = ler_coordenadas("0 0;10 0;10 10;0 0 18;2 2;4 2;4 4;2 2 18;");
        let a = aneis(&c);
        assert_eq!(a.len(), 2);
        assert!(a.iter().all(|(a, f)| a.len() == 3 && *f));
    }
}
