//! Escrita de mapas no formato OCAD 12 (.ocd), a partir de um mapa OMAP.
//!
//! O ficheiro tem um cabeçalho e três listas (textos, símbolos e objetos), em blocos com 256 entradas. As medidas
//! estão em centésimos de milímetro e o eixo dos y aponta para cima.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

use xmltree::Element;

use crate::icone::icone;
use crate::omap::Resultado;
use crate::simbolos::{elementos, filho, numero, simbolos_do_mapa, Conjunto};

const CABECALHO: usize = 60;
const POR_BLOCO: usize = 256;
/// Tipos dos símbolos e dos objetos.
const PONTO: u8 = 1;
const LINHA: u8 = 2;
const AREA: u8 = 3;
const TEXTO: u8 = 4;
/// Marcas das coordenadas de um objeto OMAP.
const CURVA: u32 = 1;
const TRACO: u32 = 32;
const FIM_DE_ANEL: u32 = 16;
/// Marca do OCAD, no y: dali partem os símbolos da linha, a começar a meio intervalo. (A das quinas, 1, põe o
/// primeiro à distância das pontas.)
const PONTO_DE_TRACO: i32 = 8;

/// Dados com os números do menos para o mais significativo, como o OCAD os lê.
#[derive(Default)]
struct Dados(Vec<u8>);

impl Dados {
    fn curtos(&mut self, valores: &[i32]) -> &mut Self {
        valores.iter().for_each(|&v| self.0.extend((v as i16).to_le_bytes()));
        self
    }

    fn longos(&mut self, valores: &[i32]) -> &mut Self {
        valores.iter().for_each(|&v| self.0.extend(v.to_le_bytes()));
        self
    }

    fn zeros(&mut self, n: usize) -> &mut Self {
        self.0.resize(self.0.len() + n, 0);
        self
    }

    fn pontos(&mut self, pontos: &[(i32, i32)]) -> &mut Self {
        pontos.iter().for_each(|&(x, y)| {
            self.longos(&[x, y]);
        });
        self
    }

    fn por(&mut self, onde: usize, valor: u32) {
        self.0[onde..onde + 4].copy_from_slice(&valor.to_le_bytes());
    }

    /// Acrescenta um bloco alinhado e devolve a posição dele.
    fn juntar(&mut self, bloco: &[u8]) -> u32 {
        self.zeros((12 - self.0.len() % 8) % 8);
        let onde = self.0.len();
        self.0.extend(bloco);
        onde as u32
    }

    /// Os blocos com a lista, a que falta ainda o que cada entrada indica. Devolve a posição de cada entrada.
    fn lista(&mut self, no_cabecalho: usize, entradas: usize, tamanho: usize) -> Vec<usize> {
        let mut saida = Vec::with_capacity(entradas);
        let mut anterior = no_cabecalho;
        for primeira in (0..entradas.max(1)).step_by(POR_BLOCO) {
            let onde = self.juntar(&vec![0; 4 + POR_BLOCO * tamanho]);
            self.por(anterior, onde);
            anterior = onde as usize;
            saida.extend((0..POR_BLOCO.min(entradas - primeira.min(entradas))).map(|k| onde as usize + 4 + k * tamanho));
        }
        saida
    }
}

fn inteiro(e: &Element, nome: &str) -> i32 {
    numero(e, nome) as i32
}

fn sim(e: &Element, nome: &str) -> bool {
    e.attributes.get(nome).is_some_and(|v| v == "true")
}

fn cor(e: &Element, nome: &str) -> Option<i32> {
    e.attributes.get(nome).and_then(|v| v.parse().ok()).filter(|&c| c >= 0)
}

/// De milésimos para centésimos de milímetro.
fn medida(v: i32) -> i32 {
    (v + 5).div_euclid(10)
}

/// Um ângulo em radianos, em décimos de grau.
fn graus(v: f64) -> i32 {
    (v.to_degrees() * 10.0).round() as i32 % 3600
}

