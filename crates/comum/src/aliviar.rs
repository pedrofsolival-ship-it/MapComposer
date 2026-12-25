//! Alívio: retira os vértices que a imagem não justifica.
//!
//! Dois lados seguidos passam a um só, reto ou curvo, sempre que o desenho não se afaste da imagem.
//! Os troços tapados por outros objetos, onde a linha reconhecida sai torcida, ficam direitos.

use std::collections::HashSet;
use std::sync::Arc;

use rayon::prelude::*;

use crate::conferir::Comparador;
use crate::geometria::*;
use crate::mapa::{Mapa, Peca, Vista};
use crate::omap::Tipo;
use crate::progresso::Conta;
use crate::refino::Fixo;
use crate::vetor::uma_curva;

/// Subida do erro, em píxeis totalmente errados, que se aceita por cada vértice retirado.
const PRECO: f64 = 0.4;
/// O mesmo, quando o vértice faz parte de um torcido.
const PRECO_TORCIDO: f64 = 1.0;
/// O mesmo, numa ponta que dobrava para trás. É largo porque o bico da dobra depende de centésimos de
/// píxel: o que parece certo antes de arredondar pode já não o ser no ficheiro.
const PRECO_PONTA: f64 = 20.0;
/// O mesmo, num torcido com um lado tão curto que não pode ser uma forma do mapa.
const PRECO_CURTO: f64 = 6.0;
/// Esse comprimento, em píxeis.
const CURTO: f64 = 2.0;
/// O mesmo, numa bifurcação que fica desembaraçada; o acerto que se segue recupera a maior parte.
const PRECO_BIFURCACAO: f64 = 7.5;
/// Distância entre as duas quinas contrárias de um torcido, em milímetros.
const TORCIDO: f64 = 0.7;
/// Maior afastamento da linha reconhecida, em milímetros.
const AFASTAMENTO: f64 = 0.7;
/// O mesmo nas áreas com trama: onde a cor é igual à do lado, a imagem não mostra a orla.
const AFASTAMENTO_TRAMA: f64 = 0.35;
/// O mesmo, em píxeis, na orla de uma área que passa por baixo de uma trama: aí o erro não se mede, e sem este limite
/// a área encolhia até desaparecer.
const AFASTAMENTO_CEGO: f64 = 1.0;
/// Comprimento do troço torcido que se pode tirar a uma ponta, em milímetros.
const GANCHO: f64 = 2.5;
const VOLTAS: usize = 4;
/// Vértices que se tentam retirar de uma vez num torcido: um a um, o meio-termo pode ser pior.
const SEGUIDOS: usize = 6;

/// Um lado do anel: onde começa, a marca desse vértice e, se for curvo, os pontos de controlo.
#[derive(Clone, Copy)]
struct Lado {
    inicio: Ponto,
    marca: u8,
    curva: Option<[Ponto; 2]>,
}

/// Anel como lista de lados; o último de uma linha aberta só guarda a ponta.
#[derive(Clone)]
struct Traco {
    lados: Vec<Lado>,
    fechado: bool,
}

impl Traco {
    fn de(anel: &[Vertice], area: bool) -> Self {
        let lados = vertices(anel).into_iter().map(|v| {
            let curva = (anel[v].curvo() && (area || v + 3 < anel.len())).then(|| {
                let c = curva_em(anel, v);
                [c[1], c[2]]
            });
            Lado { inicio: anel[v].p(), marca: anel[v].marca & !CURVA, curva }
        }).collect();
        Traco { lados, fechado: area }
    }

    fn anel(&self) -> Anel {
        let mut saida = Vec::new();
        for l in &self.lados {
            saida.push(Vertice::em(l.inicio, l.marca | if l.curva.is_some() { CURVA } else { 0 }));
            saida.extend(l.curva.iter().flatten().map(|&p| Vertice::em(p, 0)));
        }
        saida
    }

    fn n(&self) -> usize {
        self.lados.len()
    }

