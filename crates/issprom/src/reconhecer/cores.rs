//! Que cor do mapa é cada píxel da imagem.

use std::collections::HashMap;

use mapcomposer_comum::manchas::{Grelha, Mascara};
use mapcomposer_comum::mapa::{Imagem, Rgb};
use rayon::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Cor {
    Branco,
    Preto,
    Castanho,
    Azul,
    Verde,
    RoxoEscuro,
    Edificio,
    Cobertura,
    Rocha,
    TerrenoAberto,
    TerrenoIrregular,
    /// Entre os dois anteriores: há mapas que o usam ao lado deles.
    TerrenoClaro,
    Interdita,
    Pavimento,
    Transito,
    Agua,
    AguaPouca,
    Verde60,
    Verde30,
    VerdeEscuro,
    Roxo,
    // Áreas com pontos, que têm a cor de outra (ver tramas.rs).
    AbertoComArvores,
    IrregularComArvores,
    AbertoComArbustos,
    IrregularComArbustos,
    PavimentoComArvores,
    PavimentoComPontos,
    Areia,
}

use Cor::*;

/// Cores medidas em exportações do OCAD com os símbolos da ISSprOM. As primeiras são as dos traços.
const REFERENCIA: [(Cor, [u8; 3]); 21] = [
    (Preto, [0, 0, 0]), (Castanho, [207, 116, 24]), (Azul, [0, 174, 239]), (Verde, [32, 180, 87]), (RoxoEscuro, [171, 74, 156]),
    (Branco, [255, 255, 255]), (Edificio, [147, 149, 152]), (Cobertura, [209, 211, 212]), (Rocha, [178, 180, 182]),
    (TerrenoAberto, [254, 191, 80]), (TerrenoIrregular, [255, 219, 163]), (Interdita, [171, 166, 55]),
    (Pavimento, [242, 205, 171]), (Transito, [231, 176, 125]), (Agua, [0, 192, 243]), (AguaPouca, [185, 223, 242]),
    (Verde60, [142, 205, 147]), (Verde30, [194, 228, 200]), (VerdeEscuro, [0, 121, 78]), (Roxo, [203, 156, 199]), (TerrenoClaro, [254, 204, 122]),
];
/// As mesmas cores em exportações do OpenOrienteering Mapper sem perfil de cor, que passa as tintas a RGB só por contas.
const REFERENCIA_MAPPER: [(Cor, [u8; 3]); 21] = [
    (Preto, [0, 0, 0]), (Castanho, [209, 92, 0]), (Azul, [0, 255, 255]), (Verde, [61, 255, 23]), (RoxoEscuro, [167, 36, 255]),
    (Branco, [255, 255, 255]), (Edificio, [127, 127, 127]), (Cobertura, [204, 204, 204]), (Rocha, [178, 178, 178]),
    (TerrenoAberto, [255, 187, 54]), (TerrenoIrregular, [254, 219, 153]), (Interdita, [157, 186, 0]),
    (Pavimento, [242, 201, 171]), (Transito, [233, 167, 117]), (Agua, [0, 192, 243]), (AguaPouca, [177, 255, 255]),
    (Verde60, [138, 255, 116]), (Verde30, [194, 255, 186]), (VerdeEscuro, [0, 179, 36]), (Roxo, [210, 145, 255]), (TerrenoClaro, [255, 203, 104]),
];
const TRACOS: usize = 5;

impl Cor {
    /// Só aparece em traços e em símbolos pontuais (o verde e o azul também podem encher áreas).
    pub fn de_traco(self) -> bool {
        matches!(self, Preto | Castanho | Azul | Verde | RoxoEscuro)
    }

    /// A cor de uma área com pontos, sem eles.
    pub fn sem_pontos(self) -> Cor {
        match self {
            AbertoComArvores | AbertoComArbustos => TerrenoAberto,
            IrregularComArvores | IrregularComArbustos | Areia => TerrenoIrregular,
            PavimentoComArvores | PavimentoComPontos => Pavimento,
            c => c,
        }
    }
}

/// As cores do mapa com o valor que têm nesta imagem.
#[derive(Clone, Debug)]
pub struct Paleta {
    /// As cores de referência que mais se parecem com as da imagem.
    referencia: &'static [(Cor, [u8; 3]); 21],
    pub cores: Vec<(Cor, Rgb)>,
    /// Cores lisas da imagem sem par, e quantos píxeis têm.
    pub sem_par: Vec<([u8; 3], usize)>,
}

fn distancia(a: Rgb, b: Rgb) -> f32 {
    (0..3).map(|e| (a[e] - b[e]).abs()).fold(0.0, f32::max)
}

