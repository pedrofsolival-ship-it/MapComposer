//! Linha de comandos do conversor.

mod pasta;

use std::collections::HashMap;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use mapcomposer_comum::reler::Ciclo;
use mapcomposer_comum::desenho::Janela;
use mapcomposer_comum::geometria::Caixa;
use mapcomposer_comum::mapa::{Imagem, Mapa};
use mapcomposer_comum::medida::{comparacao, medir, por_simbolo};
use mapcomposer_comum::omap::{Ficheiro, Objeto, Resultado};
use mapcomposer_issprom::simbolos::outra_forma;
use mapcomposer_issprom::{completar, escolher_brancos, fixo, norma};

const AJUDA: &str = "Uso: mapcomposer COMANDO [opções]

  converter    da imagem ao mapa vetorial, já ajustado (reconhecer e depois acertar)
               --imagem, --ppp, --simbolos, --saida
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
  --ppp N                resolução da imagem, em pontos por polegada
  --simbolos FICHEIRO    conjunto de símbolos ISSprOM do OpenOrienteering Mapper (.omap); por omissão, o que o conversor traz
  --modo MODO            em pasta: rapido (rascunho, cerca de metade do tempo) ou final (por omissão)
  --tramas FICHEIRO      PNG a criar com os pontos e as riscas das tramas a branco
  --mapa FICHEIRO        mapa .omap a ajustar
  --ignorar FICHEIRO     imagem em que os píxeis brancos não contam (tramas)
  --recorte X,Y,L,A      trabalha só nesta parte da imagem, em píxeis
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

/// Os passos do remate, quando a imagem mostra que os traços foram feitos em nós de uma grelha e quando não.
const EXATO: &str = "usqfzGzu";
const APROXIMADO: &str = "urpepfzru";

/// Os mesmos, sem o que mais demora para o pouco que melhora: a última procura e os polimentos.
const EXATO_RAPIDO: &str = "usqfzu";
const APROXIMADO_RAPIDO: &str = "urefu";

/// O conjunto de símbolos que o conversor traz.
const SIMBOLOS: &[u8] = include_bytes!("../../issprom/simbolos/issprom-2019-4000.omap");

struct Opcoes(HashMap<String, String>);

impl Opcoes {
    fn ler(mut lista: impl Iterator<Item = String>) -> Resultado<Self> {
        let mut saida = HashMap::new();
        while let Some(nome) = lista.next() {
            let nome = nome.strip_prefix("--").ok_or_else(|| format!("Argumento inesperado: {nome}"))?.to_string();
            let valor = lista.next().ok_or_else(|| format!("Falta o valor de --{nome}"))?;
            saida.insert(nome, valor);
        }
        Ok(Opcoes(saida))
    }

    fn obrigatoria(&self, nome: &str) -> Resultado<&str> {
        self.opcional(nome).ok_or_else(|| format!("Falta --{nome}"))
    }

    fn ppp(&self) -> Resultado<f64> {
        Ok(self.obrigatoria("ppp")?.parse().map_err(|_| "--ppp tem de ser um número")?)
    }

    fn opcional(&self, nome: &str) -> Option<&str> {
        self.0.get(nome).map(String::as_str)
    }
}

