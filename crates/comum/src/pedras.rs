//! O falso correto: um muro com bolas lido como um muro simples com pedras no lugar das bolas, ou uma torre lida como
//! uma pedra com uma cruz por cima. O desenho fica igual, mas nenhum cartógrafo poria ali uma pedra.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rayon::prelude::*;

use crate::conferir::{Norma, GANHO};
use crate::geometria::*;
use crate::mapa::{Mapa, Peca, Vista};
use crate::omap::Tipo;
use crate::refino::Fixo;
use crate::regras::absurdos;
use crate::simbolos::Simbolo;

/// Quanto vale não ter uma pedra em cima de um muro ou de outra pedra, em objetos a menos.
const FALSO: f64 = 2.0;
/// Até que distância da pedra, em mm, acaba um muro que ela tapa em parte.
const ENCOSTADO: f64 = 0.3;
/// Até este comprimento, em mm, um muro com uma só bola tem-na a meio.
const CURTO: f64 = 2.5;
/// Raio, em mm, dentro do qual o que é preto pode ser parte de um só símbolo.
const SIMBOLO: f64 = 1.5;
/// Comprimento, em mm, abaixo do qual não há muros com bolas.
const MINIMO: f64 = 1.0;
const RONDAS: usize = 3;

/// O que muda no mapa por causa de uma pedra.
struct Troca {
    ganho: f64,
    mudadas: HashMap<usize, Option<Arc<Peca>>>,
}

impl Mapa {
    /// Troca as pedras que estão em cima de muros, ou umas nas outras, pelo símbolo que desenha tudo de uma vez.
    /// Devolve os objetos mudados.
    pub fn pedras_em_muros(&mut self, norma: &Norma, fixo: &Fixo) -> HashSet<usize> {
        let mut mudados = HashSet::new();
        for _ in 0..RONDAS {
            let pedras: Vec<usize> = (0..self.pecas.len())
                .filter(|&i| self.pecas[i].as_ref().is_some_and(|p| norma.pedras.contains(&&*p.codigo) && p.tipo == Tipo::Ponto && !fixo(p))).collect();
            let mut trocas: Vec<Troca> = pedras.par_iter().filter_map(|&i| self.vista().sem_falsa_pedra(i, norma, fixo)).collect();
            trocas.sort_by(|a, b| b.ganho.total_cmp(&a.ganho));
            let mut usadas = HashSet::new();
            for t in trocas {
                if t.mudadas.keys().any(|i| usadas.contains(i)) {
                    continue;
                }
                usadas.extend(t.mudadas.keys().copied());
                for (i, nova) in t.mudadas {
                    if nova.is_some() { mudados.insert(i) } else { mudados.remove(&i) };
                    self.trocar(i, nova.map(|p| (*p).clone()));
                }
            }
            if usadas.is_empty() {
                break;
            }
        }
        mudados
    }
}