    fn pontos(&self, i: usize) -> [Ponto; 4] {
        let (a, b) = (self.lados[i].inicio, self.lados[(i + 1) % self.n()].inicio);
        let [c, d] = self.lados[i].curva.unwrap_or([soma(a, vezes(menos(b, a), 1.0 / 3.0)), soma(a, vezes(menos(b, a), 2.0 / 3.0))]);
        [a, c, d, b]
    }

    /// Direções à saída e à chegada de um lado.
    fn direcoes(&self, i: usize) -> [Ponto; 2] {
        let p = self.pontos(i);
        let de = |a: usize, b: usize, c: usize| {
            let v = menos(p[b], p[a]);
            unitario(if norma(v) > 0.05 { v } else { menos(p[c], p[a]) })
        };
        [de(0, 1, 3), vezes(de(3, 2, 0), -1.0)]
    }

    fn quina(&self, i: usize) -> f64 {
        let n = self.n();
        if !self.fechado && (i == 0 || i + 1 >= n) {
            return 0.0;
        }
        angulo(self.direcoes((i + n - 1) % n)[1], self.direcoes(i)[0])
    }

    /// Verdadeiro se a linha volta para trás, ou vira para um lado e logo a seguir para o outro.
    fn torcido(&self, i: usize, perto: f64) -> bool {
        if self.quina(i).abs() > 140.0 {
            return true;
        }
        let n = self.n();
        let q = |k: usize| {
            let (a, b, c) = (self.lados[(k + n - 1) % n].inicio, self.lados[k].inicio, self.lados[(k + 1) % n].inicio);
            angulo(menos(b, a), menos(c, b))
        };
        let livre = |k: usize| self.fechado || k > 0 && k + 1 < n;
        livre(i) && [(i + 1) % n, (i + n - 1) % n].into_iter().any(|j| {
            let (a, b) = (q(i), if livre(j) { q(j) } else { 0.0 });
            a * b < 0.0 && a.abs().min(b.abs()) > 15.0 && norma(menos(self.lados[i].inicio, self.lados[j].inicio)) < perto
        })
    }

    /// Junta num só os lados que se encontram em k vértices seguidos, a partir de i.
    fn sem(&self, i: usize, k: usize, curva: Option<[Ponto; 2]>) -> Traco {
        let mut t = self.clone();
        let antes = (i + self.n() - 1) % self.n();
        t.lados[antes].curva = curva;
        t.lados.drain(i..i + k);
        t
    }
}

/// Ângulo de u para v, em graus.
pub(crate) fn angulo(u: Ponto, v: Ponto) -> f64 {
    (u[0] * v[1] - u[1] * v[0]).atan2(escalar(u, v)).to_degrees()
}

pub(crate) fn ao_segmento(p: Ponto, a: Ponto, b: Ponto) -> f64 {
    let v = menos(b, a);
    let t = (escalar(menos(p, a), v) / escalar(v, v).max(1e-12)).clamp(0.0, 1.0);
    norma(menos(p, soma(a, vezes(v, t))))
}

/// Se o braço da ponta apontar para trás, as curvas possíveis sem essa dobra: com a ponta onde está
/// ou onde a dobra chegava.
fn ponta_direita(c: &[Ponto; 4], inicio: bool) -> Vec<[Ponto; 4]> {
    let mut c = *c;
    if inicio {
        c.reverse();
    }
    let (corda, braco) = (menos(c[3], c[0]), menos(c[3], c[2]));
    if escalar(braco, corda) >= 0.0 {
        return vec![];
    }
    // Um terço da distância ao outro braço: a ponta segue a direção que a curva já traz.
    [c[3], c[2]].into_iter().map(|p| {
        let mut nova = [c[0], c[1], soma(p, vezes(menos(c[1], p), 1.0 / 3.0)), p];
        if inicio {
            nova.reverse();
        }
        nova
    }).collect()
}

