//! Linhas: ligações por baixo do que as tapa, tracejados, pontilhados e símbolo de cada uma.

use crate::curvas::*;
use crate::grafo::*;
use crate::imagem::{interpolar, Grelha, Mascara};
use crate::morfologia::Mancha;

pub const EIXO: Ajuste = Ajuste { tolerancia: 0.15, quina: 50.0, braco: 8.0 };

/// Uma linha reconhecida, com os sítios em que a tinta se interrompe.
#[derive(Clone, Debug)]
pub struct Linha {
    pub l: Vec<P>,
    pub largura: f64,
    pub fechada: bool,
    /// Traços visíveis, em distância ao início; só com mais de um há tracejado.
    pub tracos: Vec<(f64, f64)>,
}

impl Linha {
    pub fn inteira(l: Vec<P>, largura: f64, fechada: bool) -> Self {
        let c = comprimento(&l) + if fechada { dist(l[0], l[l.len() - 1]) } else { 0.0 };
        Linha { tracos: vec![(0.0, c)], l, largura, fechada }
    }
    pub fn comprimento(&self) -> f64 {
        comprimento(&self.l)
    }
    fn invertida(mut self) -> Self {
        let c = self.comprimento();
        self.l.reverse();
        self.tracos = self.tracos.iter().rev().map(|&(a, b)| (c - b, c - a)).collect();
        self
    }
    /// Continua noutra linha; com `falha` fica um intervalo entre traços.
    fn seguida(mut self, o: Linha, falha: bool) -> Self {
        let c = self.comprimento();
        let g = dist(self.l[self.l.len() - 1], o.l[0]);
        let (a, b) = (c, o.comprimento());
        self.largura = (self.largura * a + o.largura * b) / (a + b).max(1e-9);
        let mut t = o.tracos.iter().map(|&(p, q)| (p + c + g, q + c + g));
        if !falha {
            if let (Some(u), Some(p)) = (self.tracos.last_mut(), t.next()) {
                u.1 = p.1;
            }
        }
        self.tracos.extend(t);
        // Uma ligação longa leva pontos intermédios, para o ajuste a ver.
        let (p, q) = (self.l[self.l.len() - 1], o.l[0]);
        if g > 1.5 {
            let u = vezes(saida(&self.l, false, 0.0, 8.0), -1.0);
            let v = saida(&o.l, true, 0.0, 8.0);
            let (c1, c2) = (som(p, vezes(u, g / 3.0)), sub(q, vezes(v, g / 3.0)));
            let m = achatar(&[No { p, m: CURVA }, no(c1), no(c2), no(q)]);
            self.l.extend(reamostrar(&m, 1.0).into_iter().skip(1));
            self.l.extend(o.l.into_iter().skip(1));
        } else if g < 0.5 {
            self.l.extend(o.l.into_iter().skip(1));
        } else {
            self.l.extend(o.l);
        }
        self
    }
}

impl Linha {
    /// Tira meia largura a uma das pontas.
    fn encurtar(&mut self, inicio: bool) {
        let c = self.comprimento();
        let m = (self.largura / 2.0).min(c / 3.0);
        self.l = if inicio { troco_de(&self.l, m, c) } else { troco_de(&self.l, 0.0, c - m) };
        self.tracos = vec![(0.0, self.comprimento())];
    }
}

pub struct Ligar<'a> {
    /// Tinta própria e tudo o que se imprime por cima dela.
    pub tapa: &'a Mascara,
    /// Maior intervalo tapado, e intervalos à vista (mínimo e máximo).
    pub tapado: f64,
    /// Parte de um intervalo que tem de estar tapada.
    pub coberto: f64,
    pub falha: (f64, f64),
    /// Maior comprimento de um traço, para haver tracejado.
    pub traco: f64,
    /// Diferença de largura aceite.
    pub largura: f64,
}

