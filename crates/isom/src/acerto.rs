//! Acerto fino do mapa reconhecido, com as ferramentas comuns às duas normas.

use crate::curvas::{Anel, No};
use crate::imagem::{Imagem, Mascara};
use crate::omap::{Forma, Objeto};
use mapcomposer_comum::conferir::Norma;
use mapcomposer_comum::mapa::{self, Mapa, Peca};
use mapcomposer_comum::medida::medir;
use mapcomposer_comum::omap::{Ficheiro, Tipo};
use mapcomposer_comum::{geometria::Vertice, omap};

/// O que a conferência sabe da ISOM: símbolos parecidos e com que se desenha o que falta.
fn norma() -> Norma {
    Norma {
        familias: vec![vec!["101", "102", "103"], vec!["304", "305", "306"], vec!["109", "110"]],
        trocos: vec![],
        lisos: vec!["101", "102", "103", "304", "305", "306", "601.3"],
        areas: vec!["410", "408", "406", "401", "403"],
        linhas: vec!["101", "103", "102"],
        pontos: vec!["109"],
    }
}

/// Tramas, muros e vedações têm a posição marcada à partida.
fn fixo(p: &Peca) -> bool {
    matches!(&*p.codigo, "407" | "409" | "310" | "709" | "515" | "518")
}

fn ler(o: omap::Objeto) -> Objeto {
    let anel = |a: &Vec<Vertice>| -> Anel { a.iter().map(|v| No { p: v.p(), m: v.marca }).collect() };
    let forma = match o.tipo {
        Tipo::Ponto => Forma::Ponto(o.aneis[0][0].p(), o.angulo),
        Tipo::Linha => Forma::Linha(anel(&o.aneis[0])),
        Tipo::Area => Forma::Area(o.aneis.iter().map(anel).collect()),
    };
    Objeto { codigo: o.codigo, forma }
}

/// Ajusta à imagem os objetos do ficheiro. Em `passos`, d descobre como a imagem foi feita, r é
/// acerto fino, c é conferência e p é polimento.
pub fn acertar(ficheiro: &str, imagem: &Imagem, tramas: &Mascara, ppp: f64, passos: &str) -> Result<Vec<Objeto>, String> {
    let f = Ficheiro::abrir(ficheiro)?;
    let i = mapa::Imagem { largura: imagem.w, altura: imagem.h, rgb: imagem.v.clone() };
    let conta = tramas.v.iter().map(|t| !t).collect();
    let mut m = Mapa::novo(i, Some(conta), f.conjunto.clone(), &f.objetos(ppp), ppp)?;
    m.aprender_cores();
    for p in passos.chars() {
        match p {
            'r' => {
                m.refinar(1, None, &fixo);
            }
            'c' => {
                let (contas, mexidos) = m.conferir(&norma(), &fixo);
                eprintln!("conferência: {contas:?}");
                m.refinar(1, Some(mexidos), &fixo);
            }
            'p' => {
                m.polir(1, None, &fixo);
            }
            'd' => {
                for (fino, inteiros, nitidez, exatos) in m.reconhecer_desenho() {
                    eprintln!("  {fino} por {fino}, traços inteiros: {inteiros}, avivamento {:.3} {:.3}, {exatos:.1} % exatas", nitidez.lados, nitidez.cantos);
                }
                m.aprender_cores();
            }
            _ => return Err(format!("Passo desconhecido: {p}")),
        }
        eprintln!("{p}: {:.3}% sem tramas", medir(&m, &m.desenhar()).erro);
    }
    Ok(m.objetos().into_iter().map(ler).collect())
}
