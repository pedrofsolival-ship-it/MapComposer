//! Os passos que levam os objetos reconhecidos até ao mapa acabado.

use std::collections::BTreeMap;

use mapcomposer_comum::mapa::{Imagem, Mapa};
use mapcomposer_comum::medida::medir;
use mapcomposer_comum::omap::{Ficheiro, Objeto, Resultado};
use mapcomposer_comum::progresso;
use mapcomposer_comum::reler::Ciclo;

use crate::simbolos::{outra_forma, preparar};
use crate::{escolher_brancos, fixo, norma, reconhecer};

/// Os passos de uma conversão completa.
pub const PASSOS: &str = "rrdtrscrca";
/// Os mesmos, com o remate rápido.
pub const PASSOS_RAPIDOS: &str = "rrdtrscrcA";
/// O remate, o passo a: vértice a vértice se a imagem se deixa refazer tal e qual, por aproximação se não.
const EXATO: &str = "usqfzGzu";
const APROXIMADO: &str = "urpepfzru";
/// Os mesmos, no passo A, sem o que mais demora para o pouco que melhora: a última procura e os polimentos.
const EXATO_RAPIDO: &str = "usqfzu";
const APROXIMADO_RAPIDO: &str = "urefu";
/// Quanto demora o reconhecimento, em segundos: medido, como os passos, numa zona muito cheia de 700 x 700 píxeis.
const RECONHECER: f64 = 1.5;

/// Quanto demora cada passo, em segundos.
fn tempo(passo: char) -> f64 {
    match passo {
        'a' => EXATO.chars().map(tempo).sum(),
        'A' => EXATO_RAPIDO.chars().map(tempo).sum(),
        'q' => 47.0,
        'G' => 40.0,
        'z' => 13.0,
        'e' => 12.0,
        'p' => 8.0,
        'c' => 4.5,
        'f' => 1.1,
        'r' => 1.0,
        'd' | 's' | 't' => 0.4,
        _ => 0.2,
    }
}

/// Curvas de nível, água e vegetação: o que na natureza não faz bicos. Os números são os mesmos nas duas normas.
fn natural(codigo: &str) -> bool {
    ["101", "102", "103", "30", "40", "41"].iter().any(|c| codigo.starts_with(c))
}

/// Dá um passo. `dizer` recebe o que há a contar sobre ele. Devolve os passos que ele pede a seguir.
pub fn dar(passo: char, mapa: &mut Mapa, ficheiro: &mut Ficheiro, ciclo: &Ciclo, dizer: &dyn Fn(String)) -> Resultado<&'static str> {
    match passo {
        'a' | 'A' => {
            mapa.por_nos_nos(true);
            return Ok(match (mapa.nos_nos(), passo == 'A') {
                (true, false) => EXATO,
                (false, false) => APROXIMADO,
                (true, true) => EXATO_RAPIDO,
                (false, true) => APROXIMADO_RAPIDO,
            });
        }
        'z' => {
            let ler = reconhecer::leitor(&mapa.imagem, mapa.mm * 25.4, ficheiro);
            let (contas, novos) = mapa.reler(&ler, ciclo, &fixo);
            dizer(format!("{} zonas relidas, {} melhoradas, {:.0} píxeis", contas.zonas, contas.melhoradas, contas.ganho));
            if !mapa.nos_nos() {
                mapa.refinar(1, Some(novos), &fixo);
            }
        }
        'f' => {
            let mexidos = mapa.completar(&norma(), ciclo);
            let mut conta: BTreeMap<&str, usize> = BTreeMap::new();
            mexidos.iter().filter_map(|&i| mapa.pecas[i].as_ref()).for_each(|p| *conta.entry(&*p.codigo).or_default() += 1);
            dizer(format!("{} objetos acrescentados ou abertos: {}", mexidos.len(), conta.iter().map(|(c, n)| format!("{c} ({n})")).collect::<Vec<_>>().join(", ")));
        }
        'r' => {
            mapa.refinar(1, None, &fixo);
        }
        's' => {
            for (codigo, ganho) in mapa.escolher_formas(ficheiro, &norma().com_pontos, outra_forma) {
                dizer(format!("{codigo}: a outra forma do símbolo ({ganho:.0})"));
            }
            for c in mapa.calibrar(ficheiro, |codigo| codigo.starts_with("532.")) {
                dizer(format!("{} {}: {} -> {} ({:.0} píxeis)", c.codigo, c.medida, c.antes, c.depois, c.ganho));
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
            dizer(format!("{tirados} vértices retirados, {} objetos mudados", mexidos.len()));
        }
        'c' => {
            let (contas, mexidos) = mapa.conferir(&norma(), &fixo);
            dizer(format!("{} alterados, {} retirados, {} acrescentados", contas.mudados, contas.tirados, contas.novos));
            mapa.refinar(1, Some(mexidos), &fixo);
        }
        // As partes da mesma curva passam a um só objeto.
        'u' => {
            let trocados = mapa.pedras_em_muros(&norma(), &fixo);
            dizer(format!("{} símbolos no lugar de pedras em cima de muros", trocados.len()));
            let antes = mapa.pecas.iter().flatten().count();
            let mexidos = mapa.unir(&norma().lisos);
            dizer(format!("{} linhas unidas a outras, {} objetos mudados", antes - mapa.pecas.iter().flatten().count(), mexidos.len()));
        }
        'e' => {
            let (tirados, mut mexidos) = mapa.endireitar(&fixo);
            dizer(format!("{tirados} vértices retirados em {} objetos", mexidos.len()));
            let (bicos, alisados) = mapa.alisar(&fixo, &natural);
            dizer(format!("{bicos} bicos alisados em {} objetos", alisados.len()));
            mexidos.extend(alisados);
            mapa.refinar(1, Some(mexidos), &fixo);
        }
        't' => {
            let branco = escolher_brancos(mapa, ficheiro);
            let tintas = mapa.descobrir_transparentes();
            let nome = |p: &u8| mapa.conjunto.nomes_das_cores.get(p).cloned().unwrap_or_default();
            dizer(format!("branco das árvores: {}; tintas transparentes: {}", branco.unwrap_or("nenhum"),
                tintas.iter().map(nome).collect::<Vec<_>>().join(", ")));
        }
        '1'..='8' => mapa.amostrar(passo as usize - '0' as usize, passo < '4'),
        'd' => {
            for (fino, inteiros, nitidez, exatos) in mapa.reconhecer_desenho() {
                dizer(format!("{fino} por {fino}{}: {exatos:.1} % das orlas exatas, avivamento {:.3} {:.3}",
                    if inteiros { ", traços inteiros" } else { "" }, nitidez.lados, nitidez.cantos));
            }
            mapa.aprender_cores();
        }
        p => return Err(format!("Passo desconhecido: {p}")),
    }
    Ok("")
}

