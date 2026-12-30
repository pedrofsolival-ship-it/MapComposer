//! Tramas: as riscas e os símbolos repetidos que enchem uma área.
//!
//! O conversor não as desenha, porque não as compara com a imagem. Servem para mostrar o mapa.

use crate::desenho::{sobrepor, Desenhador, Figura, Forma, Tela, VAZIO};
use crate::geometria::*;
use crate::simbolos::{Motivo, Padrao, Simbolo};

/// Formas que só se veem dentro de um limite.
#[derive(Clone, Debug)]
pub struct Trama {
    pub limite: Forma,
    pub formas: Vec<Forma>,
}

impl Trama {
    /// A mesma trama, k vezes maior e depois deslocada.
    pub fn ampliada(&self, k: f64, desvio: Ponto) -> Self {
        Trama { limite: self.limite.ampliada(k, desvio), formas: self.formas.iter().map(|f| f.ampliada(k, desvio)).collect() }
    }
}

impl Desenhador {
    /// As tramas de uma área, com as coordenadas contadas da origem do mapa.
    pub fn tramas(&self, s: &Simbolo, aneis: &[Anel]) -> Vec<Trama> {
        let contorno: Vec<Vec<Ponto>> = aneis.iter().filter(|a| a.len() > 2).map(|a| achatar(a)).collect();
        let mut saida = Vec::new();
        if !contorno.is_empty() {
            self.juntar_tramas(s, &Forma::nova(0, Figura::Poligono(contorno)), &mut saida);
        }
        saida
    }

    fn juntar_tramas(&self, s: &Simbolo, limite: &Forma, saida: &mut Vec<Trama>) {
        match s {
            Simbolo::Composto(partes) => partes.iter().for_each(|p| self.juntar_tramas(p, limite, saida)),
            Simbolo::Area(a) => saida.extend(a.padroes.iter().filter_map(|p| self.trama(p, limite))),
            _ => {}
        }
    }

    fn trama(&self, p: &Padrao, limite: &Forma) -> Option<Trama> {
        let passo = p.passo * self.k;
        if passo <= 0.0 {
            return None;
        }
        let angulo = -p.angulo.rem_euclid(std::f64::consts::PI);
        let (u, n) = ([angulo.cos(), angulo.sin()], [-angulo.sin(), angulo.cos()]);
        let [x0, y0, x1, y1] = limite.caixa.0;
        let extremos = |d: Ponto| {
            let v = [[x0, y0], [x1, y0], [x0, y1], [x1, y1]].map(|c| escalar(c, d));
            (v.into_iter().fold(f64::MAX, f64::min), v.into_iter().fold(f64::MIN, f64::max))
        };
        let ((a0, a1), (b0, b1)) = (extremos(u), extremos(n));
        // Uma posição a mais de cada lado: um símbolo pode entrar na área com o centro fora dela.
        let posicoes = |de: f64, ate: f64, desvio: f64, passo: f64| {
            let (i, j) = (((de - desvio) / passo).floor() as i64 - 1, ((ate - desvio) / passo).ceil() as i64 + 1);
            (i..=j).map(move |i| i as f64 * passo + desvio)
        };
        let mut formas = Vec::new();
        for v in posicoes(b0, b1, p.desvio * self.k, passo) {
            let em = |t: f64| soma(vezes(u, t), vezes(n, v));
            match &p.motivo {
                Motivo::Riscas { cor, largura } => {
                    let Some(cor) = cor.filter(|_| *largura > 0.0) else { continue };
                    let (a, b, l) = (em(a0 - passo), em(a1 + passo), vezes(n, largura * self.k / 2.0));
                    formas.push(Forma::nova(self.tinta(cor), Figura::Quadrilatero([soma(a, l), soma(b, l), menos(b, l), menos(a, l)])));
                }
                Motivo::Pontos { ponto, entre, desvio } => {
                    let entre = entre * self.k;
                    if entre <= 0.0 {
                        continue;
                    }
                    // Numa trama inclinada, o Mapper conta a distância ao longo da linha ao contrário.
                    let sentido = if (2.0 * angulo).sin().abs() > 1e-6 { -1.0 } else { 1.0 };
                    for t in posicoes(a0, a1, sentido * desvio * self.k, entre) {
                        self.ponto(ponto, em(t), 0.0, &mut formas);
                    }
                }
            }
        }
        formas.retain(|f| f.caixa.toca(&limite.caixa));
        (!formas.is_empty()).then(|| Trama { limite: limite.clone(), formas })
    }
}

