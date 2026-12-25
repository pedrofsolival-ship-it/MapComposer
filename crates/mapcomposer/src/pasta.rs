//! Converte de seguida todas as imagens de uma pasta.
//!
//! Cada imagem é convertida num processo à parte: uma que falhe não para as outras, e o que ela escreveu fica guardado.
//! As que já estão convertidas não se repetem, e por isso o trabalho pode ser interrompido e retomado.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use mapcomposer_comum::desenho::Janela;
use mapcomposer_comum::mapa::Imagem;
use mapcomposer_comum::omap::{Ficheiro, Resultado};
use mapcomposer_comum::{ocd, resolucao};

/// Milímetros entre duas linhas de norte num mapa de sprint: os da ISSprOM (símbolo 601) e os que se veem noutros mapas.
const ENTRE_LINHAS: [f64; 2] = [30.0, 50.0];
/// Duas resoluções são a mesma até esta diferença.
const IGUAL: f64 = 0.03;
/// Se outra resolução der um erro só um pouco maior do que a escolhida, avisa-se.
const DUVIDA: f64 = 1.4;
const HABITUAIS: [f64; 9] = [150.0, 200.0, 250.0, 254.0, 300.0, 350.0, 400.0, 500.0, 600.0];
/// Lado, em píxeis, da parte da imagem em que se experimentam as resoluções, e passo com que se procura.
const ZONA: i32 = 700;
const PASSO: i32 = 100;
const CONVERTIDOS: &str = "convertidos";
const DETALHES: &str = "detalhes";

/// Os passos de cada modo. O rápido dispensa a última procura vértice a vértice, que é a parte mais demorada.
pub fn passos(modo: &str) -> Resultado<&'static str> {
    match modo {
        "final" => Ok("rrdtrscrca"),
        "rapido" | "rápido" => Ok("rrdtrscrcA"),
        _ => Err(format!("Modo desconhecido: {modo}. Os modos são rapido e final.")),
    }
}

pub struct Pedido<'a> {
    pub pasta: &'a Path,
    pub saida: Option<&'a Path>,
    pub modo: &'a str,
    pub ppp: Option<f64>,
    pub simbolos: Option<&'a str>,
    pub repetir: bool,
}

/// Uma linha do resumo.
#[derive(Default)]
struct Linha {
    nome: String,
    ppp: String,
    minutos: f64,
    /// O erro em percentagem e o número de objetos.
    feito: Option<(String, String)>,
    nota: String,
}

pub fn converter(p: &Pedido) -> Resultado<()> {
    let passos = passos(p.modo)?;
    let imagens = imagens(p.pasta)?;
    if imagens.is_empty() {
        return Err(format!("Não há imagens PNG ou JPEG em {}.", p.pasta.display()));
    }
    let saida = p.saida.map_or_else(|| p.pasta.join(CONVERTIDOS), Path::to_path_buf);
    let detalhes = saida.join(DETALHES);
    fs::create_dir_all(&detalhes).map_err(|e| format!("{}: {e}", detalhes.display()))?;
    println!("{} imagens, modo {}. Resultados em {}\n", imagens.len(), p.modo, saida.display());

    let modo = if p.modo == "final" { "final" } else { "rapido" };
    let resumo = saida.join("resumo.csv");
    let antes = ler_resumo(&fs::read_to_string(&resumo).unwrap_or_default());
    let mut linhas: Vec<String> = Vec::new();
    let (mut feitas, mut falhas) = (0, 0);
    for (n, imagem) in imagens.iter().enumerate() {
        let nome = nome_do_mapa(imagem, &imagens);
        let ocad = saida.join(format!("{nome}.ocd"));
        print!("[{}/{}] {nome}: ", n + 1, imagens.len());
        let _ = std::io::Write::flush(&mut std::io::stdout());
        let anterior = antes.iter().find(|a| a.nome == nome);
        if !p.repetir && ja_feito(imagem, &ocad) && anterior.is_none_or(|a| a.modo == modo || a.modo == "final") {
            println!("já estava convertida");
            linhas.push(anterior.map_or_else(|| Linha { nome, nota: "já estava convertida".into(), ..Linha::default() }.escrita(""), |a| a.texto.clone()));
            continue;
        }
        let inicio = Instant::now();
        let mut linha = Linha { nome: nome.clone(), ..Linha::default() };
        match uma(p, imagem, passos, &detalhes.join(&nome), &ocad, &mut linha) {
            Ok(feito) => {
                linha.minutos = inicio.elapsed().as_secs_f64() / 60.0;
                println!("{}", format!("erro {} %, {} objetos, {:.1} min", feito.0, feito.1, linha.minutos).replace('.', ","));
                linha.feito = Some(feito);
                feitas += 1;
            }
            Err(e) => {
                println!("NÃO convertida. {e}");
                linha.nota = e;
                falhas += 1;
            }
        }
        linhas.push(linha.escrita(modo));
        // Depois de cada mapa, para haver resumo mesmo que se interrompa; com as linhas antigas dos que ainda faltam.
        let por_ver = imagens[n + 1..].iter().map(|i| nome_do_mapa(i, &imagens));
        let resto = por_ver.filter_map(|nome| antes.iter().find(|a| a.nome == nome)).map(|a| a.texto.clone());
        gravar_resumo(&resumo, linhas.iter().cloned().chain(resto))?;
    }
    println!("\nConvertidas agora: {feitas}. Já convertidas: {}. Por converter: {falhas}.", imagens.len() - feitas - falhas);
    if falhas > 0 { Err("Houve imagens que não foram convertidas; os motivos estão em cima e em resumo.csv.".into()) } else { Ok(()) }
}