/// Pontos ao longo de um lado, com o primeiro e sem o último.
fn seguir(c: &[Ponto; 4]) -> Vec<Ponto> {
    let comprido = norma(menos(c[1], c[0])) + norma(menos(c[2], c[1])) + norma(menos(c[3], c[2]));
    let n = (comprido.ceil() as usize).clamp(4, 60);
    (0..n).map(|k| bezier(c, k as f64 / n as f64)).collect()
}

impl Mapa {
    /// Retira vértices a mais. Os símbolos de `lisos` nunca ganham quinas. Devolve os objetos em que mexeu.
    pub fn aliviar(&mut self, lisos: &[&str], fixo: &Fixo) -> HashSet<usize> {
        let quais: HashSet<usize> = (0..self.pecas.len())
            .filter(|&i| self.pecas[i].as_ref().is_some_and(|p| p.tipo != Tipo::Ponto && !fixo(p)))
            .collect();
        let mut mexidos = HashSet::new();
        let zonas = self.zonas(&quais, 0);
        let conta = Conta::nova(zonas.iter().map(Vec::len).sum());
        for lotes in zonas {
            let resultados: Vec<_> = lotes.par_iter().map(|lote| {
                let mut vista = self.vista();
                for &i in lote {
                    let Some(p) = vista.peca(i).cloned() else { continue };
                    if let Some(nova) = self.mais_leve(&vista, i, &p, lisos.contains(&&*p.codigo)) {
                        vista.mudadas.insert(i, Some(Arc::new(nova)));
                    }
                }
                conta.mais_um();
                vista.mudadas
            }).collect();
            for (i, peca) in resultados.into_iter().flatten() {
                mexidos.insert(i);
                self.trocar(i, peca.map(|p| (*p).clone()));
            }
        }
        mexidos
    }

    fn mais_leve(&self, vista: &Vista, qual: usize, peca: &Peca, liso: bool) -> Option<Peca> {
        let area = peca.tipo == Tipo::Area;
        let mut atual = peca.clone();
        let mut mudou = false;
        for a in 0..peca.aneis.len() {
            let mut t = Traco::de(&peca.aneis[a], area);
            if !area {
                while let Some((novo, p)) = self.sem_gancho(vista, qual, &atual, a, &t) {
                    (t, atual, mudou) = (novo, p, true);
                }
            }
            let original = achatar(&atual.aneis[a]);
            let cortes = self.cortes(&peca.codigo, &original);
            for _ in 0..VOLTAS {
                let antes = t.n();
                if area {
                    // Muda o começo do anel, para também poder juntar os lados à volta dele.
                    t.lados.rotate_left(antes / 3);
                }
                // Primeiro os torcidos; depois os restantes, pela ordem da linha.
                for so_torcidos in [true, false] {
                    let mut i = if area { 0 } else { 1 };
                    while i < t.n() - if area { 0 } else { 1 } && t.n() > if area { 3 } else { 2 } {
                        let torcido = t.torcido(i, TORCIDO * self.mm);
                        // O começo de um traço só se perde num torcido, e se o desenho não o acusar.
                        if so_torcidos && !torcido || !torcido && t.lados[i].marca & TRACO != 0 {
                            i += 1;
                            continue;
                        }
                        let n = t.n();
                        let curto = !area && [t.pontos((i + n - 1) % n), t.pontos(i)].iter().any(|c| norma(menos(c[3], c[0])) < CURTO);
                        let preco = if torcido && curto { PRECO_CURTO } else if torcido { PRECO_TORCIDO } else { PRECO };
                        let muitos = if torcido { SEGUIDOS } else { 1 };
                        let resto = if area { t.n() - 3 } else { t.n() - 2 };
                        let livres = t.lados[i..t.n() - !area as usize].iter().take_while(|l| torcido || l.marca & TRACO == 0).count();
                        let junto = (1..=muitos.min(resto).min(livres))
                            .find_map(|k| self.juntar_lados(vista, qual, &atual, a, &t, i, k, liso, preco * k as f64, &original)
                                .filter(|(_, p)| mesmos_cortes(&cortes, &achatar(&p.aneis[a]))));
                        match junto {
                            Some((novo, p)) => {
                                (t, atual, mudou) = (novo, p, true);
                            }
                            None => i += 1,
                        }
                    }
                }
                if t.n() == antes {
                    break;
                }
            }
        }
        mudou.then_some(atual)
    }

