//! O que não faz sentido num mapa de orientação, seja qual for a norma.
//!
//! Duas soluções podem desenhar a mesma zona quase tão bem uma como a outra. Estas regras servem para desempatar a
//! favor da que um cartógrafo faria: curvas de nível que não se cruzam, linhas sem nós nem voltas apertadas e sem
//! pedaços soltos mais curtos do que o mínimo legível.

use crate::geometria::{achatar, embaracos, menos, norma, Ponto};
use crate::mapa::Peca;
use crate::omap::Tipo;

/// Comprimento, em milímetros, abaixo do qual uma linha solta não se distingue de um ponto.
const CURTA: f64 = 0.4;

/// Curva de nível, mestra ou auxiliar: têm os mesmos números na ISOM e na ISSprOM.
fn curva_de_nivel(p: &Peca) -> bool {
    p.tipo == Tipo::Linha && matches!(p.codigo.split('.').next(), Some("101" | "102" | "103"))
}

/// Quantas coisas sem sentido tem um objeto, visto sozinho.
pub fn absurdos(p: &Peca, mm: f64) -> usize {
    let linha = p.tipo == Tipo::Linha;
    if p.tipo == Tipo::Ponto {
        return 0;
    }
    p.aneis.iter().map(|a| {
        let comprimento = || achatar(a).windows(2).map(|s| norma(menos(s[1], s[0]))).sum::<f64>();
        embaracos(a, linha, mm) + usize::from(linha && comprimento() < CURTA * mm)
    }).sum()
}

/// Quantas vezes se cruzam duas curvas de nível; zero, se alguma delas for outra coisa.
pub fn cruzamentos(a: &Peca, b: &Peca) -> usize {
    if !curva_de_nivel(a) || !curva_de_nivel(b) || !a.caixa.toca(&b.caixa) {
        return 0;
    }
    let lados = |p: &Peca| -> Vec<[Ponto; 2]> { p.aneis.iter().flat_map(|a| achatar(a).windows(2).map(|s| [s[0], s[1]]).collect::<Vec<_>>()).collect() };
    let outros = lados(b);
    lados(a).iter().map(|s| outros.iter().filter(|t| cortam(s, t)).count()).sum()
}

/// Cruzam-se mesmo, sem contar as pontas que só se tocam.
fn cortam([a, b]: &[Ponto; 2], [c, d]: &[Ponto; 2]) -> bool {
    let lado = |o: Ponto, u: Ponto, p: Ponto| (u[0] - o[0]) * (p[1] - o[1]) - (u[1] - o[1]) * (p[0] - o[0]);
    lado(*a, *b, *c) * lado(*a, *b, *d) < 0.0 && lado(*c, *d, *a) * lado(*c, *d, *b) < 0.0
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::geometria::{Caixa, Vertice};
    use crate::simbolos::{Simbolo, SimboloPonto};

    fn linha(codigo: &str, pontos: &[Ponto]) -> Peca {
        let simbolo = std::sync::Arc::new(Simbolo::Ponto(SimboloPonto::default()));
        let aneis = vec![pontos.iter().map(|p| Vertice::novo(p[0], p[1])).collect()];
        Peca { codigo: codigo.into(), simbolo, tipo: Tipo::Linha, aneis, angulo: 0.0, formas: Vec::new(), caixa: Caixa::de(pontos.iter().copied()) }
    }

    #[test]
    fn so_as_curvas_de_nivel_nao_se_podem_cruzar() {
        let (a, b) = (linha("101", &[[0.0, 0.0], [40.0, 40.0]]), linha("102", &[[0.0, 40.0], [40.0, 0.0]]));
        assert_eq!(cruzamentos(&a, &b), 1);
        assert_eq!(cruzamentos(&a, &linha("505", &[[0.0, 40.0], [40.0, 0.0]])), 0);
        assert_eq!(cruzamentos(&a, &linha("101", &[[40.0, 40.0], [80.0, 0.0]])), 0);
    }

    #[test]
    fn um_pedaco_solto_nao_faz_sentido() {
        assert_eq!(absurdos(&linha("101", &[[0.0, 0.0], [3.0, 0.0]]), 11.8), 1);
        assert_eq!(absurdos(&linha("101", &[[0.0, 0.0], [30.0, 0.0]]), 11.8), 0);
    }
}