fn acertar(o: &Opcoes) -> Resultado<()> {
    let ppp = o.ppp()?;
    let mut ficheiro = Ficheiro::abrir(o.obrigatoria("mapa")?)?;
    completar(&mut ficheiro)?;
    let mut imagem = Imagem::abrir(o.obrigatoria("imagem")?)?;
    let mut mascara = o.opcional("ignorar").map(Imagem::abrir).transpose()?;
    let mut objetos = ficheiro.objetos(ppp);
    if let Some(texto) = o.opcional("recorte") {
        let n: Vec<i32> = texto.split(',').filter_map(|v| v.parse().ok()).collect();
        let [x, y, l, a] = n[..] else { return Err("--recorte pede X,Y,LARGURA,ALTURA".into()) };
        let j = Janela::de(Janela { x0: x, y0: y, x1: x + l, y1: y + a }.caixa(), imagem.largura, imagem.altura)
            .ok_or("O recorte está fora da imagem.")?;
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

/// Curvas de nível, água e vegetação: o que na natureza não faz bicos. Os números são os mesmos nas duas normas.
fn natural(codigo: &str) -> bool {
    ["101", "102", "103", "30", "40", "41"].iter().any(|c| codigo.starts_with(c))
}

/// Aproxima os objetos da imagem, passo a passo, e grava o que se pediu.
///
/// Sem passos pedidos, `passos` faz-se sempre; o resto depende de se saber, ou não, como a imagem foi desenhada.
fn ajustar(o: &Opcoes, mut ficheiro: Ficheiro, imagem: Imagem, conta: Option<Vec<bool>>, objetos: &[Objeto], passos: &str) -> Resultado<()> {
    let inicio = Instant::now();
    let ppp = o.ppp()?;
    let mut mapa = Mapa::novo(imagem, conta, ficheiro.conjunto.clone(), objetos, ppp)?;
    mapa.aprender_cores();
    let norma = norma();
    let ciclo = Ciclo::default().com(o.opcional("ciclo").unwrap_or(""))?;
    let mostrar = |mapa: &Mapa, passo: &str| {
        let m = medir(mapa, &mapa.desenhar());
        println!("{passo:8} erro {:.3} % (falta {:.3}, sobra {:.3}, sem folga {:.3}), {} objetos, {:.1} s", m.erro,
            m.so_na_imagem, m.so_no_desenho, m.sem_folga, mapa.pecas.iter().flatten().count(), inicio.elapsed().as_secs_f64());
    };
    mostrar(&mapa, "início");
    let mut passos: Vec<char> = o.opcional("passos").unwrap_or(passos).chars().rev().collect();
    while let Some(passo) = passos.pop() {
        match passo {
            // O remate: vértice a vértice se a imagem se deixa refazer tal e qual, por aproximação se não.
            'a' | 'A' => {
                mapa.por_nos_nos(true);
                let remate = match (mapa.nos_nos(), passo == 'A') {
                    (true, false) => EXATO,
                    (false, false) => APROXIMADO,
                    (true, true) => EXATO_RAPIDO,
                    (false, true) => APROXIMADO_RAPIDO,
                };
                passos.extend(remate.chars().rev());
                continue;
            }
            'r' => {
                mapa.refinar(1, None, &fixo);
            }
            's' => {
                for (codigo, ganho) in mapa.escolher_formas(&mut ficheiro, &norma.com_pontos, outra_forma) {
                    println!("         {codigo}: a outra forma do símbolo ({ganho:.0})");
                }
                for c in mapa.calibrar(&mut ficheiro, |codigo| codigo.starts_with("532.")) {
                    println!("         {} {}: {} -> {} ({:.0} píxeis)", c.codigo, c.medida, c.antes, c.depois, c.ganho);
                }
            }
            'p' => {
                mapa.polir(1, None, &fixo);
            }
            'n' | 'N' => mapa.por_nos_nos(passo == 'n'),
            'g' => {
                mapa.assentar(1, None, &fixo);
            }
            'q' | 'G' => {
                let (tirados, mexidos) = mapa.procurar_nos(passo == 'q', &fixo);
                println!("         {tirados} vértices retirados, {} objetos mudados", mexidos.len());
            }
            'z' => {
                let ler = mapcomposer_issprom::reconhecer::leitor(&mapa.imagem, ppp, &ficheiro);
                let (contas, novos) = mapa.reler(&ler, &ciclo, &fixo);
                println!("         {} zonas relidas, {} melhoradas, {:.0} píxeis", contas.zonas, contas.melhoradas, contas.ganho);
                if !mapa.nos_nos() {
                    mapa.refinar(1, Some(novos), &fixo);
                }
            }
            'f' => {
                let mexidos = mapa.completar(&norma, &ciclo);
                let mut conta: std::collections::BTreeMap<&str, usize> = Default::default();
                mexidos.iter().filter_map(|&i| mapa.pecas[i].as_ref()).for_each(|p| *conta.entry(&*p.codigo).or_default() += 1);
                println!("         {} objetos acrescentados ou abertos: {}", mexidos.len(),
                    conta.iter().map(|(c, n)| format!("{c} ({n})")).collect::<Vec<_>>().join(", "));
            }
            'c' => {
                let (contas, mexidos) = mapa.conferir(&norma, &fixo);
                println!("         {} alterados, {} retirados, {} acrescentados", contas.mudados, contas.tirados, contas.novos);
                mapa.refinar(1, Some(mexidos), &fixo);
            }
            // As partes da mesma curva passam a um só objeto, e as bolas dos muros deixam de ser pedras.
            'u' => {
                let trocados = mapa.pedras_em_muros(&norma, &fixo);
                println!("         {} símbolos no lugar de pedras em cima de muros", trocados.len());
                let antes = mapa.pecas.iter().flatten().count();
                let mexidos = mapa.unir(&norma.lisos);
                println!("         {} linhas unidas a outras, {} objetos mudados", antes - mapa.pecas.iter().flatten().count(), mexidos.len());
            }
            'e' => {
                let (tirados, mut mexidos) = mapa.endireitar(&fixo);
                println!("         {tirados} vértices retirados em {} objetos", mexidos.len());
                let (bicos, alisados) = mapa.alisar(&fixo, &natural);
                println!("         {bicos} bicos alisados em {} objetos", alisados.len());
                mexidos.extend(alisados);
                mapa.refinar(1, Some(mexidos), &fixo);
            }
            't' => {
                let branco = escolher_brancos(&mut mapa, &mut ficheiro);
                let tintas = mapa.descobrir_transparentes();
                let nome = |p: &u8| mapa.conjunto.nomes_das_cores.get(p).cloned().unwrap_or_default();
                println!("         branco das árvores: {}; tintas transparentes: {}", branco.unwrap_or("nenhum"),
                    tintas.iter().map(nome).collect::<Vec<_>>().join(", "));
            }
            '1'..='8' => mapa.amostrar(passo as usize - '0' as usize, passo < '4'),
            'd' => {
                for (fino, inteiros, nitidez, exatos) in mapa.reconhecer_desenho() {
                    println!("         {fino} por {fino}{}: {exatos:.1} % das orlas exatas, avivamento {:.3} {:.3}",
                        if inteiros { ", traços inteiros" } else { "" }, nitidez.lados, nitidez.cantos);
                }
                mapa.aprender_cores();
            }
            p => return Err(format!("Passo desconhecido: {p}")),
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
        None => Ficheiro::ler(SIMBOLOS).map_err(|e| format!("Conjunto de símbolos do conversor: {e}"))?,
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
    println!("{} objetos, {:.1} s", objetos.len(), inicio.elapsed().as_secs_f64());
    if ajuste {
        let conta = achado.tramas.v.iter().map(|t| !t).collect();
        ajustar(o, ficheiro, imagem, Some(conta), &objetos, "rrdtrscrca")
    } else {
        ficheiro.gravar(saida, &objetos, ppp)
    }
}

/// O erro com que se reconhece uma imagem com uma resolução; infinito se não se reconhecer nada.
fn erro_com(imagem: &Imagem, ppp: f64) -> f64 {
    let medido = || -> Resultado<f64> {
        let mut ficheiro = Ficheiro::ler(SIMBOLOS)?;
        mapcomposer_issprom::simbolos::preparar(&mut ficheiro)?;
        let achado = mapcomposer_issprom::reconhecer::reconhecer(imagem, ppp, &mut ficheiro)?;
        let conta = achado.tramas.v.iter().map(|t| !t).collect();
        let copia = Imagem { largura: imagem.largura, altura: imagem.altura, rgb: imagem.rgb.clone() };
        let mut mapa = Mapa::novo(copia, Some(conta), ficheiro.conjunto.clone(), &achado.objetos, ppp)?;
        mapa.aprender_cores();
        mapa.refinar(1, None, &fixo);
        Ok(medir(&mapa, &mapa.desenhar()).erro)
    };
    // Com uma resolução absurda, o reconhecimento pode parar a meio.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(medido)).ok().and_then(Result::ok).unwrap_or(f64::INFINITY)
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
        Some("acertar") => Opcoes::ler(argumentos).and_then(|o| acertar(&o)),
        Some("reconhecer") => Opcoes::ler(argumentos).and_then(|o| reconhecer(&o, false)),
        Some("converter") => Opcoes::ler(argumentos).and_then(|o| reconhecer(&o, true)),
        Some("pasta") => Opcoes::ler(argumentos).and_then(|o| converter_pasta(&o)),
        Some("exportar") => Opcoes::ler(argumentos).and_then(|o| exportar(&o)),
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
