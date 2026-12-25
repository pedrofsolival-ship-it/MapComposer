//! Linhas de caminho de ferro (509.1): um traço preto com uma fila de traços brancos ao meio.
//!
//! Procuram-se pelos traços brancos, que mais nada tem com aquele tamanho dentro de preto. A linha inteira tira-se
//! depois da imagem, para os bocados dela não parecerem muros nem triângulos.

use std::collections::HashMap;

use mapcomposer_comum::desenho::Janela;
use mapcomposer_comum::geometria::*;
use mapcomposer_comum::manchas::Mascara;
use mapcomposer_comum::omap::{com_filhos_mut, Ficheiro, Objeto, Tipo};
use mapcomposer_comum::vetor::{vetorizar, Ajuste};

use super::cores::Cor::*;
use super::Observada;

pub const FERROVIA: &str = "509.1";
/// Comprimento dos traços brancos e distância entre os meios de dois seguidos, em mm.
const BRANCO: f64 = 1.0;
const PASSO: f64 = 2.5;

struct Traco {
    centro: Ponto,
    u: Ponto,
}

/// Encontra as linhas e tira-as da imagem. Devolve-as com os píxeis que ocupavam.
pub fn extrair(o: &mut Observada, ficheiro: &mut Ficheiro) -> (Vec<Objeto>, Mascara) {
    let mm = o.mm;
    let mut zona = Mascara::nova(o.largura(), o.altura(), false);
    let (tracos, larga) = brancos(o);
    let preto = |p: Ponto| o.cores.em(p[0].round() as i32, p[1].round() as i32) == Some(Preto);
    let branco = |p: Ponto| o.cores.em(p[0].round() as i32, p[1].round() as i32) == Some(Branco);
    // Cada traço liga-se ao mais próximo de cada lado que o continue.
    let lado = 4.2 * PASSO * mm;
    let celula = |p: Ponto| ((p[0] / lado).floor() as i32, (p[1] / lado).floor() as i32);
    let mut grelha: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    tracos.iter().enumerate().for_each(|(k, t)| grelha.entry(celula(t.centro)).or_default().push(k));
    let mut pares: Vec<(f64, [(usize, bool); 2])> = Vec::new();
    for (i, a) in tracos.iter().enumerate() {
        let (cx, cy) = celula(a.centro);
        for &j in (0..9).filter_map(|k| grelha.get(&(cx + k % 3 - 1, cy + k / 3 - 1))).flatten().filter(|&&j| j > i) {
            let b = &tracos[j];
            let d = menos(b.centro, a.centro);
            let n = norma(d);
            let passos = (n / (PASSO * mm)).round();
            let v = unitario(d);
            // Entre dois podem faltar alguns, onde duas linhas se juntam ou se cruzam.
            let certo = if passos > 1.0 { 0.995 } else { 0.985 };
            if !(1.0..=4.0).contains(&passos) || (n / (PASSO * mm) - passos).abs() > 0.13 * passos.sqrt() || escalar(a.u, v).abs() < certo || escalar(b.u, v).abs() < certo {
                continue;
            }
            let a_vista = (1..40).map(|k| soma(a.centro, vezes(d, f64::from(k) / 40.0)))
                .filter(|&p| norma(menos(p, a.centro)) > 0.6 * BRANCO * mm && norma(menos(p, b.centro)) > 0.6 * BRANCO * mm);
            let (mut todos, mut pretos) = (0, 0);
            a_vista.for_each(|p| { todos += 1; pretos += usize::from(preto(p) || passos > 1.0 && branco(p)); });
            if (pretos as f64) < if passos > 1.0 { 0.9 } else { 0.8 } * f64::from(todos) {
                continue;
            }
            let desvio = 2.0 - escalar(a.u, v).abs() - escalar(b.u, v).abs();
            pares.push((passos + 20.0 * desvio, [(i, escalar(a.u, v) > 0.0), (j, escalar(b.u, v) < 0.0)]));
        }
    }
    pares.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut vizinho: HashMap<(usize, bool), usize> = HashMap::new();
    for (_, [a, b]) in pares {
        if !vizinho.contains_key(&a) && !vizinho.contains_key(&b) {
            vizinho.insert(a, b.0);
            vizinho.insert(b, a.0);
        }
    }
    let mut usado = vec![false; tracos.len()];
    let mut objetos = Vec::new();
    // Primeiro as pontas; o que sobrar são linhas fechadas, que não há.
    for inicio in 0..tracos.len() {
        let livres = [false, true].map(|l| !vizinho.contains_key(&(inicio, l)));
        if usado[inicio] || livres[0] == livres[1] {
            continue;
        }
        let mut fila = vec![inicio];
        usado[inicio] = true;
        while let Some(&k) = [false, true].iter().filter_map(|&l| vizinho.get(&(fila[fila.len() - 1], l))).find(|&&k| !usado[k]) {
            usado[k] = true;
            fila.push(k);
        }
        if fila.len() < 2 {
            continue;
        }
        let mut meio: Vec<Ponto> = fila.iter().map(|&k| tracos[k].centro).collect();
        for _ in 0..2 {
            // A linha começa e acaba com um traço branco inteiro.
            let (p, antes) = (meio[meio.len() - 1], meio[meio.len() - 2]);
            let mut u = unitario(menos(p, antes));
            let mut p = p;
            // Onde duas linhas se juntam, os traços brancos ficam em bocados: segue-se pela tinta, passo a passo.
            // Os traços brancos podem estar tapados pela outra linha: só conta se voltarem a aparecer mais à frente.
            let mut certo = meio.len();
            for _ in 0..16 {
                let lado = [-u[1], u[0]];
                // O passo ajusta-se um pouco ao comprimento de cada linha.
                let seguinte = (0..63).filter_map(|k| {
                    let (d, passo) = (f64::from(k % 9 - 4), PASSO * mm * (1.0 + 0.017 * f64::from(k / 9 - 3)));
                    let q = soma(soma(p, vezes(u, passo)), vezes(lado, d));
                    let v = menos(q, p);
                    let (mut tinta, mut certos, mut brancos) = (0, 0, 0);
                    for k in 1..=40 {
                        let s = f64::from(k) / 40.0;
                        let r = soma(p, vezes(v, s));
                        tinta += [0.0, 0.17 * mm, -0.17 * mm].iter().filter(|&&d| { let r = soma(r, vezes(lado, d)); preto(r) || branco(r) }).count();
                        let entre = (s - 0.5).abs() * PASSO < 0.5 * (PASSO - BRANCO);
                        certos += usize::from(if entre { preto(r) } else { branco(r) });
                        brancos += usize::from(!entre && branco(r));
                    }
                    // Entre os traços brancos desta linha podem ver-se os da outra.
                    let bem = tinta >= 116 && (certos >= 26 || brancos >= 12 && certos >= 21);
                    (bem || tinta >= 114 && certos >= 19 && meio.len() < certo + 6).then_some((certos, q, bem, (d.abs() * 100.0) as i32 + (passo - PASSO * mm).abs() as i32))
                }).max_by_key(|s| 25 * s.0 as i32 - s.3 / 4);
                let Some((certos, q, bem, _)) = seguinte else { break };
                // Uma linha que se junta a outra acaba nela.
                if tracos.iter().enumerate().any(|(k, t)| usado[k] && !fila.contains(&k) && norma(menos(t.centro, q)) < 0.12 * mm && escalar(t.u, u).abs() > 0.998) {
                    break;
                }
                u = unitario(soma(vezes(u, 2.0), unitario(menos(q, p))));
                meio.push(q);
                p = q;
                if bem && (certos >= 32 || certo + 1 == meio.len()) {
                    certo = meio.len();
                }
            }
            meio.truncate(certo);
            if meio.len() > 1 {
                (p, u) = (meio[meio.len() - 1], unitario(menos(meio[meio.len() - 1], meio[meio.len() - 2])));
            }
            meio.push(soma(p, vezes(u, 0.5 * BRANCO * mm)));
            meio.reverse();
        }
        zona.risco(&meio, 0.5 * larga + 1.0);
        let pontos: Vec<Ponto> = meio.windows(2).flat_map(|w| {
            let n = norma(menos(w[1], w[0])).round().max(1.0) as usize;
            let (a, d) = (w[0], menos(w[1], w[0]));
            (0..n).map(move |k| soma(a, vezes(d, k as f64 / n as f64)))
        }).chain(meio.last().copied()).collect();
        let anel = vetorizar(&pontos, false, &Ajuste { braco: 1.5 * mm, tolerancia: 0.05 * mm, angulo: 181.0, natural: false, eixo: true });
        objetos.push(Objeto { codigo: FERROVIA.into(), tipo: Tipo::Linha, aneis: vec![anel], angulo: 0.0 });
    }
    if !objetos.is_empty() {
        medidas(ficheiro, larga / mm);
        o.apagar(&zona);
    }
    (objetos, zona)
}