    /// Os pontos da trama junto deste limite, com o raio e a distância a que ele os corta.
    fn cortes(&self, codigo: &str, limite: &[Ponto]) -> Vec<(Ponto, f64, f64)> {
        let Some((raio, centros)) = self.pontos_das_tramas.get(codigo) else { return Vec::new() };
        let caixa = Caixa::de(limite.iter().copied()).alargar(3.0 * raio);
        let dentro = centros.iter().filter(|&&c| caixa.toca(&Caixa([c[0], c[1], c[0], c[1]])));
        dentro.map(|&c| (c, *raio, distancia_ao_limite(c, limite))).filter(|c| c.2.abs() < 4.0 * raio).collect()
    }

    /// Uma linha que acaba num torcido, por baixo de outra, perde o troço torcido se a imagem não o mostrar.
    fn sem_gancho(&self, vista: &Vista, qual: usize, atual: &Peca, a: usize, t: &Traco) -> Option<(Traco, Peca)> {
        let n = t.n();
        if n < 3 || volta_ao_inicio(&atual.aneis[a]) {
            return None;
        }
        let comparador = Comparador::novo(vista, Some(qual), None);
        let base = comparador.custo(atual).0;
        let maximo = GANCHO * self.mm;
        for inicio in [true, false] {
            // O último vértice torcido, a contar da ponta, dentro do alcance.
            let mut s = 0.0;
            let mut corte = None;
            for k in 1..n - 1 {
                let (i, lado) = if inicio { (k, k - 1) } else { (n - 1 - k, n - 1 - k) };
                s += Caixa::de(t.pontos(lado)).tamanho().sqrt().max(norma(menos(t.pontos(lado)[3], t.pontos(lado)[0])));
                if s > maximo {
                    break;
                }
                if t.torcido(i, TORCIDO * self.mm) {
                    corte = Some(i);
                }
            }
            let Some(i) = corte else { continue };
            let mut novo = t.clone();
            if inicio {
                novo.lados.drain(..i);
            } else {
                novo.lados.truncate(i + 1);
                novo.lados[i].curva = None;
            }
            let mut aneis = atual.aneis.clone();
            aneis[a] = novo.anel();
            let peca = atual.com_aneis(&self.desenhador, aneis);
            // A linha que volta para trás por cima de si está sempre errada.
            let preco = if t.quina(i).abs() > 140.0 { PRECO_PONTA } else { PRECO_TORCIDO };
            if comparador.custo(&peca).0 - base <= preco {
                return Some((novo, peca));
            }
        }
        None
    }

