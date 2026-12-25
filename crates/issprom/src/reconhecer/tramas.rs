//! Tramas: áreas cheias de pontos ou de riscas a distâncias regulares.
//!
//! Uma trama é um só objeto. Reconhece-se pela distância entre os pontos ou as riscas dela, que depois
//! se tiram da imagem: fica à vista a cor da área, e nada mais as toma por outros símbolos.

use std::collections::{BTreeSet, HashMap, HashSet};

use mapcomposer_comum::desenho::Janela;
use mapcomposer_comum::geometria::*;
use mapcomposer_comum::manchas::{Grelha, Mancha, Mascara};
use rayon::prelude::*;

use super::cores::Cor::{self, *};
use super::Observada;
use crate::simbolos::codigo_da_passagem;

/// Uma trama encontrada: o símbolo, a cor da área se ele a incluir, e os píxeis que ocupa.
pub struct Trama {
    pub codigo: String,
    pub fundo: Option<Cor>,
    /// Distância entre os pontos ou as riscas, em píxeis.
    pub passo: f64,
    pub zona: Mascara,
    /// Os quatro cantos, se a zona tiver essa forma.
    pub cantos: Option<[Ponto; 4]>,
}

struct Malha {
    tinta: Cor,
    /// Raio dos pontos e distância entre eles, em mm; inclinação da malha, em graus.
    raio: f64,
    passo: f64,
    angulo: f64,
    /// O símbolo para cada cor de fundo, e se ele a inclui.
    fundos: &'static [(Cor, &'static str, bool)],
}

const MALHAS: [Malha; 7] = [
    Malha { tinta: Branco, raio: 0.30, passo: 0.75, angulo: 45.0, fundos: &[(TerrenoAberto, "402", true), (Pavimento, "501.3", true)] },
    Malha { tinta: Branco, raio: 0.40, passo: 1.00, angulo: 45.0, fundos: &[(TerrenoIrregular, "404", true)] },
    Malha { tinta: Verde60, raio: 0.30, passo: 0.75, angulo: 45.0, fundos: &[(TerrenoAberto, "402.1", true)] },
    Malha { tinta: Verde60, raio: 0.38, passo: 1.00, angulo: 45.0, fundos: &[(TerrenoIrregular, "404.1", true), (TerrenoAberto, "402.1", true)] },
    Malha { tinta: Edificio, raio: 0.30, passo: 0.75, angulo: 45.0, fundos: &[(Pavimento, "501.30", true), (Transito, "501.31", false), (TerrenoAberto, "501.31", false), (TerrenoIrregular, "501.31", false), (Branco, "501.31", false)] },
    Malha { tinta: Preto, raio: 0.09, passo: 0.50, angulo: 45.0, fundos: &[(TerrenoIrregular, "213", true)] },
    Malha { tinta: Preto, raio: 0.10, passo: 0.80, angulo: 0.0, fundos: &[(TerrenoAberto, "412.1", false), (TerrenoIrregular, "412.1", false)] },
];

/// Desvio aceite na posição de um ponto, em partes da distância entre eles.
const FOLGA: f64 = 0.16;
/// Pontos seguidos a partir dos quais há uma trama; e quando outra, com a mesma malha, já se conhece.
const PONTOS: [usize; 2] = [9, 4];
/// O mesmo para pontos cinzentos: nenhum outro símbolo tem um círculo dessa cor sem contorno.
const PONTOS_CINZENTOS: usize = 6;
/// Os verdes também são raros: os símbolos redondos verdes são de outro verde.
const PONTOS_VERDES: usize = 6;

struct Riscas {
    codigo: &'static str,
    /// Distância entre riscas e maior espessura de cada uma, em mm.
    passo: f64,
    espessura: f64,
    /// Comprimento das maiores, em mm, abaixo do qual são bocados de outra coisa.
    comprida: f64,
}

const RISCAS_VERDES: [Riscas; 2] = [Riscas { codigo: "409", passo: 0.42, espessura: 0.30, comprida: 0.8 }, Riscas { codigo: "407", passo: 0.84, espessura: 0.30, comprida: 1.4 }];
const RISCAS_AZUIS: [Riscas; 2] = [Riscas { codigo: "308", passo: 0.38, espessura: 0.22, comprida: 0.4 }, Riscas { codigo: "307.1", passo: 0.50, espessura: 0.36, comprida: 0.4 }];

/// As cores de área que não se confundem com os meios-tons das riscas verdes e azuis.
const FUNDOS_DAS_RISCAS: [Cor; 6] = [Cor::Branco, Cor::TerrenoAberto, Cor::TerrenoClaro, Cor::TerrenoIrregular, Cor::Pavimento, Cor::Transito];

/// Encontra as tramas e tira-as da imagem.
/// `cheio`: o roxo-escuro que é um contorno e não uma risca.
pub fn extrair(o: &mut Observada, cheio: &Mascara) -> Vec<Trama> {
    let mm = o.mm;
    let mut saida = Vec::new();
    if (o.largura().min(o.altura()) as f64) < 3.0 * mm {
        return saida;
    }
    if let Some(zona) = quadriculado(o, cheio) {
        saida.push(Trama { codigo: "709".into(), fundo: None, passo: 0.6 * mm, cantos: None, zona });
    }
    saida.extend(passagens(o));
    for m in &MALHAS {
        saida.extend(malha(o, m));
    }
    let verde = o.rgb.de(|c| c[1] - c[0].max(c[2]) > 12.0 && c[1] > 120.0);
    for (t, zona, riscas) in riscas(&verde, &RISCAS_VERDES, mm) {
        o.apagar_menos(&riscas, &FUNDOS_DAS_RISCAS);
        saida.push(Trama { codigo: t.codigo.into(), fundo: None, passo: t.passo * mm, cantos: None, zona });
    }
    let azul = o.rgb.de(|c| c[2] - c[0] > 60.0 && c[2] >= c[1] - 5.0).transposta();
    for (t, zona, riscas) in riscas(&azul, &RISCAS_AZUIS, mm) {
        o.apagar_menos(&riscas.transposta(), &FUNDOS_DAS_RISCAS);
        saida.push(Trama { codigo: t.codigo.into(), fundo: None, passo: t.passo * mm, cantos: None, zona: zona.transposta() });
    }
    saida
}