/// Pergunta o que falta a quem abriu o programa com dois cliques ou lhe largou uma pasta em cima, e converte-a.
/// No fim espera, porque o Windows fecha a janela quando o programa acaba.
pub fn perguntar(caminho: Option<&str>) -> Resultado<()> {
    let feito = perguntar_e_converter(caminho);
    if let Err(e) = &feito {
        println!("{e}");
    }
    resposta("\nPrima Enter para fechar. ")?;
    // A razão já ficou escrita, antes da espera.
    feito.map_err(|_| "Terminou com falhas.".into())
}

fn perguntar_e_converter(caminho: Option<&str>) -> Resultado<()> {
    println!("Rafaires: converter uma pasta de imagens de mapas de sprint (ISSprOM) em .ocd\n");
    let pasta = match caminho {
        Some(c) => c.to_string(),
        None => resposta("Arraste para aqui a pasta com as imagens e prima Enter: ")?,
    };
    let pasta = Path::new(pasta.trim_matches('"'));
    if !pasta.is_dir() {
        return Err(format!("{} não é uma pasta. Indique a pasta onde estão as imagens.", pasta.display()));
    }
    let modo = if resposta("Modo: R (rápido, rascunho) ou F (final). Enter para final: ")?.eq_ignore_ascii_case("r") { "rapido" } else { "final" };
    let ppp = numero(&resposta("Resolução das imagens, em ppp. Enter para o programa a descobrir: ")?)?;
    println!();
    converter(&Pedido { pasta, saida: None, modo, ppp, simbolos: None, repetir: false })
}

fn resposta(pergunta: &str) -> Resultado<String> {
    print!("{pergunta}");
    let _ = std::io::Write::flush(&mut std::io::stdout());
    let mut texto = String::new();
    std::io::stdin().read_line(&mut texto).map_err(|e| format!("Não foi possível ler a resposta: {e}"))?;
    Ok(texto.trim().to_string())
}

/// A resolução escrita pela pessoa, com ponto ou vírgula; nada, se carregou só em Enter.
fn numero(texto: &str) -> Resultado<Option<f64>> {
    if texto.is_empty() {
        return Ok(None);
    }
    let ppp = texto.replace(',', ".").parse::<f64>().ok().filter(|p| (50.0..=2400.0).contains(p));
    ppp.map(Some).ok_or_else(|| format!("A resolução tem de ser um número entre 50 e 2400: {texto}"))
}

