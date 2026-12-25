//! As áreas: cada píxel fica com uma cor, mesmo por baixo dos traços, e cada mancha dá um polígono.

use mapcomposer_comum::geometria::*;
use mapcomposer_comum::manchas::{Grelha, Mascara};
use mapcomposer_comum::omap::{Objeto, Tipo};
use mapcomposer_comum::vetor::{cruzamento, reta, vetorizar, Ajuste};
use rayon::prelude::*;

use super::cores::Cor::{self, *};
use super::tramas::{encostar, Manchas, Trama};
use super::vedacoes::Linha;
use crate::simbolos::{ABERTO_CLARO, CONTORNO_DA_AGUA, MURO_LISO};

/// Da cor impressa por cima para a de baixo, com o símbolo da área.
const ORDEM: [(Cor, &str); 25] = [
    (Roxo, "714"), (Edificio, "521"), (Cobertura, "522"), (Transito, "501.11"),
    (PavimentoComArvores, "501.3"), (PavimentoComPontos, "501.30"), (Pavimento, "501.5"), (Agua, "301.3"),
    (Azul, "301.1"), (AguaPouca, "302.1"), (Rocha, "214"), (Interdita, "520"), (VerdeEscuro, "411"), (Verde, "410"),
    (Verde60, "408"), (Verde30, "406"), (AbertoComArvores, "402"), (AbertoComArbustos, "402.1"), (TerrenoAberto, "401"),
    (TerrenoClaro, ABERTO_CLARO),
    (IrregularComArvores, "404"), (IrregularComArbustos, "404.1"), (Areia, "213"), (TerrenoIrregular, "403"), (Branco, "405"),
];

/// O símbolo com a mesma cor e sem a trama.
pub fn sem_trama(codigo: &str) -> &str {
    match codigo {
        "402" | "402.1" => "401",
        "404" | "404.1" | "213" => "403",
        "501.3" | "501.30" => "501.5",
        _ => codigo,
    }
}

/// Junta as tramas às superfícies. Devolve as que não têm cor própria: símbolo e polígonos.
pub fn juntar_tramas(superficies: &mut Grelha<Cor>, tramas: Vec<Trama>, mm: f64) -> Vec<(String, Vec<Anel>)> {
    let nada = Mascara::nova(superficies.largura, superficies.altura, false);
    let mut soltas = Vec::new();
    if tramas.is_empty() {
        return soltas;
    }
    let manchas = Manchas::de(superficies);
    for t in tramas {
        if let Some(cantos) = t.cantos {
            soltas.push((t.codigo, vec![cantos.iter().map(|&p| Vertice::em(p, 0)).collect()]));
            continue;
        }
        let zona = encostar(&t, &manchas);
        match ORDEM.iter().find(|o| t.fundo.is_some() && o.1 == t.codigo) {
            Some(&(cor, _)) => superficies.v.par_iter_mut().zip(&zona.v).filter(|(_, z)| **z).for_each(|(c, _)| *c = cor),
            None => {
                // O contorno não se vê: sabe-se só onde acabam as riscas ou os pontos, e tudo o que for mais pequeno
                // do que a distância entre eles é acaso.
                let ajuste = Ajuste { braco: (1.5 * t.passo).max(0.36 * mm), tolerancia: 0.45 * t.passo, angulo: 38.0, natural: false, eixo: false };
                let zona = zona.fechar(0.9 * t.passo).abrir(0.6 * t.passo);
                soltas.extend(poligonos(&zona, &nada, &nada, mm, &ajuste).into_iter().map(|p| (t.codigo.clone(), p)));
            }
        }
    }
    soltas
}

/// O traço preto à beira da água funda é o contorno dela, que não se pode passar, e não um muro liso.
pub fn contornos_da_agua(objetos: &mut [Objeto], superficies: &Grelha<Cor>, mm: f64) {
    objetos.par_iter_mut().filter(|o| o.tipo == Tipo::Linha && o.codigo == MURO_LISO).for_each(|o| {
        let linha = Linha::nova(o.aneis[0].clone());
        let n = (linha.total() / 2.0).ceil().max(4.0) as usize;
        let de_um_lado = (0..n).filter(|&k| {
            let (p, u) = linha.em(linha.total() * (k as f64 + 0.5) / n as f64);
            let agua = [0.3, -0.3].map(|d| superficies.perto(soma(p, vezes([-u[1], u[0]], d * mm))));
            agua.iter().filter(|c| matches!(c, Agua | Azul)).count() == 1
        }).count();
        if de_um_lado as f64 > 0.85 * n as f64 {
            o.codigo = CONTORNO_DA_AGUA.into();
        }
    });
}

