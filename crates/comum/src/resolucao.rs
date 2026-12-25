//! Resolução de uma imagem: a que o ficheiro diz ou, se não a disser, a que se calcula pelas linhas de norte.

use rayon::prelude::*;

use crate::mapa::Imagem;

/// Pontos por polegada escritos num PNG ou num JPEG.
pub fn escrita(dados: &[u8]) -> Option<f64> {
    let ppp = if dados.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut i = 8;
        loop {
            let bloco = dados.get(i..)?;
            let tamanho = u32::from_be_bytes(bloco.get(..4)?.try_into().ok()?) as usize;
            match bloco.get(4..8)? {
                b"pHYs" => {
                    let v = bloco.get(8..17)?;
                    break (v[8] == 1).then(|| u32::from_be_bytes(v[..4].try_into().unwrap()) as f64 * 0.0254)?;
                }
                b"IDAT" => return None,
                _ => i += 12 + tamanho,
            }
        }
    } else {
        let j = dados.windows(5).take(1024).position(|w| w == b"JFIF\0")?;
        let v = dados.get(j + 7..j + 10)?;
        let n = u16::from_be_bytes([v[1], v[2]]) as f64;
        match v[0] {
            1 => n,
            2 => n * 2.54,
            _ => return None,
        }
    };
    // Muitos programas escrevem 72 ou 96 sem saberem a resolução.
    (ppp > 100.0 && ppp < 5000.0).then_some((ppp * 10.0).round() / 10.0)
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
    fn as_linhas_de_norte_dao_a_distancia() {
        // Uma moldura fora do ritmo não conta.
        let p = passo(&com_linhas(&[60, 200, 554, 909, 1263])).unwrap();
        assert!((p - 354.3).abs() < 0.5, "{p}");
    }

    #[test]
    fn sem_tres_linhas_nao_se_adivinha() {
        assert_eq!(passo(&com_linhas(&[200, 554])), None);
        assert_eq!(passo(&com_linhas(&[200, 554, 1100])), None);
    }

    #[test]
    fn a_resolucao_escrita_num_png() {
        let png = |ppm: u32| [b"\x89PNG\r\n\x1a\n".as_slice(), &9u32.to_be_bytes(), b"pHYs", &ppm.to_be_bytes(), &ppm.to_be_bytes(), &[1], &[0; 4]].concat();
        assert_eq!(escrita(&png(11811)), Some(300.0));
        // 72 ppp é o que muitos programas escrevem sem saberem.
        assert_eq!(escrita(&png(2835)), None);
    }
}