/// Num cruzamento de traços grossos o esqueleto entorta-se. Duas linhas que se continuam a direito
/// através dele passam a uma só, e saem os bocados que ficam por baixo.
///
/// `tinta` é tudo o que é desta cor; só contam linhas com pelo menos `largura`, até à distância `alcance`.
pub fn atravessar(mut v: Vec<Linha>, tinta: &Mascara, largura: f64, alcance: f64) -> Vec<Linha> {
    const TORTO: f64 = 6.0;
    let mut pontes: Vec<(P, P, f64)> = vec![];
    loop {
        // Cada ponta, já sem a parte torta: (linha, é o início, sítio, direção para fora).
        let mut pontas = vec![];
        for (i, l) in v.iter().enumerate().filter(|x| !x.1.fechada && x.1.largura >= largura && x.1.comprimento() > 4.0 * TORTO) {
            for ini in [true, false] {
                let c = l.comprimento();
                let resto = if ini { troco_de(&l.l, TORTO, c) } else { troco_de(&l.l, 0.0, c - TORTO) };
                let p = if ini { resto[0] } else { resto[resto.len() - 1] };
                pontas.push((i, ini, p, vezes(saida(&resto, ini, 0.0, 18.0), -1.0)));
            }
        }
        let mut melhor: Option<(f64, usize, usize)> = None;
        for (x, a) in pontas.iter().enumerate() {
            for (y, b) in pontas.iter().enumerate().skip(x + 1) {
                let g = dist(a.2, b.2);
                let w = v[a.0].largura.min(v[b.0].largura);
                if a.0 == b.0 || g > alcance || g < 2.5 * TORTO || (v[a.0].largura - v[b.0].largura).abs() > 1.0 {
                    continue;
                }
                let d = unit(sub(b.2, a.2));
                let torto = angulo(a.3, d) + angulo(b.3, vezes(d, -1.0));
                let n = [-d[1], d[0]];
                let cheio = (0..=g as usize).all(|k| {
                    [-0.3, 0.0, 0.3].iter().all(|&t| {
                        let p = som(som(a.2, vezes(d, k as f64)), vezes(n, t * w));
                        tinta.ou(p[0].round() as i64, p[1].round() as i64, false)
                    })
                });
                if torto < 14.0 && cheio && melhor.is_none_or(|m| torto < m.0) {
                    melhor = Some((torto, x, y));
                }
            }
        }
        let Some((_, x, y)) = melhor else { break };
        let ((i, ini_i, a, _), (j, ini_j, b, _)) = (pontas[x], pontas[y]);
        let cortada = |k: usize, ini: bool| {
            let (l, c) = (&v[k], v[k].comprimento());
            let l2 = if ini { troco_de(&l.l, TORTO, c) } else { troco_de(&l.l, 0.0, c - TORTO) };
            Linha::inteira(l2, l.largura, false)
        };
        let (p, q) = (cortada(i, ini_i), cortada(j, ini_j));
        let p = if ini_i { p.invertida() } else { p };
        let q = if ini_j { q } else { q.invertida() };
        let mut l = p.l;
        l.extend(reamostrar(&[a, b], 1.0).into_iter().skip(1));
        l.extend(q.l.into_iter().skip(1));
        pontes.push((a, b, (p.largura + q.largura) / 2.0));
        v[i] = Linha::inteira(l, (p.largura + q.largura) / 2.0, false);
        v.remove(j);
    }
    v.retain(|l| {
        l.comprimento() > alcance / 2.0 || !pontes.iter().any(|&(a, b, w)| l.l.iter().all(|&p| ao_segmento(p, a, b) < 0.6 * w))
    });
    v
}