/// Os traços brancos dentro de preto e a largura das linhas, em píxeis.
fn brancos(o: &Observada) -> (Vec<Traco>, f64) {
    let mm = o.mm;
    let branco = o.cores.de(|c| c == Branco);
    let (etiquetas, manchas) = branco.manchas(false);
    let mut larguras = Vec::new();
    let tracos = manchas.iter().filter(|m| (0.12 * mm * mm..0.45 * mm * mm).contains(&(m.area as f64))).filter_map(|m| {
        let (mut xx, mut xy, mut yy) = (1.0 / 12.0, 0.0, 1.0 / 12.0);
        let Janela { x0, y0, x1, y1 } = m.janela;
        let (mut beira, mut escura) = (0, 0);
        for y in y0 - 2..y1 + 2 {
            for x in x0 - 2..x1 + 2 {
                let nossa = |x, y| etiquetas.em(x, y) == Some(m.etiqueta);
                if nossa(x, y) {
                    let d = menos([x as f64, y as f64], m.centro);
                    let n = m.area as f64;
                    (xx, xy, yy) = (xx + d[0] * d[0] / n, xy + d[0] * d[1] / n, yy + d[1] * d[1] / n);
                } else if [(-2, 0), (2, 0), (0, -2), (0, 2), (-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|&(dx, dy)| nossa(x + dx, y + dy)) {
                    beira += 1;
                    escura += usize::from(o.cores.em(x, y) == Some(Preto));
                }
            }
        }
        let (meio, raiz) = ((xx + yy) / 2.0, (((xx - yy) / 2.0).powi(2) + xy * xy).sqrt());
        // Um retângulo de lado c tem variância c²/12.
        let (comprido, largo) = ((12.0 * (meio + raiz)).sqrt(), (12.0 * (meio - raiz).max(0.0)).sqrt());
        let t = 0.5 * (2.0 * xy).atan2(xx - yy);
        let serve = (0.75 * BRANCO..1.25 * BRANCO).contains(&(comprido / mm)) && (0.14..0.42).contains(&(largo / mm)) && escura as f64 > 0.75 * beira as f64;
        serve.then(|| Traco { centro: m.centro, u: [t.cos(), t.sin()] })
    }).collect::<Vec<_>>();
    // A largura mede-se atravessando a linha entre dois traços brancos.
    for t in &tracos {
        let p = soma(t.centro, vezes(t.u, 0.5 * PASSO * mm));
        let lado = |s: f64| (0..(0.6 * mm) as i32).find(|&d| {
            let q = soma(p, vezes([-t.u[1], t.u[0]], s * f64::from(d) * 0.5));
            o.claridade.em(q[0].round() as i32, q[1].round() as i32).is_none_or(|v| v > 90.0)
        });
        if let (Some(a), Some(b)) = (lado(1.0), lado(-1.0)) {
            larguras.push(0.5 * f64::from(a + b));
        }
    }
    let largura = if larguras.is_empty() { 0.45 * mm } else { super::tracos::mediana(&larguras) };
    (tracos, largura)
}

/// A linha que se vê: traços brancos por cima de um traço preto, com a largura medida. No modelo são traços pretos
/// sobre branco, e a linha começaria por um deles.
fn medidas(ficheiro: &mut Ficheiro, larga: f64) {
    let dentro = ((larga - 0.2).clamp(0.2, 0.4) * 20.0).round() * 50.0;
    let cor = |nome: &str| ficheiro.conjunto.nomes_das_cores.iter().find(|(_, n)| *n == nome).map(|(p, _)| p.to_string());
    let (Some(branco), Some(preto)) = (cor("White for course overprint"), cor("Black 100%")) else { return };
    ficheiro.alterar(|raiz| com_filhos_mut(raiz, "symbol", &mut |s| {
        if s.attributes.get("code").is_some_and(|c| c == FERROVIA) {
            com_filhos_mut(s, "line_symbol", &mut |l| {
                let tracejada = l.attributes.get("dashed").is_some_and(|d| d == "true");
                l.attributes.insert("line_width".into(), dentro.to_string());
                l.attributes.insert("color".into(), if tracejada { &branco } else { &preto }.clone());
                if tracejada {
                    l.attributes.insert("dash_length".into(), (BRANCO * 1000.0).to_string());
                    l.attributes.insert("break_length".into(), ((PASSO - BRANCO) * 1000.0).to_string());
                }
            });
        }
    }));
}

#[cfg(test)]
mod testes {
    use super::*;
    use mapcomposer_comum::mapa::Imagem;

    #[test]
    fn os_tracos_brancos_dentro_de_preto() {
        // 600 ppp: três traços brancos numa linha preta sobre verde-azeitona.
        let (l, a) = (260usize, 40usize);
        let rgb = (0..l * a).map(|k| {
            let (x, y) = (k % l, k / l);
            match (x, y) {
                (10..=245, 17..=22) if (x - 10) % 59 >= 35 => [255; 3],
                (10..=245, 15..=24) => [0; 3],
                _ => [171, 166, 55],
            }
        }).collect();
        let (o, _) = Observada::nova(&Imagem { largura: l, altura: a, rgb }, 600.0);
        let (tracos, _) = brancos(&o);
        assert_eq!(tracos.len(), 4);
        assert!(tracos.iter().all(|t| t.u[0].abs() > 0.99 && (t.centro[1] - 19.5).abs() < 0.6));
    }
}
