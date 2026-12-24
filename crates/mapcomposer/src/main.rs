//! Linha de comandos do conversor.

use std::collections::HashMap;
use std::process::ExitCode;
use std::time::Instant;

use mapcomposer_comum::mapa::{Imagem, Mapa};
use mapcomposer_comum::medida::{comparacao, medir};
use mapcomposer_comum::omap::{Ficheiro, Resultado};

const AJUDA: &str = "Uso: mapcomposer acertar --mapa ENTRADA.omap --imagem IMAGEM.png --ppp N [opções]

Ajusta à imagem um mapa já reconhecido e mede a diferença entre os dois.

  --mapa FICHEIRO        mapa .omap a ajustar
  --imagem FICHEIRO      imagem do mapa, tal como foi recebida
  --ppp N                resolução da imagem, em pontos por polegada
  --ignorar FICHEIRO     imagem em que os píxeis brancos não contam (tramas)
  --passos LETRAS        r: acerto fino (por omissão, rr)
  --saida FICHEIRO       mapa .omap a criar
  --comparacao FICHEIRO  PNG com as diferenças: vermelho, só na imagem; azul, só no mapa
  --desenho FICHEIRO     PNG com o mapa desenhado";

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

    fn opcional(&self, nome: &str) -> Option<&str> {
        self.0.get(nome).map(String::as_str)
    }
}

fn acertar(o: &Opcoes) -> Resultado<()> {
    let inicio = Instant::now();
    let ppp: f64 = o.obrigatoria("ppp")?.parse().map_err(|_| "--ppp tem de ser um número")?;
    let ficheiro = Ficheiro::abrir(o.obrigatoria("mapa")?)?;
    let imagem = Imagem::abrir(o.obrigatoria("imagem")?)?;
    let conta = o.opcional("ignorar").map(Imagem::abrir).transpose()?
        .map(|m| m.rgb.iter().map(|c| c[0] < 128).collect());
    let objetos = ficheiro.objetos(ppp);
    let mut mapa = Mapa::novo(imagem, conta, ficheiro.conjunto.clone(), &objetos, ppp)?;
    mapa.aprender_cores();
    let mostrar = |mapa: &Mapa, passo: &str| {
        let m = medir(mapa, &mapa.desenhar());
        println!("{passo:8} erro {:.3} % (falta {:.3}, sobra {:.3}, sem folga {:.3}), {} objetos, {:.1} s", m.erro,
            m.so_na_imagem, m.so_no_desenho, m.sem_folga, mapa.pecas.iter().flatten().count(), inicio.elapsed().as_secs_f64());
    };
    mostrar(&mapa, "início");
    for passo in o.opcional("passos").unwrap_or("rr").chars() {
        match passo {
            'r' => {
                mapa.refinar(1, None, &|_| false);
            }
            p => return Err(format!("Passo desconhecido: {p}")),
        }
        mostrar(&mapa, &passo.to_string());
    }
    if let Some(saida) = o.opcional("saida") {
        ficheiro.gravar(saida, &mapa.objetos(), ppp)?;
    }
    let desenho = mapa.desenhar();
    if let Some(saida) = o.opcional("comparacao") {
        comparacao(&mapa, &desenho).gravar(saida)?;
    }
    if let Some(saida) = o.opcional("desenho") {
        desenho.gravar(saida)?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let mut argumentos = std::env::args().skip(1);
    let resultado = match argumentos.next().as_deref() {
        Some("acertar") => Opcoes::ler(argumentos).and_then(|o| acertar(&o)),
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
