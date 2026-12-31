//! Acerto fino do mapa reconhecido, com as ferramentas comuns às duas normas.

use crate::curvas::{comprimento, Anel, No, P};
use crate::imagem::{Imagem, Mascara};
use crate::omap::{Forma, Objeto};
use mapcomposer_comum::conferir::Norma;
use mapcomposer_comum::mapa::{self, Mapa, Peca};
use mapcomposer_comum::medida::{medir, por_simbolo};
use mapcomposer_comum::omap::{Ficheiro, Tipo};
use mapcomposer_comum::reler::{Ciclo, Leitor};
use mapcomposer_comum::rochas::Rochas;
use mapcomposer_comum::{geometria::{achatar, ao_segmento, Vertice}, omap};
use std::collections::{BTreeMap, HashMap, HashSet};
use xmltree::Element;

/// O que a conferência sabe da ISOM: símbolos parecidos e com que se desenha o que falta.
fn norma() -> Norma {
    Norma {
        familias: vec![vec!["101", "102", "103"], vec!["304", "305", "306"], vec!["109", "110"], vec!["504", "505", "506"]],
        com_pontos: vec![],
        tracejar_pelo_erro: true,
        trocos: vec![],
        lisos: vec!["101", "102", "103", "304", "305", "306", "601.3"],
        areas: vec!["410", "408", "406", "401", "403"],
        linhas: vec!["101", "103", "102"],
        pontos: vec!["109"],
        pedras: vec!["204", "205", "207", "207.1"],
        inteiros: vec![],
        contornados: vec![],
    }
}

/// Símbolos cujas marcas já ficaram no sítio certo.
const COM_MARCAS: [&str; 6] = ["510", "515", "516", "518", "108", "416"];

/// Tramas, muros, vedações e pontilhados têm a posição marcada à partida.
fn fixo(p: &Peca) -> bool {
    matches!(&*p.codigo, "407" | "409" | "307.1" | "308" | "310" | "709") || COM_MARCAS.contains(&&*p.codigo)
}

/// Uma linha fina e curta que parte da ponta de uma vedação é um bocado dela. Um caminho mais curto do que qualquer traço
/// de caminho, encostado a ela, é um dente que se leu duas vezes.
fn bocados_de_vedacao(m: &mut Mapa, perto: f64, curta: f64) -> usize {
    let Some(simbolo) = m.conjunto.por_codigo.get("516").cloned() else { return 0 };
    let pontas = |p: &Peca| [p.aneis[0][0].p(), p.aneis[0][p.aneis[0].len() - 1].p()];
    let dist = |a: P, b: P| (a[0] - b[0]).hypot(a[1] - b[1]);
    let vedacoes: Vec<P> = m.pecas.iter().flatten().filter(|p| &*p.codigo == "516").flat_map(|p| pontas(p)).collect();
    let bocados: Vec<usize> = (0..m.pecas.len()).filter(|&i| m.pecas[i].as_ref().is_some_and(|p| {
        let comprimento: f64 = achatar(&p.aneis[0]).windows(2).map(|s| dist(s[0], s[1])).sum();
        matches!(&*p.codigo, "501.2" | "520.1") && p.tipo == Tipo::Linha && comprimento < curta && comprimento > 0.4 * curta
            && pontas(p).iter().any(|&a| vedacoes.iter().any(|&b| dist(a, b) < perto))
    })).collect();
    let linhas: Vec<Vec<P>> = m.pecas.iter().flatten().filter(|p| &*p.codigo == "516").map(|p| achatar(&p.aneis[0])).collect();
    let dentes: Vec<usize> = (0..m.pecas.len()).filter(|&i| m.pecas[i].as_ref().is_some_and(|p| {
        let comprimento: f64 = achatar(&p.aneis[0]).windows(2).map(|s| dist(s[0], s[1])).sum();
        matches!(&*p.codigo, "504" | "505" | "506") && comprimento < 0.55 * curta
            && pontas(p).iter().any(|&a| linhas.iter().any(|l| l.windows(2).any(|s| ao_segmento(a, s[0], s[1]) < 0.6 * perto)))
    })).collect();
    dentes.iter().for_each(|&i| m.trocar(i, None));
    for &i in &bocados {
        let p = m.pecas[i].clone().unwrap();
        let nova = Peca::nova(&m.desenhador, "516".into(), simbolo.clone(), p.tipo, p.aneis.clone(), p.angulo);
        m.trocar(i, Some(nova));
    }
    bocados.len() + dentes.len()
}

