//! Linhas lidas às partes: uma vedação que nas quinas parece um muro liso sai como vedação, muro e vedação.
//!
//! Aqui segue-se de linha em linha, pelas pontas que se tocam, junta-se tudo numa só linha, tiram-se-lhe os laços e o
//! ziguezague e volta-se a dividi-la, com o menor número de objetos (`riscos.rs`). As escarpas e os taludes, que não se
//! confundem com outras linhas, passam pelo mesmo um a um.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rayon::prelude::*;

use crate::conferir::Comparador;
use crate::geometria::*;
use crate::mapa::{Mapa, Peca, Vista};
use crate::omap::Tipo;
use crate::refino::Fixo;
use crate::riscos::{MARCA, OBJETO};
use crate::simbolos::Simbolo;

/// Até que distância, em mm, duas pontas são a mesma: a largura de um muro.
const PONTA: f64 = 0.4;
/// Linhas que se seguem para cada lado de uma linha com riscos, e caminhos que se experimentam.
const SEGUIDAS: usize = 3;
const CAMINHOS: usize = 4;
/// Traços soltos encostados a uma linha lisa a partir dos quais podem ser os riscos dela.
const SOLTOS: usize = 2;
/// Uma linha que volta para trás, em graus, não é a mesma.
const VOLTA: f64 = 150.0;
/// Quanto vale um vértice a menos, em descidas do erro que justificam uma alteração.
const VERTICE: f64 = 0.4;
/// Até este comprimento, em mm, uma escarpa ou um talude é mais provavelmente um borrão de outra coisa.
const CURTA: f64 = 1.5;
/// Quanto tem de descer o erro com um traço solto, para ele não estar já desenhado pela linha nova.
pub(crate) const AINDA_FALTA: f64 = 0.1;
/// O mesmo para uma linha que acaba onde começa.
const FECHADA: f64 = 4.0;
/// Área, em mm², da maior zona que se compara por causa de uma emenda.
const MAIOR: f64 = 11000.0;
/// Afastamentos com que se experimenta desenhar a linha com lados direitos, em mm.
const AFASTAMENTOS: [f64; 3] = [0.12, 0.06, 0.03];

/// Uma linha de um caminho, e se é percorrida ao contrário.
pub(crate) type Elo = (usize, bool);

/// Os símbolos com que se pode desenhar uma fila de linhas: primeiro a linha lisa, sem código se não se puder usar.
pub(crate) type Simbolos<'a> = Vec<(&'a str, Arc<Simbolo>)>;

/// Um traço muito curto encostado a uma linha, com o índice dele no mapa.
type Solto = (usize, Arc<Peca>);

/// O que muda no mapa por emendar umas linhas.
pub(crate) struct Emenda {
    ganho: f64,
    pub mudadas: HashMap<usize, Option<Arc<Peca>>>,
    pub novas: Vec<Arc<Peca>>,
}

/// Ponta de uma linha, com a direção em que ela sai.
struct Ponta {
    linha: usize,
    p: Ponto,
    sai: Ponto,
}

/// Pontas das linhas de uma família: as da linha k são 2k e 2k + 1.
struct Pontas {
    lista: Vec<Ponta>,
    /// Se a linha tem riscos, no símbolo ou soltos ao lado dela.
    com_riscos: Vec<bool>,
    alcance: f64,
}

impl Pontas {
    fn de(mapa: &Mapa, familia: &[&str], fixo: &Fixo) -> Self {
        let mut pontas = Pontas { lista: Vec::new(), com_riscos: Vec::new(), alcance: PONTA * mapa.mm };
        for (linha, peca) in mapa.pecas.iter().enumerate().filter_map(|(i, p)| Some((i, p.as_ref()?))) {
            if peca.tipo != Tipo::Linha || !familia.contains(&&*peca.codigo) || fixo(peca) {
                continue;
            }
            let p = achatar(&peca.aneis[0]);
            let n = p.len();
            // Uma linha que se fecha também pode ter riscos; uma pequena é um borrão.
            if n > 1 && (norma(menos(p[0], p[n - 1])) > pontas.alcance || n > 3 && comprimento(&peca.aneis[0]) > FECHADA * mapa.mm) {
                pontas.lista.push(Ponta { linha, p: p[0], sai: unitario(menos(p[0], p[1])) });
                pontas.lista.push(Ponta { linha, p: p[n - 1], sai: unitario(menos(p[n - 1], p[n - 2])) });
                pontas.com_riscos.push(peca.simbolo.tem_meio() || mapa.vista().pedacos(Some(linha), peca).len() >= SOLTOS);
            }
        }
        pontas
    }

