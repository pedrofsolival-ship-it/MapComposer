//! Junção: liga as linhas que a imagem interrompe porque outro símbolo passa por cima.
//!
//! Quem desenha uma curva de nível não a corta debaixo de um caminho. Duas pontas do mesmo símbolo que
//! se continuam passam a uma só linha, desde que a imagem não mostre um intervalo entre elas.

use std::collections::HashSet;

use crate::conferir::Comparador;
use crate::geometria::*;
use crate::mapa::{Mapa, Peca};
use crate::omap::Tipo;

/// Maior intervalo entre duas pontas, em milímetros.
const INTERVALO: f64 = 3.0;
/// Com menos do que isto, em píxeis, as duas pontas são o mesmo sítio.
const JUNTAS: f64 = 0.75;
/// Cosseno do maior desvio entre a direção de uma ponta e a da outra.
const EM_FRENTE: f64 = 0.7;
/// Erro que a ligação pode trazer, em píxeis totalmente errados.
const PRECO: f64 = 4.0;

/// Uma ponta de uma linha: o objeto, se é o início, o sítio e a direção para fora.
struct Ponta {
    peca: usize,
    inicio: bool,
    p: Ponto,
    d: Ponto,
}

/// A mesma linha, do fim para o princípio.
fn invertida(anel: &[Vertice]) -> Anel {
    let v = vertices(anel);
    let mut saida = Vec::with_capacity(anel.len());
    for (k, &i) in v.iter().enumerate().rev() {
        let antes = k.checked_sub(1).map(|a| v[a]).filter(|&a| anel[a].curvo() && a + 3 < anel.len());
        saida.push(Vertice::em(anel[i].p(), anel[i].marca & !CURVA | if antes.is_some() { CURVA } else { 0 }));
        if let Some(a) = antes {
            saida.extend([Vertice::em(anel[a + 2].p(), 0), Vertice::em(anel[a + 1].p(), 0)]);
        }
    }
    saida
}

/// Curva que sai de uma ponta e chega à outra com as direções das duas.
fn ligacao(a: &Ponta, b: &Ponta) -> [Vertice; 4] {
    let g = norma(menos(b.p, a.p)) / 3.0;
    [Vertice::em(a.p, CURVA), Vertice::em(soma(a.p, vezes(a.d, g)), 0), Vertice::em(soma(b.p, vezes(b.d, g)), 0), Vertice::em(b.p, 0)]
}

/// Acrescenta a segunda linha à primeira.
fn seguidas(mut a: Anel, b: Anel, meio: [Vertice; 4]) -> Anel {
    if norma(menos(meio[0].p(), meio[3].p())) >= JUNTAS {
        a.pop();
        a.extend(&meio[..3]);
        a.extend(b);
    } else {
        a.pop();
        a.extend(b);
    }
    a
}

impl Mapa {
    fn pontas(&self, codigos: &[&str]) -> Vec<Ponta> {
        let boas = self.pecas.iter().enumerate().filter_map(|(i, p)| p.as_deref().map(|p| (i, p)))
            .filter(|(_, p)| p.tipo == Tipo::Linha && codigos.contains(&&*p.codigo) && !volta_ao_inicio(&p.aneis[0]));
        boas.flat_map(|(i, p)| {
            let l = achatar(&p.aneis[0]);
            [true, false].map(|inicio| {
                let em = |k: usize| if inicio { l[k] } else { l[l.len() - 1 - k] };
                let longe = (1..l.len()).find(|&k| norma(menos(em(k), em(0))) > 3.0).unwrap_or(l.len() - 1);
                Ponta { peca: i, inicio, p: em(0), d: unitario(menos(em(0), em(longe))) }
            })
        }).collect()
    }

    /// Liga as linhas destes símbolos cujas pontas se continuam. Devolve quantas ligações fez.
    pub fn juntar(&mut self, codigos: &[&str]) -> usize {
        let mut feitas = 0;
        loop {
            let pontas = self.pontas(codigos);
            let vista = self.vista();
            let comparador = Comparador::novo(&vista, None, None);
            let mut pares = Vec::new();
            for (x, a) in pontas.iter().enumerate() {
                for (y, b) in pontas.iter().enumerate().skip(x + 1) {
                    let v = menos(b.p, a.p);
                    let g = norma(v);
                    let (pa, pb) = (self.pecas[a.peca].as_deref().unwrap(), self.pecas[b.peca].as_deref().unwrap());
                    let mesma = a.peca == b.peca;
                    if g > INTERVALO * self.mm || pa.codigo != pb.codigo || mesma && pa.caixa.tamanho() < 400.0 {
                        continue;
                    }
                    let frente = if g < 3.0 { escalar(a.d, b.d) < -EM_FRENTE } else { escalar(a.d, v) > EM_FRENTE * g && escalar(b.d, v) < -EM_FRENTE * g };
                    if !frente {
                        continue;
                    }
                    let ponte = Peca::nova(&self.desenhador, pa.codigo.clone(), pa.simbolo.clone(), Tipo::Linha, vec![ligacao(a, b).to_vec()], 0.0);
                    if g < JUNTAS || comparador.custo(&ponte).0 < PRECO {
                        let voltas = 2.0 - escalar(a.d, vezes(v, 1.0 / g.max(1e-9))) + escalar(b.d, vezes(v, 1.0 / g.max(1e-9)));
                        pares.push((g * (1.0 + voltas), x, y));
                    }
                }
            }
            drop(comparador);
            pares.sort_by(|a, b| a.0.total_cmp(&b.0));
            // Cada objeto só muda uma vez por volta, para as pontas continuarem certas.
            let mut mexidas = HashSet::new();
            let mut novas = Vec::new();
            for (_, x, y) in pares {
                let (a, b) = (&pontas[x], &pontas[y]);
                if mexidas.contains(&a.peca) || mexidas.contains(&b.peca) {
                    continue;
                }
                mexidas.extend([a.peca, b.peca]);
                let anel = |i: usize| self.pecas[i].as_ref().unwrap().aneis[0].clone();
                let nova = if a.peca == b.peca {
                    // As pontas de uma linha vêm por ordem: a é o início e b o fim.
                    let l = anel(a.peca);
                    let primeiro = Vertice::em(l[0].p(), 0);
                    seguidas(l, vec![primeiro], ligacao(b, a))
                } else {
                    let p = if a.inicio { invertida(&anel(a.peca)) } else { anel(a.peca) };
                    let q = if b.inicio { anel(b.peca) } else { invertida(&anel(b.peca)) };
                    seguidas(p, q, ligacao(a, b))
                };
                novas.push((a.peca, b.peca, nova));
            }
            if novas.is_empty() {
                return feitas;
            }
            feitas += novas.len();
            for (i, j, anel) in novas {
                let nova = self.pecas[i].as_ref().unwrap().com_aneis(&self.desenhador, vec![anel]);
                self.trocar(i, Some(nova));
                if i != j {
                    self.trocar(j, None);
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ao_contrario_duas_vezes_fica_igual() {
        let l = vec![
            Vertice::em([0.0, 0.0], CURVA), Vertice::em([1.0, 2.0], 0), Vertice::em([3.0, 2.0], 0),
            Vertice::em([4.0, 0.0], 0), Vertice::em([9.0, 1.0], TRACO),
        ];
        let i = invertida(&l);
        assert_eq!(i[0].p(), [9.0, 1.0]);
        assert!(!i[0].curvo() && i[1].curvo());
        assert_eq!(i[2].p(), [3.0, 2.0]);
        assert_eq!(invertida(&i), l);
    }
}