fn euclides(a: Rgb, b: Rgb) -> f32 {
    (0..3).map(|e| (a[e] - b[e]).powi(2)).sum::<f32>().sqrt()
}

/// Os píxeis no meio de zonas de uma só cor.
fn lisos(imagem: &Imagem) -> Mascara {
    let (l, a) = (imagem.largura, imagem.altura);
    let v = (0..l * a).into_par_iter().map(|k| {
        let (x, y) = (k % l, k / l);
        if x == 0 || y == 0 || x + 1 == l || y + 1 == a {
            return false;
        }
        let c = imagem.rgb[k];
        [k - l - 1, k - l, k - l + 1, k - 1, k + 1, k + l - 1, k + l, k + l + 1].iter()
            .all(|&q| (0..3).all(|e| imagem.rgb[q][e].abs_diff(c[e]) <= 2))
    }).collect();
    Grelha { largura: l, altura: a, v }
}

/// O valor de uma cor que só aparece em faixas com dois ou três píxeis de largura.
fn estreita(imagem: &Imagem, referencia: &[(Cor, [u8; 3])], cor: Cor) -> Option<Rgb> {
    let r = referencia.iter().find(|r| r.0 == cor)?.1.map(f32::from);
    let l = imagem.largura;
    let mut contagem: HashMap<[u8; 3], usize> = HashMap::new();
    for k in 0..imagem.rgb.len().saturating_sub(l + 1) {
        let c = imagem.rgb[k];
        if euclides(c.map(f32::from), r) < 25.0 && [k + 1, k + l, k + l + 1].iter().all(|&q| (0..3).all(|e| imagem.rgb[q][e].abs_diff(c[e]) <= 1)) {
            *contagem.entry(c).or_default() += 1;
        }
    }
    contagem.into_iter().filter(|c| c.1 >= 20).max_by_key(|&(c, n)| (n, c)).map(|c| c.0.map(f32::from))
}

