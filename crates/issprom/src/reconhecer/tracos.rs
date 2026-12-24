//! Do que está pintado com uma tinta às linhas que passam pelo meio dos traços.

use std::collections::{HashMap, HashSet};

use mapcomposer_comum::geometria::*;
use mapcomposer_comum::manchas::{Grelha, Mascara};
use rayon::prelude::*;

/// Uma linha pelo meio de um traço, com pontos a cerca de um píxel uns dos outros.
#[derive(Clone, Debug)]
pub struct Traco {
    pub pontos: Vec<Ponto>,
    /// Largura do traço em cada ponto, em mm.
    pub larguras: Vec<f64>,
    pub fechado: bool,
    /// Onde recomeça a contagem dos símbolos ao longo da linha.
    pub divisoes: Vec<Ponto>,
    /// De que lado se viram meios pontos: 1 à direita, -1 à esquerda, 0 se não se sabe.
    pub meios_pontos: f64,
}

type Pixel = [i32; 2];
type Caminho = Vec<Pixel>;

impl Traco {
    pub fn novo(pontos: Vec<Ponto>, larguras: Vec<f64>, fechado: bool) -> Self {
        Traco { pontos, larguras, fechado, divisoes: Vec::new(), meios_pontos: 0.0 }
    }

    pub fn comprimento(&self) -> f64 {
        self.pontos.windows(2).map(|w| norma(menos(w[1], w[0]))).sum()
    }

    pub fn largura(&self) -> f64 {
        mediana(&self.larguras)
    }

    pub fn inverter(&mut self) {
        self.pontos.reverse();
        self.larguras.reverse();
        self.meios_pontos = -self.meios_pontos;
    }

    /// Passa a direito junto ao ponto `k`, onde outra tinta encostada desviou o meio do traço, se o desvio não for
    /// maior do que `maximo`.
    pub fn endireitar_em(&mut self, k: usize, alcance: f64, maximo: f64) {
        let longe = |a: usize, b: usize| norma(menos(self.pontos[a], self.pontos[b])) >= alcance;
        let (Some(i), Some(j)) = ((0..k).rev().find(|&i| longe(i, k)), (k + 1..self.pontos.len()).find(|&j| longe(j, k))) else { return };
        let (p, q) = (self.pontos[i], self.pontos[j]);
        let (u, n) = (unitario(menos(q, p)), norma(menos(q, p)));
        let novos: Vec<Ponto> = (i + 1..j).map(|k| soma(p, vezes(u, escalar(menos(self.pontos[k], p), u).clamp(0.0, n)))).collect();
        if novos.iter().zip(&self.pontos[i + 1..j]).all(|(a, b)| norma(menos(*a, *b)) <= maximo) {
            self.pontos[i + 1..j].copy_from_slice(&novos);
        }
    }

    /// Direção para fora na ponta do fim (ou do início), medida nos últimos `n` pontos.
    pub fn direcao(&self, fim: bool, n: usize) -> Ponto {
        let ultimo = self.pontos.len() - 1;
        let (a, b) = if fim { (ultimo.saturating_sub(n), ultimo) } else { (n.min(ultimo), 0) };
        unitario(menos(self.pontos[b], self.pontos[a]))
    }

    /// Estica ou encolhe a ponta, a direito.
    pub fn esticar(&mut self, fim: bool, quanto: f64, braco: usize) {
        if !fim {
            self.inverter();
        }
        let u = self.direcao(true, braco);
        if quanto < 0.0 {
            let fica = self.pontos.len().saturating_sub((-quanto).round() as usize).max(2);
            self.pontos.truncate(fica);
            self.larguras.truncate(fica);
        } else {
            let (p, w) = (self.pontos[self.pontos.len() - 1], self.larguras[self.larguras.len() - 1]);
            for k in 1..=quanto.round() as usize {
                self.pontos.push(soma(p, vezes(u, k as f64)));
                self.larguras.push(w);
            }
        }
        if !fim {
            self.inverter();
        }
    }