/// Três traços pretos curtos que se encontram num ponto são uma vedação pequena, se dois seguem a direito e o terceiro é o
/// dente: 0,5 mm, a meio, a 60 graus e do lado em que o símbolo o desenha.
fn vedacoes_curtas(m: &mut Mapa, unidade: f64) -> usize {
    let Some(simbolo) = m.conjunto.por_codigo.get("516").cloned() else { return 0 };
    // Cada ponta com a linha a sair dela.
    let pontas: Vec<(usize, Vec<P>, f64)> = m.pecas.iter().enumerate().filter_map(|(i, p)| Some((i, p.as_ref()?)))
        .filter(|(_, p)| matches!(&*p.codigo, "501.2" | "520.1") && p.tipo == Tipo::Linha && p.aneis.len() == 1)
        .flat_map(|(i, p)| {
            let l = achatar(&p.aneis[0]);
            let c = comprimento(&l);
            [(i, l.clone(), c), (i, l.into_iter().rev().collect(), c)]
        }).filter(|(_, l, c)| l.len() > 1 && *c < 1.5 * unidade).collect();
    let rumo = |l: &[P]| {
        let b = l.iter().find(|q| (q[0] - l[0][0]).hypot(q[1] - l[0][1]) > 0.25 * unidade).unwrap_or(&l[l.len() - 1]);
        (b[1] - l[0][1]).atan2(b[0] - l[0][0]).to_degrees()
    };
    let mut novas: Vec<([usize; 3], Vec<P>, [P; 2])> = vec![];
    for (i, dente, c) in &pontas {
        let j = dente[0];
        let aqui: Vec<_> = pontas.iter().filter(|(k, l, _)| k != i && (l[0][0] - j[0]).hypot(l[0][1] - j[1]) < 0.2 * unidade).collect();
        let [a, b] = aqui[..] else { continue };
        for (a, b) in [(a, b), (b, a)] {
            let (reto, lado) = ((rumo(&a.1) - rumo(&b.1)).rem_euclid(360.0), (rumo(dente) - rumo(&b.1)).rem_euclid(360.0));
            if a.0 != b.0 && (a.2 - b.2).abs() < 0.35 * unidade && (0.3..0.6).contains(&(c / unidade)) && (155.0..205.0).contains(&reto) && (48.0..80.0).contains(&lado)
                && novas.iter().all(|(n, ..)| ![*i, a.0, b.0].iter().any(|k| n.contains(k))) {
                let linha = a.1[1..].iter().rev().chain([&j]).chain(&b.1[1..]).copied().collect();
                novas.push(([*i, a.0, b.0], linha, [j, dente[dente.len() - 1]]));
            }
        }
    }
    for (velhas, linha, [a, b]) in &novas {
        let anel = linha.iter().map(|&q| Vertice::em(q, 0)).collect();
        // A orla do dente também se lê como um bocado de curva.
        let orlas: Vec<usize> = m.pecas.iter().enumerate().filter(|(_, p)| p.as_ref().is_some_and(|p| *p.codigo == *"103"
            && achatar(&p.aneis[0]).iter().all(|&q| ao_segmento(q, *a, *b) < 0.15 * unidade))).map(|(i, _)| i).collect();
        velhas.iter().chain(&orlas).for_each(|&i| m.trocar(i, None));
        m.acrescentar(Peca::nova(&m.desenhador, "516".into(), simbolo.clone(), Tipo::Linha, vec![anel], 0.0));
    }
    novas.len()
}

/// Um ponto castanho sozinho em cima de uma curva é um canto dela.
fn pontos_nas_curvas(m: &mut Mapa, unidade: f64) -> usize {
    let linha = |p: &Peca| achatar(&p.aneis[0]);
    let curvas: Vec<Vec<P>> = m.pecas.iter().flatten().filter(|p| matches!(&*p.codigo, "101" | "102" | "103")).map(|p| linha(p)).collect();
    let sobras: Vec<usize> = m.pecas.iter().enumerate().filter(|(_, p)| p.as_ref().is_some_and(|p| *p.codigo == *"108" && {
        let l = linha(p);
        l.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f64>() < 0.2 * unidade
            && curvas.iter().flat_map(|c| c.windows(2)).any(|s| ao_segmento(l[0], s[0], s[1]) < 0.3 * unidade)
    })).map(|(i, _)| i).collect();
    sobras.iter().for_each(|&i| m.trocar(i, None));
    sobras.len()
}

