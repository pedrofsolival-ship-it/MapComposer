//! Calcula a resolução de uma imagem que não a diz, pela distância entre as linhas de norte.

use mapcomposer_comum::geometria::Ponto;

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

/// O tamanho de uma parte da imagem, para se ver logo se a resolução ou a escala estão erradas.
pub fn tamanho(lados: Ponto, ppp: f64, escala: u32) -> String {
    let mm = lados.map(|v| v / ppp * 25.4);
    let m = mm.map(|v| v * escala as f64 / 1000.0);
    format!("{:.0} x {:.0} mm no papel, {:.0} x {:.0} m no terreno", mm[0], mm[1], m[0], m[1])
}

#[cfg(test)]
mod testes {
    use mapcomposer_comum::mapa::Imagem;
    use mapcomposer_comum::resolucao::passo;

    use super::*;

    #[test]
    fn o_tamanho_no_papel_e_no_terreno() {
        // A4 a 300 ppp.
        assert_eq!(tamanho([2480.0, 3508.0], 300.0, 4000), "210 x 297 mm no papel, 840 x 1188 m no terreno");
        assert_eq!(tamanho([100.0, 50.0], 254.0, 15000), "10 x 5 mm no papel, 150 x 75 m no terreno");
    }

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
            let mapcomposer_comum::leitura::Lida { imagem: i, ppp, .. } = mapcomposer_comum::leitura::abrir(f.as_ref()).unwrap();
            let lida = t.elapsed();
            let p = passo(&i);
            println!("{f}: {ppp:?} passo {p:?} em {:?}; {:?}", t.elapsed() - lida, p.map(|p| [(Norma::Sprint, 4000), (Norma::Floresta, 7500), (Norma::Floresta, 10000)].map(|(n, e)| pontos_por_polegada(p, n, e))));
        }
    }
}
