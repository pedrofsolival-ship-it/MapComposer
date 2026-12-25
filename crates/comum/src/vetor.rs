//! De pontos seguidos, à distância de cerca de um píxel, a linhas de retas e curvas.
//!
//! Procuram-se primeiro as quinas; o que fica entre duas é uma reta ou uma ou mais curvas de Bézier.
//! A posição certa dos vértices fica para o acerto fino.

use crate::geometria::*;

/// Medidas do ajuste, em píxeis.
#[derive(Clone, Copy, Debug)]
pub struct Ajuste {
    /// Comprimento de linha que se olha de cada lado de uma quina.
    pub braco: f64,
    /// Afastamento aceite entre os pontos e a linha.
    pub tolerancia: f64,
    /// Ângulo a partir do qual há quina, em graus.
    pub angulo: f64,
    /// Se as quinas abertas que uma curva apertada também explica são curvas, como na vegetação e nas curvas de
    /// nível. Os edifícios e os muros têm quinas dessas.
    pub natural: bool,
    /// Se os pontos são o eixo de um traço, e não um contorno.
    pub eixo: bool,
}

/// Reta ajustada: um ponto, a direção e o maior afastamento.
pub fn reta(p: &[Ponto]) -> (Ponto, Ponto, f64) {
    let n = p.len() as f64;
    let c = vezes(p.iter().fold([0.0; 2], |a, &b| soma(a, b)), 1.0 / n);
    let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
    for q in p {
        let d = menos(*q, c);
        (xx, yy, xy) = (xx + d[0] * d[0], yy + d[1] * d[1], xy + d[0] * d[1]);
    }
    let t = 0.5 * (2.0 * xy).atan2(xx - yy);
    let mut u = [t.cos(), t.sin()];
    if escalar(u, menos(p[p.len() - 1], p[0])) < 0.0 {
        u = vezes(u, -1.0);
    }
    (c, u, p.iter().map(|q| cruz(u, menos(*q, c)).abs()).fold(0.0, f64::max))
}

fn cruz(u: Ponto, v: Ponto) -> f64 {
    u[0] * v[1] - u[1] * v[0]
}

/// Onde se cruzam duas retas, se não forem quase paralelas.
pub fn cruzamento((p, u): (Ponto, Ponto), (q, v): (Ponto, Ponto)) -> Option<Ponto> {
    let det = cruz(u, v);
    (det.abs() > 0.2).then(|| soma(p, vezes(u, cruz(menos(q, p), v) / det)))
}

/// Índice e posição de cada quina.
fn quinas(p: &[Ponto], fechado: bool, a: &Ajuste) -> Vec<(usize, Ponto)> {
    const SALTO: usize = 2; // os pontos junto à própria quina não contam
    let (n, m) = (p.len(), (a.braco as usize).max(4));
    if n < 2 * m + 1 {
        return Vec::new();
    }
    let em = |i: i64| p[i.rem_euclid(n as i64) as usize];
    let mut achadas: Vec<(f64, usize, Ponto)> = Vec::new();
    for i in if fechado { 0..n } else { m..n - m } {
        let lado = |de: i64, ate: i64| (de..=ate).map(|d| em(i as i64 + d)).collect::<Vec<_>>();
        let (ca, ua, ea) = reta(&lado(-(m as i64), -(SALTO as i64)));
        let (cb, ub, eb) = reta(&lado(SALTO as i64, m as i64));
        let angulo = escalar(ua, ub).clamp(-1.0, 1.0).acos().to_degrees();
        if angulo < a.angulo {
            continue;
        }
        let x = cruzamento((ca, ua), (cb, ub)).unwrap_or(p[i]);
        // Numa quina, as duas retas ajustam-se bem e cruzam-se em cima da linha. O eixo de um traço recua nos bicos
        // agudos, tanto mais quanto mais fechados forem.
        let recuo = if a.eixo && angulo > 90.0 { (std::f64::consts::FRAC_1_SQRT_2 / ((180.0 - angulo) / 2.0).to_radians().sin()).min(2.4) } else { 1.0 };
        let longe = norma(menos(x, p[i])) / recuo;
        let nota = angulo - 12.0 * ea.max(eb) - 8.0 * longe;
        if nota > 0.6 * a.angulo && longe < 0.34 * a.braco {
            achadas.push((nota, i, x));
        }
    }
    achadas.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut saida: Vec<(usize, Ponto)> = Vec::new();
    for &(_, i, x) in &achadas {
        let longe = |j: usize| {
            let d = i.abs_diff(j);
            let d = if fechado { d.min(n - d) } else { d };
            d as f64 > 0.7 * m as f64
        };
        if saida.iter().all(|q| longe(q.0)) {
            saida.push((i, x));
        }
    }
    saida.sort_by_key(|q| q.0);
    if !a.natural {
        return saida;
    }
    // Da menos certa para a mais certa, tiram-se as que são só uma curva apertada.
    for &(_, i, _) in achadas.iter().rev() {
        let Some(k) = saida.iter().position(|q| q.0 == i) else { continue };
        let outras: Vec<i64> = saida.iter().enumerate().filter(|&(j, _)| j != k).map(|(_, q)| {
            let d = q.0 as i64 - i as i64;
            if fechado { (d + n as i64 / 2).rem_euclid(n as i64) - n as i64 / 2 } else { d }
        }).collect();
        let (antes, depois) = if fechado { (n / 2, n / 2) } else { (i, n - 1 - i) };
        if curva_apertada(|d| em(i as i64 + d), antes, depois, &outras, a) {
            saida.remove(k);
        }
    }
    saida
}

