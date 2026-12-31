//! Desenha os objetos com os símbolos do conjunto, para os comparar com a imagem de partida.
//!
//! Cada símbolo desfaz-se em polígonos de uma só cor, pintados pela ordem de impressão.

use crate::curvas::*;
use crate::imagem::{Cor, Grelha, Imagem, Mascara};
use crate::omap::{achar, aneis, filhos, ler_coordenadas, num, Forma, Modelo, Objeto};
use crate::tintas::Paleta;
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;
use xmltree::Element;

/// Subdivisões de cada píxel, em cada direção.
const FINO: usize = 2;
const LADO: usize = 256;

struct Mancha {
    prioridade: i32,
    aneis: Vec<Vec<P>>,
    /// Une as partes sobrepostas em vez de as alternar.
    unir: bool,
    limite: Option<Arc<Vec<Vec<P>>>>,
    caixa: [f64; 4],
}

pub struct Desenho<'a> {
    simbolos: HashMap<String, &'a Element>,
    por_id: HashMap<String, &'a Element>,
    cores: HashMap<i32, Cor>,
    k: f64,
}

fn caixa(a: &[Vec<P>]) -> [f64; 4] {
    let mut c = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for p in a.iter().flatten() {
        c = [c[0].min(p[0]), c[1].min(p[1]), c[2].max(p[0]), c[3].max(p[1])];
    }
    c
}

/// Onde ficam as marcas de um símbolo ao longo de um troço (a mesma regra do Mapper).
pub fn posicoes(total: f64, fim: f64, passo: f64, sempre: bool) -> Vec<f64> {
    if total <= 0.0 || passo <= 0.0 {
        return vec![];
    }
    let cabem = (total - 2.0 * fim).max(0.0) / passo;
    let (baixo, alto) = (cabem.floor(), cabem.ceil());
    let erro = |n: f64| (total - n * passo - 2.0 * fim).abs();
    let n = if erro(alto) <= erro(baixo) { alto } else { baixo };
    if !(sempre || alto > 0.0 || total > 2.0 * fim - passo / 2.0) {
        return vec![];
    }
    let k = total / (n * passo + 2.0 * fim).max(1e-9);
    (0..=n as usize).map(|i| (fim + i as f64 * passo) * k).collect()
}

/// Ponto e direção a uma distância do início.
fn em(l: &[P], s: f64) -> (P, P) {
    let mut antes = 0.0;
    for w in l.windows(2) {
        let d = dist(w[0], w[1]);
        if antes + d >= s && d > 0.0 {
            let u = vezes(sub(w[1], w[0]), 1.0 / d);
            return (som(w[0], vezes(u, s - antes)), u);
        }
        antes += d;
    }
    let n = l.len();
    (l[n - 1], unit(sub(l[n - 1], l[n - 2])))
}

fn fatia(l: &[P], a: f64, b: f64) -> Vec<P> {
    let mut s = vec![em(l, a).0];
    let mut antes = 0.0;
    for w in l.windows(2) {
        antes += dist(w[0], w[1]);
        if antes > a + 1e-6 && antes < b - 1e-6 {
            s.push(w[1]);
        }
    }
    s.push(em(l, b).0);
    s
}

fn deslocar(l: &[P], d: f64) -> Vec<P> {
    let n = l.len();
    (0..n)
        .map(|i| {
            let u = if i > 0 { unit(sub(l[i], l[i - 1])) } else { unit(sub(l[1], l[0])) };
            let v = if i + 1 < n { unit(sub(l[i + 1], l[i])) } else { u };
            let m = unit(som(u, v));
            let c = dot(m, u).max(0.5);
            som(l[i], vezes([-m[1], m[0]], d / c))
        })
        .collect()
}

impl<'a> Desenho<'a> {
    pub fn novo(m: &'a Modelo, paleta: &Paleta) -> Self {
        let s: Vec<&Element> = achar(&m.raiz, "symbols").map(|s| filhos(s, "symbol").collect()).unwrap_or_default();
        let indice = |a: &str| s.iter().filter_map(|e| Some((e.attributes.get(a)?.clone(), *e))).collect();
        Desenho { simbolos: indice("code"), por_id: indice("id"), cores: m.cores(paleta), k: 1.0 / m.um }
    }