/// Bocados de curva que a imagem mostra e o mapa não tem: uma linha com um píxel de largura não enche metade de nenhum deles
/// e perde-se na leitura. Segue-os píxel a píxel, na imagem original. Devolve os objetos novos.
fn curvas_que_faltam(m: &mut Mapa, unidade: f64) -> HashSet<usize> {
    let (w, h) = (m.imagem.largura, m.imagem.altura);
    let dist = |a: P, b: P| (a[0] - b[0]).hypot(a[1] - b[1]);
    // Castanho cheio, e castanho a que falta parte: também é a cor do pavimento, que só conta fora das zonas lisas.
    let cheio = |c: [u8; 3]| { let [r, g, b] = c.map(i32::from); r - b > 75 && r - g > 40 && g < 150 };
    let claro = |c: [u8; 3]| { let [r, g, b] = c.map(i32::from); r - b > 45 && r - g > 25 && g < 200 };
    let vizinhos = |p: usize, raio: i64| {
        let (x, y) = ((p % w) as i64, (p / w) as i64);
        (-raio..=raio).flat_map(move |b| (-raio..=raio).map(move |a| (x + a, y + b)))
            .filter(|&(x, y)| x >= 0 && y >= 0 && x < w as i64 && y < h as i64).map(|(x, y)| y as usize * w + x as usize)
    };
    let rgb = &m.imagem.rgb;
    let liso: Vec<bool> = (0..w * h).map(|p| claro(rgb[p]) && vizinhos(p, 1).filter(|&q| claro(rgb[q]) && !cheio(rgb[q])).count() >= 8).collect();
    // Uma mancha amarela pequena, feita só do castanho claro de uma linha, é essa linha mal lida.
    let manchas: Vec<usize> = m.pecas.iter().enumerate().filter(|(_, p)| p.as_ref().is_some_and(|p| *p.codigo == *"403" && p.caixa.tamanho() < 3.0 * unidade * unidade && {
        let [x0, y0, x1, y1] = p.caixa.0;
        let l = achatar(&p.aneis[0]);
        let dentro: Vec<usize> = (y0.max(0.0) as usize..=(y1 as usize).min(h - 1)).flat_map(|y| (x0.max(0.0) as usize..=(x1 as usize).min(w - 1)).map(move |x| (x, y)))
            .filter(|&(x, y)| crate::curvas::dentro([x as f64 + 0.5, y as f64 + 0.5], &l)).map(|(x, y)| y * w + x).collect();
        dentro.iter().filter(|&&q| claro(rgb[q]) || cheio(rgb[q])).count() * 2 > dentro.len()
    })).map(|(i, _)| i).collect();
    let mut manchadas = vec![false; w * h];
    for i in manchas {
        let [x0, y0, x1, y1] = m.pecas[i].as_ref().unwrap().caixa.0;
        for y in y0.max(0.0) as usize..=(y1 as usize).min(h - 1) {
            manchadas[y * w + x0.max(0.0) as usize..=y * w + (x1 as usize).min(w - 1)].fill(true);
        }
        m.trocar(i, None);
    }
    let rgb = &m.imagem.rgb;
    let desenho = m.desenhar();
    let falta: Vec<bool> = (0..w * h).map(|p| {
        (cheio(rgb[p]) || claro(rgb[p]) && !vizinhos(p, 1).any(|q| liso[q])) && !vizinhos(p, 1).any(|q| cheio(desenho.rgb[q]) || claro(desenho.rgb[q]))
    }).collect();
    // O caminho mais comprido de cada mancha: do píxel mais afastado de um qualquer até ao mais afastado desse.
    let longe = |de: usize| -> Vec<usize> {
        let mut antes = HashMap::from([(de, de)]);
        let mut fila = std::collections::VecDeque::from([de]);
        let mut fim = de;
        while let Some(p) = fila.pop_front() {
            fim = p;
            // Primeiro os vizinhos do lado, depois os das diagonais.
            let mut v: Vec<usize> = vizinhos(p, 1).filter(|&q| falta[q]).collect();
            v.sort_by_key(|&q| (q % w != p % w && q / w != p / w, !cheio(rgb[q])));
            for q in v {
                if let std::collections::hash_map::Entry::Vacant(e) = antes.entry(q) {
                    e.insert(p);
                    fila.push_back(q);
                }
            }
        }
        let mut l = vec![fim];
        while antes[&l[l.len() - 1]] != l[l.len() - 1] {
            l.push(antes[&l[l.len() - 1]]);
        }
        l
    };
    let curvas: Vec<(usize, f64, [P; 2])> = m.pecas.iter().enumerate().filter_map(|(i, p)| Some((i, p.as_ref()?)))
        .filter(|(_, p)| matches!(&*p.codigo, "101" | "102")).map(|(i, p)| {
            let l = achatar(&p.aneis[0]);
            (i, l.windows(2).map(|s| dist(s[0], s[1])).sum(), [l[0], l[l.len() - 1]])
        }).collect();
    let mut curtas = HashSet::new();
    let mut visto = vec![false; w * h];
    let mut novas: Vec<(std::sync::Arc<str>, Vec<P>)> = vec![];
    for p in (0..w * h).filter(|&p| falta[p]) {
        if visto[p] {
            continue;
        }
        let (mut mancha, mut k) = (vec![p], 0);
        visto[p] = true;
        while k < mancha.len() {
            for q in vizinhos(mancha[k], 1).filter(|&q| falta[q]) {
                if !std::mem::replace(&mut visto[q], true) {
                    mancha.push(q);
                }
            }
            k += 1;
        }
        let l = longe(longe(p)[0]);
        let tamanho = 1.0 + l.windows(2).map(|s| if s[0] % w != s[1] % w && s[0] / w != s[1] / w { 1.5 } else { 1.0 }).sum::<f64>();
        // Um píxel perdido não faz uma curva, e uma mancha larga também não é uma linha.
        let certa = mancha.iter().filter(|&&q| cheio(rgb[q])).count() >= 3 || mancha.iter().filter(|&&q| manchadas[q]).count() >= 4;
        if !certa || tamanho < 0.33 * unidade || mancha.len() > 3 * l.len() {
            continue;
        }
        let l: Vec<P> = l.iter().map(|&q| [(q % w) as f64 + 0.5, (q / w) as f64 + 0.5]).collect();
        // Ao lado da ponta de uma curva de nível, é o resto dela. Se a curva for muito curta, são ambas de uma auxiliar.
        let (inicio, fim) = (l[0], l[l.len() - 1]);
        let ao_lado = |ate: f64| curvas.iter().filter(move |c| c.2.iter().any(|&q| dist(q, inicio).min(dist(q, fim)) < ate * unidade));
        let codigo = ao_lado(0.35).find(|c| c.1 > 4.0 * unidade).map(|c| m.pecas[c.0].as_ref().unwrap().codigo.clone());
        if codigo.is_none() {
            curtas.extend(ao_lado(0.6).filter(|c| c.1 < 1.6 * unidade).map(|c| c.0));
        }
        novas.push((codigo.unwrap_or_else(|| "103".into()), l));
    }
    if let Some(auxiliar) = m.conjunto.por_codigo.get("103").cloned() {
        for i in curtas {
            let p = m.pecas[i].clone().unwrap();
            m.trocar(i, Some(Peca::nova(&m.desenhador, "103".into(), auxiliar.clone(), p.tipo, p.aneis.clone(), p.angulo)));
        }
    }
    let mut s = HashSet::new();
    for (codigo, l) in novas {
        let Some(simbolo) = m.conjunto.por_codigo.get(&*codigo).cloned() else { continue };
        let l: Vec<P> = crate::curvas::reamostrar(&l, 0.5).iter().map(|q| [q[0] * 2.0, q[1] * 2.0]).collect();
        let anel = crate::curvas::ajustar(&l, false, &crate::curvas::Ajuste { quina: 180.0, ..crate::linhas::EIXO });
        let anel = anel.iter().map(|n| Vertice::em([n.p[0] / 2.0, n.p[1] / 2.0], n.m)).collect();
        s.insert(m.acrescentar(Peca::nova(&m.desenhador, codigo, simbolo, Tipo::Linha, vec![anel], 0.0)));
    }
    s
}

