//! Calcula a resolução de uma imagem que não a diz, pela distância entre as linhas de norte.

use mapcomposer_comum::mapa::Imagem;
use rayon::prelude::*;

use crate::conversao::Norma;

/// Milímetros entre duas linhas de norte no papel (símbolo 601): 300 m no terreno na ISOM, 30 mm na ISSprOM.
pub fn entre_linhas(norma: Norma, escala: u32) -> f64 {
    match norma {
        Norma::Floresta => 300_000.0 / escala as f64,
        Norma::Sprint => 30.0,
    }
}

pub fn pontos_por_polegada(passo: f64, norma: Norma, escala: u32) -> f64 {
    (passo / entre_linhas(norma, escala) * 25.4 * 10.0).round() / 10.0
}

/// Distância, em píxeis, entre as linhas de norte. Só se procuram linhas ao alto, pelo menos três e à mesma distância.
pub fn passo(i: &Imagem) -> Option<f64> {
    let (w, h) = (i.largura, i.altura);
    let r = (w.max(h) / 600).max(4);
    if w < 40 * r || h < 40 * r {
        return None;
    }
    let claro = |x: usize, y: usize| *i.rgb[y * w + x].iter().min().unwrap() as i32;
    // Escuro no meio e claro dos dois lados.
    let traco = |x: usize, y: usize| {
        let c = claro(x, y);
        c < 150 && claro(x - r, y).min(claro(x + r, y)) > c + 70
    };
    let conta: Vec<u32> = (0..w).into_par_iter().map(|x| {
        if x < r || x + r >= w {
            return 0;
        }
        (4 * r..h - 4 * r).filter(|&y| (0..=4).all(|k| traco(x, y + 2 * r * k - 4 * r))).count() as u32
    }).collect();
    // Cada linha fica na coluna do meio das que a veem.
    let minimo = (h / 40) as u32;
    let mut linhas: Vec<(f64, f64)> = vec![];
    let mut x = 0;
    while x < w {
        let fim = (x..w).find(|&x| conta[x] < minimo).unwrap_or(w);
        if fim > x {
            let soma: f64 = conta[x..fim].iter().map(|&n| n as f64).sum();
            let meio = (x..fim).map(|x| x as f64 * conta[x] as f64).sum::<f64>() / soma;
            linhas.push((meio, *conta[x..fim].iter().max().unwrap() as f64));
        }
        x = fim + 1;
    }
    let mut melhor = (0.0, None);
    for a in 0..linhas.len() {
        for b in a + 1..linhas.len() {
            let d = linhas[b].0 - linhas[a].0;
            if d < w as f64 / 30.0 {
                continue;
            }
            let (mut valor, mut ultima, mut n) = (linhas[a].1 + linhas[b].1, linhas[b].0, 1.0);
            // A distância acerta-se com cada linha que se junta.
            while let Some(l) = linhas.iter().find(|l| (l.0 - linhas[a].0 - (ultima - linhas[a].0) / n * (n + 1.0)).abs() < 1.5 + 0.002 * d) {
                (valor, ultima, n) = (valor + l.1, l.0, n + 1.0);
            }
            if n >= 2.0 && valor > melhor.0 {
                melhor = (valor, Some((ultima - linhas[a].0) / n));
            }
        }
    }
    melhor.1
}

#[cfg(test)]
mod testes {
    use super::*;

    fn com_linhas(x: &[usize]) -> Imagem {
        let mut i = Imagem { largura: 1500, altura: 1000, rgb: vec![[255; 3]; 1_500_000] };
        for y in 100..900 {
            for x in x {
                // Interrompidas, como sobre as outras linhas do mapa.
                if y % 100 > 15 {
                    i.rgb[y * 1500 + x..][..3].fill([0, 160, 210]);
                }
            }
        }
        i
    }

    #[test]
    fn as_linhas_de_norte_dao_a_resolucao() {
        // Uma moldura fora do ritmo não conta.
        let p = passo(&com_linhas(&[60, 200, 554, 909, 1263])).unwrap();
        assert!((p - 354.3).abs() < 0.5, "{p}");
        assert!((pontos_por_polegada(p, Norma::Floresta, 10000) - 300.0).abs() < 0.5);
        assert!((pontos_por_polegada(p, Norma::Sprint, 4000) - 300.0).abs() < 0.5);
        assert!((pontos_por_polegada(p, Norma::Floresta, 15000) - 450.0).abs() < 0.7);
    }

    #[test]
    fn sem_tres_linhas_nao_se_adivinha() {
        assert_eq!(passo(&com_linhas(&[200, 554])), None);
        assert_eq!(passo(&com_linhas(&[200, 554, 1100])), None);
    }

    #[test]
    #[ignore = "precisa de imagens: IMAGENS=a.png:b.png"]
    fn imagens_a_serio() {
        for f in std::env::var("IMAGENS").unwrap().split(':') {
            let t = std::time::Instant::now();
            let (i, ppp) = crate::abrir::ler_imagem(f.as_ref()).unwrap();
            let lida = t.elapsed();
            let p = passo(&i);
            println!("{f}: {ppp:?} passo {p:?} em {:?}; {:?}", t.elapsed() - lida, p.map(|p| [(Norma::Sprint, 4000), (Norma::Floresta, 7500), (Norma::Floresta, 10000)].map(|(n, e)| pontos_por_polegada(p, n, e))));
        }
    }
}