    /// As pontas por onde se pode continuar depois de sair pela ponta dada, começando pelas mais a direito.
    fn seguintes(&self, e: usize) -> Vec<usize> {
        let de = &self.lista[e];
        let mut lista: Vec<(f64, usize)> = self.lista.iter().enumerate()
            .filter(|(_, q)| q.linha != de.linha && norma(menos(q.p, de.p)) < self.alcance)
            .map(|(k, q)| (viragem(de.sai, vezes(q.sai, -1.0)).abs(), k)).filter(|q| q.0 < VOLTA).collect();
        lista.sort_by(|x, y| x.0.total_cmp(&y.0));
        lista.into_iter().map(|q| q.1).collect()
    }

    /// Os caminhos que saem por uma ponta, cada um com as pontas por onde se entra em cada linha.
    fn caminhos(&self, e: usize, quantas: usize) -> Vec<Vec<usize>> {
        let mut saida: Vec<Vec<usize>> = Vec::new();
        if quantas > 0 {
            for q in self.seguintes(e) {
                saida.extend(self.caminhos(q ^ 1, quantas - 1).into_iter().map(|resto| [vec![q], resto].concat()));
            }
        }
        saida.truncate(CAMINHOS);
        if saida.is_empty() { vec![Vec::new()] } else { saida }
    }

    /// Os caminhos que passam por uma linha com riscos: ela só, com as linhas seguintes e com todas as que se seguem.
    fn todos(&self) -> Vec<Vec<Elo>> {
        let (mut vistos, mut saida) = (HashSet::new(), Vec::new());
        // Antes, percorre-se para trás: entra-se por onde na fila se sai.
        let antes = |e: usize| (self.lista[e].linha, e % 2 != 1);
        let depois = |e: usize| (self.lista[e].linha, e % 2 == 1);
        for k in (0..self.com_riscos.len()).filter(|&k| self.com_riscos[k]) {
            let (para_tras, para_a_frente) = (self.caminhos(2 * k, SEGUIDAS), self.caminhos(2 * k + 1, SEGUIDAS));
            for (a, d) in para_tras.iter().flat_map(|a| para_a_frente.iter().map(move |d| (a, d))) {
                for (na, nd) in [0, 1, a.len()].into_iter().flat_map(|na| [0, 1, d.len()].map(|nd| (na.min(a.len()), nd.min(d.len())))) {
                    let fila: Vec<Elo> = a[..na].iter().rev().map(|&e| antes(e))
                        .chain([(self.lista[2 * k].linha, false)]).chain(d[..nd].iter().map(|&e| depois(e))).collect();
                    let mut linhas: Vec<usize> = fila.iter().map(|e| e.0).collect();
                    linhas.sort_unstable();
                    if linhas.windows(2).all(|w| w[0] != w[1]) && vistos.insert(linhas) {
                        saida.push(fila);
                    }
                }
            }
        }
        saida
    }
}

impl Mapa {
    /// As filas inteiras de linhas em que entra um símbolo com riscos, cada uma com os símbolos com que se desenha.
    pub(crate) fn filas_com<'a>(&self, codigo: &'a str, familias: &[Vec<&'a str>]) -> Vec<(Vec<Elo>, Simbolos<'a>)> {
        let dele = |i: &usize| self.pecas[*i].as_ref().is_some_and(|p| *p.codigo == *codigo && p.tipo == Tipo::Linha);
        let Some(simbolo) = self.conjunto.por_codigo.get(codigo) else { return Vec::new() };
        let Some(familia) = familias.iter().find(|f| f.contains(&codigo)) else {
            let Some(lisa) = simbolo.sem_riscos().map(Arc::new) else { return Vec::new() };
            return (0..self.pecas.len()).filter(dele).map(|i| (vec![(i, false)], vec![("", lisa.clone()), (codigo, simbolo.clone())])).collect();
        };
        let simbolos = self.simbolos(familia);
        let mut filas = Pontas::de(self, familia, &|_| false).todos();
        filas.sort_by_key(|f| std::cmp::Reverse(f.len()));
        let mut vistas = HashSet::new();
        filas.retain(|f| f.iter().any(|e| dele(&e.0)) && f.iter().all(|e| !vistas.contains(&e.0)) && { vistas.extend(f.iter().map(|e| e.0)); true });
        filas.into_iter().map(|f| (f, simbolos.clone())).collect()
    }

