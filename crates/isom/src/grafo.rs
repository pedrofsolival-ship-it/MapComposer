//! Do traço cheio ao eixo: esqueleto, nós e troços.

use crate::curvas::*;
use crate::imagem::{interpolar, Grelha, Mascara};
use crate::morfologia::{distancias, esqueleto, nao};
use std::collections::HashMap;

/// Troço do eixo entre dois nós, ou solto numa ponta (nó `None`).
#[derive(Clone, Debug)]
pub struct Troco {
    pub l: Vec<P>,
    pub nos: [Option<usize>; 2],
    pub fechado: bool,
}

impl Troco {
    pub fn invertido(mut self) -> Self {
        self.l.reverse();
        self.nos.swap(0, 1);
        self
    }
}

pub struct Grafo {
    pub trocos: Vec<Troco>,
    pub nos: Vec<P>,
    /// Meia largura do traço em cada píxel.
    pub raio: Grelha<f32>,
}

const VIZ: [(i64, i64); 8] = [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)];

impl Grafo {
    pub fn novo(m: &Mascara) -> Grafo {
        let raio = distancias(&nao(m)).0.mapa(|d| (d.sqrt() - 0.5).max(0.0));
        let s = esqueleto(m);
        let (w, h) = (m.w, m.h);
        let viz = |i: usize| {
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            let v: Vec<usize> = VIZ
                .iter()
                .filter(|(a, b)| s.ou(x + a, y + b, false))
                // Uma diagonal com um passo direto ao lado não é outra ligação.
                .filter(|&&(a, b)| a == 0 || b == 0 || !(s.ou(x + a, y, false) || s.ou(x, y + b, false)))
                .map(|&(a, b)| ((y + b) as usize) * w + (x + a) as usize)
                .collect();
            v
        };
        let p = |i: usize| [(i % w) as f64, (i / w) as f64];
        // Píxeis de cruzamento, juntos em nós.
        let mut dono: HashMap<usize, usize> = HashMap::new();
        let mut nos = vec![];
        let px: Vec<usize> = (0..w * h).filter(|&i| s.v[i]).collect();
        let grau: HashMap<usize, Vec<usize>> = px.iter().map(|&i| (i, viz(i))).collect();
        for &i in &px {
            if grau[&i].len() < 3 || dono.contains_key(&i) {
                continue;
            }
            let (mut pilha, mut todos) = (vec![i], vec![]);
            dono.insert(i, nos.len());
            while let Some(j) = pilha.pop() {
                todos.push(j);
                for &k in &grau[&j] {
                    if grau[&k].len() >= 3 && !dono.contains_key(&k) {
                        dono.insert(k, nos.len());
                        pilha.push(k);
                    }
                }
            }
            let n = todos.len() as f64;
            nos.push(vezes(todos.iter().fold([0.0, 0.0], |a, &j| som(a, p(j))), 1.0 / n));
        }
        let mut visto: HashMap<usize, bool> = HashMap::new();
        let mut trocos = vec![];
        // Segue o eixo a partir de um píxel até ao nó ou à ponta seguinte.
        let seguir = |ini: usize, prim: usize, visto: &mut HashMap<usize, bool>| -> Troco {
            let mut l = vec![dono.get(&ini).map_or(p(ini), |&n| nos[n])];
            let (mut antes, mut i) = (ini, prim);
            loop {
                if let Some(&n) = dono.get(&i) {
                    l.push(nos[n]);
                    return Troco { l, nos: [dono.get(&ini).copied(), Some(n)], fechado: false };
                }
                visto.insert(i, true);
                l.push(p(i));
                match grau[&i].iter().find(|&&k| k != antes && !(visto.contains_key(&k) && !dono.contains_key(&k))) {
                    Some(&k) => {
                        antes = i;
                        i = k;
                    }
                    None => return Troco { l, nos: [dono.get(&ini).copied(), None], fechado: false },
                }
            }
        };
        for &i in &px {
            if dono.contains_key(&i) {
                for &k in &grau[&i] {
                    if !dono.contains_key(&k) && !visto.contains_key(&k) {
                        trocos.push(seguir(i, k, &mut visto));
                    }
                }
            }
        }
        for &i in &px {
            if grau[&i].len() == 1 && !visto.contains_key(&i) && !dono.contains_key(&i) {
                visto.insert(i, true);
                trocos.push(seguir(i, grau[&i][0], &mut visto));
            }
        }
        for &i in &px {
            if grau[&i].len() == 2 && !visto.contains_key(&i) && !dono.contains_key(&i) {
                visto.insert(i, true);
                let mut t = seguir(i, grau[&i][0], &mut visto);
                t.fechado = true;
                trocos.push(t);
            }
        }
        Grafo { trocos, nos, raio }
    }

