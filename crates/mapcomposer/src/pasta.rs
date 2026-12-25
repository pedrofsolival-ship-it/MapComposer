//! Converte de seguida todas as imagens de uma pasta.
//!
//! Cada imagem é convertida num processo à parte: uma que falhe não para as outras, e o que ela escreveu fica guardado.
//! As que já estão convertidas não se repetem, e por isso o trabalho pode ser interrompido e retomado.

use std::fs::{self, File};
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use mapcomposer_comum::lote::{Linha, Lote};
use mapcomposer_comum::mapa::Imagem;
use mapcomposer_comum::omap::{Ficheiro, Resultado};
use mapcomposer_comum::{ocd, resolucao};
use mapcomposer_issprom::resolucao::descobrir;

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

pub fn converter(p: &Pedido) -> Resultado<()> {
    let passos = passos(p.modo)?;
    let modo = if p.modo == "final" { "final" } else { "rapido" };
    let mut lote = Lote::abrir(p.pasta, p.saida, modo, p.repetir)?;
    let total = lote.mapas.len();
    println!("{total} imagens, modo {}. Resultados em {}\n", p.modo, lote.saida.display());
    let (mut feitas, mut falhas) = (0, 0);
    for n in 0..total {
        print!("[{}/{total}] {}: ", n + 1, lote.mapas[n].nome);
        let _ = std::io::Write::flush(&mut std::io::stdout());
        if lote.mapas[n].ja_feito {
            println!("já estava convertida");
            continue;
        }
        let inicio = Instant::now();
        let mut linha = Linha::default();
        match uma(p, &lote, n, passos, &mut linha) {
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
        lote.acabar(n, &linha)?;
    }
    lote.gravar_resumo()?;
    println!("\nConvertidas agora: {feitas}. Já convertidas: {}. Por converter: {falhas}.", total - feitas - falhas);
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
fn uma(p: &Pedido, lote: &Lote, n: usize, passos: &str, linha: &mut Linha) -> Resultado<(String, String)> {
    let imagem = &lote.mapas[n].imagem;
    let (ppp, origem, aviso) = resolucao_de(imagem, p.ppp)?;
    linha.ppp = format!("{ppp:.1} ({origem})");
    print!("{} ppp ({origem}); ", format!("{ppp:.1}").replace('.', ","));
    if !aviso.is_empty() {
        print!("{aviso} ");
    }
    let _ = std::io::Write::flush(&mut std::io::stdout());
    linha.nota = aviso;
    let (omap, registo) = (lote.detalhe(n, "omap"), lote.detalhe(n, "txt"));
    let erro = |e: std::io::Error| format!("{}: {e}", registo.display());
    let escrito = File::create(&registo).map_err(erro)?;
    let mut comando = Command::new(std::env::current_exe().map_err(erro)?);
    comando.arg("converter").arg("--imagem").arg(imagem).arg("--ppp").arg(ppp.to_string()).arg("--passos").arg(passos)
        .arg("--saida").arg(&omap).arg("--comparacao").arg(lote.detalhe(n, "diferencas.png")).arg("--zonas").arg(lote.detalhe(n, "zonas-a-ver.json"));
    if let Some(s) = p.simbolos {
        comando.arg("--simbolos").arg(s);
    }
    let estado = comando.stdout(escrito.try_clone().map_err(erro)?).stderr(escrito).status().map_err(erro)?;
    let texto = fs::read_to_string(&registo).unwrap_or_default();
    if !estado.success() {
        return Err(format!("{} (ver {})", texto.lines().last().unwrap_or("A conversão parou sem explicação."), registo.display()));
    }
    let inteiro = lote.detalhe(n, "ocd");
    ocd::gravar(Ficheiro::abrir(&omap)?.raiz(), &inteiro)?;
    lote.guardar(n, &inteiro)?;
    ultimo_erro(&texto).ok_or_else(|| format!("O registo não diz o erro (ver {})", registo.display()))
}

/// A resolução da imagem, de onde veio, e um aviso se houver dúvidas.
fn resolucao_de(imagem: &Path, indicada: Option<f64>) -> Resultado<(f64, &'static str, String)> {
    if let Some(ppp) = indicada {
        return Ok((ppp, "indicada", String::new()));
    }
    let dados = fs::read(imagem).map_err(|e| format!("{}: {e}", imagem.display()))?;
    let aberta = Imagem::abrir(imagem.to_str().ok_or("O nome da imagem tem caracteres que não se conseguem ler.")?)?;
    descobrir(&aberta, resolucao::escrita(&dados))
}

/// O erro e o número de objetos da última medida que o conversor escreveu.
fn ultimo_erro(texto: &str) -> Option<(String, String)> {
    let linha = texto.lines().rev().find(|l| l.contains(" erro ") && l.contains(" objetos"))?;
    let erro = linha.split(" erro ").nth(1)?.split_whitespace().next()?;
    let objetos = linha.split(" objetos").next()?.split_whitespace().last()?;
    Some((erro.into(), objetos.into()))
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
    fn a_resolucao_escreve_se_com_virgula_ou_ponto() {
        assert_eq!((numero(""), numero("190,5"), numero("300")), (Ok(None), Ok(Some(190.5)), Ok(Some(300.0))));
        assert!(numero("alta").is_err() && numero("0").is_err());
    }

    #[test]
    fn so_ha_dois_modos() {
        assert!(passos("rapido").is_ok() && passos("final").is_ok() && passos("outro").is_err());
    }
}