/// Tira das curvas os bocados desenhados onde a imagem não tem castanho nem nada que as tape: sobre uma risca verde o erro não
/// conta, e uma ligação errada passava despercebida. Com `pontas`, corta também as que saltam para a linha do lado: só no fim,
/// que antes disso a ponta ainda pode estar por acertar. Devolve quantos tirou.
fn curvas_sem_tinta(m: &mut Mapa, unidade: f64, pontas: bool) -> usize {
    let (w, h) = (m.imagem.largura as i64, m.imagem.altura as i64);
    let dist = |a: P, b: P| (a[0] - b[0]).hypot(a[1] - b[1]);
    let (azul, verde) = if pontas { (45, 25) } else { (75, 28) };
    let tinta_em = |p: P, onde: &[(i64, i64)]| onde.iter().any(|(a, b)| {
        let (x, y) = (p[0].floor() as i64 + a, p[1].floor() as i64 + b);
        x >= 0 && y >= 0 && x < w && y < h && {
            let [r, g, b] = m.imagem.rgb[(y * w + x) as usize].map(i32::from);
            r - b > azul && r - g > verde || r.max(g).max(b) < 130 || b - r > 60
        }
    });
    let ha_tinta = |p: P| tinta_em(p, &[(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)]);
    let comprimento = |l: &[P]| l.windows(2).map(|s| dist(s[0], s[1])).sum::<f64>();
    let curvas: Vec<(usize, Vec<P>)> = m.pecas.iter().enumerate().filter_map(|(i, p)| Some((i, p.as_ref()?)))
        .filter(|(_, p)| matches!(&*p.codigo, "101" | "102")).map(|(i, p)| (i, crate::curvas::reamostrar(&achatar(&p.aneis[0]), 0.5))).collect();
    let mut tirados = 0;
    let (mut inteiras, mut cortadas) = (vec![], vec![]);
    for (i, l) in curvas {
        let mut ficam: Vec<Vec<P>> = vec![vec![]];
        let total = comprimento(&l);
        let (mut andado, mut n) = (0.0, 0);
        for bocado in l.chunk_by(|&a, &b| ha_tinta(a) == ha_tinta(b)) {
            let c = comprimento(bocado);
            // Junto à ponta de uma curva comprida basta uma falha pequena: é aí que ela salta para a linha do lado.
            let ponta = pontas && total > 4.0 * unidade && (andado < 1.35 * unidade || total - andado - c < 1.35 * unidade);
            // A falha toda, sem contar com a tinta que só está ao lado.
            let vazio = |q: &&P| !tinta_em(**q, &[(0, 0)]);
            let falha = (l[..n].iter().rev().take_while(vazio).count() + bocado.len() + l[n + bocado.len()..].iter().take_while(vazio).count()) as f64 * 0.5;
            n += bocado.len();
            if !ha_tinta(bocado[0]) && if ponta { bocado.len() > 1 && falha > 0.2 * unidade } else { c > 0.5 * unidade } {
                ficam.push(vec![]);
            } else {
                ficam.last_mut().unwrap().extend(bocado);
            }
            andado += c + 0.5;
        }
        if ficam.len() == 1 {
            inteiras.push(l);
        } else {
            tirados += ficam.len() - 1;
            cortadas.push((i, comprimento(&l), ficam));
        }
    }
    // O que sobra em cima de outra curva só lá estava para fazer a ligação. De duas iguais, fica a que já era mais comprida.
    cortadas.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut novas = vec![];
    for (i, _, mut ficam) in cortadas {
        let repetido = |b: &[P]| b.iter().filter(|&&p| inteiras.iter().flatten().any(|&q| dist(p, q) < 0.12 * unidade)).count() * 10 > b.len() * 6;
        ficam.retain(|b| b.len() > 2 && comprimento(b) > 0.3 * unidade && !repetido(b));
        inteiras.extend(ficam.iter().cloned());
        novas.push((i, ficam));
    }
    let auxiliar = m.conjunto.por_codigo.get("103").cloned();
    for (i, ficam) in novas {
        let p = m.pecas[i].clone().unwrap();
        m.trocar(i, None);
        for b in ficam {
            let curta = comprimento(&b) < 1.35 * unidade;
            // As tolerâncias do ajuste são para a imagem ampliada duas vezes.
            let b: Vec<P> = b.iter().map(|q| [q[0] * 2.0, q[1] * 2.0]).collect();
            let anel = crate::curvas::ajustar(&b, false, &crate::curvas::Ajuste { quina: 180.0, ..crate::linhas::EIXO });
            let anel = anel.iter().map(|n| Vertice::em([n.p[0] / 2.0, n.p[1] / 2.0], n.m)).collect();
            let nova = p.com_aneis(&m.desenhador, vec![anel]);
            // Um resto curto era a linha do lado: um traço de uma auxiliar.
            m.acrescentar(match &auxiliar {
                Some(a) if curta && pontas => Peca::nova(&m.desenhador, "103".into(), a.clone(), nova.tipo, nova.aneis, nova.angulo),
                _ => nova,
            });
        }
    }
    tirados
}