    fn manchas(&self, o: &Objeto) -> Vec<Mancha> {
        let mut s = vec![];
        if let Some(e) = self.simbolos.get(&o.codigo) {
            match &o.forma {
                Forma::Ponto(p, g) => self.ponto(e, *p, *g, &mut s),
                Forma::Linha(l) => self.linha(e, &tracos_marcados(l), false, &mut s),
                Forma::Area(a) => self.area(e, &a.iter().map(|a| achatar(a)).collect::<Vec<_>>(), &mut s),
            }
        }
        s
    }

    fn juntar(&self, s: &mut Vec<Mancha>, cor: f64, aneis: Vec<Vec<P>>, unir: bool, limite: Option<Arc<Vec<Vec<P>>>>) {
        if cor >= 0.0 && !aneis.is_empty() {
            let c = match &limite {
                Some(l) => caixa(l),
                None => caixa(&aneis),
            };
            s.push(Mancha { prioridade: cor as i32, aneis, unir, limite, caixa: c });
        }
    }

    fn circulo(&self, c: P, r: f64) -> Vec<P> {
        (0..40).map(|i| (i as f64 / 40.0 * std::f64::consts::TAU).sin_cos()).map(|(y, x)| [c[0] + r * x, c[1] + r * y]).collect()
    }

    fn ponto(&self, e: &Element, c: P, g: f64, s: &mut Vec<Mancha>) {
        let Some(q) = achar(e, "point_symbol") else { return };
        let (r, b) = (num(q, "inner_radius", 0.0) * self.k, num(q, "outer_width", 0.0) * self.k);
        for x in filhos(q, "element") {
            let (Some(sub_s), Some(o)) = (filhos(x, "symbol").next(), filhos(x, "object").next()) else { continue };
            let texto = filhos(o, "coords").next().and_then(|c| c.get_text()).unwrap_or_default().to_string();
            let (sn, cs) = g.sin_cos();
            for (mut a, fechado) in aneis(&ler_coordenadas(&texto)) {
                for v in &mut a {
                    let p = vezes(v.p, self.k);
                    v.p = [p[0] * cs - p[1] * sn + c[0], p[0] * sn + p[1] * cs + c[1]];
                }
                match sub_s.attributes.get("type").map_or("", |t| t.as_str()) {
                    "1" => self.ponto(sub_s, a[0].p, g, s),
                    "2" => {
                        let mut l = achatar(&a);
                        if fechado {
                            l.push(l[0]);
                        }
                        self.linha(sub_s, &[l], fechado, s)
                    }
                    "4" => self.area(sub_s, &[achatar(&a)], s),
                    _ => {}
                }
            }
        }
        if r > 0.0 {
            self.juntar(s, num(q, "inner_color", -1.0), vec![self.circulo(c, r)], false, None);
        }
        if b > 0.0 {
            self.juntar(s, num(q, "outer_color", -1.0), vec![self.circulo(c, r + b), self.circulo(c, r)], false, None);
        }
    }

    /// Traço contínuo com esta largura.
    fn traco(&self, l: &[P], largura: f64, fechado: bool, redondo: bool) -> Vec<Vec<P>> {
        let mut p: Vec<P> = vec![];
        for &q in l {
            if p.last().map_or(true, |&a| dist(a, q) > 1e-3) {
                p.push(q);
            }
        }
        if p.len() < 2 {
            return vec![];
        }
        let m = largura / 2.0;
        let mut s: Vec<Vec<P>> = vec![];
        let mut por = |mut a: Vec<P>| {
            if area(&a) < 0.0 {
                a.reverse();
            }
            s.push(a);
        };
        for w in p.windows(2) {
            let u = vezes(unit(sub(w[1], w[0])), m);
            let n = [-u[1], u[0]];
            por(vec![som(w[0], n), som(w[1], n), sub(w[1], n), sub(w[0], n)]);
        }
        let n = p.len();
        let mut unioes: Vec<(P, P, P)> = p.windows(3).map(|w| (w[0], w[1], w[2])).collect();
        if fechado {
            unioes.push((p[n - 2], p[0], p[1]));
        }
        for (a, b, c) in unioes {
            let (u, v) = (unit(sub(b, a)), unit(sub(c, b)));
            let lado = if cruz(u, v) > 0.0 { -m } else { m };
            let (x, y) = (som(b, vezes([-u[1], u[0]], lado)), som(b, vezes([-v[1], v[0]], lado)));
            let mut t = vec![b, x];
            let c = (1.0 + dot(u, v)).max(0.0) / 2.0;
            if c.sqrt() > 0.25 {
                let meio = unit(sub(som(x, y), vezes(b, 2.0)));
                t.push(som(b, vezes(meio, m / c.sqrt())));
            }
            t.push(y);
            por(t);
        }
        if redondo && !fechado {
            por(self.circulo(p[0], m));
            por(self.circulo(p[n - 1], m));
        }
        s
    }

