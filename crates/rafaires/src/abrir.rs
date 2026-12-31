//! Abre a imagem recebida e o mapa convertido, e deixa-os prontos a mostrar.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mapcomposer_comum::ajuste::Ajuste;
use mapcomposer_comum::cores::Cores;
use mapcomposer_comum::desenho::{Desenhador, Forma};
use mapcomposer_comum::leitura::{self, Lida};
use mapcomposer_comum::geometria::{lados, soma, vezes, Caixa, Ponto};
use mapcomposer_comum::mapa::Imagem;
use mapcomposer_comum::omap::{Ficheiro, Resultado, Tipo};
use mapcomposer_comum::simbolos::{elementos, filho, numero, simbolos_do_mapa, Conjunto, Cor, Motivo, Simbolo, SimboloPonto};
use mapcomposer_comum::tramas::Trama;
use rayon::prelude::*;
use xmltree::Element;

use crate::guardados::{self, Guardado};
use crate::nomes::nome_em_portugues;

/// Resolução a que ficam guardadas as formas do mapa.
pub const BASE: f64 = 600.0;

#[derive(Default)]
pub struct ImagemAberta {
    pub nome: String,
    pub caminho: PathBuf,
    /// A imagem e as cópias dela, cada uma com metade do tamanho da anterior.
    pub niveis: Vec<Imagem>,
    /// Pontos por polegada, se o ficheiro os disser.
    pub ppp: Option<f64>,
    /// Se não os disser, a distância em píxeis entre as linhas de norte.
    pub passo: Option<f64>,
    /// As resoluções que o ficheiro dizia, de lado e de alto, se eram diferentes e a imagem foi esticada.
    pub esticada: Option<[f64; 2]>,
    /// O que a pessoa fez à imagem do ficheiro, já aplicado aos níveis.
    pub ajuste: Ajuste,
    /// A imagem do ficheiro, se os níveis já não forem os dela.
    pub original: Option<Arc<Imagem>>,
    /// O que estava guardado da última vez que se abriu.
    pub guardado: Option<Guardado>,
}

impl ImagemAberta {
    /// Largura e altura da imagem do ficheiro.
    pub fn lados_da_original(&self) -> [usize; 2] {
        let i = self.original.as_deref().unwrap_or(&self.niveis[0]);
        [i.largura, i.altura]
    }

    /// A mesma imagem com outro ajuste, sempre calculado a partir da do ficheiro.
    pub fn com_ajuste(&self, ajuste: Ajuste) -> Self {
        let original = self.original.clone().unwrap_or_else(|| {
            let i = &self.niveis[0];
            Arc::new(Imagem { largura: i.largura, altura: i.altura, rgb: i.rgb.clone() })
        });
        let nova = ajuste.aplicar(&original);
        // Direitas, as linhas de norte podem passar a ver-se.
        let passo = if self.ppp.is_none() { mapcomposer_comum::resolucao::passo(&nova) } else { None };
        ImagemAberta {
            nome: self.nome.clone(), caminho: self.caminho.clone(), niveis: niveis(nova), ppp: self.ppp, passo, esticada: self.esticada,
            ajuste, original: (ajuste != Ajuste::default()).then_some(original), guardado: self.guardado,
        }
    }
}

pub struct ObjetoPronto {
    /// Posição na lista de símbolos.
    pub simbolo: usize,
    pub caixa: Caixa,
    pub formas: Vec<Forma>,
    pub tramas: Vec<Trama>,
}

pub struct SimboloUsado {
    pub codigo: String,
    pub nome: String,
    pub cor: [u8; 3],
    pub objetos: usize,
}

pub struct MapaAberto {
    pub nome: String,
    pub norma: String,
    pub escala: u32,
    /// Coordenadas em píxeis de uma imagem com BASE pontos por polegada.
    pub objetos: Vec<ObjetoPronto>,
    pub simbolos: Vec<SimboloUsado>,
    /// Código e nome de todos os símbolos da norma, usados ou não.
    pub da_norma: Vec<String>,
    pub cores: Cores,
    pub caixa: Caixa,
    /// Textos do mapa, que não se desenham.
    pub textos: usize,
    /// O meio de cada lado reto das linhas pretas, para acertar o mapa com a imagem.
    pub pretos: Vec<Ponto>,
}

