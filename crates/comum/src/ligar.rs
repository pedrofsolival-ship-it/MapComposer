//! Junção: liga as linhas que a imagem interrompe porque outro símbolo passa por cima.
//!
//! Quem desenha uma curva de nível não a corta debaixo de um caminho. Duas pontas do mesmo símbolo que
//! se continuam passam a uma só linha, desde que a imagem não mostre um intervalo entre elas.

use std::collections::HashSet;

use crate::aliviar::ao_segmento;
use crate::conferir::Comparador;
use crate::geometria::*;
use crate::mapa::{Mapa, Peca};
use crate::omap::Tipo;
use crate::refino::Fixo;

/// Maior intervalo entre duas pontas, em milímetros.
const INTERVALO: f64 = 3.0;
/// Com menos do que isto, em píxeis, as duas pontas são o mesmo sítio, sem ser preciso ver a imagem.
const JUNTAS: f64 = 0.75;
/// Com menos do que isto, as duas pontas passam a um só vértice: uma ponte tão curta seria um torcido.
const ENCOSTADAS: f64 = 2.5;
/// Cosseno do maior desvio entre a direção de uma ponta e a da outra.
const EM_FRENTE: f64 = 0.7;
/// Erro que a ligação pode trazer, em píxeis totalmente errados.
const PRECO: f64 = 4.0;

/// Uma linha inteira a menos disto de outra do mesmo símbolo, em milímetros, está a mais.
const EM_CIMA: f64 = 0.15;
/// Um bocado de linha por cima de outra que não faça descer o erro disto, em píxeis, está a mais.
const SOBRA: f64 = 5.0;
/// Até onde uma linha curta de mais procura a linha a que pertence, em píxeis.
const ALCANCE: f64 = 6.0;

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