/// As áreas com trama só se acertam com o mapa inteiro à vista, e as linhas de norte também; um muro ou uma vedação, com
/// todas as marcas.
fn das_tramas(p: &Peca) -> bool {
    matches!(&*p.codigo, "402" | "402.1" | "404" | "404.1" | "407" | "409" | "307.1" | "308" | "310" | "709" | "601.1" | "601.3" | "510" | "515" | "516" | "518")
}

/// Os muros de terra arruinados só se deslocam: os traços já estão bem contados.
fn tracos_certos(p: &Peca) -> bool {
    fixo(p) || &*p.codigo == "106"
}

pub(crate) fn ler(o: omap::Objeto) -> Objeto {
    let anel = |a: &Vec<Vertice>| -> Anel { a.iter().map(|v| No { p: v.p(), m: v.marca }).collect() };
    let forma = match o.tipo {
        Tipo::Ponto => Forma::Ponto(o.aneis[0][0].p(), o.angulo),
        Tipo::Linha => Forma::Linha(anel(&o.aneis[0])),
        Tipo::Area => Forma::Area(o.aneis.iter().map(anel).collect()),
    };
    Objeto { codigo: o.codigo, forma }
}

pub(crate) fn escrever(o: Objeto) -> omap::Objeto {
    let anel = |a: &Anel| -> Vec<Vertice> { a.iter().map(|n| Vertice::em(n.p, n.m)).collect() };
    let (tipo, aneis, angulo) = match &o.forma {
        Forma::Ponto(p, g) => (Tipo::Ponto, vec![vec![Vertice::em(*p, 0)]], *g),
        Forma::Linha(a) => (Tipo::Linha, vec![anel(a)], 0.0),
        Forma::Area(a) => (Tipo::Area, a.iter().map(anel).collect(), 0.0),
    };
    omap::Objeto { codigo: o.codigo, tipo, aneis, angulo }
}