fn nome(caminho: &Path) -> String {
    caminho.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn extensao(caminho: &Path) -> String {
    caminho.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn e_mapa(caminho: &Path) -> bool {
    ["omap", "xmap", "ocd"].contains(&extensao(caminho).as_str())
}

pub fn e_relatorio(caminho: &Path) -> bool {
    extensao(caminho) == "json"
}

/// Abre a imagem com os ajustes que a pessoa lhe tinha feito, se houver uma pasta onde se guardem.
pub fn imagem_ajustada(caminho: &Path, ajustes: Option<&Path>) -> Resultado<ImagemAberta> {
    let i = ImagemAberta { guardado: ajustes.and_then(|p| guardados::ler(p, caminho)), ..imagem(caminho)? };
    Ok(match i.guardado {
        Some(g) if g.ajuste() != Ajuste::default() => i.com_ajuste(g.ajuste()),
        _ => i,
    })
}

pub fn imagem(caminho: &Path) -> Resultado<ImagemAberta> {
    let Lida { imagem, ppp, esticada } = leitura::abrir(caminho)?;
    let passo = if ppp.is_none() { mapcomposer_comum::resolucao::passo(&imagem) } else { None };
    Ok(ImagemAberta { nome: nome(caminho), caminho: caminho.into(), niveis: niveis(imagem), ppp, passo, esticada, ..Default::default() })
}

/// A imagem e as metades sucessivas dela.
pub fn niveis(inteira: Imagem) -> Vec<Imagem> {
    let mut niveis = vec![inteira];
    while let Some(menor) = niveis.last().filter(|i| i.largura.max(i.altura) > 256).map(metade) {
        niveis.push(menor);
    }
    niveis
}

/// Cada píxel é a média de quatro.
fn metade(i: &Imagem) -> Imagem {
    let (largura, altura) = (i.largura.div_ceil(2), i.altura.div_ceil(2));
    let rgb = (0..largura * altura).into_par_iter().map(|n| {
        let (x, y) = (n % largura * 2, n / largura * 2);
        let (u, v) = ((x + 1).min(i.largura - 1), (y + 1).min(i.altura - 1));
        let quatro = [(x, y), (u, y), (x, v), (u, v)].map(|(x, y)| i.rgb[y * i.largura + x]);
        [0, 1, 2].map(|e| ((quatro.iter().map(|c| c[e] as u32).sum::<u32>() + 2) / 4) as u8)
    }).collect();
    Imagem { largura, altura, rgb }
}

/// O .omap gravado com o .ocd: ao lado dele ou, nas pastas convertidas, na subpasta dos detalhes.
fn par_do_ocd(ocd: &Path) -> Option<PathBuf> {
    let nome = ocd.with_extension("omap").file_name()?.to_owned();
    let pasta = ocd.parent()?;
    [pasta.join(&nome), pasta.join("detalhes").join(&nome)].into_iter().find(|c| c.is_file())
}

pub fn mapa(caminho: &Path) -> Resultado<MapaAberto> {
    let caminho = &if extensao(caminho) == "ocd" {
        par_do_ocd(caminho).ok_or("Este programa grava ficheiros .ocd, mas ainda não os lê.\nAbra o .omap do mesmo mapa. Se não o tiver, converta a imagem outra vez \
            e, ao gravar, escolha também o formato .omap.")?
    } else {
        caminho.to_path_buf()
    };
    let ficheiro = Ficheiro::abrir(caminho)?;
    preparar(&ficheiro, nome(caminho))
}

pub fn preparar(ficheiro: &Ficheiro, nome: String) -> Resultado<MapaAberto> {
    let conjunto = &ficheiro.conjunto;
    let desenhador = Desenhador::novo(BASE);
    let nomes: HashMap<&str, &str> = simbolos_do_mapa(ficheiro.raiz())
        .filter_map(|s| Some((s.attributes.get("code")?.as_str(), s.attributes.get("name")?.as_str()))).collect();
    let lidos = ficheiro.objetos(BASE);
    let mut quantos: HashMap<&str, usize> = HashMap::new();
    lidos.iter().for_each(|o| *quantos.entry(&o.codigo).or_default() += 1);
    let mut codigos: Vec<&str> = quantos.keys().copied().collect();
    let ordem = |c: &&str| (c.split('.').map(|n| n.parse().unwrap_or(u32::MAX)).collect::<Vec<_>>(), c.to_string());
    codigos.sort_by_key(ordem);
    let mut todos: Vec<&str> = nomes.keys().copied().collect();
    todos.sort_by_key(ordem);
    let da_norma = todos.iter().map(|c| format!("{c} {}", nome_em_portugues(nomes[c]))).collect();
    let lugar: HashMap<&str, usize> = codigos.iter().enumerate().map(|(i, c)| (*c, i)).collect();
    let impressas = Conjunto { por_codigo: HashMap::new(), cores: cores_impressas(ficheiro.raiz()), nomes_das_cores: HashMap::new() };
    let cor = |codigo: &str| cor_do_simbolo(&conjunto.por_codigo[codigo]).and_then(|p| impressas.cores.get(&p).copied());

    let objetos: Vec<ObjetoPronto> = lidos.par_iter().filter_map(|o| {
        let s = &conjunto.por_codigo[&o.codigo];
        let formas = desenhador.objeto(s, o.tipo, &o.aneis, o.angulo);
        let tramas = if o.tipo == Tipo::Area { desenhador.tramas(s, &o.aneis) } else { Vec::new() };
        let caixa = formas.iter().map(|f| f.caixa).chain(tramas.iter().map(|t| t.limite.caixa)).fold(Caixa::VAZIA, Caixa::unir);
        (!caixa.vazia()).then(|| ObjetoPronto { simbolo: lugar[o.codigo.as_str()], caixa, formas, tramas })
    }).collect();
    if objetos.is_empty() {
        return Err(format!("O mapa {nome} não tem objetos para mostrar."));
    }
    let pretos = lidos.iter().filter(|o| o.tipo == Tipo::Linha && cor(&o.codigo).is_some_and(|c| c.iter().all(|&v| v < 90)))
        .flat_map(|o| &o.aneis).flat_map(|a| {
            lados(a, false).into_iter().filter(|&v| !a[v].curvo()).map(|v| vezes(soma(a[v].p(), a[v + 1].p()), 0.5))
        }).collect();
    let simbolos = codigos.iter().map(|&c| SimboloUsado {
        codigo: c.to_string(),
        nome: nome_em_portugues(nomes.get(c).copied().unwrap_or_default()),
        cor: cor(c).unwrap_or([255; 3]),
        objetos: quantos[c],
    }).collect();
    let mut textos = 0;
    contar_textos(ficheiro.raiz(), &mut textos);
    let norma = norma(ficheiro.raiz()).unwrap_or_default();
    let caixa = objetos.iter().map(|o| o.caixa).fold(Caixa::VAZIA, Caixa::unir);
    Ok(MapaAberto { nome, norma, escala: ficheiro.escala, objetos, simbolos, da_norma, cores: Cores::novas(&impressas, &desenhador), caixa, textos, pretos })
}

fn cor_do_ponto(p: &SimboloPonto) -> Cor {
    p.cor.or(p.cor_da_borda).or_else(|| p.elementos.iter().find_map(|(s, _)| cor_do_simbolo(s)))
}

/// A cor que identifica um símbolo; num símbolo feito só de elementos, a do primeiro.
fn cor_do_simbolo(s: &Simbolo) -> Cor {
    s.cor_principal().or_else(|| match s {
        Simbolo::Ponto(p) => cor_do_ponto(p),
        Simbolo::Linha(l) => l.bordas.iter().find_map(|b| b.0).or_else(|| l.meio.as_ref().and_then(|m| cor_do_ponto(&m.ponto))),
        Simbolo::Area(a) => a.padroes.iter().find_map(|p| match &p.motivo {
            Motivo::Riscas { cor, .. } => *cor,
            Motivo::Pontos { ponto, .. } => cor_do_ponto(ponto),
        }),
        Simbolo::Composto(partes) => partes.iter().find_map(|p| cor_do_simbolo(p)),
        Simbolo::Outro => None,
    })
}

/// Cores do ecrã parecidas com as da impressão, por prioridade.
fn cores_impressas(raiz: &Element) -> HashMap<u8, [u8; 3]> {
    let cores = filho(raiz, "colors").into_iter().flat_map(|e| elementos(e, "color"));
    cores.filter_map(|c| Some((c.attributes.get("priority")?.parse().ok()?, impressa(["c", "m", "y", "k"].map(|t| numero(c, t)))))).collect()
}

/// Mistura as oito sobreposições de ciano, magenta e amarelo impressos, na proporção do papel que cada uma cobre.
fn impressa(cmyk: [f64; 4]) -> [u8; 3] {
    const TINTAS: [[f64; 3]; 8] = [[255.0, 255.0, 255.0], [0.0, 174.0, 239.0], [236.0, 0.0, 140.0], [46.0, 49.0, 146.0],
        [255.0, 242.0, 0.0], [0.0, 166.0, 81.0], [237.0, 28.0, 36.0], [54.0, 54.0, 57.0]];
    let mut rgb = [0.0; 3];
    for (i, tinta) in TINTAS.iter().enumerate() {
        let parte: f64 = (0..3).map(|e| { let v = cmyk[e].clamp(0.0, 1.0); if i >> e & 1 == 1 { v } else { 1.0 - v } }).product();
        (0..3).for_each(|e| rgb[e] += parte * tinta[e]);
    }
    rgb.map(|v| (v * (1.0 - cmyk[3].clamp(0.0, 1.0))).round() as u8)
}

fn norma(raiz: &Element) -> Option<String> {
    let dentro = filho(raiz, "barrier").unwrap_or(raiz);
    filho(raiz, "symbols").or_else(|| filho(dentro, "symbols"))?.attributes.get("id").cloned()
}

fn contar_textos(e: &Element, n: &mut usize) {
    for f in e.children.iter().filter_map(|c| c.as_element()).filter(|f| f.name != "symbols") {
        *n += usize::from(f.name == "object" && f.attributes.get("type").is_some_and(|t| t == "4"));
        contar_textos(f, n);
    }
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;

    /// Um mapa pequeno: três muros, uma árvore e uma área com riscas, tudo com 10 x 10 mm.
    pub const MAPA: &str = r#"<map><georeferencing scale="4000"/><colors count="3">
        <color priority="0" name="Preto" c="0" m="0" y="0" k="1"/><color priority="1" name="Verde" c="1" m="0" y="1" k="0"/>
        <color priority="2" name="Azul" c="1" m="0" y="0" k="0"/></colors>
        <symbols count="3" id="ISSprOM"><symbol type="4" id="0" code="308" name="Marsh"><area_symbol inner_color="-1">
        <pattern type="1" angle="0" line_spacing="500" line_offset="0" color="2" line_width="250"/></area_symbol></symbol>
        <symbol type="2" id="7" code="515" name="Impassable wall"><line_symbol color="0" line_width="400"/></symbol>
        <symbol type="1" id="9" code="417" name="Prominent large tree"><point_symbol inner_radius="400" inner_color="1"/></symbol></symbols>
        <parts><part><objects count="6"><object type="1" symbol="7"><coords>1000 1000;9000 1000;</coords></object>
        <object type="1" symbol="7"><coords>1000 1000;1000 7300;4100 9000;</coords></object>
        <object type="1" symbol="7"><coords>9000 1000;6200 3400;9000 9000;</coords></object>
        <object type="0" symbol="9"><coords>5000 6500;</coords></object><object type="4" symbol="9"><coords>1 1;</coords></object>
        <object type="1" symbol="0"><coords>2000 2000;4000 2000;4000 4000;2000 4000;2000 2000 18;</coords></object></objects></part></parts></map>"#;

    pub fn mapa_de_ensaio() -> MapaAberto {
        mapa_de(MAPA)
    }

    /// O mesmo mapa com mais muros, desiguais: com cinco lados apenas, várias resoluções encaixam igualmente bem.
    pub fn mapa_com_muros() -> MapaAberto {
        let muros: String = (0..24).map(|i| {
            let (x, y) = (700 + i * 3571 % 8300, 700 + i * 2713 % 8100);
            let (dx, dy) = (300 + i * 419 % 900, i * 677 % 1300);
            format!(r#"<object type="1" symbol="7"><coords>{x} {y};{} {};</coords></object>"#, x + dx, y + dy)
        }).collect();
        mapa_de(&MAPA.replace("</objects>", &(muros + "</objects>")))
    }

    fn mapa_de(texto: &str) -> MapaAberto {
        let caminho = std::env::temp_dir().join(format!("rafaires-{}-{:?}.omap", std::process::id(), std::thread::current().id()));
        std::fs::write(&caminho, texto).unwrap();
        let m = mapa(&caminho);
        std::fs::remove_file(&caminho).unwrap();
        m.unwrap()
    }

    #[test]
    fn o_mapa_traz_os_simbolos_contados_e_por_ordem() {
        let m = mapa_de_ensaio();
        let lista: Vec<_> = m.simbolos.iter().map(|s| (s.codigo.as_str(), s.nome.as_str(), s.objetos)).collect();
        assert_eq!(lista, [("308", "Pântano", 1), ("417", "Árvore grande", 1), ("515", "Muro intransponível", 3)]);
        assert_eq!((m.escala, m.textos, m.norma.as_str(), m.objetos.len()), (4000, 1, "ISSprOM", 5));
        assert_eq!(m.pretos.len(), 5);
    }

    #[test]
    fn um_ocd_abre_o_omap_que_se_gravou_com_ele() {
        let pasta = std::env::temp_dir().join(format!("rafaires-par-{}", std::process::id()));
        std::fs::create_dir_all(pasta.join("detalhes")).unwrap();
        let ocd = pasta.join("a.ocd");
        std::fs::write(&ocd, "x").unwrap();
        assert!(mapa(&ocd).is_err());
        std::fs::write(pasta.join("detalhes/a.omap"), MAPA).unwrap();
        assert_eq!(mapa(&ocd).unwrap().nome, "a.omap");
        std::fs::rename(pasta.join("detalhes/a.omap"), pasta.join("a.omap")).unwrap();
        assert_eq!(mapa(&ocd).unwrap().objetos.len(), 5);
        std::fs::remove_dir_all(pasta).unwrap();
    }

    #[test]
    fn os_ficheiros_errados_dao_uma_mensagem() {
        let erro = |nome: &str, dados: &[u8]| {
            let c = std::env::temp_dir().join(format!("rafaires-{}-{nome}", std::process::id()));
            std::fs::write(&c, dados).unwrap();
            let e = if e_mapa(&c) { mapa(&c).err() } else { imagem(&c).err() };
            std::fs::remove_file(&c).unwrap();
            e.unwrap()
        };
        assert!(erro("a.ocd", b"x").contains(".omap"));
        assert!(erro("a.omap", b"<map><georef").contains("Não foi possível ler"));
        assert!(erro("vazio.omap", br#"<map><georeferencing scale="4000"/></map>"#).contains("não tem objetos"));
        assert!(erro("a.png", b"\x89PNG\r\n\x1a\n").contains("Não foi possível abrir a imagem"));
        assert!(erro("a.gif", b"GIF89a").contains("PNG e JPEG"));
        assert!(imagem(Path::new("nada.png")).is_err());
    }
}
