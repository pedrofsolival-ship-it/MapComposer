//! Que símbolo tem cada traço.

use mapcomposer_comum::escolha::Molde;
use mapcomposer_comum::geometria::*;
use mapcomposer_comum::manchas::{Grelha, Mascara};
use mapcomposer_comum::mapa::{Mapa, Peca, Rgb};
use mapcomposer_comum::omap::{Ficheiro, Objeto, Resultado, Tipo};
use mapcomposer_comum::simbolos::Simbolo;
use mapcomposer_comum::vetor::{vetorizar, Ajuste};
use rayon::prelude::*;

use super::blocos::{self, Bloco, Pontilhado};
use super::cores::Cor;
use super::escadas;
use super::taludes;
use super::tracos::{continuar, mediana, tracar, Traco};
use super::Observada;
use crate::simbolos::{espacar, BORDO_DE_CAMINHO, MURALHA, MURO_LISO, TALUDE_SEM_RISCOS};

/// Símbolos de linha com pontos ou riscos, e até onde estes chegam, em mm.
const COM_RISCOS: [(&str, f64); 6] = [("513.1", 0.42), ("513.2", 0.42), ("518", 0.85), ("516", 0.7), ("201", 0.8), ("202.1", 0.7)];

/// Os píxeis de uma tinta e que parte de cada um está pintada.
struct Pintura {
    mascara: Mascara,
    cobertura: Grelha<f32>,
}

impl Pintura {
    fn de(o: &Observada, superficies: &Grelha<Cor>, tinta: Cor) -> Self {
        let t = o.paleta.de(tinta);
        let cobertura = o.rgb.com(superficies, |c, s| {
            let f = o.paleta.de(s);
            let v = [0, 1, 2].map(|e| t[e] - f[e]);
            let n = v.iter().map(|v| v * v).sum::<f32>().max(1.0);
            let parte = ((0..3).map(|e| (c[e] - f[e]) * v[e]).sum::<f32>() / n).clamp(0.0, 1.0);
            let resto = (0..3).map(|e| (c[e] - f[e] - parte * v[e]).abs()).fold(0.0, f32::max);
            parte * ((70.0 - resto) / 30.0).clamp(0.0, 1.0)
        });
        // O meio de um traço muito fino pode não chegar a metade: segue-se a linha mais carregada.
        let certos = o.cores.com(&cobertura, |c, p| c == tinta && p > 0.4);
        let (l, a) = (o.largura(), o.altura());
        let fracos = Grelha { largura: l, altura: a, v: (0..l * a).into_par_iter().map(|k| {
            let (x, y, p) = ((k % l) as i32, (k / l) as i32, cobertura.v[k]);
            p > 0.34 && [(1, 0), (0, 1), (1, 1), (1, -1)].iter().any(|&(dx, dy)| {
                let em = |d: i32| cobertura.em(x + d * dx, y + d * dy).unwrap_or(0.0);
                p >= em(1) && p >= em(-1) && p > em(2) + 0.1 && p > em(-2) + 0.1
            })
        }).collect() };
        let juntos = certos.ou(&fracos);
        let (etiquetas, manchas) = juntos.manchas(true);
        let mut tem = vec![0usize; manchas.len() + 1];
        etiquetas.v.iter().zip(&certos.v).filter(|(_, c)| **c).for_each(|(e, _)| tem[*e as usize] += 1);
        Pintura { mascara: etiquetas.de(|e| e > 0 && tem[e as usize] >= 3), cobertura }
    }
}

/// Pontos contados ao longo de um muro, em píxeis a partir do início do traço.
struct PontosDoMuro {
    pontos: Vec<f64>,
    /// 1 se estão à direita, −1 à esquerda, 0 dos dois lados.
    lado: f64,
    /// Distâncias do símbolo: entre pontos, e do primeiro à ponta.
    passo: f64,
    fim: f64,
    caminho: Vec<f64>,
    /// Tinta à direita e à esquerda em cada píxel do traço.
    lados: Vec<[bool; 2]>,
}

struct Procura<'a> {
    o: &'a Observada,
    mm: f64,
    ajuste: Ajuste,
}

fn escuro(c: &Rgb) -> bool {
    c[0].max(c[1]).max(c[2]) < 90.0
}

/// Junta ao mapa os traços de todas as tintas, dos de cima para os de baixo.
pub fn acrescentar(o: &Observada, superficies: &Grelha<Cor>, mapa: &mut Mapa, ficheiro: &mut Ficheiro) -> Resultado<()> {
    let mm = o.mm;
    let p = Procura { o, mm, ajuste: Ajuste { braco: 0.36 * mm, tolerancia: 0.045 * mm, angulo: 38.0, natural: false } };
    let preto = Pintura::de(o, superficies, Cor::Preto);
    escadas::acrescentar(&preto.mascara, mapa, mm, ficheiro)?;
    p.campos_de_blocos(&preto, mapa);
    p.grossos(&preto, mapa);
    p.finos(&preto, mapa, ficheiro);
    p.castanhos(superficies, mapa, ficheiro);
    p.azuis(superficies, mapa);
    Ok(())
}