/// Zona proibida: riscas roxas cruzadas. O roxo é transparente e muda com o que tem por baixo, mas
/// nenhuma outra tinta tem tão pouco verde.
fn quadriculado(o: &mut Observada, cheio: &Mascara) -> Option<Mascara> {
    let mm = o.mm;
    let roxo = o.rgb.de(|c| c[0] > 120.0 && c[1] < 88.0 && c[0] - c[1] > 85.0);
    if (roxo.conta() as f64) < 0.8 * mm * mm {
        return None;
    }
    let preto = o.cores.de(|c| c == Preto).e(&roxo.dilatar(0.25 * mm));
    // Um muro por cima não interrompe a trama.
    let zona = roxo.ou(&preto).fechar(0.65 * mm).abrir(0.35 * mm);
    let (etiquetas, manchas) = zona.manchas(false);
    let mut quanto = vec![[0usize; 3]; manchas.len() + 1];
    for (k, &e) in etiquetas.v.iter().enumerate().filter(|(_, e)| **e > 0) {
        let q = &mut quanto[e as usize];
        q[0] += usize::from(roxo.v[k]);
        q[1] += usize::from(preto.v[k]);
        q[2] += usize::from(o.cores.v[k] == Roxo);
    }
    // Uma área roxa cheia não é uma trama, mesmo com contorno escuro.
    let zona = zona.so_manchas(false, |m| {
        let [roxo, preto, palido] = quanto[m.etiqueta as usize].map(|q| q as f64 / m.area as f64);
        let livre = (1.0 - preto).max(0.2);
        m.area as f64 > 1.5 * mm * mm && (0.15..0.7).contains(&(roxo / livre)) && palido / livre < 0.3
    });
    if zona.conta() == 0 {
        return None;
    }
    // As pontas das riscas saem um pouco do contorno.
    let riscas = roxo.e(&zona.dilatar(0.4 * mm)).menos(&cheio.dilatar(1.5));
    o.apagar(&riscas);
    Some(zona)
}

/// Uma risca branca: etiqueta, centro, direção e comprimento.
struct Risca {
    etiqueta: u32,
    centro: Ponto,
    u: Ponto,
    comprido: f64,
}

