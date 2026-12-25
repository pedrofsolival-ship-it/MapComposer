//! Junção das partes da mesma linha: uma curva de nível tapada por uma árvore, ou acertada aos bocados, continua a
//! ser um só objeto no mapa, ainda que o desenho das partes fique igual.

use std::collections::HashSet;
use std::sync::Arc;

use crate::conferir::GANHO;
use crate::geometria::*;
use crate::mapa::{Mapa, Peca};
use crate::omap::Tipo;

/// Até que distância, em mm, uma linha pode estar interrompida.
const ALCANCE: f64 = 1.8;
/// Até esta distância, em mm, as pontas tocam-se: só conta a viragem entre as duas linhas.
const TOCAM: f64 = 0.25;
/// Maior viragem, em graus, entre cada linha e o que as liga, e entre duas linhas que se tocam.
const VIRAGEM: f64 = 35.0;
const QUINA: f64 = 60.0;

/// Duas pontas que podem ser o mesmo sítio de uma linha: em cada uma, o objeto e se a ponta é o fim dele.
type Par = (f64, [(usize, bool); 2]);

impl Mapa {
    /// Une as linhas dos símbolos dados que continuam umas nas outras. Devolve os objetos mudados.
    pub fn unir(&mut self, codigos: &[&str]) -> HashSet<usize> {
        let mut mudados = HashSet::new();
        // Cada união pode dar lugar a outra; as que não serviram não voltam a servir.
        let mut recusados: HashSet<[(usize, bool); 2]> = HashSet::new();
        loop {
            let mut pares = self.pares(codigos);
            pares.retain(|p| !recusados.contains(&p.1));
            pares.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let mut usadas = HashSet::new();
            let mut unidas = 0;
            for (_, par) in pares {
                let [(i, _), (k, _)] = par;
                if usadas.contains(&i) || usadas.contains(&k) {
                    continue;
                }
                match self.unida(par) {
                    Some(nova) => {
                        usadas.extend([i, k]);
                        // Os índices voltam a ser outros objetos: o que se recusou deles pode agora servir.
                        recusados.retain(|p| p.iter().all(|e| e.0 != i && e.0 != k));
                        self.trocar(i, Some(nova));
                        self.trocar(k, None);
                        mudados.insert(i);
                        mudados.remove(&k);
                        unidas += 1;
                    }
                    None => {
                        recusados.insert(par);
                    }
                }
            }
            if unidas == 0 {
                return mudados;
            }
        }
    }

    fn pares(&self, codigos: &[&str]) -> Vec<Par> {
        let mut pontas: Vec<((usize, bool), Ponto, Ponto)> = Vec::new();
        for (i, p) in self.pecas.iter().enumerate().filter_map(|(i, p)| Some((i, p.as_ref()?))) {
            if p.tipo != Tipo::Linha || !codigos.contains(&&*p.codigo) || p.simbolo.tem_meio() {
                continue;
            }
            let a = achatar(&p.aneis[0]);
            let n = a.len();
            if n > 1 && norma(menos(a[0], a[n - 1])) > 0.0 {
                pontas.push(((i, false), a[0], unitario(menos(a[0], a[1]))));
                pontas.push(((i, true), a[n - 1], unitario(menos(a[n - 1], a[n - 2]))));
            }
        }
        let (viragem, quina) = (VIRAGEM.to_radians().cos(), QUINA.to_radians().cos());
        let mut saida = Vec::new();
        for (n, &(a, p, sai)) in pontas.iter().enumerate() {
            for &(b, q, entra) in &pontas[n + 1..] {
                let (entre, d) = (menos(q, p), norma(menos(q, p)));
                let mesmo = a.0 == b.0 || self.pecas[a.0].as_ref().unwrap().codigo != self.pecas[b.0].as_ref().unwrap().codigo;
                if mesmo || d > ALCANCE * self.mm {
                    continue;
                }
                let continua = escalar(sai, vezes(entra, -1.0));
                let bem = if d < TOCAM * self.mm { continua > quina } else {
                    let u = unitario(entre);
                    escalar(sai, u) > viragem && escalar(entra, vezes(u, -1.0)) > viragem
                };
                if bem {
                    saida.push((d + (1.0 - continua) * self.mm, [a, b]));
                }
            }
        }
        saida
    }

