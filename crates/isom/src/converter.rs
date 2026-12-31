//! Da imagem aos objetos do mapa.

use mapcomposer_comum::desenho::com_ponto_de_traco;
use mapcomposer_comum::geometria::{achatar as achatar_comum, Vertice};
use crate::areas::{self, cobertura, fundo, vetorizar};
use crate::curvas::*;
use crate::desenho::Desenho;
use crate::discos;
use crate::imagem::{interpolar, Grelha, Imagem, Mascara};
use crate::grafo::*;
use crate::linhas::*;
use crate::morfologia::*;
use crate::omap::{Forma, Lugar, Modelo, Objeto};
use crate::tintas::{Tinta, Tinta::*, Tintas};
use crate::tramas::{self, Ha};
use rayon::prelude::*;
use std::f64::consts::FRAC_PI_4;

pub const CONTORNO: Ajuste = Ajuste { tolerancia: 0.25, quina: 38.0, braco: 7.0 };

/// Asa do parêntese das pontes (512), em milímetros da norma: para trás e para o lado.
///
/// Medida na imagem: menos de metade da que vem no conjunto de símbolos.
const ASA: P = [0.135, 0.196];

/// Eixo do parêntese de ponte que coincide com uma mancha solta.
fn ponte(k: &Mancha, w: usize, u: f64) -> Option<[P; 2]> {
    let p: Vec<P> = k.pixeis.iter().map(|&p| [(p as usize % w) as f64, (p as usize / w) as f64]).collect();
    let meus: std::collections::HashSet<u32> = k.pixeis.iter().copied().collect();
    let fora_dela: Vec<P> = (k.y0.saturating_sub(3)..=k.y1 + 3)
        .flat_map(|y| (k.x0.saturating_sub(3)..=k.x1 + 3).map(move |x| (x, y)))
        .filter(|&(x, y)| !meus.contains(&((y * w + x) as u32)))
        .map(|(x, y)| [x as f64, y as f64])
        .collect();
    let experimentar = |b: P, fins: &[P]| {
        let mut melhor = ([[0.0; 2]; 2], 0.0);
        for &c in fins {
            let l = dist(b, c);
            if !(0.35 * u..0.8 * u).contains(&l) {
                continue;
            }
            let d = unit(sub(c, b));
            // As asas ficam à esquerda do sentido da linha.
            let lado = [d[1], -d[0]];
            let asa = |q: P, s: f64| som(q, som(vezes(d, s * ASA[0] * u), vezes(lado, ASA[1] * u)));
            let linha = [asa(b, -1.0), b, c, asa(c, 1.0)];
            let preto = |q: P| a_linha(q, &linha) <= 0.09 * u;
            let ambos = p.iter().filter(|&&q| preto(q)).count();
            let so_um = p.len() - ambos + fora_dela.iter().filter(|&&q| preto(q)).count();
            let acerto = ambos as f64 / (ambos + so_um) as f64;
            if acerto > melhor.1 {
                melhor = ([b, c], acerto);
            }
        }
        melhor
    };
    // Primeiro um píxel em cada quatro; depois todos, à volta do melhor.
    let poucos: Vec<P> = p.iter().copied().filter(|q| q[0] % 2.0 == 0.0 && q[1] % 2.0 == 0.0).collect();
    let (eixo, acerto) = poucos.par_iter().map(|&b| experimentar(b, &poucos)).max_by(|a, b| a.1.total_cmp(&b.1))?;
    if acerto < 0.6 {
        return None;
    }
    let [de, ate] = eixo.map(|e| p.iter().copied().filter(|&q| dist(e, q) < 2.0).collect::<Vec<P>>());
    let (eixo, acerto) = de.iter().map(|&b| experimentar(b, &ate)).max_by(|a, b| a.1.total_cmp(&b.1))?;
    (acerto > 0.8).then_some(eixo)
}

/// A que distância do início da linha fica o ponto dela mais próximo deste.
fn onde_na_linha(l: &[P], p: P) -> f64 {
    let (mut melhor, mut ate) = ((f64::MAX, 0.0), 0.0);
    for v in l.windows(2) {
        let (d, c) = (sub(v[1], v[0]), dist(v[0], v[1]).max(1e-9));
        let t = ((p[0] - v[0][0]) * d[0] + (p[1] - v[0][1]) * d[1]) / (c * c);
        let t = t.clamp(0.0, 1.0);
        let longe = dist(p, som(v[0], vezes(d, t)));
        if longe < melhor.0 {
            melhor = (longe, ate + t * c);
        }
        ate += c;
    }
    melhor.1
}

/// Metade da largura, em milímetros, das linhas finas castanhas e pretas.
const MEIA_LINHA: f64 = 0.12;
/// Tinta de um píxel mesmo cheio.
const CHEIO: f32 = 0.8;

/// A tinta que há em cada píxel. Entre duas linhas muito juntas o papel mal se vê, e as duas parecem uma mancha:
/// nas mais largas do que uma linha, só conta como tinta o que está mesmo cheio.
fn separar_vizinhas(tinta: &Grelha<f32>, meia_largura: f64) -> Mascara {
    let mut m = tinta.mapa(|c| c > 0.5);
    let largo = dilatar(&abertura(&m, meia_largura), 1.0);
    for k in manchas(&largo, true).0 {
        // O que não é orla: à volta tudo tem mais de metade.
        let dentro = |p: usize| p > m.w && p + m.w < m.v.len() && [p - 1, p + 1, p - m.w, p + m.w].iter().all(|&q| tinta.v[q] > 0.5);
        let vagos = k.pixeis.iter().filter(|&&p| tinta.v[p as usize] < CHEIO && dentro(p as usize)).count();
        if vagos > 2 {
            k.pixeis.iter().for_each(|&p| m.v[p as usize] &= tinta.v[p as usize] > CHEIO);
        }
    }
    m
}

/// Entre duas linhas pretas a um píxel uma da outra, o papel fica cinzento e passa por preto. É papel o que for mais claro
/// do que o preto que tem dos dois lados.
fn abrir_intervalos(tinta: &mut Grelha<f32>, img: &Imagem) {
    const ALCANCE: i64 = 4;
    let (w, h) = (img.w as i64, img.h as i64);
    let luz = img.mapa(|c| c.iter().map(|&v| v as i32).sum::<i32>() / 3);
    let vales: Vec<usize> = (0..tinta.v.len()).into_par_iter().filter(|&p| {
        if tinta.v[p] < 0.3 || luz.v[p] < 70 {
            return false;
        }
        let (x, y) = (p as i64 % w, p as i64 / w);
        let escuro = |dx: i64, dy: i64| (1..=ALCANCE).any(|k| {
            let (a, b) = (x + k * dx, y + k * dy);
            a >= 0 && b >= 0 && a < w && b < h && luz.v[(b * w + a) as usize] < luz.v[p] - 60
        });
        [(1, 0), (0, 1)].iter().any(|&(dx, dy)| escuro(dx, dy) && escuro(-dx, -dy))
    }).collect();
    for p in vales {
        // Sem tinta nenhuma: a largura de cada linha mede-se até onde ela acaba.
        tinta.v[p] = 0.0;
    }
}

/// Colunas à mesma distância umas das outras: a primeira que cabe na imagem e a distância, se três ou mais o confirmarem.
fn colunas_iguais(xs: &[f64], largura: f64) -> Option<(f64, f64)> {
    let bate = |x0: f64, d: f64| xs.iter().filter(|&&x| ((x - x0) / d - ((x - x0) / d).round()).abs() * d < 2.5).count();
    let melhor = xs.iter().enumerate().flat_map(|(i, &a)| xs[i + 1..].iter().flat_map(move |&b| (1..=3).map(move |k| (a, (b - a) / k as f64))))
        .filter(|&(_, d)| d > largura / 40.0 && d > 40.0)
        .max_by(|a, b| bate(a.0, a.1).cmp(&bate(b.0, b.1)).then(a.1.total_cmp(&b.1)))?;
    let n = bate(melhor.0, melhor.1);
    (n >= 3 && n + 1 >= xs.len()).then(|| (melhor.0.rem_euclid(melhor.1), melhor.1))
}

/// Média móvel, três vezes em cada direção: quase uma gaussiana.
fn esbater(g: &Grelha<f32>, meio: usize) -> Grelha<f32> {
    let (w, h) = (g.w, g.h);
    let mut g = g.mapa(|v| v);
    let passar = |v: &[f32]| -> Vec<f32> {
        let mut soma = vec![0f64; v.len() + 1];
        v.iter().enumerate().for_each(|(i, &x)| soma[i + 1] = soma[i] + x as f64);
        let em = |i: usize| ((soma[(i + meio + 1).min(v.len())] - soma[i.saturating_sub(meio)]) / (2 * meio + 1) as f64) as f32;
        (0..v.len()).map(em).collect()
    };
    for _ in 0..3 {
        g.v.par_chunks_mut(w).for_each(|l| l.copy_from_slice(&passar(l)));
        let colunas: Vec<Vec<f32>> = (0..w).into_par_iter().map(|x| passar(&(0..h).map(|y| g.v[y * w + x]).collect::<Vec<_>>())).collect();
        g.v.par_chunks_mut(w).enumerate().for_each(|(y, l)| l.iter_mut().zip(&colunas).for_each(|(v, c)| *v = c[y]));
    }
    // O que sobra dos arredondamentos não conta.
    g.mapa(|v| if v < 1e-4 { 0.0 } else { v })
}

/// Onde nasce um dente de vedação: a ponta vê-se melhor do que a base, e o dente avança sempre a
/// mesma distância no sentido da linha.
fn base_do_dente(f: &Farpa, l: &[P], avanco: f64) -> P {
    let ponta = som(f.base, vezes(f.direcao, f.comprimento));
    let pe = |w: &[P]| {
        let v = sub(w[1], w[0]);
        let t = (dot(sub(ponta, w[0]), v) / dot(v, v).max(1e-12)).clamp(0.0, 1.0);
        (som(w[0], vezes(v, t)), unit(v))
    };
    let (p, u) = l.windows(2).map(pe).min_by(|a, b| dist(a.0, ponta).total_cmp(&dist(b.0, ponta))).unwrap();
    som(p, vezes(u, -avanco))
}

/// Muro ou vedação, com as marcas que se viram na imagem.
struct Marcada {
    codigo: &'static str,
    l: Anel,
    fechada: bool,
    marcas: Vec<P>,
}

impl Marcada {
    fn nova(codigo: &'static str, l: &Linha, marcas: Vec<P>) -> Self {
        // Uma vedação é fina: metade da largura dela já se vê fora do sítio.
        Marcada { codigo, l: poligonal(&l.l, if codigo == "516" { 1.8 } else { 2.5 }), fechada: l.fechada, marcas }
    }

    /// O canto onde o fim desta linha encontra o início da outra, se estiverem juntos.
    fn canto(&self, outra: &Marcada) -> Option<P> {
        let n = self.l.len();
        let (a, b) = (self.l[n - 1].p, outra.l[0].p);
        if self.codigo != outra.codigo || dist(a, b) > 8.0 {
            return None;
        }
        let u = unit(sub(a, self.l[n - 2].p));
        let v = unit(sub(outra.l[1].p, b));
        let x = cruzar((a, u), (b, v)).filter(|&x| dist(x, a) < 8.0 && dist(x, b) < 8.0);
        Some(x.unwrap_or(vezes(som(a, b), 0.5)))
    }
}

/// A linha com um ponto de traço em cada poste.
fn com_postes(a: Anel, postes: &[P]) -> Anel {
    let mut a: Vec<Vertice> = a.iter().map(|n| Vertice::em(n.p, n.m)).collect();
    for &p in postes {
        let l = achatar_comum(&a);
        a = com_ponto_de_traco(&a, onde_na_linha(&l, p));
    }
    a.iter().map(|v| No { p: v.p(), m: v.marca }).collect()
}

/// Junta os lados do mesmo muro ou vedação que o reconhecimento separou nos cantos.
fn juntar_marcadas(mut v: Vec<Marcada>) -> Vec<Marcada> {
    let mut i = 0;
    while i < v.len() {
        let mut par = None;
        if !v[i].fechada {
            for j in 0..v.len() {
                if j == i && v[i].l.len() <= 3 || v[j].fechada {
                    continue;
                }
                // Os pontos do muro são iguais dos dois lados; os dentes da vedação não.
                for virar in [false, true] {
                    if virar && (j == i || !matches!(v[i].codigo, "513" | "514" | "515")) {
                        continue;
                    }
                    if virar {
                        v[j].l.reverse();
                    }
                    if let Some(x) = v[i].canto(&v[j]) {
                        par = Some((j, x));
                        break;
                    }
                    if virar {
                        v[j].l.reverse();
                    }
                }
                if par.is_some() {
                    break;
                }
            }
        }
        let Some((j, x)) = par else {
            i += 1;
            continue;
        };
        let n = v[i].l.len();
        v[i].l[n - 1] = no(x);
        if j == i {
            v[i].l[0] = no(x);
            v[i].fechada = true;
        } else {
            let outra = v.remove(j);
            let i = if j < i { i - 1 } else { i };
            v[i].l.extend(outra.l.into_iter().skip(1));
            v[i].marcas.extend(outra.marcas);
        }
        i = 0;
    }
    v
}

/// Pinta um disco numa máscara.
pub fn disco(m: &mut Mascara, c: P, r: f64) {
    let k = r.ceil() as i64;
    let (x0, y0) = (c[0].round() as i64, c[1].round() as i64);
    for y in y0 - k..=y0 + k {
        for x in x0 - k..=x0 + k {
            if x >= 0 && y >= 0 && x < m.w as i64 && y < m.h as i64 && dist([x as f64, y as f64], c) <= r {
                m.por(x as usize, y as usize, true);
            }
        }
    }
}