/// Passagens a dois níveis: faixas de riscas brancas paralelas por cima do que o mapa mostra.
fn passagens(o: &mut Observada) -> Vec<Trama> {
    let mm = o.mm;
    // O branco à volta das árvores e das cruzes verdes não é de nenhuma passagem.
    let branco = o.cores.de(|c| c == Branco).menos(&o.cores.de(|c| c == Verde).dilatar(0.15 * mm));
    let (etiquetas, manchas) = branco.manchas(false);
    let pequena = |m: &Mancha| (m.area as f64) < 2.5 * mm * mm;
    let riscas: Vec<Risca> = manchas.iter().filter(|m| pequena(m) && m.area as f64 > 0.08 * mm * mm).filter_map(|m| {
        let (mut xx, mut xy, mut yy) = (1.0 / 12.0, 0.0, 1.0 / 12.0);
        let j = m.janela;
        for y in j.y0..j.y1 {
            for x in (j.x0..j.x1).filter(|&x| etiquetas.em(x, y) == Some(m.etiqueta)) {
                let d = menos([x as f64, y as f64], m.centro);
                let n = m.area as f64;
                (xx, xy, yy) = (xx + d[0] * d[0] / n, xy + d[0] * d[1] / n, yy + d[1] * d[1] / n);
            }
        }
        let (meio, raiz) = ((xx + yy) / 2.0, (((xx - yy) / 2.0).powi(2) + xy * xy).sqrt());
        let (comprido, largo) = (4.0 * (meio + raiz).sqrt(), 4.0 * (meio - raiz).max(0.0).sqrt());
        let t = 0.5 * (2.0 * xy).atan2(xx - yy);
        let direita = m.area as f64 > 0.72 * comprido * largo * std::f64::consts::FRAC_PI_4;
        (direita && (0.18..0.6).contains(&(largo / mm)) && comprido > 1.7 * largo)
            .then(|| Risca { etiqueta: m.etiqueta, centro: m.centro, u: [t.cos(), t.sin()], comprido })
    }).collect();
    // Uma risca segue-se a outra se for paralela a ela e estiver à distância certa.
    let mut grupo: Vec<usize> = (0..riscas.len()).collect();
    for i in 0..riscas.len() {
        for j in 0..riscas.len() {
            let (a, b) = (&riscas[i], &riscas[j]);
            let d = menos(b.centro, a.centro);
            let ao_lado = (d[0] * a.u[1] - d[1] * a.u[0]).abs();
            if escalar(a.u, b.u).abs() > 0.956 && ao_lado > 0.45 * mm && ao_lado < mm && escalar(d, a.u).abs() < 0.6 * a.comprido + 0.3 * mm {
                let (de, para) = (grupo[j], grupo[i]);
                grupo.iter_mut().filter(|g| **g == de).for_each(|g| *g = para);
            }
        }
    }
    let mut saida = Vec::new();
    let mut apagar = Mascara::nova(o.largura(), o.altura(), false);
    for g in 0..riscas.len() {
        let minhas: Vec<&Risca> = riscas.iter().zip(&grupo).filter(|(_, d)| **d == g).map(|(r, _)| r).collect();
        // Numa passagem pequena só cabem duas riscas inteiras, e nos cantos bocados de outras duas.
        let cantos = |a: &Risca, b: &Risca| {
            let (curta, comprida) = (a.comprido.min(b.comprido), a.comprido.max(b.comprido));
            let d = menos(b.centro, a.centro);
            let canto = |c: Ponto, d: Ponto| {
                manchas.iter().find(|m| (m.area as f64) < 0.35 * curta * mm && norma(menos(m.centro, soma(c, d))) < 0.45 * mm).map(|m| m.etiqueta)
            };
            // Dois pontos brancos cortados por um traço também parecem riscas, mas mais curtas.
            if curta < (0.7 * comprida).max(mm) || comprida > 3.0 * mm { None } else { Some([canto(b.centro, d)?, canto(a.centro, vezes(d, -1.0))?]) }
        };
        let mut nossas: HashSet<u32> = minhas.iter().map(|r| r.etiqueta).collect();
        match minhas[..] {
            [a, b] => match cantos(a, b) {
                Some(c) => nossas.extend(c),
                None => continue,
            },
            [] | [_] => continue,
            _ => {}
        }
        let (c, s) = minhas.iter().fold((0.0, 0.0), |(c, s), r| (c + r.u[0] * r.u[0] - r.u[1] * r.u[1], s + 2.0 * r.u[0] * r.u[1]));
        let graus = (s.atan2(c) / 2.0).to_degrees();
        let caixa = nossas.iter().map(|&e| manchas[e as usize - 1].janela).reduce(|a, b| Janela { x0: a.x0.min(b.x0), y0: a.y0.min(b.y0), x1: a.x1.max(b.x1), y1: a.y1.max(b.y1) }).unwrap();
        let m = (1.5 * mm) as i32;
        let j = Janela { x0: (caixa.x0 - m).max(0), y0: (caixa.y0 - m).max(0), x1: (caixa.x1 + m).min(o.largura() as i32), y1: (caixa.y1 + m).min(o.altura() as i32) };
        let locais = etiquetas.recortar(j);
        let faixa = locais.de(|e| nossas.contains(&e)).fechar(0.48 * mm);
        // Os bocados de risca que uma linha cortou pertencem à mesma faixa.
        let perto = faixa.dilatar(0.25 * mm);
        let mut dentro: HashMap<u32, usize> = HashMap::new();
        locais.v.iter().zip(&perto.v).filter(|(e, p)| **p && **e > 0).for_each(|(e, _)| *dentro.entry(*e).or_default() += 1);
        let riscas = locais.de(|e| e > 0 && pequena(&manchas[e as usize - 1])
            && (nossas.contains(&e) || dentro.get(&e).is_some_and(|&n| n as f64 > 0.7 * manchas[e as usize - 1].area as f64)));
        let faixa = faixa.ou(&riscas).fechar(0.48 * mm);
        let mut zona = Mascara::nova(o.largura(), o.altura(), false);
        for k in 0..faixa.v.len() {
            let (x, y) = (j.x0 + (k % faixa.largura) as i32, j.y0 + (k / faixa.largura) as i32);
            if faixa.v[k] {
                zona.por(x, y, true);
            }
            if riscas.v[k] {
                apagar.por(x, y, true);
            }
        }
        saida.push(Trama { codigo: codigo_da_passagem(graus), fundo: None, passo: 0.3 * mm, cantos: quadrilatero(&zona, j), zona });
    }
    if !saida.is_empty() {
        o.apagar(&apagar);
    }
    saida
}