/// As partes de uma tinta de traços que são áreas. O que é estreito é um traço.
fn largas(tinta: &Mascara, cores: &Grelha<Cor>, cor: Cor, mm: f64) -> Mascara {
    if cor != Verde {
        return tinta.abrir(0.25 * mm).dilatar(1.5).e(tinta);
    }
    // Uma sebe com uma vedação ou uma curva de nível a meio só é larga se se juntarem os dois lados.
    let traco = cores.de(|c| matches!(c, Preto | Castanho));
    let ponte = tinta.dilatar(0.14 * mm).e(&traco).ou(tinta);
    let nucleo = ponte.abrir(0.25 * mm);
    let (etiquetas, manchas) = tinta.abrir(0.12 * mm).manchas(false);
    let mut dentro = vec![0usize; manchas.len() + 1];
    etiquetas.v.iter().zip(&nucleo.v).filter(|(_, n)| **n).for_each(|(e, _)| dentro[*e as usize] += 1);
    let partes = etiquetas.de(|e| e > 0 && dentro[e as usize] as f64 > 0.5 * manchas[e as usize - 1].area as f64);
    partes.ou(&nucleo).dilatar(1.5).e(tinta)
}

/// A cor da área em cada píxel. `escondido`: onde há símbolos que não deixam ver a área.
pub fn mapa_de_areas(cores: &Grelha<Cor>, escondido: &Mascara, mm: f64) -> Grelha<Cor> {
    let mut mapa = Grelha::nova(cores.largura, cores.altura, Preto);
    // Do que fica quase todo debaixo de um símbolo só se veem bocadinhos.
    let junto = escondido.dilatar(2.0);
    let preto = cores.de(|c| c == Preto);
    let traco = cores.de(|c| matches!(c, Preto | Castanho));
    let partes: Vec<Mascara> = ORDEM.par_iter().map(|&(cor, _)| {
        let mut m = cores.com(escondido, |c, e| c == cor && !e);
        if cor.de_traco() {
            m = largas(&m, cores, cor, mm);
        }
        // Os meios-tons entre duas cores fazem fios com um ou dois píxeis.
        let m = if cor.de_traco() { m.abrir(0.06 * mm) } else { m.abrir(0.06 * mm).ou(&m.e(&junto)) };
        let minimo = mm * mm * match cor {
            Edificio | Cobertura | Interdita => 0.05,
            Branco => 0.08,
            Roxo => 0.03, // o contorno grosso pode ocupar quase tudo
            Rocha => 0.4,
            _ => 0.12,
        };
        let (etiquetas, manchas) = m.manchas(false);
        // Um passeio com um caminho tracejado ao meio fica em bocados: contam juntos. Os cinzentos dos
        // edifícios e o branco também aparecem nas beiras dos traços pretos.
        let aos_bocados = !matches!(cor, Edificio | Cobertura | Branco);
        let (grupos, _) = m.dilatar(0.14 * mm).e(&traco).ou(&m).manchas(false);
        let mut do_grupo = vec![0usize; grupos.v.iter().max().map_or(0, |&g| g as usize) + 1];
        let mut grupo_de = vec![0usize; manchas.len() + 1];
        for ((&e, &g), _) in etiquetas.v.iter().zip(&grupos.v).zip(&m.v).filter(|(_, m)| **m) {
            grupo_de[e as usize] = g as usize;
            do_grupo[g as usize] += 1;
        }
        let mut a_vista = vec![0usize; manchas.len() + 1];
        etiquetas.v.iter().zip(&junto.v).filter(|(_, j)| **j).for_each(|(e, _)| a_vista[*e as usize] += 1);
        let fica: Vec<bool> = std::iter::once(false).chain(manchas.iter().map(|m| {
            let minimo = if a_vista[m.etiqueta as usize] > 2 { 0.012 * mm * mm } else { minimo };
            m.area as f64 >= minimo || aos_bocados && m.area as f64 >= 0.02 * mm * mm && do_grupo[grupo_de[m.etiqueta as usize]] as f64 >= minimo
        })).collect();
        etiquetas.de(|e| fica[e as usize])
    }).collect();
    for (m, (cor, _)) in partes.iter().zip(ORDEM) {
        mapa.v.par_iter_mut().zip(&m.v).filter(|(_, m)| **m).for_each(|(c, _)| *c = cor);
    }
    let falta = mapa.de(|c| c == Preto);
    if falta.v.iter().all(|&f| f) { mapa.de(|_| Branco) } else { preencher(&mapa, &falta, &preto.ou(escondido)) }
}