    /// O braço da curva numa ponta de linha não pode apontar para trás: a linha dobra sobre si, por
    /// vezes em menos de um píxel, e o topo sai torto. Devolve o número de pontas corrigidas.
    pub fn endireitar_pontas(&mut self) -> usize {
        let mut quantas = 0;
        for qual in 0..self.pecas.len() {
            let Some(peca) = self.pecas[qual].clone().filter(|p| p.tipo == Tipo::Linha) else { continue };
            let mut atual = (*peca).clone();
            let mut mudou = false;
            for a in 0..atual.aneis.len() {
                if volta_ao_inicio(&atual.aneis[a]) {
                    continue;
                }
                for inicio in [true, false] {
                    let t = Traco::de(&atual.aneis[a], false);
                    let n = t.n();
                    if n < 2 {
                        continue;
                    }
                    let i = if inicio { 0 } else { n - 2 };
                    if t.lados[i].curva.is_none() {
                        continue;
                    }
                    let lado = t.pontos(i);
                    let mut opcoes: Vec<Traco> = ponta_direita(&lado, inicio).into_iter().map(|c| {
                        let mut novo = t.clone();
                        novo.lados[i].curva = Some([c[1], c[2]]);
                        novo.lados[i].inicio = c[0];
                        novo.lados[i + 1].inicio = c[3];
                        novo
                    }).collect();
                    // Se é o outro braço que aponta para trás, todo o último lado volta por cima da linha.
                    if n > 2 && !ponta_direita(&lado, !inicio).is_empty() && norma(menos(lado[3], lado[0])) < GANCHO * self.mm {
                        let mut novo = t.clone();
                        if inicio {
                            novo.lados.remove(0);
                        } else {
                            novo.lados.pop();
                            novo.lados[i].curva = None;
                        }
                        opcoes.push(novo);
                        // Ou segue em frente com o mesmo comprimento, para os tracejados não mudarem de ritmo.
                        let (de, braco) = if inicio { (lado[3], lado[2]) } else { (lado[0], lado[1]) };
                        let comprido = seguir(&lado).windows(2).map(|s| norma(menos(s[1], s[0]))).sum::<f64>();
                        let ate = soma(de, vezes(unitario(menos(braco, de)), comprido));
                        let mut novo = t.clone();
                        novo.lados[i].curva = None;
                        novo.lados[if inicio { 0 } else { n - 1 }].inicio = ate;
                        opcoes.push(novo);
                    }
                    if opcoes.is_empty() {
                        continue;
                    }
                    let vista = self.vista();
                    let comparador = Comparador::novo(&vista, Some(qual), None);
                    let melhor = opcoes.into_iter().map(|novo| {
                        let mut aneis = atual.aneis.clone();
                        aneis[a] = novo.anel();
                        let nova = atual.com_aneis(&self.desenhador, aneis);
                        (comparador.custo(&nova).0, nova)
                    }).min_by(|a, b| a.0.total_cmp(&b.0));
                    let Some((custo, nova)) = melhor else { continue };
                    if custo - comparador.custo(&atual).0 <= PRECO_PONTA {
                        atual = nova;
                        mudou = true;
                        quantas += 1;
                    }
                }
            }
            if mudou {
                self.trocar(qual, Some(atual));
            }
        }
        quantas
    }

    /// Numa bifurcação, a linha reconhecida pode torcer-se para tapar o princípio do ramo do lado.
    /// A linha fica direita e o ramo é prolongado até ela. Devolve os objetos em que mexeu.
    pub fn desembaracar(&mut self, codigos: &[&str]) -> HashSet<usize> {
        let quais: Vec<usize> = (0..self.pecas.len())
            .filter(|&i| self.pecas[i].as_ref().is_some_and(|p| p.tipo == Tipo::Linha && codigos.contains(&&*p.codigo) && !volta_ao_inicio(&p.aneis[0])))
            .collect();
        let mut mexidos = HashSet::new();
        for &i in &quais {
            for _ in 0..VOLTAS {
                let Some(novas) = self.sem_embaraco(i, &quais) else { break };
                for (j, p) in novas {
                    self.trocar(j, Some(p));
                    mexidos.insert(j);
                }
            }
        }
        mexidos
    }