    fn simbolos<'a>(&self, familia: &[&'a str]) -> Simbolos<'a> {
        familia.iter().filter_map(|&c| Some((c, self.conjunto.por_codigo.get(c)?.clone()))).collect()
    }

    /// Quanto custa a melhor maneira de desenhar uma fila de linhas com os símbolos dados.
    pub(crate) fn custo_da_fila(&self, fila: &[Elo], simbolos: &[(&str, Arc<Simbolo>)], minimo: f64) -> Option<f64> {
        let mut vista = self.vista();
        let (lisa, soltos) = vista.tirar(fila, &simbolos.first()?.1)?;
        vista.redesenhar(&lisa, &centros(&soltos), simbolos, minimo).map(|r| r.0)
    }

    /// O que muda por juntar as linhas de cada família que continuam umas nas outras, e por distribuir melhor os riscos
    /// das outras linhas que os têm. Nenhuma linha está em duas emendas.
    pub(crate) fn emendas(&self, familias: &[Vec<&'static str>], fixo: &Fixo, minimo: f64) -> Vec<Emenda> {
        let mut filas: Vec<(Vec<Elo>, Simbolos)> = Vec::new();
        for familia in familias {
            let simbolos = self.simbolos(familia);
            filas.extend(Pontas::de(self, familia, fixo).todos().into_iter().map(|fila| (fila, simbolos.clone())));
        }
        for (i, peca) in self.pecas.iter().enumerate().filter_map(|(i, p)| Some((i, p.as_ref()?))) {
            if let Some(lisa) = peca.simbolo.sem_riscos().filter(|_| peca.tipo == Tipo::Linha && !fixo(peca)) {
                if !familias.iter().any(|f| f.contains(&&*peca.codigo)) && comprimento(&peca.aneis[0]) > CURTA * self.mm {
                    filas.push((vec![(i, false)], vec![("", Arc::new(lisa)), (&peca.codigo, peca.simbolo.clone())]));
                }
            }
        }
        let mut feitas: Vec<Emenda> = filas.par_iter().filter_map(|(fila, simbolos)| self.vista().emendar(fila, simbolos, minimo)).collect();
        feitas.sort_by(|x, y| y.ganho.total_cmp(&x.ganho));
        let mut usadas = HashSet::new();
        feitas.retain(|e| {
            let livre = e.mudadas.keys().all(|i| !usadas.contains(i));
            if livre {
                usadas.extend(e.mudadas.keys().copied());
            }
            livre
        });
        feitas
    }
}