fn nome(passo: char) -> &'static str {
    match passo {
        'd' => "Ver como a imagem foi desenhada",
        's' => "Medir os símbolos",
        'c' => "Conferir os símbolos",
        'a' => "Tirar vértices a mais",
        'j' => "Ligar as linhas",
        'p' => "Afinar as posições",
        'k' => "Rever as rochas",
        't' => "Unir os traços das curvas auxiliares",
        'l' => "Tirar as linhas curtas de mais",
        'm' => "Sair dos patamares",
        'f' => "Acrescentar o que falta",
        'z' => "Reler as zonas problemáticas",
        'n' | 'N' => "Escolher como se desenha",
        'g' | 'q' | 'G' => "Pôr os vértices na grelha",
        _ => "Aproximar da imagem",
    }
}

/// Linhas da mesma cor que se confundem umas com as outras quando estão sobrepostas.
const FAMILIAS: [&[&str]; 3] = [&["101", "102", "103", "104"], &["501.2", "503", "504", "505", "506", "508", "520.1"], &["304", "305", "306"]];

/// O que se pode acrescentar onde a imagem mostra alguma coisa que o mapa não tem.
fn norma_do_que_falta() -> Norma {
    Norma {
        linhas: vec!["101", "103", "102", "504", "505", "506", "501.2", "305", "306"],
        pontos: vec!["109", "204", "205", "210.1", "112"],
        ..norma()
    }
}

