//! Linha de comandos do conversor.

mod pasta;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use mapcomposer_comum::reler::Ciclo;
use mapcomposer_comum::desenho::Janela;
use mapcomposer_comum::geometria::Caixa;
use mapcomposer_comum::leitura::{self, RESOLUCOES};
use mapcomposer_comum::mapa::{Imagem, Mapa};
use mapcomposer_comum::medida::{comparacao, medir, por_simbolo};
use mapcomposer_comum::omap::{Ficheiro, Objeto, Resultado};
use mapcomposer_conversor::{self as conversor, Definicoes, Norma};
use mapcomposer_issprom::completar;
use mapcomposer_issprom::passos::{dar, PASSOS, PASSOS_RAPIDOS};

const AJUDA: &str = "Uso: mapcomposer COMANDO [opções]

  converter    da imagem ao mapa vetorial, já ajustado. Basta indicar a imagem:
                 mapcomposer converter --imagem mapa.png
               o mapa fica ao lado dela, em mapa-convertido.ocd
               opcionais: --norma, --escala, --ppp, --modo, --recorte, --so, --saida e, só em mapas de sprint inteiros,
               --passos, --ciclo, --simbolos, --tramas, --comparacao, --desenho, --zonas, --relatorio
  pasta        converte todas as imagens PNG e JPEG de uma pasta, uma a uma, em .ocd (mapas de sprint, ISSprOM)
               --pasta; opcionais: --modo, --ppp, --saida (pasta), --simbolos, --repetir sim
               também se pode escrever só o caminho da pasta: o programa pergunta o resto
  reconhecer   só o reconhecimento dos símbolos
               --imagem, --ppp, --simbolos, --saida
  acertar      ajusta à imagem um mapa já reconhecido e mede a diferença entre os dois
               --mapa, --imagem, --ppp
  exportar     passa um mapa .omap para o formato OCAD 12
               --mapa, --saida

  --imagem FICHEIRO      imagem do mapa, tal como foi recebida
  --norma NORMA          sprint (ISSprOM, por omissão) ou floresta (ISOM)
  --escala N             na floresta: 15000 (por omissão), 10000, 7500, 5000 ou 4000
  --ppp N                resolução da imagem, em pontos por polegada; em converter e em pasta, sem ela, usa-se a que o
                         ficheiro diz ou a que se calcula pelas linhas de norte
  --so curvas            grava só as curvas de nível (101, 102 e 103)
  --simbolos FICHEIRO    conjunto de símbolos ISSprOM do OpenOrienteering Mapper (.omap); por omissão, o que o conversor traz
  --modo MODO            em converter e em pasta: rapido (rascunho, cerca de metade do tempo) ou final (por omissão)
  --tramas FICHEIRO      PNG a criar com os pontos e as riscas das tramas a branco
  --mapa FICHEIRO        mapa .omap a ajustar
  --ignorar FICHEIRO     imagem em que os píxeis brancos não contam (tramas)
  --recorte X,Y,L,A      trabalha só nesta parte da imagem, em píxeis: canto, largura e altura
  --imagem-recortada F   PNG com essa parte
  --passos LETRAS        r: acerto fino; p: polimento; s: calibrar os símbolos;
                         c: conferência e acerto do que mudou;
                         u: unir as partes da mesma curva de nível num só objeto, e as pedras em cima de muros aos muros;
                         e: endireitar, tirando os vértices que a imagem não pede;
                         d: descobrir como a imagem foi feita; t: descobrir as tintas que se somam às de baixo;
                         n: pontos nos nós da grelha e pena do Windows, se a imagem foi feita assim (N: deixar);
                         G: procurar para cada vértice o melhor nó da grelha, depois de n; q: o mesmo, mais depressa; g: por aproximação;
                         1 a 8: subdivisões do píxel
                         f: acrescentar o que falta onde a imagem e o mapa não coincidem;
                         z: reler as piores zonas com cada píxel dividido e experimentar nelas outras soluções;
                         a: o remate que serve à imagem, usqfzGzu ou urpepfzru; A: o mesmo, mais depressa, usqfzu ou urefu;
                         (por omissão: rrdtrscrca em converter, rrdtrrccr em acertar)
  --ciclo AJUSTES        por exemplo voltas=6 niveis=1,2: ajustes dos passos f e z: voltas, zonas (as piores em cada volta), meta (erro em %),
                         niveis (divisões do píxel em cada leitura, 1,2; 0 para não reler), hipoteses (soluções a
                         experimentar por objeto, 4), diferenca, minimo, lado, margem, ganho, objeto,
                         regra (custo de cada coisa sem sentido num mapa, 4)
  --saida FICHEIRO       mapa a criar, .omap ou .ocd
  --comparacao FICHEIRO  PNG com as diferenças: vermelho, só na imagem; azul, só no mapa
  --desenho FICHEIRO     PNG com o mapa desenhado
  --zonas FICHEIRO       JSON com as zonas que o ciclo não resolveu, das piores para as melhores, em píxeis da imagem
  --relatorio N          os N símbolos com mais erro";