    fn largura_em(&self, p: P) -> f64 {
        self.raio.ou(p[0].round() as i64, p[1].round() as i64, 0.0) as f64
    }

    /// Retira as farpas do esqueleto, que não saem do próprio traço.
    pub fn sem_farpas(&mut self) {
        for _ in 0..2 {
            let t = std::mem::take(&mut self.trocos);
            let grau = contar_graus(&t);
            self.trocos = t
                .into_iter()
                .filter(|t| match t.nos {
                    [Some(n), None] | [None, Some(n)] if grau.get(&n).is_some_and(|&g| g >= 3) => {
                        comprimento(&t.l) > self.largura_em(self.nos[n]) + 1.8
                    }
                    [None, None] => t.fechado || t.l.len() > 2,
                    _ => true,
                })
                .collect();
            // Uma ponta que acabava em duas farpas fica solta quando as duas saem.
            let grau = contar_graus(&self.trocos);
            for n in self.trocos.iter_mut().flat_map(|t| &mut t.nos) {
                *n = n.filter(|n| grau[n] > 1);
            }
            self.juntar();
        }
    }

    /// Junta os troços que passam a direito por um nó de dois braços.
    pub fn juntar(&mut self) {
        loop {
            let grau = contar_graus(&self.trocos);
            let Some(n) = (0..self.nos.len()).find(|n| grau.get(n) == Some(&2)) else { return };
            let quais: Vec<usize> = (0..self.trocos.len()).filter(|&i| self.trocos[i].nos.contains(&Some(n))).collect();
            self.unir(n, &quais);
        }
    }

    fn unir(&mut self, n: usize, quais: &[usize]) {
        if quais.len() == 1 {
            // Os dois braços são do mesmo troço: fica uma linha fechada.
            let t = &mut self.trocos[quais[0]];
            t.nos = [None, None];
            t.fechado = true;
            if t.l.len() > 3 {
                t.l.pop();
            }
            return;
        }
        let b = self.trocos.swap_remove(quais[1].max(quais[0]));
        let a = self.trocos.swap_remove(quais[1].min(quais[0]));
        let mut a = if a.nos[1] == Some(n) { a } else { a.invertido() };
        let b = if b.nos[0] == Some(n) { b } else { b.invertido() };
        // O píxel do nó costuma estar fora do eixo.
        a.l.pop();
        a.l.extend(b.l.into_iter().skip(1));
        a.nos[1] = b.nos[1];
        self.trocos.push(a);
    }

    /// Em cada nó, liga aos pares os braços que seguem a mesma direção.
    ///
    /// Os braços que sobram ficam com uma ponta nesse sítio.
    pub fn resolver(&mut self, maximo: f64) {
        for n in 0..self.nos.len() {
            loop {
                let mut bracos: Vec<(usize, bool, P, f64)> = vec![];
                for (i, t) in self.trocos.iter().enumerate() {
                    for (lado, x) in t.nos.iter().enumerate() {
                        if *x == Some(n) {
                            let u = saida(&t.l, lado == 0, 3.0 + self.largura_em(self.nos[n]), 10.0);
                            let r: Vec<f64> = t.l.iter().map(|&p| self.largura_em(p)).collect();
                            bracos.push((i, lado == 0, u, mediana(&r)));
                        }
                    }
                }
                let mut melhor = (maximo, None);
                for a in 0..bracos.len() {
                    for b in a + 1..bracos.len() {
                        let g = 180.0 - angulo(bracos[a].2, bracos[b].2) + 25.0 * ((bracos[a].3 - bracos[b].3).abs() - 0.3).max(0.0);
                        if g < melhor.0 {
                            melhor = (g, Some((a, b)));
                        }
                    }
                }
                let Some((a, b)) = melhor.1 else { break };
                let (a, b) = (bracos[a], bracos[b]);
                if a.0 == b.0 {
                    self.unir(n, &[a.0]);
                    continue;
                }
                // Um nó novo só para estes dois.
                let novo = self.nos.len();
                self.nos.push(self.nos[n]);
                for q in [a, b] {
                    self.trocos[q.0].nos[!q.1 as usize] = Some(novo);
                }
                self.unir(novo, &[a.0, b.0]);
            }
        }
    }
}