/// Ajusta à imagem, já sem os pontos das malhas, os objetos do ficheiro; devolve também os símbolos com as medidas da imagem e o erro.
///
/// Nas `tramas` só contam as `linhas` que lhes passam por cima. Em `passos`, d descobre como a imagem foi feita, r é
/// acerto fino, z relê as zonas problemáticas com mais pormenor, s mede os símbolos, a alivia os vértices, c é conferência, j liga as curvas de nível
/// interrompidas e endireita as bifurcações, p é polimento e m desarruma os vértices e volta a acertá-los, para sair de
/// posições de que o acerto não sai sozinho, k explica de novo as rochas que se tocam, t une os traços da mesma curva auxiliar e
/// l tira as curvas de nível curtas de mais. `unidade` são os píxeis por
/// milímetro da norma. Nas imagens feitas no Windows, n desenha como ele (N deixa
/// de o fazer), g põe os vértices nos nós da grelha e G tira e junta os que for preciso (q é o mesmo, mais depressa). `comecar` recebe o número e o nome de cada um.
pub fn acertar(ficheiro: &str, imagem: &Imagem, (tramas, linhas): (&Mascara, &Mascara), pontos: &Mascara, malhas: &HashMap<String, (f64, Vec<P>)>, ppp: f64, unidade: f64, passos: &str, (ler_zona, ciclo): (&Leitor, &Ciclo), comecar: &dyn Fn(usize, &str)) -> Result<(Vec<Objeto>, Element, f64), String> {
    let mut f = Ficheiro::abrir(ficheiro)?;
    let i = mapa::Imagem { largura: imagem.w, altura: imagem.h, rgb: imagem.v.clone() };
    let fora: Vec<bool> = tramas.v.iter().map(|t| !t).collect();
    let conta: Vec<bool> = fora.iter().zip(&linhas.v).map(|(&f, &l)| f || l).collect();
    // Na medida os pontos não contam, nem a favor nem contra.
    let medida: Vec<bool> = fora.iter().zip(&pontos.v).map(|(&c, p)| c && !p).collect();
    let mut m = Mapa::novo(i, Some(conta.clone()), f.conjunto.clone(), &f.objetos(ppp), ppp)?;
    // As riscas da ISOM são finas e com muito branco entre elas: aqui a regra prende mais caminhos do que corrige.
    m.ver_preto_nas_tramas = false;
    // Os pontos do pântano estreito são grandes e já estão no sítio quando se mede.
    m.calibrar_riscos = true;
    m.pontos_das_tramas.clone_from(malhas);
    m.aprender_cores();
    for (n, p) in passos.chars().enumerate() {
        comecar(n, nome(p));
        match p {
            'r' => {
                m.refinar(1, None, &fixo);
            }
            'c' => {
                let (contas, mexidos) = m.conferir(&norma(), &tracos_certos);
                eprintln!("conferência: {contas:?}");
                m.refinar(1, Some(mexidos), &fixo);
            }
            's' => {
                for c in m.calibrar(&mut f, |c| matches!(c, "108" | "416")) {
                    eprintln!("  {} {}: {} -> {} ({:.0} píxeis)", c.codigo, c.medida, c.antes, c.depois, c.ganho);
                }
            }
            'a' => {
                let contar = |m: &Mapa| m.pecas.iter().flatten().flat_map(|p| &p.aneis).map(Vec::len).sum::<usize>();
                let antes = contar(&m);
                let mexidas = m.sem_repetidas(&norma().linhas);
                m.refinar(1, Some(mexidas), &fixo);
                eprintln!("  sobras: {}", m.tirar_sobras(&FAMILIAS, &fixo));
                m.aliviar(&norma().lisos, &tracos_certos);
                eprintln!("  vértices: {antes} -> {}", contar(&m));
            }
            'j' => {
                eprintln!("  linhas repetidas: {}, sobras: {}", m.sem_repetidas(&norma().linhas).len(), m.tirar_sobras(&FAMILIAS, &fixo));
                eprintln!("  curvas sem tinta: {}", curvas_sem_tinta(&mut m, unidade, false));
                eprintln!("  linhas ligadas: {}", m.juntar(&["101", "102"]));
                let mexidos = m.desembaracar(&["503", "504", "505", "506"]);
                eprintln!("  bifurcações: {} objetos", mexidos.len());
                m.refinar(1, Some(mexidos), &fixo);
            }
            'p' => {
                let antes = m.endireitar_pontas();
                m.polir(1, None, &fixo);
                eprintln!("  pontas viradas: {antes} e {}", m.endireitar_pontas());
            }
            'l' => {
                // O dobro da largura de uma curva de nível (0,14 mm), à escala do mapa.
                let (tiradas, prolongadas) = m.tirar_curtas(&["101", "102", "103"], 0.28 * unidade / m.mm);
                // As zonas relidas e o que se acrescentou deixam pontas novas.
                m.sem_repetidas(&norma().linhas);
                eprintln!("  vedações curtas: {}", vedacoes_curtas(&mut m, unidade));
                eprintln!("  bocados de vedação: {}", bocados_de_vedacao(&mut m, 0.35 * unidade, 1.5 * unidade));
                eprintln!("  curvas sem tinta: {}", curvas_sem_tinta(&mut m, unidade, true));
                let novas = curvas_que_faltam(&mut m, unidade);
                eprintln!("  curvas que faltavam: {}", novas.len());
                m.refinar(1, Some(novas), &fixo);
                eprintln!("  curvas ligadas: {} e {}", m.juntar(&["101", "102"]), m.juntar_ate(&["101", "102"], 6.0, 0.5));
                let curvas = (0..m.pecas.len()).filter(|&i| m.pecas[i].as_ref().is_some_and(|p| matches!(&*p.codigo, "101" | "102"))).collect();
                m.refinar(1, Some(curvas), &fixo);
                eprintln!("  pontos em cima de curvas: {}", pontos_nas_curvas(&mut m, unidade));
                eprintln!("  curvas sem tinta: {}", curvas_sem_tinta(&mut m, unidade, true));
                m.esticar_pontos("108", 0.03 * unidade / m.mm);
                eprintln!("  curtas de mais: {tiradas}, das quais {prolongadas} continuavam outra linha");
            }
            't' => {
                let mexidos = m.unir_tracos(&["103"]);
                eprintln!("  curvas auxiliares unidas: {}", mexidos.len());
                // Uma curva auxiliar é uma só linha: vale mais inteira, com uma falha um pouco fora do sítio, do que aos traços.
                let mexidos = m.unir_tracos_ate(&["103"], 0.9 * unidade, 0.3 * unidade, 0.06 * unidade * unidade);
                eprintln!("  unidas com mais folga: {}", mexidos.len());
            }
            'k' => {
                let mm = |v: f64| v * unidade / m.mm;
                // O preto vê-se bem por cima das tramas: aqui conta tudo.
                m.conta.fill(true);
                let contas = m.rever_rochas(&Rochas {
                    girar: &["208.1", "208.2"],
                    direitas: &["204", "205", "207", "207.1"],
                    falesias: &["201.3", "202"],
                    caminhos: &[("503", mm(3.0)), ("504", mm(3.0)), ("505", mm(2.0)), ("506", mm(1.0))],
                    continuam: &["501.2", "503", "504", "505", "506", "507", "508", "520.1", "513", "514", "515", "516", "518", "510"],
                    gigante: ("521", "206"),
                });
                eprintln!("  rochas: {contas:?}");
            }
            'm' => {
                eprintln!("  objetos mudados: {}", m.agitar(&fixo));
            }
            'd' => {
                for (fino, inteiros, nitidez, exatos) in m.reconhecer_desenho() {
                    eprintln!("  {fino} por {fino}, traços inteiros: {inteiros}, avivamento {:.3} {:.3}, {exatos:.1} % exatas", nitidez.lados, nitidez.cantos);
                }
                m.aprender_cores();
                // Nas imagens feitas no Windows, a pena dos traços finos não se distingue da de largura certa: as curvas
                // são muitos segmentos pequenos, e as diferenças entre eles anulam-se.
                m.engrossar_com_a_direcao(8);
            }
            'z' => {
                let (contas, novos) = m.reler(ler_zona, ciclo, &das_tramas);
                eprintln!("  zonas relidas: {}, melhoradas: {}, {:.0} píxeis; {} objetos novos", contas.zonas, contas.melhoradas, contas.ganho, novos.len());
                m.refinar(1, Some(novos), &fixo);
            }
            'f' => {
                let mexidos = m.completar(&norma_do_que_falta(), ciclo);
                let mut conta: BTreeMap<&str, usize> = BTreeMap::new();
                mexidos.iter().filter_map(|&i| m.pecas[i].as_ref()).for_each(|p| *conta.entry(&*p.codigo).or_default() += 1);
                eprintln!("  acrescentados ou abertos: {conta:?}");
            }
            'n' | 'N' => m.por_nos_nos(p == 'n'),
            'g' => {
                m.assentar(1, None, &fixo);
            }
            'q' | 'G' => {
                let (tirados, mexidos) = m.procurar_nos(p == 'q', &fixo);
                eprintln!("  {tirados} vértices retirados, {} objetos mudados", mexidos.len());
            }
            _ => return Err(format!("Passo desconhecido: {p}")),
        }
        m.conta.clone_from(&medida);
        eprintln!("{p}: {:.3}% sem tramas", medir(&m, &m.desenhar()).erro);
        m.conta.clone_from(&conta);
    }
    m.conta = medida;
    let desenho = m.desenhar();
    for (codigo, erro, n) in por_simbolo(&m, &desenho).into_iter().take(16) {
        eprintln!("  {codigo:6} {erro:.3} %  {n} objetos");
    }
    let erro = medir(&m, &desenho).erro;
    Ok((m.objetos().into_iter().map(ler).collect(), f.raiz().clone(), erro))
}