/// Opções que cada comando aceita.
fn aceites(comando: &str) -> &'static [&'static str] {
    match comando {
        "converter" => &["imagem", "norma", "escala", "ppp", "modo", "saida", "recorte", "so", "simbolos", "tramas", "passos", "ciclo", "comparacao", "desenho", "zonas", "relatorio"],
        "pasta" => &["pasta", "modo", "ppp", "saida", "simbolos", "repetir"],
        "reconhecer" => &["imagem", "ppp", "simbolos", "tramas", "saida"],
        "acertar" => &["mapa", "imagem", "ppp", "ignorar", "recorte", "imagem-recortada", "passos", "ciclo", "saida", "comparacao", "desenho", "zonas", "relatorio"],
        _ => &["mapa", "saida"],
    }
}

/// Ficheiros que se leem e nunca se podem substituir, e os que se criam.
const ORIGINAIS: [&str; 4] = ["imagem", "mapa", "simbolos", "ignorar"];
const CRIADOS: [&str; 6] = ["saida", "tramas", "imagem-recortada", "comparacao", "desenho", "zonas"];

struct Opcoes(HashMap<String, String>);

impl Opcoes {
    fn ler(comando: &str, mut lista: impl Iterator<Item = String>) -> Resultado<Self> {
        let mut saida = HashMap::new();
        while let Some(nome) = lista.next() {
            let nome = nome.strip_prefix("--").ok_or_else(|| format!("Argumento inesperado: {nome}"))?.to_string();
            if !aceites(comando).contains(&nome.as_str()) {
                return Err(format!("O comando {comando} não tem a opção --{nome}. Tem estas: --{}.", aceites(comando).join(", --")));
            }
            let valor = lista.next().ok_or_else(|| format!("Falta o valor de --{nome}"))?;
            saida.insert(nome, valor);
        }
        let o = Opcoes(saida);
        o.conferir(comando)?;
        Ok(o)
    }

    /// O que está mal diz-se já, e não ao fim de uma conversão demorada.
    fn conferir(&self, comando: &str) -> Resultado<()> {
        if self.opcional("ppp").is_some() {
            self.ppp()?;
        }
        if comando == "pasta" {
            return Ok(()); // a saída é uma pasta, que se cria
        }
        for nome in CRIADOS {
            let Some(texto) = self.opcional(nome) else { continue };
            let caminho = Path::new(texto);
            let pasta = caminho.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            if !pasta.is_dir() {
                return Err(format!("--{nome}: a pasta {} não existe.", pasta.display()));
            }
            let Ok(novo) = caminho.canonicalize() else { continue }; // ainda não existe
            let mesmo = |o: &&str| self.opcional(o).is_some_and(|o| Path::new(o).canonicalize().is_ok_and(|o| o == novo));
            if let Some(original) = ORIGINAIS.iter().find(|o| mesmo(o)) {
                return Err(format!("--{nome} substituía o ficheiro de --{original} ({texto}). Escolha outro nome."));
            }
        }
        if let Some(saida) = self.opcional("saida") {
            let formatos: &[&str] = if comando == "exportar" { &["ocd"] } else { &["ocd", "omap"] };
            if !Path::new(saida).extension().is_some_and(|e| formatos.iter().any(|f| e.eq_ignore_ascii_case(f))) {
                return Err(format!("--saida tem de acabar em .{}.", formatos.join(" ou .")));
            }
        }
        Ok(())
    }