/// Liga as pontas que se continuam: por baixo de outra tinta, ou de traço em traço.
pub fn ligar(mut v: Vec<Linha>, r: &Ligar) -> Vec<Linha> {
    // Candidatos: (nota, linha a, é o início, linha b, é o início, falha).
    let mut pontas = vec![];
    for (i, l) in v.iter().enumerate() {
        if !l.fechada {
            for ini in [true, false] {
                let p = if ini { l.l[0] } else { l.l[l.l.len() - 1] };
                pontas.push((i, ini, p, vezes(saida(&l.l, ini, 0.0, 9.0), -1.0), l.largura));
            }
        }
    }
    let maximo = r.tapado.max(r.falha.1);
    let mut c = vec![];
    let mut voltas = vec![];
    for (x, a) in pontas.iter().enumerate() {
        for (y, b) in pontas.iter().enumerate().skip(x + 1) {
            let g = dist(a.2, b.2);
            if g > maximo || (a.4 - b.4).abs() > r.largura || a.0 == b.0 && v[a.0].comprimento() < 20.0 {
                continue;
            }
            let d = if g > 0.5 { unit(sub(b.2, a.2)) } else { a.3 };
            let (ga, gb) = (angulo(a.3, d), angulo(b.3, vezes(d, -1.0)));
            let n = (g.ceil() as usize).max(1);
            let coberto = (0..=n)
                .filter(|&k| {
                    let p = som(a.2, vezes(sub(b.2, a.2), k as f64 / n as f64));
                    r.tapa.ou(p[0].round() as i64, p[1].round() as i64, false)
                })
                .count() as f64
                / (n + 1) as f64;
            // Curva muito fechada: os dois braços acabam lado a lado, na mesma mancha de tinta.
            let lisas = v[a.0].tracos.len() == 1 && v[b.0].tracos.len() == 1;
            if r.tapado > 0.0 && lisas && g < 3.5 * a.4 && coberto > 0.99 && angulo(a.3, b.3) < 60.0 {
                voltas.push((1000.0 + g, x, y, false));
                continue;
            }
            let limite = if g < 4.0 { 60.0 } else { 38.0 };
            if ga > limite || gb > limite || angulo(a.3, vezes(b.3, -1.0)) > 65.0 {
                continue;
            }
            let curto = v[a.0].tracos.iter().chain(&v[b.0].tracos).map(|t| t.1 - t.0).fold(f64::MAX, f64::min) < r.traco;
            let nota = g + 0.35 * (ga + gb) + 3.0 * (a.4 - b.4).abs();
            if coberto > r.coberto && g <= r.tapado {
                c.push((nota * 0.8, x, y, false));
            } else if g >= r.falha.0 && g <= r.falha.1 && curto {
                c.push((nota, x, y, true));
            }
        }
    }
    c.extend(voltas);
    c.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut par = vec![None; pontas.len()];
    for (nota, x, y, f) in c {
        if par[x].is_none() && par[y].is_none() {
            if nota >= 1000.0 {
                // As pontas foram levadas até à orla: recuam até ao meio do traço.
                for k in [x, y] {
                    v[pontas[k].0].encurtar(pontas[k].1);
                }
            }
            par[x] = Some((y, f));
            par[y] = Some((x, f));
        }
    }
    // As duas pontas de uma linha são seguidas na lista de pontas.
    let onde: std::collections::HashMap<(usize, bool), usize> = pontas.iter().enumerate().map(|(k, p)| ((p.0, p.1), k)).collect();
    let mut usada = vec![false; v.len()];
    let mut saida_v = vec![];
    let mut tirar: Vec<Option<Linha>> = v.drain(..).map(Some).collect();
    for i in 0..tirar.len() {
        if usada[i] {
            continue;
        }
        if tirar[i].as_ref().unwrap().fechada {
            usada[i] = true;
            saida_v.push(tirar[i].take().unwrap());
            continue;
        }
        // Recua até à primeira linha da cadeia.
        let (mut k, mut ini) = (i, true);
        let mut anel = false;
        while let Some((o, _)) = par[onde[&(k, ini)]] {
            let (_, lado, ..) = pontas[o];
            k = pontas[o].0;
            ini = !lado;
            if k == i && ini {
                anel = true;
                break;
            }
        }
        usada[k] = true;
        let mut l = tirar[k].take().unwrap();
        if !ini {
            l = l.invertida();
        }
        let mut fim = !ini;
        let mut ultima_falha = false;
        while let Some((o, f)) = par[onde[&(k, fim)]] {
            let (j, lado, ..) = pontas[o];
            if usada[j] {
                ultima_falha = f;
                break;
            }
            usada[j] = true;
            let b = tirar[j].take().unwrap();
            l = l.seguida(if lado { b } else { b.invertida() }, f);
            k = j;
            fim = !lado;
        }
        if anel {
            let g = dist(l.l[0], l.l[l.l.len() - 1]);
            l.fechada = true;
            if !ultima_falha {
                let c = l.comprimento() + g;
                if l.tracos.len() == 1 {
                    l.tracos = vec![(0.0, c)];
                } else {
                    // O último traço continua no primeiro.
                    let p = l.tracos.remove(0);
                    l.tracos.last_mut().unwrap().1 = c + p.1;
                }
            }
        }
        saida_v.push(l);
    }
    saida_v
}