impl Tela {
    /// Pinta as formas da trama só dentro do limite dela.
    pub fn pintar_trama(&mut self, trama: &Trama) {
        if !trama.limite.caixa.toca(&self.janela.caixa()) {
            return;
        }
        let mut dentro = Tela::vazia(self.janela, self.fino);
        dentro.pintar(&trama.limite);
        let mut motivo = Tela::vazia(self.janela, self.fino);
        trama.formas.iter().for_each(|f| motivo.pintar(f));
        for ((v, &d), &m) in self.v.iter_mut().zip(&dentro.v).zip(&motivo.v) {
            if d != VAZIO {
                *v = sobrepor(*v, m);
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::desenho::{Janela, FINO};
    use crate::simbolos::{SimboloArea, SimboloPonto};

    fn desenhar(motivo: Motivo, angulo: f64) -> Tela {
        let area = Simbolo::Area(SimboloArea { padroes: vec![Padrao { angulo, passo: 10.0, desvio: 0.0, motivo }], ..Default::default() });
        let anel = [[10.0, 10.0], [50.0, 10.0], [50.0, 50.0], [10.0, 50.0]].map(|[x, y]| Vertice::novo(x, y)).to_vec();
        let mut tela = Tela::vazia(Janela { x0: 0, y0: 0, x1: 60, y1: 60 }, FINO);
        Desenhador::novo(25400.0).tramas(&area, &[anel]).iter().for_each(|t| tela.pintar_trama(t));
        tela
    }

    fn pintados(t: &Tela, dentro: bool) -> f64 {
        let l = t.largura();
        let em = |i: usize| [i % l, i / l].map(|v| (v as f64 + 0.5) / FINO as f64 - 0.5);
        let n = (0..t.v.len()).filter(|&i| t.v[i] != VAZIO && em(i).iter().all(|&v| v > 10.0 && v < 50.0) == dentro).count();
        n as f64 / (FINO * FINO) as f64
    }

    #[test]
    fn as_riscas_enchem_a_parte_certa_da_area_e_nada_fora_dela() {
        for angulo in [0.0, 0.7, std::f64::consts::FRAC_PI_2] {
            let t = desenhar(Motivo::Riscas { cor: Some(3), largura: 5.0 }, angulo);
            assert!((pintados(&t, true) - 800.0).abs() < 40.0, "{angulo}: {}", pintados(&t, true));
            assert_eq!(pintados(&t, false), 0.0);
        }
    }

    #[test]
    fn os_pontos_ficam_a_distancia_pedida() {
        let ponto = SimboloPonto { raio: 2.0, cor: Some(3), ..Default::default() };
        let t = desenhar(Motivo::Pontos { ponto, entre: 10.0, desvio: 5.0 }, 0.0);
        // Centros em 15, 25, 35 e 45, em linhas a 10, 20, 30, 40 e 50; as linhas da orla dão meios círculos.
        let certo = 4.0 * 4.0 * std::f64::consts::PI * 4.0;
        assert!((pintados(&t, true) - certo).abs() < 0.1 * certo, "{} {certo}", pintados(&t, true));
        assert_eq!(pintados(&t, false), 0.0);
    }

    #[test]
    fn a_forma_ampliada_e_a_mesma_noutra_escala() {
        let f = Forma::nova(3, Figura::Coroa([4.0, 5.0], 3.0, 1.0)).ampliada(2.0, [10.0, 0.0]);
        assert_eq!(f.caixa, Caixa([12.0, 4.0, 24.0, 16.0]));
    }
}