/// Se uma só curva explica melhor os pontos à volta de uma quina do que retas.
///
/// `em` dá os pontos a partir da quina; `antes` e `depois`, quantos há; `outras`, onde estão as outras quinas.
fn curva_apertada(em: impl Fn(i64) -> Ponto, antes: usize, depois: usize, outras: &[i64], a: &Ajuste) -> bool {
    let braco = (1.3 * a.braco) as usize;
    let (i, j) = (antes.min(braco) as i64, depois.min(braco) as i64);
    if (i.min(j) as f64) < 0.7 * a.braco {
        return false;
    }
    let p: Vec<Ponto> = (-i..=j).map(&em).collect();
    if escalar(reta(&p[..i as usize]).1, reta(&p[i as usize + 1..]).1) < 70f64.to_radians().cos() {
        return false;
    }
    // Uma reta de cada quina à seguinte.
    let mut cortes: Vec<usize> = outras.iter().filter(|&&q| q > -i + 2 && q < j - 2).map(|&q| (q + i) as usize).collect();
    cortes.extend([0, i as usize, p.len()]);
    cortes.sort_unstable();
    let retas: f64 = cortes.windows(2).filter(|w| w[1] > w[0] + 1).map(|w| {
        let lado = &p[w[0]..w[1]];
        let (c, u, _) = reta(lado);
        lado.iter().map(|q| cruz(u, menos(*q, c)).powi(2)).sum::<f64>()
    }).sum();
    let m = (0.5 * a.braco) as usize + 1;
    let ((c0, t0, _), (c1, t1, _)) = (reta(&p[..=m]), reta(&p[p.len() - 1 - m..]));
    let mut lisa = p.clone();
    let ultimo = p.len() - 1;
    lisa[0] = soma(c0, vezes(t0, escalar(menos(p[0], c0), t0)));
    lisa[ultimo] = soma(c1, vezes(t1, escalar(menos(p[ultimo], c1), t1)));
    let curva: f64 = uma_curva(&lisa, t0, t1).1.iter().map(|d| d * d).sum();
    curva < 1.6 * retas
}

/// Com menos pontos do que estes não se divide mais uma curva.
const POUCOS: usize = 12;

