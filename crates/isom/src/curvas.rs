//! Linhas e contornos: das posições densas às retas e curvas de Bézier.

use crate::imagem::{interpolar, Grelha};

pub type P = [f64; 2];

pub const CURVA: u8 = 1;
/// Ponto de traço: o símbolo recomeça aí a contagem dos seus traços e marcas.
pub const TRACO: u8 = 32;

/// Vértice no formato OMAP: posição e marcas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct No {
    pub p: P,
    pub m: u8,
}

pub type Anel = Vec<No>;

pub fn no(p: P) -> No {
    No { p, m: 0 }
}
pub fn som(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1]]
}
pub fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
pub fn vezes(a: P, k: f64) -> P {
    [a[0] * k, a[1] * k]
}
pub fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub fn cruz(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
pub fn norma(a: P) -> f64 {
    a[0].hypot(a[1])
}
pub fn dist(a: P, b: P) -> f64 {
    norma(sub(a, b))
}
pub fn unit(a: P) -> P {
    vezes(a, 1.0 / norma(a).max(1e-9))
}
/// Ângulo, em graus, entre duas direções.
pub fn angulo(a: P, b: P) -> f64 {
    cruz(a, b).atan2(dot(a, b)).to_degrees().abs()
}

pub fn comprimento(l: &[P]) -> f64 {
    l.windows(2).map(|w| dist(w[0], w[1])).sum()
}

fn bezier(c: &[P; 4], t: f64) -> P {
    let u = 1.0 - t;
    let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    [0, 1].map(|i| (0..4).map(|j| k[j] * c[j][i]).sum())
}

/// Troca as curvas por segmentos retos.
pub fn achatar(a: &[No]) -> Vec<P> {
    let mut s = vec![];
    let mut i = 0;
    while i < a.len() {
        s.push(a[i].p);
        if a[i].m & CURVA != 0 && i + 2 < a.len() {
            let c = [a[i].p, a[i + 1].p, a[i + 2].p, a[(i + 3) % a.len()].p];
            let n = (((dist(c[0], c[1]) + dist(c[1], c[2]) + dist(c[2], c[3])) / 3.0).ceil() as usize).clamp(4, 40);
            s.extend((1..n).map(|k| bezier(&c, k as f64 / n as f64)));
            i += 3;
        } else {
            i += 1;
        }
    }
    s
}

/// Distância de um ponto a um segmento.
pub fn ao_segmento(p: P, a: P, b: P) -> f64 {
    let v = sub(b, a);
    let t = (dot(sub(p, a), v) / dot(v, v).max(1e-12)).clamp(0.0, 1.0);
    dist(p, som(a, vezes(v, t)))
}

pub fn a_linha(p: P, l: &[P]) -> f64 {
    l.windows(2).map(|w| ao_segmento(p, w[0], w[1])).fold(f64::MAX, f64::min)
}

/// Pontos à mesma distância uns dos outros ao longo da linha, com as duas pontas.
pub fn reamostrar(l: &[P], passo: f64) -> Vec<P> {
    let total = comprimento(l);
    let n = (total / passo).round().max(1.0) as usize;
    let mut s = vec![l[0]];
    let (mut i, mut antes) = (0, 0.0);
    for k in 1..n {
        let alvo = total * k as f64 / n as f64;
        while i + 2 < l.len() && antes + dist(l[i], l[i + 1]) < alvo {
            antes += dist(l[i], l[i + 1]);
            i += 1;
        }
        let d = dist(l[i], l[i + 1]).max(1e-12);
        s.push(som(l[i], vezes(sub(l[i + 1], l[i]), ((alvo - antes) / d).clamp(0.0, 1.0))));
    }
    s.push(*l.last().unwrap());
    s
}

/// Média dos vizinhos, que tira os degraus dos píxeis. Numa linha aberta as pontas ficam.
pub fn alisar(l: &[P], meio: usize, fechada: bool) -> Vec<P> {
    let n = l.len() as i64;
    (0..n)
        .map(|i| {
            let m = if fechada { meio as i64 } else { (meio as i64).min(i).min(n - 1 - i) };
            let (mut s, mut k) = ([0.0, 0.0], 0.0);
            for j in -m..=m {
                let q = (m + 1 - j.abs()) as f64;
                s = som(s, vezes(l[(i + j).rem_euclid(n) as usize], q));
                k += q;
            }
            vezes(s, 1.0 / k)
        })
        .collect()
}

/// Reta ajustada aos pontos: (centro, direção no sentido da linha).
pub fn reta(l: &[P]) -> (P, P) {
    let n = l.len() as f64;
    let c = vezes(l.iter().fold([0.0, 0.0], |a, &b| som(a, b)), 1.0 / n);
    let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
    for &p in l {
        let d = sub(p, c);
        xx += d[0] * d[0];
        yy += d[1] * d[1];
        xy += d[0] * d[1];
    }
    let t = 0.5 * (2.0 * xy).atan2(xx - yy);
    let u = [t.cos(), t.sin()];
    (c, if dot(u, sub(l[l.len() - 1], l[0])) < 0.0 { vezes(u, -1.0) } else { u })
}

/// Curvatura média dos pontos em volta da sua reta, positiva quando viram no sentido do ângulo.
fn curvatura(l: &[P], r: (P, P)) -> f64 {
    let t: Vec<f64> = l.iter().map(|&p| dot(r.1, sub(p, r.0)).powi(2)).collect();
    let m = t.iter().sum::<f64>() / t.len() as f64;
    let (a, b) = l.iter().zip(&t).fold((0.0, 0.0), |(a, b), (&p, t)| (a + cruz(r.1, sub(p, r.0)) * (t - m), b + (t - m).powi(2)));
    2.0 * a / b.max(1e-9)
}

pub fn cruzar(a: (P, P), b: (P, P)) -> Option<P> {
    let d = cruz(a.1, b.1);
    (d.abs() > 0.17).then(|| som(a.0, vezes(a.1, cruz(sub(b.0, a.0), b.1) / d)))
}

#[derive(Clone, Copy)]
pub struct Ajuste {
    /// Desvio aceite entre a linha e os pontos, em píxeis.
    pub tolerancia: f64,
    /// Ângulo a partir do qual uma viragem é uma quina.
    pub quina: f64,
    /// Comprimento de cada lado em que se mede o ângulo, em píxeis.
    pub braco: f64,
}

/// Posições dos cantos vivos, com o sítio onde os dois lados se cruzam.
fn quinas(l: &[P], fechada: bool, a: &Ajuste) -> Vec<(usize, P)> {
    let n = l.len() as i64;
    let m = a.braco.round().max(3.0) as i64;
    let mut c: Vec<(f64, i64, P)> = vec![];
    for i in 0..n {
        if !fechada && (i < m.min(4) || i >= n - m.min(4)) {
            continue;
        }
        let em = |j: i64| if fechada { Some(l[j.rem_euclid(n) as usize]) } else { (j >= 0 && j < n).then(|| l[j as usize]) };
        // Os píxeis do próprio canto ficam arredondados e não contam.
        let antes: Vec<P> = (-m..=-2).filter_map(|j| em(i + j)).collect();
        let depois: Vec<P> = (2..=m).filter_map(|j| em(i + j)).collect();
        if antes.len() < 3 || depois.len() < 3 {
            continue;
        }
        let (r, s) = (reta(&antes), reta(&depois));
        // Numa curva apertada os lados também viram: desconta-se o que a curvatura deles explica.
        let entre = dist(r.0, s.0);
        let volta = cruz(r.1, s.1).atan2(dot(r.1, s.1));
        let curva = (curvatura(&antes, r) + curvatura(&depois, s)) / 2.0 * entre;
        let g = (volta.abs() - (curva * volta.signum()).max(0.0)).to_degrees();
        if g < a.quina {
            continue;
        }
        let erro = |r: (P, P), v: &[P]| v.iter().map(|&p| cruz(r.1, sub(p, r.0)).abs()).fold(0.0, f64::max);
        let torto = erro(r, &antes).max(erro(s, &depois));
        // Um canto vivo quase toca no cruzamento dos lados; uma curva apertada passa longe dele.
        let limite = 0.7 / (g.min(150.0) / 2.0).to_radians().cos();
        let Some(x) = cruzar(r, s).filter(|&x| dist(x, l[i as usize]) < limite) else { continue };
        c.push((g - 25.0 * torto - 4.0 * dist(x, l[i as usize]), i, x));
    }
    c.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut s: Vec<(usize, P)> = vec![];
    for (nota, i, x) in c {
        let longe = |j: usize| {
            let d = (i - j as i64).abs();
            (if fechada { d.min(n - d) } else { d }) as f64 >= 0.7 * a.braco
        };
        if nota > 0.55 * a.quina && s.iter().all(|&(j, _)| longe(j)) {
            s.push((i as usize, x));
        }
    }
    s.sort_by_key(|q| q.0);
    s
}

/// Contorno de lados direitos que envolve uma linha fechada, com quinas só onde ela se afasta de
/// uma reta mais do que `folga`.
///
/// Serve para áreas de que só se veem as riscas: as pontas delas tocam no contorno por dentro.
pub fn envolver(l: &[P], folga: f64) -> Vec<P> {
    let n = l.len();
    if n < 8 {
        return l.to_vec();
    }
    let longe = |de: P| (0..n).max_by(|&a, &b| dist(l[a], de).total_cmp(&dist(l[b], de))).unwrap_or(0);
    let a = longe(l[0]);
    let b = longe(l[a]);
    let mut quinas = vec![a, if b > a { b } else { b + n }];
    // Entre as duas pontas, corta-se no sítio mais afastado até caber na folga.
    let mut por_ver = vec![(quinas[0], quinas[1]), (quinas[1], a + n)];
    while let Some((i, j)) = por_ver.pop() {
        let (p, q) = (l[i % n], l[j % n]);
        let pior = (i + 1..j).map(|k| (ao_segmento(l[k % n], p, q), k)).max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((_, k)) = pior.filter(|x| x.0 > folga) {
            quinas.push(k);
            por_ver.extend([(i, k), (k, j)]);
        }
    }
    quinas.sort();
    let fora = area(l).signum();
    let lados: Vec<(P, P)> = (0..quinas.len())
        .map(|k| {
            let (i, j) = (quinas[k], quinas.get(k + 1).copied().unwrap_or(quinas[0] + n));
            let mut r = reta(&(i..=j).map(|k| l[k % n]).collect::<Vec<_>>());
            if dot(r.1, sub(l[j % n], l[i % n])) < 0.0 {
                r.1 = vezes(r.1, -1.0);
            }
            let normal = vezes([r.1[1], -r.1[0]], fora);
            let mut d: Vec<f64> = (i..=j).map(|k| dot(normal, sub(l[k % n], r.0))).collect();
            d.sort_by(f64::total_cmp);
            (som(r.0, vezes(normal, d[d.len() * 9 / 10])), r.1)
        })
        .collect();
    (0..quinas.len())
        .map(|k| {
            let v = l[quinas[k] % n];
            cruzar(lados[(k + lados.len() - 1) % lados.len()], lados[k]).filter(|&x| dist(x, v) < 2.5 * folga).unwrap_or(v)
        })
        .collect()
}

/// Curva cúbica com as pontas e as direções dadas (Schneider): (curva, maior desvio, onde).
fn uma_curva(p: &[P], t0: P, t1: P) -> ([P; 4], f64, usize) {
    let (a, b) = (p[0], p[p.len() - 1]);
    let mut s = vec![0.0];
    for w in p.windows(2) {
        s.push(s.last().unwrap() + dist(w[0], w[1]));
    }
    let total = s[s.len() - 1].max(1e-9);
    let corda = dist(a, b);
    let mut t: Vec<f64> = s.iter().map(|x| x / total).collect();
    let mut c = [a, a, b, b];
    for _ in 0..5 {
        let (mut m00, mut m01, mut m11, mut v0, mut v1) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (q, &t) in p.iter().zip(&t) {
            let u = 1.0 - t;
            let (b0, b1, b2, b3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            let (x, y) = (vezes(t0, b1), vezes(t1, -b2));
            let r = sub(*q, som(vezes(a, b0 + b1), vezes(b, b2 + b3)));
            m00 += dot(x, x);
            m01 += dot(x, y);
            m11 += dot(y, y);
            v0 += dot(x, r);
            v1 += dot(y, r);
        }
        let d = m00 * m11 - m01 * m01;
        let (mut x, mut y) = ((v0 * m11 - v1 * m01) / d, (m00 * v1 - m01 * v0) / d);
        let bom = |k: f64| k.is_finite() && k > 0.05 * corda && k < 1.5 * total;
        if !(bom(x) && bom(y)) {
            x = corda / 3.0;
            y = corda / 3.0;
        }
        c = [a, som(a, vezes(t0, x)), sub(b, vezes(t1, y)), b];
        // Cada ponto passa para o sítio da curva que lhe fica mais perto (um passo de Newton).
        for (q, t) in p.iter().zip(t.iter_mut()) {
            let e = 1e-3;
            let f = |t: f64| bezier(&c, t);
            let (z, d1) = (f(*t), vezes(sub(f(*t + e), f(*t - e)), 0.5 / e));
            let d2 = vezes(sub(som(f(*t + e), f(*t - e)), vezes(z, 2.0)), 1.0 / (e * e));
            let g = sub(z, *q);
            let k = dot(d1, d1) + dot(g, d2);
            if k > 1e-9 {
                *t = (*t - dot(g, d1) / k).clamp(0.0, 1.0);
            }
        }
    }
    let mut pior = (0.0, p.len() / 2);
    for (i, (q, &t)) in p.iter().zip(&t).enumerate() {
        let d = dist(*q, bezier(&c, t));
        if d > pior.0 {
            pior = (d, i);
        }
    }
    (c, pior.0, pior.1)
}

fn curvas(p: &[P], t0: P, t1: P, a: &Ajuste, nivel: usize, saida: &mut Vec<[P; 4]>) {
    let (c, erro, onde) = uma_curva(p, t0, t1);
    if erro <= a.tolerancia || p.len() < 9 || nivel > 14 {
        saida.push(c);
        return;
    }
    let k = if nivel < 6 { onde.clamp(4, p.len() - 5) } else { p.len() / 2 };
    let m = 5.min(k).min(p.len() - 1 - k);
    let t = unit(sub(p[k + m], p[k - m]));
    curvas(&p[..=k], t0, t, a, nivel + 1, saida);
    curvas(&p[k..], t, t1, a, nivel + 1, saida);
}

/// Ajusta retas e curvas a pontos densos (cerca de um por píxel).
///
/// Numa linha fechada o primeiro vértice não se repete no fim.
pub fn ajustar(pontos: &[P], fechada: bool, a: &Ajuste) -> Anel {
    let mut l = pontos.to_vec();
    if fechada && l.len() > 3 && dist(l[0], l[l.len() - 1]) < 1e-6 {
        l.pop();
    }
    if l.len() < 5 {
        return l.into_iter().map(no).collect();
    }
    let mut q = quinas(&l, fechada, a);
    if fechada {
        // Começa numa quina, ou num sítio qualquer se não houver nenhuma.
        let k = q.first().map_or(0, |x| x.0);
        l.rotate_left(k);
        let n = l.len();
        for x in &mut q {
            x.0 = (x.0 + n - k) % n;
        }
        l.push(l[0]);
        if let Some(&(0, x)) = q.first() {
            q.push((n, x));
        }
    }
    let mut cortes: Vec<(usize, P, bool)> = q.iter().map(|&(i, x)| (i, x, true)).collect();
    if cortes.first().map_or(true, |c| c.0 != 0) {
        cortes.insert(0, (0, l[0], false));
    }
    let fim = l.len() - 1;
    if cortes.last().unwrap().0 != fim {
        cortes.push((fim, l[fim], false));
    }
    let roda = fechada && q.is_empty();
    let mut saida: Anel = vec![];
    for w in cortes.windows(2) {
        let ((i, x, qi), (j, y, qj)) = (w[0], w[1]);
        // Junto a uma quina os pontos estão arredondados: ficam de fora.
        let salto = 2.min((j - i) / 4);
        let dentro = &l[i + if qi { salto } else { 1 }.min(j - i)..(j + 1 - if qj { salto } else { 1 }).max(i + 1).min(j + 1)];
        let mut p = vec![x];
        p.extend(dentro.iter().copied().filter(|&d| dist(d, x) > 0.3 && dist(d, y) > 0.3));
        p.push(y);
        let torto = p.iter().map(|&d| ao_segmento(d, x, y)).fold(0.0, f64::max);
        if !roda && torto <= a.tolerancia * 1.2 || p.len() < 5 {
            saida.push(no(x));
            continue;
        }
        let m = 5.min(p.len() - 1);
        let (mut t0, mut t1) = (unit(sub(p[m.min(3)], x)), unit(sub(y, p[p.len() - 1 - m.min(3)])));
        if roda {
            let n = l.len() - 1;
            t0 = unit(sub(l[4 % n], l[(n - 4) % n]));
            t1 = t0;
        }
        let mut c = vec![];
        curvas(&p, t0, t1, a, 0, &mut c);
        for c in c {
            let reta = c[1..3].iter().all(|&q| ao_segmento(q, c[0], c[3]) < 0.25);
            saida.push(No { p: c[0], m: if reta { 0 } else { CURVA } });
            if !reta {
                saida.push(no(c[1]));
                saida.push(no(c[2]));
            }
        }
    }
    if !fechada {
        saida.push(no(cortes.last().unwrap().1));
    }
    saida
}

/// Contornos ao nível de metade da cobertura, fechados, com o interior à direita do sentido.
///
/// Os exteriores e os buracos vêm todos juntos; o sinal da área distingue-os.
pub fn contornos(g: &Grelha<f32>, x0: usize, y0: usize, x1: usize, y1: usize) -> Vec<Vec<P>> {
    let (a, b) = (x0 as i64 - 1, y0 as i64 - 1);
    let (w, h) = (x1 as i64 + 2 - a, y1 as i64 + 2 - b);
    let dentro = |x: i64, y: i64| x >= x0 as i64 && x <= x1 as i64 && y >= y0 as i64 && y <= y1 as i64;
    let v = |x: i64, y: i64| if dentro(x, y) { g.ou(x, y, 0.0) as f64 - 0.5 } else { -0.5 };
    // Cada cruzamento fica numa aresta: 0 para a direita do ponto, 1 para baixo.
    let id = |x: i64, y: i64, d: i64| (((y - b) * (w + 1) + (x - a)) * 2 + d) as usize;
    let mut seguinte = vec![usize::MAX; ((w + 1) * (h + 1) * 2) as usize];
    for y in b..b + h - 1 {
        for x in a..a + w - 1 {
            let c = [v(x, y), v(x + 1, y), v(x + 1, y + 1), v(x, y + 1)].map(|z| z > 0.0);
            let k = c.iter().enumerate().map(|(i, &z)| (z as usize) << i).sum::<usize>();
            let (cima, dir, baixo, esq) = (id(x, y, 0), id(x + 1, y, 1), id(x, y + 1, 0), id(x, y, 1));
            // Pares (de, para) com o interior do mesmo lado.
            let pares: &[(usize, usize)] = match k {
                1 => &[(cima, esq)],
                2 => &[(dir, cima)],
                3 => &[(dir, esq)],
                4 => &[(baixo, dir)],
                5 => &[(cima, esq), (baixo, dir)],
                6 => &[(baixo, cima)],
                7 => &[(baixo, esq)],
                8 => &[(esq, baixo)],
                9 => &[(cima, baixo)],
                10 => &[(dir, cima), (esq, baixo)],
                11 => &[(dir, baixo)],
                12 => &[(esq, dir)],
                13 => &[(cima, dir)],
                14 => &[(esq, cima)],
                _ => &[],
            };
            for &(p, q) in pares {
                seguinte[p] = q;
            }
        }
    }
    let onde = |i: usize| {
        let d = i % 2;
        let (x, y) = (a + (i / 2) as i64 % (w + 1), b + (i / 2) as i64 / (w + 1));
        let (p, q) = (v(x, y), if d == 0 { v(x + 1, y) } else { v(x, y + 1) });
        let f = p / (p - q);
        if d == 0 {
            [x as f64 + f, y as f64]
        } else {
            [x as f64, y as f64 + f]
        }
    };
    let mut saida = vec![];
    for i in 0..seguinte.len() {
        if seguinte[i] == usize::MAX {
            continue;
        }
        let mut c = vec![];
        let mut j = i;
        while seguinte[j] != usize::MAX {
            c.push(onde(j));
            j = std::mem::replace(&mut seguinte[j], usize::MAX);
        }
        saida.push(c);
    }
    saida
}

/// Área com sinal de um contorno fechado.
pub fn area(l: &[P]) -> f64 {
    (0..l.len()).map(|i| cruz(l[i], l[(i + 1) % l.len()])).sum::<f64>() / 2.0
}

pub fn dentro(p: P, l: &[P]) -> bool {
    let mut d = false;
    for i in 0..l.len() {
        let (a, b) = (l[i], l[(i + 1) % l.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            d = !d;
        }
    }
    d
}

/// Põe os pontos no eixo do traço: (pontos, largura de cada um), pela cobertura da tinta.
pub fn centrar(l: &[P], tinta: &Grelha<f32>, alcance: f64) -> (Vec<P>, Vec<f64>) {
    let n = l.len();
    let mut s = Vec::with_capacity(n);
    let mut larguras = Vec::with_capacity(n);
    for i in 0..n {
        let u = unit(sub(l[(i + 4).min(n - 1)], l[i.saturating_sub(4)]));
        let nv = [-u[1], u[0]];
        // Só conta a tinta ligada ao eixo.
        let lado = |sinal: f64| {
            let (mut soma, mut momento, mut antes) = (0.0, 0.0, 1.0);
            let mut d = 0.25;
            while d < alcance {
                let c = interpolar(tinta, l[i][0] + sinal * d * nv[0], l[i][1] + sinal * d * nv[1]);
                if c < 0.03 || c > antes + 0.25 && antes < 0.5 {
                    break;
                }
                antes = c;
                soma += c * 0.5;
                momento += sinal * d * c * 0.5;
                d += 0.5;
            }
            (soma, momento)
        };
        let ((a, x), (b, y)) = (lado(1.0), lado(-1.0));
        let largura = a + b;
        larguras.push(largura);
        s.push(if largura > 0.0 { som(l[i], vezes(nv, (x + y) / largura)) } else { l[i] });
    }
    (s, larguras)
}

pub fn mediana(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

#[cfg(test)]
mod testes {
    use super::*;

    const A: Ajuste = Ajuste { tolerancia: 0.3, quina: 40.0, braco: 7.0 };

    #[test]
    fn contorno_de_um_disco_ao_subpixel() {
        let mut g = Grelha::nova(50, 50, 0f32);
        for y in 0..50 {
            for x in 0..50 {
                let d = dist([x as f64, y as f64], [24.3, 25.1]);
                g.por(x, y, (12.0 - d + 0.5).clamp(0.0, 1.0) as f32);
            }
        }
        let c = contornos(&g, 0, 0, 49, 49);
        assert_eq!(c.len(), 1);
        assert!(area(&c[0]).abs() > 440.0);
        let a = ajustar(&reamostrar(&c[0], 1.0), true, &A);
        for p in achatar(&a) {
            assert!((dist(p, [24.3, 25.1]) - 12.0).abs() < 0.4, "{p:?}");
        }
        assert!(a.len() < 30);
    }

    #[test]
    fn quinas_de_um_retangulo() {
        let mut l = vec![];
        for i in 0..40 {
            l.push([i as f64, 0.0]);
        }
        for i in 0..20 {
            l.push([40.0, i as f64]);
        }
        for i in 0..40 {
            l.push([40.0 - i as f64, 20.0]);
        }
        for i in 0..20 {
            l.push([0.0, 20.0 - i as f64]);
        }
        let a = ajustar(&l, true, &A);
        assert_eq!(a.len(), 4, "{a:?}");
        assert!(a.iter().all(|n| n.m == 0));
    }

    #[test]
    fn buraco_tem_sinal_contrario() {
        let mut g = Grelha::nova(30, 30, 0f32);
        for y in 5..25 {
            for x in 5..25 {
                g.por(x, y, if (12..18).contains(&x) && (12..18).contains(&y) { 0.0 } else { 1.0 });
            }
        }
        let c = contornos(&g, 0, 0, 29, 29);
        assert_eq!(c.len(), 2);
        assert!(area(&c[0]) * area(&c[1]) < 0.0);
    }

    #[test]
    fn envolver_da_lados_direitos() {
        // Um retângulo com a orla aos dentes para dentro.
        let mut l: Vec<P> = vec![];
        let dente = |i: i32| if i % 10 < 5 { 0.0 } else { 3.0 };
        l.extend((0..200).map(|i| [i as f64, dente(i)]));
        l.extend((0..80).map(|i| [200.0 - dente(i), i as f64]));
        l.extend((0..200).map(|i| [200.0 - i as f64, 80.0 - dente(i)]));
        l.extend((0..80).map(|i| [dente(i), 80.0 - i as f64]));
        let e = envolver(&l, 6.0);
        assert_eq!(e.len(), 4, "{e:?}");
        for q in [[0.0, 0.0], [200.0, 0.0], [200.0, 80.0], [0.0, 80.0]] {
            assert!(e.iter().any(|&p| dist(p, q) < 1.5), "{e:?}");
        }
    }
}