/// Ponto a uma distância do início, também numa linha fechada.
pub fn ponto_em(l: &[P], s: f64) -> P {
    let mut antes = 0.0;
    for w in l.windows(2) {
        let d = dist(w[0], w[1]);
        if antes + d >= s {
            return som(w[0], vezes(sub(w[1], w[0]), ((s - antes) / d.max(1e-9)).max(0.0)));
        }
        antes += d;
    }
    l[l.len() - 1]
}

pub fn troco_de(l: &[P], a: f64, b: f64) -> Vec<P> {
    let mut s = vec![ponto_em(l, a)];
    let mut antes = 0.0;
    for w in l.windows(2) {
        antes += dist(w[0], w[1]);
        if antes > a + 0.2 && antes < b - 0.2 {
            s.push(w[1]);
        }
    }
    s.push(ponto_em(l, b));
    s
}

/// Divide uma linha tracejada nos menos objetos possíveis, de modo que os traços do símbolo
/// caiam onde a imagem os tem.
///
/// Cada objeto começa e acaba com um traço inteiro, e o símbolo estica por igual os traços e os
/// intervalos. Um traço muito comprido é o encontro de dois objetos.
pub fn dividir(t: &[(f64, f64)], traco: f64, falha: f64, tolerancia: f64) -> Vec<(f64, f64)> {
    divisao(t, traco, falha, tolerancia).0
}

/// Quanto se afastam da imagem as falhas de um troço de linha tracejada. De cada ponta diz-se onde fica e se é um ponto
/// de traço, em que o troço começa ou acaba com meio traço.
pub fn desvio_das_falhas(t: &[(f64, f64)], a: (f64, bool), b: (f64, bool), traco: f64, falha: f64) -> f64 {
    let c = b.0 - a.0;
    let meias = (f64::from(a.1) + f64::from(b.1)) * traco / 2.0;
    let n = ((c - traco + meias) / (traco + falha)).round().max(0.0);
    let r = c / (n * (traco + falha) + traco - meias);
    let reais: Vec<(f64, f64)> = t.windows(2).map(|w| (w[0].1, w[1].0)).filter(|f| f.0 > a.0 && f.1 < b.0).collect();
    if reais.len() != n as usize {
        return f64::MAX;
    }
    let inicio = if a.1 { traco / 2.0 } else { 0.0 };
    reais.iter().enumerate().map(|(j, f)| {
        let x = a.0 + (j as f64 * (traco + falha) + traco - inicio) * r;
        (x - f.0).abs().max((x + falha * r - f.1).abs())
    }).fold(0.0, f64::max)
}

/// Número de objetos necessários, mais o que falta para baterem certo.
pub fn custo_tracejado(t: &[(f64, f64)], traco: f64, falha: f64, tolerancia: f64) -> f64 {
    divisao(t, traco, falha, tolerancia).1
}

