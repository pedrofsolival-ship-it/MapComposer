//! Linhas com pontos ou riscos lidas aos pedaços: uma linha lisa e, encostados a ela, uns traços muito curtos.
//!
//! O desenho fica quase igual, mas o símbolo é outro: um muro com pontos não é um muro liso com borrões. Aqui
//! procura-se o símbolo que desenha a linha e os pedaços de uma vez, em toda a linha ou entre as quinas dela.

use std::sync::Arc;

use crate::conferir::{distancia, troco, Comparador};
use crate::emendar::AINDA_FALTA;
use crate::geometria::*;
use crate::mapa::{Peca, Vista};
use crate::omap::Tipo;
use crate::simbolos::Simbolo;

/// Maior tamanho de um pedaço e até onde pode estar da linha, em mm.
const PEDACO: f64 = 1.3;
const ENCOSTADO: f64 = 0.45;
/// Ângulo a partir do qual um vértice é uma quina.
const QUINA: f64 = 25.0;
const QUINAS: usize = 10;
/// Quantas versões de cada parte se ajustam à imagem antes de escolher.
const MELHORES: usize = 6;

impl Vista<'_> {
    /// Troca uma linha e os pedaços encostados a ela por linhas com símbolos, se o desenho não ficar pior.
    /// `familia`: primeiro o símbolo liso e depois os outros. Devolve a zona que mudou.
    pub(crate) fn juntar_pedacos(&mut self, i: usize, familia: &[&str], minimo: f64) -> Option<Caixa> {
        let peca = self.peca(i)?.clone();
        let anel = &peca.aneis[0];
        if peca.tipo != Tipo::Linha || anel.len() < 2 || volta_ao_inicio(anel) || peca.caixa.tamanho() > 1.5e6 {
            return None;
        }
        let soltos = self.pedacos(Some(i), &peca);
        if soltos.is_empty() && peca.simbolo.tem_meio() {
            return None;
        }
        let antigos: Vec<(usize, Arc<Peca>)> = soltos.iter().filter_map(|&k| Some((k, self.peca(k)?.clone()))).collect();
        let zona = antigos.iter().fold(peca.caixa, |c, (_, p)| c.unir(p.caixa)).alargar(self.mapa.mm);
        let janela = self.mapa.janela(zona)?;
        let total = |v: &Vista| v.erro(janela).iter().map(|&e| f64::from(e)).sum::<f64>();
        let antes = total(self);

        soltos.iter().for_each(|&k| { self.mudadas.insert(k, None); });
        let ja = self.novas.len();
        let feito = self.melhor_divisao(i, &peca, familia, minimo, !soltos.is_empty()).filter(|partes| partes.iter().any(|p| p.simbolo.tem_meio()));
        if let Some(partes) = feito {
            self.por(i, partes);
            // O que os símbolos não desenham era outra coisa.
            for (k, p) in &antigos {
                if Comparador::novo(self, None, None).custo(p).0 < -AINDA_FALTA * minimo {
                    self.mudadas.insert(*k, Some(p.clone()));
                }
            }
            let tirados = soltos.iter().filter(|k| self.peca(**k).is_none()).count();
            self.ajustar_partes(i, ja);
            // Cada objeto a menos vale tanto como a menor descida do erro que justifica uma alteração.
            let a_menos = tirados as f64 - (self.novas.len() - ja) as f64;
            if total(self) < antes + minimo * if tirados > 0 { a_menos.max(0.5) } else { a_menos - 1.0 } {
                return Some(zona);
            }
        }
        self.novas.truncate(ja);
        self.mudadas.insert(i, Some(peca));
        for (k, p) in antigos {
            self.mudadas.insert(k, Some(p));
        }
        None
    }

    /// Põe as partes de uma linha no mapa: a primeira no lugar do objeto dado e as outras como novas.
    pub(crate) fn por(&mut self, i: usize, partes: Vec<Peca>) {
        let mut partes = partes.into_iter().map(Arc::new);
        self.mudadas.insert(i, partes.next());
        self.novas.extend(partes);
    }

    /// Ajusta à imagem o objeto dado e os novos a partir de `ja`.
    pub(crate) fn ajustar_partes(&mut self, i: usize, ja: usize) {
        for _ in 0..2 {
            if let Some(nova) = self.peca(i).and_then(|p| self.ajustada(p, Some(i), 0.15)) {
                self.mudadas.insert(i, Some(Arc::new(nova)));
            }
            for n in ja..self.novas.len() {
                let esta = self.novas.remove(n);
                let nova = self.ajustada(&esta, None, 0.15).map_or(esta, Arc::new);
                self.novas.insert(n, nova);
            }
        }
    }

    /// Objetos muito pequenos da cor da linha, encostados a ela, exceto o indicado.
    pub(crate) fn pedacos(&self, i: Option<usize>, linha: &Peca) -> Vec<usize> {
        let mm = self.mapa.mm;
        let Some(janela) = self.mapa.janela(linha.caixa.alargar(PEDACO * mm)) else { return Vec::new() };
        let Some(cor) = linha.formas.first().map(|f| self.mapa.cores.de(f.cor)) else { return Vec::new() };
        let eixo = achatar(&linha.aneis[0]);
        let longe = |p: Ponto| eixo.windows(2).map(|w| ao_segmento(p, w[0], w[1])).fold(f64::INFINITY, f64::min);
        self.indices(janela).filter(|&k| Some(k) != i).filter(|&k| self.peca(k).is_some_and(|p| {
            let c = p.caixa.0;
            (c[2] - c[0]).max(c[3] - c[1]) < PEDACO * mm
                && p.formas.iter().all(|f| distancia(*self.mapa.cores.de(f.cor), *cor) < 40.0)
                && !p.formas.is_empty()
                && p.aneis.iter().flat_map(|a| achatar(a)).map(longe).fold(f64::INFINITY, f64::min) < ENCOSTADO * mm
        })).collect()
    }

    /// A melhor maneira de dividir a linha nas quinas e de escolher o símbolo de cada parte.
    fn melhor_divisao(&self, i: usize, peca: &Peca, familia: &[&str], minimo: f64, ajustar: bool) -> Option<Vec<Peca>> {
        let anel = &peca.aneis[0];
        let simbolos: Vec<(&str, &Arc<Simbolo>)> = familia.iter().filter_map(|&c| Some((c, self.mapa.conjunto.por_codigo.get(c)?))).collect();
        let nos = nos(anel);
        let ultimo = nos.len() - 1;
        let comparador = Comparador::novo(self, Some(i), None);
        // O melhor modo de chegar a cada nó: custo, nó anterior e a última parte.
        let mut ate: Vec<Option<(f64, usize, Peca)>> = vec![None; nos.len()];
        for b in 1..=ultimo {
            for a in 0..b {
                let antes = if a == 0 { 0.0 } else { ate[a].as_ref()?.0 };
                let parte = troco(anel, (nos[a], 0.0), (nos[b], 0.0));
                let versoes = versoes(&parte, 0.12 * self.mapa.mm);
                let mut melhores: Vec<(f64, Peca)> = simbolos.iter().flat_map(|(codigo, simbolo)| {
                    let lado = matches!(&***simbolo, Simbolo::Linha(l) if l.lado() != 0.0);
                    let linhas = versoes.iter().flat_map(move |v| [Some(v.clone()), lado.then(|| invertida(v))]).flatten();
                    linhas.map(|l| Peca::nova(&self.mapa.desenhador, (*codigo).into(), (*simbolo).clone(), Tipo::Linha, vec![l], 0.0))
                }).map(|p| (comparador.custo(&p).0, p)).collect();
                melhores.sort_by(|x, y| x.0.total_cmp(&y.0));
                // Os pedaços desviam a linha do sítio dela: os que ficam perto do melhor ajustam-se antes de comparar.
                if ajustar {
                    let limite = melhores[0].0 + 6.0 * minimo;
                    for (custo, p) in melhores.iter_mut().take(MELHORES).take_while(|m| m.0 < limite) {
                        if let Some(nova) = self.ajustada(p, Some(i), 0.15) {
                            (*custo, *p) = (comparador.custo(&nova).0, nova);
                        }
                    }
                }
                let Some((custo, nova)) = melhores.into_iter().min_by(|x, y| x.0.total_cmp(&y.0)) else { continue };
                let custo = antes + custo + 2.0 * minimo; // quanto menos partes, melhor
                if ate[b].as_ref().is_none_or(|m| custo < m.0) {
                    ate[b] = Some((custo, a, nova));
                }
            }
        }
        let (mut partes, mut b) = (Vec::new(), ultimo);
        while b > 0 {
            let (_, a, parte) = ate[b].take()?;
            partes.push(parte);
            b = a;
        }
        partes.reverse();
        Some(partes)
    }
}