    /// Traços de uma linha e o centro de cada grupo de marcas, com a direção.
    fn repartir(&self, q: &Element, partes: &[Vec<P>]) -> (Vec<Vec<P>>, Vec<(P, P)>) {
        let k = self.k;
        let sim = |a: &str| q.attributes.get(a).is_some_and(|v| v == "true");
        let (tracejada, sempre) = (sim("dashed"), sim("show_at_least_one_symbol"));
        let mut tracos: Vec<Vec<P>> = vec![];
        let mut marcas: Vec<(P, P)> = vec![];
        for (i, l) in partes.iter().enumerate() {
            let total = comprimento(l);
            if l.len() < 2 || total < 1e-6 {
                continue;
            }
            if tracejada {
                let (t, f) = (num(q, "dash_length", 4000.0) * k, num(q, "break_length", 1000.0) * k);
                // Num ponto de traço há o meio de um traço: cada parte tem metade dele.
                let (antes, depois) = (i > 0, i + 1 < partes.len());
                let meias = (f64::from(antes) + f64::from(depois)) * t / 2.0;
                let n = ((total - t + meias) / (t + f)).round().max(0.0);
                let natural = n * (t + f) + t - meias;
                let r = if natural > 0.0 { total / natural } else { 1.0 };
                let inicio = if antes { t / 2.0 } else { 0.0 };
                for j in 0..=n as usize {
                    let a = (j as f64 * (t + f) - inicio).max(0.0) * r;
                    let b = if j as f64 == n { total } else { (j as f64 * (t + f) + t - inicio) * r };
                    tracos.push(fatia(l, a, b));
                    if j == 0 && antes {
                        marcas.push(em(l, 0.0));
                    } else if j as f64 != n || !depois {
                        marcas.push(em(l, (a + b) / 2.0));
                    }
                }
            } else {
                tracos.push(l.clone());
                let (passo, fim) = (num(q, "segment_length", 4000.0) * k, num(q, "end_length", 0.0) * k);
                let lugares = if fim > 0.0 {
                    posicoes(total, fim, passo, sempre)
                } else {
                    let n = (total / passo.max(1e-9)).round().max(1.0) as usize;
                    (0..=n).map(|i| total * i as f64 / n as f64).collect()
                };
                marcas.extend(lugares.into_iter().map(|s| em(l, s)));
            }
        }
        (tracos, marcas)
    }

    /// Onde o símbolo põe cada marca ao longo da linha.
    pub fn marcas(&self, codigo: &str, l: &[No]) -> Vec<P> {
        let Some(q) = self.simbolos.get(codigo).and_then(|e| filhos(e, "line_symbol").next()) else { return vec![] };
        let (n, entre) = (num(q, "mid_symbols_per_spot", 1.0), num(q, "mid_symbol_distance", 0.0) * self.k);
        let marcas = self.repartir(q, &tracos_marcados(l)).1;
        // Um símbolo com vários elementos, como os dentes da vedação, tem uma marca no início de cada um.
        let mut inicios: Vec<f64> = vec![];
        if let Some(elementos) = q.get_child("mid_symbol").and_then(|m| m.get_child("symbol")).and_then(|s| s.get_child("point_symbol")) {
            for c in filhos(elementos, "element").filter_map(|e| e.get_child("object")?.get_child("coords")?.get_text()) {
                inicios.extend(c.split(' ').next().and_then(|x| x.parse::<f64>().ok()).map(|x| x * self.k));
            }
        }
        if inicios.is_empty() {
            inicios.push(0.0);
        }
        let grupo = |(p, u): (P, P)| {
            let inicios = inicios.clone();
            (0..n as usize).flat_map(move |i| {
                inicios.clone().into_iter().map(move |x| som(p, vezes(u, (i as f64 - (n - 1.0) / 2.0) * entre + x)))
            })
        };
        marcas.into_iter().flat_map(grupo).collect()
    }