/// As coordenadas de um objeto, já com as marcas do OCAD. Numa área, cada anel depois do primeiro é um buraco.
fn coordenadas(objeto: &Element, area: bool) -> Vec<(i32, i32)> {
    let texto = filho(objeto, "coords").and_then(|c| c.get_text()).unwrap_or_default();
    let (mut saida, mut em_curva, mut anel_novo) = (Vec::new(), 0, false);
    for item in texto.split(';') {
        let mut v = item.split_whitespace().filter_map(|n| n.parse::<i32>().ok());
        let (Some(x), Some(y)) = (v.next(), v.next()) else { continue };
        let marca = v.next().unwrap_or(0) as u32;
        // Numa curva, os dois pontos seguintes ao da marca são os que lhe dão a forma.
        let em_x = [0, 2, 1][em_curva];
        let traco = if marca & TRACO != 0 { PONTO_DE_TRACO } else { 0 };
        let em_y = if em_curva > 0 { 0 } else if anel_novo { traco | 2 } else { traco };
        saida.push((medida(x) << 8 | em_x, medida(-y) << 8 | em_y));
        em_curva = if em_curva > 0 { em_curva - 1 } else if marca & CURVA != 0 { 2 } else { 0 };
        anel_novo = area && marca & FIM_DE_ANEL != 0;
    }
    saida
}

/// Os símbolos simples contidos num elemento que os descreve, com as coordenadas do objeto, se as houver.
fn desenhos(ponto: &Element) -> impl Iterator<Item = (&Element, &Element)> {
    elementos(ponto, "element").filter_map(|e| Some((filho(e, "symbol")?, filho(e, "object")?)))
}

/// O desenho de um símbolo pontual, como o OCAD o guarda dentro de qualquer símbolo. Junta as cores que usa.
fn desenho(ponto: &Element, cores: &mut BTreeSet<i32>, centro: &[(i32, i32)], desvio: (i32, i32)) -> Dados {
    let mut d = Dados::default();
    let mut elemento = |tipo: i32, marcas: i32, cor: i32, largura: i32, diametro: i32, pontos: &[(i32, i32)]| {
        cores.insert(cor);
        d.curtos(&[tipo, marcas, cor, largura, diametro, pontos.len() as i32, 0, 0]);
        pontos.iter().for_each(|p| {
            d.longos(&[p.0 + desvio.0, p.1 + desvio.1]);
        });
    };
    let mut dentro = Vec::new();
    let (raio, orla) = (inteiro(ponto, "inner_radius"), inteiro(ponto, "outer_width"));
    if let Some(c) = cor(ponto, "inner_color").filter(|_| raio > 0) {
        elemento(4, 0, c, 0, medida(2 * raio), centro);
    }
    if let Some(c) = cor(ponto, "outer_color").filter(|_| orla > 0) {
        elemento(3, 0, c, medida(orla), medida(2 * raio + orla), centro);
    }
    for (s, o) in desenhos(ponto) {
        if let Some((l, c)) = filho(s, "line_symbol").and_then(|l| Some((l, cor(l, "color")?))) {
            let marcas = if inteiro(l, "cap_style") == 1 { 1 } else if inteiro(l, "join_style") == 1 { 4 } else { 0 };
            elemento(1, marcas, c, medida(inteiro(l, "line_width")), 0, &coordenadas(o, false));
        } else if let Some(c) = filho(s, "area_symbol").and_then(|a| cor(a, "inner_color")) {
            elemento(2, 0, c, 0, 0, &coordenadas(o, true));
        } else if let Some(p) = filho(s, "point_symbol") {
            dentro.push((p, coordenadas(o, false)));
        }
    }
    for (p, onde) in dentro {
        d.0.extend(desenho(p, cores, &onde, desvio).0);
    }
    d
}

/// Até onde o desenho se afasta do centro.
fn alcance(ponto: &Element) -> i32 {
    let mut maior = 0;
    if cor(ponto, "inner_color").is_some() {
        maior = maior.max(medida(inteiro(ponto, "inner_radius")));
    }
    if cor(ponto, "outer_color").is_some() {
        maior = maior.max(medida(inteiro(ponto, "inner_radius") + inteiro(ponto, "outer_width")));
    }
    desenhos(ponto).fold(maior, |maior, (s, o)| {
        let junto = filho(s, "point_symbol").map(alcance)
            .or_else(|| filho(s, "line_symbol").map(|l| medida(inteiro(l, "line_width")) / 2 + 1)).unwrap_or(0);
        coordenadas(o, false).iter().fold(maior, |m, &(x, y)| m.max(junto + (x >> 8).abs().max((y >> 8).abs())))
    })
}