/// O quadrilátero que envolve a zona, se ela o encher quase todo.
fn quadrilatero(zona: &Mascara, j: Janela) -> Option<[Ponto; 4]> {
    let area2 = |p: &[Ponto]| (0..p.len()).map(|k| {
        let (a, b) = (p[k], p[(k + 1) % p.len()]);
        a[0] * b[1] - a[1] * b[0]
    }).sum::<f64>();
    let vira = |a: Ponto, b: Ponto, c: Ponto| (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
    // De cada linha de píxeis só os extremos podem estar no invólucro.
    let mut pontos: Vec<Ponto> = (j.y0..j.y1).flat_map(|y| {
        let mut linha = (j.x0..j.x1).filter(|&x| zona.em(x, y) == Some(true));
        let de = linha.next();
        let ate = linha.next_back().or(de);
        [de, ate].into_iter().flatten().map(move |x| [x as f64, y as f64])
    }).collect();
    pontos.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let metade = |pontos: &mut dyn Iterator<Item = Ponto>| {
        let mut m: Vec<Ponto> = Vec::new();
        for p in pontos {
            while m.len() > 1 && vira(m[m.len() - 2], m[m.len() - 1], p) <= 0.0 {
                m.pop();
            }
            m.push(p);
        }
        m.pop();
        m
    };
    let mut casco = metade(&mut pontos.iter().copied());
    casco.extend(metade(&mut pontos.iter().rev().copied()));
    // Tira-se de cada vez o lado que menos falta faz, prolongando os dois vizinhos até se encontrarem.
    while casco.len() > 4 {
        let n = casco.len();
        let (k, p, _) = (0..n).filter_map(|k| {
            let [a, b, c, d] = [0, 1, 2, 3].map(|i| casco[(k + i) % n]);
            let (u, v, w) = (menos(b, a), menos(c, d), menos(c, b));
            let det = u[0] * v[1] - u[1] * v[0];
            let t = (w[0] * v[1] - w[1] * v[0]) / det;
            let p = soma(b, vezes(u, t));
            (det < -1e-9 && t > 0.0).then(|| (k, p, vira(b, p, c)))
        }).min_by(|a, b| a.2.total_cmp(&b.2))?;
        casco[(k + 1) % n] = p;
        casco.remove((k + 2) % n);
    }
    let cantos: [Ponto; 4] = casco.try_into().ok()?;
    (zona.conta() as f64 > 0.6 * area2(&cantos) / 2.0).then_some(cantos)
}

/// Os pontos do tamanho certo, que podem ser de uma malha.
fn pontos(o: &Observada, m: &Malha) -> (Grelha<u32>, Vec<Mancha>, Vec<bool>) {
    let raio = m.raio * o.mm;
    let tinta = o.cores.de(|c| c == m.tinta);
    let (etiquetas, manchas) = tinta.manchas(false);
    // Os centros brancos das árvores não são pontos de uma trama.
    let mut tocam = vec![0usize; manchas.len() + 1];
    if m.tinta == Branco {
        let verde = o.cores.de(|c| c == Verde).dilatar(2.0);
        etiquetas.v.iter().zip(&verde.v).filter(|(_, v)| **v).for_each(|(e, _)| tocam[*e as usize] += 1);
    }
    let cheio = std::f64::consts::PI * raio * raio;
    let limites = if m.tinta == Preto { 0.4..2.4 } else { 0.6..1.35 };
    let serve = manchas.iter().map(|p| {
        let (a, b) = (p.janela.largura() as f64, p.janela.altura() as f64);
        limites.contains(&(p.area as f64 / cheio)) && a.max(b) < 2.5 * raio + 2.0 && a.min(b) > 0.65 * a.max(b)
            && tocam[p.etiqueta as usize] as f64 <= 0.3 * p.area as f64
    }).collect();
    (etiquetas, manchas, serve)
}

fn malha(o: &mut Observada, m: &Malha) -> Vec<Trama> {
    let (raio, passo) = (m.raio * o.mm, m.passo * o.mm);
    let (etiquetas, manchas, serve) = pontos(o, m);
    let p: Vec<Ponto> = manchas.iter().zip(&serve).filter(|(_, s)| **s).map(|(m, _)| m.centro).collect();
    let (s, c) = m.angulo.to_radians().sin_cos();
    let base = Base { a: [c * passo, s * passo], b: [-s * passo, c * passo] };
    let mut grupos = reunir(agrupar(&p, &base, FOLGA * passo), &p, &base, passo);
    grupos.sort_by_key(|g| std::cmp::Reverse(g.len()));
    let mut fases: Vec<Ponto> = Vec::new();
    let mut zona = Mascara::nova(o.largura(), o.altura(), false);
    let mut apagar = zona.clone();
    for g in grupos {
        let q: Vec<Ponto> = g.iter().map(|&k| p[k]).collect();
        let origem = base.origem(&q);
        let conhecida = fases.iter().any(|f| norma(base.desvio(menos(origem, *f))) < 1.5 * FOLGA * passo);
        let minimo = match m.tinta { Edificio => PONTOS_CINZENTOS, Verde60 => PONTOS_VERDES, _ => PONTOS[0] };
        if q.len() < if conhecida { PONTOS[1] } else { minimo } {
            continue;
        }
        let nos: Vec<[i32; 2]> = q.iter().map(|&p| base.no(menos(p, origem))).collect();
        let vao = |k: usize| nos.iter().map(|n| n[k]).max().unwrap() - nos.iter().map(|n| n[k]).min().unwrap();
        // Uma fila de pontos não é uma trama. Duas já são, se forem de uma cor que só existe em áreas.
        if vao(0).min(vao(1)) < if conhecida || m.tinta == Edificio { 1 } else { 2 } {
            continue;
        }
        if q.len() >= 25 {
            fases.push(origem);
        }
        marcar(o, m.tinta, &etiquetas, &manchas, &base, origem, &nos, raio, &mut zona, &mut apagar);
    }
    if zona.conta() == 0 {
        return Vec::new();
    }
    o.apagar(&apagar);
    // O fundo de cada sítio é a cor de área mais próxima.
    let fundo = o.cores.preencher(&o.cores.de(|c| c.de_traco()));
    m.fundos.iter().filter_map(|&(cor, codigo, inclui)| {
        let zona = zona.com(&fundo, |z, c| z && c == cor);
        (zona.conta() as f64 > 1.5 * passo * passo).then(|| Trama { codigo: codigo.into(), fundo: inclui.then_some(cor), passo, cantos: None, zona })
    }).collect()
}

/// Marca as células da malha que têm ponto e o que há para apagar.
#[allow(clippy::too_many_arguments)]
fn marcar(o: &Observada, cor: Cor, etiquetas: &Grelha<u32>, manchas: &[Mancha], base: &Base, origem: Ponto, nos: &[[i32; 2]], raio: f64, zonas: &mut Mascara, apagar: &mut Mascara) {
    let passo = norma(base.a);
    let Caixa([x0, y0, x1, y1]) = Caixa::de(nos.iter().map(|&n| soma(origem, base.ponto(n)))).alargar(2.0 * passo);
    let j = Janela {
        x0: (x0 as i32).max(0), y0: (y0 as i32).max(0),
        x1: (x1 as i32 + 1).min(o.largura() as i32), y1: (y1 as i32 + 1).min(o.altura() as i32),
    };
    // Quanta tinta tem o círculo de cada nó, e quanta de cada mancha cai dentro dos círculos.
    let mut nos_vistos: HashMap<[i32; 2], [usize; 3]> = HashMap::new();
    let mut dentro: HashMap<u32, usize> = HashMap::new();
    let percorrer = |f: &mut dyn FnMut(i32, i32, [i32; 2], f64, u32)| for y in j.y0..j.y1 {
        for x in j.x0..j.x1 {
            let d = menos([x as f64, y as f64], origem);
            let no = base.no(d);
            f(x, y, no, norma(menos(d, base.ponto(no))), etiquetas.v[y as usize * etiquetas.largura + x as usize]);
        }
    };
    percorrer(&mut |x, y, no, longe, e| {
        if longe < 0.8 * raio + 0.3 {
            let n = nos_vistos.entry(no).or_default();
            n[0] += 1;
            n[1] += usize::from(e > 0);
            n[2] += usize::from(o.cores.em(x, y).is_some_and(Cor::de_traco));
        }
        if e > 0 && longe < raio + 1.6 {
            *dentro.entry(e).or_default() += 1;
        }
    });
    // Um muro também é preto: só contam as manchas que cabem quase todas nos círculos.
    let nossa = |e: u32| e > 0 && dentro.get(&e).is_some_and(|&n| (manchas[e as usize - 1].area - n) as f64 <= 0.35 * std::f64::consts::PI * raio * raio);
    let certos: HashSet<[i32; 2]> = nos.iter().copied().collect();
    let mut com_tinta: HashMap<[i32; 2], usize> = HashMap::new();
    percorrer(&mut |_, _, no, longe, e| if longe < raio + 1.6 && nossa(e) { *com_tinta.entry(no).or_default() += 1 });
    // Um traço pode tapar mais de metade de um ponto; o resto do círculo tem de ser esse traço.
    let vizinho = |no: [i32; 2]| (0..25).any(|k| certos.contains(&[no[0] + k % 5 - 2, no[1] + k / 5 - 2]));
    let presente = |no: [i32; 2]| certos.contains(&no) || nos_vistos.get(&no).is_some_and(|n| {
        let [todos, tinta, traco] = n.map(|n| n as f64);
        let pintado = com_tinta.get(&no).map_or(0.0, |&n| n as f64 / (std::f64::consts::PI * raio * raio));
        tinta > 0.6 * todos && pintado > 0.4
            || cor != Preto && tinta > 0.2 * todos && tinta + traco > 0.85 * todos && pintado > 0.15 && vizinho(no)
    });
    // O branco de um ponto pode estar ligado ao de uma árvore.
    let arvores = (cor == Branco).then(|| o.cores.recortar(j).de(|c| c == Verde).dilatar(0.2 * o.mm));
    let a_volta = |no: [i32; 2]| (0..9).filter(|k| *k != 4 && certos.contains(&[no[0] + k % 3 - 1, no[1] + k / 3 - 1])).count();
    let solta = |e: u32| (manchas[e as usize - 1].area as f64) < 12.0 * std::f64::consts::PI * raio * raio;
    let mut zona = Mascara::nova(j.largura(), j.altura(), false);
    percorrer(&mut |x, y, no, longe, e| {
        if presente(no) {
            zona.por(x - j.x0, y - j.y0, true);
        }
        let ligado = || arvores.as_ref().is_some_and(|a| a.em(x - j.x0, y - j.y0) == Some(false));
        // Um só vizinho basta, a não ser que a mancha seja um terreno branco encostado à trama.
        if e > 0 && longe < raio + 1.6 && (presente(no) || a_volta(no) >= if solta(e) { 1 } else { 3 }) && (nossa(e) || ligado()) {
            apagar.por(x, y, true);
        }
    });
    // As falhas de um ou dois pontos, tapados por um traço, continuam a ser da trama.
    let zona = zona.fechar(0.8 * passo).abrir(0.3 * passo);
    for (k, _) in zona.v.iter().enumerate().filter(|(_, z)| **z) {
        zonas.por(j.x0 + (k % zona.largura) as i32, j.y0 + (k / zona.largura) as i32, true);
    }
}

/// Os dois passos de uma malha quadrada.
struct Base {
    a: Ponto,
    b: Ponto,
}

impl Base {
    fn ponto(&self, no: [i32; 2]) -> Ponto {
        soma(vezes(self.a, no[0] as f64), vezes(self.b, no[1] as f64))
    }

    /// O nó mais próximo.
    fn no(&self, d: Ponto) -> [i32; 2] {
        let n = escalar(self.a, self.a);
        [(escalar(d, self.a) / n).round() as i32, (escalar(d, self.b) / n).round() as i32]
    }

    fn desvio(&self, d: Ponto) -> Ponto {
        menos(d, self.ponto(self.no(d)))
    }

    /// Onde fica a malha que melhor serve estes pontos.
    fn origem(&self, p: &[Ponto]) -> Ponto {
        let mut origem = p[p.len() / 2];
        for _ in 0..3 {
            let mediana = |k: usize| {
                let mut d: Vec<f64> = p.iter().map(|&q| self.desvio(menos(q, origem))[k]).collect();
                d.sort_by(f64::total_cmp);
                d[d.len() / 2]
            };
            origem = soma(origem, [mediana(0), mediana(1)]);
        }
        origem
    }
}

/// Junta os pontos que estão, uns em relação aos outros, em nós vizinhos da malha.
fn agrupar(p: &[Ponto], base: &Base, folga: f64) -> Vec<Vec<usize>> {
    let lado = norma(base.a);
    let casa = |q: Ponto| [(q[0] / lado).floor() as i32, (q[1] / lado).floor() as i32];
    let mut casas: HashMap<[i32; 2], Vec<usize>> = HashMap::new();
    p.iter().enumerate().for_each(|(k, &q)| casas.entry(casa(q)).or_default().push(k));
    let mut pai: Vec<usize> = (0..p.len()).collect();
    fn raiz(pai: &mut [usize], mut k: usize) -> usize {
        while pai[k] != k {
            pai[k] = pai[pai[k]];
            k = pai[k];
        }
        k
    }
    for (i, &q) in p.iter().enumerate() {
        let c = casa(q);
        for k in 0..49 {
            for &j in casas.get(&[c[0] + k % 7 - 3, c[1] + k / 7 - 3]).into_iter().flatten().filter(|&&j| j > i) {
                let d = menos(p[j], q);
                let no = base.no(d);
                if no != [0, 0] && no[0].abs().max(no[1].abs()) <= 2 && norma(base.desvio(d)) < folga {
                    let (a, b) = (raiz(&mut pai, i), raiz(&mut pai, j));
                    pai[a.max(b)] = a.min(b);
                }
            }
        }
    }
    let mut grupos: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..p.len() {
        let r = raiz(&mut pai, i);
        grupos.entry(r).or_default().push(i);
    }
    let mut saida: Vec<Vec<usize>> = grupos.into_values().collect();
    saida.sort();
    saida
}

/// Junta os grupos próximos que assentam na mesma malha: entre eles há pontos cortados por outros traços.
fn reunir(grupos: Vec<Vec<usize>>, p: &[Ponto], base: &Base, passo: f64) -> Vec<Vec<usize>> {
    let origem = |g: &[usize]| base.origem(&g.iter().map(|&k| p[k]).collect::<Vec<_>>());
    let mut saida: Vec<(Vec<usize>, Ponto)> = Vec::new();
    let (grandes, pequenos): (Vec<_>, Vec<_>) = grupos.into_iter().partition(|g| g.len() > 2);
    for g in grandes {
        let o = origem(&g);
        let perto = |h: &[usize]| h.iter().any(|&i| g.iter().any(|&j| norma(menos(p[i], p[j])) < 4.0 * passo));
        match saida.iter_mut().find(|(h, q)| norma(base.desvio(menos(o, *q))) < FOLGA * passo && perto(h)) {
            Some((h, q)) => {
                h.extend(g);
                *q = origem(h);
            }
            None => saida.push((g, o)),
        }
    }
    saida.into_iter().map(|s| s.0).chain(pequenos).collect()
}

/// Desvio aceite na posição de uma risca sozinha, em partes do passo.
const DESVIO: f64 = 0.1;

/// A distância exata entre as riscas de um mapa e a posição da primeira.
struct Ritmo {
    passo: f64,
    inicio: f64,
}

impl Ritmo {
    /// Procura-se à volta do passo da norma. Só há ritmo se o seguirem muitas mais riscas do que por acaso.
    fn de(xs: &[f64], passo: f64) -> Option<Self> {
        if xs.len() < 20 {
            return None;
        }
        let largura = xs.iter().fold(0.0f64, |m, &x| m.max(x)) - xs.iter().fold(f64::MAX, |m, &x| m.min(x));
        // Entre dois passos ensaiados, a diferença de um lado ao outro do mapa é de um décimo de volta.
        let [menor, maior] = [1.0 / (1.4 * passo), 1.0 / (0.95 * passo)];
        let degrau = 0.1 / largura.max(passo);
        let n = ((maior - menor) / degrau).ceil() as usize;
        let soma = |f: f64| xs.iter().map(|x| (std::f64::consts::TAU * x * f).sin_cos()).fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
        let forca = |f: f64| { let (s, c) = soma(f); s.hypot(c) / xs.len() as f64 };
        let (melhor, f) = (0..=n).map(|k| menor + degrau * k as f64).map(|f| (forca(f), f)).max_by(|a, b| a.0.total_cmp(&b.0))?;
        // Riscas com o dobro da distância também batem certo com esta.
        if melhor < (1.6 * ((n as f64).ln().max(1.0) / xs.len() as f64).sqrt()).min(0.9) || forca(0.5 * f) > 0.9 * melhor {
            return None;
        }
        let (s, c) = soma(f);
        Some(Ritmo { passo: 1.0 / f, inicio: s.atan2(c) / std::f64::consts::TAU / f })
    }

    /// Quanto uma posição se afasta da risca mais próxima, em partes do passo.
    fn desvio(&self, x: f64) -> f64 {
        let v = (x - self.inicio) / self.passo;
        (v - v.round()).abs()
    }
}

/// Riscas verticais a distâncias regulares: tipo, zona e as próprias riscas.
fn riscas<'a>(tinta: &Mascara, tipos: &'a [Riscas], mm: f64) -> Vec<(&'a Riscas, Mascara, Mascara)> {
    let largura = tipos.iter().map(|t| t.espessura).fold(0.0, f64::max) * mm;
    let fina = tinta.menos(&tinta.abrir(0.5 * largura + 0.3).dilatar(1.5)).abrir_vertical((0.25 * mm).round() as usize);
    let (etiquetas, manchas) = fina.manchas(false);
    let mut livres: Vec<&Mancha> = manchas.iter().filter(|m| {
        let (l, a) = (m.janela.largura() as f64, m.janela.altura() as f64);
        l <= largura + 1.5 && a > 1.2 * l
    }).collect();
    let mut saida: Vec<(&Riscas, Mascara, Mascara)> = Vec::new();
    for t in tipos {
        // O que sobrou no meio de outra trama ainda é dela.
        livres.retain(|m| saida.iter().all(|(_, zona, _)| !zona.perto(m.centro)));
        livres.sort_by(|a, b| a.centro[0].total_cmp(&b.centro[0]));
        // As riscas de todas as áreas contam-se da mesma origem: conhecida a posição delas, reconhece-se uma sozinha,
        // e a distância certa é a que o mapa usa, seja qual for a da norma.
        let ritmo = Ritmo::de(&livres.iter().filter(|m| m.janela.altura() as f64 > 0.6 * mm).map(|m| m.centro[0]).collect::<Vec<_>>(), t.passo * mm);
        let passo = ritmo.as_ref().map_or(t.passo * mm, |r| r.passo);
        // As riscas que têm outra ao lado, à distância certa.
        let ao_lado = |m: &Mancha, distancia: f64, folga: f64, comum: f64| {
            let inicio = livres.partition_point(|q| q.centro[0] < m.centro[0] - distancia - folga);
            livres[inicio..].iter().take_while(|q| q.centro[0] < m.centro[0] + distancia + folga).any(|q| {
                ((q.centro[0] - m.centro[0]).abs() - distancia).abs() < folga
                    && q.janela.y1.min(m.janela.y1) as f64 - q.janela.y0.max(m.janela.y0) as f64 > comum
            })
        };
        let estreita = |m: &Mancha| m.janela.largura() as f64 <= t.espessura * mm + 1.5;
        let mut serie: Vec<&Mancha> = livres.iter().copied().filter(|m| {
            estreita(m) && ao_lado(m, passo, 0.07 * passo + 0.8, -0.4 * mm) && !ao_lado(m, passo / 2.0, 0.1 * passo, 0.0)
        }).collect();
        if serie.len() < 3 {
            continue;
        }
        let certa = |m: &Mancha| ritmo.as_ref().is_some_and(|r| r.desvio(m.centro[0]) < DESVIO);
        let ja: HashSet<u32> = serie.iter().map(|m| m.etiqueta).collect();
        serie.extend(livres.iter().copied().filter(|m| !ja.contains(&m.etiqueta) && estreita(m) && certa(m)));
        let mut faixas = Mascara::nova(tinta.largura, tinta.altura, false);
        for m in &serie {
            for y in m.janela.y0..m.janela.y1 {
                for x in (m.centro[0] - passo / 2.0 - 1.0).round() as i32..=(m.centro[0] + passo / 2.0 + 1.0).round() as i32 {
                    faixas.por(x, y, true);
                }
            }
        }
        // Uma linha ou uma árvore por cima interrompem as riscas, mas não a área.
        let zona = faixas.fechar(0.45 * mm);
        let (donas, partes) = zona.manchas(false);
        let mut colunas: Vec<Vec<i32>> = vec![Vec::new(); partes.len() + 1];
        let mut alturas: Vec<Vec<usize>> = vec![Vec::new(); partes.len() + 1];
        // Quantas riscas estão no lugar certo e quantas não, e quanto medem as primeiras.
        let mut no_ritmo = vec![(0, 0, 0.0); partes.len() + 1];
        let dona = |m: &Mancha| donas.perto(m.centro);
        for m in &serie {
            colunas[dona(m) as usize].push((m.centro[0] / passo).round() as i32);
            alturas[dona(m) as usize].push(m.janela.altura());
            let r = &mut no_ritmo[dona(m) as usize];
            if certa(m) {
                *r = (r.0 + 1, r.1, r.2 + m.janela.altura() as f64 / mm);
            } else {
                r.1 += 1;
            }
        }
        let minimo = if passo < 0.6 * mm { 5 } else { 3 };
        let boas: Vec<bool> = colunas.into_iter().zip(alturas).enumerate().map(|(k, (mut c, mut h))| {
            c.sort_unstable();
            c.dedup();
            h.sort_unstable_by(|a, b| b.cmp(a));
            // Numa área pequena, poucas riscas bastam se forem compridas, ou riscas curtas se forem muitas.
            let [primeira, terceira] = [0, 2].map(|i| h.get(i).map_or(0.0, |&h| h as f64 / mm));
            let (certas, erradas, comprimento) = no_ritmo[k];
            let conhecida = erradas * 4 <= certas && (certas > 1 && comprimento > 0.8 || certas == 1 && comprimento > 1.0);
            k > 0 && (conhecida || c.len() >= minimo && terceira > t.comprida || c.len() > minimo && terceira > 0.5 * t.comprida || c.len() >= 3 && terceira > 0.75 && primeira > 1.2)
        }).collect();
        if !boas.contains(&true) {
            continue;
        }
        let nossas: HashSet<u32> = serie.iter().filter(|m| boas[dona(m) as usize]).map(|m| m.etiqueta).collect();
        let zona = donas.de(|d| boas[d as usize]);
        // Os lados inclinados da área saem em degraus, com a largura de um passo.
        let zona = zona.de(|z| if z { 1.0f32 } else { 0.0 }).media(0.5 * passo).de(|v| v > 0.5);
        saida.push((t, zona, etiquetas.de(|e| nossas.contains(&e))));
        livres.retain(|m| !nossas.contains(&m.etiqueta));
    }
    saida
}