    fn linha(&self, e: &Element, partes: &[Vec<P>], fechado: bool, s: &mut Vec<Mancha>) {
        if e.attributes.get("type").is_some_and(|t| t == "16") {
            return self.combinado(e, &mut |x| self.linha(x, partes, fechado, s));
        }
        let Some(q) = filhos(e, "line_symbol").next() else { return };
        let k = self.k;
        let largura = num(q, "line_width", 0.0) * k;
        let (tracos, marcas) = self.repartir(q, partes);
        if largura > 0.0 {
            let redondo = num(q, "cap_style", 0.0) == 1.0;
            let unir = fechado && tracos.len() == 1;
            let a: Vec<_> = tracos.iter().flat_map(|t| self.traco(t, largura, unir, redondo)).collect();
            self.juntar(s, num(q, "color", -1.0), a, true, None);
        }
        let bordas: Vec<&Element> = filhos(q, "borders").flat_map(|b| filhos(b, "border")).collect();
        for (i, b) in bordas.iter().enumerate() {
            let d = largura / 2.0 + num(b, "shift", 0.0) * k;
            for sinal in [1.0, -1.0] {
                if bordas.len() == 1 || (i == 0) == (sinal > 0.0) {
                    let a = tracos.iter().flat_map(|t| self.traco(&deslocar(t, sinal * d), num(b, "width", 0.0) * k, false, false));
                    self.juntar(s, num(b, "color", -1.0), a.collect(), true, None);
                }
            }
        }
        if let Some(x) = filhos(q, "mid_symbol").next().and_then(|m| filhos(m, "symbol").next()) {
            let n = num(q, "mid_symbols_per_spot", 1.0);
            let entre = num(q, "mid_symbol_distance", 0.0) * k;
            for (p, u) in marcas {
                for i in 0..n as usize {
                    self.ponto(x, som(p, vezes(u, (i as f64 - (n - 1.0) / 2.0) * entre)), u[1].atan2(u[0]), s);
                }
            }
        }
        if let Some(x) = filhos(q, "dash_symbol").next().and_then(|m| filhos(m, "symbol").next()) {
            for l in partes.iter().skip(1) {
                let (p, u) = em(l, 0.0);
                self.ponto(x, p, u[1].atan2(u[0]), s);
            }
        }
        for (nome, inicio) in [("start_symbol", true), ("end_symbol", false)] {
            if let Some(x) = filhos(q, nome).next().and_then(|m| filhos(m, "symbol").next()) {
                if let (Some(a), Some(b)) = (partes.first(), partes.last()) {
                    let (p, u) = if inicio { em(a, 0.0) } else { em(b, f64::MAX) };
                    self.ponto(x, p, u[1].atan2(u[0]), s);
                }
            }
        }
    }

    fn combinado(&self, e: &Element, f: &mut dyn FnMut(&Element)) {
        for p in filhos(e, "combined_symbol").flat_map(|c| filhos(c, "part")) {
            let x = match p.attributes.get("symbol") {
                Some(i) => self.por_id.get(i).copied(),
                None => filhos(p, "symbol").next(),
            };
            if let Some(x) = x {
                f(x);
            }
        }
    }

