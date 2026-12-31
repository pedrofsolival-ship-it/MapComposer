//! Ajustes à imagem recebida que não mexem no ficheiro: pô-la direita e corrigir-lhe as proporções.
//!
//! A imagem ajustada calcula-se sempre a partir da original, por isso os ajustes não se somam nem estragam nada.

use rayon::prelude::*;

use crate::geometria::{Caixa, Ponto};
use crate::mapa::Imagem;

/// Primeiro os quartos de volta, depois a proporção e no fim o ângulo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ajuste {
    /// Quartos de volta no sentido dos ponteiros do relógio, de 0 a 3. São exatos: os píxeis só mudam de lugar.
    pub quartos: u8,
    /// Largura em relação à altura, a multiplicar pela que a imagem tem. Só se acrescentam píxeis, nunca se tiram.
    pub proporcao: f64,
    /// Graus, no sentido dos ponteiros do relógio, além dos quartos de volta.
    pub angulo: f64,
}

impl Default for Ajuste {
    fn default() -> Self {
        Ajuste { quartos: 0, proporcao: 1.0, angulo: 0.0 }
    }
}

/// Roda um ponto à volta da origem, no sentido dos ponteiros do relógio (o y aponta para baixo).
fn rodar(p: Ponto, graus: f64) -> Ponto {
    let (s, c) = graus.to_radians().sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
}

impl Ajuste {
    /// Se os píxeis só mudam de lugar, sem se misturarem uns com os outros.
    pub fn exato(&self) -> bool {
        self.proporcao == 1.0 && self.angulo == 0.0
    }

    /// O mesmo ajuste com o ângulo entre -45 e 45 graus.
    pub fn normal(self) -> Self {
        let k = (self.angulo / 90.0).round();
        let impar = k.rem_euclid(2.0) == 1.0;
        Ajuste {
            quartos: (self.quartos as f64 + k).rem_euclid(4.0) as u8,
            // Num quarto de volta, a largura troca com a altura.
            proporcao: if impar { 1.0 / self.proporcao } else { self.proporcao },
            angulo: self.angulo - 90.0 * k,
        }
    }

