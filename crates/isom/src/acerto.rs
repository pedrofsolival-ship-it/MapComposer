//! Acerto fino do mapa reconhecido, com as ferramentas comuns às duas normas.

use crate::curvas::{Anel, No, P};
use crate::imagem::{Imagem, Mascara};
use crate::omap::{Forma, Objeto};
use mapcomposer_comum::conferir::Norma;
use mapcomposer_comum::mapa::{self, Mapa, Peca};
use mapcomposer_comum::medida::{medir, por_simbolo};
use mapcomposer_comum::omap::{Ficheiro, Tipo};
use mapcomposer_comum::reler::{Ciclo, Leitor};
use mapcomposer_comum::rochas::Rochas;
use mapcomposer_comum::{geometria::{achatar, ao_segmento, Vertice}, omap};
use std::collections::{BTreeMap, HashMap};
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

/// Tira das curvas os bocados desenhados onde a imagem não tem castanho nem nada que as tape: sobre uma risca verde o erro não
/// conta, e uma ligação errada passava despercebida. Devolve quantos tirou.
fn curvas_sem_tinta(m: &mut Mapa, unidade: f64) -> usize {
    let (w, h) = (m.imagem.largura as i64, m.imagem.altura as i64);
    let dist = |a: P, b: P| (a[0] - b[0]).hypot(a[1] - b[1]);
    let ha_tinta = |p: P| [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(a, b)| {
        let (x, y) = (p[0].floor() as i64 + a, p[1].floor() as i64 + b);
        x >= 0 && y >= 0 && x < w && y < h && {
            let [r, g, b] = m.imagem.rgb[(y * w + x) as usize].map(i32::from);
            r - b > 75 && r - g > 28 || r.max(g).max(b) < 130 || b - r > 60
        }
    });
    let comprimento = |l: &[P]| l.windows(2).map(|s| dist(s[0], s[1])).sum::<f64>();
    let curvas: Vec<(usize, Vec<P>)> = m.pecas.iter().enumerate().filter_map(|(i, p)| Some((i, p.as_ref()?)))
        .filter(|(_, p)| matches!(&*p.codigo, "101" | "102")).map(|(i, p)| (i, crate::curvas::reamostrar(&achatar(&p.aneis[0]), 0.5))).collect();
    let mut tirados = 0;
    let (mut inteiras, mut cortadas) = (vec![], vec![]);
    for (i, l) in curvas {
        let mut ficam: Vec<Vec<P>> = vec![vec![]];
        for bocado in l.chunk_by(|&a, &b| ha_tinta(a) == ha_tinta(b)) {
            if !ha_tinta(bocado[0]) && comprimento(bocado) > 0.5 * unidade {
                ficam.push(vec![]);
            } else {
                ficam.last_mut().unwrap().extend(bocado);
            }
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
    for (i, ficam) in novas {
        let p = m.pecas[i].clone().unwrap();
        m.trocar(i, None);
        for b in ficam {
            // As tolerâncias do ajuste são para a imagem ampliada duas vezes.
            let b: Vec<P> = b.iter().map(|q| [q[0] * 2.0, q[1] * 2.0]).collect();
            let anel = crate::curvas::ajustar(&b, false, &crate::curvas::Ajuste { quina: 180.0, ..crate::linhas::EIXO });
            let anel = anel.iter().map(|n| Vertice::em([n.p[0] / 2.0, n.p[1] / 2.0], n.m)).collect();
            m.acrescentar(p.com_aneis(&m.desenhador, vec![anel]));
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
                eprintln!("  curvas sem tinta: {}", curvas_sem_tinta(&mut m, unidade));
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
                eprintln!("  bocados de vedação: {}", bocados_de_vedacao(&mut m, 0.35 * unidade, 1.5 * unidade));
                eprintln!("  curvas sem tinta: {}", curvas_sem_tinta(&mut m, unidade));
                eprintln!("  curvas ligadas: {} e {}", m.juntar(&["101", "102"]), m.juntar_ate(&["101", "102"], 6.0, 0.5));
                let curvas = (0..m.pecas.len()).filter(|&i| m.pecas[i].as_ref().is_some_and(|p| matches!(&*p.codigo, "101" | "102"))).collect();
                m.refinar(1, Some(curvas), &fixo);
                eprintln!("  pontos em cima de curvas: {}", pontos_nas_curvas(&mut m, unidade));
                eprintln!("  curvas sem tinta: {}", curvas_sem_tinta(&mut m, unidade));
                m.esticar_pontos("108", 0.03 * unidade / m.mm);
                eprintln!("  curtas de mais: {tiradas}, das quais {prolongadas} continuavam outra linha");
            }
            't' => {
                let mexidos = m.unir_tracos(&["103"]);
                eprintln!("  curvas auxiliares unidas: {}", mexidos.len());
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