/// O que é próprio de cada tipo de símbolo.
struct Corpo {
    tipo: u8,
    roda: bool,
    alcance: i32,
    /// A cor que mais se vê, se não for a primeira da lista.
    principal: Option<i32>,
    cores: BTreeSet<i32>,
    dados: Dados,
}

fn ponto(p: &Element) -> Corpo {
    let mut cores = BTreeSet::new();
    let d = desenho(p, &mut cores, &[(0, 0)], (0, 0));
    let mut dados = Dados::default();
    dados.curtos(&[(d.0.len() / 8) as i32, 0]).0.extend(d.0);
    Corpo { tipo: PONTO, roda: sim(p, "rotatable"), alcance: alcance(p), principal: None, cores, dados }
}

/// Uma linha e, se for a segunda de um símbolo combinado, o que há por baixo dela.
fn linha(l: &Element, por_baixo: Option<&Element>) -> Corpo {
    let mut cores = BTreeSet::new();
    let largura = inteiro(l, "line_width");
    let mut campos = [0i32; 32];
    if let Some(c) = cor(l, "color").filter(|_| largura > 0) {
        cores.insert(c);
        (campos[0], campos[1]) = (c, medida(largura));
    }
    campos[2] = match (inteiro(l, "cap_style"), inteiro(l, "join_style")) {
        (1, _) => 1,
        (0, 0 | 2) => 0,
        (3, 0) => 2,
        (3, 2) => 3,
        (3, _) => 6,
        _ => 4,
    };
    (campos[3], campos[4]) = (medida(inteiro(l, "start_offset")), medida(inteiro(l, "end_offset")));
    let desenho_de = |nome: &'static str| filho(l, nome).and_then(|m| filho(filho(m, "symbol")?, "point_symbol"));
    if sim(l, "dashed") {
        let (traco, falha, junto) = (inteiro(l, "dash_length"), inteiro(l, "break_length"), inteiro(l, "in_group_break_length"));
        if desenho_de("mid_symbol").is_some() {
            campos[5] = medida(traco + falha);
            (campos[6], campos[7]) = (campos[5] / 2, medida(falha));
        } else if inteiro(l, "dashes_in_group") > 1 {
            campos[5] = medida(2 * traco + junto);
            (campos[6], campos[7], campos[8], campos[9]) = (campos[5], medida(falha), medida(junto), medida(junto));
        } else {
            campos[5] = medida(traco);
            (campos[6], campos[7]) = (campos[5] / if sim(l, "half_outer_dashes") { 2 } else { 1 }, medida(falha));
        }
    } else {
        (campos[5], campos[6]) = (medida(inteiro(l, "segment_length")), medida(inteiro(l, "end_length")));
    }
    campos[10] = if sim(l, "show_at_least_one_symbol") { 0 } else { -1 };
    (campos[11], campos[12]) = (inteiro(l, "mid_symbols_per_spot"), medida(inteiro(l, "mid_symbol_distance")));
    // Os dois bordos, que o OCAD descreve como uma linha dupla.
    let mut largo = largura;
    let fundo = por_baixo.unwrap_or(l);
    if let Some(b) = filho(fundo, "borders") {
        let bordos: Vec<&Element> = elementos(b, "border").collect();
        let (esquerdo, direito) = (bordos[0], bordos.get(1).copied().unwrap_or(bordos[0]));
        let (grossura, desvio) = (inteiro(esquerdo, "width"), inteiro(esquerdo, "shift"));
        let base = inteiro(fundo, "line_width");
        largo = largo.max(base + grossura + 2 * desvio);
        campos[13] = 1;
        if let Some(c) = cor(fundo, "color").filter(|_| por_baixo.is_some()) {
            cores.insert(c);
            (campos[14], campos[15]) = (1, c);
        }
        for (k, bordo) in [esquerdo, direito].into_iter().enumerate() {
            if let Some(c) = cor(bordo, "color") {
                cores.insert(c);
                (campos[16 + k], campos[19 + k]) = (c, medida(inteiro(bordo, "width")));
            }
        }
        campos[18] = medida(base - grossura + 2 * desvio);
        if sim(esquerdo, "dashed") {
            campos[13] = 3;
            (campos[21], campos[22]) = (medida(inteiro(esquerdo, "dash_length")), medida(inteiro(esquerdo, "break_length")));
        }
    }
    let mut maior = (medida(largo) + 1) / 2;
    let mut partes = Vec::new();
    // Pela ordem do ficheiro: ao longo da linha, secundário, nas quinas, no início e no fim.
    let mut tamanhos = [0i32; 6];
    for (k, nome) in [(0, "mid_symbol"), (2, "dash_symbol"), (3, "start_symbol"), (4, "end_symbol")] {
        if let Some(p) = desenho_de(nome) {
            let d = desenho(p, &mut cores, &[(0, 0)], (0, 0));
            maior = maior.max(alcance(p));
            tamanhos[k] = (d.0.len() / 8) as i32;
            tamanhos[5] |= [0, 0, 4, 2, 1][k]; // os que se desenham sempre
            partes.push(d);
        }
    }
    let mut dados = Dados::default();
    dados.curtos(&campos).curtos(&tamanhos);
    partes.iter().for_each(|p| dados.0.extend(&p.0));
    Corpo { tipo: LINHA, roda: false, alcance: maior, principal: None, cores, dados }
}