/// Converte uma imagem. Devolve o erro e o número de objetos.
fn uma(p: &Pedido, imagem: &Path, passos: &str, base: &Path, ocad: &Path, linha: &mut Linha) -> Resultado<(String, String)> {
    let (ppp, origem, aviso) = resolucao_de(imagem, p.ppp)?;
    linha.ppp = format!("{ppp:.1} ({origem})");
    print!("{} ppp ({origem}); ", linha.ppp.split(' ').next().unwrap_or_default().replace('.', ","));
    if !aviso.is_empty() {
        print!("{aviso} ");
    }
    let _ = std::io::Write::flush(&mut std::io::stdout());
    linha.nota = aviso;
    let com = |extensao: &str| PathBuf::from(format!("{}.{extensao}", base.display()));
    let (omap, registo) = (com("omap"), com("txt"));
    let erro = |e: std::io::Error| format!("{}: {e}", registo.display());
    let escrito = File::create(&registo).map_err(erro)?;
    let mut comando = Command::new(std::env::current_exe().map_err(erro)?);
    comando.arg("converter").arg("--imagem").arg(imagem).arg("--ppp").arg(ppp.to_string()).arg("--passos").arg(passos)
        .arg("--saida").arg(&omap).arg("--comparacao").arg(com("diferencas.png")).arg("--zonas").arg(com("zonas-a-ver.json"));
    if let Some(s) = p.simbolos {
        comando.arg("--simbolos").arg(s);
    }
    let estado = comando.stdout(escrito.try_clone().map_err(erro)?).stderr(escrito).status().map_err(erro)?;
    let texto = fs::read_to_string(&registo).unwrap_or_default();
    if !estado.success() {
        return Err(format!("{} (ver {})", texto.lines().last().unwrap_or("A conversão parou sem explicação."), registo.display()));
    }
    // Só aparece na pasta quando está inteiro: um ficheiro a meio passava por mapa já convertido.
    let provisorio = com("ocd");
    ocd::gravar(Ficheiro::abrir(&omap)?.raiz(), &provisorio)?;
    // O mapa anterior pode já ter sido emendado à mão no OCAD: guarda-se, em vez de se perder.
    if ocad.exists() {
        let livre = (1..).map(|n| com(&format!("anterior-{n}.ocd"))).find(|f| !f.exists()).unwrap_or_default();
        fs::rename(ocad, &livre).map_err(|e| format!("{}: {e} (está aberto no OCAD?)", ocad.display()))?;
    }
    fs::rename(&provisorio, ocad).map_err(|e| format!("{}: {e}", ocad.display()))?;
    ultimo_erro(&texto).ok_or_else(|| format!("O registo não diz o erro (ver {})", registo.display()))
}

/// O erro e o número de objetos da última medida que o conversor escreveu.
fn ultimo_erro(texto: &str) -> Option<(String, String)> {
    let linha = texto.lines().rev().find(|l| l.contains(" erro ") && l.contains(" objetos"))?;
    let erro = linha.split(" erro ").nth(1)?.split_whitespace().next()?;
    let objetos = linha.split(" objetos").next()?.split_whitespace().last()?;
    Some((erro.into(), objetos.into()))
}