/// As manchas de cada cor de um mapa de áreas, numeradas em conjunto.
pub struct Manchas {
    etiquetas: Grelha<u32>,
    areas: Vec<usize>,
    cores: Vec<Cor>,
}

impl Manchas {
    pub fn de(superficies: &Grelha<Cor>) -> Self {
        let presentes: BTreeSet<Cor> = superficies.v.par_chunks(1 << 16).map(|p| p.iter().copied().collect::<BTreeSet<_>>()).reduce(BTreeSet::new, |a, b| &a | &b);
        let mut tudo = Manchas { etiquetas: Grelha::nova(superficies.largura, superficies.altura, 0), areas: vec![0], cores: vec![Cor::Branco] };
        for cor in presentes {
            let (etiquetas, manchas) = superficies.de(|c| c == cor).manchas(false);
            let ja = tudo.areas.len() as u32 - 1;
            tudo.etiquetas.v.par_iter_mut().zip(&etiquetas.v).filter(|(_, e)| **e > 0).for_each(|(t, e)| *t = e + ja);
            tudo.areas.extend(manchas.iter().map(|m| m.area));
            tudo.cores.extend(manchas.iter().map(|_| cor));
        }
        tudo
    }
}

/// Encosta cada parte da trama às superfícies: junto ao limite de cada uma faltam pontos, cortados por ele.
pub fn encostar(t: &Trama, superficies: &Manchas) -> Mascara {
    let (l, a) = (t.zona.largura as i32, t.zona.altura as i32);
    let mut saida = Mascara::nova(t.zona.largura, t.zona.altura, false);
    let (partes, lista) = t.zona.dilatar(t.passo).manchas(true);
    for p in &lista {
        let m = (2.0 * t.passo) as i32 + 2;
        let j = Janela { x0: (p.janela.x0 - m).max(0), y0: (p.janela.y0 - m).max(0), x1: (p.janela.x1 + m).min(l), y1: (p.janela.y1 + m).min(a) };
        let zona = t.zona.recortar(j).e(&partes.recortar(j).de(|e| e == p.etiqueta));
        let etiquetas = superficies.etiquetas.recortar(j);
        let perto = zona.dilatar(0.9 * t.passo);
        let mut dentro: HashMap<u32, usize> = HashMap::new();
        etiquetas.v.iter().zip(&zona.v).filter(|(e, z)| **z && **e > 0).for_each(|(e, _)| *dentro.entry(*e).or_default() += 1);
        for (e, n) in dentro {
            let area = superficies.areas[e as usize] as f64;
            if t.fundo.is_some_and(|c| c != superficies.cores[e as usize]) || (n as f64) < (0.03 * area).clamp(0.4 * t.passo * t.passo, 4.0 * t.passo * t.passo).min(0.5 * area) {
                continue;
            }
            let superficie = etiquetas.de(|x| x == e);
            // O que fica longe da trama, se for grande, é uma área lisa pegada a ela.
            let longe = superficie.menos(&perto).abrir(0.35 * t.passo).conta() + superficies.areas[e as usize] - superficie.conta();
            let inteira = (longe as f64) < (3.0 * t.passo * t.passo).min(0.4 * area);
            let orla = superficie.menos(&superficie.erodir(0.9 * t.passo));
            for k in (0..superficie.v.len()).filter(|&k| superficie.v[k] && (inteira || zona.v[k] || perto.v[k] && orla.v[k])) {
                saida.por(j.x0 + (k % superficie.largura) as i32, j.y0 + (k / superficie.largura) as i32, true);
            }
        }
    }
    saida
}