impl Paleta {
    pub fn aprender(imagem: &Imagem) -> Self {
        let lisos = lisos(imagem);
        let contagem = imagem.rgb.par_iter().zip(&lisos.v).filter(|(_, liso)| **liso).fold(HashMap::<[u8; 3], usize>::new, |mut m, (c, _)| {
            *m.entry(*c).or_default() += 1;
            m
        }).reduce(HashMap::new, |mut a, b| {
            b.into_iter().for_each(|(c, n)| *a.entry(c).or_default() += n);
            a
        });
        let mut ordem: Vec<([u8; 3], usize)> = contagem.into_iter().filter(|c| c.1 >= 12).collect();
        ordem.sort_by_key(|&(c, n)| (std::cmp::Reverse(n), c));
        let mut achadas: Vec<([u8; 3], usize)> = Vec::new();
        for (c, n) in ordem {
            match achadas.iter_mut().find(|(d, _)| distancia(c.map(f32::from), d.map(f32::from)) <= 6.0) {
                Some(d) => d.1 += n,
                None => achadas.push((c, n)),
            }
        }
        achadas.retain(|c| c.1 >= 12);
        // Afastamento médio das cores da imagem às de cada tabela. O preto e o branco são iguais nas duas.
        let longe = |tabela: &[(Cor, [u8; 3])]| achadas.iter().map(|(c, n)| {
            let c = c.map(f32::from);
            tabela.iter().map(|r| euclides(c, r.1.map(f32::from))).fold(60.0, f32::min) as f64 * *n as f64
        }).sum::<f64>();
        // Os amarelos quase não as distinguem: só se troca se a diferença for clara.
        let referencia = if longe(&REFERENCIA_MAPPER) < 0.5 * longe(&REFERENCIA) { &REFERENCIA_MAPPER } else { &REFERENCIA };
        // Cada cor do mapa serve uma só cor da imagem: primeiro os pares mais parecidos.
        // Uma cor com mais píxeis pode estar mais longe da de referência, se ninguém a quiser: outro perfil de cor, ou uma
        // tinta que o mapa usa mais clara. Os traços ficam de fora, porque se medem melhor à parte.
        let mut pares: Vec<(usize, f32, usize, usize)> = (0..achadas.len()).flat_map(|i| (0..referencia.len()).map(move |k| (i, k))).filter_map(|(i, k)| {
            let (n, d) = (achadas[i].1, euclides(achadas[i].0.map(f32::from), referencia[k].1.map(f32::from)));
            let volta = [(12, 20.0, 0), (30, 36.0, 0), (200, 45.0, 0), (1500, 80.0, TRACOS)].iter().position(|&(m, ate, de)| n >= m && d <= ate && k >= de)?;
            Some((volta, d, i, k))
        }).collect();
        pares.iter_mut().filter(|p| p.0 == 0).for_each(|p| p.0 = 1);
        pares.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut cores: Vec<(Cor, Rgb)> = Vec::new();
        let mut usadas = vec![false; achadas.len()];
        for (_, _, i, k) in pares {
            if !usadas[i] && cores.iter().all(|c| c.0 != referencia[k].0) {
                usadas[i] = true;
                cores.push((referencia[k].0, achadas[i].0.map(f32::from)));
            }
        }
        // As sebes desta cor são tão estreitas que podem não ter nenhum píxel cercado de iguais.
        if cores.iter().all(|c| c.0 != VerdeEscuro) {
            cores.extend(estreita(imagem, referencia, VerdeEscuro).map(|c| (VerdeEscuro, c)));
        }
        // O verde médio aparece em canteiros com dois ou três píxeis de largura, onde só o do meio tem a cor inteira.
        if cores.iter().all(|c| c.0 != Verde60) {
            let r = referencia.iter().find(|r| r.0 == Verde60).unwrap().1.map(f32::from);
            let mut contagem: HashMap<[u8; 3], usize> = HashMap::new();
            imagem.rgb.iter().filter(|c| euclides(c.map(f32::from), r) < 20.0).for_each(|c| *contagem.entry(*c).or_default() += 1);
            let mais = contagem.into_iter().filter(|c| c.1 >= 60).max_by_key(|&(c, n)| (n, c));
            cores.extend(mais.map(|(c, _)| (Verde60, c.map(f32::from))));
        }
        // Os traços podem não ter nenhuma zona lisa: a cor é a mais repetida perto da de referência.
        for &(cor, r) in &referencia[..TRACOS] {
            if cores.iter().any(|c| c.0 == cor) {
                continue;
            }
            let mut grupos: HashMap<[u8; 3], usize> = HashMap::new();
            for c in imagem.rgb.iter().filter(|c| distancia(c.map(f32::from), r.map(f32::from)) < 40.0) {
                *grupos.entry(c.map(|v| v / 8)).or_default() += 1;
            }
            let mais = grupos.into_iter().filter(|g| g.1 >= 20).max_by_key(|&(c, n)| (n, c));
            cores.push((cor, mais.map_or(r.map(f32::from), |(c, _)| c.map(|v| v as f32 * 8.0 + 3.5))));
        }
        let sem_par = achadas.iter().zip(&usadas).filter(|(c, u)| !**u && c.1 >= 30).map(|(c, _)| *c).collect();
        Paleta { referencia, cores, sem_par }
    }

    pub fn de(&self, cor: Cor) -> Rgb {
        let cor = cor.sem_pontos();
        self.cores.iter().find(|c| c.0 == cor).map(|c| c.1)
            .unwrap_or_else(|| self.referencia.iter().find(|r| r.0 == cor).unwrap().1.map(f32::from))
    }
}

/// A imagem ampliada um número inteiro de vezes, sem cores que não estejam à volta de cada píxel.
pub fn ampliar(imagem: &Imagem, k: usize) -> Grelha<Rgb> {
    let (l, a) = (imagem.largura, imagem.altura);
    let em = |x: i64, y: i64| imagem.rgb[y.clamp(0, a as i64 - 1) as usize * l + x.clamp(0, l as i64 - 1) as usize].map(f32::from);
    if k == 1 {
        return Grelha { largura: l, altura: a, v: imagem.rgb.iter().map(|c| c.map(f32::from)).collect() };
    }
    // Interpolação cúbica (a = -0,5), igual para todos os píxeis com a mesma posição relativa.
    let pesos: Vec<(i64, [f32; 4])> = (0..k).map(|s| {
        let u = (s as f32 + 0.5) / k as f32 - 0.5;
        let base = u.floor();
        let t = u - base;
        let perto = |x: f32| ((1.5 * x - 2.5) * x) * x + 1.0;
        let longe = |x: f32| (((-0.5 * x + 2.5) * x) - 4.0) * x + 2.0;
        (base as i64, [longe(1.0 + t), perto(t), perto(1.0 - t), longe(2.0 - t)])
    }).collect();
    let v = (0..l * k * a * k).into_par_iter().map(|i| {
        let (x, y) = (i % (l * k), i / (l * k));
        let ((bx, px), (by, py)) = (pesos[x % k], pesos[y % k]);
        let (x, y) = ((x / k) as i64, (y / k) as i64);
        let mut c = [0.0f32; 3];
        let (mut menor, mut maior) = ([f32::MAX; 3], [f32::MIN; 3]);
        for (j, wy) in py.iter().enumerate() {
            for (m, wx) in px.iter().enumerate() {
                let p = em(x + bx - 1 + m as i64, y + by - 1 + j as i64);
                (0..3).for_each(|e| c[e] += p[e] * wx * wy);
                if (1..3).contains(&j) && (1..3).contains(&m) {
                    (0..3).for_each(|e| (menor[e], maior[e]) = (menor[e].min(p[e]), maior[e].max(p[e])));
                }
            }
        }
        [0, 1, 2].map(|e| c[e].clamp(menor[e], maior[e]))
    }).collect();
    Grelha { largura: l * k, altura: a * k, v }
}