    /// A quina mais viva a não mais do que `alcance` pontos de k. A direção mede-se num braço para cada lado.
    pub fn quina_perto(&self, k: usize, alcance: usize, braco: usize) -> Option<usize> {
        let n = self.pontos.len();
        let cosseno = |j: usize| {
            let (antes, depois) = (menos(self.pontos[j], self.pontos[j - braco]), menos(self.pontos[j + braco], self.pontos[j]));
            escalar(unitario(antes), unitario(depois))
        };
        (k.saturating_sub(alcance).max(braco)..(k + alcance + 1).min(n.saturating_sub(braco)))
            .map(|j| (cosseno(j), j)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|m| m.0 < 0.8).map(|m| m.1)
    }

    pub fn parte(&self, a: usize, b: usize) -> Self {
        Traco::novo(self.pontos[a..b].to_vec(), self.larguras[a..b].to_vec(), false)
    }

    /// Divide o traço onde a largura muda de forma duradoura. Devolve a classe de cada parte. Uma mudança que não
    /// chegue a `passageira` mm, com a mesma largura antes e depois, é outro traço que se encostou a este.
    pub fn por_largura(&self, limites: &[f64], passageira: f64, mm: f64) -> Vec<(usize, Traco)> {
        let n = self.pontos.len();
        let meia = ((0.25 * mm) as usize).max(1);
        let mut classe: Vec<usize> = (0..n).map(|i| {
            let w = mediana(&self.larguras[i.saturating_sub(meia)..(i + meia + 1).min(n)]);
            limites.iter().filter(|&&l| w >= l).count()
        }).collect();
        loop {
            let t = trocos(&classe);
            let curta = |k: usize| {
                let c = |k: usize| (t[k].1 - t[k].0) as f64;
                let entre_iguais = k > 0 && k + 1 < t.len() && classe[t[k - 1].0] == classe[t[k + 1].0] && c(k - 1).min(c(k + 1)) > c(k);
                t.len() > 1 && c(k) < if entre_iguais { passageira.max(0.9) } else { 0.9 } * mm
            };
            let Some((a, b)) = (0..t.len()).filter(|&k| curta(k)).map(|k| t[k]).min_by_key(|(a, b)| b - a) else { break };
            // Os pontos em cima de uma linha média não a interrompem: fica com a classe da parte maior ao lado.
            let k = t.iter().position(|&x| x == (a, b)).unwrap();
            let antes = k.checked_sub(1).map(|k| t[k]);
            let depois = t.get(k + 1).copied();
            let dona = match (antes, depois) {
                (Some(p), Some(q)) => if p.1 - p.0 >= q.1 - q.0 { p } else { q },
                (p, q) => p.or(q).unwrap(),
            };
            let nova = classe[dona.0];
            classe[a..b].fill(nova);
        }
        let t = trocos(&classe);
        if t.len() == 1 {
            return vec![(classe[0], self.clone())];
        }
        t.into_iter().map(|(a, b)| (classe[a], self.parte(a.saturating_sub(1), b))).collect()
    }
}

fn trocos(classe: &[usize]) -> Vec<(usize, usize)> {
    let mut saida = Vec::new();
    let mut a = 0;
    for b in 1..=classe.len() {
        if b == classe.len() || classe[b] != classe[a] {
            saida.push((a, b));
            a = b;
        }
    }
    saida
}