    fn sem_embaraco(&self, qual: usize, outras: &[usize]) -> Option<Vec<(usize, Peca)>> {
        let peca = self.pecas[qual].as_deref()?;
        let t = Traco::de(&peca.aneis[0], false);
        let n = t.n();
        let alcance = GANCHO / 2.0 * self.mm;
        let mut melhor: Option<(f64, Vec<(usize, Peca)>)> = None;
        for i in (1..n.saturating_sub(1)).filter(|&i| t.torcido(i, TORCIDO * self.mm)) {
            // Tira k vértices do meio, ou tudo até uma das pontas.
            for (de, ate) in (i.saturating_sub(SEGUIDOS)..=i).flat_map(|de| (i + 1..=(i + SEGUIDOS).min(n)).map(move |ate| (de, ate))) {
                if ate - de > SEGUIDOS + 1 || ate - de + 2 > n {
                    continue;
                }
                let tirados = &t.lados[de..ate];
                let mut versoes = Vec::new();
                if de == 0 || ate == n {
                    let mut novo = t.clone();
                    novo.lados.drain(de..ate);
                    novo.lados.last_mut()?.curva = None;
                    versoes.push(novo);
                } else {
                    let (a, b) = (t.lados[de - 1].inicio, t.lados[ate].inicio);
                    versoes.push(t.sem(de, ate - de, None));
                    let u = if de > 1 { t.direcoes(de - 2)[1] } else { t.direcoes(de - 1)[0] };
                    let v = if ate + 1 < n { t.direcoes(ate)[0] } else { t.direcoes(ate - 1)[1] };
                    let g = norma(menos(b, a)) / 3.0;
                    versoes.push(t.sem(de, ate - de, Some([soma(a, vezes(u, g)), menos(b, vezes(v, g))])));
                }
                for novo in versoes.into_iter().filter(|t| t.n() >= 2) {
                    let nova = peca.com_aneis(&self.desenhador, vec![novo.anel()]);
                    let linha = achatar(&nova.aneis[0]);
                    let mut novas = vec![(qual, nova)];
                    for &j in outras.iter().filter(|&&j| j != qual) {
                        let Some(o) = self.pecas[j].as_deref() else { continue };
                        let anel = &o.aneis[0];
                        let perto = |p: Ponto| tirados.iter().any(|l| norma(menos(l.inicio, p)) < alcance);
                        let inicio = perto(anel[0].p());
                        if !inicio && !perto(anel[anel.len() - 1].p()) {
                            continue;
                        }
                        let mut r = Traco::de(anel, false);
                        let m = r.n();
                        // O ramo continua a direito até à linha.
                        let (p, d) = if inicio { (r.lados[0].inicio, vezes(r.direcoes(0)[0], -1.0)) } else { (r.lados[m - 1].inicio, r.direcoes(m - 2)[1]) };
                        let ate = linha.iter().map(|&q| menos(q, p)).filter(|&v| escalar(v, d) > 0.0)
                            .min_by(|a, b| (norma(*a) - 0.9 * escalar(*a, d)).total_cmp(&(norma(*b) - 0.9 * escalar(*b, d))));
                        let Some(v) = ate.filter(|&v| norma(v) > 0.5 && norma(v) < 2.0 * alcance && angulo(d, v).abs() < 40.0) else { continue };
                        let fim = Lado { inicio: soma(p, v), marca: 0, curva: None };
                        r.lados.insert(if inicio { 0 } else { m }, fim);
                        novas.push((j, o.com_aneis(&self.desenhador, vec![r.anel()])));
                    }
                    let caixa = novas.iter().fold(peca.caixa, |c, (_, p)| c.unir(p.caixa)).alargar(2.0);
                    let zona = Caixa::de(tirados.iter().map(|l| l.inicio)).alargar(3.0 * alcance);
                    let zona = Caixa([zona.0[0].max(caixa.0[0]), zona.0[1].max(caixa.0[1]), zona.0[2].min(caixa.0[2]), zona.0[3].min(caixa.0[3])]);
                    let Some(j) = self.janela(zona) else { continue };
                    let mut vista = self.vista();
                    let erro = |v: &Vista| v.erro_das_cores(j, &self.colorir(&v.desenhar(j, None)), Mapa::erro).iter().map(|&e| e as f64).sum::<f64>();
                    let antes = erro(&vista);
                    vista.mudadas = novas.iter().map(|(j, p)| (*j, Some(Arc::new(p.clone())))).collect();
                    let sobe = erro(&vista) - antes;
                    // Entre versões parecidas, a que tem menos vértices.
                    let nota = sobe - PRECO_TORCIDO * (ate - de) as f64;
                    if sobe <= PRECO_BIFURCACAO && melhor.as_ref().is_none_or(|m| nota < m.0) {
                        melhor = Some((nota, novas));
                    }
                }
            }
        }
        melhor.map(|m| m.1)
    }