#[cfg(test)]
mod testes {
    use mapcomposer_comum::mapa::Imagem;

    use super::*;

    /// Riscas horizontais cortadas por dois lados inclinados, como numa passagem.
    fn faixa(ate: impl Fn(i32) -> i32) -> Mascara {
        let mut m = Mascara::nova(120, 90, false);
        for y in (10..70).filter(|y| y % 6 < 5) {
            (70 - y / 2..ate(y)).for_each(|x| m.por(x, y, true));
        }
        m
    }

    #[test]
    fn uma_passagem_fica_com_quatro_cantos() {
        let cantos = quadrilatero(&faixa(|y| 110 - y / 2), Janela { x0: 0, y0: 0, x1: 120, y1: 90 }).unwrap();
        for certo in [[65.0, 10.0], [104.0, 10.0], [75.0, 68.0], [36.0, 68.0]] {
            assert!(cantos.iter().any(|&c| norma(menos(c, certo)) < 1.5), "{certo:?} em {cantos:?}");
        }
    }

    #[test]
    fn uma_passagem_em_l_guarda_a_forma() {
        let m = faixa(|y| if y < 20 { 118 } else { 78 - y / 2 });
        assert!(quadrilatero(&m, Janela { x0: 0, y0: 0, x1: 120, y1: 90 }).is_none());
    }