/// Risco curto que sai de uma linha: o sinal de declive de uma curva, ou o dente de uma vedação.
#[derive(Clone, Copy, Debug)]
pub struct Farpa {
    pub base: P,
    pub direcao: P,
    pub comprimento: f64,
    pub largura: f64,
}

impl Grafo {
    /// Retira os riscos com uma ponta solta e este comprimento.
    pub fn tirar_riscos(&mut self, minimo: f64, maximo: f64) -> Vec<Farpa> {
        let grau = contar_graus(&self.trocos);
        let mut s = vec![];
        let t = std::mem::take(&mut self.trocos);
        for t in t {
            let n = match t.nos {
                [Some(n), None] | [None, Some(n)] if grau.get(&n).is_some_and(|&g| g >= 3) => n,
                _ => {
                    self.trocos.push(t);
                    continue;
                }
            };
            let l = if t.nos[0].is_some() { t.l.clone() } else { t.l.iter().rev().copied().collect() };
            let ponta = l[l.len() - 1];
            let d = dist(l[0], ponta);
            let r: Vec<f64> = l.iter().skip(l.len() / 2).map(|&p| self.largura_em(p)).collect();
            let largura = 2.0 * mediana(&r);
            let c = d + largura / 2.0;
            let direito = l.iter().all(|&p| ao_segmento(p, l[0], ponta) < 1.3);
            if c >= minimo && c <= maximo && direito && largura < 5.5 {
                s.push(Farpa { base: self.nos[n], direcao: unit(sub(ponta, l[0])), comprimento: c, largura });
            } else {
                self.trocos.push(t);
            }
        }
        self.juntar();
        s
    }
}

fn contar_graus(t: &[Troco]) -> HashMap<usize, usize> {
    let mut g = HashMap::new();
    for n in t.iter().flat_map(|t| t.nos).flatten() {
        *g.entry(n).or_default() += 1;
    }
    g
}

/// Direção com que a linha se afasta de uma das pontas, medida entre duas distâncias.
pub fn saida(l: &[P], inicio: bool, de: f64, ate: f64) -> P {
    let v: Vec<P> = if inicio { l.to_vec() } else { l.iter().rev().copied().collect() };
    let mut s = 0.0;
    let (mut a, mut b) = (v[0], *v.last().unwrap());
    let mut posto = false;
    for w in v.windows(2) {
        s += dist(w[0], w[1]);
        if !posto && s >= de.min(comprimento(l) / 3.0) {
            a = w[1];
            posto = true;
        }
        if s >= ate {
            b = w[1];
            break;
        }
    }
    if dist(a, b) < 1.0 {
        a = v[0];
    }
    unit(sub(b, a))
}

/// Separa um troço onde a largura muda de repente: são duas linhas que se tocam pela ponta.
pub fn partir_por_largura(t: &Troco, raio: &Grelha<f32>) -> Vec<Troco> {
    let mut v = partir(t, raio);
    let largura = |t: &Troco| mediana(&t.l.iter().map(|p| raio.ou(p[0].round() as i64, p[1].round() as i64, 0.0) as f64).collect::<Vec<_>>());
    // Numa curva muito fechada os dois braços tocam-se, mas a linha é a mesma antes e depois.
    let mut i = 1;
    while i + 1 < v.len() {
        let volta = angulo(saida(&v[i - 1].l, false, 0.0, 9.0), vezes(saida(&v[i + 1].l, true, 0.0, 9.0), -1.0));
        if volta > 90.0 && comprimento(&v[i].l) < 45.0 && (largura(&v[i - 1]) - largura(&v[i + 1])).abs() < 0.5 {
            let c = v.remove(i + 1);
            let b = v.remove(i);
            let a = &mut v[i - 1];
            a.l.extend(b.l.into_iter().skip(1).chain(c.l.into_iter().skip(1)));
            a.nos[1] = c.nos[1];
        } else {
            i += 1;
        }
    }
    v
}