/// Dá a cada píxel em falta a cor da área mais próxima, sem passar para o outro lado de um traço preto: uma tira
/// estreita ao longo de um edifício é do que continua para lá dela, e não do edifício.
fn preencher(mapa: &Grelha<Cor>, falta: &Mascara, preto: &Mascara) -> Grelha<Cor> {
    let l = mapa.largura;
    let (_, origem) = falta.distancias();
    let (lados, manchas) = preto.nao().manchas(true);
    // Os lados em que há píxeis cuja área mais próxima fica do outro lado do traço, e os que têm alguma área.
    let mut trocados = vec![0usize; manchas.len() + 1];
    let mut com_area = vec![false; manchas.len() + 1];
    for (k, &lado) in lados.v.iter().enumerate().filter(|(_, l)| **l > 0) {
        let lado = lado as usize;
        com_area[lado] |= !falta.v[k];
        trocados[lado] += usize::from(lados.v[origem[k] as usize] as usize != lado);
    }
    let mut saida = mapa.clone();
    saida.v.par_iter_mut().zip(&origem).for_each(|(c, &o)| *c = mapa.v[o as usize]);
    let quais: Vec<_> = manchas.iter().filter(|m| com_area[m.etiqueta as usize] && trocados[m.etiqueta as usize] > 0).collect();
    let certos: Vec<(usize, Cor)> = quais.par_iter().flat_map_iter(|m| {
        let j = m.janela;
        let lado = lados.recortar(j).de(|e| e == m.etiqueta);
        let (_, perto) = lado.com(&falta.recortar(j), |dentro, falta| !dentro || falta).distancias();
        let global = move |k: usize| (j.y0 as usize + k / j.largura()) * l + j.x0 as usize + k % j.largura();
        lado.v.into_iter().enumerate().filter(|(_, dentro)| *dentro).map(|(k, _)| (global(k), mapa.v[global(perto[k] as usize)])).collect::<Vec<_>>()
    }).collect();
    certos.into_iter().for_each(|(k, c)| saida.v[k] = c);
    saida
}

/// Os polígonos, de baixo para cima: símbolo e anéis, com o de fora primeiro.
pub fn extrair_areas(mapa: &Grelha<Cor>, cores: &Grelha<Cor>, escondido: &Mascara, apagado: &Mascara, mm: f64) -> Vec<(&'static str, Vec<Anel>)> {
    let ajuste = Ajuste { braco: 0.36 * mm, tolerancia: 0.045 * mm, angulo: 38.0, natural: false, eixo: false };
    // As cores de baixo continuam um pouco por baixo das de cima, para não ficarem frestas.
    let mut acima = Grelha::nova(mapa.largura, mapa.altura, false);
    // O contorno roxo vê-se: a área não continua por baixo do muro que tiver ao lado.
    let roxo = cores.de(|c| matches!(c, Roxo | RoxoEscuro)).fechar(0.3 * mm);
    let mascaras: Vec<Mascara> = ORDEM.iter().map(|&(cor, _)| {
        let propria = mapa.de(|c| c == cor);
        // As que têm contorno acabam no limite certo: ele também se desenharia por cima das outras.
        let inteira = if cor == Roxo {
            propria.e(&roxo)
        } else if matches!(cor, Branco | Edificio | Cobertura) { propria.clone() } else { propria.ou(&propria.dilatar(0.15 * mm).e(&acima)) };
        acima = acima.ou(&propria);
        inteira
    }).collect();
    mascaras.par_iter().zip(ORDEM).rev().flat_map_iter(|(m, (cor, codigo))| {
        let natural = matches!(cor, Agua | Azul | AguaPouca | Rocha | VerdeEscuro | Verde | Verde60 | Verde30 | Branco);
        poligonos(m, escondido, apagado, mm, &Ajuste { natural, ..ajuste }).into_iter().map(move |p| (codigo, p))
    }).collect()
}