fn divisao(t: &[(f64, f64)], traco: f64, falha: f64, tolerancia: f64) -> (Vec<(f64, f64)>, f64) {
    // Pontos onde um objeto pode acabar ou começar: limites dos traços, e o interior dos longos.
    let mut e: Vec<(f64, usize, bool)> = vec![];
    for (i, &(a, b)) in t.iter().enumerate() {
        e.push((a, i, true));
        if b - a > 1.4 * traco {
            let n = ((b - a) / traco).round().max(2.0) as usize;
            for k in 1..n {
                e.push((a + (b - a) * k as f64 / n as f64, i, false));
                e.push((a + (b - a) * k as f64 / n as f64, i, true));
            }
        }
        e.push((b, i, false));
    }
    // Custo de desenhar um objeto entre dois limites.
    let custo = |a: (f64, usize), b: (f64, usize)| {
        let c = b.0 - a.0;
        let n = ((c + falha) / (traco + falha)).round().max(1.0);
        let r = c / (n * traco + (n - 1.0) * falha);
        let mut pior: f64 = 0.0;
        let falhas = b.1 - a.1;
        if n as usize - 1 != falhas {
            return f64::MAX;
        }
        for k in 0..falhas {
            let x = a.0 + ((k + 1) as f64 * traco + k as f64 * falha) * r;
            let real = (t[a.1 + k].1, t[a.1 + k + 1].0);
            pior = pior.max((x - real.0).abs()).max((x + falha * r - real.1).abs());
        }
        pior
    };
    let n = e.len();
    let mut melhor = vec![(f64::MAX, usize::MAX); n];
    for j in 0..n {
        if e[j].2 {
            continue;
        }
        for i in 0..j {
            if !e[i].2 {
                continue;
            }
            // O objeto anterior acaba logo antes deste.
            let base = if i == 0 { 0.0 } else { melhor[i - 1].0 };
            if base == f64::MAX || i > 0 && e[i - 1].2 {
                continue;
            }
            let c = custo((e[i].0, e[i].1), (e[j].0, e[j].1));
            if c == f64::MAX {
                continue;
            }
            let c = base + 1.0 + if c > tolerancia { 2.0 * (c - tolerancia) } else { 0.02 * c };
            if c < melhor[j].0 {
                melhor[j] = (c, i);
            }
        }
    }
    let mut s = vec![];
    let mut j = n - 1;
    while melhor[j].1 != usize::MAX {
        let i = melhor[j].1;
        s.push((e[i].0, e[j].0));
        if i == 0 {
            break;
        }
        j = i - 1;
    }
    s.reverse();
    if s.is_empty() {
        s.push((t[0].0, t[t.len() - 1].1));
    }
    // Um objeto de um só traço também não deve esticar muito.
    let estica: f64 = s.iter().map(|&(a, b)| (1.0 - (b - a) / traco).max(0.0)).sum();
    (s, melhor[n - 1].0 + 0.5 * estica)
}

/// Linha quebrada de troços retos, para vedações e muros, que têm sinais encostados ao traço.
///
/// Cada reta ajusta-se aos pontos de um troço sem contar os mais desviados pelos sinais.
pub fn poligonal(l: &[P], tolerancia: f64) -> Anel {
    fn cortar(l: &[P], a: usize, b: usize, t: f64, s: &mut Vec<usize>) {
        let (d, i) = (a + 1..b).map(|i| (ao_segmento(l[i], l[a], l[b]), i)).fold((0.0, a), |x, y| if y.0 > x.0 { y } else { x });
        if d > t {
            cortar(l, a, i, t, s);
            s.push(i);
            cortar(l, i, b, t, s);
        }
    }
    let n = l.len() - 1;
    let mut c = vec![0];
    cortar(l, 0, n, tolerancia, &mut c);
    c.push(n);
    // Um troço minúsculo entre dois longos é o canto arredondado pelo esqueleto.
    // Se a linha volta para trás, é o fundo de um U.
    let volta = |c: &[usize], k: usize| dot(unit(sub(l[c[k]], l[c[k - 1]])), unit(sub(l[c[k + 2]], l[c[k + 1]]))) < -0.5;
    while let Some(k) = (1..c.len().saturating_sub(2)).find(|&k| dist(l[c[k]], l[c[k + 1]]) < 10.0 && !volta(&c, k)) {
        c[k] = (c[k] + c[k + 1]) / 2;
        c.remove(k + 1);
    }
    let retas: Vec<(P, P)> = c
        .windows(2)
        .map(|w| {
            let folga = ((w[1] - w[0]) / 5).min(6);
            let mut p = l[w[0] + folga..=w[1] - folga].to_vec();
            if p.len() < 2 {
                p = vec![l[w[0]], l[w[1]]];
            }
            let mut r = reta(&p);
            for _ in 0..4 {
                let d: Vec<f64> = p.iter().map(|&q| cruz(r.1, sub(q, r.0)).abs()).collect();
                let m = mediana(&d).max(0.05);
                let bons: Vec<P> = p.iter().zip(&d).filter(|(_, &d)| d <= 1.6 * m).map(|(&q, _)| q).collect();
                if bons.len() < 6 || bons.len() == p.len() {
                    break;
                }
                p = bons;
                r = reta(&p);
            }
            r
        })
        .collect();
    let projetar = |p: P, r: (P, P)| som(r.0, vezes(r.1, dot(sub(p, r.0), r.1)));
    let mut s = vec![no(projetar(l[0], retas[0]))];
    for (w, &i) in retas.windows(2).zip(&c[1..]) {
        s.push(no(cruzar(w[0], w[1]).filter(|&x| dist(x, l[i]) < 10.0).unwrap_or(l[i])));
    }
    s.push(no(projetar(l[n], retas[retas.len() - 1])));
    s
}