/// Passa um ponto para a cor da área à volta, sem mexer no que se imprime por cima.
fn apagar_ponto(i: &mut Imagem, c: P, r: f64, ponto: [u8; 3], area: [u8; 3]) {
    let cor = |c: [u8; 3]| c.map(|v| v as f64);
    let v: Vec<f64> = (0..3).map(|k| cor(area)[k] - cor(ponto)[k]).collect();
    let vv = v.iter().map(|x| x * x).sum::<f64>().max(1.0);
    for y in (c[1] - r).ceil().max(0.0) as usize..=((c[1] + r) as usize).min(i.h - 1) {
        for x in (c[0] - r).ceil().max(0.0) as usize..=((c[0] + r) as usize).min(i.w - 1) {
            if dist([x as f64, y as f64], c) > r {
                continue;
            }
            let q = cor(i.em(x, y));
            let d: Vec<f64> = (0..3).map(|k| q[k] - cor(ponto)[k]).collect();
            let t = (0..3).map(|k| d[k] * v[k]).sum::<f64>() / vv;
            // Só as misturas das duas cores.
            if (0..3).all(|k| (d[k] - t * v[k]).abs() < 30.0) && (-0.2..1.3).contains(&t) {
                i.por(x, y, area);
            }
        }
    }
}

/// Centros das cruzes verdes em X (419): as duas diagonais cheias e nada entre elas.
fn cruzes(verde: &Mascara, u: f64) -> Vec<P> {
    let ha = |x: f64, y: f64| f64::from(u8::from(verde.ou(x.round() as i64, y.round() as i64, false)));
    let braco: Vec<f64> = (-7..=7).map(|k| f64::from(k) / 7.0 * 0.38 * u).collect();
    let lados: Vec<P> = (-1..=1).flat_map(|k| {
        let (d, e) = (0.36 * u, f64::from(k) * 0.12 * u);
        [[d, e], [-d, e], [e, d], [e, -d]]
    }).collect();
    let nota = |x: f64, y: f64| {
        let cheio = braco.iter().map(|&t| ha(x + t, y + t) + ha(x + t, y - t)).sum::<f64>() / (2 * braco.len()) as f64;
        cheio - lados.iter().map(|l| ha(x + l[0], y + l[1])).sum::<f64>() / lados.len() as f64
    };
    let mut boas: Vec<(f64, P)> = vec![];
    for (i, _) in verde.v.iter().enumerate().filter(|v| *v.1) {
        let c = [(i % verde.w) as f64, (i / verde.w) as f64];
        let n = nota(c[0], c[1]);
        if n > 0.8 {
            boas.push((n, c));
        }
    }
    let mut centros: Vec<P> = vec![];
    while let Some(melhor) = boas.iter().map(|b| b.0).reduce(f64::max) {
        let cimo = boas.iter().find(|b| b.0 == melhor).map_or([0.0; 2], |b| b.1);
        let iguais: Vec<P> = boas.iter().filter(|b| b.0 == melhor && dist(b.1, cimo) < 0.3 * u).map(|b| b.1).collect();
        let n = iguais.len() as f64;
        centros.push([iguais.iter().map(|p| p[0]).sum::<f64>() / n, iguais.iter().map(|p| p[1]).sum::<f64>() / n]);
        boas.retain(|b| dist(b.1, cimo) > 0.8 * u);
    }
    centros
}

/// Parte de uma coroa circular coberta pela máscara.
pub fn coroa(m: &Mascara, c: P, r0: f64, r1: f64) -> f64 {
    let k = r1.ceil() as i64;
    let (x0, y0) = (c[0].round() as i64, c[1].round() as i64);
    let (mut a, mut n) = (0, 0);
    for y in y0 - k..=y0 + k {
        for x in x0 - k..=x0 + k {
            let d = dist([x as f64, y as f64], c);
            if d >= r0 && d <= r1 {
                n += 1;
                a += m.ou(x, y, false) as i32;
            }
        }
    }
    a as f64 / n.max(1) as f64
}

pub struct Conversor<'a> {
    pub t: Tintas,
    pub u: f64,
    pub modelo: &'a mut Modelo,
    pub objetos: Vec<Objeto>,
    /// Píxeis das tramas de linhas, que o programa de desenho ajusta à grelha de píxeis.
    pub tramas: Mascara,
    /// Píxeis das malhas de pontos.
    pub pontos: Mascara,
    /// A imagem sem os pontos das malhas: cada um com a cor da área em que está.
    pub limpa: Imagem,
    /// Os pontos das malhas que a orla da área pode cortar.
    pub na_orla: Mascara,
    /// Os sítios dos pontos de cada malha, vistos ou não, e o raio deles.
    pub malhas: Vec<(&'static str, f64, Vec<P>)>,
    /// Os traços dos limites a verde-escuro, já desenhados.
    escuros: Mascara,
    /// O mapa tem os limites da vegetação a verde: os pontos pretos em fila são pedras, e não outro limite.
    pub limites_a_verde: bool,
}

/// Píxeis que fazem parte de uma coluna cheia com pelo menos esta altura.
fn corridas_verticais(m: &Mascara, minimo: usize) -> Mascara {
    let mut s = Grelha::nova(m.w, m.h, false);
    for x in 0..m.w {
        let mut y = 0;
        while y < m.h {
            let mut b = y;
            while b < m.h && m.em(x, b) {
                b += 1;
            }
            if b - y >= minimo {
                (y..b).for_each(|y| s.por(x, y, true));
            }
            y = b + 1;
        }
    }
    s
}

/// Marca os cantos como pontos de traço: os sinais de uma vedação contam-se de canto a canto.
fn marcar_cantos(a: &mut Anel) {
    for i in 1..a.len().saturating_sub(1) {
        let curva = |j: usize| j < a.len() && a[j].m & CURVA != 0;
        // Pontos de controlo de uma curva não são cantos.
        if i >= 1 && curva(i - 1) || i >= 2 && curva(i - 2) {
            continue;
        }
        if angulo(sub(a[i].p, a[i - 1].p), sub(a[i + 1].p, a[i].p)) > 25.0 {
            a[i].m |= TRACO;
        }
    }
}

/// Divide uma fila de pontos para que o símbolo, que os espaça por igual, acerte em todos.
fn partir_fila(f: &[P], passo: f64) -> Vec<Vec<P>> {
    let mut s = vec![];
    let mut i = 0;
    while i + 1 < f.len() {
        let bate = |j: usize| {
            let v = &f[i..=j];
            let (c, n) = (comprimento(v), j - i);
            let mut d = 0.0;
            (c / passo).round() as usize == n
                && v.windows(2).enumerate().all(|(k, w)| {
                    d += dist(w[0], w[1]);
                    (d - c * (k + 1) as f64 / n as f64).abs() < 1.0
                })
        };
        let j = (i + 1..f.len()).rev().find(|&j| bate(j)).unwrap_or(i + 1);
        s.push(f[i..=j].to_vec());
        i = j;
    }
    s
}

/// O sinal de declive de uma curva tracejada pode sair de uma falha, sem lhe tocar: um risco solto, de través, ao lado dela.
fn riscos_soltos(v: Vec<Linha>, u: f64) -> (Vec<Farpa>, Vec<Linha>) {
    let sinal = |l: &Linha| {
        let (a, b) = (l.l[0], l.l[l.l.len() - 1]);
        if l.fechada || l.comprimento() > 0.36 * u || l.largura / u > 0.13 {
            return None;
        }
        let meio = vezes(som(a, b), 0.5);
        // O pé na curva mais próxima, longe das pontas dela.
        let (d, base) = v.iter().filter(|o| o.comprimento() > 1.5 * u).flat_map(|o| {
            let fim = o.l.len();
            o.l.iter().enumerate().filter(move |(i, _)| *i > 6 && i + 6 < fim).map(|(_, &p)| (dist(p, meio), p))
        }).min_by(|x, y| x.0.total_cmp(&y.0))?;
        let (dir, risco) = (unit(sub(meio, base)), unit(sub(b, a)));
        (d < 0.36 * u && d > 0.12 * u && (dir[0] * risco[0] + dir[1] * risco[1]).abs() > 0.85)
            .then_some(Farpa { base, direcao: dir, comprimento: d + l.comprimento() / 2.0, largura: 0.1 * u })
    };
    let sinais: Vec<Option<Farpa>> = v.iter().map(sinal).collect();
    let resto = v.into_iter().zip(&sinais).filter(|(_, s)| s.is_none()).map(|(l, _)| l).collect();
    (sinais.into_iter().flatten().collect(), resto)
}

/// Escarpa de terra: quatro ou mais riscos do mesmo lado de uma linha, à mesma distância uns dos outros. Os riscos ficam à
/// direita de quem anda ao longo dela.
fn escarpas_de_terra(farpas: &mut Vec<Farpa>, linhas: &[Linha], u: f64) -> Vec<Vec<P>> {
    let vizinhos = |a: &Farpa, b: &Farpa| {
        let d = dist(a.base, b.base);
        d > 0.33 * u && d < 0.68 * u && angulo(a.direcao, b.direcao) < 35.0 && {
            let (n, t) = (a.direcao, unit(sub(b.base, a.base)));
            // Riscos à direita: a normal é a direção rodada um quarto de volta.
            -t[1] * n[0] + t[0] * n[1] > 0.7
        }
    };
    let mut s = vec![];
    let mut usadas = vec![false; farpas.len()];
    for i in 0..farpas.len() {
        // Começa no que não tem nenhum antes.
        if usadas[i] || (0..farpas.len()).any(|k| vizinhos(&farpas[k], &farpas[i])) {
            continue;
        }
        let mut fila = vec![i];
        while let Some(k) = (0..farpas.len()).find(|k| !fila.contains(k) && vizinhos(&farpas[fila[fila.len() - 1]], &farpas[*k])) {
            fila.push(k);
        }
        if fila.len() < 4 {
            continue;
        }
        let mut b: Vec<P> = fila.iter().map(|&k| farpas[k].base).collect();
        // O risco da ponta faz quina com a linha, e não é uma farpa.
        let ultimo = farpas[fila[fila.len() - 1]];
        if let Some(p) = linhas.iter().filter(|l| l.comprimento() < 0.7 * u).flat_map(|l| [l.l[0], l.l[l.l.len() - 1]])
            .find(|&p| vizinhos(&ultimo, &Farpa { base: p, ..ultimo }))
        {
            b.push(p);
        }
        fila.iter().for_each(|&k| usadas[k] = true);
        s.push(b);
    }
    let mut k = 0;
    farpas.retain(|_| (!usadas[k], k += 1).0);
    s
}

/// A parte da máscara que toca nesta mancha, até uma certa distância do centro.
fn ligada(m: &Mascara, k: &Mancha, alcance: f64, c: P) -> Mascara {
    let mut parte = Grelha::nova(m.w, m.h, false);
    let mut fila: Vec<_> = k.pixeis.iter().map(|&p| (p as usize % m.w, p as usize / m.w)).collect();
    fila.iter().for_each(|&(x, y)| parte.por(x, y, true));
    while let Some((x, y)) = fila.pop() {
        for v in y.saturating_sub(1)..=(y + 1).min(m.h - 1) {
            for h in x.saturating_sub(1)..=(x + 1).min(m.w - 1) {
                if m.em(h, v) && !parte.em(h, v) && dist([h as f64, v as f64], c) <= alcance {
                    parte.por(h, v, true);
                    fila.push((h, v));
                }
            }
        }
    }
    parte
}

impl<'a> Conversor<'a> {
    pub fn novo(i: &Imagem, u: f64, modelo: &'a mut Modelo) -> Self {
        Conversor::com_tintas(i, Tintas::separar(i), u, modelo)
    }

    pub fn com_tintas(i: &Imagem, t: Tintas, u: f64, modelo: &'a mut Modelo) -> Self {
        Conversor { t, u, modelo, objetos: vec![], tramas: Grelha::nova(i.w, i.h, false), pontos: Grelha::nova(i.w, i.h, false), limpa: i.mapa(|c| c), na_orla: Grelha::nova(i.w, i.h, false), malhas: vec![], escuros: Grelha::nova(i.w, i.h, false), limites_a_verde: false }
    }

    fn vazia(&self) -> Mascara {
        Grelha::nova(self.t.classe.w, self.t.classe.h, false)
    }