#[cfg(test)]
mod testes {
    use super::*;
    use mapcomposer_comum::simbolos::{Conjunto, Simbolo, SimboloLinha};
    use std::sync::Arc;

    const PPP: f64 = 300.0;
    const UNIDADE: f64 = PPP / 25.4;

    fn linha(codigo: &str, p: &[P]) -> omap::Objeto {
        omap::Objeto { codigo: codigo.into(), tipo: Tipo::Linha, aneis: vec![p.iter().map(|&p| Vertice::em(p, 0)).collect()], angulo: 0.0 }
    }

    /// O mapa com os objetos lidos, e a imagem que os certos dão.
    fn mapa(certos: &[omap::Objeto], lidos: &[omap::Objeto]) -> Mapa {
        let simbolo = |cor, largura| Arc::new(Simbolo::Linha(SimboloLinha { cor: Some(cor), largura, ..Default::default() }));
        let por_codigo = [("101", 1, 140.0), ("103", 1, 100.0), ("516", 0, 140.0), ("520.1", 0, 140.0)]
            .map(|(c, cor, l)| (c.to_string(), simbolo(cor, l))).into();
        let conjunto = Arc::new(Conjunto { por_codigo, cores: [(0, [0; 3]), (1, [190, 80, 10])].into(), nomes_das_cores: HashMap::new() });
        let branca = mapa::Imagem { largura: 120, altura: 90, rgb: vec![[255; 3]; 120 * 90] };
        let imagem = Mapa::novo(branca, None, conjunto.clone(), certos, PPP).unwrap().desenhar();
        Mapa::novo(imagem, None, conjunto, lidos, PPP).unwrap()
    }

    fn codigos(m: &Mapa) -> Vec<String> {
        m.objetos().into_iter().map(|o| o.codigo).collect()
    }

    #[test]
    fn uma_curva_que_falta_e_seguida_na_imagem() {
        let auxiliar = linha("103", &[[20.3, 20.3], [32.3, 24.3], [40.3, 34.3]]);
        let outra = linha("101", &[[10.0, 70.0], [100.0, 70.0]]);
        let mut m = mapa(&[auxiliar, outra.clone()], &[outra]);
        assert_eq!(curvas_que_faltam(&mut m, UNIDADE).len(), 1);
        assert_eq!(codigos(&m), ["101", "103"]);
        assert_eq!(curvas_que_faltam(&mut m, UNIDADE).len(), 0);
    }

    #[test]
    fn a_ponta_que_salta_para_a_linha_do_lado_e_cortada() {
        let certos = [linha("101", &[[10.0, 40.0], [70.0, 40.0]]), linha("103", &[[77.0, 40.0], [85.0, 40.0]])];
        let mut m = mapa(&certos, &[linha("101", &[[10.0, 40.0], [85.0, 40.0]])]);
        assert_eq!(curvas_sem_tinta(&mut m, UNIDADE, true), 1);
        assert_eq!(codigos(&m), ["101", "103"]);
    }

    #[test]
    fn tres_tracos_com_o_dente_do_lado_certo_sao_uma_vedacao() {
        let tracos = |dente: P| [[34.0, 40.0], [46.0, 40.0], dente].map(|q: P| linha("520.1", &[[40.0, 40.0], q]));
        let certo = tracos([43.0, 45.0]);
        let mut m = mapa(&certo, &certo);
        assert_eq!(vedacoes_curtas(&mut m, UNIDADE), 1);
        assert_eq!(codigos(&m), ["516"]);
        // A direito não é um dente: é um cruzamento.
        let cruz = tracos([40.0, 45.5]);
        assert_eq!(vedacoes_curtas(&mut mapa(&cruz, &cruz), UNIDADE), 0);
    }
}