pub fn mediana(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

/// Os traços de uma máscara. `cobertura`: que parte de cada píxel está pintada.
pub fn tracar(mascara: &Mascara, cobertura: &Grelha<f32>, mm: f64) -> Vec<Traco> {
    let raio = mascara.distancia();
    let raio_em = |p: Pixel| raio.em(p[0], p[1]).unwrap_or(0.0) as f64;
    let caminhos = juntar(podar(mascara.esqueleto().caminhos(), &raio_em), &raio_em, (0.4 * mm) as usize);
    caminhos.into_par_iter().filter(|c| c.len() >= 2).map(|c| {
        let fechado = c.len() > 8 && (0..2).all(|e| (c[0][e] - c[c.len() - 1][e]).abs() <= 1);
        let mut pontos: Vec<Ponto> = c.iter().map(|p| p.map(f64::from)).collect();
        if !fechado {
            // O esqueleto encolhe nas pontas; repõe-se o comprimento até ao fim do traço.
            let n = ((0.35 * mm) as usize).min(pontos.len() - 1);
            for fim in [false, true] {
                let (p, q, r) = if fim {
                    (pontos[pontos.len() - 1], pontos[pontos.len() - 1 - n], raio_em(c[c.len() - 1]))
                } else {
                    (pontos[0], pontos[n], raio_em(c[0]))
                };
                let u = unitario(menos(p, q));
                let novos = (1..=(r - 0.5).max(0.0).round() as usize).map(|k| soma(p, vezes(u, k as f64)));
                if fim {
                    pontos.extend(novos);
                } else {
                    let mut antes: Vec<Ponto> = novos.collect();
                    antes.reverse();
                    antes.extend(pontos);
                    pontos = antes;
                }
            }
        }
        centrar(pontos, fechado, cobertura, mm)
    }).collect()
}

/// Leva cada ponto para o meio do traço e mede a largura deste, com os meios-tons.
fn centrar(pontos: Vec<Ponto>, fechado: bool, cobertura: &Grelha<f32>, mm: f64) -> Traco {
    const PASSO: f64 = 0.5;
    let n = pontos.len();
    let w = ((0.17 * mm) as usize).max(3);
    let alcance = (0.5 * mm / PASSO) as i32;
    let em = |i: i64| if fechado { pontos[i.rem_euclid(n as i64) as usize] } else { pontos[i.clamp(0, n as i64 - 1) as usize] };
    let (mut desvios, mut larguras, mut normais, mut lados) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
    for (i, &p) in pontos.iter().enumerate() {
        let u = unitario(menos(em(i as i64 + w as i64), em(i as i64 - w as i64)));
        let v = [-u[1], u[0]];
        let valor = |k: i32| cobertura.valor(soma(p, vezes(v, k as f64 * PASSO))) as f64;
        let (mut total, mut momento) = (valor(0), 0.0);
        let mut tinta = [valor(0) / 2.0; 2];
        for (lado, tinta) in [1, -1].into_iter().zip(&mut tinta) {
            let mut anterior = valor(0);
            for k in 1..=alcance {
                let c = valor(lado * k);
                if c < 0.12 || c > anterior + 0.08 && anterior < 0.55 {
                    break; // acabou, ou começa outro traço
                }
                total += c;
                *tinta += c;
                momento += c * (lado * k) as f64 * PASSO;
                anterior = c;
            }
        }
        desvios.push((momento / total.max(1e-6)).clamp(-0.12 * mm, 0.12 * mm));
        larguras.push(total * PASSO / mm);
        normais.push(v);
        lados.push(tinta.map(|t| t * PASSO));
    }
    // Onde há um risco ou um ponto encostado, só a beira do outro lado diz por onde passa a linha.
    let vizinhanca = (0.8 * mm) as usize;
    let locais: Vec<f64> = (0..n).map(|i| mediana(&larguras[i.saturating_sub(vizinhanca)..(i + vizinhanca + 1).min(n)])).collect();
    let largo = |i: usize| larguras[i] > 1.25 * locais[i] + 0.5 / mm;
    let no_meio: Vec<Ponto> = (0..n).map(|i| soma(pontos[i], vezes(normais[i], desvios[i]))).collect();
    // Mas um ponto inteiro sobra dos dois lados: vê-se pela reta entre o antes e o depois dele, que lhe passa ao meio.
    let atravessa = |i: usize| -> bool {
        let perto = (0.55 * mm) as usize;
        let antes = (i.saturating_sub(perto)..i).rev().find(|&k| !largo(k)).and_then(|k| k.checked_sub(2));
        let depois = (i..n.min(i + perto)).find(|&k| !largo(k)).map(|k| k + 2).filter(|&k| k < n);
        let (Some(j), Some(k)) = (antes, depois) else { return false };
        let u = unitario(menos(no_meio[k], no_meio[j]));
        let d = menos(no_meio[j], pontos[i]);
        let reta = escalar(d, [-u[1], u[0]]) * escalar([-u[1], u[0]], normais[i]).signum();
        let [a, b] = lados[i];
        let meia = locais[i] * mm / 2.0;
        a + b < 0.72 * mm && (a - reta).min(b + reta) > meia + 0.08 * mm
    };
    for i in (0..n).filter(|&i| largo(i)).filter(|&i| !atravessa(i)).collect::<Vec<_>>() {
        let meia = locais[i] * mm / 2.0;
        let [a, b] = lados[i];
        desvios[i] = (if a < b { a - meia } else { meia - b }).clamp(-0.12 * mm, 0.12 * mm);
    }
    // Alisa os desvios: num cruzamento, o traço que atravessa puxa a linha para o lado dele.
    let alisados: Vec<Ponto> = (0..n).map(|i| {
        let vizinhos = &desvios[i.saturating_sub(w / 2)..(i + w / 2 + 1).min(n)];
        soma(pontos[i], vezes(normais[i], mediana(vizinhos)))
    }).collect();
    Traco::novo(alisados, larguras, fechado)
}

fn graus(caminhos: &[Caminho]) -> HashMap<Pixel, usize> {
    let mut g = HashMap::new();
    for c in caminhos {
        for p in [c[0], c[c.len() - 1]] {
            *g.entry(p).or_default() += 1;
        }
    }
    g
}

/// Retira os ramos curtos que o esqueleto cria nos cantos dos traços.
fn podar(caminhos: Vec<Caminho>, raio: &impl Fn(Pixel) -> f64) -> Vec<Caminho> {
    let grau = graus(&caminhos);
    caminhos.into_iter().filter(|c| {
        let (a, b) = (grau[&c[0]], grau[&c[c.len() - 1]]);
        let cruzamento = if a == 1 { c[c.len() - 1] } else { c[0] };
        (a == 1) == (b == 1) || c.len() as f64 > 1.6 * raio(cruzamento) + 1.0
    }).collect()
}

/// Une, em cada cruzamento, os pares de caminhos que melhor se continuam.
fn juntar(caminhos: Vec<Caminho>, raio: &impl Fn(Pixel) -> f64, alcance: usize) -> Vec<Caminho> {
    const VIRAGEM: f64 = 50.0;
    // Um cruzamento largo dá vários nós ligados por troços mínimos: contam como um só.
    let grau = graus(&caminhos);
    let mut grupo: HashMap<Pixel, Pixel> = HashMap::new();
    fn no(grupo: &HashMap<Pixel, Pixel>, mut p: Pixel) -> Pixel {
        while let Some(&q) = grupo.get(&p) {
            p = q;
        }
        p
    }
    let mut ficam = Vec::new();
    for c in caminhos {
        let (a, b) = (c[0], c[c.len() - 1]);
        if grau[&a] > 1 && grau[&b] > 1 && c.len() as f64 <= 2.0 * raio(a) + 1.0 && a != b {
            let (a, b) = (no(&grupo, a), no(&grupo, b));
            if a != b {
                grupo.insert(a, b);
            }
        } else {
            ficam.push(c);
        }
    }
    let caminhos = ficam;
    let em = |(i, inicio): (usize, bool), n: usize| {
        let c = &caminhos[i];
        c[if inicio { n } else { c.len() - 1 - n }].map(f64::from)
    };
    let direcao = |x: (usize, bool)| unitario(menos(em(x, alcance.min(caminhos[x.0].len() - 1)), em(x, 0)));
    // Já fora do cruzamento, onde uma mancha não desvia o traço: um ponto e a direção.
    let longe = |x: (usize, bool)| {
        let n = caminhos[x.0].len() - 1;
        (n > 2 * alcance).then(|| {
            let p = em(x, alcance);
            (p, unitario(menos(em(x, 2 * alcance), p)))
        })
    };
    let entre = |u: Ponto, v: Ponto| 180.0 - escalar(u, v).clamp(-1.0, 1.0).acos().to_degrees();
    let mut pontas: HashMap<Pixel, Vec<(usize, bool)>> = HashMap::new();
    for (i, c) in caminhos.iter().enumerate() {
        for inicio in [true, false] {
            pontas.entry(no(&grupo, if inicio { c[0] } else { c[c.len() - 1] })).or_default().push((i, inicio));
        }
    }
    let mut par: HashMap<(usize, bool), (usize, bool)> = HashMap::new();
    for lista in pontas.values() {
        let mut candidatos = Vec::new();
        for (m, &x) in lista.iter().enumerate() {
            for &y in &lista[m + 1..] {
                let mut desvio = entre(direcao(x), direcao(y));
                // Só dois caminhos no nó: é um canto do mesmo traço.
                if x.0 != y.0 && (lista.len() == 2 || desvio <= VIRAGEM) {
                    // Entre dois traços paralelos ligados por uma mancha, conta também o salto de um para o outro.
                    if let (Some((p, u)), Some((q, v))) = (longe(x), longe(y)) {
                        let d = menos(q, p);
                        let salto = [u, v].map(|u| (u[0] * d[1] - u[1] * d[0]).abs()).into_iter().fold(0.0, f64::max);
                        desvio = entre(u, v) + 40.0 * salto / alcance as f64;
                    }
                    candidatos.push((desvio, x, y));
                }
            }
        }
        candidatos.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        for (_, x, y) in candidatos {
            if !par.contains_key(&x) && !par.contains_key(&y) {
                par.insert(x, y);
                par.insert(y, x);
            }
        }
    }
    let todas = (0..caminhos.len()).flat_map(|i| [(i, true), (i, false)]);
    let livres: Vec<_> = todas.clone().filter(|p| !par.contains_key(p)).collect();
    let mut usados = HashSet::new();
    let mut saida = Vec::new();
    for (mut i, mut inicio) in livres.into_iter().chain(todas) {
        let mut total: Caminho = Vec::new();
        while usados.insert(i) {
            let mut c = caminhos[i].clone();
            if !inicio {
                c.reverse();
            }
            total.extend(&c[usize::from(!total.is_empty() && total[total.len() - 1] == c[0])..]);
            let Some(&(j, comeca)) = par.get(&(i, !inicio)) else { break };
            (i, inicio) = (j, comeca);
        }
        if total.len() > 1 {
            saida.push(total);
        }
    }
    saida
}

/// A distância de cada ponto ao primeiro. Aos degraus, de píxel em píxel, uma linha inclinada mediria até 8 %
/// mais do que mede: conta-se pela média dos pontos vizinhos.
pub fn caminho_liso(pontos: &[Ponto]) -> Vec<f64> {
    let n = pontos.len();
    let liso = |k: usize| {
        let b = 4.min(k).min(n - 1 - k);
        vezes(pontos[k - b..=k + b].iter().fold([0.0; 2], |s, &p| soma(s, p)), 1.0 / (2 * b + 1) as f64)
    };
    let (mut total, mut antes) = (0.0, liso(0));
    (0..n).map(|k| {
        let p = liso(k);
        total += norma(menos(p, antes));
        antes = p;
        total
    }).collect()
}

/// Une traços interrompidos por outros que lhes passam por cima, ou por uma falha de um ou dois píxeis.
///
/// `tapado`: onde o traço, se lá passar, não se vê.
pub fn continuar(tracos: Vec<Traco>, tapado: &Mascara, mm: f64, a_vista: f64, por_baixo: f64) -> Vec<Traco> {
    unir(tracos, tapado, mm, a_vista, por_baixo, None)
}

/// Une traços compridos de que, entre os dois, só se vê aqui e ali um bocado da mesma `tinta`, a espreitar
/// entre outros símbolos.
pub fn continuar_aos_bocados(tracos: Vec<Traco>, tapado: &Mascara, tinta: &Mascara, mm: f64) -> Vec<Traco> {
    unir(tracos, tapado, mm, 0.0, 2.8, Some(tinta))
}

fn unir(tracos: Vec<Traco>, tapado: &Mascara, mm: f64, a_vista: f64, por_baixo: f64, tinta: Option<&Mascara>) -> Vec<Traco> {
    const VIRAGEM: f64 = 30.0;
    let passo = (if tinta.is_some() { 0.8 } else { 0.45 } * mm) as usize;
    let pontas: Vec<(usize, bool, Ponto, Ponto)> = tracos.iter().enumerate()
        .filter(|(_, t)| !t.fechado && t.pontos.len() >= 4)
        .flat_map(|(i, t)| [false, true].map(|fim| (i, fim, if fim { t.pontos[t.pontos.len() - 1] } else { t.pontos[0] }, t.direcao(fim, passo))))
        .collect();
    let lado = por_baixo * mm;
    let mut grelha: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    let celula = |p: Ponto| ((p[0] / lado).floor() as i32, (p[1] / lado).floor() as i32);
    for (k, p) in pontas.iter().enumerate() {
        grelha.entry(celula(p.2)).or_default().push(k);
    }
    let mut candidatos = Vec::new();
    for (a, &(i, fi, p, u)) in pontas.iter().enumerate() {
        let (cx, cy) = celula(p);
        for b in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (cx + dx, cy + dy))).filter_map(|c| grelha.get(&c)).flatten().copied() {
            let (j, fj, q, v) = pontas[b];
            let d = menos(q, p);
            let n = norma(d);
            if b <= a || n > lado || i == j && (fi == fj || tracos[i].comprimento() < 3.0 * n.max(0.5 * mm)) {
                continue;
            }
            let angulo = |x: Ponto, y: Ponto| escalar(x, y).clamp(-1.0, 1.0).acos().to_degrees();
            let desvio = if n < 0.12 * mm { angulo(u, vezes(v, -1.0)) } else { angulo(u, unitario(d)).max(angulo(vezes(v, -1.0), unitario(d))) };
            if desvio > VIRAGEM {
                continue;
            }
            let margem = (0.1 * mm / n.max(1e-6)).min(0.4);
            let vistos = (0..9).filter(|k| {
                let t = margem + (1.0 - 2.0 * margem) * *k as f64 / 8.0;
                !tapado.perto(soma(p, vezes(d, t)))
            }).count();
            if n > a_vista * mm && vistos > 2 {
                continue;
            }
            if tinta.is_some_and(|m| (1..16).filter(|&k| m.perto(soma(p, vezes(d, f64::from(k) / 16.0)))).count() < 3) {
                continue;
            }
            candidatos.push((n + desvio * mm / 100.0, a, b));
        }
    }
    candidatos.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut par: HashMap<usize, usize> = HashMap::new();
    for (_, a, b) in candidatos {
        if !par.contains_key(&a) && !par.contains_key(&b) {
            par.insert(a, b);
            par.insert(b, a);
        }
    }
    let ponta: HashMap<(usize, bool), usize> = pontas.iter().enumerate().map(|(k, p)| ((p.0, p.1), k)).collect();
    let ligada = |i: usize, fim: bool| par.get(ponta.get(&(i, fim))?).map(|&k| (pontas[k].0, pontas[k].1));
    let mut usados = HashSet::new();
    let mut saida = Vec::new();
    // Primeiro a partir das pontas livres; o que sobra são voltas fechadas.
    let inicios = (0..tracos.len()).flat_map(|i| [(i, false), (i, true)]);
    for (i, fim) in inicios.clone().filter(|&(i, fim)| ligada(i, fim).is_none()).chain(inicios) {
        let (mut i, mut comeca_no_fim) = (i, fim);
        let primeiro = i;
        let mut junto: Option<Traco> = None;
        while usados.insert(i) {
            let mut t = tracos[i].clone();
            if comeca_no_fim {
                t.inverter();
            }
            match &mut junto {
                None => junto = Some(t),
                Some(j) => ligar(j, t),
            }
            let Some((k, no_fim)) = ligada(i, !comeca_no_fim) else { break };
            if k == primeiro {
                let j = junto.as_mut().unwrap();
                let primeiro_ponto = Traco::novo(vec![j.pontos[0]], vec![j.larguras[0]], false);
                ligar(j, primeiro_ponto);
                j.fechado = true;
            }
            (i, comeca_no_fim) = (k, no_fim);
        }
        saida.extend(junto);
    }
    saida
}