    #[test]
    fn uma_area_pequena_de_riscas_conta_se_as_riscas_forem_compridas() {
        // Três riscas, à distância das da vegetação 409 (20 px por milímetro).
        let achadas = |alturas: [i32; 3]| {
            let mut m = Mascara::nova(120, 120, false);
            for (k, altura) in alturas.into_iter().enumerate() {
                let x = 40 + (k as f64 * 4.2 * 2.0).round() as i32;
                (0..altura).for_each(|y| (0..3).for_each(|i| m.por(x + i, 40 + y, true)));
            }
            riscas(&m, &RISCAS_VERDES, 20.0).len()
        };
        assert_eq!(achadas([30, 26, 20]), 1);
        assert_eq!(achadas([12, 10, 8]), 0);
    }

    #[test]
    fn uma_risca_sozinha_conta_se_estiver_no_lugar_certo() {
        // Uma área com muitas riscas, a uma distância que não é a da norma, e longe dela duas riscas.
        let passo = 0.56 * 20.0;
        let mut m = Mascara::nova(1200, 200, false);
        let mut risca = |k: f64, y0: i32, y1: i32| {
            let x = (5.0 + k * passo).round() as i32;
            (y0..y1).for_each(|y| (0..3).for_each(|i| m.por(x + i, y, true)));
        };
        (0..40).for_each(|k| risca(f64::from(k), 20, 80));
        risca(90.0, 50, 90);
        risca(80.5, 50, 90);
        let achadas = riscas(&m, &RISCAS_VERDES, 20.0);
        assert_eq!(achadas.len(), 1);
        let zona = &achadas[0].1;
        let em = |k: f64| zona.em((6.0 + k * passo).round() as i32, 70) == Some(true);
        assert!(em(20.0) && em(90.0) && !em(80.5));
    }