    fn obrigatoria(&self, nome: &str) -> Resultado<&str> {
        self.opcional(nome).ok_or_else(|| format!("Falta --{nome}"))
    }

    fn ppp(&self) -> Resultado<f64> {
        self.obrigatoria("ppp")?.replace(',', ".").parse().ok().filter(|p| RESOLUCOES.contains(p))
            .ok_or_else(|| format!("--ppp tem de ser um número entre {} e {}.", RESOLUCOES.start(), RESOLUCOES.end()))
    }

    fn opcional(&self, nome: &str) -> Option<&str> {
        self.0.get(nome).map(String::as_str)
    }
}

/// Uma parte da imagem, escrita como X,Y,LARGURA,ALTURA.
fn ler_recorte(texto: &str, imagem: &Imagem) -> Resultado<Janela> {
    let n: Option<Vec<i32>> = texto.split(',').map(|v| v.trim().parse().ok()).collect();
    let Some([x, y, l, a]) = n.as_deref().and_then(|n| <[i32; 4]>::try_from(n).ok()) else {
        return Err("--recorte pede X,Y,LARGURA,ALTURA, em píxeis.".into());
    };
    Janela::de(Janela { x0: x, y0: y, x1: x.saturating_add(l), y1: y.saturating_add(a) }.caixa(), imagem.largura, imagem.altura)
        .ok_or("--recorte está fora da imagem.".into())
}

/// O nome do mapa quando a pessoa não o indica: ao lado da imagem, sem tapar nenhum ficheiro que já lá esteja.
fn saida_por_omissao(imagem: &Path) -> PathBuf {
    let nome = imagem.file_stem().unwrap_or_default().to_string_lossy();
    (1..).map(|n| imagem.with_file_name(if n == 1 { format!("{nome}-convertido.ocd") } else { format!("{nome}-convertido-{n}.ocd") }))
        .find(|c| !c.exists()).unwrap()
}