/// A resolução da imagem, de onde veio, e um aviso se houver dúvidas.
fn resolucao_de(imagem: &Path, indicada: Option<f64>) -> Resultado<(f64, &'static str, String)> {
    if let Some(ppp) = indicada {
        return Ok((ppp, "indicada", String::new()));
    }
    let dados = fs::read(imagem).map_err(|e| format!("{}: {e}", imagem.display()))?;
    let aberta = Imagem::abrir(imagem.to_str().ok_or("O nome da imagem tem caracteres que não se conseguem ler.")?)?;
    let escrita = resolucao::escrita(&dados);
    let linhas: Vec<f64> = resolucao::passo(&aberta).map(|passo| ENTRE_LINHAS.map(|mm| redonda(passo / mm * 25.4))).into_iter().flatten().collect();
    let concordam = |a: f64, b: f64| (a / b - 1.0).abs() < IGUAL;
    match escrita {
        Some(e) if linhas.is_empty() || concordam(e, linhas[0]) => return Ok((e, "do ficheiro", String::new())),
        None if linhas.is_empty() => return Err("A imagem não diz a resolução e não se encontraram três linhas de norte: indique-a com --ppp.".into()),
        _ => {}
    }
    // Nem todos os mapas têm as linhas de norte à mesma distância: fica a resolução com que os símbolos se reconhecem melhor.
    let zona = aberta.recortar(zona_cheia(&aberta));
    let mut ensaios: Vec<(f64, f64)> = escrita.into_iter().chain(linhas).filter(|p| (100.0..1300.0).contains(p)).map(|p| (crate::erro_com(&zona, p), p)).collect();
    ensaios.sort_by(|a, b| a.0.total_cmp(&b.0));
    let &(melhor, ppp) = ensaios.first().filter(|m| m.0.is_finite()).ok_or("Não se conseguiu calcular a resolução: indique-a com --ppp.")?;
    let duvida = ensaios.iter().find(|e| !concordam(e.1, ppp) && e.0 < DUVIDA * melhor)
        .map(|e| format!("ATENÇÃO: a resolução é duvidosa; se o mapa sair com símbolos errados, repita com --ppp {}.", e.1));
    Ok((ppp, if escrita.is_some_and(|e| concordam(e, ppp)) { "do ficheiro" } else { "das linhas de norte" }, duvida.unwrap_or_default()))
}

/// As resoluções habituais, se a medida lhes ficar muito perto.
fn redonda(ppp: f64) -> f64 {
    HABITUAIS.into_iter().find(|h| (ppp / h - 1.0).abs() < 0.004).unwrap_or((10.0 * ppp).round() / 10.0)
}

/// A parte da imagem com mais desenho, onde se experimentam as resoluções.
fn zona_cheia(i: &Imagem) -> Janela {
    let (w, h) = (i.largura as i32, i.altura as i32);
    let (l, a) = (ZONA.min(w), ZONA.min(h));
    let cheia = |x0: i32, y0: i32| {
        (y0..y0 + a).step_by(3).flat_map(|y| (x0 + 1..x0 + l).step_by(3).map(move |x| (x, y))).filter(|&(x, y)| {
            let k = (y * w + x) as usize;
            (0..3).any(|c| i.rgb[k][c].abs_diff(i.rgb[k - 1][c]) > 60)
        }).count()
    };
    let sitios = |total: i32, lado: i32| (0..=(total - lado) / PASSO).map(move |n| n * PASSO);
    let (x0, y0) = sitios(h, a).flat_map(|y| sitios(w, l).map(move |x| (x, y))).max_by_key(|&(x, y)| cheia(x, y)).unwrap_or((0, 0));
    Janela { x0, y0, x1: x0 + l, y1: y0 + a }
}

fn imagens(pasta: &Path) -> Resultado<Vec<PathBuf>> {
    let lidas = fs::read_dir(pasta).map_err(|e| format!("Não foi possível abrir a pasta {}: {e}", pasta.display()))?;
    let mut saida: Vec<PathBuf> = lidas.filter_map(|f| Some(f.ok()?.path())).filter(|f| {
        f.is_file() && f.extension().is_some_and(|e| ["png", "jpg", "jpeg"].iter().any(|x| e.eq_ignore_ascii_case(x)))
    }).collect();
    saida.sort();
    Ok(saida)
}

/// O nome da imagem sem a extensão, a não ser que haja outra só com a extensão diferente.
fn nome_do_mapa(imagem: &Path, todas: &[PathBuf]) -> String {
    let nome = |f: &Path| f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if todas.iter().filter(|f| nome(f).eq_ignore_ascii_case(&nome(imagem))).count() > 1 {
        return imagem.file_name().unwrap_or_default().to_string_lossy().replace('.', "-");
    }
    nome(imagem)
}

fn ja_feito(imagem: &Path, ocad: &Path) -> bool {
    let quando = |f: &Path| fs::metadata(f).and_then(|m| m.modified()).ok();
    matches!((quando(imagem), quando(ocad)), (Some(i), Some(o)) if o >= i)
}