impl Vista<'_> {
    fn sem_falsa_pedra(&self, i: usize, norma_do_mapa: &Norma, fixo: &Fixo) -> Option<Troca> {
        let pedra = self.peca(i)?.clone();
        let (mapa, mm, c) = (self.mapa, self.mapa.mm, pedra.aneis[0][0].p());
        let cor = pedra.formas.first()?.cor;
        let raio = pedra.caixa.tamanho().sqrt() / 2.0;
        let em_volta = mapa.janela(Caixa::de([c]).alargar(SIMBOLO * mm))?;
        let pretas: Vec<(usize, Arc<Peca>)> = self.indices(em_volta).filter(|&k| k != i).filter_map(|k| Some((k, self.peca(k)?.clone())))
            .filter(|(_, p)| p.tipo != Tipo::Area && !fixo(p) && !p.formas.is_empty() && p.formas.iter().all(|f| f.cor == cor)).collect();
        let familia = |p: &Peca| norma_do_mapa.com_pontos.iter().find(|f| f.contains(&&*p.codigo));
        let muros: Vec<(usize, Anel, &Vec<&'static str>)> = pretas.iter().filter_map(|(k, p)| {
            let anel = p.aneis.first().filter(|a| p.tipo == Tipo::Linha && a.len() > 1)?;
            let perto = achatar(anel).windows(2).any(|w| ao_segmento(c, w[0], w[1]) < raio + ENCOSTADO * mm);
            Some((*k, anel.clone(), familia(p).filter(|_| perto)?))
        }).collect();
        let dentro: Vec<usize> = pretas.iter().filter(|(_, p)| {
            let d = |x: f64, y: f64| norma(menos([x, y], c));
            let b = p.caixa.0;
            d(b[0], b[1]).max(d(b[0], b[3])).max(d(b[2], b[1])).max(d(b[2], b[3])) < 1.42 * SIMBOLO * mm
        }).map(|p| p.0).collect();
        let sobreposta = pretas.iter().any(|(_, p)| norma_do_mapa.pedras.contains(&&*p.codigo) && norma(menos(p.caixa.centro(), c)) < raio);
        if muros.is_empty() && !sobreposta {
            return None;
        }

        // Cada solução: o que se tira e o que fica no lugar da pedra.
        let mut solucoes: Vec<(Vec<usize>, Option<Peca>)> = vec![(vec![], None)];
        for codigo in norma_do_mapa.pontos.iter().chain(&norma_do_mapa.inteiros) {
            if let Some(s) = mapa.conjunto.por_codigo.get(*codigo).filter(|_| !dentro.is_empty() && *codigo != &*pedra.codigo) {
                solucoes.push((dentro.clone(), Some(Peca::nova(&mapa.desenhador, (*codigo).into(), s.clone(), Tipo::Ponto, vec![vec![Vertice::em(c, 0)]], 0.0))));
            }
        }
        for (tirados, anel, familia) in caminhos(&muros, c, raio + ENCOSTADO * mm, CURTO * mm) {
            if achatar(&anel).windows(2).map(|w| norma(menos(w[1], w[0]))).sum::<f64>() < MINIMO * mm {
                continue;
            }
            for codigo in &familia[1..] {
                let Some(s) = mapa.conjunto.por_codigo.get(*codigo) else { continue };
                let lado = matches!(&**s, Simbolo::Linha(l) if l.lado() != 0.0);
                for a in std::iter::once(anel.clone()).chain(lado.then(|| invertida(&anel))) {
                    solucoes.push((tirados.clone(), Some(Peca::nova(&mapa.desenhador, (*codigo).into(), s.clone(), Tipo::Linha, vec![a], 0.0))));
                }
            }
        }

        // Todas se comparam na mesma janela: a que abrange o que cada uma tira e põe.
        let caixa = pretas.iter().filter(|p| solucoes.iter().any(|s| s.0.contains(&p.0))).map(|p| p.1.caixa)
            .chain(solucoes.iter().filter_map(|s| Some(s.1.as_ref()?.caixa))).fold(pedra.caixa, |a, b| a.unir(b)).alargar(0.5 * mm);
        let janela = mapa.janela(caixa)?;
        let total = |v: &Vista| v.erro(janela).iter().map(|&e| f64::from(e)).sum::<f64>();
        let minimo = GANHO * (mm / 11.8).powi(2);
        let antes = total(self) + FALSO * minimo;
        solucoes.into_iter().filter_map(|(tirados, nova)| {
            let mut v = mapa.vista();
            v.mudadas = self.mudadas.clone();
            tirados.iter().for_each(|&k| { v.mudadas.insert(k, None); });
            v.mudadas.insert(i, None);
            let certa = nova.map(|p| v.ajustada(&p, None, 0.25).unwrap_or(p));
            let objetos = tirados.len() as f64 + 1.0 - f64::from(u8::from(certa.is_some()));
            v.mudadas.insert(i, certa.map(Arc::new));
            let sentido = |v: &Vista| tirados.iter().chain([&i]).filter_map(|&k| v.peca(k)).map(|p| absurdos(p, mm)).sum::<usize>() as f64;
            let ganho = antes + minimo * (objetos + sentido(self) - sentido(&v)) - total(&v);
            Some(Troca { ganho, mudadas: v.mudadas }).filter(|t| t.ganho > 0.0)
        }).max_by(|a, b| a.ganho.total_cmp(&b.ganho))
    }
}