/// Uma área e o número do símbolo do contorno dela, se o tiver.
fn area(a: &Element, bordo: Option<i32>) -> Corpo {
    let mut cores = BTreeSet::new();
    let (mut riscas, mut pontos) = (vec![0; 6], [0; 4]);
    let (mut trama, mut roda, mut a_vista) = (Dados::default(), false, 0);
    let cheia = cor(a, "inner_color");
    cores.extend(cheia);
    for p in elementos(a, "pattern") {
        let angulo = graus(numero(p, "angle"));
        roda |= sim(p, "rotatable");
        if inteiro(p, "type") == 1 {
            let Some(c) = cor(p, "color") else { continue };
            if riscas[0] == 0 {
                cores.insert(c);
                riscas = vec![1, c, medida(inteiro(p, "line_width")), medida(inteiro(p, "line_spacing")), angulo, 0];
            } else {
                (riscas[0], riscas[5]) = (2, angulo);
            }
        } else if let Some(s) = filho(p, "symbol").and_then(|s| filho(s, "point_symbol")) {
            // Outro padrão, na mesma malha, junta-se ao primeiro com o seu desvio.
            let (sen, cos) = numero(p, "angle").sin_cos();
            let (longo, lado) = (numero(p, "offset_along_line"), numero(p, "line_offset"));
            let desvio = [longo * cos + lado * sen, longo * sen + lado * cos].map(|v| medida(v.round() as i32));
            let d = desenho(s, &mut cores, &[(0, 0)], (desvio[0] << 8, -(desvio[1] << 8)));
            let ao_meio = 2.0 * longo == numero(p, "point_distance") && 2.0 * lado == numero(p, "line_spacing");
            if ao_meio && pontos[0] == 1 && trama.0.len() == d.0.len() {
                (pontos[0], pontos[2]) = (2, pontos[2] / 2); // filas alternadas
                continue;
            }
            if trama.0.is_empty() {
                pontos = [1, medida(inteiro(p, "point_distance")), medida(inteiro(p, "line_spacing")), angulo];
                a_vista = inteiro(p, "no_clipping");
            }
            trama.0.extend(d.0);
        }
    }
    let mut dados = Dados::default();
    dados.longos(&[bordo.unwrap_or(0)]).curtos(&[cheia.unwrap_or(0)]).curtos(&riscas)
        .curtos(&[i32::from(cheia.is_some()) | i32::from(bordo.is_some()) << 8])
        .curtos(&[pontos[0] | a_vista << 8, pontos[1], pontos[2], pontos[3], 0, 0, 0, (trama.0.len() / 8) as i32]);
    dados.0.extend(trama.0);
    Corpo { tipo: AREA, roda, alcance: 0, principal: cheia, cores, dados }
}