fn partir(t: &Troco, raio: &Grelha<f32>) -> Vec<Troco> {
    const N: usize = 12;
    let r: Vec<f64> = t.l.iter().map(|p| raio.ou(p[0].round() as i64, p[1].round() as i64, 0.0) as f64).collect();
    if t.fechado || r.len() < 2 * N + 6 {
        return vec![t.clone()];
    }
    let salto = |i: usize| (mediana(&r[i - N..i - 2]) - mediana(&r[i + 2..i + N])).abs();
    let (i, s) = (N..r.len() - N).map(|i| (i, salto(i))).fold((0, 0.0), |a, b| if b.1 > a.1 + 0.05 { b } else { a });
    if s < 0.85 {
        return vec![t.clone()];
    }
    // O degrau fica a meio do patamar em que as medianas diferem.
    let j = (i..r.len() - N).take_while(|&j| salto(j) > s - 0.3).last().unwrap_or(i);
    let m = (i + j) / 2;
    let a = Troco { l: t.l[..=m].to_vec(), nos: [t.nos[0], Some(usize::MAX)], fechado: false };
    let b = Troco { l: t.l[m..].to_vec(), nos: [Some(usize::MAX), t.nos[1]], fechado: false };
    let mut v = partir(&a, raio);
    v.extend(partir(&b, raio));
    v
}

/// Centra os pontos; onde outra coisa toca no traço, a posição vem dos vizinhos.
fn centrar_firme(l: &[P], tinta: &Grelha<f32>, alcance: f64) -> (Vec<P>, Vec<f64>) {
    let (mut c, larg) = centrar(l, tinta, alcance);
    let m = mediana(&larg);
    let bom: Vec<bool> = larg.iter().map(|&w| (w - m).abs() < 0.16 * m + 0.25).collect();
    let bons: Vec<usize> = (0..c.len()).filter(|&i| bom[i]).collect();
    if bons.len() * 3 < c.len() || bons.len() < 2 {
        return (c, larg);
    }
    for w in bons.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b - a > 1 && b - a < 40 {
            // O desvio em relação ao esqueleto passa de um lado para o outro a pouco e pouco.
            let (da, db) = (sub(c[a], l[a]), sub(c[b], l[b]));
            let reta = a_linha_reta(&c[a.saturating_sub(12)..=a], &c[b..(b + 13).min(c.len())]);
            for i in a + 1..b {
                let f = (i - a) as f64 / (b - a) as f64;
                c[i] = if reta {
                    som(c[a], vezes(sub(c[b], c[a]), f))
                } else {
                    som(l[i], som(vezes(da, 1.0 - f), vezes(db, f)))
                };
            }
        }
    }
    (c, larg)
}

/// Os dois lados de um intervalo estão na mesma reta.
fn a_linha_reta(a: &[P], b: &[P]) -> bool {
    let (p, q) = (a[0], b[b.len() - 1]);
    a.iter().chain(b).all(|&x| ao_segmento(x, p, q) < 0.7)
}

/// Põe o eixo no meio do traço e leva as pontas soltas até ao fim da tinta.
pub fn afinar(t: &Troco, tinta: &Grelha<f32>, alcance: f64, livres: [bool; 2]) -> (Vec<P>, f64) {
    let mut l = t.l.clone();
    if t.fechado {
        // Três voltas de margem dispensam cuidados nas pontas.
        let n = l.len();
        let m = 12.min(n);
        let mut c: Vec<P> = l[n - m..].to_vec();
        c.extend(&l);
        c.extend(&l[..m]);
        let (c, larg) = centrar_firme(&alisar(&c, 2, false), tinta, alcance);
        let c = alisar(&c, 2, false);
        return (c[m..m + n].to_vec(), mediana(&larg));
    }
    if l.len() < 4 {
        l = reamostrar(&l, comprimento(&l) / 4.0);
    }
    let (c, larg) = centrar_firme(&alisar(&l, 2, false), tinta, alcance);
    let n = c.len();
    // Junto às pontas a medida apanha o fim do traço: segue-se a direção que ele trazia.
    let corte = ((alcance / 2.0).round() as usize).clamp(1, (n - 1) / 3);
    let mut c = alisar(&c[corte..n - corte], 2, false);
    let largura = mediana(&larg[corte..n - corte]);
    for (lado, livre) in [(true, livres[0]), (false, livres[1])] {
        let u = vezes(saida(&c, lado, 0.0, 6.0), -1.0);
        let p = if lado { c[0] } else { c[c.len() - 1] };
        let origem = if lado { l[0] } else { l[n - 1] };
        let fim = if livre {
            let mut d = 0.0;
            while d < 40.0 && interpolar(tinta, p[0] + d * u[0], p[1] + d * u[1]) > 0.5 {
                d += 0.1;
            }
            som(p, vezes(u, d.max(0.1)))
        } else {
            som(p, vezes(u, dot(sub(origem, p), u).max(0.1)))
        };
        if lado {
            c.insert(0, fim);
        } else {
            c.push(fim);
        }
    }
    (c, largura)
}