/// Da imagem ao mapa. O que não se indica descobre-se ou fica com o valor habitual.
fn converter(mut o: Opcoes) -> Resultado<()> {
    let norma = match o.opcional("norma").unwrap_or("sprint") {
        "sprint" => Norma::Sprint,
        "floresta" => Norma::Floresta,
        n => return Err(format!("--norma tem de ser sprint ou floresta, e não {n}.")),
    };
    let escala = match o.opcional("escala") {
        None => norma.escalas()[0],
        Some(t) => t.trim_start_matches("1:").parse().ok().filter(|e| norma.escalas().contains(e)).ok_or_else(|| {
            format!("--escala: nesta norma servem {}.", norma.escalas().iter().map(|e| format!("1:{e}")).collect::<Vec<_>>().join(", "))
        })?,
    };
    let rapido = match o.opcional("modo").unwrap_or("final") {
        "final" => false,
        "rapido" => true,
        m => return Err(format!("--modo tem de ser rapido ou final, e não {m}.")),
    };
    let so_curvas = match o.opcional("so") {
        None => false,
        Some("curvas") => true,
        Some(t) => return Err(format!("--so tem de ser curvas, e não {t}.")),
    };
    // As opções que mostram o trabalho passo a passo só existem no conversor de sprint, com a imagem inteira.
    let simples = norma == Norma::Floresta || o.opcional("recorte").is_some() || so_curvas;
    if let Some(n) = ["simbolos", "tramas", "passos", "ciclo", "comparacao", "desenho", "zonas", "relatorio"].iter().find(|n| simples && o.opcional(n).is_some()) {
        return Err(format!("--{n} só serve para mapas de sprint inteiros, com todos os símbolos."));
    }
    let caminho = PathBuf::from(o.obrigatoria("imagem")?);
    let lida = leitura::abrir(&caminho)?;
    if let Some([x, y]) = lida.esticada {
        println!("O ficheiro diz {x} ppp de lado e {y} de alto: a imagem foi esticada para ficar com as proporções certas.");
    }
    let mut d = Definicoes { rapido, so_curvas, ..Definicoes::novas(norma, escala, 0.0) };
    d.zona = o.opcional("recorte").map(|t| ler_recorte(t, &lida.imagem)).transpose()?;
    d.ppp = if o.opcional("ppp").is_some() {
        o.ppp()?
    } else {
        let (ppp, origem, duvida) = conversor::descobrir(&lida.imagem, lida.ppp, &d).map_err(|e| format!("{e} (--ppp)"))?;
        println!("Resolução: {ppp} ppp ({origem}). {duvida}");
        ppp
    };
    let saida = o.opcional("saida").map_or_else(|| saida_por_omissao(&caminho), PathBuf::from);
    if simples {
        let pasta = std::env::temp_dir().join(format!("mapcomposer-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).map_err(|e| format!("{}: {e}", pasta.display()))?;
        let feito = conversor::converter(lida.imagem, &d, &pasta).and_then(|(erro, objetos, aviso)| {
            let extensao = if saida.extension().is_some_and(|e| e.eq_ignore_ascii_case("omap")) { "omap" } else { "ocd" };
            std::fs::copy(conversor::ficheiro(&pasta, extensao), &saida).map_err(|e| format!("Não foi possível gravar {}: {e}", saida.display()))?;
            println!("erro {erro:.3} %, {objetos} objetos. {}", aviso.unwrap_or_default());
            Ok(())
        });
        let _ = std::fs::remove_dir_all(&pasta);
        feito?;
    } else {
        drop(lida);
        o.0.insert("ppp".into(), d.ppp.to_string());
        o.0.insert("saida".into(), saida.to_string_lossy().into_owned());
        o.0.entry("passos".into()).or_insert(if rapido { PASSOS_RAPIDOS } else { PASSOS }.into());
        reconhecer(&o, true)?;
    }
    println!("Mapa gravado em {}", saida.display());
    Ok(())
}

fn acertar(o: &Opcoes) -> Resultado<()> {
    let ppp = o.ppp()?;
    let mut ficheiro = Ficheiro::abrir(o.obrigatoria("mapa")?)?;
    completar(&mut ficheiro)?;
    let mut imagem = Imagem::abrir(o.obrigatoria("imagem")?)?;
    let mut mascara = o.opcional("ignorar").map(Imagem::abrir).transpose()?;
    let mut objetos = ficheiro.objetos(ppp);
    if let Some(texto) = o.opcional("recorte") {
        let j = ler_recorte(texto, &imagem)?;
        imagem = imagem.recortar(j);
        mascara = mascara.map(|m| m.recortar(j));
        for v in objetos.iter_mut().flat_map(|o| &mut o.aneis).flatten() {
            (v.x, v.y) = (v.x - j.x0 as f64, v.y - j.y0 as f64);
        }
        let dentro = Caixa([0.0, 0.0, j.largura() as f64, j.altura() as f64]).alargar(20.0);
        objetos.retain(|o| Caixa::de(o.aneis.iter().flatten().map(|v| v.p())).toca(&dentro));
        if let Some(caminho) = o.opcional("imagem-recortada") {
            imagem.gravar(caminho)?;
        }
    }
    let conta = mascara.map(|m| m.rgb.iter().map(|c| c[0] < 128).collect());
    ajustar(o, ficheiro, imagem, conta, &objetos, "rrdtrrccr")
}

/// Aproxima os objetos da imagem, passo a passo, e grava o que se pediu.
///
/// Sem passos pedidos, `passos` faz-se sempre; o resto depende de se saber, ou não, como a imagem foi desenhada.
fn ajustar(o: &Opcoes, mut ficheiro: Ficheiro, imagem: Imagem, conta: Option<Vec<bool>>, objetos: &[Objeto], passos: &str) -> Resultado<()> {
    let inicio = Instant::now();
    let ppp = o.ppp()?;
    let mut mapa = Mapa::novo(imagem, conta, ficheiro.conjunto.clone(), objetos, ppp)?;
    mapa.aprender_cores();
    let ciclo = Ciclo::default().com(o.opcional("ciclo").unwrap_or(""))?;
    let mostrar = |mapa: &Mapa, passo: &str| {
        let m = medir(mapa, &mapa.desenhar());
        println!("{passo:8} erro {:.3} % (falta {:.3}, sobra {:.3}, sem folga {:.3}), {} objetos, {:.1} s", m.erro,
            m.so_na_imagem, m.so_no_desenho, m.sem_folga, mapa.pecas.iter().flatten().count(), inicio.elapsed().as_secs_f64());
    };
    mostrar(&mapa, "início");
    let mut passos: Vec<char> = o.opcional("passos").unwrap_or(passos).chars().rev().collect();
    while let Some(passo) = passos.pop() {
        passos.extend(dar(passo, &mut mapa, &mut ficheiro, &ciclo, &|linha| println!("         {linha}"))?.chars().rev());
        if matches!(passo, 'a' | 'A') {
            continue;
        }
        mostrar(&mapa, &passo.to_string());
    }
    if let Some(saida) = o.opcional("saida") {
        ficheiro.gravar(saida, &mapa.objetos(), ppp)?;
    }
    let desenho = mapa.desenhar();
    if let Some(n) = o.opcional("relatorio").and_then(|n| n.parse().ok()) {
        for (codigo, erro, objetos) in por_simbolo(&mapa, &desenho).into_iter().take(n) {
            println!("{codigo:8} {erro:.3} %  {objetos} objetos");
        }
    }
    if let Some(saida) = o.opcional("zonas") {
        let zonas: Vec<String> = mapa.zonas_problematicas(&ciclo).iter().map(|(pixeis, j)| {
            format!(r#"  {{"x": {}, "y": {}, "largura": {}, "altura": {}, "pixeis": {pixeis}}}"#, j.x0, j.y0, j.largura(), j.altura())
        }).collect();
        println!("{} zonas a ver", zonas.len());
        std::fs::write(saida, format!("[\n{}\n]\n", zonas.join(",\n"))).map_err(|e| format!("{saida}: {e}"))?;
    }
    if let Some(saida) = o.opcional("comparacao") {
        comparacao(&mapa, &desenho).gravar(saida)?;
    }
    if let Some(saida) = o.opcional("desenho") {
        desenho.gravar(saida)?;
    }
    Ok(())
}

/// Reconhece os símbolos da imagem. Com `ajuste`, segue logo para o acerto.
fn reconhecer(o: &Opcoes, ajuste: bool) -> Resultado<()> {
    let inicio = Instant::now();
    let ppp = o.ppp()?;
    let mut ficheiro = match o.opcional("simbolos") {
        Some(caminho) => Ficheiro::abrir(caminho)?,
        None => Ficheiro::ler(mapcomposer_issprom::SIMBOLOS).map_err(|e| format!("Conjunto de símbolos do conversor: {e}"))?,
    };
    mapcomposer_issprom::simbolos::preparar(&mut ficheiro)?;
    let imagem = Imagem::abrir(o.obrigatoria("imagem")?)?;
    let achado = mapcomposer_issprom::reconhecer::reconhecer(&imagem, ppp, &mut ficheiro)?;
    let objetos = achado.objetos;
    let saida = o.obrigatoria("saida")?;
    if let Some(saida) = o.opcional("tramas") {
        let t = &achado.tramas;
        Imagem { largura: t.largura, altura: t.altura, rgb: t.v.iter().map(|&t| [if t { 255 } else { 0 }; 3]).collect() }.gravar(saida)?;
    }
    if objetos.is_empty() {
        return Err("Não se reconheceu nenhum símbolo. Confirme a imagem e a resolução (--ppp).".into());
    }
    println!("{} objetos, {:.1} s", objetos.len(), inicio.elapsed().as_secs_f64());
    if ajuste {
        let conta = achado.tramas.v.iter().map(|t| !t).collect();
        ajustar(o, ficheiro, imagem, Some(conta), &objetos, PASSOS)
    } else {
        ficheiro.gravar(saida, &objetos, ppp)
    }
}

/// Passa um mapa OMAP para o formato OCAD.
fn exportar(o: &Opcoes) -> Resultado<()> {
    mapcomposer_comum::ocd::gravar(Ficheiro::abrir(o.obrigatoria("mapa")?)?.raiz(), o.obrigatoria("saida")?)
}

fn converter_pasta(o: &Opcoes) -> Resultado<()> {
    pasta::converter(&pasta::Pedido {
        pasta: Path::new(o.obrigatoria("pasta")?), saida: o.opcional("saida").map(Path::new), modo: o.opcional("modo").unwrap_or("final"),
        ppp: o.opcional("ppp").map(|_| o.ppp()).transpose()?, simbolos: o.opcional("simbolos"), repetir: o.opcional("repetir") == Some("sim"),
    })
}

fn main() -> ExitCode {
    let mut argumentos = std::env::args().skip(1);
    let resultado = match argumentos.next().as_deref() {
        Some("acertar") => Opcoes::ler("acertar", argumentos).and_then(|o| acertar(&o)),
        Some("reconhecer") => Opcoes::ler("reconhecer", argumentos).and_then(|o| reconhecer(&o, false)),
        Some("converter") => Opcoes::ler("converter", argumentos).and_then(converter),
        Some("pasta") => Opcoes::ler("pasta", argumentos).and_then(|o| converter_pasta(&o)),
        Some("exportar") => Opcoes::ler("exportar", argumentos).and_then(|o| exportar(&o)),
        // No Windows, aberto com dois cliques ou com uma pasta largada em cima do programa.
        None if cfg!(windows) => pasta::perguntar(None),
        Some(caminho) if Path::new(caminho).exists() => pasta::perguntar(Some(caminho)),
        Some("ajuda" | "--help" | "-h") | None => {
            println!("{AJUDA}");
            Ok(())
        }
        Some(outro) => Err(format!("Comando desconhecido: {outro}\n\n{AJUDA}")),
    };
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ler(comando: &str, texto: &str) -> Resultado<Opcoes> {
        Opcoes::ler(comando, texto.split_whitespace().map(String::from))
    }

    fn erro(comando: &str, texto: &str) -> String {
        ler(comando, texto).err().unwrap_or_default()
    }

    #[test]
    fn uma_opcao_mal_escrita_nao_passa() {
        assert!(erro("converter", "--sadia x.ocd").contains("--sadia"));
        assert!(erro("exportar", "--ppp 300").contains("--ppp"));
        assert!(ler("converter", "--imagem a.png --ppp 300 --saida x.ocd").is_ok());
    }

    #[test]
    fn a_resolucao_tem_de_fazer_sentido() {
        for ppp in ["0", "-5", "nan", "inf", "abc", "49", "5001"] {
            assert!(erro("converter", &format!("--ppp {ppp}")).contains("--ppp"), "{ppp}");
        }
        assert_eq!(ler("converter", "--ppp 495,3").unwrap().ppp().unwrap(), 495.3);
    }

    #[test]
    fn a_saida_confere_se_antes_de_converter() {
        assert!(erro("converter", "--saida /pasta/que/nao/existe/x.ocd").contains("/pasta/que/nao/existe"));
        assert!(erro("converter", "--saida x.pdf").contains(".ocd"));
        assert!(erro("exportar", "--saida x.omap").contains(".ocd"));
        assert!(ler("converter", "--saida X.OCD").is_ok());
    }

    #[test]
    fn um_original_nunca_e_substituido() {
        let c = std::env::temp_dir().join(format!("mapcomposer-original-{}.png", std::process::id()));
        std::fs::write(&c, "x").unwrap();
        let mesmo = c.parent().unwrap().join(".").join(c.file_name().unwrap());
        let e = erro("converter", &format!("--imagem {} --comparacao {}", c.display(), mesmo.display()));
        std::fs::remove_file(&c).unwrap();
        assert!(e.contains("--comparacao"), "{e}");
    }
}