fn texto(t: &Element) -> Corpo {
    let vazio = Element::new("font");
    let letra = filho(t, "font").unwrap_or(&vazio);
    let c = filho(t, "text").and_then(|t| cor(t, "color")).unwrap_or(0);
    let mut nome = letra.attributes.get("family").cloned().unwrap_or_else(|| "Arial".into()).into_bytes();
    nome.truncate(31);
    let mut dados = Dados::default();
    dados.0.push(nome.len() as u8);
    dados.0.extend(&nome);
    dados.zeros(31 - nome.len());
    // Tamanho em décimos de ponto, peso, itálico, espaço entre letras, entre palavras, alinhamento e entrelinha.
    dados.curtos(&[c, (numero(letra, "size") * 72.0 / 2540.0).round() as i32, if sim(letra, "bold") { 700 } else { 400 }, i32::from(sim(letra, "italic")), 0, 100, 1, 115]);
    dados.zeros(240 - dados.0.len());
    Corpo { tipo: TEXTO, roda: sim(t, "rotatable"), alcance: 0, principal: Some(c), cores: std::iter::once(c).chain(filho(t, "framing").and_then(|f| cor(f, "color"))).collect(), dados }
}

/// Um símbolo pronto a escrever.
struct Simbolo {
    numero: i32,
    nome: String,
    escondido: i32,
    corpo: Corpo,
    icone: Vec<u8>,
}

/// Número do OCAD: a parte inteira do código vale mil. Se já estiver ocupado, o primeiro livre a seguir.
fn numerar(codigo: &str, usados: &mut BTreeSet<i32>) -> i32 {
    let mut partes = codigo.split('.').map(|p| p.trim().parse::<i32>().unwrap_or(0));
    let certo = partes.next().unwrap_or(0) * 1000 + partes.next().unwrap_or(0).min(999);
    let livre = (certo.max(1)..).find(|n| !usados.contains(n)).unwrap_or(certo);
    usados.insert(livre);
    livre
}

