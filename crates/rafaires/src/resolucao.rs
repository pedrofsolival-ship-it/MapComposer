//! Calcula a resolução de uma imagem que não a diz, pela distância entre as linhas de norte.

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

#[cfg(test)]
mod testes {
    use mapcomposer_comum::mapa::Imagem;
    use mapcomposer_comum::resolucao::passo;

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