/// As pontas da linha e as quinas dela, se não forem muitas.
fn nos(anel: &[Vertice]) -> Vec<usize> {
    let lista = lados(anel, false);
    let quinas: Vec<usize> = lista.windows(2).filter_map(|w| {
        let [antes, v] = [w[0], w[1]];
        let chega = menos(anel[v].p(), anel[if anel[antes].curvo() { v - 1 } else { antes }].p());
        let sai = menos(anel[v + 1].p(), anel[v].p());
        (escalar(chega, sai) < QUINA.to_radians().cos() * norma(chega) * norma(sai)).then_some(v)
    }).collect();
    let meio = if quinas.len() > QUINAS { Vec::new() } else { quinas };
    [0].into_iter().chain(meio).chain([anel.len() - 1]).collect()
}

/// A mesma linha, tal como está e com lados direitos entre as quinas, e com a contagem dos símbolos a recomeçar onde
/// está marcado, em todas as quinas ou em nenhum sítio.
fn versoes(anel: &Anel, folga: f64) -> Vec<Anel> {
    let nos = nos(anel);
    let marcada = |anel: &Anel, onde: &[usize]| -> Anel {
        anel.iter().enumerate().map(|(k, v)| Vertice { marca: v.marca & !TRACO | if onde.contains(&k) { TRACO } else { 0 }, ..*v }).collect()
    };
    let marcados: Vec<usize> = (0..anel.len()).filter(|&k| anel[k].marca & TRACO != 0).collect();
    let meio = &nos[1..nos.len() - 1];
    let mut saida = vec![marcada(anel, &[])];
    if !meio.is_empty() {
        saida.push(marcada(anel, meio));
    }
    if !marcados.is_empty() && marcados != meio {
        saida.push(anel.clone());
    }
    // Os pontos que faltavam puxavam a linha para eles.
    let torta = nos.windows(2).any(|w| w[1] - w[0] > 1);
    let direita = nos.windows(2).all(|w| achatar(&anel[w[0]..=w[1]]).iter().all(|&p| ao_segmento(p, anel[w[0]].p(), anel[w[1]].p()) < folga));
    if torta && direita {
        let cantos: Anel = nos.iter().map(|&k| Vertice::em(anel[k].p(), 0)).collect();
        let entre: Vec<usize> = (1..cantos.len() - 1).collect();
        saida.push(marcada(&cantos, &[]));
        if !entre.is_empty() {
            saida.push(marcada(&cantos, &entre));
        }
    }
    saida
}

