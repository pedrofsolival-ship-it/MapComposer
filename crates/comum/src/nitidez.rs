//! Modo como o programa de origem fez a imagem: subdivisões do píxel e avivamento dos contornos.
//!
//! Muitos programas avivam a imagem depois de a reduzirem, o que cria junto a cada linha um rebordo
//! mais claro. Não faz parte do mapa: aprende-se, desfaz-se na imagem que serve de alvo e aplica-se
//! ao desenho antes de o comparar com a imagem recebida.

use rayon::prelude::*;

use crate::desenho::FINO;
use crate::mapa::{Imagem, Mapa, Rgb};

/// Quanto cada píxel se afasta dos vizinhos: dos quatro dos lados e dos quatro dos cantos.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Nitidez {
    pub lados: f32,
    pub cantos: f32,
}

/// Diferença entre um valor e o previsto que ainda se atribui a arredondamentos.
const EXATO: f32 = 4.0;
/// Contraste, à volta do píxel, a partir do qual ele diz alguma coisa sobre a nitidez.
const CONTRASTE: f32 = 30.0;

impl Nitidez {
    pub fn nula(&self) -> bool {
        self.lados == 0.0 && self.cantos == 0.0
    }

    fn aplicar(&self, v: &[Rgb], largura: usize) -> Vec<Rgb> {
        let mut saida = vec![[0.0; 3]; v.len()];
        saida.par_chunks_mut(largura).enumerate().for_each(|(y, linha)| {
            for (x, s) in linha.iter_mut().enumerate() {
                let [lados, cantos] = vizinhanca(v, largura, x, y);
                let c = v[y * largura + x];
                for e in 0..3 {
                    s[e] = (c[e] + self.lados * lados[e] + self.cantos * cantos[e]).clamp(0.0, 255.0);
                }
            }
        });
        saida
    }

    /// Aviva um desenho como o programa de origem avivou a imagem.
    pub fn avivar(&self, desenho: Imagem) -> Imagem {
        if self.nula() {
            return desenho;
        }
        let rgb = self.aplicar(&reais(&desenho), desenho.largura).iter().map(|c| c.map(|v| v.round() as u8)).collect();
        Imagem { rgb, ..desenho }
    }

    /// A imagem antes de avivada.
    pub fn desfazer(&self, imagem: &Imagem) -> Vec<Rgb> {
        let mut v = reais(imagem);
        if self.nula() {
            return v;
        }
        // Onde o avivamento passou do preto ou do branco, o valor cortado não puxa pelo resultado.
        for _ in 0..12 {
            let previsto = self.aplicar(&v, imagem.largura);
            v.par_iter_mut().zip(&previsto).zip(&imagem.rgb).for_each(|((v, p), c)| {
                for e in 0..3 {
                    v[e] = (v[e] + c[e] as f32 - p[e]).clamp(0.0, 255.0);
                }
            });
        }
        v
    }
}

fn reais(imagem: &Imagem) -> Vec<Rgb> {
    imagem.rgb.iter().map(|c| c.map(f32::from)).collect()
}

/// Soma das diferenças do píxel para os vizinhos dos lados e dos cantos.
fn vizinhanca(v: &[Rgb], largura: usize, x: usize, y: usize) -> [Rgb; 2] {
    let altura = v.len() / largura;
    let c = v[y * largura + x];
    let mut somas = [[0.0; 3]; 2];
    for dy in -1i32..=1 {
        for dx in -1i32..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let u = (x as i32 + dx).clamp(0, largura as i32 - 1) as usize;
            let w = (y as i32 + dy).clamp(0, altura as i32 - 1) as usize;
            let q = v[w * largura + u];
            let s = &mut somas[usize::from(dx != 0 && dy != 0)];
            for e in 0..3 {
                s[e] += c[e] - q[e];
            }
        }
    }
    somas
}

/// Uma amostra: diferença entre a imagem e o desenho, e as diferenças do desenho para os vizinhos.
type Amostra = [f32; 3];

fn amostras(mapa: &Mapa, desenho: &Imagem) -> Vec<Amostra> {
    let (l, a) = (desenho.largura, desenho.altura);
    let v = reais(desenho);
    (1..a - 1).into_par_iter().flat_map_iter(|y| {
        let v = &v;
        (1..l - 1).filter_map(move |x| {
            let i = y * l + x;
            let certo = (0..9).all(|k| {
                let j = (y + k / 3 - 1) * l + x + k % 3 - 1;
                mapa.conta[j] && (0..3).all(|e| (mapa.imagem.rgb[j][e] as f32 - v[j][e]).abs() <= 64.0)
            });
            if !certo {
                return None;
            }
            let [lados, cantos] = vizinhanca(v, l, x, y);
            let e = (0..3).max_by(|&a, &b| (lados[a].abs() + cantos[a].abs()).total_cmp(&(lados[b].abs() + cantos[b].abs())))?;
            let c = mapa.imagem.rgb[i][e];
            (lados[e].abs() + cantos[e].abs() > CONTRASTE && c > 2 && c < 253).then(|| [c as f32 - v[i][e], lados[e], cantos[e]])
        })
    }).collect()
}

fn resto(n: &Nitidez, a: &Amostra) -> f32 {
    (a[0] - n.lados * a[1] - n.cantos * a[2]).abs()
}