/// As linhas que passam pela pedra: cada muro que lhe toca, o muro com a outra metade dele do lado de lá, se for curto,
/// e os dois muros que saem dela para lados opostos.
fn caminhos<'a>(muros: &[(usize, Anel, &'a Vec<&'static str>)], c: Ponto, alcance: f64, curto: f64) -> Vec<(Vec<usize>, Anel, &'a Vec<&'static str>)> {
    let mut saida = Vec::new();
    // Cada muro visto da pedra: da ponta mais longe até à que a pedra tapa.
    let mut chegam = Vec::new();
    for (k, anel, f) in muros {
        saida.push((vec![*k], anel.clone(), *f));
        let (a, b) = (norma(menos(anel[0].p(), c)), norma(menos(anel[anel.len() - 1].p(), c)));
        if a.min(b) < alcance {
            chegam.push((*k, if b < a { anel.clone() } else { invertida(anel) }, *f));
        }
    }
    for (n, (k, anel, f)) in chegam.iter().enumerate() {
        let longe = anel[0].p();
        if anel.len() == 2 && norma(menos(longe, c)) < curto / 2.0 {
            saida.push((vec![*k], vec![Vertice::em(longe, 0), Vertice::em(menos(vezes(c, 2.0), longe), 0)], *f));
        }
        for (k2, outro, f2) in &chegam[n + 1..] {
            let (u, v) = (unitario(menos(c, longe)), unitario(menos(outro[0].p(), c)));
            if f != f2 || escalar(u, v) < 0.5 {
                continue;
            }
            let resto = invertida(outro);
            // Se os dois forem direitos e alinhados, as pontas que a pedra tapava não fazem falta.
            let direita = anel.len() == 2 && resto.len() == 2 && escalar(u, v) > 0.97;
            let junta = if direita { vec![anel[0], resto[1]] } else {
                anel[..anel.len() - 1].iter().copied().chain([Vertice::em(c, 0)]).chain(resto[1..].iter().copied()).collect()
            };
            saida.push((vec![*k, *k2], junta, *f));
        }
    }
    saida
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::mapa::Imagem;
    use crate::omap::Objeto;
    use crate::simbolos::{Conjunto, Meio, SimboloLinha, SimboloPonto};

    fn objeto(codigo: &str, p: &[Ponto]) -> Objeto {
        let tipo = if p.len() > 1 { Tipo::Linha } else { Tipo::Ponto };
        Objeto { codigo: codigo.into(), tipo, aneis: vec![p.iter().map(|&p| Vertice::em(p, 0)).collect()], angulo: 0.0 }
    }

    /// Os símbolos que ficam depois de tirar as falsas pedras, com a imagem dos objetos certos.
    fn ficam(certos: &[Objeto], lidos: &[Objeto]) -> Vec<String> {
        let ponto = |raio| SimboloPonto { raio, cor: Some(0), ..Default::default() };
        let muro = |meio| Simbolo::Linha(SimboloLinha { cor: Some(0), largura: 210.0, meio, ..Default::default() });
        let bolas = Meio { ponto: ponto(300.0), passo: 3750.0, fim: 1875.0, sempre: true };
        let simbolos = [
            ("513.7", muro(None)), ("513.1", muro(Some(bolas))), ("204", Simbolo::Ponto(ponto(300.0))), ("205", Simbolo::Ponto(ponto(450.0))),
        ];
        let por_codigo = simbolos.map(|(c, s)| (c.to_string(), Arc::new(s))).into();
        let conjunto = Arc::new(Conjunto { por_codigo, cores: [(0, [0; 3])].into(), nomes_das_cores: HashMap::new() });
        let branca = || Imagem { largura: 200, altura: 120, rgb: vec![[255; 3]; 200 * 120] };
        let imagem = Mapa::novo(branca(), None, conjunto.clone(), certos, 300.0).unwrap().desenhar();
        let mut mapa = Mapa::novo(imagem, None, conjunto, lidos, 300.0).unwrap();
        let norma = Norma { com_pontos: vec![vec!["513.7", "513.1"]], pontos: vec!["204", "205"], pedras: vec!["204", "205"], ..Default::default() };
        mapa.pedras_em_muros(&norma, &|_| false);
        let mut codigos: Vec<String> = mapa.objetos().into_iter().map(|o| o.codigo).collect();
        codigos.sort();
        codigos
    }

    #[test]
    fn uma_pedra_entre_dois_bocados_de_muro_e_um_muro_com_uma_bola() {
        let certo = [objeto("513.1", &[[80.0, 50.0], [100.0, 60.0]])];
        let pedra = objeto("204", &[[90.0, 55.0]]);
        let bocados = [objeto("513.7", &[[80.0, 50.0], [87.0, 53.5]]), objeto("513.7", &[[93.0, 56.5], [100.0, 60.0]]), pedra.clone()];
        assert_eq!(ficam(&certo, &bocados), ["513.1"]);
        let metade = [objeto("513.7", &[[80.0, 50.0], [90.0, 55.0]]), pedra];
        assert_eq!(ficam(&certo, &metade), ["513.1"]);
    }

    #[test]
    fn uma_pedra_dentro_de_outra_nao_fica() {
        assert_eq!(ficam(&[objeto("205", &[[90.0, 55.0]])], &[objeto("205", &[[90.0, 55.0]]), objeto("204", &[[91.0, 55.0]])]), ["205"]);
    }

    #[test]
    fn uma_pedra_ao_lado_de_um_muro_continua_a_ser_uma_pedra() {
        let certos = [objeto("513.7", &[[60.0, 50.0], [140.0, 50.0]]), objeto("204", &[[90.0, 62.0]])];
        assert_eq!(ficam(&certos, &certos), ["204", "513.7"]);
    }
}