/// A cor de cada píxel. As misturas ficam com a tinta do traço, se ela for pelo menos metade, ou com
/// a cor da área ao lado.
pub fn classificar(imagem: &Grelha<Rgb>, paleta: &Paleta) -> Grelha<Cor> {
    const CERTA: f32 = 10.0;
    let certa = imagem.de(|c| {
        paleta.cores.iter().map(|&(cor, p)| (distancia(c, p), cor)).filter(|d| d.0 <= CERTA).min_by(|a, b| a.0.total_cmp(&b.0)).map(|d| d.1)
    });
    // Para cada mistura, as áreas de um lado e do outro: a mais próxima e a que está para lá dela.
    let areas = certa.de(|c| c.is_some_and(|c| !c.de_traco() || matches!(c, Verde | Azul)));
    let (_, origem) = areas.nao().distancias();
    let tintas: Vec<(Cor, Rgb)> = [Preto, Castanho, Azul, Verde, RoxoEscuro, Branco].iter().map(|&c| (c, paleta.de(c))).collect();
    let l = imagem.largura;
    let v = (0..imagem.v.len()).into_par_iter().map(|k| {
        if let Some(c) = certa.v[k] {
            return c;
        }
        let c = imagem.v[k];
        let (x, y) = ((k % l) as i32, (k / l) as i32);
        let o = origem[k] as usize;
        let Some(perto) = certa.v[o] else { return Preto };
        // O lado oposto fica do outro lado deste píxel, à mesma distância ou um pouco mais longe.
        let (dx, dy) = (x - (o % l) as i32, y - (o / l) as i32);
        let oposto = [1.0, 1.5, 2.0, 3.0].iter().find_map(|&f| {
            certa.em(x + (dx as f32 * f).round() as i32, y + (dy as f32 * f).round() as i32).flatten().filter(|c| !c.de_traco())
        });
        let mut melhor = (f32::MAX, perto);
        for fundo in std::iter::once(perto).chain(oposto) {
            let f = paleta.de(fundo);
            for (tinta, t) in tintas.iter().copied().chain(oposto.map(|o| (o, paleta.de(o)))) {
                let v = [0, 1, 2].map(|e| t[e] - f[e]);
                let n: f32 = v.iter().map(|v| v * v).sum();
                if n < 900.0 {
                    continue;
                }
                let parte = ((0..3).map(|e| (c[e] - f[e]) * v[e]).sum::<f32>() / n).clamp(0.0, 1.0);
                let resto = distancia(c, [0, 1, 2].map(|e| f[e] + parte * v[e]));
                if resto < melhor.0 - 1.0 {
                    melhor = (resto, if parte >= 0.5 { tinta } else { fundo });
                }
            }
        }
        melhor.1
    }).collect();
    Grelha { largura: l, altura: imagem.altura, v }
}

/// As cores como imagem, para ver o que se reconheceu.
pub fn pintar(cores: &Grelha<Cor>, paleta: &Paleta) -> Imagem {
    Imagem { largura: cores.largura, altura: cores.altura, rgb: cores.v.iter().map(|&c| paleta.de(c).map(|v| v.round() as u8)).collect() }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_tabela_de_cores_e_a_do_programa_que_fez_a_imagem() {
        for tabela in [&REFERENCIA, &REFERENCIA_MAPPER] {
            // Uma faixa lisa de cada cor, com 20 por 20 píxeis.
            let rgb = (0..20 * tabela.len()).flat_map(|y| std::iter::repeat_n(tabela[y / 20].1, 20)).collect();
            let paleta = Paleta::aprender(&Imagem { largura: 20, altura: 20 * tabela.len(), rgb });
            for (cor, rgb) in tabela {
                assert_eq!(paleta.de(*cor), rgb.map(f32::from), "{cor:?}");
            }
        }
    }
}