fn nome(passo: char) -> &'static str {
    match passo {
        'd' => "Ver como a imagem foi desenhada",
        't' => "Acertar as cores",
        's' => "Medir os símbolos",
        'c' => "Conferir os símbolos",
        'u' => "Unir as curvas de nível",
        'e' => "Endireitar as linhas",
        'a' | 'A' => "Rematar",
        'f' => "Acrescentar o que falta",
        'z' => "Reler as zonas problemáticas",
        'q' | 'G' => "Procurar o sítio certo de cada vértice",
        'p' => "Afinar as posições",
        _ => "Aproximar da imagem",
    }
}

/// Converte uma imagem. As medidas próprias dela ficam nos símbolos do ficheiro. Devolve também o erro, em percentagem.
pub fn converter(imagem: Imagem, ppp: f64, ficheiro: &mut Ficheiro, passos: &str, ciclo: &Ciclo) -> Resultado<(Vec<Objeto>, f64)> {
    let total = RECONHECER + passos.chars().map(tempo).sum::<f64>();
    let mut feito = RECONHECER / total;
    progresso::etapa("Reconhecer os símbolos", 0.0, feito);
    preparar(ficheiro)?;
    let achado = reconhecer::reconhecer(&imagem, ppp, ficheiro)?;
    let conta = achado.tramas.v.iter().map(|t| !t).collect();
    let mut mapa = Mapa::novo(imagem, Some(conta), ficheiro.conjunto.clone(), &achado.objetos, ppp)?;
    mapa.aprender_cores();
    // Cada passo com a parte da conversão que ocupa; os do remate repartem a dele.
    let mut faltam: Vec<(char, f64)> = passos.chars().rev().map(|p| (p, tempo(p) / total)).collect();
    while let Some((passo, parte)) = faltam.pop() {
        progresso::etapa(nome(passo), feito, feito + parte);
        let outros = dar(passo, &mut mapa, ficheiro, ciclo, &|_| {})?;
        if outros.is_empty() {
            feito += parte;
        } else {
            let todos: f64 = outros.chars().map(tempo).sum();
            faltam.extend(outros.chars().rev().map(|p| (p, parte * tempo(p) / todos)));
        }
    }
    let erro = medir(&mapa, &mapa.desenhar()).erro;
    Ok((mapa.objetos(), erro))
}