impl Vista<'_> {
    /// Tira do mapa uma fila de linhas e os traços soltos encostados a elas. Devolve a fila como uma só linha lisa e os
    /// traços soltos.
    fn tirar(&mut self, fila: &[Elo], liso: &Arc<Simbolo>) -> Option<(Peca, Vec<Solto>)> {
        let mut inteira: Anel = Vec::new();
        for &(i, ao_contrario) in fila {
            let anel = &self.peca(i)?.aneis[0];
            let linha = if ao_contrario { invertida(anel) } else { anel.clone() };
            inteira = if inteira.is_empty() { linha } else { emendada(&inteira, &linha, PONTA * self.mapa.mm) };
            self.mudadas.insert(i, None);
        }
        let lisa = Peca::nova(&self.mapa.desenhador, "".into(), liso.clone(), Tipo::Linha, vec![inteira], 0.0);
        let soltos: Vec<Solto> = self.pedacos(None, &lisa).into_iter().filter_map(|k| Some((k, self.peca(k)?.clone()))).collect();
        soltos.iter().for_each(|&(k, _)| { self.mudadas.insert(k, None); });
        Some((lisa, soltos))
    }

    /// O melhor desenho de uma linha com os símbolos dados, com menos vértices ou tal como está, e o custo dele.
    fn redesenhar(&mut self, lisa: &Peca, riscos: &[Ponto], simbolos: &[(&str, Arc<Simbolo>)], minimo: f64) -> Option<(f64, Vec<Peca>)> {
        limpas(&lisa.aneis[0], self.mapa.mm).into_iter().filter_map(|linha| {
            let (custo, partes) = self.distribuir_riscos(&linha, simbolos, riscos, minimo)?;
            Some((custo + VERTICE * minimo * vertices(&linha).len() as f64, partes))
        }).min_by(|x, y| x.0.total_cmp(&y.0))
    }

    /// Os centros dos riscos das linhas dadas que se veem na imagem. São marcas do mapa tal como os traços soltos: sem
    /// isto, um muro liso, com menos objetos, podia valer mais do que a vedação e o muro que lá estão.
    fn riscos_a_vista(&mut self, lisa: &Peca, pecas: &[Arc<Peca>], minimo: f64) -> Vec<Ponto> {
        self.novas.push(Arc::new(lisa.clone()));
        let comparador = Comparador::novo(self, None, None);
        let centros = pecas.iter().filter(|p| p.simbolo.tem_meio()).flat_map(|p| {
            let lisas = p.simbolo.sem_riscos().map_or(0, |s| Peca::nova(&self.mapa.desenhador, "".into(), Arc::new(s), p.tipo, p.aneis.clone(), 0.0).formas.len());
            p.formas[lisas.min(p.formas.len())..].iter().filter(|f| comparador.custo_das_formas(std::slice::from_ref(f)).0 < -0.5 * minimo).map(|f| f.caixa.centro()).collect::<Vec<_>>()
        }).collect();
        drop(comparador);
        self.novas.pop();
        centros
    }

    /// Troca uma fila de linhas, e os traços soltos encostados a elas, pelo menor número de objetos que a desenhe.
    fn emendar(mut self, fila: &[Elo], simbolos: &[(&str, Arc<Simbolo>)], minimo: f64) -> Option<Emenda> {
        let pecas = fila.iter().map(|&(i, _)| self.peca(i).cloned()).collect::<Option<Vec<_>>>()?;
        let (lisa, soltos) = self.tirar(fila, &simbolos.first()?.1)?;
        let zona = pecas.iter().chain(soltos.iter().map(|s| &s.1)).fold(lisa.caixa, |c, p| c.unir(p.caixa)).alargar(self.mapa.mm);
        let janela = self.mapa.janela(zona).filter(|_| zona.tamanho() < MAIOR * self.mapa.mm.powi(2))?;
        let total = |v: &Vista| v.erro(janela).iter().map(|&e| f64::from(e)).sum::<f64>();
        let antes = total(&self.mapa.vista());
        let pesavam = pecas.iter().map(|p| peso(p)).sum::<f64>() + OBJETO * soltos.len() as f64;

        let riscos = [centros(&soltos), self.riscos_a_vista(&lisa, &pecas, minimo)].concat();
        let (_, partes) = self.redesenhar(&lisa, &riscos, simbolos, minimo)?;
        self.por(fila[0].0, partes);
        // O que os símbolos não desenham era outra coisa: fica, por pouco que valha.
        let (havia, mut ficam) = (soltos.len(), 0);
        for (k, p) in soltos {
            if Comparador::novo(&self, None, None).custo(&p).0 < -AINDA_FALTA * minimo {
                self.mudadas.remove(&k);
                ficam += 1;
            }
        }
        self.ajustar_partes(fila[0].0, 0);
        let pesam = self.peca(fila[0].0).into_iter().chain(&self.novas).map(|p| peso(p)).sum::<f64>() + OBJETO * ficam as f64;
        let desce = antes - total(&self);
        let ganho = desce + minimo * (pesavam - pesam);
        // Com os mesmos objetos, só vale a pena se o desenho ficar mais certo.
        let menos_objetos = 1 + self.novas.len() + ficam < fila.len() + havia;
        (ganho > 0.5 * minimo && (menos_objetos || desce > minimo)).then_some(Emenda { ganho, mudadas: self.mudadas, novas: self.novas })
    }
}

fn centros(soltos: &[Solto]) -> Vec<Ponto> {
    soltos.iter().map(|s| s.1.caixa.centro()).collect()
}

fn comprimento(anel: &Anel) -> f64 {
    achatar(anel).windows(2).map(|w| norma(menos(w[1], w[0]))).sum()
}

/// Quanto pesa uma linha, em descidas do erro que justificam uma alteração: o objeto, os pontos de traço e os vértices.
fn peso(peca: &Peca) -> f64 {
    let anel = &peca.aneis[0];
    OBJETO + MARCA * anel.iter().filter(|v| v.marca & TRACO != 0).count() as f64 + VERTICE * vertices(anel).len() as f64
}