fn poligonos(mascara: &Mascara, escondido: &Mascara, apagado: &Mascara, mm: f64, ajuste: &Ajuste) -> Vec<Vec<Anel>> {
    let limpa = mascara.tapar(|b| (b.area as f64) < 0.05 * mm * mm);
    let (_, manchas) = limpa.manchas(false);
    let etiquetas = limpa.manchas(false).0;
    manchas.par_iter().filter(|m| m.area as f64 >= 0.05 * mm * mm).filter_map(|m| {
        let j = m.janela;
        let forma = etiquetas.recortar(j).de(|e| e == m.etiqueta);
        let mut aneis: Vec<(f64, Anel)> = forma.contornos().iter().map(|c| {
            let pontos: Vec<Ponto> = c.iter().map(|p| [p[0] + j.x0 as f64, p[1] + j.y0 as f64]).collect();
            let pontos = continuar_por_baixo(saltar(pontos, apagado, mm), escondido, mm);
            (area(&pontos).abs(), vetorizar(&pontos, true, ajuste))
        }).filter(|(a, anel)| *a > 0.03 * mm * mm && vertices(anel).len() >= if anel.iter().any(|v| v.curvo()) { 2 } else { 3 }).collect();
        aneis.sort_by(|a, b| b.0.total_cmp(&a.0));
        (!aneis.is_empty()).then(|| aneis.into_iter().map(|a| a.1).collect())
    }).collect()
}

/// Entre as riscas de uma trama, o contorno vai a direito de uma parte à vista à seguinte.
fn saltar(mut p: Vec<Ponto>, apagado: &Mascara, mm: f64) -> Vec<Ponto> {
    let tapado = |q: Ponto| apagado.em(q[0].round() as i32, q[1].round() as i32).unwrap_or(false);
    let Some(inicio) = p.iter().position(|&q| !tapado(q)) else { return p };
    p.rotate_left(inicio);
    let (mut saida, mut k) = (Vec::with_capacity(p.len()), 0);
    while k < p.len() {
        let fim = (k..p.len()).find(|&i| !tapado(p[i])).unwrap_or(p.len());
        if fim > k && norma(menos(p[fim % p.len()], p[k])) < 0.6 * mm {
            saida.extend(a_direito(p[k - 1], p[fim % p.len()]));
        } else {
            saida.extend(&p[k..fim]);
        }
        saida.extend(p.get(fim));
        k = fim + 1;
    }
    saida
}