#[cfg(test)]
mod testes {
    use std::collections::HashMap;

    use super::*;
    use crate::conferir::Norma;
    use crate::mapa::{Imagem, Mapa};
    use crate::omap::Objeto;
    use crate::simbolos::{Conjunto, Meio, SimboloLinha, SimboloPonto};

    fn linha(codigo: &str, p: &[Ponto]) -> Objeto {
        Objeto { codigo: codigo.into(), tipo: Tipo::Linha, aneis: vec![p.iter().map(|&p| Vertice::em(p, 0)).collect()], angulo: 0.0 }
    }

    /// Os objetos que ficam depois de conferir os dados com a imagem dos certos.
    fn conferidos(certos: &[Objeto], lidos: &[Objeto]) -> Vec<Objeto> {
        let ponto = SimboloPonto { raio: 300.0, cor: Some(0), ..Default::default() };
        let com_pontos = SimboloLinha { cor: Some(0), largura: 210.0, meio: Some(Meio { ponto, passo: 3750.0, fim: 1875.0, sempre: true }), ..Default::default() };
        let liso = SimboloLinha { cor: Some(0), largura: 210.0, ..Default::default() };
        let por_codigo = HashMap::from([("513.1", com_pontos), ("513.7", liso)].map(|(c, s)| (c.to_string(), Arc::new(Simbolo::Linha(s)))));
        let conjunto = Arc::new(Conjunto { por_codigo, cores: [(0, [0; 3])].into(), nomes_das_cores: HashMap::new() });
        let branca = || Imagem { largura: 120, altura: 90, rgb: vec![[255; 3]; 120 * 90] };
        let imagem = Mapa::novo(branca(), None, conjunto.clone(), certos, 495.3).unwrap().desenhar();
        let mut mapa = Mapa::novo(imagem, None, conjunto, lidos, 495.3).unwrap();
        let norma = Norma { com_pontos: vec![vec!["513.7", "513.1"]], ..Default::default() };
        mapa.conferir(&norma, &|_| false);
        mapa.objetos()
    }

    #[test]
    fn um_muro_com_um_ponto_em_cada_lado_e_um_so_objeto() {
        let muro = [[20.0, 20.0], [70.0, 20.0], [70.0, 70.0]];
        let mut certo = linha("513.1", &muro);
        certo.aneis[0][1].marca = TRACO;
        // Lido como um muro liso com quatro bocados à volta do sítio dos pontos.
        let lidos = [
            linha("513.7", &muro), linha("513.7", &[[41.0, 16.0], [49.0, 16.0]]), linha("513.7", &[[41.0, 24.0], [49.0, 24.0]]),
            linha("513.7", &[[66.0, 41.0], [66.0, 49.0]]), linha("513.7", &[[74.0, 41.0], [74.0, 49.0]]),
        ];
        let feito = conferidos(&[certo], &lidos);
        assert_eq!(feito.iter().map(|o| o.codigo.as_str()).collect::<Vec<_>>(), ["513.1"], "{feito:?}");
        assert!(feito[0].aneis[0][1].marca & TRACO != 0);
    }

    #[test]
    fn um_muro_liso_continua_liso() {
        let certos = [linha("513.7", &[[20.0, 20.0], [70.0, 20.0], [70.0, 70.0]]), linha("513.7", &[[45.0, 20.0], [45.0, 32.0]])];
        let feito = conferidos(&certos, &certos);
        assert_eq!(feito.iter().map(|o| o.codigo.as_str()).collect::<Vec<_>>(), ["513.7", "513.7"]);
    }
}