    #[allow(clippy::too_many_arguments)]
    /// Se a maior parte destes pontos está onde a medida não conta, por haver uma trama por cima.
    fn as_cegas(&self, pontos: &[Ponto]) -> bool {
        let (l, a) = (self.imagem.largura as i32, self.imagem.altura as i32);
        let cegos = pontos.iter().map(|p| (p[0] as i32, p[1] as i32))
            .filter(|&(x, y)| x >= 0 && y >= 0 && x < l && y < a && !self.conta(x, y)).count();
        cegos * 2 > pontos.len()
    }

    fn juntar_lados(&self, vista: &Vista, qual: usize, atual: &Peca, a: usize, t: &Traco, i: usize, k: usize, liso: bool, preco: f64, original: &[Ponto]) -> Option<(Traco, Peca)> {
        let n = t.n();
        let antes = (i + n - 1) % n;
        let ultimo = i + k - 1;
        let (de, ate) = (t.pontos(antes), t.pontos(ultimo));
        let mut velhos = seguir(&de);
        velhos.extend((i..=ultimo).flat_map(|j| seguir(&t.pontos(j))));
        velhos.push(ate[3]);
        let corda = norma(menos(ate[3], de[0]));
        if corda < 0.5 {
            return None;
        }
        // Reta, curva com as direções que já tinha e curva que continua os lados vizinhos.
        let mut opcoes: Vec<Option<[Ponto; 2]>> = vec![None];
        let mut curva = |u: Ponto, v: Ponto| {
            let (c, _) = uma_curva(&velhos, u, v);
            let maos = [menos(c[1], c[0]), menos(c[3], c[2])];
            if escalar(maos[0], u) > 0.0 && escalar(maos[1], v) > 0.0 && maos.iter().all(|&m| norma(m) < 1.2 * corda) {
                opcoes.push(Some([c[1], c[2]]));
            }
        };
        let (u, v) = (t.direcoes(antes)[0], t.direcoes(ultimo)[1]);
        curva(u, v);
        let livre = |k: usize| t.fechado || k > 0 && k + 1 < n;
        let seguinte = (ultimo + 1) % n;
        let u2 = if livre(antes) { t.direcoes((antes + n - 1) % n)[1] } else { u };
        let v2 = if livre(seguinte) { t.direcoes(seguinte)[0] } else { v };
        if angulo(u, u2).abs().max(angulo(v, v2).abs()) > 3.0 {
            curva(u2, v2);
        }
        let limites = Caixa::de(velhos.iter().copied());
        let folga = 1.5 + if atual.tipo == Tipo::Area { 1.0 } else { 0.35 * self.mm };
        let limites = opcoes.iter().flatten().flatten().fold(limites, |c, &p| c.com(p)).alargar(folga);
        let comparador = Comparador::novo(vista, Some(qual), Some(self.janela(limites)?));
        let base = comparador.custo(atual).0;
        let quinas = |t: &Traco, k: [usize; 2]| k.map(|k| t.quina(k).abs()).into_iter().fold(0.0, f64::max);
        let mut melhor: Option<(f64, Traco, Peca)> = None;
        for c in opcoes {
            let novo = t.sem(i, k, c);
            if liso {
                let em = |j: usize| if j > i { j - k } else { j };
                if quinas(&novo, [em(antes), em(seguinte)]) > quinas(t, [antes, seguinte]).max(6.0) {
                    continue;
                }
            }
            let troco = seguir(&novo.pontos(if antes > i { antes - k } else { antes }));
            let limite = if atual.simbolo.tem_padroes() {
                self.mm * AFASTAMENTO_TRAMA
            } else if atual.tipo == Tipo::Area && self.as_cegas(&velhos) {
                AFASTAMENTO_CEGO
            } else {
                self.mm * AFASTAMENTO
            };
            let longe = |p: Ponto| (0..original.len()).all(|k| ao_segmento(p, original[k], original[(k + 1) % original.len()]) > limite);
            let perto = |p: Ponto| troco.windows(2).any(|s| ao_segmento(p, s[0], s[1]) <= limite) || norma(menos(p, ate[3])) <= limite;
            if troco.iter().any(|&p| longe(p)) || !velhos.iter().all(|&p| perto(p)) {
                continue;
            }
            let mut aneis = atual.aneis.clone();
            aneis[a] = novo.anel();
            let peca = atual.com_aneis(&self.desenhador, aneis);
            let sobe = comparador.custo(&peca).0 - base;
            if sobe <= preco && melhor.as_ref().is_none_or(|m| sobe < m.0) {
                let reta = c.is_none();
                melhor = Some((sobe, novo, peca));
                if reta {
                    break; // a mais simples chega
                }
            }
        }
        melhor.map(|(_, t, p)| (t, p))
    }
}