/// Onde uma árvore tapa o contorno, os lados que se veem continuam a direito até se cruzarem.
fn continuar_por_baixo(mut p: Vec<Ponto>, escondido: &Mascara, mm: f64) -> Vec<Ponto> {
    let tapado = |q: Ponto| escondido.em(q[0].round() as i32, q[1].round() as i32).unwrap_or(false);
    let n = p.len();
    // Começa-se num ponto à vista, para nenhum troço tapado passar pelo fim da lista.
    let Some(inicio) = (0..n).find(|&k| !tapado(p[k]) && tapado(p[(k + n - 1) % n])) else { return p };
    p.rotate_left(inicio);
    let mut trocos: Vec<(usize, usize)> = Vec::new();
    for (k, &q) in p.iter().enumerate() {
        if tapado(q) {
            match trocos.last_mut() {
                // Um ponto ou dois à vista entre dois troços não chegam para saber a direção.
                Some(t) if k - t.1 <= (0.12 * mm) as usize + 1 => t.1 = k + 1,
                _ => trocos.push((k, k + 1)),
            }
        }
    }
    let braco = (0.5 * mm) as usize;
    let mut saida: Vec<Ponto> = Vec::with_capacity(n);
    let mut feito = 0;
    for (i, &(a, b)) in trocos.iter().enumerate() {
        saida.extend(&p[feito..a]);
        feito = b;
        let antes = &p[if i > 0 { trocos[i - 1].1 } else { 0 }.max(a.saturating_sub(braco))..a];
        let depois = &p[b..trocos.get(i + 1).map_or(n, |t| t.0).min(b + braco)];
        let lado = |q: &[Ponto]| (q.len() >= 4).then(|| reta(q)).filter(|r| r.2 < 1.2).map(|r| (r.0, r.1));
        let (Some(r), Some(s)) = (lado(antes), lado(depois)) else {
            saida.extend(&p[a..b]);
            continue;
        };
        let (de, ate) = (antes[antes.len() - 1], depois[0]);
        let coberto = |q: Ponto| (-2..=2).any(|dy| (-2..=2).any(|dx| escondido.em(q[0].round() as i32 + dx, q[1].round() as i32 + dy).unwrap_or(true)));
        let quina = cruzamento(r, s).filter(|&x| {
            escalar(menos(x, de), r.1) > -1.5 && escalar(menos(ate, x), s.1) > -1.5 && coberto(x)
                && a_direito(de, x).chain(a_direito(x, ate)).all(coberto)
        });
        // Sem cruzamento à vista, só se vai a direito se os dois lados forem o mesmo.
        let mesmo = escalar(r.1, s.1) > 0.97 && escalar(unitario(menos(ate, de)), r.1) > 0.97;
        match quina {
            Some(x) => [(de, x), (x, ate)].into_iter().for_each(|(p, q)| saida.extend(a_direito(p, q))),
            None if mesmo => saida.extend(a_direito(de, ate)),
            None => saida.extend(&p[a..b]),
        }
    }
    saida.extend(&p[feito..]);
    saida
}

/// Pontos de p a q, sem os extremos, a um píxel uns dos outros.
fn a_direito(p: Ponto, q: Ponto) -> impl Iterator<Item = Ponto> {
    let n = norma(menos(q, p)).round().max(1.0) as usize;
    (1..n).map(move |k| soma(p, vezes(menos(q, p), k as f64 / n as f64)))
}

fn area(p: &[Ponto]) -> f64 {
    (0..p.len()).map(|i| { let q = p[(i + 1) % p.len()]; p[i][0] * q[1] - q[0] * p[i][1] }).sum::<f64>() / 2.0
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn uma_tira_ao_longo_de_um_edificio_nao_e_do_edificio() {
        // Um edifício, o contorno preto e, para lá dele, um canal branco com uma parte tão estreita que se perdeu.
        let mut mapa = Grelha::nova(40, 60, Preto);
        let mut preto = Mascara::nova(40, 60, false);
        for y in 0..60 {
            (0..15).for_each(|x| mapa.por(x, y, Edificio));
            (15..18).for_each(|x| preto.por(x, y, true));
            (24..40).for_each(|x| preto.por(x, y, true));
        }
        (45..60).for_each(|y| (18..24).for_each(|x| mapa.por(x, y, Branco)));
        let cheio = preencher(&mapa, &mapa.de(|c| c == Preto), &preto);
        assert_eq!(cheio.em(19, 5), Some(Branco));
        assert_eq!(cheio.em(15, 5), Some(Edificio));
        assert_eq!(cheio.em(5, 5), Some(Edificio));
    }

    #[test]
    fn so_o_traco_a_beira_da_agua_e_contorno_dela() {
        const MM: f64 = 20.0;
        let mut mapa = Grelha::nova(200, 100, Pavimento);
        (0..100).for_each(|y| (0..50).for_each(|x| mapa.por(x, y, Agua)));
        // A margem, um muro que entra pela água a meio e outro longe dela.
        let mut objetos: Vec<Objeto> = [[[50.0, 0.0], [50.0, 90.0]], [[20.0, 40.0], [90.0, 40.0]], [[90.0, 0.0], [90.0, 90.0]]].iter().map(|l| Objeto {
            codigo: MURO_LISO.into(), tipo: Tipo::Linha, aneis: vec![l.map(|p| Vertice::em(p, 0)).to_vec()], angulo: 0.0,
        }).collect();
        contornos_da_agua(&mut objetos, &mapa, MM);
        assert_eq!(objetos.iter().map(|o| o.codigo.as_str()).collect::<Vec<_>>(), [CONTORNO_DA_AGUA, MURO_LISO, MURO_LISO]);
    }
}