/// Os símbolos do mapa e o número que coube a cada identificador.
fn simbolos(raiz: &Element) -> (Vec<Simbolo>, HashMap<&str, (i32, u8)>) {
    let campo = |s: &'_ Element, nome: &str| s.attributes.get(nome).cloned().unwrap_or_default();
    let conjunto = Arc::new(Conjunto::ler(raiz));
    let todos: Vec<&Element> = simbolos_do_mapa(raiz).collect();
    let por_id: HashMap<&str, &Element> = todos.iter().filter_map(|s| Some((s.attributes.get("id")?.as_str(), *s))).collect();
    // Os códigos com duas partes ficam com o seu número; os outros esperam pelos que sobrarem.
    let mut usados = BTreeSet::new();
    let simples = |s: &Element| campo(s, "code").split('.').count() < 3;
    let mut numeros: HashMap<&str, i32> = HashMap::new();
    for certos in [true, false] {
        for s in todos.iter().filter(|s| simples(s) == certos) {
            if let Some(id) = s.attributes.get("id") {
                numeros.insert(id, numerar(&campo(s, "code"), &mut usados));
            }
        }
    }
    let (mut saida, mut tipos) = (Vec::new(), HashMap::new());
    for s in &todos {
        let Some((id, &numero)) = s.attributes.get("id").and_then(|id| Some((id, numeros.get(id.as_str())?))) else { continue };
        let escondido = if sim(s, "is_hidden") { 2 } else { i32::from(sim(s, "is_protected")) };
        let mut extra = None;
        let corpo = if let Some(p) = filho(s, "point_symbol") {
            Some(ponto(p))
        } else if let Some(l) = filho(s, "line_symbol") {
            Some(linha(l, None))
        } else if let Some(a) = filho(s, "area_symbol") {
            Some(area(a, None))
        } else if let Some(t) = filho(s, "text_symbol") {
            Some(texto(t))
        } else if let Some(c) = filho(s, "combined_symbol") {
            let partes: Vec<(&Element, Option<i32>)> = elementos(c, "part").filter_map(|p| match p.attributes.get("symbol") {
                Some(id) => Some((*por_id.get(id.as_str())?, numeros.get(id.as_str()).copied())),
                None => Some((filho(p, "symbol")?, None)),
            }).collect();
            let cheia = partes.iter().find_map(|p| filho(p.0, "area_symbol"));
            let linhas: Vec<(&Element, Option<i32>)> = partes.iter().filter_map(|p| Some((filho(p.0, "line_symbol")?, p.1))).collect();
            match (cheia, linhas.as_slice()) {
                (Some(a), [(l, n), ..]) => {
                    let n = n.unwrap_or_else(|| {
                        let n = numerar(&campo(s, "code"), &mut usados);
                        let nome = format!("Border of {}", campo(s, "name"));
                        extra = Some(Simbolo { numero: n, nome, escondido: 0, icone: icone(s, &conjunto, 0.0), corpo: linha(l, None) });
                        n
                    });
                    let mut corpo = area(a, Some(n));
                    corpo.cores.extend(linha(l, None).cores);
                    Some(corpo)
                }
                // Uma área cheia e uma trama por cima dela cabem num só símbolo.
                (Some(a), []) => {
                    let mut junta = a.clone();
                    for outra in partes.iter().filter_map(|p| filho(p.0, "area_symbol")).filter(|o| !std::ptr::eq(*o, a)) {
                        junta.children.extend(outra.children.iter().cloned());
                        if let Some(c) = cor(outra, "inner_color").filter(|_| cor(a, "inner_color").is_none()) {
                            junta.attributes.insert("inner_color".into(), c.to_string());
                        }
                    }
                    Some(area(&junta, None))
                }
                (None, [(l, _)]) => Some(linha(l, None)),
                (None, [(um, _), (outro, _), ..]) => {
                    Some(if filho(um, "borders").is_some() { linha(outro, Some(um)) } else { linha(um, Some(outro)) })
                }
                (None, []) => None,
            }
        } else {
            None
        };
        if let Some(corpo) = corpo {
            tipos.insert(id.as_str(), (numero, corpo.tipo));
            let icone = icone(s, &conjunto, corpo.alcance as f64 / 100.0);
            saida.push(Simbolo { numero, nome: campo(s, "name"), escondido, corpo, icone });
            saida.extend(extra);
        }
    }
    (saida, tipos)
}

fn escrever_simbolo(s: &Simbolo) -> Vec<u8> {
    const COMUM: usize = 796;
    let c = &s.corpo;
    let mut d = Dados::default();
    d.longos(&[(COMUM + c.dados.0.len()) as i32, s.numero]);
    d.0.extend([c.tipo, c.roda as u8, 0, s.escondido as u8, 0, 0, 0, 0]);
    d.longos(&[c.alcance, 0]).curtos(&[0]);
    d.curtos(&[if c.cores.len() > 14 { -1 } else { c.cores.len() as i32 }]);
    let lista: Vec<i32> = c.cores.iter().copied().chain(std::iter::repeat(0)).take(14).collect();
    d.curtos(&lista);
    let nome: Vec<u16> = s.nome.encode_utf16().take(63).collect();
    nome.iter().for_each(|l| d.0.extend(l.to_le_bytes()));
    d.zeros(128 - 2 * nome.len());
    d.0.extend(&s.icone);
    d.zeros(COMUM - d.0.len());
    d.0.extend(&c.dados.0);
    d.0
}