    pub fn converter(&mut self) {
        let u = self.u;
        let por_cima = self.t.mascara(&[Azul, Castanho, Roxo, Preto]);
        let mut tapado = por_cima.clone();

        // Árvores: anel verde com o centro branco e uma orla branca.
        let verde = self.t.mascara(&[Verde]);
        let arvores = self.arvores(&verde);
        let mut discos = self.vazia();
        for &(c, grande) in &arvores {
            let (r, orla) = if grande { (0.45, 0.55) } else { (0.3, 0.3) };
            disco(&mut discos, c, r * u + 0.8);
            disco(&mut tapado, c, orla * u + 0.8);
            self.objetos.push(Objeto::ponto(if grande { "417" } else { "418" }, c, 0.0));
        }
        for c in cruzes(&verde.menos(&discos), u) {
            disco(&mut discos, c, 0.62 * u);
            disco(&mut tapado, c, 0.62 * u);
            self.objetos.push(Objeto::ponto("419", c, 0.0));
        }
        let escuros = self.limites_verdes(&discos);
        self.escuros = dilatar(&escuros, 1.5);
        self.limites_a_verde |= self.objetos.iter().filter(|o| o.codigo == "416.1").count() >= 4;
        tapado = tapado.ou_tambem(&dilatar(&escuros, 1.5));
        let verde = verde.menos(&discos).menos(&dilatar(&escuros, 1.0));

        // Riscas verdes.
        if let Some((largas, densas)) = tramas::verticais(&verde, &por_cima.ou_tambem(&discos), 0.84 * u, 0.13 * u, self.modelo.um, 0.6, &CONTORNO) {
            self.tramas = largas.mascara.ou_tambem(&densas.mascara);
            tapado = tapado.ou_tambem(&dilatar(&largas.mascara.ou_tambem(&densas.mascara), 1.0));
            self.modelo.acertar_trama("407", &[Lugar { linha: largas.fase, passo: largas.passo, ..Lugar::default() }]);
            self.modelo.acertar_trama("409", &[Lugar { linha: densas.fase, passo: densas.passo, ..Lugar::default() }]);
            self.objetos.extend(areas::objetos("407", largas.areas));
            self.objetos.extend(areas::objetos("409", densas.areas));
        }

        // Pântanos.
        let mut pantano = self.vazia();
        let mut azul = self.t.mascara(&[Azul]);
        let tinta_azul = self.t.cobertura(&[Azul]);
        let sobre_azul = self.t.mascara(&[Preto, Roxo]).ou_tambem(&discos);
        let filas = self.tirar_pontos(&mut azul, &tinta_azul, 0.125 * u, 0.45 * u, &sobre_azul);
        self.objetos.extend(filas.into_iter().map(|a| Objeto::linha("309", a)));
        for (codigo, passo, largura) in [("308", 0.3, 0.1), ("307.1", 0.5, 0.25)] {
            if let Some(r) = tramas::horizontais(&azul, &sobre_azul, passo * u, largura * u, 1.3 * u, self.modelo.um, &CONTORNO) {
                if r.areas.is_empty() {
                    continue;
                }
                self.modelo.acertar_trama(codigo, &[Lugar { linha: r.fase, passo: r.passo, ..Lugar::default() }]);
                self.objetos.extend(areas::objetos(codigo, r.areas));
                let cheia = dilatar(&r.mascara, 1.5);
                self.tramas = self.tramas.ou_tambem(&cheia);
                pantano = pantano.ou_tambem(&cheia);
                azul = azul.menos(&cheia);
            }
        }
        // Uma linha comprida ou inclinada não é um traço de pântano, mesmo que passe por uma fila.
        let mut tracos = azul.clone();
        for k in manchas(&azul.menos(&corridas_verticais(&azul, 12)), true).0 {
            let (_, a, b, g, _) = elipse_da(&k, azul.w);
            let comprida = k.largura() as f64 > 1.15 * u && (k.altura() > 4 || b > 2.4);
            if comprida || k.largura() > 12 && a > 4.0 * b && g.abs().min((g.abs() - std::f64::consts::PI).abs()) > 0.12 {
                k.pixeis.iter().for_each(|&p| tracos.v[p as usize] = false);
            }
        }
        if let Some(p) = tramas::pantano(&tracos, &sobre_azul, 0.3 * u, 0.9 * u, 1.15 * u, 0.1 * u, self.modelo.um, &Ajuste { tolerancia: 0.6, ..CONTORNO }) {
            self.modelo.acertar_trama("310", &[0, 1].map(|i| Lugar { linha: p.fila + i as f64 * p.passo, passo: 2.0 * p.passo, ao_longo: p.ao_longo[i], distancia: p.distancia }));
            self.objetos.extend(areas::objetos("310", p.areas));
            self.tramas = self.tramas.ou_tambem(&p.mascara);
            pantano = pantano.ou_tambem(&p.mascara);
        } else {
            let (areas, tracos) = self.pantanos_sem_trama(&sobre_azul.ou_tambem(&pantano));
            self.objetos.extend(areas::objetos("310", areas));
            self.tramas = self.tramas.ou_tambem(&dilatar(&tracos, 1.5));
            pantano = pantano.ou_tambem(&dilatar(&tracos, 1.5));
        }

        // Zona de acesso proibido, a roxo.
        let roxo = self.t.mascara(&[Roxo]);
        if roxo.contar() > 200 {
            let passo = 1.2 * u;
            let um = self.modelo.um;
            let lugar = |g: f64| {
                let (passo, linha, _) = tramas::fase_das_riscas(&roxo, g, passo, um);
                Lugar { linha, passo, ..Lugar::default() }
            };
            let lugares = [lugar(-FRAC_PI_4), lugar(FRAC_PI_4)];
            self.modelo.acertar_trama("709", &lugares);
            self.tramas = self.tramas.ou_tambem(&roxo);
            let cheio = fecho(&roxo, passo * 0.75).mapa(|x| x as u8 as f32);
            let zonas = vetorizar(&cheio, 400.0, &CONTORNO).into_iter().map(|z| {
                z.iter().map(|a| envolver(&reamostrar(&achatar(a), 1.0), 0.3 * u).into_iter().map(no).collect()).collect()
            });
            self.objetos.extend(areas::objetos("709", zonas.collect()));
        }

        self.areas_lisas(&tapado);
        self.castanho();
        self.azul(&pantano, &azul);
        self.preto();
    }

    /// Pântanos indistintos (310) pequenos de mais para se medir a trama no mapa: grupos de traços azuis deitados, em
    /// várias filas. Devolve as áreas e os traços.
    fn pantanos_sem_trama(&self, tapa: &Mascara) -> (Vec<Vec<Anel>>, Mascara) {
        let u = self.u;
        // Um traço a cavalo em duas filas de píxeis fica com meia tinta em cada uma: conta o tom, e não a cor cheia.
        let azulado = self.limpa.mapa(|c| {
            let [r, g, b] = c.map(|v| v as i32);
            b > r + 35 && b * 5 > g * 4
        });
        let deitados: Vec<Mancha> = manchas(&azulado.menos(tapa), true).0.into_iter()
            .filter(|k| (k.altura() as f64) < 0.3 * u && (k.largura() as f64) < 1.2 * u && k.largura() > 2 * k.altura())
            .collect();
        let perto = |a: &Mancha, b: &Mancha| {
            let vao = |a0: usize, a1: usize, b0: usize, b1: usize| a0.max(b0) as f64 - a1.min(b1) as f64;
            vao(a.x0, a.x1, b.x0, b.x1) < 0.6 * u && vao(a.y0, a.y1, b.y0, b.y1) < 0.6 * u
        };
        let (mut areas, mut tracos) = (vec![], self.vazia());
        let mut visto = vec![false; deitados.len()];
        for i in 0..deitados.len() {
            if std::mem::replace(&mut visto[i], true) {
                continue;
            }
            let mut grupo = vec![i];
            let mut n = 0;
            while let Some(&a) = grupo.get(n) {
                n += 1;
                for b in 0..deitados.len() {
                    if !visto[b] && perto(&deitados[a], &deitados[b]) {
                        visto[b] = true;
                        grupo.push(b);
                    }
                }
            }
            let altura = grupo.iter().map(|&k| deitados[k].y1).max().unwrap() - grupo.iter().map(|&k| deitados[k].y0).min().unwrap();
            if grupo.len() < 3 || (altura as f64) < 0.5 * u {
                continue;
            }
            let mut m = self.vazia();
            grupo.iter().flat_map(|&k| &deitados[k].pixeis).for_each(|&p| m.v[p as usize] = true);
            tracos = tracos.ou_tambem(&m);
            let cheio = fecho(&m, 0.45 * u).mapa(|x| x as u8 as f32);
            areas.extend(vetorizar(&cheio, 0.1 * u * u, &CONTORNO).into_iter().map(|z| {
                z.iter().take(1).map(|a| envolver(&reamostrar(&achatar(a), 1.0), 0.2 * u).into_iter().map(no).collect()).collect()
            }));
        }
        (areas, tracos)
    }

    /// Limites da vegetação a verde-escuro (416.1): filas de traços pequenos, mais escuros do que o verde cheio.
    fn limites_verdes(&mut self, tapa: &Mascara) -> Mascara {
        let u = self.u;
        let verde = self.t.paleta[Verde as usize];
        let cheio = verde.iter().map(|&v| v as i32).sum::<i32>() as f64;
        // Quanto cobre o verde-escuro: a orla de um traço tem metade da cor dele.
        let escuro = self.limpa.mapa(|c| {
            let [r, g, b] = c.map(|v| v as i32);
            let claro = (r + g + b) as f64 / cheio;
            // Misturado com o fundo clareia, mas continua mais azulado do que o verde das riscas.
            let azulado = b > r + 25 && b as f64 > 0.42 * g as f64;
            (g > r + 30 && g >= b + 8 && (claro < 0.62 || claro < 0.92 && azulado)) as u8 as f32
        });
        // O meio de um traço verde-escuro está mais perto do preto do que do verde, mas não é cinzento.
        let cinza = self.limpa.mapa(|[r, g, _]| (g as i32) < r as i32 + 25);
        let preto = dilatar(&self.t.mascara(&[Preto]).e(&cinza), 1.5);
        let mut m = self.vazia();
        let mut linhas = vec![];
        for k in manchas(&escuro.mapa(|c| c > 0.5).menos(tapa), true).0 {
            // A orla de um traço preto sobre verde tem a mesma cor, mas segue-o de ponta a ponta.
            let junto = k.pixeis.iter().filter(|&&p| preto.v[p as usize]).count();
            let (c, a, b, g, _) = elipse_da(&k, m.w);
            if (k.area() as f64) < 0.005 * u * u || junto * 2 > k.area() || b > 0.13 * u {
                continue;
            }
            k.pixeis.iter().for_each(|&p| m.v[p as usize] = true);
            // Dois traços que se tocam numa quina contam como um.
            let d = vezes([g.cos(), g.sin()], a.max(1.0));
            linhas.push(Linha::inteira(reamostrar(&[sub(c, d), som(c, d)], 1.0), 2.0 * b, false));
        }
        if linhas.len() < 4 {
            return self.vazia();
        }
        let livre = self.vazia();
        for l in ligar(linhas, &Ligar { tapa: &livre, tapado: 0.0, coberto: 1.0, falha: (0.5, 0.42 * u), traco: 0.8 * u, largura: 3.0 }) {
            // Um traço de través na grelha tem poucos píxeis escuros, mas sozinho não se distingue de uma sobra.
            if l.tracos.len() == 1 && l.comprimento() < 0.16 * u {
                continue;
            }
            // O número de traços do símbolo sai do comprimento: a linha fica inteira.
            let mut p = l.l.clone();
            if l.fechada {
                p.push(p[0]);
            }
            self.objetos.push(Objeto::linha("416.1", ajustar(&reamostrar(&p, 1.0), false, &EIXO)));
        }
        m
    }

    /// Eixos de uma tinta, já centrados, com as pontas soltas levadas até ao fim do traço.
    pub fn eixos(&self, m: &Mascara, tinta: &Grelha<f32>, largura_maxima: f64, risco: f64) -> (Vec<Linha>, Vec<Farpa>) {
        let mut g = Grafo::novo(m);
        g.sem_farpas();
        let farpas = g.tirar_riscos(0.25 * self.u, risco);
        g.resolver(42.0);
        let v = g
            .trocos
            .iter()
            .flat_map(|t| partir_por_largura(t, &g.raio))
            .filter(|t| {
                // Entre dois nós muito próximos só fica o próprio cruzamento.
                let c = comprimento(&t.l);
                let presas = t.nos.iter().flatten().filter(|&&n| n != usize::MAX).count();
                t.fechado && c > 8.0 || c > [1.9, 5.0, 9.0][presas]
            })
            .map(|t| {
                let (l, w) = afinar(&t, tinta, largura_maxima, [t.nos[0].is_none(), t.nos[1].is_none()]);
                Linha::inteira(l, w, t.fechado)
            })
            .collect();
        (v, farpas)
    }

    fn castanho(&mut self) {
        let u = self.u;
        let tinta = self.t.cobertura(&[Castanho]);
        let mut m = separar_vizinhas(&tinta, MEIA_LINHA * u);
        let por_cima = self.t.mascara(&[Preto, Azul, Roxo]);
        // Pontos do pontilhado.
        let (r, passo) = (0.125 * u, 0.45 * u);
        let filas = self.tirar_pontos(&mut m, &tinta, r, passo, &por_cima);
        self.objetos.extend(filas.into_iter().map(|a| Objeto::linha("108", a)));
        self.pontos_soltos(&mut m, &tinta, r, &por_cima);
        self.pontuais(&mut m, &tinta, Castanho, &["111", "112", "115"]);
        self.muros_de_terra(&mut m, &tinta, &por_cima);
        self.colinas(&mut m, &tinta);
        let (v, mut farpas) = self.eixos(&m, &tinta, 0.25 * u, 0.66 * u);
        let tapa = dilatar(&por_cima.ou_tambem(&m), 1.5);
        let v = ligar(v, &Ligar { tapa: &tapa, tapado: 34.0, coberto: 0.72, falha: (2.5, 0.55 * u), traco: 2.6 * u, largura: 1.3 });
        let (soltos, v) = riscos_soltos(v, u);
        farpas.extend(soltos);
        for b in escarpas_de_terra(&mut farpas, &v, u) {
            self.objetos.push(Objeto::linha("104", ajustar(&b, false, &EIXO)));
        }
        for l in v {
            let w = l.largura / u;
            // Falhas que nenhuma outra linha tapa.
            let falhas = l.tracos.windows(2).filter(|t| {
                let p = ponto_em(&l.l, (t[0].1 + t[1].0) / 2.0);
                !tapa.ou(p[0].round() as i64, p[1].round() as i64, false)
            });
            let falhas = falhas.count();
            let codigo = if falhas > 0 && w < 0.14 || falhas > 1 && w < 0.175 { "103" } else if w < 0.127 { "103" } else if w < 0.195 { "101" } else { "102" };
            if codigo == "103" {
                self.tracejada(codigo, &l, 2.0 * u, 0.2 * u, 1.2);
            } else {
                // Uma curva de nível não tem quinas.
                self.objetos.push(Objeto::linha(codigo, ajustar(&l.l, l.fechada, &Ajuste { quina: 180.0, ..EIXO })));
                if l.fechada {
                    self.fechar_ultima();
                }
            }
        }
        for f in farpas {
            let codigo = if f.largura / u < 0.12 { "103.1" } else { "101.1" };
            self.objetos.push(Objeto::ponto(codigo, f.base, f.direcao[0].atan2(-f.direcao[1])));
        }
    }