/// A mesma linha, tal como está e com lados direitos e sem laços.
fn limpas(anel: &Anel, mm: f64) -> Vec<Anel> {
    let p = achatar(anel);
    let p: Vec<Ponto> = sem_lacos(&p, mm).into_iter().map(|k| p[k]).collect();
    let mut saida = vec![anel.clone()];
    for afastamento in AFASTAMENTOS {
        let lados: Anel = poligonal(&p, afastamento * mm).into_iter().map(|p| Vertice::em(p, 0)).collect();
        if saida.len() == 1 || saida[saida.len() - 1].len() < lados.len() {
            saida.push(lados);
        }
    }
    saida
}

/// Duas linhas seguidas numa só: numa quina, com o vértice onde os lados se cruzam; a direito, a meio das duas pontas.
fn emendada(a: &[Vertice], b: &[Vertice], alcance: f64) -> Anel {
    let (p, q) = (achatar(&a[a.len().saturating_sub(4)..]), achatar(b));
    let (fim, inicio) = (p[p.len() - 1], q[0]);
    let (chega, sai) = (unitario(menos(fim, p[p.len() - 2])), unitario(menos(q[1], inicio)));
    let seno = chega[0] * sai[1] - chega[1] * sai[0];
    let entre = menos(inicio, fim);
    let quina = soma(fim, vezes(chega, (entre[0] * sai[1] - entre[1] * sai[0]) / seno));
    let no = if seno.abs() > 0.4 && norma(menos(quina, fim)).max(norma(menos(quina, inicio))) < alcance { quina } else { vezes(soma(fim, inicio), 0.5) };
    [&a[..a.len() - 1], &[Vertice::em(no, b[0].marca)], &b[1..]].concat()
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::conferir::Norma;
    use crate::mapa::Imagem;
    use crate::omap::Objeto;
    use crate::simbolos::{Conjunto, Meio, SimboloLinha, SimboloPonto};

    fn linha(codigo: &str, p: &[Ponto]) -> Objeto {
        Objeto { codigo: codigo.into(), tipo: Tipo::Linha, aneis: vec![p.iter().map(|&p| Vertice::em(p, 0)).collect()], angulo: 0.0 }
    }

    /// O que fica depois de conferir os objetos lidos com a imagem dos certos.
    fn conferidos(certos: &[Objeto], lidos: &[Objeto]) -> Vec<Objeto> {
        conferidos_com(400.0, certos, lidos)
    }

    fn conferidos_com(raio: f64, certos: &[Objeto], lidos: &[Objeto]) -> Vec<Objeto> {
        let ponto = SimboloPonto { raio, cor: Some(0), ..Default::default() };
        let com_pontos = SimboloLinha { cor: Some(0), largura: 210.0, meio: Some(Meio { ponto, passo: 2000.0, fim: 1000.0, sempre: true }), ..Default::default() };
        let liso = SimboloLinha { cor: Some(0), largura: 210.0, ..Default::default() };
        let por_codigo = HashMap::from([("518", com_pontos), ("515", liso)].map(|(c, s)| (c.to_string(), Arc::new(Simbolo::Linha(s)))));
        let conjunto = Arc::new(Conjunto { por_codigo, cores: [(0, [0; 3])].into(), nomes_das_cores: HashMap::new() });
        let branca = || Imagem { largura: 200, altura: 200, rgb: vec![[255; 3]; 200 * 200] };
        let imagem = Mapa::novo(branca(), None, conjunto.clone(), certos, 495.3).unwrap().desenhar();
        let mut mapa = Mapa::novo(imagem, None, conjunto, lidos, 495.3).unwrap();
        mapa.conferir(&Norma { com_pontos: vec![vec!["515", "518"]], ..Default::default() }, &|_| false);
        mapa.objetos()
    }

    #[test]
    fn uma_vedacao_lida_em_tres_partes_e_um_so_objeto() {
        let certo = linha("518", &[[20.0, 20.0], [120.0, 20.0], [120.0, 60.0], [170.0, 160.0]]);
        // A segunda parte está ao contrário.
        let lidos = [
            linha("518", &[[20.0, 20.0], [100.0, 20.0]]), linha("515", &[[120.0, 60.0], [120.0, 20.0], [101.0, 20.0]]),
            linha("518", &[[120.0, 60.0], [170.0, 160.0]]),
        ];
        let feito = conferidos(&[certo], &lidos);
        assert_eq!(feito.iter().map(|o| o.codigo.as_str()).collect::<Vec<_>>(), ["518"], "{feito:?}");
    }

    #[test]
    fn uma_vedacao_comeca_onde_outra_linha_toca() {
        // O muro acaba onde começa a vedação, e daí sai outro muro; as partes lidas dividem-se noutros sítios.
        let outro = linha("515", &[[90.0, 20.0], [90.0, 100.0]]);
        let certos = [linha("515", &[[20.0, 20.0], [90.0, 20.0]]), linha("518", &[[90.0, 20.0], [170.0, 20.0], [170.0, 150.0]]), outro.clone()];
        let lidos = [linha("515", &[[20.0, 20.0], [60.0, 20.0]]), linha("518", &[[60.0, 20.0], [170.0, 20.0]]), linha("515", &[[170.0, 20.0], [170.0, 150.0]]), outro];
        let mut feito: Vec<String> = conferidos(&certos, &lidos).iter().map(|o| {
            let (a, b) = (o.aneis[0][0].p(), o.aneis[0][o.aneis[0].len() - 1].p());
            let perto = |p: Ponto| p.map(|v| 5.0 * (v / 5.0).round());
            format!("{} {:.0?} {:.0?}", o.codigo, perto(a), perto(b))
        }).collect();
        feito.sort();
        assert_eq!(feito, ["515 [20, 20] [90, 20]", "515 [90, 20] [90, 100]", "518 [90, 20] [170, 150]"]);
    }

    #[test]
    fn a_quina_fica_onde_os_lados_se_cruzam() {
        let v = |p: &[Ponto]| p.iter().map(|&p| Vertice::em(p, 0)).collect::<Anel>();
        let feito = emendada(&v(&[[0.0, 0.0], [48.0, 0.0]]), &v(&[[50.0, 3.0], [50.0, 40.0]]), 8.0);
        assert_eq!(feito.iter().map(|v| v.p()).collect::<Vec<_>>(), [[0.0, 0.0], [50.0, 0.0], [50.0, 40.0]]);
        let feito = emendada(&v(&[[0.0, 0.0], [48.0, 0.0]]), &v(&[[50.0, 0.0], [90.0, 0.0]]), 8.0);
        assert_eq!(feito[1].p(), [49.0, 0.0]);
    }

    #[test]
    fn uma_vedacao_de_poucos_riscos_nao_passa_a_muro_liso() {
        let certos = [linha("518", &[[20.0, 20.0], [90.0, 20.0]]), linha("515", &[[90.0, 20.0], [170.0, 20.0], [170.0, 60.0]])];
        for raio in [125.0, 130.0] {
            let feito = conferidos_com(raio, &certos, &certos);
            let mut codigos: Vec<_> = feito.iter().map(|o| o.codigo.as_str()).collect();
            codigos.sort();
            assert_eq!(codigos, ["515", "518"], "{raio} {feito:?}");
        }
    }

    #[test]
    fn um_muro_com_riscos_soltos_e_uma_vedacao() {
        let certo = linha("518", &[[20.0, 20.0], [160.0, 20.0]]);
        let mut lidos = vec![linha("515", &[[20.0, 20.0], [160.0, 20.0]])];
        // Os pontos da vedação, lidos como traços muito curtos.
        lidos.extend((0..4).map(|k| { let x = 20.0 + 17.5 + 35.0 * k as f64; linha("515", &[[x - 6.0, 20.0], [x + 6.0, 20.0]]) }));
        let feito = conferidos(&[certo], &lidos);
        assert_eq!(feito.iter().map(|o| o.codigo.as_str()).collect::<Vec<_>>(), ["518"], "{feito:?}");
    }

    #[test]
    fn um_muro_que_continua_uma_vedacao_fica_como_esta() {
        let certos = [linha("515", &[[20.0, 20.0], [120.0, 20.0]]), linha("518", &[[120.0, 20.0], [120.0, 170.0]])];
        let feito = conferidos(&certos, &certos);
        assert_eq!(feito.iter().map(|o| o.codigo.as_str()).collect::<Vec<_>>(), ["515", "518"]);
    }
}