impl Linha {
    /// Como fica no resumo: colunas separadas e vírgulas decimais, como o Excel em português as lê.
    fn escrita(&self, modo: &str) -> String {
        let (erro, objetos) = self.feito.clone().unwrap_or_default();
        let minutos = if self.feito.is_some() { format!("{:.1}", self.minutos).replace('.', ",") } else { String::new() };
        let campos = [self.nome.clone(), modo.into(), self.ppp.replace('.', ","), erro.replace('.', ","), objetos, minutos, self.nota.clone()];
        campos.map(|c| format!("\"{}\"", c.replace('"', "\"\"").replace(['\r', '\n'], " "))).join(";")
    }
}

/// Um mapa de que o resumo já fala, com a linha tal como lá está.
struct Anterior {
    nome: String,
    modo: String,
    texto: String,
}

/// As linhas dos mapas convertidos. As das falhas não interessam: esses mapas repetem-se.
fn ler_resumo(texto: &str) -> Vec<Anterior> {
    texto.lines().skip(1).filter_map(|l| {
        let mut campos = l.strip_prefix('"')?.split("\";\"");
        let (nome, modo, _, erro) = (campos.next()?, campos.next()?, campos.next()?, campos.next()?);
        (!erro.is_empty()).then(|| Anterior { nome: nome.replace("\"\"", "\""), modo: modo.into(), texto: l.into() })
    }).collect()
}

fn gravar_resumo(caminho: &Path, linhas: impl Iterator<Item = String>) -> Resultado<()> {
    let texto = "\u{feff}Mapa;Modo;Resolução (ppp);Erro (%);Objetos;Tempo (min);Nota\r\n".to_string() + &linhas.map(|l| l + "\r\n").collect::<String>();
    fs::write(caminho, texto).map_err(|e| format!("{}: {e} (está aberto noutro programa?)", caminho.display()))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_se_a_ultima_medida_do_registo() {
        let texto = "r        erro 0.517 % (falta 0.1, sobra 0.2, sem folga 0.9), 3400 objetos, 23.0 s\n         171 linhas unidas a outras, 108 objetos mudados\n\
            u        erro 0.284 % (falta 0.154, sobra 0.152, sem folga 0.692), 3499 objetos, 31.2 s\n80 zonas a ver\n";
        assert_eq!(ultimo_erro(texto), Some(("0.284".into(), "3499".into())));
        assert_eq!(ultimo_erro("nada"), None);
    }

    #[test]
    fn duas_imagens_com_o_mesmo_nome_dao_dois_mapas() {
        let todas = ["a/mapa.png", "a/mapa.JPG", "a/outro.png"].map(PathBuf::from);
        assert_eq!(todas.each_ref().map(|f| nome_do_mapa(f, &todas)), ["mapa-png", "mapa-JPG", "outro"]);
    }

    #[test]
    fn uma_resolucao_quase_redonda_e_redonda() {
        assert_eq!([299.9, 300.2, 496.04, 190.52].map(redonda), [300.0, 300.0, 496.0, 190.5]);
    }

    #[test]
    fn o_resumo_le_se_como_se_escreveu() {
        let feita = Linha { nome: "a \"b\"".into(), ppp: "300.0 (indicada)".into(), minutos: 1.62, feito: Some(("0.363".into(), "973".into())), nota: String::new() };
        let falhou = Linha { nome: "c".into(), nota: "não abre".into(), ..Linha::default() };
        let lidas = ler_resumo(&format!("título\r\n{}\r\n{}\r\n", feita.escrita("rapido"), falhou.escrita("rapido")));
        assert_eq!(lidas.len(), 1);
        assert_eq!((lidas[0].nome.as_str(), lidas[0].modo.as_str()), ("a \"b\"", "rapido"));
        assert_eq!(lidas[0].texto, feita.escrita("rapido"));
    }

    #[test]
    fn a_resolucao_escreve_se_com_virgula_ou_ponto() {
        assert_eq!((numero(""), numero("190,5"), numero("300")), (Ok(None), Ok(Some(190.5)), Ok(Some(300.0))));
        assert!(numero("alta").is_err() && numero("0").is_err());
    }

    #[test]
    fn so_ha_dois_modos() {
        assert!(passos("rapido").is_ok() && passos("final").is_ok() && passos("outro").is_err());
    }
}