/// Pontilhados: filas de pontos redondos iguais, com espaço regular.
pub fn pontilhados(pontos: &[P], passo: f64, tapa: &Mascara) -> Vec<Vec<P>> {
    let n = pontos.len();
    let mut c = vec![];
    for i in 0..n {
        for j in i + 1..n {
            let d = dist(pontos[i], pontos[j]);
            // Também se salta um ou dois pontos tapados.
            let k = (d / passo).round().max(1.0);
            if k > 3.0 || (d / k - passo).abs() > 0.22 * passo {
                continue;
            }
            let livre = (1..k as usize).all(|m| {
                let p = som(pontos[i], vezes(sub(pontos[j], pontos[i]), m as f64 / k));
                tapa.ou(p[0].round() as i64, p[1].round() as i64, false)
            });
            if k == 1.0 || livre {
                c.push(((d / k - passo).abs() + 6.0 * (k - 1.0), i, j));
            }
        }
    }
    c.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut viz: Vec<Vec<usize>> = vec![vec![]; n];
    let mut raiz: Vec<usize> = (0..n).collect();
    fn achar(r: &mut Vec<usize>, i: usize) -> usize {
        let mut i = i;
        while r[i] != i {
            r[i] = r[r[i]];
            i = r[i];
        }
        i
    }
    for (_, i, j) in c {
        if viz[i].len() > 1 || viz[j].len() > 1 {
            continue;
        }
        let dobra = |a: usize, b: usize| viz[a].first().is_some_and(|&k| angulo(sub(pontos[a], pontos[k]), sub(pontos[b], pontos[a])) > 75.0);
        let (a, b) = (achar(&mut raiz, i), achar(&mut raiz, j));
        if a == b || dobra(i, j) || dobra(j, i) {
            continue;
        }
        raiz[a] = b;
        viz[i].push(j);
        viz[j].push(i);
    }
    let mut visto = vec![false; n];
    let mut s = vec![];
    for i in 0..n {
        if visto[i] || viz[i].len() != 1 {
            continue;
        }
        let mut l = vec![pontos[i]];
        visto[i] = true;
        let mut k = i;
        while let Some(&j) = viz[k].iter().find(|&&j| !visto[j]) {
            visto[j] = true;
            l.push(pontos[j]);
            k = j;
        }
        s.push(l);
    }
    s
}

/// Curva suave que passa por todos os pontos de uma fila.
pub fn por_pontos(p: &[P]) -> Vec<P> {
    let n = p.len();
    let mut s = vec![];
    for i in 0..n - 1 {
        let t = |k: usize| {
            let (a, b) = (p[k.saturating_sub(1)], p[(k + 1).min(n - 1)]);
            // Numa quina a tangente não faz a curva sair do caminho.
            unit(sub(b, a))
        };
        let g = dist(p[i], p[i + 1]) / 3.0;
        let c = [No { p: p[i], m: CURVA }, no(som(p[i], vezes(t(i), g))), no(sub(p[i + 1], vezes(t(i + 1), g))), no(p[i + 1])];
        let mut q = achatar(&c);
        if i + 2 < n {
            q.pop();
        }
        s.extend(q);
    }
    s
}

/// Elipse com os mesmos momentos da mancha: (centro, semieixos, ângulo, parte que a mancha enche).
pub fn elipse(k: &Mancha, tinta: &Grelha<f32>) -> (P, f64, f64, f64, f64) {
    let (mut m, mut x, mut y) = (0.0, 0.0, 0.0);
    let soma = |f: &mut dyn FnMut(f64, f64, f64)| {
        for j in k.y0 as i64 - 1..=k.y1 as i64 + 1 {
            for i in k.x0 as i64 - 1..=k.x1 as i64 + 1 {
                let c = tinta.ou(i, j, 0.0) as f64;
                if c > 0.0 {
                    f(i as f64, j as f64, c);
                }
            }
        }
    };
    soma(&mut |i, j, c| {
        m += c;
        x += c * i;
        y += c * j;
    });
    let (x, y) = (x / m, y / m);
    let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
    soma(&mut |i, j, c| {
        xx += c * (i - x).powi(2);
        yy += c * (j - y).powi(2);
        xy += c * (i - x) * (j - y);
    });
    let (xx, yy, xy) = (xx / m, yy / m, xy / m);
    let g = 0.5 * (2.0 * xy).atan2(xx - yy);
    let r = ((xx - yy).powi(2) + 4.0 * xy * xy).sqrt();
    let (a, b) = ((2.0 * (xx + yy + r)).max(0.0).sqrt(), (2.0 * (xx + yy - r)).max(0.0).sqrt());
    ([x, y], a, b, g, m / (std::f64::consts::PI * a * b).max(1e-9))
}