/// Avivamento que melhor explica as amostras, mesmo que muitas delas venham de objetos mal postos.
/// Devolve também a parte das amostras que ficam explicadas, de 0 a 1.
fn aprender(amostras: &[Amostra]) -> (Nitidez, f64) {
    // Uma amostra mal explicada conta sempre o mesmo, por mais longe que esteja.
    let falha = |n: &Nitidez| amostras.par_iter().map(|a| resto(n, a).min(EXATO).powi(2) as f64).sum::<f64>();
    let sem = Nitidez::default();
    let (mut melhor, mut menor) = (1..=16).map(|k| Nitidez { lados: k as f32 * 0.02, cantos: 0.0 })
        .map(|n| (n, falha(&n))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    for _ in 0..12 {
        let mut s = [0.0f64; 5];
        for a in amostras.iter().filter(|a| resto(&melhor, a) <= EXATO) {
            let [d, p, q] = a.map(f64::from);
            for (s, v) in s.iter_mut().zip([p * p, p * q, q * q, p * d, q * d]) {
                *s += v;
            }
        }
        let det = s[0] * s[2] - s[1] * s[1];
        if det <= 1e-6 * s[0] * s[2] {
            break;
        }
        let n = Nitidez { lados: ((s[3] * s[2] - s[4] * s[1]) / det) as f32, cantos: ((s[4] * s[0] - s[3] * s[1]) / det) as f32 };
        let f = falha(&n);
        if f >= menor {
            break;
        }
        (melhor, menor) = (n, f);
    }
    let exatos = |n: &Nitidez| amostras.iter().filter(|a| resto(n, a) <= EXATO).count() as f64 / amostras.len().max(1) as f64;
    // Sem uma vantagem clara, a imagem não foi avivada.
    let (com, simples) = (exatos(&melhor), exatos(&sem));
    if com > 1.15 * simples && melhor.lados > 0.01 { (melhor, com) } else { (sem, simples) }
}

impl Mapa {
    /// Descobre como a imagem foi feita, experimentando várias maneiras de desenhar o mapa.
    ///
    /// Vale a que torna exatos mais píxeis das orlas. Pede um mapa já perto da imagem.
    pub fn reconhecer_desenho(&mut self) -> Vec<(usize, bool, Nitidez, f64)> {
        self.definir_nitidez(Nitidez::default());
        let mut provas = Vec::new();
        for (fino, inteiros) in [(4, false), (8, false), (1, true), (2, false), (2, true), (3, true), (4, true)] {
            self.amostrar(fino, inteiros);
            let amostras = amostras(self, &self.desenhar_simples());
            let (nitidez, exatos) = aprender(&amostras);
            provas.push((fino, inteiros, nitidez, 100.0 * exatos));
        }
        provas.sort_by(|a, b| b.3.total_cmp(&a.3));
        // Sem uma vantagem clara, fica a maneira habitual.
        let menor = provas[0].3 - 3.0;
        let habitual = provas.iter().find(|p| (p.0, p.1) == (FINO, false) && p.3 >= menor);
        let (fino, inteiros, nitidez, _) = *habitual.unwrap_or(&provas[0]);
        self.amostrar(fino, inteiros);
        self.definir_nitidez(nitidez);
        provas
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn quadro() -> Imagem {
        let rgb = (0..40 * 40).map(|i| {
            let (x, y) = (i % 40, i / 40);
            if (x + y / 3) % 11 < 3 { [40, 30, 20] } else if x > 25 { [180, 200, 90] } else { [230, 190, 120] }
        }).collect();
        Imagem { largura: 40, altura: 40, rgb }
    }

    #[test]
    fn desfazer_o_avivamento_devolve_a_imagem() {
        let n = Nitidez { lados: 0.116, cantos: 0.004 };
        let original = quadro();
        let avivada = n.avivar(quadro());
        assert!(avivada.rgb.iter().zip(&original.rgb).any(|(a, b)| a[0].abs_diff(b[0]) > 10));
        let refeita = n.desfazer(&avivada);
        // Só os valores cortados no preto ou no branco ficam por saber ao certo.
        let certos = refeita.iter().zip(&original.rgb).zip(&avivada.rgb).filter(|(_, v)| v.iter().all(|&v| v > 0 && v < 255));
        let (n, longe) = certos.fold((0, 0), |(n, l), ((a, b), _)| (n + 1, l + usize::from((0..3).any(|e| (a[e] - b[e] as f32).abs() > 12.0))));
        assert!(n > 500 && longe * 50 < n, "{longe} de {n}");
    }

    #[test]
    fn aprende_o_avivamento_apesar_de_amostras_erradas() {
        let amostras: Vec<Amostra> = (0..3000).map(|i| {
            let (p, q) = (((i * 37) % 400) as f32 - 200.0, ((i * 91) % 300) as f32 - 150.0);
            [if i % 3 == 0 { ((i * 53) % 120) as f32 - 60.0 } else { 0.116 * p + 0.004 * q }, p, q]
        }).collect();
        let (n, _) = aprender(&amostras);
        assert!((n.lados - 0.116).abs() < 0.002 && (n.cantos - 0.004).abs() < 0.002, "{n:?}");
    }

    #[test]
    fn uma_imagem_por_avivar_fica_como_esta() {
        let amostras: Vec<Amostra> = (0..900).map(|i| [((i * 7) % 5) as f32 - 2.0, ((i * 37) % 400) as f32 - 200.0, 10.0]).collect();
        assert!(aprender(&amostras).0.nula());
    }
}