    fn area(&self, e: &Element, a: &[Vec<P>], s: &mut Vec<Mancha>) {
        match e.attributes.get("type").map_or("", |t| t.as_str()) {
            "16" => return self.combinado(e, &mut |x| self.area(x, a, s)),
            "2" => {
                for l in a {
                    let mut l = l.clone();
                    l.push(l[0]);
                    self.linha(e, &[l], true, s);
                }
                return;
            }
            _ => {}
        }
        let Some(q) = filhos(e, "area_symbol").next() else { return };
        self.juntar(s, num(q, "inner_color", -1.0), a.to_vec(), false, None);
        let limite = Arc::new(a.to_vec());
        let c = caixa(a);
        for p in filhos(q, "pattern") {
            let g = -num(p, "angle", 0.0).rem_euclid(std::f64::consts::PI);
            let (u, n) = ([g.cos(), g.sin()], [-g.sin(), g.cos()]);
            // Numa trama inclinada, o Mapper conta a distância ao longo da linha ao contrário.
            let sentido = if (2.0 * g).sin().abs() > 1e-6 { -1.0 } else { 1.0 };
            let passo = num(p, "line_spacing", 0.0) * self.k;
            if passo <= 0.0 {
                continue;
            }
            let cantos = [[c[0], c[1]], [c[2], c[1]], [c[0], c[3]], [c[2], c[3]]];
            let extremos = |d: P| {
                let v = cantos.map(|p| dot(p, d));
                (v.iter().copied().fold(f64::MAX, f64::min), v.iter().copied().fold(f64::MIN, f64::max))
            };
            let ((a0, a1), (b0, b1)) = (extremos(u), extremos(n));
            let desvio = num(p, "line_offset", 0.0) * self.k;
            let mut partes: Vec<Mancha> = vec![];
            for i in ((b0 - desvio) / passo).floor() as i64 - 1..=((b1 - desvio) / passo).ceil() as i64 + 1 {
                let v = i as f64 * passo + desvio;
                let onde = |t: f64| som(vezes(u, t), vezes(n, v));
                if p.attributes.get("type").is_some_and(|t| t == "1") {
                    let l = [onde(a0 - 5.0), onde(a1 + 5.0)];
                    self.juntar(&mut partes, num(p, "color", -1.0), self.traco(&l, num(p, "line_width", 0.0) * self.k, false, false), true, None);
                } else if let Some(x) = filhos(p, "symbol").next() {
                    let (entre, d) = (num(p, "point_distance", 0.0) * self.k, sentido * num(p, "offset_along_line", 0.0) * self.k);
                    if entre <= 0.0 {
                        continue;
                    }
                    for j in ((a0 - d) / entre).floor() as i64 - 1..=((a1 - d) / entre).ceil() as i64 + 1 {
                        self.ponto(x, onde(j as f64 * entre + d), 0.0, &mut partes);
                    }
                }
            }
            for prioridade in partes.iter().map(|m| m.prioridade).collect::<std::collections::BTreeSet<_>>() {
                let a = partes.iter().filter(|m| m.prioridade == prioridade).flat_map(|m| m.aneis.clone()).collect();
                self.juntar(s, prioridade as f64, a, true, Some(limite.clone()));
            }
        }
    }

    pub fn imagem(&self, objetos: &[Objeto], w: usize, h: usize) -> Imagem {
        let mut m: Vec<Mancha> = objetos.par_iter().flat_map_iter(|o| self.manchas(o)).collect();
        // Primeiro o que se imprime por baixo.
        m.par_sort_by_key(|m| -m.prioridade);
        let (nx, ny) = (w.div_ceil(LADO), h.div_ceil(LADO));
        let mut celas: Vec<Vec<u32>> = vec![vec![]; nx * ny];
        for (i, m) in m.iter().enumerate() {
            let q = |v: f64, n: usize| ((v / LADO as f64).floor().max(0.0) as usize).min(n - 1);
            if m.caixa[2] < -1.0 || m.caixa[3] < -1.0 || m.caixa[0] > w as f64 || m.caixa[1] > h as f64 {
                continue;
            }
            for y in q(m.caixa[1] - 1.0, ny)..=q(m.caixa[3] + 1.0, ny) {
                for x in q(m.caixa[0] - 1.0, nx)..=q(m.caixa[2] + 1.0, nx) {
                    celas[y * nx + x].push(i as u32);
                }
            }
        }
        let pecas: Vec<Vec<Cor>> = celas
            .par_iter()
            .enumerate()
            .map(|(i, quais)| {
                let o = [(i % nx * LADO) as f64, (i / nx * LADO) as f64];
                let n = LADO * FINO;
                let mut tela = vec![[255u8; 3]; n * n];
                let mut limite = vec![false; n * n];
                for &j in quais {
                    let m = &m[j as usize];
                    let cor = self.cores.get(&m.prioridade).copied().unwrap_or([255, 0, 255]);
                    if let Some(l) = &m.limite {
                        limite.fill(false);
                        encher(l, false, o, n, |a, b| limite[a..b].fill(true));
                        encher(&m.aneis, m.unir, o, n, |a, b| {
                            for q in a..b {
                                if limite[q] {
                                    tela[q] = cor;
                                }
                            }
                        });
                    } else {
                        encher(&m.aneis, m.unir, o, n, |a, b| tela[a..b].fill(cor));
                    }
                }
                let mut s = Vec::with_capacity(LADO * LADO);
                for y in 0..LADO {
                    for x in 0..LADO {
                        let mut c = [0u32; 3];
                        for b in 0..FINO {
                            let l = (y * FINO + b) * n + x * FINO;
                            for q in &tela[l..l + FINO] {
                                for k in 0..3 {
                                    c[k] += q[k] as u32;
                                }
                            }
                        }
                        let t = (FINO * FINO) as u32;
                        s.push(c.map(|v| ((v + t / 2) / t) as u8));
                    }
                }
                s
            })
            .collect();
        let mut s = Grelha::nova(w, h, [255u8; 3]);
        for y in 0..h {
            for x in 0..w {
                s.v[y * w + x] = pecas[y / LADO * nx + x / LADO][y % LADO * LADO + x % LADO];
            }
        }
        s
    }
}