impl Procura<'_> {
    fn linha(&self, t: &Traco) -> Anel {
        let mut anel = vetorizar(&t.pontos, t.fechado, &self.ajuste);
        if t.fechado {
            let primeiro = Vertice::em(anel[0].p(), 0);
            anel.push(primeiro);
        }
        anel
    }

    /// Uma hipótese por símbolo; os que têm lados, também com a linha ao contrário.
    fn hipoteses(&self, mapa: &Mapa, t: &Traco, codigos: &[&str]) -> Vec<Peca> {
        let direita = self.linha(t);
        // As curvas de nível raramente têm quinas: experimenta-se também sem nenhuma.
        let sem_quinas = Procura { ajuste: Ajuste { angulo: 181.0, tolerancia: 0.5 * self.ajuste.tolerancia, ..self.ajuste }, ..*self }.linha(t);
        let natural = Procura { ajuste: Ajuste { natural: true, ..self.ajuste }, ..*self }.linha(t);
        let mut contrario = t.clone();
        contrario.inverter();
        let esquerda = self.linha(&contrario);
        // De que lado estão os meios pontos, quando se conseguem contar.
        let meios = codigos.contains(&"513.2").then(|| self.pontos_do_muro(mapa, t, "513.2")).flatten().map(|m| m.lado);
        codigos.iter().flat_map(|&codigo| {
            let dois = !matches!(codigo, "513.1" | "104.9") && (COM_RISCOS.iter().any(|c| c.0 == codigo) || codigo == "104");
            let nivel = matches!(codigo, "101" | "102" | "103");
            let (curva, menos_quinas) = (nivel && sem_quinas.len() != direita.len(), nivel && natural != direita);
            [Some((&direita, 1.0)), dois.then_some((&esquerda, -1.0)), curva.then_some((&sem_quinas, 1.0)), menos_quinas.then_some((&natural, 1.0))]
                .into_iter().flatten().map(move |(a, sentido)| (codigo, a.clone(), sentido))
        }).filter_map(|(codigo, anel, sentido)| {
            let peca = mapa.peca_de(Objeto { codigo: codigo.into(), tipo: Tipo::Linha, aneis: vec![anel], angulo: 0.0 }).ok()?;
            Some((peca, sentido))
        }).filter(|(p, sentido)| {
            // Os pontos e os riscos têm de ficar do lado em que se vê mais tinta.
            let Simbolo::Linha(s) = &*p.simbolo else { return true };
            let Some((_, alcance)) = COM_RISCOS.iter().find(|c| *c.0 == *p.codigo).filter(|_| s.lado() != 0.0) else { return true };
            if let Some(lado) = meios.filter(|_| &*p.codigo == "513.2") {
                return s.lado() * lado * sentido > 0.0;
            }
            let tinta = self.tinta_ao_lado(&achatar(&p.aneis[0]), 0.62 * alcance * self.mm);
            s.lado() * tinta >= 0.0
        }).map(|(p, _)| p).collect()
    }

    /// Divide um muro com pontos nas partes com e sem eles. A que os tem fica com as pontas onde os pontos do
    /// símbolo caem nos que se veem: delas depende o lugar de todos, e podem estar escondidas noutro traço.
    fn separar_pontos(&self, mapa: &Mapa, t: Traco) -> Vec<(Option<&'static str>, Traco)> {
        let Some(partes) = ["513.2", "513.1"].into_iter().find_map(|c| self.muro_com_pontos(mapa, &t, c)) else { return vec![(None, t)] };
        // O resto pode ser outro muro, com os pontos para o outro lado.
        partes.into_iter().flat_map(|(codigo, p)| if codigo.is_none() && p.pontos.len() < t.pontos.len() { self.separar_pontos(mapa, p) } else { vec![(codigo, p)] }).collect()
    }

    /// Conta os pontos de um muro: os meios pontos têm tinta de um só lado; os inteiros, dos dois.
    fn pontos_do_muro(&self, mapa: &Mapa, t: &Traco, codigo: &str) -> Option<PontosDoMuro> {
        let Simbolo::Linha(s) = &**mapa.conjunto.por_codigo.get(codigo)? else { return None };
        let meio = s.meio.as_ref()?;
        let (passo, fim) = (meio.passo / 1000.0 * self.mm, meio.fim / 1000.0 * self.mm);
        let alcance = COM_RISCOS.iter().find(|c| c.0 == codigo)?.1;
        if t.fechado || t.comprimento() < 1.2 * passo {
            return None;
        }
        let mut caminho = vec![0.0];
        t.pontos.windows(2).for_each(|w| caminho.push(caminho[caminho.len() - 1] + norma(menos(w[1], w[0]))));
        let n = t.pontos.len();
        // De que lados há tinta, ao longo do traço.
        let braco = (0.5 * self.mm) as usize + 1;
        let corda = |i: usize, j: usize| {
            let (p, q) = (t.pontos[i], t.pontos[j]);
            let u = unitario(menos(q, p));
            let fuga = t.pontos[i..=j].iter().map(|&r| { let d = menos(r, p); (u[0] * d[1] - u[1] * d[0]).abs() }).fold(0.0, f64::max);
            (u, fuga)
        };
        // Entre a beira do traço e a dos pontos.
        let longe = (t.largura() / 2.0 + 0.11).clamp(0.5 * alcance, 0.7 * alcance) * self.mm;
        let lados: Vec<[bool; 2]> = (0..n).map(|k| {
            // Junto a um ponto, o meio do traço foge para o lado dele: conta-se a partir de um pouco mais longe.
            let b = braco.min(k).min(n - 1 - k).max(1);
            let (i, j) = (k.saturating_sub(b), (k + b).min(n - 1));
            let (mut u, fuga) = corda(i, j);
            let mut meio = vezes(soma(t.pontos[i], t.pontos[j]), 0.5);
            // Perto de uma quina segue-se só o lado em que se está. Antes e depois de um ponto, o traço tem a
            // mesma direção; antes e depois de uma quina, não.
            let (antes, depois) = (i.saturating_sub(braco), (j + braco).min(n - 1));
            let quina = fuga > 0.06 * self.mm && i - antes > 2 && depois - j > 2 && escalar(corda(antes, i).0, corda(j, depois).0) < 0.9;
            if quina {
                // A reta que passa pelo traço já para lá do ponto, se este lá estiver, prolongada até aqui.
                let (perto, longe) = (braco, braco * 5 / 3);
                let retas = [k.checked_sub(longe).map(|a| (a, k - perto)), (k + longe < n).then_some((k + perto, k + longe))];
                let melhor = retas.into_iter().flatten().filter_map(|(a, b)| {
                    let (v, fuga) = corda(a, b);
                    let d = menos(t.pontos[k], t.pontos[a]);
                    let salto = (v[0] * d[1] - v[1] * d[0]).abs();
                    (fuga < 0.06 * self.mm && salto < 0.16 * self.mm).then(|| (v, soma(t.pontos[a], vezes(v, escalar(d, v))), fuga + salto))
                }).min_by(|a, b| a.2.total_cmp(&b.2));
                (u, meio) = match melhor {
                    Some((v, p, _)) => (v, p),
                    // Sem reta, o lado mais direito dos dois.
                    None => {
                        let (a, b) = (corda(i, k), corda(k, j));
                        (if a.1 <= b.1 { a.0 } else { b.0 }, t.pontos[k])
                    }
                };
            }
            let lado = vezes([-u[1], u[0]], longe);
            [1.0, -1.0].map(|s| self.o.claridade.valor(soma(meio, vezes(lado, s))) < 100.0)
        }).collect();
        let centros = |serve: &dyn Fn([bool; 2]) -> bool| -> Vec<f64> {
            let (mut saida, mut inicio) = (Vec::new(), None);
            for k in 0..=n {
                match (inicio, k < n && serve(lados[k])) {
                    (None, true) => inicio = Some(k),
                    (Some(a), false) => {
                        if (0.12..0.62).contains(&((caminho[k - 1] - caminho[a]) / self.mm)) && a > 0 && k < n {
                            saida.push((caminho[a] + caminho[k - 1]) / 2.0);
                        }
                        inicio = None;
                    }
                    _ => {}
                }
            }
            saida
        };
        // A maior série de pontos à distância certa: numa linha curta, o símbolo encolhe ou estica mais.
        let certa = if caminho[n - 1] < 2.2 * passo { 0.72..1.28 } else { 0.8..1.25 };
        let serie = |c: Vec<f64>| -> Vec<f64> {
            (0..c.len()).map(|i| {
                let mut esta = vec![c[i]];
                for &x in &c[i + 1..] {
                    if certa.contains(&((x - esta[esta.len() - 1]) / passo)) {
                        esta.push(x);
                    }
                }
                esta
            }).max_by_key(Vec::len).unwrap_or_default()
        };
        let series = if codigo == "513.1" {
            vec![(0.0, serie(centros(&|l| l[0] && l[1])))]
        } else {
            vec![(1.0, serie(centros(&|l| l[0] && !l[1]))), (-1.0, serie(centros(&|l| l[1] && !l[0])))]
        };
        let (lado, pontos) = series.into_iter().max_by_key(|s| s.1.len())?;
        // Um só ponto basta num muro em que não caibam dois.
        if pontos.len() < 2 && (pontos.is_empty() || caminho[n - 1] > 2.2 * passo) {
            return None;
        }
        Some(PontosDoMuro { pontos, lado, passo, fim, caminho, lados })
    }

    fn muro_com_pontos(&self, mapa: &Mapa, t: &Traco, codigo: &'static str) -> Option<Vec<(Option<&'static str>, Traco)>> {
        let PontosDoMuro { pontos, passo, fim, caminho, lados, .. } = self.pontos_do_muro(mapa, t, codigo)?;
        let (n, total) = (t.pontos.len(), caminho[caminho.len() - 1]);
        let distancia = if pontos.len() > 1 { (pontos[pontos.len() - 1] - pontos[0]) / (pontos.len() - 1) as f64 } else { passo };
        let fim = fim * distancia / passo;
        let tapado = |s: f64| s <= 0.0 || s >= total || caminho.iter().position(|&c| c >= s).is_some_and(|k| lados[k][0] && lados[k][1]);
        let perto = 0.4 * self.mm;
        let (mut a, mut b) = (pontos[0] - fim, pontos[pontos.len() - 1] + fim);
        while a > perto && tapado(a + fim - distancia) {
            a -= distancia;
        }
        while total - b > perto && tapado(b - fim + distancia) {
            b += distancia;
        }
        // Só se prolonga por baixo de outra tinta; se não puder ser, começa-se no ponto seguinte.
        let prolongar = |falta: f64, fim: bool| -> Option<Vec<Ponto>> {
            let u = t.direcao(fim, (0.5 * self.mm) as usize + 1);
            let p = if fim { t.pontos[n - 1] } else { t.pontos[0] };
            let mais: Vec<Ponto> = (1..=falta.max(0.0).round() as usize).map(|d| soma(p, vezes(u, d as f64))).collect();
            (mais.len() as f64 <= 1.3 * self.mm && mais.iter().all(|&q| self.o.claridade.valor(q) <= 120.0)).then_some(mais)
        };
        let antes = prolongar(-a, false).unwrap_or_else(|| {
            a += distancia;
            Vec::new()
        });
        let depois = prolongar(b - total, true).unwrap_or_else(|| {
            b -= distancia;
            Vec::new()
        });
        if b - a < 0.8 * distancia {
            return None;
        }
        let corte = |s: f64| caminho.iter().position(|&c| c >= s).unwrap_or(n);
        // Em cada ponto, o meio do traço foge da linha do muro: passa-se a direito.
        let mut t = t.clone();
        for &c in &pontos {
            let (i, j) = (corte(c - 0.45 * self.mm), corte(c + 0.45 * self.mm));
            if i > 0 && j < n {
                let (p, q) = (t.pontos[i], t.pontos[j]);
                for k in i + 1..j {
                    let f = (caminho[k] - caminho[i]) / (caminho[j] - caminho[i]);
                    t.pontos[k] = soma(vezes(p, 1.0 - f), vezes(q, f));
                }
            }
        }
        let (ka, kb) = (if a > 0.0 { corte(a) } else { 0 }, if b < total { corte(b) + 1 } else { n });
        let mut novo = t.parte(ka, kb);
        for (mais, fim) in [(antes, false), (depois, true)] {
            for q in mais {
                let onde = if fim { novo.pontos.len() } else { 0 };
                novo.pontos.insert(onde, q);
                novo.larguras.insert(onde, t.largura());
            }
        }
        if pontos.len() < 2 && (a > perto || total - b > perto) {
            return None;
        }
        let mut partes = vec![(Some(codigo), novo)];
        if a > perto {
            partes.push((None, t.parte(0, ka + 1)));
        }
        if total - b > perto {
            partes.push((None, t.parte(kb - 1, n)));
        }
        Some(partes)
    }

    /// Positivo se à direita da linha, à distância dada, houver claramente mais preto do que à esquerda;
    /// negativo no caso contrário; zero se não se notar diferença.
    fn tinta_ao_lado(&self, linha: &[Ponto], distancia: f64) -> f64 {
        let (mut direita, mut esquerda, mut total) = (0.0, 0.0, 0.0f64);
        for w in linha.windows(2) {
            let d = menos(w[1], w[0]);
            let n = norma(d).ceil().max(1.0) as usize;
            let u = unitario(d);
            let lado = vezes([-u[1], u[0]], distancia);
            for k in 0..n {
                let p = soma(w[0], vezes(d, k as f64 / n as f64));
                let preto = |q: Ponto| f64::from(u8::from(self.o.claridade.valor(q) < 100.0));
                direita += preto(soma(p, lado));
                esquerda += preto(menos(p, lado));
                total += 1.0;
            }
        }
        if direita.max(esquerda) < 0.04 * total || direita.min(esquerda) > 0.5 * direita.max(esquerda) { 0.0 } else { direita - esquerda }
    }

    /// Escolhe os símbolos dos traços, dos mais compridos para os mais curtos. Devolve os que ficaram sem nenhum.
    fn escolher(&self, mapa: &mut Mapa, mut lista: Vec<(Vec<&'static str>, Traco)>) -> Vec<Traco> {
        lista.sort_by(|a, b| b.1.comprimento().total_cmp(&a.1.comprimento()));
        // Num traço fino, o afastamento que o ajuste aceita já o tira do sítio: o que falhar tenta-se outra
        // vez, mais junto aos pontos.
        for tolerancia in [self.ajuste.tolerancia, 0.4 * self.ajuste.tolerancia] {
            let procura = Procura { ajuste: Ajuste { tolerancia, ..self.ajuste }, ..*self };
            let grupos: Vec<Vec<Peca>> = lista.par_iter().map(|(codigos, t)| procura.hipoteses(mapa, t, codigos)).collect();
            let feitos = mapa.escolher(&grupos, |p| (0.12 * p.caixa.tamanho().sqrt()).clamp(3.0, 12.0));
            lista = lista.into_iter().zip(feitos).filter(|(_, f)| f.is_none()).map(|(l, _)| l).collect();
        }
        lista.into_iter().map(|(_, t)| t).collect()
    }

    /// Se um traço preto passa pelo meio da mancha: é um ponto de um muro, não um bloco encostado a um traço.
    fn atravessado(&self, centro: Ponto) -> bool {
        const PASSOS: usize = 72;
        [0.45, 0.5, 0.55, 0.6].iter().all(|raio| {
            let preto: Vec<bool> = (0..PASSOS).map(|k| {
                let (s, c) = (k as f64 / PASSOS as f64 * std::f64::consts::TAU).sin_cos();
                self.o.claridade.valor(soma(centro, vezes([c, s], raio * self.mm))) < 100.0
            }).collect();
            let arcos: Vec<(usize, usize)> = (0..PASSOS).filter(|&k| preto[k] && !preto[(k + PASSOS - 1) % PASSOS]).map(|k| {
                (k, (0..PASSOS).take_while(|d| preto[(k + d) % PASSOS]).count())
            }).collect();
            if arcos.len() != 2 || arcos.iter().any(|a| a.1 > PASSOS / 9) {
                return false;
            }
            let meio = |a: (usize, usize)| a.0 as f64 + (a.1 - 1) as f64 / 2.0;
            let d = (meio(arcos[1]) - meio(arcos[0])).rem_euclid(PASSOS as f64) / PASSOS as f64;
            (0.335..0.665).contains(&d)
        })
    }

    fn campos_de_blocos(&self, preto: &Pintura, mapa: &mut Mapa) {
        for separar in [false, true] {
            let mut livre = preto.mascara.menos(&self.explicado(mapa));
            if separar {
                // Os que tocam num traço fino.
                livre = livre.abrir(0.1 * self.mm).dilatar(0.08 * self.mm).e(&livre);
            }
            let achados = blocos::campos_de_blocos(&livre, &preto.cobertura, self.mm);
            let grupos: Vec<Vec<Peca>> = achados.into_iter().filter_map(|o| mapa.peca_de(o).ok()).filter(|p| {
                !self.atravessado(p.caixa.centro())
            }).map(|p| vec![p]).collect();
            mapa.escolher(&grupos, |p| 0.35 * p.caixa.tamanho());
        }
        let livre = preto.mascara.menos(&self.explicado(mapa));
        let ja: Vec<Objeto> = mapa.pecas.iter().flatten().filter(|p| p.tipo == Tipo::Ponto).map(|p| {
            Objeto { codigo: p.codigo.to_string(), tipo: p.tipo, aneis: p.aneis.clone(), angulo: p.angulo }
        }).collect();
        let grupos: Vec<Vec<Peca>> = blocos::filas_de_triangulos(&livre, &preto.cobertura, &ja, self.mm).into_iter().filter_map(|o| mapa.peca_de(o).ok()).map(|p| vec![p]).collect();
        mapa.escolher(&grupos, |p| 0.2 * p.caixa.tamanho());
    }

    /// Muros e muralhas: o preto em que cabe um disco com 0,28 mm.
    fn grossos(&self, preto: &Pintura, mapa: &mut Mapa) {
        let mm = self.mm;
        // Uma mancha pouco comprida é um símbolo cheio, que se procura depois.
        let nucleo = preto.mascara.menos(&self.explicado(mapa)).abrir(0.14 * mm).so_manchas(true, |m| {
            let j = m.janela;
            f64::from(j.x1 - j.x0).hypot((j.y1 - j.y0).into()) > 1.25 * mm
        });
        // A abertura arredonda os bicos dos traços: devolve-se o preto encostado a eles.
        let grosso = nucleo.dilatar(0.1 * mm).e(&preto.mascara);
        let raio = grosso.distancia();
        let tracos = tracar(&grosso, &preto.cobertura, mm);
        let mut lista = Vec::new();
        for t in tracos {
            let comprido = t.comprimento();
            // Um ponto de muro é mais largo do que um muro e quase tão comprido como largo.
            let maior = t.pontos.iter().map(|&p| raio.perto(p)).fold(0.0, f32::max) as f64;
            if comprido < 0.7 * mm || comprido < 1.3 * mm && maior > 0.25 * mm {
                continue;
            }
            for (classe, parte) in t.por_largura(&[0.31, 0.56], mm) {
                let comprido = parte.comprimento();
                if classe > 0 && comprido > 0.6 * mm {
                    lista.push((if classe == 1 { vec!["515", "201", "202.1"] } else { vec![MURALHA, "515"] }, parte));
                }
            }
        }
        self.escolher(mapa, lista);
    }

    /// O preto que os objetos do mapa já explicam.
    fn explicado(&self, mapa: &Mapa) -> Mascara {
        let mut e = mapa.onde(escuro).dilatar(0.075 * self.mm);
        for p in mapa.pecas.iter().flatten() {
            if let Some((_, alcance)) = COM_RISCOS.iter().find(|c| *c.0 == *p.codigo) {
                e.risco(&achatar(&p.aneis[0]), alcance * self.mm);
            }
        }
        e
    }

    fn finos(&self, preto: &Pintura, mapa: &mut Mapa, ficheiro: &mut Ficheiro) {
        let mm = self.mm;
        for volta in 0..3 {
            let mut explicado = self.explicado(mapa);
            if volta == 1 {
                self.cheios(preto, &explicado, mapa, ficheiro);
                explicado = self.explicado(mapa);
            }
            let resto = preto.mascara.menos(&explicado).so_manchas(true, |m| m.area as f64 >= 0.015 * mm * mm);
            let mut tracos = tracar(&resto, &preto.cobertura, mm);
            tracos.iter_mut().for_each(|t| self.ate_ao_traco(t, &explicado, preto));
            let mut lista: Vec<(Vec<&'static str>, Traco)> = Vec::new();
            if volta == 0 {
                let (series, resto) = self.tracejados(tracos);
                tracos = resto;
                for (t, membros) in series {
                    let codigos = if t.largura() < 0.175 { vec![BORDO_DE_CAMINHO, "506"] } else { vec!["506", BORDO_DE_CAMINHO] };
                    // Se não for um caminho tracejado, os traços voltam a ser cada um por si.
                    if !self.escolher(mapa, vec![(codigos, t)]).is_empty() {
                        tracos.extend(membros);
                    }
                }
            }
            let minimo = [2.0, 0.8, 0.25][volta] * mm;
            for t in tracos {
                for (classe, parte) in t.por_largura(&[0.178, 0.31], mm) {
                    if parte.comprimento() < minimo {
                        continue;
                    }
                    let mut codigos = match classe {
                        0 => vec!["501.1", MURO_LISO],
                        1 => vec![MURO_LISO, "513.1", "513.2", "518", "516", "501.1", "202.3", "202.1"],
                        _ => vec!["515", MURO_LISO, "513.1", "513.2", "202.3", "202.1", "201"],
                    };
                    // Mais comprido do que os traços de um caminho tracejado, é um muro.
                    if classe == 1 && parte.comprimento() < 1.7 * mm {
                        codigos.push("506");
                    }
                    // Fora da espessura dos muros com pontos, nem vale a pena contá-los.
                    if !(0.16..0.37).contains(&parte.largura()) {
                        lista.push((codigos, parte));
                        continue;
                    }
                    for (pontos, parte) in self.separar_pontos(mapa, parte) {
                        let mut codigos = codigos.clone();
                        if let Some(c) = pontos {
                            codigos.retain(|&d| d != c);
                            codigos.insert(0, c);
                        }
                        lista.push((codigos, parte));
                    }
                }
            }
            self.escolher(mapa, lista);
        }
    }

    /// Pilares, triângulos, pedras e linhas de pontos.
    fn cheios(&self, preto: &Pintura, explicado: &Mascara, mapa: &mut Mapa, ficheiro: &mut Ficheiro) {
        let mm = self.mm;
        let livre = preto.mascara.menos(explicado);
        let soltos = blocos::blocos(&livre, &preto.cobertura, mm, 2.0);
        self.pontilhados(&soltos, &Pontilhado { codigo: "512.2", passo: [0.34, 0.62], lado: [0.12, 0.36] }, preto, 6.0, mapa, ficheiro);
        // Os que tocam em traços finos separam-se deles pela espessura.
        let presos = blocos::blocos(&livre.abrir(0.12 * mm), &preto.cobertura, mm, 2.0);
        blocos::acrescentar(&presos, mapa, mm);
        let explicado = self.explicado(mapa);
        blocos::acrescentar(&blocos::blocos(&preto.mascara.menos(&explicado), &preto.cobertura, mm, 1.4), mapa, mm);
    }

    /// Linhas de pontos, com a distância entre eles que o mapa tiver.
    fn pontilhados(&self, soltos: &[Bloco], tipo: &Pontilhado, tinta: &Pintura, exige: f64, mapa: &mut Mapa, ficheiro: &mut Ficheiro) {
        let (linhas, passo) = blocos::pontilhados(soltos, tipo, &tinta.cobertura, &self.o.apagado.dilatar(0.3 * self.mm), self.mm);
        if passo.is_some_and(|passo| espacar(ficheiro, tipo.codigo, passo)) {
            mapa.trocar_conjunto(ficheiro.conjunto.clone());
        }
        let grupos: Vec<Vec<Peca>> = linhas.into_iter().map(|l| l.into_iter().filter_map(|o| mapa.peca_de(o).ok()).collect()).collect();
        mapa.escolher(&grupos, |_| exige);
    }

    /// Leva as pontas até ao traço já desenhado que está logo a seguir.
    fn ate_ao_traco(&self, t: &mut Traco, explicado: &Mascara, preto: &Pintura) {
        if t.fechado {
            return;
        }
        for fim in [false, true] {
            let u = t.direcao(fim, (0.2 * self.mm) as usize + 1);
            let p = if fim { t.pontos[t.pontos.len() - 1] } else { t.pontos[0] };
            let em = |d: usize| soma(p, vezes(u, d as f64));
            let Some(d) = (1..=(0.3 * self.mm) as usize).take_while(|&d| preto.cobertura.perto(em(d)) > 0.15 || d <= 2)
                .find(|&d| explicado.perto(em(d))) else { continue };
            let ate = d + (0.075 * self.mm).round() as usize;
            for k in 1..=ate {
                let largura = if fim { t.larguras[t.larguras.len() - 1] } else { t.larguras[0] };
                if fim {
                    t.pontos.push(em(k));
                    t.larguras.push(largura);
                } else {
                    t.pontos.insert(0, em(k));
                    t.larguras.insert(0, largura);
                }
            }
        }
    }

    /// Junta os traços curtos, alinhados e seguidos: (linhas inteiras e os traços de cada uma, os
    /// que não são de nenhuma).
    fn tracejados(&self, tracos: Vec<Traco>) -> (Vec<(Traco, Vec<Traco>)>, Vec<Traco>) {
        let mm = self.mm;
        let curto = |t: &Traco| {
            let n = t.comprimento();
            n > 0.7 * mm && n < 2.6 * mm && t.largura() < 0.3 && norma(menos(t.pontos[0], t.pontos[t.pontos.len() - 1])) > 0.8 * n
        };
        let livres: Vec<usize> = (0..tracos.len()).filter(|&i| curto(&tracos[i])).collect();
        let mut usados = vec![false; tracos.len()];
        let mut series = Vec::new();
        for &i in &livres {
            if usados[i] {
                continue;
            }
            usados[i] = true;
            let mut cadeia = tracos[i].clone();
            let mut membros = vec![i];
            for _ in 0..2 {
                loop {
                    let p = cadeia.pontos[cadeia.pontos.len() - 1];
                    let u = cadeia.direcao(true, (0.8 * mm) as usize);
                    let seguinte = livres.iter().copied().filter(|&j| !usados[j]).flat_map(|j| [(j, false), (j, true)]).filter_map(|(j, fim)| {
                        let t = &tracos[j];
                        let q = if fim { t.pontos[t.pontos.len() - 1] } else { t.pontos[0] };
                        let d = menos(q, p);
                        let n = norma(d);
                        let v = vezes(t.direcao(fim, (0.8 * mm) as usize), -1.0);
                        (n > 0.1 * mm && n < 0.75 * mm && escalar(d, u) > 0.85 * n && escalar(u, v) > 0.8
                            && (t.largura() - cadeia.largura()).abs() < 0.07).then_some((n, j, fim))
                    }).min_by(|a, b| a.0.total_cmp(&b.0));
                    let Some((_, j, fim)) = seguinte else { break };
                    usados[j] = true;
                    membros.push(j);
                    let mut t = tracos[j].clone();
                    if fim {
                        t.inverter();
                    }
                    // As pontas dos traços são cortadas a direito e desviam o eixo: não contam na união.
                    let apara = (0.12 * mm) as usize;
                    cadeia.pontos.truncate(cadeia.pontos.len() - apara);
                    cadeia.larguras.truncate(cadeia.pontos.len());
                    let (a, b) = (cadeia.pontos[cadeia.pontos.len() - 1], t.pontos[apara]);
                    let n = norma(menos(b, a)).round() as usize;
                    let largura = cadeia.largura();
                    for k in 1..n {
                        cadeia.pontos.push(soma(a, vezes(menos(b, a), k as f64 / n as f64)));
                        cadeia.larguras.push(largura);
                    }
                    cadeia.pontos.extend(&t.pontos[apara..]);
                    cadeia.larguras.extend(&t.larguras[apara..]);
                }
                cadeia.inverter();
            }
            let tamanhos: Vec<f64> = membros.iter().map(|&j| tracos[j].comprimento()).collect();
            let (menor, maior) = tamanhos.iter().fold((f64::MAX, 0.0f64), |(a, b), &t| (a.min(t), b.max(t)));
            // Só dois traços: têm de ser iguais e ter a medida da norma.
            if membros.len() >= 3 && maior < 2.0 * mediana(&tamanhos) || membros.len() == 2 && maior < 1.25 * menor && menor > 1.1 * mm {
                let largura = mediana(&membros.iter().map(|&j| tracos[j].largura()).collect::<Vec<_>>());
                cadeia.larguras.fill(largura);
                series.push((cadeia, membros.iter().map(|&j| tracos[j].clone()).collect()));
            } else {
                membros[1..].iter().for_each(|&j| usados[j] = false);
                usados[i] = false;
            }
        }
        let resto = tracos.into_iter().zip(usados).filter(|(_, u)| !u).map(|(t, _)| t).collect();
        (series, resto)
    }

    /// Onde a tinta de cima não deixa ver as que lá passam por baixo.
    fn tapado(&self, tintas: &[Cor]) -> Mascara {
        let mut m = self.o.cores.de(|c| tintas.contains(&c));
        for t in tintas {
            m = m.ou(&self.o.tinta(*t, 30.0, 90.0).de(|v| v > 0.4));
        }
        m.ou(&self.o.apagado).dilatar(1.5)
    }

    /// Junta ao mapa os taludes que se confirmem no desenho e devolve os traços que não são deles.
    fn taludes(&self, tracos: Vec<Traco>, mapa: &mut Mapa) -> Vec<Traco> {
        let mm = self.mm;
        let (taludes, mut resto) = taludes::separar(tracos, mm);
        let liso = Procura { ajuste: Ajuste { angulo: 50.0, tolerancia: 0.06 * mm, ..self.ajuste }, ..*self };
        let grupos: Vec<Vec<Peca>> = taludes.iter().map(|t| {
            // A posição dos riscos depende do sítio onde a linha começa.
            [0.0, 0.08, -0.08].iter().filter_map(|d| {
                let mut linha = t.linha.clone();
                let n = (d * mm).abs().round() as usize;
                if *d > 0.0 {
                    linha = linha.parte(n.min(linha.pontos.len() - 2), linha.pontos.len());
                } else {
                    let u = linha.direcao(false, (0.4 * mm) as usize);
                    (1..=n).for_each(|k| {
                        linha.pontos.insert(0, soma(t.linha.pontos[0], vezes(u, k as f64)));
                        linha.larguras.insert(0, linha.larguras[0]);
                    });
                }
                mapa.peca_de(Objeto { codigo: t.codigo.into(), tipo: Tipo::Linha, aneis: vec![liso.linha(&linha)], angulo: 0.0 }).ok()
            }).collect()
        }).collect();
        for (t, feito) in taludes.into_iter().zip(mapa.escolher(&grupos, |_| 6.0)) {
            if feito.is_none() {
                resto.push(t.linha);
                resto.extend(t.riscos);
            }
        }
        resto
    }

    fn castanhos(&self, superficies: &Grelha<Cor>, mapa: &mut Mapa, ficheiro: &mut Ficheiro) {
        let mm = self.mm;
        let castanho = Pintura::de(self.o, superficies, Cor::Castanho);
        let tapado = self.tapado(&[Cor::Preto, Cor::Verde, Cor::Azul, Cor::RoxoEscuro]).ou(&mapa.onde(escuro));
        let soltos = blocos::blocos(&castanho.mascara, &castanho.cobertura, mm, 0.7);
        self.pontilhados(&soltos, &Pontilhado { codigo: "108", passo: [0.42, 0.72], lado: [0.10, 0.56] }, &castanho, 4.0, mapa, ficheiro);
        let feito = mapa.onde(|c| c[0] - c[2] > 120.0 && c[1] < 0.72 * c[0]).dilatar(0.12 * mm);
        let mascara = castanho.mascara.menos(&feito).so_manchas(true, |m| m.area as f64 >= 0.02 * mm * mm);
        let tracos = continuar(tracar(&mascara, &castanho.cobertura, mm), &tapado, mm, 0.3, 1.1);
        let mut tracos = self.taludes(tracos, mapa);
        tracos.retain(|t| t.comprimento() > 0.2 * mm);
        let (mut compridos, curtos): (Vec<_>, Vec<_>) = tracos.into_iter().partition(|t| t.comprimento() > 1.2 * mm);
        // Um traço curto encostado a uma curva mostra o lado que desce. No encontro dos dois, o meio do traço da
        // curva foge para o lado dele: passa-se a direito.
        let declives: Vec<Option<Declive>> = curtos.iter().map(|t| declive(t, &compridos, mm)).collect();
        for d in declives.iter().flatten() {
            compridos[d.curva].endireitar_em(d.lugar, 0.5 * mm, 0.12 * mm);
        }
        let liso = Procura { ajuste: Ajuste { angulo: 65.0, tolerancia: 0.04 * mm, ..self.ajuste }, ..*self };
        let codigos = |t: &Traco| {
            // Uma linha tracejada tem falhas à vista, e uma contínua, nenhuma.
            let vistos: Vec<f32> = t.pontos.iter().filter(|p| !tapado.perto(**p)).map(|&p| castanho.cobertura.valor(p)).collect();
            let falhas = vistos.windows(2).filter(|w| w[0] >= 0.35 && w[1] < 0.35).count() as f64;
            if falhas > 0.5 && falhas * 4.5 * mm > t.comprimento() {
                return vec!["103"];
            }
            match t.largura() {
                w if w < 0.26 => vec!["101", TALUDE_SEM_RISCOS, "102"],
                _ => vec!["102", "101", TALUDE_SEM_RISCOS],
            }
        };
        liso.escolher(mapa, compridos.iter().map(|t| (codigos(t), t.clone())).collect());
        // Os montes procuram-se no que as linhas não explicam, para não ficarem com bocados delas.
        let castanhos = mapa.onde(|c| c[0] - c[2] > 120.0 && c[1] < 0.72 * c[0]).dilatar(0.12 * mm);
        blocos::acrescentar_castanhos(&blocos::blocos(&castanho.mascara.menos(&castanhos), &castanho.cobertura, mm, 1.4), mapa, mm);
        let feito = mapa.onde(|c| c[0] - c[2] > 120.0 && c[1] < 0.72 * c[0]).dilatar(0.05 * mm);
        let mut lista = Vec::new();
        let mut moldes = Vec::new();
        for (t, declive) in curtos.into_iter().zip(declives) {
            if let Some(d) = declive {
                let p = compridos[d.curva].pontos[d.lugar];
                moldes.push(Molde {
                    valores: vec![p[0], p[1], d.angulo], passos: vec![0.05 * mm, 0.05 * mm, 0.1],
                    fazer: Box::new(|v: &[f64]| Some(Objeto {
                        codigo: "101.1".into(), tipo: Tipo::Ponto, aneis: vec![vec![Vertice::em([v[0], v[1]], 0)]], angulo: v[2],
                    })),
                });
            } else if t.comprimento() > 0.4 * mm && !feito.perto(t.pontos[t.pontos.len() / 2]) {
                lista.push((codigos(&t), t));
            }
        }
        liso.escolher(mapa, lista);
        let declives: Vec<Vec<Peca>> = mapa.afinar(&moldes, 3).into_iter().map(|m| m.map(|m| m.1).into_iter().collect()).collect();
        mapa.escolher(&declives, |_| 2.0);
    }

    /// O contorno das águas pouco fundas, que podem ser quase tão estreitas como ele.
    fn margens(&self, superficies: &Grelha<Cor>, azul: &Pintura, mapa: &mut Mapa) {
        let mm = self.mm;
        let grosso = 0.18 * mm;
        let agua = superficies.de(|c| c == Cor::AguaPouca);
        let cheio = azul.mascara.ou(&agua);
        // O que está cercado de azul e é azulado.
        let (etiquetas, manchas) = azul.mascara.nao().manchas(false);
        let mut claros = vec![0usize; manchas.len() + 1];
        etiquetas.v.iter().zip(&self.o.rgb.v).filter(|(_, c)| c[2] - c[0] > 15.0).for_each(|(e, _)| claros[*e as usize] += 1);
        let (l, a) = (self.o.largura() as i32, self.o.altura() as i32);
        let poca: Vec<bool> = std::iter::once(false).chain(manchas.iter().map(|m| {
            let j = m.janela;
            j.x0 > 0 && j.y0 > 0 && j.x1 < l && j.y1 < a && m.area as f64 > 0.05 * mm * mm && claros[m.etiqueta as usize] as f64 > 0.7 * m.area as f64
        })).collect();
        let dentro = etiquetas.de(|e| poca[e as usize]).ou(&agua);
        if !dentro.v.contains(&true) {
            return;
        }
        let zona = dentro.dilatar(0.5 * grosso).e(&cheio.dilatar(1.0)).ou(&dentro);
        let (_, zonas) = zona.manchas(false);
        let etiquetas = zona.manchas(false).0;
        let grupos: Vec<Vec<Peca>> = zonas.par_iter().filter(|m| m.area as f64 > 0.1 * mm * mm).flat_map_iter(|m| {
            let forma = etiquetas.recortar(m.janela).de(|e| e == m.etiqueta);
            forma.contornos().into_iter().map(|c| {
                let pontos: Vec<Ponto> = c.iter().map(|p| [p[0] + m.janela.x0 as f64, p[1] + m.janela.y0 as f64]).collect();
                let mut anel = vetorizar(&pontos, true, &self.ajuste);
                let primeiro = Vertice::em(anel[0].p(), 0);
                anel.push(primeiro);
                anel
            }).collect::<Vec<_>>()
        }).filter_map(|anel| {
            mapa.peca_de(Objeto { codigo: "302.6".into(), tipo: Tipo::Linha, aneis: vec![anel], angulo: 0.0 }).ok().map(|p| vec![p])
        }).collect();
        mapa.escolher(&grupos, |_| 8.0);
    }

    fn azuis(&self, superficies: &Grelha<Cor>, mapa: &mut Mapa) {
        let mm = self.mm;
        let azul = Pintura::de(self.o, superficies, Cor::Azul);
        self.margens(superficies, &azul, mapa);
        let ja = mapa.onde(|c| c[2] > 180.0 && c[0] < 60.0).dilatar(0.1 * mm);
        let mascara = azul.mascara.menos(&ja).so_manchas(true, |m| m.area as f64 >= 0.05 * mm * mm);
        let tapado = self.tapado(&[Cor::Preto, Cor::Verde, Cor::RoxoEscuro]).ou(&mapa.onde(escuro));
        let tracos = continuar(tracar(&mascara, &azul.cobertura, mm), &tapado, mm, 0.3, 1.2);
        let mut norte: Vec<[f64; 3]> = Vec::new();
        let mut agua = Vec::new();
        for t in tracos {
            let (p, q) = (t.pontos[0], t.pontos[t.pontos.len() - 1]);
            let mut xs: Vec<f64> = t.pontos.iter().map(|p| p[0]).collect();
            xs.sort_by(f64::total_cmp);
            let dispersao = xs[xs.len() * 9 / 10] - xs[xs.len() / 10];
            let alto = (q[1] - p[1]).abs();
            if alto > 0.8 * mm && dispersao < 0.08 * mm && (q[0] - p[0]).abs() < (0.12 * mm).max(0.03 * alto) {
                norte.push([xs[xs.len() / 2], p[1].min(q[1]), p[1].max(q[1])]);
            } else if t.comprimento() > 0.6 * mm {
                agua.push((vec!["305", "306"], t));
            }
        }
        // O mesmo meridiano, interrompido por outros traços, é uma só linha.
        norte.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut meridianos: Vec<Vec<[f64; 3]>> = Vec::new();
        for n in norte {
            match meridianos.last_mut() {
                Some(m) if n[0] - m[m.len() - 1][0] < 0.12 * mm => m.push(n),
                _ => meridianos.push(vec![n]),
            }
        }
        let mut linhas = Vec::new();
        for mut m in meridianos {
            let x = m.iter().max_by(|a, b| (a[2] - a[1]).total_cmp(&(b[2] - b[1]))).unwrap()[0];
            m.sort_by(|a, b| a[1].total_cmp(&b[1]));
            let mut partes: Vec<[f64; 2]> = Vec::new();
            for t in m {
                let livres = |de: f64, ate: f64| {
                    let n = (ate - de).max(1.0) as usize;
                    (0..n).filter(|&k| !tapado.perto([x, de + k as f64])).count() as f64
                };
                match partes.last_mut() {
                    Some(p) if t[1] - p[1] < 0.35 * mm || livres(p[1], t[1]) < 0.25 * mm => p[1] = p[1].max(t[2]),
                    _ => partes.push([t[1], t[2]]),
                }
            }
            linhas.extend(partes.into_iter().map(|p| vec![Vertice::em([x, p[0]], 0), Vertice::em([x, p[1]], 0)]));
        }
        let grupos: Vec<Vec<Peca>> = linhas.into_iter().filter_map(|anel| {
            mapa.peca_de(Objeto { codigo: "601.5".into(), tipo: Tipo::Linha, aneis: vec![anel], angulo: 0.0 }).ok().map(|p| vec![p])
        }).collect();
        mapa.escolher(&grupos, |_| 8.0);
        let liso = Procura { ajuste: Ajuste { angulo: 55.0, ..self.ajuste }, ..*self };
        liso.escolher(mapa, agua);
    }
}

/// Traço que mostra o lado que desce: em que curva está, em que ponto dela, e o ângulo.
struct Declive {
    curva: usize,
    lugar: usize,
    angulo: f64,
}

/// O traço de declive, se o traço curto sair de lado de uma curva.
fn declive(t: &Traco, curvas: &[Traco], mm: f64) -> Option<Declive> {
    let n = t.comprimento();
    if !(0.2 * mm..0.9 * mm).contains(&n) {
        return None;
    }
    let (a, b) = (t.pontos[0], t.pontos[t.pontos.len() - 1]);
    let mut melhor: Option<(f64, Declive)> = None;
    for (base, fim) in [(a, b), (b, a)] {
        let u = unitario(menos(fim, base));
        for (curva, c) in curvas.iter().enumerate() {
            let Some((lugar, d)) = c.pontos.iter().map(|&p| norma(menos(p, base))).enumerate().min_by(|x, y| x.1.total_cmp(&y.1)) else { continue };
            if d > 0.3 * mm || lugar <= 4 || lugar + 5 >= c.pontos.len() || melhor.as_ref().is_some_and(|m| m.0 <= d) {
                continue;
            }
            let v = unitario(menos(c.pontos[lugar + 4], c.pontos[lugar - 4]));
            if escalar(u, v).abs() < 0.5 {
                melhor = Some((d, Declive { curva, lugar, angulo: u[1].atan2(u[0]) + std::f64::consts::FRAC_PI_2 }));
            }
        }
    }
    melhor.map(|m| m.1)
}