    /// Linhas de norte: finas, a direito, na vertical. Tira-as da tinta.
    ///
    /// Na mesma coluna têm de somar um comprimento mínimo, para não se confundirem com outras linhas.
    fn linhas_de_norte(&mut self, tinta: &mut Grelha<f32>, por_cima: &Mascara, codigo: &str, minimo: f64) {
        let (w, h) = (tinta.w, tinta.h);
        let cheio = tinta.mapa(|c| c > 0.5);
        let visto = if codigo == "601.3" && minimo > 0.0 { tinta.mapa(|c| c > 0.3) } else { cheio.clone() };
        let alto = corridas_verticais(&visto, 16);
        let mut norte: Vec<(P, P)> = vec![];
        for k in manchas(&alto, true).0 {
            if std::env::var("VER").is_ok() && k.altura() > 100 { eprintln!("norte? {codigo} {} {} {} {}", k.x0, k.y0, k.largura(), k.altura()); }
            if k.largura() > if minimo > 0.0 { 5 } else { 4 } || k.altura() < 20 {
                continue;
            }
            let lados = [k.x0 as i64 - 3, k.x1 as i64 + 3];
            let sos = (k.y0..=k.y1).filter(|&y| lados.iter().all(|&x| !cheio.ou(x, y as i64, false))).count();
            if sos * 2 < k.altura() {
                continue;
            }
            // Centro pela cobertura, sem contar as linhas em que outra coisa toca.
            let mut c = vec![];
            for y in k.y0..=k.y1 {
                let v = |x: i64| tinta.ou(x, y as i64, 0.0) as f64;
                let (a, b) = (k.x0 as i64 - 2, k.x1 as i64 + 2);
                if v(a - 1) + v(b + 1) == 0.0 {
                    let m: f64 = (a..=b).map(v).sum();
                    c.push((a..=b).map(|x| v(x) * x as f64).sum::<f64>() / m.max(1e-9));
                }
            }
            if c.is_empty() {
                continue;
            }
            let x = mediana(&c);
            let xi = (k.x0 + k.x1) / 2;
            let pa = |y: i64| tinta.ou(xi as i64, y, 0.0) as f64;
            let (a, b) = (k.y0 as f64 - 0.5 - pa(k.y0 as i64 - 1), k.y1 as f64 + 0.5 + pa(k.y1 as i64 + 1));
            norte.push(([x, a], [x, b]));
        }
        norte.sort_by(|a, b| (a.0[0].round(), a.0[1]).partial_cmp(&(b.0[0].round(), b.0[1])).unwrap());
        let mut juntas: Vec<(P, P)> = vec![];
        for n in norte {
            if let Some(a) = juntas.last_mut() {
                let vao = (a.1[1] as i64 + 1..n.0[1] as i64).all(|y| por_cima.ou(n.0[0] as i64, y, false) || visto.ou(n.0[0] as i64, y, false));
                if (a.0[0] - n.0[0]).abs() < 1.2 && vao && n.0[1] - a.1[1] < 60.0 {
                    a.1[1] = n.1[1];
                    continue;
                }
            }
            juntas.push(n);
        }
        let soma = |x: f64| juntas.iter().filter(|n| (n.0[0] - x).abs() < 1.2).map(|n| n.1[1] - n.0[1]).sum::<f64>();
        for (a, b) in juntas.iter().filter(|n| soma(n.0[0]) >= minimo) {
            self.objetos.push(Objeto::linha(codigo, vec![no(*a), no(*b)]));
            for y in a[1].max(0.0) as usize..=(b[1].ceil() as usize).min(h - 1) {
                for x in a[0].round() as i64 - 2..=a[0].round() as i64 + 2 {
                    // Onde uma linha larga cruza a de norte, fica a larga.
                    let livre = [-4, 4].iter().any(|d| !cheio.ou(a[0].round() as i64 + d, y as i64, false));
                    if livre && x >= 0 && x < w as i64 {
                        tinta.por(x as usize, y, 0.0);
                    }
                }
            }
        }
    }