/// Acrescenta um traço a outro, com pontos no intervalo entre os dois.
fn ligar(a: &mut Traco, b: Traco) {
    let (p, q) = (a.pontos[a.pontos.len() - 1], b.pontos[0]);
    let n = norma(menos(q, p)).round() as usize;
    let largura = a.larguras[a.larguras.len() - 1].min(b.larguras[0]);
    for k in 1..n {
        a.pontos.push(soma(p, vezes(menos(q, p), k as f64 / n as f64)));
        a.larguras.push(largura);
    }
    a.pontos.extend(b.pontos);
    a.larguras.extend(b.larguras);
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn uma_linha_inclinada_aos_degraus_mede_o_que_mede() {
        // Desce 80 píxeis e anda 33 para o lado, como os muros com pontos que se media a mais.
        let pontos: Vec<Ponto> = (0..=80).map(|k| [(f64::from(k) * 33.0 / 80.0).round(), f64::from(k)]).collect();
        let caminho = caminho_liso(&pontos);
        let certo = 33f64.hypot(80.0);
        assert!((caminho[80] - certo).abs() < 0.02 * certo, "{} em vez de {certo}", caminho[80]);
        assert_eq!(caminho.len(), 81);
    }

    #[test]
    fn a_linha_do_muro_passa_pelo_meio_do_ponto_inteiro_e_ao_lado_do_meio_ponto() {
        const MM: f64 = 20.0;
        let beira = |distancia: f64| (0.5 - distancia).clamp(0.0, 1.0) as f32;
        for meio_ponto in [false, true] {
            // Um muro de 0,28 mm em y = 20, com um ponto de 0,6 mm: inteiro, ou só a metade de baixo.
            let mut cobertura = Grelha::nova(120, 40, 0f32);
            for (x, y) in (0..120).flat_map(|x| (0..40).map(move |y| (x, y))) {
                let (px, py) = (f64::from(x) - 60.0, f64::from(y) - 20.0);
                let ponto = if meio_ponto && py < 0.0 { 0.0 } else { beira(px.hypot(py) - 0.3 * MM) };
                let muro = if px.abs() < 50.0 { beira(py.abs() - 0.14 * MM) } else { 0.0 };
                cobertura.por(x, y, ponto.max(muro));
            }
            let tracos = tracar(&cobertura.de(|c| c > 0.5), &cobertura, MM);
            assert_eq!(tracos.len(), 1);
            let fuga = tracos[0].pontos.iter().map(|p| (p[1] - 20.0).abs()).fold(0.0, f64::max);
            assert!(fuga < 1.2, "a linha foge {fuga} px (meio ponto: {meio_ponto})");
        }
    }
}
