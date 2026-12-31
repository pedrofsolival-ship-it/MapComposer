//! Junção das partes da mesma linha: uma curva de nível tapada por uma árvore, ou acertada aos bocados, continua a
//! ser um só objeto no mapa, ainda que o desenho das partes fique igual.

use std::collections::HashSet;
use std::sync::Arc;

use crate::conferir::GANHO;
use crate::desenho::{com_ponto_de_traco, falhas_em};
use crate::geometria::*;
use crate::mapa::{Mapa, Peca};
use crate::omap::Tipo;
use crate::simbolos::Simbolo;

/// Até que distância, em mm, uma linha pode estar interrompida.
const ALCANCE: f64 = 1.8;
/// Até esta distância, em mm, as pontas tocam-se: só conta a viragem entre as duas linhas.
const TOCAM: f64 = 0.25;
/// Maior viragem, em graus, entre cada linha e o que as liga, e entre duas linhas que se tocam.
const VIRAGEM: f64 = 35.0;
const QUINA: f64 = 60.0;
/// Maior falha, em mm, entre dois traços da mesma linha tracejada.
const FALHA: f64 = 0.6;
/// Área errada, em mm2, que se aceita para que dois traços sejam a mesma linha: as falhas do símbolo não têm todas o
/// tamanho das da imagem.
const DEFEITO: f64 = 0.022;
/// Distância, em mm, a que as pontas de dois troços se tocam.
const ENCOSTADAS: f64 = 0.12;

/// Duas pontas que podem ser o mesmo sítio de uma linha: em cada uma, o objeto e se a ponta é o fim dele.
type Par = (f64, [(usize, bool); 2]);

impl Mapa {
    /// Une as linhas dos símbolos dados que continuam umas nas outras. Devolve os objetos mudados.
    pub fn unir(&mut self, codigos: &[&str]) -> HashSet<usize> {
        self.unir_com(codigos, f64::INFINITY, TOCAM * self.mm, &|m, par| m.unida(par))
    }

    /// Une os traços soltos da mesma linha tracejada: ficam um só objeto, com pontos de traço que põem cada falha onde
    /// a imagem a tem. Devolve os objetos mudados.
    pub fn unir_tracos(&mut self, codigos: &[&str]) -> HashSet<usize> {
        self.unir_com(codigos, FALHA * self.mm, TOCAM * self.mm, &|m, par| m.tracejada(par, DEFEITO * m.mm * m.mm))
    }

    /// O mesmo, com outros limites: a maior falha e a distância a que as pontas se tocam, em píxeis, e a área errada que
    /// se aceita, em píxeis quadrados.
    pub fn unir_tracos_ate(&mut self, codigos: &[&str], falha: f64, tocam: f64, defeito: f64) -> HashSet<usize> {
        self.unir_com(codigos, falha, tocam, &|m, par| m.tracejada(par, defeito))
    }