/// Acrescenta a segunda linha à primeira. Sem segunda linha, fecha a primeira.
fn seguidas(mut a: Anel, b: Option<Anel>, meio: [Vertice; 4]) -> Anel {
    let fechar = b.is_none();
    let mut b = b.unwrap_or_else(|| vec![Vertice::em(a[0].p(), 0)]);
    let (p, q) = (meio[0].p(), meio[3].p());
    if norma(menos(p, q)) >= ENCOSTADAS {
        a.pop();
        a.extend(&meio[..3]);
    } else {
        let centro = vezes(soma(p, q), 0.5);
        a.pop();
        b[0] = Vertice::em(centro, b[0].marca);
        if fechar {
            a[0] = Vertice::em(centro, a[0].marca);
        }
    }
    a.extend(b);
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

    /// Retira os pontos repetidos e as linhas destes símbolos que ficam inteiras em cima de outra igual: não se veem, mas quem
    /// edita o mapa encontra-as. Devolve as que ficam por baixo.
    pub fn sem_repetidas(&mut self, codigos: &[&str]) -> HashSet<usize> {
        let mut linhas: Vec<_> = self.pecas.iter().enumerate()
            .filter_map(|(i, p)| p.as_deref().filter(|p| p.tipo == Tipo::Linha && codigos.contains(&&*p.codigo)).map(|p| (i, p.codigo.clone(), achatar(&p.aneis[0]))))
            .collect();
        let comprido = |l: &[Ponto]| l.windows(2).map(|s| norma(menos(s[1], s[0]))).sum::<f64>();
        linhas.sort_by(|a, b| comprido(&a.2).total_cmp(&comprido(&b.2)));
        let mut ficam = HashSet::new();
        // O mesmo símbolo pontual duas vezes no mesmo sítio: fica o que a imagem mostra melhor, porque
        // o outro pode estar virado para o lado errado.
        let pontos: Vec<_> = self.pecas.iter().enumerate()
            .filter_map(|(i, p)| p.as_deref().filter(|p| p.tipo == Tipo::Ponto).map(|p| (i, p.codigo.clone(), p.aneis[0][0].p())))
            .collect();
        let alcance = EM_CIMA * self.mm;
        for (k, (i, codigo, p)) in pontos.iter().enumerate() {
            for (j, ..) in pontos[..k].iter().filter(|(_, c, q)| c == codigo && norma(menos(*p, *q)) < alcance) {
                let custo = |q: usize| {
                    let vista = self.vista();
                    self.pecas[q].as_deref().map(|p| Comparador::novo(&vista, Some(q), None).custo(p).0)
                };
                if let (Some(a), Some(b)) = (custo(*i), custo(*j)) {
                    self.trocar(if a < b { *j } else { *i }, None);
                }
            }
        }
        for (k, (i, codigo, l)) in linhas.iter().enumerate() {
            let caixa = Caixa::de(l.iter().copied()).alargar(EM_CIMA * self.mm);
            let outra = linhas[k + 1..].iter().find(|(_, c, o)| {
                let perto: Vec<_> = o.windows(2).filter(|s| Caixa::de(s.iter().copied()).toca(&caixa)).collect();
                c == codigo && !perto.is_empty() && l.iter().all(|&p| perto.iter().any(|s| ao_segmento(p, s[0], s[1]) < EM_CIMA * self.mm))
            });
            if let Some(&(j, ..)) = outra {
                ficam.insert(j);
                self.trocar(*i, None);
            }
        }
        ficam
    }

    /// Tira os bocados de linha que passam quase todos por cima de outra da mesma família e não acrescentam nada que a
    /// imagem mostre. Devolve quantos tirou.
    pub fn tirar_sobras(&mut self, familias: &[&[&str]], fixo: &Fixo) -> usize {
        let mut tirados = 0;
        for familia in familias {
            let mut linhas: Vec<(f64, usize, Vec<Ponto>)> = self.pecas.iter().enumerate()
                .filter_map(|(i, p)| p.as_deref().filter(|p| p.tipo == Tipo::Linha && familia.contains(&&*p.codigo) && !fixo(p)).map(|p| (i, achatar(&p.aneis[0]))))
                .map(|(i, l)| (l.windows(2).map(|s| norma(menos(s[1], s[0]))).sum(), i, l)).collect();
            linhas.sort_by(|a, b| a.0.total_cmp(&b.0));
            for k in 0..linhas.len() {
                let (comprido, i, l) = &linhas[k];
                let caixa = Caixa::de(l.iter().copied()).alargar(EM_CIMA * self.mm);
                let outras: Vec<[Ponto; 2]> = linhas[k + 1..].iter().filter(|o| self.pecas[o.1].is_some())
                    .flat_map(|o| o.2.windows(2)).map(|s| [s[0], s[1]]).filter(|s| Caixa::de(s.iter().copied()).toca(&caixa)).collect();
                // Que parte dela tem outra por baixo.
                let coberto: f64 = l.windows(2).map(|s| {
                    let c = norma(menos(s[1], s[0]));
                    let n = c.ceil().max(1.0);
                    let sobre = (0..n as usize).filter(|&j| {
                        let p = soma(s[0], vezes(menos(s[1], s[0]), (j as f64 + 0.5) / n));
                        outras.iter().any(|o| ao_segmento(p, o[0], o[1]) < EM_CIMA * self.mm)
                    }).count();
                    c * sobre as f64 / n
                }).sum();
                if coberto < 0.6 * comprido {
                    continue;
                }
                let falta = {
                    let vista = self.vista();
                    self.pecas[*i].as_deref().map_or(0.0, |p| -Comparador::novo(&vista, Some(*i), None).custo(p).0)
                };
                if falta < SOBRA {
                    self.trocar(*i, None);
                    tirados += 1;
                }
            }
        }
        tirados
    }

    /// Uma linha de pontos que ficou só com um tem comprimento quase nulo, e há programas que não a mostram: passa a ter
    /// este, em milímetros, com o ponto no mesmo sítio.
    pub fn esticar_pontos(&mut self, codigo: &str, comprimento: f64) {
        for i in 0..self.pecas.len() {
            let Some(p) = self.pecas[i].clone().filter(|p| p.tipo == Tipo::Linha && &*p.codigo == codigo) else { continue };
            let (a, b) = (p.aneis[0][0].p(), p.aneis[0][p.aneis[0].len() - 1].p());
            let (d, l) = (menos(b, a), comprimento * self.mm);
            if p.aneis[0].len() == 2 && norma(d) < l {
                let u = if norma(d) > 1e-6 { unitario(d) } else { [1.0, 0.0] };
                let (centro, m) = (vezes(soma(a, b), 0.5), vezes(u, l / 2.0));
                let nova = p.com_aneis(&self.desenhador, vec![vec![Vertice::em(menos(centro, m), 0), Vertice::em(soma(centro, m), 0)]]);
                self.trocar(i, Some(nova));
            }
        }
    }

    /// Uma linha curta que sai de outra é um traço de declive: devolve-a a começar no eixo da outra, se assim chegar ao
    /// comprimento mínimo e a imagem a mostrar.
    fn encostada(&self, i: usize, codigos: &[&str], minimo: f64, curtas: &[usize]) -> Option<Peca> {
        let p = self.pecas[i].as_deref()?;
        let anel = &p.aneis[0];
        let (a, b) = (anel[0].p(), anel[anel.len() - 1].p());
        let perto = Caixa::de([a, b]).alargar(ALCANCE);
        let mut melhor: Option<(f64, [Ponto; 2])> = None;
        for (k, q) in self.pecas.iter().enumerate().filter_map(|(k, q)| Some((k, q.as_deref()?))) {
            if curtas.contains(&k) || q.tipo != Tipo::Linha || !codigos.contains(&&*q.codigo) || !q.caixa.toca(&perto) {
                continue;
            }
            for s in achatar(&q.aneis[0]).windows(2) {
                let d = menos(s[1], s[0]);
                for (junto, longe) in [(a, b), (b, a)] {
                    let t = (escalar(menos(junto, s[0]), d) / escalar(d, d).max(1e-9)).clamp(0.0, 1.0);
                    let pe = soma(s[0], vezes(d, t));
                    let falta = norma(menos(pe, junto));
                    // Tem de sair da outra: um traço ao lado dela não é de declive.
                    let sai = escalar(menos(longe, pe), menos(junto, pe)) >= 0.0 && norma(menos(longe, pe)) >= minimo;
                    if falta < ALCANCE && sai && ao_segmento(longe, s[0], s[1]) >= 0.8 * minimo && melhor.as_ref().is_none_or(|m| falta < m.0) {
                        melhor = Some((falta, [pe, longe]));
                    }
                }
            }
        }
        let nova = p.com_aneis(&self.desenhador, vec![melhor?.1.map(|p| Vertice::em(p, 0)).to_vec()]);
        let ganho = -Comparador::novo(&self.vista(), Some(i), None).custo(&nova).0;
        (ganho > SOBRA).then_some(nova)
    }

    /// Tira as linhas destes símbolos mais curtas do que `minimo`, em milímetros: ninguém desenha uma curva desse tamanho.
    /// Um traço de declive lido só em parte fica, a partir do eixo da curva de onde sai.
    /// Se continuava outra e a imagem a mostra, a outra é que se prolonga. Devolve quantas tirou e quantas prolongou.
    pub fn tirar_curtas(&mut self, codigos: &[&str], minimo: f64) -> (usize, usize) {
        let (mut tiradas, mut prolongadas) = (0, 0);
        let comprimento = |p: &Peca| achatar(&p.aneis[0]).windows(2).map(|s| norma(menos(s[1], s[0]))).sum::<f64>();
        let serve = |p: &Peca| p.tipo == Tipo::Linha && codigos.contains(&&*p.codigo);
        let curtas: Vec<usize> = (0..self.pecas.len())
            .filter(|&i| self.pecas[i].as_deref().is_some_and(|p| serve(p) && comprimento(p) < minimo * self.mm)).collect();
        for &i in &curtas {
            let Some(p) = self.pecas[i].clone() else { continue };
            let (a, b) = (p.aneis[0][0].p(), p.aneis[0][p.aneis[0].len() - 1].p());
            let perto = Caixa::de([a, b]).alargar(ALCANCE);
            let melhor = {
                let mut vista = self.vista();
                vista.mudadas.insert(i, None);
                let mut melhor: Option<(f64, usize, Peca)> = None;
                for (k, q) in self.pecas.iter().enumerate().filter_map(|(k, q)| Some((k, q.as_deref()?))) {
                    if curtas.contains(&k) || !serve(q) || !q.caixa.toca(&perto) {
                        continue;
                    }
                    let anel = &q.aneis[0];
                    let fim = anel.len() - 1;
                    for (inicio, ponta) in [(true, anel[0]), (false, anel[fim])] {
                        for (junto, longe) in [(a, b), (b, a)] {
                            if norma(menos(ponta.p(), junto)) > ALCANCE || norma(menos(longe, ponta.p())) < 1.0 {
                                continue;
                            }
                            let mut novo = anel.clone();
                            if inicio { novo.insert(0, Vertice::em(longe, 0)) } else { novo.push(Vertice::em(longe, 0)) }
                            let nova = q.com_aneis(&self.desenhador, vec![novo]);
                            let comparador = Comparador::novo(&vista, Some(k), None);
                            let sobe = comparador.custo(&nova).0 - comparador.custo(q).0;
                            if sobe < -0.5 && melhor.as_ref().is_none_or(|m| sobe < m.0) {
                                melhor = Some((sobe, k, nova));
                            }
                        }
                    }
                }
                melhor
            };
            if melhor.is_none() {
                if let Some(nova) = self.encostada(i, codigos, minimo * self.mm, &curtas) {
                    self.trocar(i, Some(nova));
                    continue;
                }
            }
            self.trocar(i, None);
            tiradas += 1;
            if let Some((_, k, nova)) = melhor {
                self.trocar(k, Some(nova));
                prolongadas += 1;
            }
        }
        (tiradas, prolongadas)
    }

    /// Liga as linhas destes símbolos cujas pontas se continuam. Devolve quantas ligações fez.
    pub fn juntar(&mut self, codigos: &[&str]) -> usize {
        self.juntar_ate(codigos, PRECO, EM_FRENTE)
    }

    /// O mesmo, com o erro que cada ligação pode trazer e o cosseno do maior desvio entre as pontas.
    pub fn juntar_ate(&mut self, codigos: &[&str], preco: f64, em_frente: f64) -> usize {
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
                    let frente = if g < 3.0 { escalar(a.d, b.d) < -em_frente } else { escalar(a.d, v) > em_frente * g && escalar(b.d, v) < -em_frente * g };
                    if !frente {
                        continue;
                    }
                    let ponte = Peca::nova(&self.desenhador, pa.codigo.clone(), pa.simbolo.clone(), Tipo::Linha, vec![ligacao(a, b).to_vec()], 0.0);
                    if g < JUNTAS || comparador.custo(&ponte).0 < preco {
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
                    seguidas(anel(a.peca), None, ligacao(b, a))
                } else {
                    let p = if a.inicio { invertida(&anel(a.peca)) } else { anel(a.peca) };
                    let q = if b.inicio { anel(b.peca) } else { invertida(&anel(b.peca)) };
                    seguidas(p, Some(q), ligacao(a, b))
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
    use crate::mapa::Imagem;
    use crate::omap::Objeto;
    use crate::simbolos::{Conjunto, Simbolo, SimboloLinha};
    use std::collections::HashMap;
    use std::sync::Arc;

    #[test]
    fn uma_curva_minuscula_nao_fica_no_mapa() {
        let linha = |a: Ponto, b: Ponto| Objeto { codigo: "103".into(), tipo: Tipo::Linha, aneis: vec![vec![Vertice::em(a, 0), Vertice::em(b, 0)]], angulo: 0.0 };
        let liso = Arc::new(Simbolo::Linha(SimboloLinha { cor: Some(0), largura: 210.0, ..Default::default() }));
        let conjunto = Arc::new(Conjunto { por_codigo: [("103".into(), liso)].into(), cores: [(0, [0; 3])].into(), nomes_das_cores: HashMap::new() });
        let branca = Imagem { largura: 200, altura: 100, rgb: vec![[255; 3]; 200 * 100] };
        let imagem = Mapa::novo(branca, None, conjunto.clone(), &[linha([20.0, 20.0], [100.0, 20.0])], 495.3).unwrap().desenhar();
        // A linha certa em duas partes, e um traço que não está na imagem.
        let lidos = [linha([20.0, 20.0], [95.0, 20.0]), linha([95.0, 20.0], [100.0, 20.0]), linha([50.0, 70.0], [54.0, 70.0])];
        let mut mapa = Mapa::novo(imagem, None, conjunto, &lidos, 495.3).unwrap();
        assert_eq!(mapa.tirar_curtas(&["103"], 0.4), (2, 1));
        let fica = mapa.objetos();
        assert_eq!(fica.len(), 1);
        assert_eq!(fica[0].aneis[0].last().unwrap().p(), [100.0, 20.0]);
    }

    #[test]
    fn pontas_encostadas_passam_a_um_vertice() {
        let reta = |x: f64, y: f64| vec![Vertice::em([x, y], 0), Vertice::em([x + 10.0, y], 0)];
        let ponte = |p: Ponto, q: Ponto| [Vertice::em(p, CURVA), Vertice::em(p, 0), Vertice::em(q, 0), Vertice::em(q, 0)];
        let perto = seguidas(reta(0.0, 0.0), Some(reta(9.0, 1.0)), ponte([10.0, 0.0], [9.0, 1.0]));
        assert_eq!(perto.iter().map(|v| v.p()).collect::<Vec<_>>(), [[0.0, 0.0], [9.5, 0.5], [19.0, 1.0]]);
        assert_eq!(seguidas(reta(0.0, 0.0), Some(reta(15.0, 0.0)), ponte([10.0, 0.0], [15.0, 0.0])).len(), 6);
    }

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