/// Divide a linha nos seus pontos de traço.
fn tracos_marcados(l: &[No]) -> Vec<Vec<P>> {
    let mut s = vec![];
    let mut inicio = 0;
    for i in 1..l.len() {
        if l[i].m & TRACO != 0 || i + 1 == l.len() {
            let mut t = achatar(&l[inicio..=i]);
            if t.len() == 1 {
                t.push(l[i].p);
            }
            s.push(t);
            inicio = i;
        }
    }
    s
}

/// Percorre os troços horizontais cobertos por um polígono, numa peça de n por n subdivisões.
fn encher(aneis: &[Vec<P>], unir: bool, origem: P, n: usize, mut f: impl FnMut(usize, usize)) {
    let k = FINO as f64;
    let q = |p: P| [(p[0] - origem[0] + 0.5) * k, (p[1] - origem[1] + 0.5) * k];
    let mut lados: Vec<(f64, f64, f64, f64, i32)> = vec![];
    for a in aneis {
        for i in 0..a.len() {
            let (p, r) = (q(a[i]), q(a[(i + 1) % a.len()]));
            if p[1] == r[1] {
                continue;
            }
            let (c, b, s) = if p[1] < r[1] { (p, r, 1) } else { (r, p, -1) };
            if b[1] > 0.0 && c[1] < n as f64 {
                lados.push((c[1], b[1], c[0], (b[0] - c[0]) / (b[1] - c[1]), s));
            }
        }
    }
    if lados.is_empty() {
        return;
    }
    let mut linhas: Vec<Vec<(f64, i32)>> = vec![vec![]; n];
    for (y0, y1, x, m, s) in lados {
        let a = (y0 - 0.5).ceil().max(0.0) as usize;
        let b = (y1 - 0.5).ceil().min(n as f64).max(0.0) as usize;
        for (y, l) in linhas.iter_mut().enumerate().take(b).skip(a) {
            l.push((x + (y as f64 + 0.5 - y0) * m, s));
        }
    }
    for (y, l) in linhas.iter_mut().enumerate() {
        l.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut volta = 0;
        let mut inicio = 0.0;
        for &(x, s) in l.iter() {
            let antes = volta;
            volta = if unir { volta + s } else { volta ^ 1 };
            if antes == 0 {
                inicio = x;
            } else if volta == 0 {
                let c = |v: f64| (v - 0.5).ceil().clamp(0.0, n as f64) as usize;
                let (a, b) = (c(inicio), c(x));
                if b > a {
                    f(y * n + a, y * n + b);
                }
            }
        }
    }
}

/// Píxeis de cada imagem sem cor parecida na outra, a um píxel de distância.
pub fn diferenca(a: &Imagem, b: &Imagem) -> (Mascara, Mascara) {
    let falta = |x: &Imagem, y: &Imagem| {
        let v = (0..x.v.len())
            .into_par_iter()
            .map(|i| {
                let (c, l) = ((i % x.w) as i64, (i / x.w) as i64);
                let p = x.v[i];
                !(-1..=1).any(|d| {
                    (-1..=1).any(|e| {
                        let (u, v) = (c + e, l + d);
                        u >= 0 && v >= 0 && u < x.w as i64 && v < x.h as i64 && {
                            let q = y.v[v as usize * x.w + u as usize];
                            (0..3).all(|k| (p[k] as i32 - q[k] as i32).abs() <= 48)
                        }
                    })
                })
            })
            .collect();
        Grelha { w: x.w, h: x.h, v }
    };
    (falta(a, b), falta(b, a))
}

/// Percentagem de píxeis diferentes, entre os que não são brancos nas duas imagens.
pub fn erro(a: &Imagem, b: &Imagem, d: &(Mascara, Mascara)) -> f64 {
    let maus = d.0.v.iter().zip(&d.1.v).filter(|(&x, &y)| x || y).count();
    let todos = a.v.iter().zip(&b.v).filter(|(&x, &y)| x != [255; 3] || y != [255; 3]).count();
    100.0 * maus as f64 / todos.max(1) as f64
}