    fn unir_com(&mut self, codigos: &[&str], alcance: f64, tocam: f64, juntar: &dyn Fn(&Mapa, [(usize, bool); 2]) -> Option<Peca>) -> HashSet<usize> {
        let mut mudados = HashSet::new();
        // Cada união pode dar lugar a outra; as que não serviram não voltam a servir.
        let mut recusados: HashSet<[(usize, bool); 2]> = HashSet::new();
        loop {
            let mut pares = self.pares(codigos, tocam);
            pares.retain(|p| p.0 < alcance && !recusados.contains(&p.1));
            pares.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let mut usadas = HashSet::new();
            let mut unidas = 0;
            for (_, par) in pares {
                let [(i, _), (k, _)] = par;
                if usadas.contains(&i) || usadas.contains(&k) {
                    continue;
                }
                match juntar(self, par) {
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

    fn pares(&self, codigos: &[&str], tocam: f64) -> Vec<Par> {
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
                let bem = if d < tocam { continua > quina } else {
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

    /// Dois troços tracejados num só, com a falha entre eles no sítio.
    fn tracejada(&self, [(i, fim_i), (k, fim_k)]: [(usize, bool); 2], defeito: f64) -> Option<Peca> {
        let (primeira, segunda) = (self.pecas[i].as_ref()?, self.pecas[k].as_ref()?);
        let Simbolo::Linha(l) = &*primeira.simbolo else { return None };
        let (traco, falha) = l.tracejado.map(|t| (t.traco * self.mm / 1000.0, t.falha * self.mm / 1000.0))?;
        let a = if fim_i { primeira.aneis[0].clone() } else { invertida(&primeira.aneis[0]) };
        let b = if fim_k { invertida(&segunda.aneis[0]) } else { segunda.aneis[0].clone() };
        let comprimento = |a: &[Vertice]| achatar(a).windows(2).map(|s| norma(menos(s[1], s[0]))).sum::<f64>();
        let (ca, cb) = (comprimento(&a), comprimento(&b));
        let entre = norma(menos(b[0].p(), a[a.len() - 1].p()));
        let janela = self.janela(primeira.caixa.unir(segunda.caixa).alargar(self.mm))?;
        let mut vista = self.vista();
        let total = |v: &crate::mapa::Vista| v.erro(janela).iter().map(|&e| f64::from(e)).sum::<f64>();
        let antes = total(&vista);
        vista.mudadas.insert(k, None);
        let mut inteiro = a.clone();
        inteiro.extend_from_slice(&b);
        let ultimo = |anel: &[Vertice]| anel.iter().rposition(|v| v.marca & TRACO != 0).map(|i| comprimento(&anel[i..]));
        let (ta, tb) = (ultimo(&a), ultimo(&invertida(&b)));
        let (ma, mb) = (meio_do_traco(ca, ta, traco, falha), meio_do_traco(cb, tb, traco, falha));
        let mut melhor: Option<(f64, Peca)> = None;
        // Com o ponto à mesma distância dos dois lados, a falha fica mesmo a meio.
        // Encostadas, podem ser duas metades do mesmo traço, sem falha nenhuma.
        let encostadas = (entre < ENCOSTADAS * self.mm).then_some(0.0);
        for limite in [f64::INFINITY, ma.min(mb)].into_iter().chain(encostadas) {
            let mut anel = inteiro.clone();
            for d in pontos_ate(cb, tb, traco, falha, mb.min(limite)).into_iter().rev() {
                anel = com_ponto_de_traco(&anel, ca + entre + d);
            }
            for d in pontos_ate(ca, ta, traco, falha, ma.min(limite)) {
                anel = com_ponto_de_traco(&anel, ca - d);
            }
            let nova = primeira.com_aneis(&self.desenhador, vec![anel]);
            let nova = vista.ajustada(&nova, Some(i), 0.1).unwrap_or(nova);
            vista.mudadas.insert(i, Some(Arc::new(nova.clone())));
            let custo = total(&vista);
            if melhor.as_ref().is_none_or(|m| custo < m.0 - 0.01) {
                melhor = Some((custo, nova));
            }
        }
        melhor.filter(|m| m.0 < antes + defeito).map(|m| m.1)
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

/// Quantas falhas desenha o símbolo entre a ponta de uma linha e o último ponto de traço dela (ou a outra ponta).
fn falhas_na_ponta(total: f64, ultimo: Option<f64>, traco: f64, falha: f64) -> f64 {
    ultimo.map_or_else(|| falhas_em(total, traco, falha, false), |d| ((d - 0.5 * traco) / (traco + falha)).round().max(0.0))
}

/// A que distância da ponta se põe o ponto de traço: a meio traço do símbolo ou, num traço curto, ao meio dele, para
/// que o mesmo ponto sirva as duas falhas.
fn meio_do_traco(total: f64, ultimo: Option<f64>, traco: f64, falha: f64) -> f64 {
    if falhas_na_ponta(total, ultimo, traco, falha) > 0.0 { 0.5 * traco } else { (0.5 * traco).min(ultimo.unwrap_or(0.5 * total)) }
}

/// Os pontos de traço a acrescentar, contados da ponta: o primeiro a `inicio` e, num traço comprido, os que forem
/// precisos para que o símbolo não lhe abra falhas.
fn pontos_ate(total: f64, ultimo: Option<f64>, traco: f64, falha: f64, inicio: f64) -> Vec<f64> {
    let passo = 0.45 * (traco + falha);
    let (fim, folga) = ultimo.map_or((total, 0.5 * traco + passo), |d| (d, passo));
    let mut pontos = if ultimo.is_some_and(|d| inicio > d - 0.5) { vec![] } else { vec![inicio] };
    if falhas_na_ponta(total, ultimo, traco, falha) == 0.0 {
        while let Some(&d) = pontos.last().filter(|&&d| fim - d > folga) {
            pontos.push(d + passo);
        }
    } else if inicio < 0.5 * traco {
        pontos.push(0.5 * traco);
    }
    pontos
}

#[cfg(test)]
mod testes {
    use std::collections::HashMap;

    use super::*;
    use crate::mapa::Imagem;
    use crate::omap::Objeto;
    use crate::simbolos::{Conjunto, SimboloLinha, SimboloPonto, Tracejado};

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

    #[test]
    fn os_tracos_de_uma_curva_auxiliar_sao_uma_so_linha() {
        let tracejado = Some(Tracejado { traco: 2000.0, falha: 200.0, meias_pontas: false });
        let curva = Simbolo::Linha(SimboloLinha { cor: Some(1), largura: 210.0, tracejado, ..Default::default() });
        let conjunto = Arc::new(Conjunto { por_codigo: [("103".to_string(), Arc::new(curva))].into(), cores: [(1, [180, 90, 0])].into(), nomes_das_cores: HashMap::new() });
        let branca = Imagem { largura: 200, altura: 80, rgb: vec![[255; 3]; 200 * 80] };
        // Três traços de tamanhos diferentes, e outro que não está na mesma linha.
        let lidos = [[20.0, 58.0], [62.0, 90.0], [94.0, 134.0]].map(|[a, b]| objeto("103", &[[a, 30.0], [b, 30.0]]));
        let outro = objeto("103", &[[100.0, 60.0], [140.0, 60.0]]);
        let todos = [lidos.to_vec(), vec![outro]].concat();
        let imagem = Mapa::novo(branca, None, conjunto.clone(), &todos, 495.3).unwrap().desenhar();
        let mut mapa = Mapa::novo(imagem, None, conjunto, &todos, 495.3).unwrap();
        mapa.unir_tracos(&["103"]);
        assert_eq!(mapa.objetos().len(), 2);
    }

    #[test]
    fn com_mais_folga_une_se_o_que_vira_muito_mas_nao_o_que_esta_longe() {
        let tracejado = Some(Tracejado { traco: 2000.0, falha: 200.0, meias_pontas: false });
        let curva = Simbolo::Linha(SimboloLinha { cor: Some(1), largura: 210.0, tracejado, ..Default::default() });
        let conjunto = Arc::new(Conjunto { por_codigo: [("103".to_string(), Arc::new(curva))].into(), cores: [(1, [180, 90, 0])].into(), nomes_das_cores: HashMap::new() });
        let branca = Imagem { largura: 200, altura: 120, rgb: vec![[255; 3]; 200 * 120] };
        // Depois da falha, o segundo traço vira 50 graus; o terceiro começa 26 píxeis mais adiante.
        let lidos = [[[20.0, 20.0], [58.0, 20.0]], [[63.4, 21.0], [87.4, 49.6]], [[103.2, 69.5], [125.5, 96.0]]].map(|p| objeto("103", &p));
        let imagem = Mapa::novo(branca, None, conjunto.clone(), &lidos, 495.3).unwrap().desenhar();
        let mut mapa = Mapa::novo(imagem, None, conjunto, &lidos, 495.3).unwrap();
        mapa.unir_tracos(&["103"]);
        assert_eq!(mapa.objetos().len(), 3);
        mapa.unir_tracos_ate(&["103"], 18.0, 6.0, 24.0);
        assert_eq!(mapa.objetos().len(), 2);
    }

    #[test]
    fn um_traco_comprido_fica_inteiro() {
        // Traço de 40 e falha de 4: num de 60, sem outros pontos, o símbolo abriria uma falha.
        assert_eq!(pontos_ate(60.0, None, 40.0, 4.0, 20.0), vec![20.0, 20.0 + 0.45 * 44.0]);
        assert_eq!(pontos_ate(30.0, None, 40.0, 4.0, 15.0), vec![15.0]);
        assert_eq!(pontos_ate(90.0, None, 40.0, 4.0, 20.0), vec![20.0]);
        assert!(pontos_ate(80.0, Some(15.0), 40.0, 4.0, 15.0).is_empty());
    }

    #[test]
    fn duas_metades_do_mesmo_traco_nao_ficam_com_uma_falha() {
        let tracejado = Some(Tracejado { traco: 2000.0, falha: 200.0, meias_pontas: false });
        let curva = |tracejado| Simbolo::Linha(SimboloLinha { cor: Some(1), largura: 210.0, tracejado, ..Default::default() });
        let conjunto = Arc::new(Conjunto { por_codigo: [("103".to_string(), Arc::new(curva(tracejado))), ("101".to_string(), Arc::new(curva(None)))].into(), cores: [(1, [180, 90, 0])].into(), nomes_das_cores: HashMap::new() });
        let branca = || Imagem { largura: 200, altura: 80, rgb: vec![[255; 3]; 200 * 80] };
        let imagem = Mapa::novo(branca(), None, conjunto.clone(), &[objeto("101", &[[20.0, 30.0], [120.0, 30.0]])], 495.3).unwrap().desenhar();
        let mut mapa = Mapa::novo(imagem, None, conjunto, &[objeto("103", &[[20.0, 30.0], [70.0, 30.0]]), objeto("103", &[[120.0, 30.0], [70.0, 30.0]])], 495.3).unwrap();
        mapa.unir_tracos(&["103"]);
        assert_eq!(mapa.objetos().len(), 1);
        let desenho = mapa.desenhar();
        assert!((25..115).all(|x| desenho.rgb[30 * 200 + x][2] < 60), "a linha tem uma falha");
    }
}
