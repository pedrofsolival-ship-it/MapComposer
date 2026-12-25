//! Que parte do mapa se vê, e a que tamanho.
//!
//! Coordenadas em píxeis da imagem, contadas do canto dela. No ecrã, em píxeis físicos do painel.

use mapcomposer_comum::geometria::{Caixa, Ponto};

pub const MINIMA: f64 = 0.02;
pub const MAXIMA: f64 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vista {
    pub centro: Ponto,
    /// Píxeis do ecrã por píxel da imagem.
    pub ampliacao: f64,
}

impl Vista {
    pub fn para_ecra(&self, p: Ponto, painel: Ponto) -> Ponto {
        [0, 1].map(|e| (p[e] - self.centro[e]) * self.ampliacao + painel[e] / 2.0)
    }

    pub fn para_mapa(&self, p: Ponto, painel: Ponto) -> Ponto {
        [0, 1].map(|e| (p[e] - painel[e] / 2.0) / self.ampliacao + self.centro[e])
    }

    /// Amplia k vezes sem mexer o que está neste ponto do ecrã.
    pub fn ampliar(&mut self, k: f64, em: Ponto, painel: Ponto) {
        let fixo = self.para_mapa(em, painel);
        self.ampliacao = (self.ampliacao * k).clamp(MINIMA, MAXIMA);
        let agora = self.para_mapa(em, painel);
        self.centro = [0, 1].map(|e| self.centro[e] + fixo[e] - agora[e]);
    }

    pub fn deslocar(&mut self, d: Ponto) {
        self.centro = [0, 1].map(|e| self.centro[e] - d[e] / self.ampliacao);
    }

    /// Mostra a caixa inteira, com uma margem pequena.
    pub fn enquadrar(caixa: Caixa, painel: Ponto) -> Self {
        let [x0, y0, x1, y1] = caixa.0;
        let k = (painel[0] / (x1 - x0).max(1.0)).min(painel[1] / (y1 - y0).max(1.0));
        Vista { centro: caixa.centro(), ampliacao: (k * 0.97).clamp(MINIMA, MAXIMA) }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const PAINEL: Ponto = [800.0, 600.0];

    fn perto(a: Ponto, b: Ponto) {
        assert!((a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6, "{a:?} {b:?}");
    }

    #[test]
    fn o_ponto_sob_o_cursor_nao_se_mexe_ao_ampliar() {
        let mut v = Vista { centro: [500.0, 300.0], ampliacao: 0.7 };
        let antes = v.para_mapa([120.0, 450.0], PAINEL);
        for k in [1.3, 3.0, 0.2, 1000.0, 1e-6] {
            v.ampliar(k, [120.0, 450.0], PAINEL);
            perto(v.para_mapa([120.0, 450.0], PAINEL), antes);
        }
        assert_eq!(v.ampliacao, MINIMA);
    }

    #[test]
    fn ida_e_volta() {
        let v = Vista { centro: [500.0, 300.0], ampliacao: 2.5 };
        perto(v.para_ecra(v.para_mapa([33.0, 44.0], PAINEL), PAINEL), [33.0, 44.0]);
    }

    #[test]
    fn o_enquadramento_mostra_tudo() {
        let v = Vista::enquadrar(Caixa([0.0, 0.0, 7812.0, 8000.0]), PAINEL);
        let (a, b) = (v.para_ecra([0.0, 0.0], PAINEL), v.para_ecra([7812.0, 8000.0], PAINEL));
        assert!(a[0] > 0.0 && a[1] > 0.0 && b[0] < 800.0 && b[1] < 600.0);
    }
}