/// Distância a um limite fechado, negativa do lado de fora.
fn distancia_ao_limite(p: Ponto, limite: &[Ponto]) -> f64 {
    let (mut perto, mut dentro) = (f64::INFINITY, false);
    for i in 0..limite.len() {
        let (a, b) = (limite[i], limite[(i + 1) % limite.len()]);
        let (v, w) = (menos(b, a), menos(p, a));
        let t = ((v[0] * w[0] + v[1] * w[1]) / (v[0] * v[0] + v[1] * v[1]).max(1e-12)).clamp(0.0, 1.0);
        perto = perto.min(norma(menos(w, vezes(v, t))));
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            dentro = !dentro;
        }
    }
    if dentro { perto } else { -perto }
}

/// Se o limite novo deixa ver o mesmo de cada ponto da trama.
fn mesmos_cortes(cortes: &[(Ponto, f64, f64)], limite: &[Ponto]) -> bool {
    cortes.iter().all(|&(c, raio, antes)| (distancia_ao_limite(c, limite).clamp(-raio, raio) - antes.clamp(-raio, raio)).abs() < 0.3)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn anel(p: &[[f64; 2]]) -> Anel {
        p.iter().map(|&p| Vertice::em(p, 0)).collect()
    }

    #[test]
    fn a_ponta_que_dobra_para_tras_e_virada() {
        // Ponta real de um caminho: o braço passava 0,6 píxeis para lá da ponta.
        let c = [[179.0, 454.6], [179.4, 454.8], [181.2, 455.9], [180.7, 455.5]];
        let novas = ponta_direita(&c, false);
        assert_eq!((novas[0][3], novas[1][3]), (c[3], c[2]));
        assert!(novas.iter().all(|n| n[..2] == c[..2] && ponta_direita(n, false).is_empty()));
        assert!(ponta_direita(&c, true).is_empty());
    }

    #[test]
    fn reconhece_um_torcido() {
        let t = Traco::de(&anel(&[[0.0, 0.0], [20.0, 0.0], [22.0, 3.0], [24.0, 0.0], [44.0, 0.0]]), false);
        assert!(t.torcido(1, 8.0) && t.torcido(2, 8.0));
        let t = Traco::de(&anel(&[[0.0, 0.0], [20.0, 0.0], [40.0, 10.0], [40.0, 30.0]]), false);
        assert!((0..4).all(|i| !t.torcido(i, 8.0)));
    }

    #[test]
    fn juntar_dois_lados_tira_um_vertice() {
        let t = Traco::de(&anel(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]), true);
        // Tirar o primeiro vértice junta o último lado ao primeiro.
        let s = t.sem(0, 1, None);
        assert_eq!(s.anel(), anel(&[[10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]));
        assert_eq!(t.sem(2, 1, Some([[12.0, 3.0], [3.0, 12.0]])).anel().len(), 5);
    }
}