/// As cores do mapa, por ordem, com as tintas de que são feitas.
fn textos(raiz: &Element) -> Vec<(i32, String)> {
    let escala = filho(raiz, "georeferencing").map_or(4000.0, |g| numero(g, "scale"));
    let mut saida = vec![
        (1039, format!("\tm{escala}\tg125.0000\tr1\tx0\ty0\ta0.00000000\td500.000000\ti1000\tb0.00\tc0.00")),
        (1030, "\tx0\ty0\tz1\tv0\tm50\tt50\tb50\tc50\th0\td0".into()),
    ];
    let cores: BTreeMap<i32, &Element> = filho(raiz, "colors").into_iter().flat_map(|c| elementos(c, "color"))
        .map(|c| (inteiro(c, "priority"), c)).collect();
    let tinta = |c: &Element| filho(c, "spotcolors").and_then(|s| filho(s, "namedcolor")).and_then(|n| n.get_text()).map(|n| n.trim().to_string());
    let mut tintas = 0;
    for (p, c) in &cores {
        let cmyk = ["c", "m", "y", "k"].map(|n| 100.0 * numero(c, n));
        let mut partes = String::new();
        if let Some(nome) = tinta(c) {
            saida.push((10, format!("{nome}\tn{tintas}\tv1\tc{:.1}\tm{:.1}\ty{:.1}\tk{:.1}\tf-10.0\ta0.0", cmyk[0], cmyk[1], cmyk[2], cmyk[3])));
            partes = format!("\ts{nome}\tp100");
            tintas += 1;
        } else if let Some(s) = filho(c, "spotcolors") {
            for parte in elementos(s, "component") {
                if let Some(nome) = cores.get(&inteiro(parte, "spotcolor")).and_then(|c| tinta(c)) {
                    partes += &format!("\ts{nome}\tp{:.0}", 100.0 * numero(parte, "factor"));
                }
            }
        }
        let soma = i32::from(!filho(c, "spotcolors").is_some_and(|s| sim(s, "knockout")));
        let nome = c.attributes.get("name").map(|n| n.trim()).unwrap_or_default();
        saida.push((9, format!("{nome}\tn{p}\tc{:.0}\tm{:.0}\ty{:.0}\tk{:.0}\to{soma}\tt{:.0}{partes}",
            cmyk[0].round(), cmyk[1].round(), cmyk[2].round(), cmyk[3].round(), 100.0 * numero(c, "opacity"))));
    }
    saida
}

/// O mapa inteiro no formato OCAD 12.
pub fn escrever(raiz: &Element) -> Resultado<Vec<u8>> {
    let mut d = Dados::default();
    d.curtos(&[0x0CAD, 0, 12, 0]).zeros(CABECALHO - 8);
    let textos = textos(raiz);
    let (simbolos, tipos) = simbolos(raiz);
    let alcances: HashMap<i32, (i32, i32)> = simbolos.iter()
        .map(|s| (s.numero, (s.corpo.alcance, s.corpo.principal.or(s.corpo.cores.first().copied()).unwrap_or(0)))).collect();

    let dentro = filho(raiz, "barrier").unwrap_or(raiz);
    let partes = filho(raiz, "parts").or_else(|| filho(dentro, "parts"));
    let objetos: Vec<(&Element, i32, u8)> = partes.into_iter().flat_map(|p| elementos(p, "part"))
        .flat_map(|p| filho(p, "objects")).flat_map(|o| elementos(o, "object"))
        .filter_map(|o| tipos.get(o.attributes.get("symbol")?.as_str()).filter(|t| t.1 != TEXTO).map(|t| (o, t.0, t.1))).collect();

    let nos_textos = d.lista(32, textos.len(), 16);
    let nos_simbolos = d.lista(8, simbolos.len(), 4);
    let nos_objetos = d.lista(12, objetos.len(), 40);
    for ((tipo, texto), entrada) in textos.iter().zip(nos_textos) {
        let onde = d.juntar(&[texto.as_bytes(), &[0]].concat());
        d.por(entrada, onde);
        d.por(entrada + 4, texto.len() as u32 + 1);
        d.por(entrada + 8, *tipo as u32);
    }
    for (s, entrada) in simbolos.iter().zip(nos_simbolos) {
        let onde = d.juntar(&escrever_simbolo(s));
        d.por(entrada, onde);
    }
    for ((objeto, numero, tipo), entrada) in objetos.into_iter().zip(nos_objetos) {
        let pontos = coordenadas(objeto, tipo == AREA);
        // O OCAD roda no sentido contrário ao dos ponteiros do relógio, tal como o Mapper.
        let angulo = graus(crate::simbolos::numero(objeto, "rotation"));
        let mut o = Dados::default();
        o.longos(&[numero]);
        o.0.extend([tipo, 0]);
        o.curtos(&[angulo]).zeros(36).longos(&[pontos.len() as i32]).zeros(8).pontos(&pontos);
        let onde = d.juntar(&o.0);
        let (alcance, cor) = alcances.get(&numero).copied().unwrap_or_default();
        let limite = |k: fn(&(i32, i32)) -> i32| {
            let v = pontos.iter().map(|p| k(p) >> 8);
            [(v.clone().min().unwrap_or(0) - alcance) << 8, (v.max().unwrap_or(0) + alcance) << 8]
        };
        let ([x0, x1], [y0, y1]) = (limite(|p| p.0), limite(|p| p.1));
        let mut e = Dados::default();
        e.longos(&[x0, y0, x1, y1, onde as i32, o.0.len() as i32, numero]);
        e.0.extend([tipo, 0, 1, 0]);
        e.curtos(&[cor, 0, 0, 0]);
        d.0[entrada..entrada + 40].copy_from_slice(&e.0);
    }
    Ok(d.0)
}