    /// As duas linhas numa só, se a imagem não se opuser.
    fn unida(&self, [(i, fim_i), (k, fim_k)]: [(usize, bool); 2]) -> Option<Peca> {
        let (primeira, segunda) = (self.pecas[i].as_ref()?, self.pecas[k].as_ref()?);
        let a = if fim_i { primeira.aneis[0].clone() } else { invertida(&primeira.aneis[0]) };
        let b = if fim_k { invertida(&segunda.aneis[0]) } else { segunda.aneis[0].clone() };
        let (n, m) = (a.len(), b.len());
        // As pontas podem ter-se acertado ao que as tapa: também se experimenta sem elas.
        let curva_a = n > 3 && a[n - 4].marca & CURVA != 0;
        let sem_a = n > 2 && !curva_a;
        let sem_b = m > 2 && b[0].marca & CURVA == 0;
        let perto = Caixa::de(a[n.saturating_sub(4)..].iter().chain(&b[..m.min(4)]).map(|v| v.p())).alargar(self.mm);
        let janela = self.janela(perto)?;
        let mut vista = self.vista();
        let total = |v: &crate::mapa::Vista| v.erro(janela).iter().map(|&e| f64::from(e)).sum::<f64>();
        let antes = total(&vista);
        vista.mudadas.insert(k, None);
        let mut melhor: Option<(f64, Peca)> = None;
        for (tira_a, tira_b) in [(false, true), (true, false), (true, true), (false, false)] {
            if tira_a && !sem_a || tira_b && !sem_b {
                continue;
            }
            let mut anel = a[..n - usize::from(tira_a)].to_vec();
            let resto = &b[usize::from(tira_b)..];
            let repetido = anel[anel.len() - 1].p() == resto[0].p();
            if repetido {
                anel.pop();
            }
            anel.extend_from_slice(resto);
            if anel.len() < 2 {
                continue;
            }
            let nova = primeira.com_aneis(&self.desenhador, vec![anel]);
            vista.mudadas.insert(i, Some(Arc::new(nova.clone())));
            let custo = total(&vista);
            if melhor.as_ref().is_none_or(|m| custo < m.0 - 0.01) {
                melhor = Some((custo, nova));
            }
        }
        // Um objeto a menos vale tanto como a menor descida do erro que justifica uma alteração.
        melhor.filter(|m| m.0 < antes + GANHO).map(|m| m.1)
    }
}

#[cfg(test)]
mod testes {
    use std::collections::HashMap;

    use super::*;
    use crate::mapa::Imagem;
    use crate::omap::Objeto;
    use crate::simbolos::{Conjunto, Simbolo, SimboloLinha, SimboloPonto};

    fn objeto(codigo: &str, p: &[Ponto]) -> Objeto {
        let tipo = if p.len() > 1 { Tipo::Linha } else { Tipo::Ponto };
        Objeto { codigo: codigo.into(), tipo, aneis: vec![p.iter().map(|&p| Vertice::em(p, 0)).collect()], angulo: 0.0 }
    }

    /// Quantas curvas ficam depois de unir as lidas, com a imagem dos objetos certos.
    fn ficam(certos: &[Objeto], lidos: &[Objeto]) -> usize {
        let curva = Simbolo::Linha(SimboloLinha { cor: Some(1), largura: 210.0, ..Default::default() });
        let arvore = Simbolo::Ponto(SimboloPonto { raio: 500.0, cor: Some(0), ..Default::default() });
        let por_codigo = HashMap::from([("101", curva), ("417", arvore)].map(|(c, s)| (c.to_string(), Arc::new(s))));
        let conjunto = Arc::new(Conjunto { por_codigo, cores: [(0, [0, 160, 0]), (1, [180, 90, 0])].into(), nomes_das_cores: HashMap::new() });
        let branca = || Imagem { largura: 200, altura: 120, rgb: vec![[255; 3]; 200 * 120] };
        let imagem = Mapa::novo(branca(), None, conjunto.clone(), certos, 495.3).unwrap().desenhar();
        let mut mapa = Mapa::novo(imagem, None, conjunto, lidos, 495.3).unwrap();
        mapa.unir(&["101"]);
        mapa.objetos().iter().filter(|o| o.codigo == "101").count()
    }

    #[test]
    fn uma_curva_continua_por_baixo_de_uma_arvore() {
        let arvore = objeto("417", &[[100.0, 40.0]]);
        let certos = [objeto("101", &[[20.0, 40.0], [180.0, 40.0]]), arvore.clone()];
        let lidos = [objeto("101", &[[20.0, 40.0], [93.0, 40.0]]), objeto("101", &[[180.0, 40.0], [107.0, 40.0]]), arvore];
        assert_eq!(ficam(&certos, &lidos), 1);
    }

    #[test]
    fn uma_falha_que_se_ve_continua_a_ser_uma_falha() {
        let lidos = [objeto("101", &[[20.0, 40.0], [90.0, 40.0]]), objeto("101", &[[110.0, 40.0], [180.0, 40.0]])];
        assert_eq!(ficam(&lidos, &lidos), 2);
    }

    #[test]
    fn tres_partes_seguidas_sao_uma_so_curva() {
        let certos = [objeto("101", &[[20.0, 40.0], [80.0, 40.0], [130.0, 60.0], [180.0, 100.0]])];
        let lidos = [
            objeto("101", &[[80.0, 40.0], [20.0, 40.0]]), objeto("101", &[[80.0, 40.0], [130.0, 60.0]]),
            objeto("101", &[[180.0, 100.0], [131.0, 60.8]]),
        ];
        assert_eq!(ficam(&certos, &lidos), 1);
    }
}