/// Curva de Bézier com as pontas e as direções dadas (Schneider), e o afastamento de cada ponto a ela.
pub fn uma_curva(p: &[Ponto], t0: Ponto, t1: Ponto) -> ([Ponto; 4], Vec<f64>) {
    let (a, b) = (p[0], p[p.len() - 1]);
    let mut s = vec![0.0];
    for w in p.windows(2) {
        s.push(s[s.len() - 1] + norma(menos(w[1], w[0])));
    }
    let total = s[s.len() - 1].max(1e-9);
    let corda = norma(menos(b, a));
    let mut t: Vec<f64> = s.iter().map(|v| v / total).collect();
    let mut c = [a, a, b, b];
    let mut longe = Vec::new();
    for _ in 0..4 {
        let (mut m00, mut m01, mut m11, mut v0, mut v1) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (q, &t) in p.iter().zip(&t) {
            let u = 1.0 - t;
            let (b0, b1, b2, b3) = (u * u * u, 3.0 * t * u * u, 3.0 * t * t * u, t * t * t);
            let (a0, a1) = (vezes(t0, b1), vezes(t1, -b2));
            let resto = menos(*q, soma(vezes(a, b0 + b1), vezes(b, b2 + b3)));
            (m00, m01, m11) = (m00 + escalar(a0, a0), m01 + escalar(a0, a1), m11 + escalar(a1, a1));
            (v0, v1) = (v0 + escalar(a0, resto), v1 + escalar(a1, resto));
        }
        let det = m00 * m11 - m01 * m01;
        let (mut x, mut y) = ((v0 * m11 - v1 * m01) / det, (v1 * m00 - v0 * m01) / det);
        let serve = |v: f64| v > 0.05 * corda && v < 1.5 * total;
        if !(serve(x) && serve(y)) {
            (x, y) = (corda / 3.0, corda / 3.0);
        }
        let com = |x: f64, y: f64| [a, soma(a, vezes(t0, x)), menos(b, vezes(t1, y)), b];
        c = com(x, y);
        // As direções das pontas são incertas e a curva pode dar um nó. Isso não acontece se as pegas não passarem do
        // sítio onde se cruzam.
        let (d, giro) = (menos(b, a), cruz(t0, t1));
        let (ate_x, ate_y) = (cruz(d, t1) / giro, cruz(t0, d) / giro);
        if embaracada(c, f64::INFINITY) && giro.abs() > 0.05 && ate_x > 0.0 && ate_y > 0.0 {
            c = com(x.min(ate_x), y.min(ate_y));
        }
        let finos: Vec<Ponto> = (0..60).map(|i| bezier(&c, i as f64 / 59.0)).collect();
        longe.clear();
        let (mut maior, ultimo) = (0usize, p.len() - 1);
        for (i, q) in p.iter().enumerate() {
            let (k, d) = finos.iter().enumerate().map(|(k, f)| (k, norma(menos(*q, *f)))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
            maior = maior.max(k);
            longe.push(d);
            t[i] = if i == 0 { 0.0 } else if i == ultimo { 1.0 } else { maior as f64 / 59.0 };
        }
    }
    (c, longe)
}

fn curvas(p: &[Ponto], t0: Ponto, t1: Ponto, tolerancia: f64, nivel: usize, saida: &mut Vec<[Ponto; 4]>) {
    let (c, longe) = uma_curva(p, t0, t1);
    let (pior, d) = longe.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap();
    if *d <= tolerancia || p.len() < POUCOS {
        saida.push(c);
        return;
    }
    // Cortar sempre no pior ponto pode tirar só uma lasca de cada vez.
    let k = if nivel < 6 { pior.clamp(5, p.len() - 6) } else { p.len() / 2 };
    let m = 6.min(k).min(p.len() - 1 - k);
    let (centro, t, _) = reta(&p[k - m..=k + m]);
    let mut antes = p[..=k].to_vec();
    antes[k] = soma(centro, vezes(t, escalar(menos(p[k], centro), t)));
    let mut depois = p[k..].to_vec();
    depois[0] = antes[k];
    curvas(&antes, t0, t, tolerancia, nivel + 1, saida);
    curvas(&depois, t, t1, tolerancia, nivel + 1, saida);
}

/// Um troço sem quinas, já com as pontas no lugar: uma reta ou curvas. Não inclui o último ponto.
///
/// `volta` é a direção na ponta de um contorno fechado sem quinas, que é a mesma no início e no fim.
fn troco(p: &[Ponto], volta: Option<Ponto>, a: &Ajuste, saida: &mut Anel) {
    let (de, ate) = (p[0], p[p.len() - 1]);
    let corda = unitario(menos(ate, de));
    let mut d: Vec<f64> = p.iter().map(|q| cruz(corda, menos(*q, de)).abs()).collect();
    d.sort_by(f64::total_cmp);
    if p.len() < 6 || norma(menos(ate, de)) > 1e-6 && d[d.len() * 9 / 10] <= 1.3 * a.tolerancia && d[d.len() - 1] <= 2.2 * a.tolerancia {
        saida.push(Vertice::em(de, 0));
        return;
    }
    let m = ((0.8 * a.braco) as usize).min(p.len() / 2).max(2);
    let mut lista = Vec::new();
    let (t0, t1) = volta.map_or_else(|| (reta(&p[..=m]).1, reta(&p[p.len() - 1 - m..]).1), |t| (t, t));
    curvas(p, t0, t1, a.tolerancia, 0, &mut lista);
    for c in lista {
        let u = unitario(menos(c[3], c[0]));
        if volta.is_none() && c[1..3].iter().all(|q| cruz(u, menos(*q, c[0])).abs() < 0.35) {
            saida.push(Vertice::em(c[0], 0));
        } else {
            saida.extend([Vertice::em(c[0], CURVA), Vertice::em(c[1], 0), Vertice::em(c[2], 0)]);
        }
    }
}

/// Quatro curvas, se os pontos formarem um círculo.
fn circulo(p: &[Ponto], a: &Ajuste) -> Option<Anel> {
    let n = p.len() as f64;
    let c = vezes(p.iter().fold([0.0; 2], |s, &q| soma(s, q)), 1.0 / n);
    let r = p.iter().map(|&q| norma(menos(q, c))).sum::<f64>() / n;
    if r > 4.0 * a.braco || p.iter().any(|&q| (norma(menos(q, c)) - r).abs() > (1.5 * a.tolerancia).max(0.12 * r).min(1.5)) {
        return None;
    }
    const MAO: f64 = 0.552_284_75;
    // Pela mesma ordem dos pontos.
    let giro: f64 = (0..p.len()).map(|i| cruz(menos(p[i], c), menos(p[(i + 1) % p.len()], c))).sum::<f64>().signum();
    let inicio = menos(p[0], c);
    let base = inicio[1].atan2(inicio[0]);
    Some((0..4).flat_map(|k| {
        let em = |k: usize| { let t = base + giro * k as f64 * std::f64::consts::FRAC_PI_2; [r * t.cos(), r * t.sin()] };
        let lado = |u: Ponto, s: f64| soma(u, vezes([-u[1] * giro, u[0] * giro], s * MAO));
        let (u, v) = (em(k), em(k + 1));
        [Vertice::em(soma(c, u), CURVA), Vertice::em(soma(c, lado(u, 1.0)), 0), Vertice::em(soma(c, lado(v, -1.0)), 0)]
    }).collect())
}

/// Converte pontos seguidos numa linha de retas e curvas. Num contorno fechado não se repete o
/// primeiro ponto, nem nos dados nem no resultado.
pub fn vetorizar(pontos: &[Ponto], fechado: bool, a: &Ajuste) -> Anel {
    if pontos.len() < 6 {
        return if fechado { pontos.iter().map(|&p| Vertice::em(p, 0)).collect() }
            else { vec![Vertice::em(pontos[0], 0), Vertice::em(pontos[pontos.len() - 1], 0)] };
    }
    if let Some(anel) = fechado.then(|| circulo(pontos, a)).flatten() {
        return anel;
    }
    let mut p = pontos.to_vec();
    let mut cantos = quinas(&p, fechado, a);
    if fechado {
        // Começa-se numa quina; sem nenhuma, em qualquer ponto.
        let inicio = cantos.first().map_or(0, |q| q.0);
        p.rotate_left(inicio);
        cantos.iter_mut().for_each(|q| q.0 -= inicio);
        p.push(p[0]);
        if let Some(&(_, x)) = cantos.first() {
            cantos.push((p.len() - 1, x));
        }
    }
    let mut cortes: Vec<(usize, Ponto, bool)> = cantos.iter().map(|&(i, x)| (i, x, true)).collect();
    if cortes.first().is_none_or(|c| c.0 != 0) {
        cortes.insert(0, (0, p[0], false));
    }
    if cortes[cortes.len() - 1].0 != p.len() - 1 {
        cortes.push((p.len() - 1, p[p.len() - 1], false));
    }
    // As retas entre quinas voltam a ajustar-se com todos os pontos delas, e as quinas ficam onde se cruzam.
    let n = cortes.len() - 1;
    let retas: Vec<Option<(Ponto, Ponto)>> = cortes.windows(2).map(|w| {
        let folga = ((w[1].0 - w[0].0) / 4).clamp(1, (0.3 * a.braco) as usize + 1);
        let miolo = p.get(w[0].0 + folga..(w[1].0 + 1).saturating_sub(folga)).filter(|m| m.len() >= 3)?;
        let (c, u, longe) = reta(miolo);
        (longe <= 2.2 * a.tolerancia).then_some((c, u))
    }).collect();
    let mut lugares: Vec<Ponto> = cortes.iter().map(|c| c.1).collect();
    for k in 0..=n {
        let (antes, depois) = match k {
            k if fechado && (k == 0 || k == n) => (retas[n - 1], retas[0]),
            0 => (None, retas[0]),
            k if k == n => (retas[n - 1], None),
            _ => (retas[k - 1], retas[k]),
        };
        let x = match (antes, depois) {
            (Some(r), Some(s)) if n > 1 => cruzamento(r, s),
            (Some((c, u)), None) | (None, Some((c, u))) => Some(soma(c, vezes(u, escalar(menos(lugares[k], c), u)))),
            _ => None,
        };
        if let Some(x) = x.filter(|x| cortes[k].2 && norma(menos(*x, lugares[k])) < 0.4 * a.braco || !cortes[k].2 && norma(menos(*x, lugares[k])) < a.braco) {
            if cortes[k].2 || !fechado {
                lugares[k] = x;
            }
        }
    }
    let m = (0.5 * a.braco) as usize + 1;
    let volta = (fechado && cantos.is_empty() && p.len() > 4 * m).then(|| {
        reta(&[&p[p.len() - 1 - m..p.len() - 1], &p[..=m]].concat()).1
    });
    let mut saida = Anel::new();
    for k in 0..n {
        let folga = if cortes[k + 1].0 - cortes[k].0 > 8 { 2 } else { 1 };
        let mut parte = vec![lugares[k]];
        parte.extend_from_slice(p.get(cortes[k].0 + folga..(cortes[k + 1].0 + 1).saturating_sub(folga)).unwrap_or(&[]));
        parte.push(lugares[k + 1]);
        if retas[k].is_some() {
            saida.push(Vertice::em(parte[0], 0));
        } else {
            troco(&parte, volta, a, &mut saida);
        }
    }
    if !fechado {
        saida.push(Vertice::em(lugares[n], 0));
    }
    saida
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::manchas::Mascara;

    const AJUSTE: Ajuste = Ajuste { braco: 8.0, tolerancia: 0.7, angulo: 38.0, natural: false, eixo: false };
    const NATURAL: Ajuste = Ajuste { natural: true, ..AJUSTE };

    fn maior_desvio(anel: &Anel, certo: impl Fn(Ponto) -> f64) -> f64 {
        achatar(anel).into_iter().map(certo).fold(0.0, f64::max)
    }

    #[test]
    fn um_retangulo_rodado_fica_com_quatro_quinas() {
        let (c, s) = (20f64.to_radians().cos(), 20f64.to_radians().sin());
        let mut m = Mascara::nova(120, 120, false);
        for y in 0..120 {
            for x in 0..120 {
                let d = [x as f64 - 60.0, y as f64 - 60.0];
                m.por(x, y, (d[0] * c + d[1] * s).abs() < 40.0 && (d[1] * c - d[0] * s).abs() < 22.0);
            }
        }
        let anel = vetorizar(&m.contornos()[0], true, &AJUSTE);
        assert_eq!(anel.len(), 4, "{anel:?}");
        for v in &anel {
            let d = [v.x - 60.0, v.y - 60.0];
            assert!(((d[0] * c + d[1] * s).abs() - 40.0).abs() < 0.8 && ((d[1] * c - d[0] * s).abs() - 22.0).abs() < 0.8);
        }
    }

    /// O eixo de um traço de 2,7 píxeis num bico de 35 graus: fica a 4 píxeis da ponta.
    #[test]
    fn um_bico_agudo_no_eixo_de_um_traco_vai_ate_a_ponta() {
        let (s, c) = 17.5f64.to_radians().sin_cos();
        let lado = |sinal: f64| (4..40).map(move |k| [sinal * k as f64 * s, k as f64 * c]);
        let p: Vec<Ponto> = lado(-1.0).rev().chain([[0.0, 3.8]]).chain(lado(1.0)).collect();
        let linha = vetorizar(&p, false, &Ajuste { eixo: true, ..AJUSTE });
        assert!(linha.len() == 3 && norma(linha[1].p()) < 1.0, "{linha:?}");
    }

    #[test]
    fn um_disco_fica_com_poucas_curvas() {
        let mut m = Mascara::nova(100, 100, false);
        m.disco([50.0, 50.0], 35.0);
        let anel = vetorizar(&m.contornos()[0], true, &AJUSTE);
        assert!(anel.len() <= 24 && anel.iter().filter(|v| v.curvo()).count() >= 3, "{}", anel.len());
        assert!(maior_desvio(&anel, |p| ((p[0] - 50.0).hypot(p[1] - 50.0) - 35.0).abs()) < 1.2);
    }

    /// Elipse com meios eixos de 15 e 12 píxeis, como as manchas de vegetação pequenas.
    #[test]
    fn uma_mancha_redonda_nao_tem_quinas() {
        for giro in [0.0, 0.4, 1.0, 2.1] {
            let (c, s) = (f64::cos(giro), f64::sin(giro));
            let dentro = |p: Ponto| {
                let d = [p[0] - 30.3, p[1] - 29.8];
                ((d[0] * c + d[1] * s) / 15.0).hypot((d[1] * c - d[0] * s) / 12.0)
            };
            let mut m = Mascara::nova(60, 60, false);
            for y in 0..60 {
                for x in 0..60 {
                    m.por(x, y, dentro([x as f64, y as f64]) < 1.0);
                }
            }
            let anel = vetorizar(&m.contornos()[0], true, &NATURAL);
            assert_eq!(anel.iter().filter(|v| v.curvo()).count() * 3, anel.len(), "{giro}: {anel:?}");
            assert!(maior_desvio(&anel, |p| (dentro(p) - 1.0).abs() * 13.0) < 0.9, "{giro}");
        }
    }

    /// Fachada com uma quina aberta, de 40 graus.
    #[test]
    fn uma_quina_aberta_entre_retas_fica() {
        for (giro, volta) in [(0.1, 40f64), (0.7, 45.0), (1.2, 50.0)] {
            let mut m = Mascara::nova(120, 120, false);
            let normal = |t: f64| [-t.sin(), t.cos()];
            let (n0, n1) = (normal(giro), normal(giro + volta.to_radians()));
            for y in 0..120 {
                for x in 0..120 {
                    let d = [x as f64 - 60.2, y as f64 - 59.7];
                    m.por(x, y, escalar(d, n0) > 0.0 && escalar(d, n1) > 0.0 && norma(d) < 40.0);
                }
            }
            let anel = vetorizar(&m.contornos()[0], true, &NATURAL);
            assert!(anel.iter().any(|v| norma(menos(v.p(), [60.2, 59.7])) < 1.2), "{giro}: {anel:?}");
        }
    }

    /// Poucos pontos com direções mal medidas nas pontas: a curva não pode dar uma volta sobre si.
    #[test]
    fn uma_curva_curta_nao_da_um_no() {
        let p = [[15.0, 9.9], [13.9, 10.1], [12.9, 10.0], [12.4, 10.6], [11.9, 11.3], [11.4, 12.2]];
        let (c, _) = uma_curva(&p, unitario([-1.0, 0.1]), unitario([-0.6, 0.8]));
        assert!(!embaracada(c, 19.5), "{c:?}");
    }

    #[test]
    fn um_circulo_pequeno_fica_redondo() {
        let p: Vec<Ponto> = (0..60).map(|i| i as f64 * std::f64::consts::TAU / 60.0).map(|t| [30.0 + 9.0 * t.cos(), 20.0 - 9.0 * t.sin()]).collect();
        let anel = vetorizar(&p, true, &AJUSTE);
        assert_eq!(anel.len(), 12);
        assert!(maior_desvio(&anel, |p| ((p[0] - 30.0).hypot(p[1] - 20.0) - 9.0).abs()) < 0.1);
    }

    #[test]
    fn uma_linha_com_uma_quina_e_um_arco() {
        let mut p: Vec<Ponto> = (0..60).map(|i| [i as f64, 0.0]).collect();
        p.extend((1..60).map(|i| [59.0, i as f64]));
        p.extend((1..63).map(|i| i as f64 / 40.0).map(|t| [99.0 - 40.0 * t.cos(), 59.0 + 40.0 * t.sin()]));
        let linha = vetorizar(&p, false, &AJUSTE);
        assert!(linha.iter().any(|v| norma(menos(v.p(), [59.0, 0.0])) < 0.5), "{linha:?}");
        assert!(linha.len() <= 10, "{}", linha.len());
        assert!(linha.iter().any(|v| v.curvo()));
    }
}