    /// Roda a imagem o necessário para a linha entre estes dois pontos, já ajustados, ficar ao alto ou ao baixo.
    pub fn endireitar(self, a: Ponto, b: Ponto) -> Self {
        let g = (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees();
        Ajuste { angulo: self.angulo - (g - (g / 90.0).round() * 90.0), ..self }.normal()
    }

    fn em_quartos(&self, [l, a]: [usize; 2]) -> [usize; 2] {
        if self.quartos % 2 == 1 { [a, l] } else { [l, a] }
    }

    /// Tamanho depois dos quartos de volta e da proporção.
    fn esticado(&self, tamanho: [usize; 2]) -> [f64; 2] {
        let [l, a] = self.em_quartos(tamanho).map(|v| v as f64);
        [(l * self.proporcao.max(1.0)).round(), (a * (1.0 / self.proporcao).max(1.0)).round()]
    }

    /// Tamanho da imagem ajustada, com a original toda à vista.
    pub fn tamanho(&self, original: [usize; 2]) -> [usize; 2] {
        let [l, a] = self.esticado(original);
        if self.angulo == 0.0 {
            return [l as usize, a as usize];
        }
        let (s, c) = self.angulo.to_radians().sin_cos();
        [l * c.abs() + a * s.abs(), l * s.abs() + a * c.abs()].map(|v| v.ceil() as usize)
    }

    /// Onde fica na imagem ajustada um ponto da original, em píxeis contados do canto.
    pub fn para_ajustada(&self, p: Ponto, original: [usize; 2]) -> Ponto {
        let [l, a] = original.map(|v| v as f64);
        let q = match self.quartos % 4 {
            0 => p,
            1 => [a - p[1], p[0]],
            2 => [l - p[0], a - p[1]],
            _ => [p[1], l - p[0]],
        };
        let (de, meio, fim) = (self.em_quartos(original), self.esticado(original), self.tamanho(original));
        let r = rodar([0, 1].map(|e| q[e] * meio[e] / de[e] as f64 - meio[e] / 2.0), self.angulo);
        [0, 1].map(|e| r[e] + fim[e] as f64 / 2.0)
    }

    /// Onde estava na original um ponto da imagem ajustada.
    pub fn para_original(&self, p: Ponto, original: [usize; 2]) -> Ponto {
        let [l, a] = original.map(|v| v as f64);
        let q = self.para_quartos(p, original);
        match self.quartos % 4 {
            0 => q,
            1 => [q[1], a - q[0]],
            2 => [l - q[0], a - q[1]],
            _ => [l - q[1], q[0]],
        }
    }

    /// Leva uma caixa desenhada na imagem com este ajuste para a imagem com outro: o centro acompanha o que lá está,
    /// e os lados trocam ou esticam com ela.
    pub fn levar_caixa(&self, nova: &Ajuste, c: Caixa, original: [usize; 2]) -> Caixa {
        let centro = nova.para_ajustada(self.para_original(c.centro(), original), original);
        let estica = |a: &Ajuste| [0, 1].map(|e| a.esticado(original)[e] / a.em_quartos(original)[e] as f64);
        let (de, para) = (estica(self), estica(nova));
        let mut lados = [(c.0[2] - c.0[0]) / de[0], (c.0[3] - c.0[1]) / de[1]];
        if (self.quartos + nova.quartos) % 2 == 1 {
            lados.swap(0, 1);
        }
        let meio = [lados[0] * para[0] / 2.0, lados[1] * para[1] / 2.0];
        Caixa([centro[0] - meio[0], centro[1] - meio[1], centro[0] + meio[0], centro[1] + meio[1]])
    }

    /// Desfaz o ângulo e a proporção, mas não os quartos de volta.
    fn para_quartos(&self, p: Ponto, original: [usize; 2]) -> Ponto {
        let (de, meio, fim) = (self.em_quartos(original), self.esticado(original), self.tamanho(original));
        let r = rodar([0, 1].map(|e| p[e] - fim[e] as f64 / 2.0), -self.angulo);
        [0, 1].map(|e| (r[e] + meio[e] / 2.0) * de[e] as f64 / meio[e])
    }

    /// A imagem ajustada. O que fica por fora da original é papel branco.
    pub fn aplicar(&self, i: &Imagem) -> Imagem {
        let original = [i.largura, i.altura];
        let [l, a] = self.em_quartos(original);
        let em = |x: usize, y: usize| match self.quartos % 4 {
            0 => i.rgb[y * i.largura + x],
            1 => i.rgb[(i.altura - 1 - x) * i.largura + y],
            2 => i.rgb[(i.altura - 1 - y) * i.largura + i.largura - 1 - x],
            _ => i.rgb[x * i.largura + i.largura - 1 - y],
        };
        let [largura, altura] = self.tamanho(original);
        let mut rgb = vec![[255u8; 3]; largura * altura];
        rgb.par_chunks_exact_mut(largura.max(1)).enumerate().for_each(|(y, linha)| {
            for (x, c) in linha.iter_mut().enumerate() {
                if self.exato() {
                    *c = em(x, y);
                    continue;
                }
                let p = self.para_quartos([x as f64 + 0.5, y as f64 + 0.5], original);
                if p[0] < 0.0 || p[1] < 0.0 || p[0] > l as f64 || p[1] > a as f64 {
                    continue;
                }
                // Média dos quatro píxeis mais próximos, conforme a distância a cada um.
                let [(x0, x1, s), (y0, y1, t)] = [(p[0], l), (p[1], a)].map(|(v, n)| {
                    let v = (v - 0.5).clamp(0.0, (n - 1) as f64);
                    (v as usize, (v as usize + 1).min(n - 1), v.fract())
                });
                let q = [em(x0, y0), em(x1, y0), em(x0, y1), em(x1, y1)];
                *c = [0, 1, 2].map(|e| {
                    let q = q.map(|c| c[e] as f64);
                    ((q[0] * (1.0 - s) + q[1] * s) * (1.0 - t) + (q[2] * (1.0 - s) + q[3] * s) * t).round() as u8
                });
            }
        });
        Imagem { largura, altura, rgb }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Papel branco com um retângulo preto.
    fn folha(l: usize, a: usize, [x0, y0, x1, y1]: [usize; 4]) -> Imagem {
        let rgb = (0..l * a).map(|i| if (x0..x1).contains(&(i % l)) && (y0..y1).contains(&(i / l)) { [0; 3] } else { [255; 3] }).collect();
        Imagem { largura: l, altura: a, rgb }
    }

    /// O centro do que está escuro, em píxeis contados do canto.
    fn centro(i: &Imagem) -> Ponto {
        let mut s = [0.0; 3];
        for (n, c) in i.rgb.iter().enumerate() {
            let p = 255.0 - c[0] as f64;
            s = [s[0] + p * ((n % i.largura) as f64 + 0.5), s[1] + p * ((n / i.largura) as f64 + 0.5), s[2] + p];
        }
        [s[0] / s[2], s[1] / s[2]]
    }

    #[test]
    fn sem_ajustes_a_imagem_e_a_mesma() {
        let i = folha(30, 20, [3, 4, 9, 8]);
        assert_eq!(Ajuste::default().aplicar(&i).rgb, i.rgb);
        assert!(Ajuste::default().exato() && Ajuste { quartos: 3, ..Default::default() }.exato());
        assert!(!Ajuste { angulo: 0.1, ..Default::default() }.exato());
    }

    #[test]
    fn quatro_quartos_de_volta_dao_a_imagem_original() {
        let i = folha(30, 20, [3, 4, 9, 8]);
        let um = Ajuste { quartos: 1, ..Default::default() }.aplicar(&i);
        assert_eq!((um.largura, um.altura), (20, 30));
        // O canto de cima, à esquerda, passa para cima, à direita.
        assert_eq!(centro(&um), [20.0 - 6.0, 6.0]);
        let mut volta = um;
        for _ in 0..3 {
            volta = Ajuste { quartos: 1, ..Default::default() }.aplicar(&volta);
        }
        assert_eq!(volta.rgb, i.rgb);
        let tres = Ajuste { quartos: 3, ..Default::default() }.aplicar(&i);
        assert_eq!(centro(&tres), [6.0, 30.0 - 6.0]);
    }

    #[test]
    fn a_proporcao_so_acrescenta_pixeis() {
        let i = folha(100, 80, [10, 10, 30, 30]);
        let a = Ajuste { proporcao: 1.25, ..Default::default() }.aplicar(&i);
        assert_eq!((a.largura, a.altura), (125, 80));
        let b = Ajuste { proporcao: 0.8, ..Default::default() }.aplicar(&i);
        assert_eq!((b.largura, b.altura), (100, 100));
        assert!((centro(&a)[0] - 25.0).abs() < 0.1 && (centro(&b)[1] - 25.0).abs() < 0.1);
    }

    #[test]
    fn os_pontos_seguem_a_imagem() {
        let i = folha(200, 120, [40, 20, 44, 24]);
        for a in [Ajuste { angulo: 10.0, ..Default::default() }, Ajuste { quartos: 1, proporcao: 1.1, angulo: -7.5 }, Ajuste { quartos: 2, proporcao: 0.9, angulo: 33.0 }] {
            let nova = a.aplicar(&i);
            assert_eq!([nova.largura, nova.altura], a.tamanho([200, 120]));
            let (p, c) = (a.para_ajustada([42.0, 22.0], [200, 120]), centro(&nova));
            assert!((p[0] - c[0]).abs() < 0.1 && (p[1] - c[1]).abs() < 0.1, "{a:?}: {p:?} {c:?}");
            let volta = a.para_original(p, [200, 120]);
            assert!((volta[0] - 42.0).abs() < 1e-9 && (volta[1] - 22.0).abs() < 1e-9, "{a:?}: {volta:?}");
            // Nada fica cortado e as margens novas são papel.
            assert_eq!(nova.rgb[0], [255; 3]);
        }
    }

    #[test]
    fn uma_caixa_acompanha_a_imagem() {
        let (de, c) = (Ajuste::default(), Caixa([10.0, 20.0, 50.0, 40.0]));
        let um = Ajuste { quartos: 1, ..de };
        assert_eq!(de.levar_caixa(&um, c, [200, 120]).0, [80.0, 10.0, 100.0, 50.0]);
        assert_eq!(um.levar_caixa(&de, Caixa([80.0, 10.0, 100.0, 50.0]), [200, 120]).0, c.0);
        assert_eq!(de.levar_caixa(&Ajuste { proporcao: 1.5, ..de }, c, [200, 120]).0, [15.0, 20.0, 75.0, 40.0]);
        // Com um ângulo, o centro segue a imagem e o tamanho mantém-se.
        let a = Ajuste { angulo: 5.0, ..de };
        let r = de.levar_caixa(&a, c, [200, 120]);
        let p = a.para_ajustada([30.0, 30.0], [200, 120]);
        assert!((r.centro()[0] - p[0]).abs() < 1e-9 && (r.0[2] - r.0[0] - 40.0).abs() < 1e-9);
    }

    #[test]
    fn endireitar_uma_linha_poe_na_ao_alto_ou_ao_baixo() {
        // Inclinada 2 graus para a direita, tanto faz de que ponta se comece.
        let d = 2f64.to_radians();
        let (a, b) = ([100.0, 500.0], [100.0 + 400.0 * d.sin(), 500.0 - 400.0 * d.cos()]);
        for (p, q) in [(a, b), (b, a)] {
            assert!((Ajuste::default().endireitar(p, q).angulo + 2.0).abs() < 1e-9);
        }
        // Quase deitada: fica deitada.
        assert!((Ajuste::default().endireitar([0.0, 0.0], [100.0, 1.0]).angulo + (0.01f64).atan().to_degrees()).abs() < 1e-9);
        // Soma-se ao que já se tinha rodado.
        assert!((Ajuste { angulo: 3.0, ..Default::default() }.endireitar(a, b).angulo - 1.0).abs() < 1e-9);
        assert_eq!(Ajuste::default().endireitar(a, a), Ajuste::default());
    }

    #[test]
    fn um_angulo_grande_passa_a_quartos_de_volta() {
        let a = Ajuste { angulo: 50.0, ..Default::default() }.normal();
        assert_eq!((a.quartos, a.angulo), (1, -40.0));
        let a = Ajuste { quartos: 0, angulo: -92.0, ..Default::default() }.normal();
        assert_eq!((a.quartos, a.angulo), (3, -2.0));
    }
}
