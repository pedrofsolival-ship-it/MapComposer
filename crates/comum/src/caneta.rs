//! Os traços como o Windows os desenha.
//!
//! Muitos mapas chegam como imagens exportadas do OCAD: o desenho é feito com o dobro da resolução, sem suavizar as
//! orlas, com as pontas dos traços em pontos inteiros, e só depois reduzido a metade. A largura de cada traço também
//! não é a do símbolo: a pena é um polígono, e a distância entre as duas margens muda por degraus com a direção.
//!
//! As tabelas foram medidas em traços retos de mapas exportados, em que as duas margens se conhecem sem erro.

use crate::geometria::Ponto;

/// Graus, a partir da horizontal, até onde vale cada vetor; o último vale até à vertical.
type Tabela = &'static [(f64, [i32; 2])];

const DOIS: Tabela = &[(17.3, [0, 2]), (52.1, [1, 2]), (63.5, [1, 1]), (77.4, [2, 1]), (90.0, [2, 0])];
/// O mesmo, nos segmentos em que o programa divide as curvas: a pena passa logo de uma forma para a outra.
const DOIS_EM_CURVA: Tabela = &[(17.3, [0, 2]), (64.5, [1, 2]), (90.0, [2, 0])];
const TRES: Tabela = &[(15.7, [0, 3]), (37.8, [1, 3]), (54.2, [2, 2]), (77.8, [3, 1]), (90.0, [3, 0])];
const QUATRO: Tabela = &[
    (7.2, [0, 4]), (21.0, [1, 4]), (29.0, [2, 4]), (38.7, [2, 3]), (51.3, [3, 3]), (64.9, [3, 2]), (71.1, [4, 2]), (85.0, [4, 1]), (90.0, [4, 0]),
];
const CINCO: Tabela = &[
    (7.2, [0, 5]), (21.5, [1, 5]), (27.3, [2, 5]), (30.3, [2, 4]), (47.3, [3, 4]), (60.9, [4, 3]), (65.6, [4, 2]), (70.0, [5, 2]), (85.7, [5, 1]),
    (90.0, [5, 0]),
];
const SETE: Tabela = &[(15.8, [0, 7]), (26.5, [3, 6]), (62.0, [5, 5]), (74.6, [6, 3]), (90.0, [7, 0])];
const NOVE: Tabela = &[
    (3.6, [0, 9]), (8.9, [1, 9]), (11.8, [1, 8]), (18.1, [2, 8]), (24.7, [3, 8]), (32.1, [4, 7]), (38.2, [5, 7]), (43.0, [6, 7]), (49.7, [6, 6]),
    (52.3, [7, 6]), (58.7, [7, 5]), (65.9, [7, 4]), (73.1, [8, 3]), (79.9, [8, 2]), (81.1, [8, 1]), (87.8, [9, 1]), (90.0, [9, 0]),
];

/// O vetor que vai de uma margem do traço à outra, em pontos da grelha do desenho.
///
/// `largura` é a da pena, na mesma unidade, e `u` a direção do traço. O vetor fica à esquerda de quem segue o traço
/// com o y para cima, ou seja, tem o sentido de (-u.y, u.x). `curva`: se é um segmento de uma curva.
pub fn vetor(largura: i32, u: Ponto, curva: bool) -> [i32; 2] {
    let (dx, dy) = (u[0].abs(), u[1].abs());
    let graus = dy.atan2(dx).to_degrees();
    let tabela = match largura {
        2 if curva => Some(DOIS_EM_CURVA),
        2 => Some(DOIS),
        3 => Some(TRES),
        4 => Some(QUATRO),
        5 => Some(CINCO),
        7 => Some(SETE),
        9 => Some(NOVE),
        _ => None,
    };
    let [x, y] = match tabela {
        Some(t) => t.iter().find(|(ate, _)| graus <= *ate).unwrap_or(&t[t.len() - 1]).1,
        None if largura <= 1 => if dx >= dy { [0, 1] } else { [1, 0] },
        None => {
            // Nas outras larguras, a pena que melhor explica as medidas é um pouco mais estreita.
            let w = largura as f64 - if largura > 7 { 0.4 } else { 0.0 };
            let n = dx.hypot(dy).max(1e-9);
            [(w * dy / n).round() as i32, (w * dx / n).round() as i32]
        }
    };
    [if u[1] > 0.0 { -x } else { x }, if u[0] < 0.0 { -y } else { y }]
}

/// Contorno da pena, para as pontas e as uniões redondas: os vetores de todas as direções, a dobrar.
pub fn roda(largura: i32) -> Vec<[i32; 2]> {
    let mut saida: Vec<[i32; 2]> = Vec::new();
    for g in 0..360 {
        let (s, c) = (g as f64 + 0.5).to_radians().sin_cos();
        let v = vetor(largura, [c, s], false);
        if saida.last() != Some(&v) && saida.first() != Some(&v) {
            saida.push(v);
        }
    }
    saida
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_vetor_fica_perpendicular_ao_traco() {
        for largura in [2, 3, 5, 7, 9, 12, 17] {
            for g in 0..360 {
                let (s, c) = (g as f64 + 0.3).to_radians().sin_cos();
                let v = vetor(largura, [c, s], false).map(f64::from);
                let espessura = -s * v[0] + c * v[1];
                assert!((espessura - largura as f64).abs() < 1.1, "{largura} {g}: {espessura}");
            }
        }
    }

    #[test]
    fn um_muro_comprido_medido_na_imagem() {
        // Traço de 0,7 mm a 600 ppp, com 305 píxeis da imagem recebida: a margem de baixo está 13 e 10 pontos ao lado.
        assert_eq!(vetor(17, [373.0, -483.0], false), [13, 10]);
        assert_eq!(vetor(9, [-234.0, 164.0], false), [-5, -7]);
    }
}