    fn azul(&mut self, pantano: &Mascara, resto: &Mascara) {
        let u = self.u;
        let mut tinta = self.t.cobertura(&[Azul]);
        let (w, h) = (tinta.w, tinta.h);
        let cheio = tinta.mapa(|c| c > 0.5);
        let por_cima = self.t.mascara(&[Preto, Roxo, Verde]);
        let antes = self.objetos.len();
        self.linhas_de_norte(&mut tinta, &por_cima, "601.3", 0.0);
        let achadas: Vec<(f64, f64)> = self.objetos[antes..].iter().filter_map(|o| if let Forma::Linha(a) = &o.forma { Some((a[0].p[0], a[1].p[1] - a[0].p[1])) } else { None }).collect();
        let coluna = |x: f64| achadas.iter().filter(|a| (a.0 - x).abs() < 1.2).map(|a| a.1).sum::<f64>();
        let soma = achadas.iter().map(|a| coluna(a.0)).fold(0.0, f64::max);
        if soma < 0.2 * h as f64 {
            // Bocados de ribeiros, e não linhas de norte.
            self.objetos.truncate(antes);
            tinta = self.t.cobertura(&[Azul]);
            // As mais finas nunca enchem um píxel, e a tinta delas só se vê misturada com a do fundo.
            let p = self.t.paleta.map(|c| c.map(|v| v as f32));
            let fundos = [Branco, Amarelo50, Amarelo, Verde30].map(|t| p[t as usize]);
            let fina = self.limpa.mapa(|c| {
                let c = c.map(|v| v as f32);
                fundos.iter().map(|f| {
                    let v = [0, 1, 2].map(|k| p[Azul as usize][k] - f[k]);
                    let d = [0, 1, 2].map(|k| c[k] - f[k]);
                    let q = (v[0] * d[0] + v[1] * d[1] + v[2] * d[2]) / (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
                    let fora = (0..3).map(|k| (d[k] - q * v[k]).abs()).fold(0.0, f32::max);
                    if fora < 30.0 && q > 0.06 { q.min(1.0) } else { 0.0 }
                }).fold(0.0, f32::max)
            });
            let por_cima = por_cima.ou_tambem(&self.t.mascara(&[Castanho]));
            let mut nitida = fina.mapa(|q| if q > 0.15 { q } else { 0.0 });
            self.linhas_de_norte(&mut nitida, &por_cima, "601.3", 0.2 * h as f64);
            // As linhas de norte são todas à mesma distância. As que calham entre duas colunas de píxeis ainda se veem
            // menos, mas já se sabe onde têm de estar.
            let mut xs: Vec<f64> = self.objetos[antes..].iter().filter_map(|o| if let Forma::Linha(a) = &o.forma { Some(a[0].p[0]) } else { None }).collect();
            xs.sort_by(f64::total_cmp);
            xs.dedup_by(|a, b| (*a - *b).abs() < 3.0);
            if let Some((x0, d)) = colunas_iguais(&xs, w as f64) {
                let faltam: Vec<f64> = (0..).map(|k| x0 + k as f64 * d).take_while(|&x| x < w as f64 - 3.0)
                    .filter(|&x| x > 3.0 && xs.iter().all(|a| (a - x).abs() > 6.0)).collect();
                let mut larga = Grelha::nova(w, h, 0f32);
                for &x in &faltam {
                    let soma = |k: i64, y: usize| (-1..=1).map(|j| fina.ou(x.round() as i64 + k + j, y as i64, 0.0)).sum::<f32>();
                    let total = |k: i64| (0..h).map(|y| soma(k, y).min(0.5)).sum::<f32>();
                    let meio = (-2..=2).max_by(|&a, &b| total(a).total_cmp(&total(b))).unwrap_or(0);
                    for y in 0..h {
                        larga.por((x.round() as i64 + meio) as usize, y, if soma(meio, y) > 0.25 { 1.0 } else { 0.0 });
                    }
                }
                self.linhas_de_norte(&mut larga, &por_cima, "601.3", 0.15 * h as f64);
            }
        }
        for i in 0..w * h {
            if pantano.v[i] || !resto.v[i] && cheio.v[i] {
                tinta.v[i] = 0.0;
            }
        }
        let mut m = sem_pequenas(&tinta.mapa(|c| c > 0.5), 8, true);
        self.pantanos_pequenos(&mut m, &tinta);
        self.pontuais(&mut m, &tinta, Azul, &["303", "311", "312", "313"]);
        // Pontas de traços do pântano, partidos por outras linhas.
        let perto = dilatar(pantano, 12.0);
        for k in manchas(&m, true).0 {
            if k.altura() <= 4 && k.largura() < 26 && k.pixeis.iter().any(|&p| perto.v[p as usize]) {
                k.pixeis.iter().for_each(|&p| m.v[p as usize] = false);
            }
        }
        // Charcos e tanques: manchas mais largas do que qualquer linha.
        let largo = abertura(&m, 0.2 * u);
        let mut lagos = tinta.clone();
        let perto = dilatar(&largo, 2.0);
        for i in 0..w * h {
            if perto.v[i] {
                m.v[i] = false;
            } else {
                lagos.v[i] = 0.0;
            }
        }
        self.objetos.extend(areas::objetos("301.1", vetorizar(&lagos, 30.0, &CONTORNO)));
        let (v, _) = self.eixos(&m, &tinta, 0.3 * u, 0.66 * u);
        let tapa = dilatar(&self.t.mascara(&[Preto, Castanho, Roxo]).ou_tambem(&cheio), 1.5);
        // Onde se vê o branco, a água não passa: é o que distingue uma ponte de um aqueduto.
        let tapa = tapa.menos(&self.t.mascara(&[Branco]));
        let v = ligar(v, &Ligar { tapa: &tapa, tapado: 34.0, coberto: 0.85, falha: (3.0, 9.0), traco: 1.8 * u, largura: 1.5 });
        // Colunas onde há de certeza uma linha de norte: os bocados que lá sobram também são dela.
        let nortes: Vec<(f64, f64)> = self.objetos[antes..].iter().filter(|o| o.codigo == "601.3").filter_map(|o| if let Forma::Linha(a) = &o.forma { Some((a[0].p[0], a[1].p[1] - a[0].p[1])) } else { None }).collect();
        let certa = |x: f64| nortes.iter().filter(|a| (a.0 - x).abs() < 1.2).map(|a| a.1).sum::<f64>() >= 0.2 * h as f64;
        for l in v {
            let w = l.largura / u;
            let x = l.l.iter().map(|p| p[0]).sum::<f64>() / l.l.len() as f64;
            if w < 0.24 && l.l.iter().all(|p| (p[0] - x).abs() < 1.2) && nortes.iter().any(|a| (a.0 - x).abs() < 2.0 && certa(a.0)) {
                self.objetos.push(Objeto::linha("601.3", vec![no(l.l[0]), no(l.l[l.l.len() - 1])]));
                continue;
            }
            if l.tracos.len() > 1 || w < 0.24 && l.comprimento() < 1.9 * u {
                self.tracejada("306", &l, 1.25 * u, 0.25 * u, 1.2);
            } else {
                self.continua(if w > 0.24 { "304" } else { "305" }, &l);
            }
        }
    }

    /// O pântano do tamanho mínimo: quatro traços soltos, em cruz.
    fn pantanos_pequenos(&mut self, m: &mut Mascara, tinta: &Grelha<f32>) {
        let u = self.u;
        let ks: Vec<_> = manchas(m, true)
            .0
            .into_iter()
            .filter(|k| k.altura() <= 4 && (k.largura() as f64 - 0.9 * u).abs() < 3.5)
            .map(|k| {
                let c = elipse_da(&k, tinta.w).0;
                (k, c)
            })
            .collect();
        let (dx, dy) = (0.575 * u, 0.3 * u);
        let perto = |p: P| ks.iter().position(|(_, c)| dist(*c, p) < 1.8);
        for (_, c) in &ks {
            let meio = [c[0], c[1] + dy];
            let [Some(a), Some(b), Some(e), Some(d)] = [[0.0, -dy], [0.0, dy], [-dx, 0.0], [dx, 0.0]].map(|d| perto(som(meio, d))) else { continue };
            let meio = [a, b, e, d].iter().fold([0.0, 0.0], |s, &i| som(s, vezes(ks[i].1, 0.25)));
            self.objetos.push(Objeto::ponto("310.1", meio, 0.0));
            [a, b, e, d].iter().flat_map(|&i| &ks[i].0.pixeis).for_each(|&p| m.v[p as usize] = false);
        }
    }

    /// Símbolos pontuais: manchas soltas iguais ao desenho do símbolo.
    fn pontuais(&mut self, m: &mut Mascara, tinta: &Grelha<f32>, cor: Tinta, codigos: &[&str]) {
        const LADO: usize = 96;
        let mut paleta = [[255; 3]; 14];
        paleta[cor as usize] = [0; 3];
        let d = Desenho::novo(self.modelo, &paleta);
        let desenhar = |c: &str, p: P, g: f64| d.imagem(&[Objeto::ponto(c, p, g)], LADO, LADO).mapa(|c| 1.0 - c[0] as f64 / 255.0);
        // Os triângulos dos campos de blocos e os edifícios têm qualquer direção.
        let voltas = |c: &str| match c {
            "208.1" | "208.2" => 24,
            "521.1" => 6,
            _ => 1,
        };
        let centro = |g: &Grelha<f64>| {
            let (mut s, mut x, mut y) = (0.0, 0.0, 0.0);
            for (i, &c) in g.v.iter().enumerate() {
                s += c;
                x += c * (i % LADO) as f64;
                y += c * (i / LADO) as f64;
            }
            (s, [x / s, y / s])
        };
        let meio = [LADO as f64 / 2.0; 2];
        let modelos: Vec<(&str, f64, P, f64)> = codigos
            .iter()
            .flat_map(|&c| (0..voltas(c)).map(move |i| (c, i as f64 * if c == "521.1" { 15f64 } else { 360.0 / voltas(c) as f64 }.to_radians())))
            .map(|(c, g)| {
                let (s, p) = centro(&desenhar(c, meio, g));
                (c, s, sub(p, meio), g)
            })
            .filter(|x| x.1 > 0.0)
            .collect();
        let mut novos = vec![];
        let todas = manchas(m, true).0;
        for k in &todas {
            let (n, h) = (k.largura(), k.altura());
            if n > 60 || h > 60 {
                continue;
            }
            // Recorte da mancha, com ela mais ou menos ao meio.
            let (x0, y0) = (k.x0 as i64 - (LADO - n) as i64 / 2, k.y0 as i64 - (LADO - h) as i64 / 2);
            let mut g = Grelha::nova(LADO, LADO, 0f64);
            // Um anel pode ter um ponto ao centro, que é outra mancha.
            let dentro: Vec<_> = todas.iter().filter(|o| o.x0 > k.x0 && o.x1 < k.x1 && o.y0 > k.y0 && o.y1 < k.y1).collect();
            let pixeis = || k.pixeis.iter().chain(dentro.iter().flat_map(|o| &o.pixeis));
            for &p in pixeis() {
                for (a, b) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (x, y) = ((p as usize % m.w) as i64 + a, (p as usize / m.w) as i64 + b);
                    g.por((x - x0) as usize, (y - y0) as usize, tinta.ou(x, y, 0.0) as f64);
                }
            }
            let (s, c) = centro(&g);
            let melhor = modelos
                .iter()
                .filter(|x| (s / x.1 - 1.0).abs() < 0.2)
                .map(|x| {
                    let p = sub(c, x.2);
                    let e: f64 = desenhar(x.0, p, x.3).v.iter().zip(&g.v).map(|(a, b)| (a - b).abs()).sum::<f64>() / s;
                    (e, x.0, p, x.3)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((e, mut codigo, p, giro)) = melhor {
                // Em tamanhos pequenos, um disco mal se distingue de um quadrado: decide a orla.
                if codigo == "521.1" {
                    let em = [p[0] + x0 as f64, p[1] + y0 as f64];
                    if let Some(d) = discos::ajustar_disco(tinta, em, (0.17 * self.u, 0.36 * self.u)).filter(|d| d.visto > 0.7) {
                        codigo = if d.r > 0.25 * self.u { "205" } else { "204" };
                    }
                }
                if e < 0.3 {
                    novos.push(Objeto::ponto(codigo, [p[0] + x0 as f64, p[1] + y0 as f64], giro));
                    pixeis().for_each(|&p| m.v[p as usize] = false);
                }
            }
        }
        self.objetos.extend(novos);
    }

    /// Muros de terra arruinados (106): traços soltos, cada um com um ponto ao meio.
    fn muros_de_terra(&mut self, m: &mut Mascara, tinta: &Grelha<f32>, tapa: &Mascara) {
        let u = self.u;
        let (meio, falha) = (0.8 * u, 0.38 * u);
        // Do ponto para fora, ao longo de um braço, até a tinta acabar.
        let braco = |c: P, mut d: P| -> (Vec<P>, bool) {
            let mut l = vec![];
            for k in 7..(1.7 * meio) as usize {
                let p = som(l.last().copied().unwrap_or(som(c, vezes(d, k as f64 - 1.0))), d);
                let n = [-d[1], d[0]];
                let (mut soma, mut desvio) = (0.0, 0.0);
                for j in -6..=6 {
                    let t = j as f64 * 0.5;
                    let q = som(p, vezes(n, t));
                    let v = interpolar(tinta, q[0], q[1]);
                    soma += v;
                    desvio += v * t;
                }
                if interpolar(tinta, p[0], p[1]) < 0.5 {
                    return (l, tapa.ou(p[0].round() as i64, p[1].round() as i64, false));
                }
                let q = som(p, vezes(n, desvio / soma.max(1e-9)));
                d = unit(sub(q, c));
                l.push(q);
            }
            (l, false)
        };
        let mut tracos: Vec<Vec<P>> = vec![];
        for k in manchas(&abertura(m, 0.15 * u), true).0 {
            let (c, a, b, _, _) = elipse_da(&k, tinta.w);
            if a > 0.3 * u || b < 0.17 * u {
                continue;
            }
            // Dois braços opostos, da largura do traço.
            let n = 72;
            let em = |i: usize| {
                let (s, c) = (i as f64 / n as f64 * std::f64::consts::TAU).sin_cos();
                [c, s]
            };
            let r = 0.225 * u + 3.0;
            let cheio: Vec<bool> = (0..n).map(|i| interpolar(tinta, c[0] + r * em(i)[0], c[1] + r * em(i)[1]) > 0.5).collect();
            let lados: Vec<P> = (0..n)
                .filter(|&i| cheio[i] && !cheio[(i + n - 1) % n])
                .filter_map(|i| {
                    let k = (0..n).take_while(|k| cheio[(i + k) % n]).count();
                    (k < 13).then(|| em((i + k / 2) % n))
                })
                .collect();
            if lados.len() != 2 || dot(lados[0], lados[1]) > -0.85 {
                continue;
            }
            let (mut e, tapado_e) = braco(c, lados[0]);
            let (mut f, tapado_f) = braco(c, lados[1]);
            let alcance = |l: &[P]| l.last().map_or(0.0, |&p| dist(p, c));
            // O ponto fica ao meio: um braço tapado tem o tamanho do outro.
            let (x, y) = (alcance(&e), alcance(&f));
            let inteiro = match (tapado_e, tapado_f) {
                (true, true) => meio,
                (true, false) => y,
                (false, true) => x,
                _ => 0.0,
            };
            for (l, tapado, d, tem) in [(&mut e, tapado_e, lados[0], x), (&mut f, tapado_f, lados[1], y)] {
                if tapado && inteiro > tem {
                    let d = l.last().map_or(d, |&p| unit(sub(p, c)));
                    l.push(som(c, vezes(d, inteiro)));
                }
            }
            let (x, y) = (alcance(&e), alcance(&f));
            if (x - y).abs() > 11.0 || x.min(y) < 0.7 * meio || x.max(y) > 1.6 * meio {
                continue;
            }
            e.reverse();
            e.push(c);
            e.extend(f);
            tracos.push(e);
        }
        for t in &tracos {
            let c = t[t.len() / 2];
            for p in t {
                let r: i64 = if dist(*p, c) < 1.0 { 7 } else { 3 };
                for y in p[1].round() as i64 - r..=p[1].round() as i64 + r {
                    for x in p[0].round() as i64 - r..=p[0].round() as i64 + r {
                        if x >= 0 && y >= 0 && x < m.w as i64 && y < m.h as i64 && dist([x as f64, y as f64], *p) <= r as f64 {
                            m.por(x as usize, y as usize, false);
                        }
                    }
                }
            }
        }
        // Os traços seguidos são da mesma linha.
        while let Some((i, j, vi, vj)) = (0..tracos.len())
            .flat_map(|i| (0..tracos.len()).flat_map(move |j| [(false, false), (false, true), (true, false), (true, true)].map(move |v| (i, j, v.0, v.1))))
            .find(|&(i, j, vi, vj)| {
                if i == j {
                    return false;
                }
                let (a, b) = (&tracos[i], &tracos[j]);
                // O fim de um e o início do outro, com cada um no sentido pedido.
                let fim = |l: &[P], v: bool| if v { (l[0], l[8]) } else { (l[l.len() - 1], l[l.len() - 9]) };
                let ((p, p1), (q, q1)) = (fim(a, vi), fim(b, !vj));
                let d = dist(p, q);
                d < 2.2 * falha && d > 0.3 * falha && dot(unit(sub(p, p1)), unit(sub(q, p))) > 0.9 && dot(unit(sub(q1, q)), unit(sub(q, p))) > 0.9
            })
        {
            let mut a = tracos[i].clone();
            let mut b = tracos[j].clone();
            if vi {
                a.reverse();
            }
            if vj {
                b.reverse();
            }
            a.extend(b);
            tracos.remove(i.max(j));
            tracos[i.min(j)] = a;
        }
        for t in tracos {
            self.objetos.push(Objeto::linha("106", ajustar(&reamostrar(&t, 1.0), false, &Ajuste { tolerancia: 1.0, quina: 60.0, ..EIXO })));
        }
    }

    /// Colinas pequenas: discos e elipses castanhos cheios.
    fn colinas(&mut self, m: &mut Mascara, tinta: &Grelha<f32>) {
        let u = self.u;
        for k in manchas(&abertura(m, 0.15 * u), true).0 {
            let (c, a, b, g, _) = elipse_da(&k, tinta.w);
            let perto = |x: f64, y: f64| (x / y - 1.0).abs() < 0.2;
            let redonda = perto(a, 0.25 * u) && perto(b, 0.25 * u);
            let alongada = perto(a, 0.4 * u) && perto(b, 0.2 * u);
            if !(redonda || alongada) {
                continue;
            }
            // Uma colina não toca nas curvas. Se algo sai da mancha, é uma curva de nível muito apertada.
            if coroa(&ligada(m, &k, a + 5.0, c), c, a + 1.5, a + 3.0) > 0.05 {
                continue;
            }
            if redonda {
                self.objetos.push(Objeto::ponto("109", c, 0.0));
            } else {
                self.objetos.push(Objeto::ponto("110", c, g + std::f64::consts::FRAC_PI_2));
            }
            let (s, co) = g.sin_cos();
            for y in (c[1] - a - 2.0) as usize..=(c[1] + a + 2.0) as usize {
                for x in (c[0] - a - 2.0) as usize..=(c[0] + a + 2.0) as usize {
                    let q = sub([x as f64, y as f64], c);
                    let (p, r) = (q[0] * co + q[1] * s, -q[0] * s + q[1] * co);
                    if (p / (a + 1.2)).powi(2) + (r / (b + 1.2)).powi(2) <= 1.0 && x < m.w && y < m.h {
                        m.por(x, y, false);
                    }
                }
            }
        }
    }

    fn continua(&mut self, codigo: &str, l: &Linha) {
        self.objetos.push(Objeto::linha(codigo, ajustar(&l.l, l.fechada, &EIXO)));
        if l.fechada {
            self.fechar_ultima();
        }
    }

    /// Que parte de uma linha tem, só de um dos lados e a esta distância, uma certa tinta.
    fn ao_lado_de(&self, l: &[P], tinta: Tinta, longe: f64) -> f64 {
        let mut n = 0;
        for i in 0..l.len() {
            let d = unit(sub(l[(i + 3).min(l.len() - 1)], l[i.saturating_sub(3)]));
            let ha = |s: f64| {
                let p = som(l[i], vezes([-d[1], d[0]], s * longe));
                self.t.classe.ou(p[0].round() as i64, p[1].round() as i64, Branco as u8) == tinta as u8
            };
            n += (ha(1.0) != ha(-1.0)) as usize;
        }
        n as f64 / l.len().max(1) as f64
    }

    fn preto(&mut self) {
        let u = self.u;
        let mut tinta = self.t.cobertura(&[Preto]);
        // O verde-escuro dos limites já está desenhado.
        tinta.v.iter_mut().zip(&self.escuros.v).filter(|(_, &e)| e).for_each(|(t, _)| *t = 0.0);
        abrir_intervalos(&mut tinta, &self.limpa);
        let por_cima = self.vazia();
        let minimo = 0.3 * tinta.h as f64;
        self.linhas_de_norte(&mut tinta, &por_cima, "601.1", minimo);
        let mut m = sem_pequenas(&separar_vizinhas(&tinta, MEIA_LINHA * u), 6, true);
        let tudo = m.clone();
        if !self.limites_a_verde {
            let filas = self.tirar_pontos(&mut m, &tinta, 0.11 * u, 0.45 * u, &tudo);
            self.objetos.extend(filas.into_iter().map(|a| Objeto::linha("416", a)));
        }
        self.pontuais(&mut m, &tinta, Preto, &["525", "524", "526", "527", "530", "531", "204", "205", "210.1", "521.1", "207", "207.1", "208.1", "208.2", "203.1", "203.2"]);
        self.pontinhos(&mut m, &tinta, &tudo);
        // Pedras e pontos dos muros que tocam noutras coisas.
        let mut tinta = tinta;
        let bolas = discos::discos(&m, &tinta, (0.17 * u, 0.34 * u));
        for d in &bolas {
            discos::tirar_disco(&mut m, &mut tinta, d, 0.2 * u);
        }
        m = sem_pequenas(&m, 6, true);
        // Edifícios pequenos: retângulos soltos, mais largos do que um caminho.
        for k in manchas(&m, true).0 {
            let (_, a, b, _, cheio) = elipse(&k, &tinta);
            // Um retângulo tem semieixos de momentos iguais a 1,155 vezes os meios lados.
            let (a, b) = (a / 1.1547, b / 1.1547);
            if b > 0.19 * u && a < 4.0 * b && cheio > 0.88 && cheio < 0.99 {
                let mut c = Grelha::nova(tinta.w, tinta.h, 0f32);
                for y in k.y0.saturating_sub(1)..=(k.y1 + 1).min(m.h - 1) {
                    for x in k.x0.saturating_sub(1)..=(k.x1 + 1).min(m.w - 1) {
                        c.por(x, y, tinta.em(x, y));
                        m.por(x, y, false);
                    }
                }
                self.objetos.extend(areas::objetos("521", vetorizar(&c, 30.0, &Ajuste { tolerancia: 0.5, quina: 38.0, braco: 5.0 })));
            }
        }
        // Edifícios: manchas largas que não são o alargamento de uma linha.
        let (ks, g) = manchas(&abertura(&m, 0.215 * u), true);
        for (i, k) in ks.iter().enumerate() {
            let (mut n, mut pretos) = (0, 0);
            let (a, b) = (k.x0 as i64 - 4, k.y0 as i64 - 4);
            let perto = |x: i64, y: i64, r: i64| (-r..=r).any(|b| (-r..=r).any(|a| a * a + b * b <= r * r && g.ou(x + a, y + b, 0) == i as u32 + 1));
            for y in b..=k.y1 as i64 + 4 {
                for x in a..=k.x1 as i64 + 4 {
                    if !perto(x, y, 2) && perto(x, y, 3) {
                        n += 1;
                        pretos += m.ou(x, y, false) as i32;
                    }
                }
            }
            if pretos as f64 > 0.2 * n as f64 || k.area() < 110 {
                continue;
            }
            let mut c = Grelha::nova(tinta.w, tinta.h, 0f32);
            for y in k.y0.saturating_sub(2)..=(k.y1 + 2).min(m.h - 1) {
                for x in k.x0.saturating_sub(2)..=(k.x1 + 2).min(m.w - 1) {
                    if perto(x as i64, y as i64, 2) {
                        c.por(x, y, tinta.em(x, y));
                        m.por(x, y, false);
                    }
                }
            }
            self.objetos.extend(areas::objetos("521", vetorizar(&c, 30.0, &Ajuste { tolerancia: 0.5, ..CONTORNO })));
        }
        // Pontos grossos dos muros intransponíveis.
        let pontos: Vec<P> = ks
            .iter()
            .map(|k| elipse_da(k, tinta.w))
            .filter(|e| (e.1 / (0.3 * u) - 1.0).abs() < 0.35 && (e.2 / (0.3 * u) - 1.0).abs() < 0.3)
            .map(|e| e.0)
            .collect();
        let grandes: Vec<P> = pontos.iter().copied().chain(bolas.iter().filter(|d| d.r > 0.25 * u).map(|d| d.c)).collect();
        // Sem os pontos, o traço do muro segue com a largura que tem.
        for &c in &pontos {
            let r = 0.3 * u + 2.0;
            let n = 72;
            let em = |i: usize| (i as f64 / n as f64 * std::f64::consts::TAU).sin_cos();
            let preto: Vec<bool> = (0..n).map(|i| interpolar(&tinta, c[0] + r * em(i).1, c[1] + r * em(i).0) > 0.5).collect();
            let mut lados = vec![];
            for i in (0..n).filter(|&i| preto[i] && !preto[(i + n - 1) % n]) {
                let k = (0..n).take_while(|k| preto[(i + k) % n]).count();
                let (s, o) = ((i as f64 + (k as f64 - 1.0) / 2.0) / n as f64 * std::f64::consts::TAU).sin_cos();
                lados.push([c[0] + r * o, c[1] + r * s]);
            }
            for y in (c[1] - r) as usize..=((c[1] + r) as usize + 1).min(m.h - 1) {
                for x in (c[0] - r) as usize..=((c[0] + r) as usize + 1).min(m.w - 1) {
                    let p = [x as f64, y as f64];
                    if dist(p, c) <= r - 0.5 {
                        let d = lados.iter().map(|&q| ao_segmento(p, c, q)).fold(f64::MAX, f64::min);
                        let v = (0.125 * u + 0.5 - d).clamp(0.0, 1.0) as f32;
                        tinta.por(x, y, v);
                        m.por(x, y, v > 0.5);
                    }
                }
            }
        }
        // Parênteses das pontes sem caminho.
        for k in manchas(&m, true).0 {
            let (g, a) = (k.largura().max(k.altura()) as f64, k.area() as f64);
            if !(0.6 * u..1.6 * u).contains(&g) || !(0.1 * u * u..0.27 * u * u).contains(&a) {
                continue;
            }
            let (_, a, b, _, _) = elipse(&k, &tinta);
            if a > 3.5 * b {
                continue;
            }
if let Some(eixo) = ponte(&k, m.w, u) {
                self.objetos.push(Objeto::linha("512", eixo.map(no).to_vec()));
                for &p in &k.pixeis {
                    m.v[p as usize] = false;
                    tinta.v[p as usize] = 0.0;
                }
            }
        }
        let (v, mut farpas) = self.eixos(&m, &tinta, 0.32 * u, 0.74 * u);
        let v = atravessar(v, &tudo, 0.29 * u, 3.0 * u);
        let v = ligar(v, &Ligar { tapa: &tudo, tapado: 18.0, coberto: 0.95, falha: (2.5, 8.5), traco: 3.8 * u, largura: 1.0 });
        // Um dente cujo esqueleto saiu torto ficou nas linhas.
        let grossas: Vec<Vec<P>> = v.iter().filter(|l| l.largura > 0.2 * u && l.largura < 0.32 * u).map(|l| l.l.clone()).collect();
        let (dentes, v): (Vec<Linha>, Vec<Linha>) = v.into_iter().partition(|l| {
            let (a, b) = (l.l[0], l.l[l.l.len() - 1]);
            let preso = |p: P| grossas.iter().any(|g| a_linha(p, g) < 5.0);
            l.tracos.len() == 1 && l.largura < 0.2 * u && l.comprimento() < 0.75 * u && preso(a) != preso(b)
        });
        farpas.extend(dentes.iter().map(|l| {
            let (a, b) = (l.l[0], l.l[l.l.len() - 1]);
            let (a, b) = if grossas.iter().any(|g| a_linha(a, g) < 5.0) { (a, b) } else { (b, a) };
            Farpa { base: a, direcao: unit(sub(b, a)), comprimento: dist(a, b), largura: l.largura }
        }));
        // O mesmo nos traços finos: um risco curto que sai do meio de outro é um dente de vedação.
        let finos: Vec<Vec<P>> = v.iter().filter(|l| l.largura < 0.2 * u && l.comprimento() > 0.75 * u).map(|l| l.l.clone()).collect();
        let mut v = v;
        v.retain(|l| {
            if l.tracos.len() > 1 || l.fechada || l.largura >= 0.2 * u || l.comprimento() > 0.75 * u {
                return true;
            }
            let (a, b) = (l.l[0], l.l[l.l.len() - 1]);
            let longe = |p: P| finos.iter().map(|g| (a_linha(p, g), dist(p, g[0]).min(dist(p, g[g.len() - 1])))).min_by(|x, y| x.0.total_cmp(&y.0)).unwrap_or((f64::MAX, 0.0));
            let ((da, pa), (db, pb)) = (longe(a), longe(b));
            let (base, ponta, d, da_ponta) = if da < db { (a, b, da, pa) } else { (b, a, db, pb) };
            let dente = d < 0.2 * u && da.max(db) > 0.2 * u && da_ponta > 0.15 * u;
            if dente {
                farpas.push(Farpa { base, direcao: unit(sub(ponta, base)), comprimento: dist(a, b) + d, largura: l.largura });
            }
            !dente
        });
        let mut marcadas: Vec<Marcada> = vec![];
        let mut finas: Vec<Linha> = vec![];
        // Bolas que são de um muro.
        let mut de_muro = vec![false; bolas.len()];
        for mut l in v {
            let w = l.largura / u;
            let n = l.tracos.len();
            let meu = |p: P, d: f64| a_linha(p, &l.l) < d;
            let dentes: Vec<Farpa> = farpas.iter().copied().filter(|f| meu(f.base, 5.0)).collect();
            // Muro: um ponto a cada dois milímetros, num traço fino.
            let minhas: Vec<usize> = (0..bolas.len()).filter(|&i| !de_muro[i] && meu(bolas[i].c, 0.07 * u + 1.0)).collect();
            if w < 0.2 && minhas.len() as f64 >= (0.6 * l.comprimento() / (2.0 * u)).max(2.0) && l.comprimento() > 2.5 * u {
                let meus: Vec<P> = minhas.iter().map(|&i| bolas[i].c).collect();
                minhas.iter().for_each(|&i| de_muro[i] = true);
                marcadas.push(Marcada::nova(if n > 1 { "514" } else { "513" }, &l, meus));
                continue;
            }
            if w > 0.2 && w < 0.32 && grandes.iter().filter(|&&p| meu(p, 4.0)).count() >= 4 {
                let meus: Vec<P> = grandes.iter().copied().filter(|&p| meu(p, 4.0)).collect();
                minhas.iter().for_each(|&i| de_muro[i] = true);
                marcadas.push(Marcada::nova("515", &l, meus));
                continue;
            }
            // Num bocado curto só cabe um par de dentes.
            let curta = l.comprimento() < 3.0 * u && dentes.iter().any(|f| f.comprimento > 0.3 * u);
            if w > 0.2 && w < 0.32 && (dentes.len() >= 3 || curta) {
                // Os dentes ficam à direita do sentido da linha.
                let lado: f64 = dentes
                    .iter()
                    .map(|f| {
                        let i = (0..l.l.len() - 1).min_by(|&i, &j| dist(l.l[i], f.base).total_cmp(&dist(l.l[j], f.base))).unwrap();
                        cruz(sub(l.l[(i + 3).min(l.l.len() - 1)], l.l[i.saturating_sub(3)]), f.direcao).signum()
                    })
                    .sum();
                if lado < 0.0 {
                    l.l.reverse();
                }
                farpas.retain(|f| !dentes.iter().any(|d| d.base == f.base));
                let eixo: Vec<P> = poligonal(&l.l, 2.5).iter().map(|v| v.p).collect();
                let meus: Vec<P> = dentes.iter().map(|d| base_do_dente(d, &eixo, 0.272 * u)).collect();
                marcadas.push(Marcada::nova("518", &l, meus));
                continue;
            }
            // Linha elétrica (510): um traço fino, atravessado por outro em cada poste.
            if w < 0.2 {
                let postes: Vec<P> = dentes.iter().enumerate().filter_map(|(i, f)| {
                    let par = dentes[i + 1..].iter().find(|g| dist(f.base, g.base) < 4.0 && dot(f.direcao, g.direcao) < -0.9)?;
                    (f.comprimento.min(par.comprimento) > 0.22 * u).then_some(vezes(som(f.base, par.base), 0.5))
                }).collect();
                if postes.len() >= 2 && 2 * postes.len() + 1 >= dentes.len() {
                    farpas.retain(|f| !dentes.iter().any(|d| d.base == f.base));
                    let mut a = ajustar(&l.l, l.fechada, &EIXO);
                    if l.fechada {
                        a.push(no(a[0].p));
                    }
                    self.objetos.push(Objeto::linha("510", com_postes(a, &postes)));
                    continue;
                }
            }
            // Vedação simples (516): um traço fino com um dente inclinado a cada dois milímetros, todos do mesmo lado.
            if w < 0.2 && self.ao_lado_de(&l.l, Castanho50, 0.5 * l.largura + 2.5) < 0.6 {
                let inclinados: Vec<(Farpa, f64)> = dentes.iter().filter_map(|f| {
                    let i = (0..l.l.len() - 1).min_by(|&i, &j| dist(l.l[i], f.base).total_cmp(&dist(l.l[j], f.base)))?;
                    let d = unit(sub(l.l[(i + 6).min(l.l.len() - 1)], l.l[i.saturating_sub(6)]));
                    let lado = cruz(d, f.direcao);
                    ((0.24 * u..0.75 * u).contains(&f.comprimento) && lado.abs() > 0.6).then_some((*f, lado.signum()))
                }).collect();
                let lado = inclinados.iter().map(|f| f.1).sum::<f64>();
                let certos = inclinados.iter().filter(|f| f.1 == lado.signum()).count();
                if certos as f64 >= (0.5 * l.comprimento() / (2.0 * u)).max(1.0) && certos as f64 >= 0.7 * inclinados.len() as f64 {
                    if lado < 0.0 {
                        l.l.reverse();
                    }
                    farpas.retain(|f| !inclinados.iter().any(|d| d.0.base == f.base));
                    let eixo: Vec<P> = poligonal(&l.l, 2.5).iter().map(|v| v.p).collect();
                    let meus: Vec<P> = inclinados.iter().filter(|d| d.1 == lado.signum()).map(|d| base_do_dente(&d.0, &eixo, 0.25 * u)).collect();
                    marcadas.push(Marcada::nova("516", &l, meus));
                    continue;
                }
            }
            // Uma vedação não é tão curta: é um ramal entre dois caminhos.
            if n == 1 && w > 0.215 && w < 0.3 && l.comprimento() < 4.5 * u {
                self.continua("505", &l);
                continue;
            }
            if n == 1 && l.comprimento() > if w > 0.3 { 4.5 * u } else if w > 0.21 { 3.0 * u } else { 1.7 * u } || w < 0.16 && n < 3 {
                if w <= 0.16 && !l.fechada && self.ao_lado_de(&l.l, Castanho50, 0.5 * l.largura + 2.5) < 0.3 {
                    finas.push(l);
                    continue;
                }
                self.continua(if w > 0.3 { "503" } else if w > 0.215 { "516" } else if w > 0.16 { "520.1" } else { "501.2" }, &l);
                continue;
            }
            // A berma de uma estrada, interrompida pelo que passa por cima dela, não é um caminho.
            if w < 0.2 && self.ao_lado_de(&l.l, Castanho50, 0.5 * l.largura + 2.5) > 0.6 {
                self.continua("501.2", &l);
                continue;
            }
            // O caminho cujos traços melhor batem certo com os da imagem.
            let (c, t, f, _) = [("504", 0.335, 3.0, 0.25), ("505", 0.25, 2.0, 0.25), ("506", 0.18, 1.0, 0.25), ("507", 0.18, 1.0, 0.8), ("508", 0.14, 2.0, 0.25)]
                .into_iter()
                .map(|(c, largura, t, f)| (c, t, f, custo_tracejado(&l.tracos, t * u, f * u, 1.2) + 40.0 * f64::abs(w - largura)))
                .min_by(|a, b| a.3.total_cmp(&b.3))
                .unwrap();
            // Uma linha contínua com poucas falhas, onde outra coisa passa por cima ou o desenho a interrompe.
            if (n - 1) as f64 * (t + f) * u < 0.35 * l.comprimento() && w < 0.16 {
                self.continua("501.2", &l);
                continue;
            }
            self.tracejada(c, &l, t * u, f * u, 1.2);
        }
        for (d, _) in bolas.iter().zip(&de_muro).filter(|(_, &muro)| !muro) {
            self.objetos.push(Objeto::ponto(if d.r > 0.25 * u { "205" } else { "204" }, d.c, 0.0));
        }
        // Um lado inteiro da vedação que parte de um canto parece um dente comprido.
        farpas.retain(|f| {
            let lado = f.comprimento >= 0.75 * u && f.largura < 0.2 * u;
            if lado {
                finas.push(Linha::inteira(reamostrar(&[f.base, som(f.base, vezes(f.direcao, f.comprimento))], 1.0), f.largura, false));
            }
            !lado
        });
        // Um traço fino que continua uma vedação é dela, mesmo sem dentes à vista.
        loop {
            let pontas: Vec<P> = marcadas.iter().filter(|m| m.codigo == "516" && !m.fechada).flat_map(|m| [m.l[0].p, m.l[m.l.len() - 1].p]).collect();
            let achado = finas.iter().position(|l| pontas.iter().any(|&p| dist(p, l.l[0]).min(dist(p, l.l[l.l.len() - 1])) < 0.35 * u));
            let Some(i) = achado else { break };
            marcadas.push(Marcada::nova("516", &finas.swap_remove(i), vec![]));
        }
        finas.iter().for_each(|l| self.continua("501.2", l));
        for l in juntar_marcadas(marcadas) {
            self.com_marcas(l.codigo, l.l, l.fechada, &l.marcas);
        }
        // Traços curtos que saem de um contorno, como o de uma cabina.
        for f in farpas.iter().filter(|f| f.comprimento > 0.3 * u) {
            let codigo = if f.largura > 5.0 { "505" } else { "520.1" };
            self.objetos.push(Objeto::linha(codigo, vec![no(f.base), no(som(f.base, vezes(f.direcao, f.comprimento)))]));
        }
    }

    /// Linha com marcas repartidas pelo símbolo: divide-se nos cantos onde elas melhor calham nas da
    /// imagem, com o menor número de objetos.
    fn com_marcas(&mut self, codigo: &str, l: Anel, fechada: bool, marcas: &[P]) {
        let mut base = l;
        let n = base.len();
        let volta = fechada || n > 3 && dist(base[0].p, base[n - 1].p) < 3.0;
        if volta && dist(base[0].p, base[n - 1].p) < 3.0 {
            base.pop();
        }
        let d = Desenho::novo(self.modelo, &self.t.paleta);
        // Entre duas marcas seguidas a linha pode mudar de objeto, mesmo a direito: a orla do mapa corta-as.
        let q: Vec<P> = base.iter().map(|v| v.p).collect();
        let sitios = d.marcas(codigo, &base);
        let longe = |p: P, v: &[P]| v.iter().map(|&q| dist(p, q)).fold(f64::MAX, f64::min);
        let erradas = marcas.iter().filter(|&&p| longe(p, &sitios) > 0.12 * self.u).count();
        // Numa vedação basta um ponto de traço, que recomeça a contagem dos dentes: a linha continua inteira.
        let vedacao = matches!(codigo, "516" | "518");
        if !volta && (matches!(codigo, "513" | "515") && erradas > 0 || vedacao && erradas > 2) {
            let mut s: Vec<f64> = marcas.iter().map(|&p| onde_na_linha(&q, p)).collect();
            s.sort_by(f64::total_cmp);
            let total = comprimento(&q);
            for x in s.windows(2).filter(|x| x[1] - x[0] > 0.8 * self.u).map(|x| (x[0] + x[1]) / 2.0).filter(|&x| x > self.u && x < total - self.u) {
                let mut ate = 0.0;
                for i in 1..base.len() {
                    let passo = dist(base[i - 1].p, base[i].p);
                    if ate + passo > x {
                        if x - ate > 3.0 && ate + passo - x > 3.0 {
                            let mut novo = no(ponto_em(&q, x));
                            if vedacao {
                                novo.m |= TRACO;
                            }
                            base.insert(i, novo);
                        }
                        break;
                    }
                    ate += passo;
                }
            }
        }
        // Marcas da imagem mais perto de cada lado.
        let nota = |a: &[No]| {
            let q: Vec<P> = a.iter().map(|v| v.p).collect();
            let minhas: Vec<P> = marcas.iter().copied().filter(|&p| a_linha(p, &q) < 5.0).collect();
            let sitios = d.marcas(codigo, a);
            let longe = |p: P, v: &[P]| v.iter().map(|&q| dist(p, q)).fold(12.0, f64::min);
            minhas.iter().map(|&p| longe(p, &sitios)).sum::<f64>() + sitios.iter().map(|&p| longe(p, &minhas)).sum::<f64>()
                // Um dente a mais ou a menos vê-se mais do que um desviado.
                + 8.0 * minhas.len().abs_diff(sitios.len()) as f64
        };
        const OBJETO: f64 = 6.0;
        let melhor_troco = |a: &[No]| {
            let mut com = a.to_vec();
            // Nas pontas a contagem já começa.
            com[0].m &= !TRACO;
            com[a.len() - 1].m &= !TRACO;
            marcar_cantos(&mut com);
            // Cada canto marcado recomeça a contagem: marcam-se só os que põem os dentes no sítio.
            let cantos: Vec<usize> = (0..com.len()).filter(|&i| com[i].m & TRACO != 0).collect();
            let todos = (1usize << cantos.len().min(6)) - 1;
            let escolhas = (0..=todos).rev().filter(|&e| cantos.len() <= 6 || e == 0 || e == todos);
            escolhas.map(|e| {
                let mut b = com.clone();
                if e != todos {
                    cantos.iter().enumerate().filter(|(k, _)| *k >= 6 || e >> k & 1 == 0).for_each(|(_, &i)| b[i].m &= !TRACO);
                }
                (nota(&b), b)
            }).min_by(|x, y| x.0.total_cmp(&y.0)).unwrap()
        };
        let mut melhor: Option<(f64, Vec<Anel>)> = None;
        for k in 0..if volta { base.len() } else { 1 } {
            let mut a = base.clone();
            if volta {
                a.rotate_left(k);
                a.push(a[0].clone());
            }
            let n = a.len();
            let mut conta: Vec<(f64, usize, Anel)> = vec![(0.0, 0, vec![])];
            for j in 1..n {
                let m = (0..j)
                    .map(|i| {
                        let (c, t) = melhor_troco(&a[i..=j]);
                        (conta[i].0 + c + OBJETO, i, t)
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .unwrap();
                conta.push(m);
            }
            let total = conta[n - 1].0;
            if melhor.as_ref().is_some_and(|m| m.0 <= total) {
                continue;
            }
            let mut v = vec![];
            let mut j = n - 1;
            while j > 0 {
                v.push(conta[j].2.clone());
                j = conta[j].1;
            }
            melhor = Some((total, v));
        }
        if let Some(m) = &melhor {
            if std::env::var("VER").is_ok() {
                let q: Vec<P> = base.iter().map(|v| v.p).collect();
                let onde = |v: &[P]| { let mut t: Vec<i32> = v.iter().map(|&c| { let r = reamostrar(&q, 1.0); (0..r.len()).min_by(|&i, &j| dist(r[i], c).total_cmp(&dist(r[j], c))).unwrap() as i32 }).collect(); t.sort(); t };
                let s: Vec<P> = m.1.iter().flat_map(|a| d.marcas(codigo, a)).collect();
                eprintln!("{:?} compr {:.0} passo {:.1}: {:?} posto {:?}", q[0], comprimento(&q), 2.0 * self.u, onde(marcas), onde(&s));
            }
            eprintln!("  {codigo}: {} marcas, {:.1} de desvio em {} objetos", marcas.len(), m.0 - OBJETO * m.1.len() as f64, m.1.len());
        }
        for a in melhor.into_iter().flat_map(|m| m.1) {
            self.objetos.push(Objeto::linha(codigo, a));
        }
    }

    /// Uma linha fechada repete no fim o primeiro vértice.
    fn fechar_ultima(&mut self) {
        if let Some(Objeto { forma: Forma::Linha(a), .. }) = self.objetos.last_mut() {
            let p = a[0].p;
            a.push(no(p));
        }
    }

    fn tracejada(&mut self, codigo: &str, l: &Linha, traco: f64, falha: f64, tolerancia: f64) {
        let mut p = l.l.clone();
        if l.fechada {
            p.push(p[0]);
            p.extend(l.l.iter().skip(1).copied());
        }
        // Onde o ritmo dos traços muda, um ponto de traço no meio de um deles acerta-o, e a linha continua inteira.
        let mut inteiras: Vec<(f64, f64, Vec<f64>)> = vec![];
        for (a, b) in dividir(&l.tracos, traco, falha, tolerancia) {
            let Some(antes) = inteiras.last_mut().filter(|u| a - u.1 < 1.8 * falha) else {
                inteiras.push((a, b, vec![]));
                continue;
            };
            // Entre dois pontos mais afastados do que isto já caberia uma falha.
            let Some(&(s, e)) = l.tracos.iter().find(|t| t.0 < a + 0.5 && t.1 > a + 0.5 && t.1 - t.0 < 1.45 * traco) else {
                inteiras.push((a, b, vec![]));
                continue;
            };
            let novos = if e - s > 1.2 * traco { vec![s + traco / 2.0, e - traco / 2.0] } else { vec![(s + e) / 2.0] };
            // Só se junta se as falhas, repartidas por igual de ponto a ponto, continuarem no sítio.
            let de = antes.2.last().map_or((antes.0, false), |&p| (p, true));
            let certo = desvio_das_falhas(&l.tracos, de, (novos[0], true), traco, falha) < 1.7 * tolerancia
                && desvio_das_falhas(&l.tracos, (novos[novos.len() - 1], true), (b, false), traco, falha) < 1.7 * tolerancia;
            if certo {
                antes.2.extend(novos);
                antes.1 = b;
            } else {
                inteiras.push((a, b, vec![]));
            }
        }
        for (a, b, pontos) in inteiras {
            let q = reamostrar(&troco_de(&p, a, b), 1.0);
            let mut anel: Vec<Vertice> = ajustar(&q, false, &EIXO).iter().map(|n| Vertice::em(n.p, n.m)).collect();
            let r = achatar_comum(&anel).windows(2).map(|w| dist(w[0], w[1])).sum::<f64>() / (b - a);
            let mut ultimo = 0.0;
            for d in pontos {
                if d - a > ultimo + 2.0 && b - d > 2.0 {
                    anel = com_ponto_de_traco(&anel, (d - a) * r);
                    ultimo = d - a;
                }
            }
            self.objetos.push(Objeto::linha(codigo, anel.iter().map(|v| No { p: v.p(), m: v.marca }).collect()));
        }
    }

    /// Retira da máscara as filas de pontos redondos iguais e devolve-as como linhas.
    fn tirar_pontos(&self, m: &mut Mascara, tinta: &Grelha<f32>, r: f64, passo: f64, tapa: &Mascara) -> Vec<Anel> {
        let ks: Vec<(P, Mancha)> = manchas(m, true)
            .0
            .into_iter()
            .filter(|k| k.largura().max(k.altura()) as f64 <= 2.0 * r + 3.0)
            .filter_map(|k| {
                let (c, a, b, _, _) = elipse(&k, tinta);
                (a < 1.3 * r + 0.4 && b > 0.72 * r - 0.2 && a < 1.45 * b).then_some((c, k))
            })
            .collect();
        let pontos: Vec<P> = ks.iter().map(|k| k.0).collect();
        let mut s = vec![];
        for fila in pontilhados(&pontos, passo, tapa) {
            if fila.len() < 2 {
                continue;
            }
            for p in &fila {
                if let Some(k) = ks.iter().find(|k| k.0 == *p) {
                    k.1.pixeis.iter().for_each(|&i| m.v[i as usize] = false);
                }
            }
            s.extend(partir_fila(&fila, passo).iter().map(|f| ajustar(&reamostrar(&por_pontos(f), 1.0), false, &EIXO)));
        }
        s
    }

    /// Um ponto pequeno castanho longe de outros: é o mesmo ponto do 108, e não uma curva de nível minúscula.
    fn pontos_soltos(&mut self, m: &mut Mascara, tinta: &Grelha<f32>, r: f64, tapa: &Mascara) {
        // Junto do preto, o que parece castanho costuma ser a mistura dele com o amarelo.
        let perto = dilatar(tapa, 2.0);
        for k in manchas(m, true).0 {
            if k.largura().max(k.altura()) as f64 > 2.0 * r + 3.0 || k.pixeis.iter().any(|&i| perto.v[i as usize]) {
                continue;
            }
            let (c, a, b, _, _) = elipse(&k, tinta);
            if a < 1.3 * r + 0.4 && b > 0.72 * r - 0.2 && a < 1.45 * b {
                k.pixeis.iter().for_each(|&i| m.v[i as usize] = false);
                let d = 0.25 * r;
                self.objetos.push(Objeto::linha("108", vec![no([c[0] - d, c[1]]), no([c[0] + d, c[1]])]));
            }
        }
    }

    /// Pontos do terreno pedregoso (210.1) que caem entre píxeis: a tinta reparte-se e a mancha fica pequena de mais, ou
    /// torta de mais, para se parecer com o símbolo.
    fn pontinhos(&mut self, m: &mut Mascara, tinta: &Grelha<f32>, tudo: &Mascara) {
        let (inteiro, lado) = (std::f64::consts::PI * (0.1 * self.u).powi(2), 0.3 * self.u + 2.0);
        for k in manchas(&tinta.mapa(|c| c > 0.25), true).0 {
            // O que já saiu da máscara é outro símbolo.
            let usado = k.pixeis.iter().any(|&p| tudo.v[p as usize] && !m.v[p as usize]);
            if usado || k.largura().max(k.altura()) as f64 > lado {
                continue;
            }
            let quanta = k.pixeis.iter().map(|&p| f64::from(tinta.v[p as usize])).sum::<f64>() / inteiro;
            let (c, a, b, _, _) = elipse(&k, tinta);
            if (0.5..1.4).contains(&quanta) && a < 1.7 * b {
                k.pixeis.iter().for_each(|&p| m.v[p as usize] = false);
                self.objetos.push(Objeto::ponto("210.1", c, 0.0));
            }
        }
    }

    /// Centros dos anéis verdes de centro branco: grandes (417) e pequenos (418).
    fn arvores(&self, verde: &Mascara) -> Vec<(P, bool)> {
        let branco = self.t.cobertura(&[Branco]);
        let com_o_de_cima = verde.ou_tambem(&self.t.mascara(&[Castanho, Preto]));
        let mut s = vec![];
        for k in manchas(&branco.mapa(|c| c > 0.4), false).0 {
            let c = k.centro(verde.w);
            for (r, fora, grande) in [(0.27 * self.u, 0.45 * self.u, true), (0.082 * self.u, 0.3 * self.u, false)] {
                let area = std::f64::consts::PI * r * r;
                let n = k.area() as f64;
                if (n - area).abs() < 0.45 * area + 3.0
                    && k.largura().abs_diff(k.altura()) <= 2
                    // Uma curva ou um limite por cima tapa parte do anel, mas não a maior parte.
                    && coroa(verde, c, r + 1.0, fora - 1.0) > if grande { 0.85 } else { 0.55 }
                    && coroa(&com_o_de_cima, c, r + 1.0, fora - 1.0) > 0.85
                    && coroa(verde, c, fora + 0.8, fora + 2.0) < 0.75
                {
                    s.push((c, grande));
                    break;
                }
            }
        }
        // Por cima de um amarelo ou do pavimento o verde escurece, e com uma curva e um limite em cima o anel não fecha nem o
        // centro se separa do fundo: aí procura-se o próprio anel, na cor da imagem.
        let verdes = self.limpa.mapa(|c| { let [r, g, b] = c.map(i32::from); g - r > 25 && g - b > 35 && g < 190 });
        let anel = verdes.ou_tambem(&com_o_de_cima).ou_tambem(&self.limpa.mapa(|c| c.iter().all(|&v| v < 110)));
        let (r, fora) = (0.082 * self.u, 0.3 * self.u);
        let mut achados: Vec<(f64, P)> = vec![];
        for k in manchas(&verdes, true).0 {
            if k.largura().max(k.altura()) as f64 > 0.75 * self.u || (k.largura().min(k.altura()) as f64) < 0.35 * self.u {
                continue;
            }
            for y in k.y0..=k.y1 {
                for x in k.x0..=k.x1 {
                    let c = [x as f64, y as f64];
                    let (v, a) = (coroa(&verdes, c, r + 1.0, fora - 1.0), coroa(&anel, c, r + 1.0, fora - 1.0));
                    if v > 0.45 && a > 0.85 && coroa(&verdes, c, 0.0, 1.0) < 0.3 && coroa(&verdes, c, fora + 1.0, fora + 2.5) < 0.15 {
                        achados.push((v + a, c));
                    }
                }
            }
        }
        achados.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, c) in achados {
            if s.iter().all(|a| dist(a.0, c) > 0.5 * self.u) {
                s.push((c, false));
            }
        }
        s
    }

    fn areas_lisas(&mut self, tapado: &Mascara) {
        let u = self.u;
        let base = |t: &Tintas, x: &[Tinta]| t.mascara(x);
        let mut tapado = tapado.clone();
        // Pontos brancos ou verdes sobre os dois amarelos.
        let mut malhas = vec![];
        for (fundo, cor, ponto, passo, raio) in [
            (Amarelo, "402", Branco, 0.7, 0.2),
            (Amarelo, "402.1", Verde60, 0.7, 0.2),
            (Amarelo50, "404", Branco, 0.8, 0.25),
            (Amarelo50, "404.1", Verde60, 0.8, 0.25),
        ] {
            let p = tramas::pontos(&base(&self.t, &[ponto]), &base(&self.t, &[fundo]), &tapado, passo * u, raio * u, self.modelo.um);
            if let Some(mut p) = p {
                // Uma mancha do tamanho de um ponto não chega (o centro de uma árvore, por exemplo):
                // os pontos vêm aos grupos, e os verdes confundem-se mais.
                let vizinhos = if ponto == Verde60 { 2 } else { 1 };
                let sim: Vec<P> = p.nos.iter().filter(|n| n.1 == Ha::Sim).map(|n| n.0).collect();
                p.nos.retain(|n| n.1 != Ha::Sim || sim.iter().filter(|&&q| dist(q, n.0) < 1.6 * p.passo).count() > vizinhos);
                self.modelo.acertar_trama(cor, &[Lugar { linha: p.fase.0, passo: p.passo, ao_longo: (-p.fase.1).rem_euclid(p.passo), distancia: p.passo }]);
                self.malhas.push((cor, p.raio, p.nos.iter().map(|n| n.0).collect()));
                malhas.push((fundo, cor, p));
            }
        }
        let paleta = self.t.paleta;
        // Área da cor, com o que se imprime por cima dela.
        let por_cima = self.t.mascara(&[Preto, Castanho, Azul, Roxo]);
        let cheias: std::collections::HashMap<usize, Mascara> =
            malhas.iter().map(|m| (m.0 as usize, self.t.mascara(&[m.0]).ou_tambem(&por_cima))).collect();
        for (cor, codigo, p) in &malhas {
            for &(c, e) in &p.nos {
                if e == Ha::Sim {
                    disco(&mut tapado, c, p.raio + 1.0);
                    disco(&mut self.pontos, c, p.raio);
                    // Um ponto na orla só se vê em parte, e não diz onde ela passa.
                    if coroa(&cheias[&(*cor as usize)], c, p.raio + 1.0, p.raio + 2.5) > 0.9 {
                        apagar_ponto(&mut self.limpa, c, p.raio + 1.0, paleta[if codigo.ends_with(".1") { Verde60 } else { Branco } as usize], paleta[*cor as usize]);
                    } else {
                        disco(&mut self.na_orla, c, p.raio + 2.0);
                    }
                }
            }
        }
        let f = fundo(&self.t, &tapado);
        for (tinta, codigo) in [
            (Amarelo50, "403"),
            (Amarelo, "401"),
            (Verde30, "406"),
            (Verde60, "408"),
            (Verde, "410"),
            (Cinza, "214"),
            (Interdita, "520"),
            (Azul70, "301.3"),
            (Castanho50, "501.1"),
        ] {
            let mut c = cobertura(&self.t, &f, &tapado, tinta);
            if tinta == Verde {
                // Mais estreito do que qualquer mancha da norma (0,25 mm): sobras das riscas, que têm 0,13 mm.
                let cheia = c.mapa(|v| v > 0.0);
                let larga = abertura(&c.mapa(|v| v > 0.5), 0.085 * u);
                let (ks, _) = manchas(&cheia, true);
                for k in ks.iter().filter(|k| !k.pixeis.iter().any(|&p| larga.v[p as usize])) {
                    k.pixeis.iter().for_each(|&p| c.v[p as usize] = 0.0);
                }
            }
            if tinta == Castanho50 {
                // A orla das curvas e dos traços de declive tem a cor do pavimento, mas nenhum pavimento é tão pequeno.
                for k in manchas(&c.mapa(|v| v > 0.0), true).0.iter().filter(|k| (k.area() as f64) < 0.3 * u * u) {
                    k.pixeis.iter().for_each(|&p| c.v[p as usize] = 0.0);
                }
            }
            let com_pontos: Vec<_> = malhas.iter().filter(|m| m.0 == tinta).collect();
            if com_pontos.is_empty() {
                self.objetos.extend(areas::objetos(codigo, vetorizar(&c, 6.0, &CONTORNO)));
                continue;
            }
            // Cada píxel fica com a trama do nó conhecido mais próximo, dentro da mesma mancha.
            let mut sementes = Grelha::nova(c.w, c.h, 0u8);
            for (i, (_, _, p)) in com_pontos.iter().enumerate() {
                for &(q, e) in &p.nos {
                    if e == Ha::Sim {
                        sementes.por(q[0] as usize, q[1] as usize, i as u8 + 2);
                    }
                }
            }
            // Um nó vazio numa malha pode estar ocupado por um ponto de outra cor.
            let perto = dilatar(&sementes.mapa(|v| v > 1), 5.0);
            for &(q, e) in com_pontos.iter().flat_map(|m| &m.2.nos) {
                let (x, y) = (q[0] as usize, q[1] as usize);
                if e == Ha::Nao && !perto.em(x, y) {
                    sementes.por(x, y, 1);
                }
            }
            let sim = distancias(&sementes.mapa(|v| v > 1));
            let nao = distancias(&sementes.mapa(|v| v == 1));
            let mut rotulo = Grelha::nova(c.w, c.h, 0u8);
            for k in manchas(&c.mapa(|v| v > 0.0), true).0 {
                let mut n = [0usize; 2];
                for &p in &k.pixeis {
                    match sementes.v[p as usize] {
                        0 => {}
                        1 => n[1] += 1,
                        _ => n[0] += 1,
                    }
                }
                for &p in &k.pixeis {
                    let p = p as usize;
                    let trama = n[0] > 0 && (n[1] == 0 || sim.0.v[p] < nao.0.v[p]) && sim.0.v[p] < (1.3 * u * 0.8 * 1.3 * u * 0.8) as f32 * 2.0;
                    if trama {
                        rotulo.v[p] = sementes.v[sim.1.v[p] as usize] - 1;
                    }
                }
            }
            // A fronteira entre tramas segue os nós aos degraus; na imagem só se vê que passa entre
            // os pontos, e por isso alisa-se sem lhes tocar.
            let meio = (0.45 * 0.8 * u) as usize;
            let cobre = c.mapa(|v| v > 0.0);
            let campos: Vec<_> = (0..=com_pontos.len())
                .map(|i| esbater(&rotulo.com(&cobre, |r, c| (c && r as usize == i) as u8 as f32), meio))
                .collect();
            for p in 0..rotulo.v.len() {
                if cobre.v[p] && campos.iter().filter(|g| g.v[p] > 0.0).count() > 1 {
                    let i = (0..campos.len()).max_by(|&a, &b| campos[a].v[p].total_cmp(&campos[b].v[p])).unwrap_or(0);
                    rotulo.v[p] = i as u8;
                }
            }
            for (i, (_, _, p)) in com_pontos.iter().enumerate() {
                for &(q, _) in p.nos.iter().filter(|n| n.1 == Ha::Sim) {
                    let r = p.raio + 1.0;
                    for y in (q[1] - r).ceil() as i64..=(q[1] + r) as i64 {
                        for x in (q[0] - r).ceil() as i64..=(q[0] + r) as i64 {
                            if cobre.ou(x, y, false) && dist([x as f64, y as f64], q) <= r {
                                rotulo.por(x as usize, y as usize, i as u8 + 1);
                            }
                        }
                    }
                }
            }
            for i in 0..=com_pontos.len() {
                let meu = rotulo.mapa(|r| r as usize == i);
                let perto = distancias(&meu.com(&c, |m, c| m && c > 0.0)).0;
                let limite = if i == 0 { 4.5 } else { 0.1 };
                let c = c.com(&perto, |c, d| if d <= limite { c } else { 0.0 });
                let codigo = if i == 0 { codigo } else { com_pontos[i - 1].1 };
                self.objetos.extend(areas::objetos(codigo, vetorizar(&c, 6.0, &CONTORNO)));
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_papel_entre_duas_linhas_pretas_nao_e_tinta() {
        // Duas linhas com um intervalo cinzento, e outra com a orla cinzenta só de um lado.
        let cor = |y: usize| match y { 10..=13 | 16..=21 | 40..=43 => [0u8; 3], 14 | 15 | 44 | 45 => [143; 3], _ => [255; 3] };
        let img = Grelha { w: 30, h: 60, v: (0..30 * 60).map(|p| cor(p / 30)).collect() };
        let mut tinta = img.mapa(|c| if c[0] < 200 { 1f32 } else { 0.0 });
        abrir_intervalos(&mut tinta, &img);
        let coluna: Vec<usize> = (0..60).filter(|&y| tinta.em(15, y) > 0.5).collect();
        let certa: Vec<usize> = (10..14).chain(16..22).chain(40..46).collect();
        assert_eq!(coluna, certa);
    }

    #[test]
    fn so_a_cruz_verde_e_uma_cruz() {
        let u = 24.0;
        let mut verde = Grelha::nova(200, 100, false);
        for y in 0..100 {
            for x in 0..200 {
                let (dx, dy) = ((x as f64 - 50.0).abs(), (y as f64 - 50.0).abs());
                let cruz = dx.max(dy) < 0.42 * u && (dx - dy).abs() < 0.13 * u;
                let mancha = dist([x as f64, y as f64], [150.0, 50.0]) < 0.5 * u;
                verde.v[y * 200 + x] = cruz || mancha;
            }
        }
        let c = cruzes(&verde, u);
        assert_eq!(c.len(), 1, "{c:?}");
        assert!(dist(c[0], [50.0, 50.0]) < 1.5);
    }

    const U: f64 = 23.6;

    fn risco(x: f64, y: f64, direcao: P) -> Farpa {
        Farpa { base: [x, y], direcao, comprimento: 10.0, largura: 3.0 }
    }

    #[test]
    fn riscos_seguidos_sao_uma_escarpa() {
        // Riscos para baixo, a meio milímetro: anda-se para a direita. O quinto está longe e continua a ser um sinal de declive.
        let mut f: Vec<Farpa> = [3.0, 1.0, 0.0, 2.0, 9.0].iter().map(|k| risco(k * 0.5 * U, 50.0, [0.0, 1.0])).collect();
        let e = escarpas_de_terra(&mut f, &[], U);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].iter().map(|p| (p[0] / (0.5 * U)).round()).collect::<Vec<_>>(), [0.0, 1.0, 2.0, 3.0]);
        assert_eq!(f.len(), 1);
        let mut tres: Vec<Farpa> = (0..3).map(|k| risco(k as f64 * 0.5 * U, 50.0, [0.0, 1.0])).collect();
        assert!(escarpas_de_terra(&mut tres, &[], U).is_empty());
        assert_eq!(tres.len(), 3);
    }

    #[test]
    fn risco_solto_de_traves_e_sinal_de_declive() {
        let linha = |a: P, b: P| Linha::inteira(reamostrar(&[a, b], 1.0), 2.5, false);
        let curva = || linha([0.0, 50.0], [80.0, 50.0]);
        let (f, resto) = riscos_soltos(vec![curva(), linha([40.0, 42.0], [40.0, 46.0])], U);
        assert_eq!((f.len(), resto.len()), (1, 1));
        assert!(dist(f[0].base, [40.0, 50.0]) < 1.5 && f[0].direcao[1] < -0.99);
        // Ao longo da curva é um traço de outra linha, e não um sinal.
        let (f, resto) = riscos_soltos(vec![curva(), linha([38.0, 44.0], [43.0, 44.0])], U);
        assert_eq!((f.len(), resto.len()), (0, 2));
    }
}