    #[test]
    fn o_fundo_entre_as_riscas_fica_como_esta() {
        // Uma área branca com as riscas da vegetação 409, tão juntas que entre elas só há quatro píxeis lisos.
        let (l, a, passo) = (200, 200, 0.42 * 19.5);
        let rgb = (0..l * a).map(|k| {
            let (x, y) = (k % l, k / l);
            if !(60..140).contains(&x) || !(50..150).contains(&y) {
                return [255, 220, 160];
            }
            match (x as f64 - 60.0).rem_euclid(passo) {
                d if d < 1.0 => [172, 230, 191],
                d if d < 3.0 => [34, 181, 87],
                d if d < 4.0 => [172, 230, 191],
                _ => [255; 3],
            }
        }).collect();
        let (mut o, k) = Observada::nova(&Imagem { largura: l, altura: a, rgb }, 495.3);
        assert_eq!(k, 1);
        let nada = Mascara::nova(o.largura(), o.altura(), false);
        assert_eq!(extrair(&mut o, &nada).iter().map(|t| &*t.codigo).collect::<Vec<_>>(), ["409"]);
        for y in 53..147 {
            for x in 63..137 {
                assert_eq!(o.cores.em(x, y), Some(Cor::Branco), "em {x}, {y}");
            }
        }
    }
}