pub fn gravar(raiz: &Element, caminho: impl AsRef<Path>) -> Resultado<()> {
    std::fs::write(&caminho, escrever(raiz)?).map_err(|e| format!("Não foi possível gravar {}: {e}", caminho.as_ref().display()))
}

#[cfg(test)]
mod testes {
    use super::*;

    const MAPA: &str = r#"<map><georeferencing scale="4000"/><colors>
        <color priority="0" name="Black" c="0" m="0" y="0" k="1" opacity="1"><spotcolors><namedcolor>BLACK</namedcolor></spotcolors></color>
        <color priority="1" name="Gray" c="0" m="0" y="0" k="0.5" opacity="1"/></colors>
        <symbols><symbol type="4" id="0" code="521" name="Building"><area_symbol inner_color="1" patterns="0"/></symbol>
        <symbol type="2" id="1" code="515.9" name="Wall"><line_symbol color="0" line_width="700" join_style="1" cap_style="0" segment_length="4000" show_at_least_one_symbol="true" mid_symbols_per_spot="1"/></symbol></symbols>
        <parts><part><objects>
        <object type="1" symbol="0"><coords>0 0;1000 0;1000 -1005;0 0 18;200 -100;300 -100;300 -200;200 -100 18;</coords></object>
        <object type="1" symbol="1"><coords>0 0 1;500 0;1000 500;1000 1000 32;3000 1000;</coords></object>
        </objects></part></parts></map>"#;

    fn em(d: &[u8], onde: usize) -> i32 {
        i32::from_le_bytes(d[onde..onde + 4].try_into().unwrap())
    }

    #[test]
    fn um_mapa_pequeno_fica_no_formato_do_ocad() {
        let d = escrever(&Element::parse(MAPA.as_bytes()).unwrap()).unwrap();
        assert_eq!((em(&d, 0), em(&d, 4)), (0x0CAD, 12));
        let simbolos = em(&d, 8) as usize;
        assert_eq!([4, 8, 12].map(|k| em(&d, simbolos + k)).map(|p| if p > 0 { em(&d, p as usize + 4) } else { 0 }), [521000, 515009, 0]);
        let muro = em(&d, simbolos + 8) as usize;
        assert_eq!(em(&d, muro + 796), 70 << 16); // cor 0 e largura 0,70 mm
        let objetos = em(&d, 12) as usize + 4;
        let pontos = |k: usize| {
            let o = em(&d, objetos + 40 * k + 16) as usize;
            (0..em(&d, o + 44) as usize).map(|i| (em(&d, o + 56 + 8 * i), em(&d, o + 60 + 8 * i)))
                .map(|(x, y)| (x >> 8, y >> 8, x & 255, y & 255)).collect::<Vec<_>>()
        };
        // O buraco começa com a marca 2 e o eixo dos y aponta para cima.
        assert_eq!(pontos(0), [(0, 0, 0, 0), (100, 0, 0, 0), (100, 101, 0, 0), (0, 0, 0, 0), (20, 10, 0, 2), (30, 10, 0, 0), (30, 20, 0, 0), (20, 10, 0, 0)]);
        assert_eq!(pontos(1), [(0, 0, 0, 0), (50, 0, 1, 0), (100, -50, 2, 0), (100, -100, 0, 8), (300, -100, 0, 0)]);
    }
}