/// O mesmo, só com os píxeis da mancha.
pub fn elipse_da(k: &Mancha, w: usize) -> (P, f64, f64, f64, f64) {
    let mut g = Grelha::nova(k.largura(), k.altura(), 0f32);
    for &p in &k.pixeis {
        g.por(p as usize % w - k.x0, p as usize / w - k.y0, 1.0);
    }
    let q = Mancha { pixeis: vec![], x0: 0, y0: 0, x1: k.largura() - 1, y1: k.altura() - 1 };
    let (c, a, b, d, f) = elipse(&q, &g);
    (som(c, [k.x0 as f64, k.y0 as f64]), a, b, d, f)
}

/// Cobertura média da tinta ao longo de um segmento.
pub fn cheio(tinta: &Grelha<f32>, a: P, b: P) -> f64 {
    let n = (dist(a, b) * 2.0).ceil().max(1.0) as usize;
    (0..=n)
        .map(|i| {
            let p = som(a, vezes(sub(b, a), i as f64 / n as f64));
            interpolar(tinta, p[0], p[1])
        })
        .sum::<f64>()
        / (n + 1) as f64
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tracejado_de_um_so_objeto() {
        let t: Vec<_> = (0..5).map(|i| (i as f64 * 53.0, i as f64 * 53.0 + 47.8)).collect();
        assert_eq!(dividir(&t, 47.24, 4.72, 1.0).len(), 1);
    }

    #[test]
    fn traco_duplo_separa_dois_objetos() {
        // Dois objetos seguidos, de três e dois traços.
        let mut t = vec![(0.0, 47.0), (52.0, 99.0), (104.0, 151.0 + 47.0), (203.0, 250.0)];
        assert_eq!(dividir(&t, 47.0, 5.0, 1.0).len(), 2);
        t[3].1 = 300.0;
        assert!(dividir(&t, 47.0, 5.0, 1.0).len() >= 2);
    }

    #[test]
    fn liga_por_baixo_de_um_caminho() {
        let mut tapa = Grelha::nova(60, 20, false);
        for y in 0..20 {
            for x in 27..34 {
                tapa.por(x, y, true);
            }
        }
        let l = |a: i32, b: i32| Linha::inteira((a..=b).map(|x| [x as f64, 10.0]).collect(), 3.0, false);
        let r = Ligar { tapa: &tapa, tapado: 30.0, coberto: 0.72, falha: (3.0, 6.0), traco: 50.0, largura: 1.5 };
        let v = ligar(vec![l(0, 26), l(34, 59)], &r);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].tracos.len(), 1);
        assert!((v[0].comprimento() - 59.0).abs() < 1.0);
    }

    #[test]
    fn um_cruzamento_torto_fica_direito() {
        let mut m = Mascara::nova(120, 120, false);
        for i in 0..120usize {
            for j in 56..64 {
                m.por(i, j, true);
                m.por(j, i, true);
            }
        }
        let l = |a: P, b: P| Linha::inteira(reamostrar(&[a, b], 1.0), 8.0, false);
        let v = vec![
            l([0.0, 59.5], [50.0, 59.5]),
            l([69.0, 59.5], [119.0, 59.5]),
            l([50.0, 59.5], [62.0, 62.0]),
            l([59.5, 0.0], [59.5, 50.0]),
            l([59.5, 70.0], [59.5, 119.0]),
        ];
        let v = atravessar(v, &m, 6.0, 55.0);
        assert_eq!(v.len(), 2, "{v:?}");
        assert!(v.iter().all(|l| l.comprimento() > 115.0));
    }
}
