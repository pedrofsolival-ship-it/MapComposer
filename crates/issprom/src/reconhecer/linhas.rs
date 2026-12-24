//! Que símbolo tem cada traço.

use mapcomposer_comum::geometria::*;
use mapcomposer_comum::manchas::{Grelha, Mascara};
use mapcomposer_comum::mapa::{Mapa, Peca, Rgb};
use mapcomposer_comum::omap::{Objeto, Tipo};
use mapcomposer_comum::simbolos::Simbolo;
use mapcomposer_comum::vetor::{vetorizar, Ajuste};
use rayon::prelude::*;

use super::blocos::{self, Pontilhado};
use super::cores::Cor;
use super::escadas;
use super::taludes;
use super::tracos::{continuar, mediana, tracar, Traco};
use super::Observada;
use crate::simbolos::{BORDO_DE_CAMINHO, MURALHA, MURO_LISO, TALUDE_SEM_RISCOS};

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

struct Procura<'a> {
    o: &'a Observada,
    mm: f64,
    ajuste: Ajuste,
}

fn escuro(c: &Rgb) -> bool {
    c[0].max(c[1]).max(c[2]) < 90.0
}

/// Junta ao mapa os traços de todas as tintas, dos de cima para os de baixo.
pub fn acrescentar(o: &Observada, superficies: &Grelha<Cor>, mapa: &mut Mapa) {
    let mm = o.mm;
    let p = Procura { o, mm, ajuste: Ajuste { braco: 0.36 * mm, tolerancia: 0.045 * mm, angulo: 38.0 } };
    let preto = Pintura::de(o, superficies, Cor::Preto);
    escadas::acrescentar(&preto.mascara, mapa, mm);
    p.campos_de_blocos(&preto, mapa);
    p.grossos(&preto, mapa);
    p.finos(&preto, mapa);
    p.castanhos(superficies, mapa);
    p.azuis(superficies, mapa);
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
        let sem_quinas = Procura { ajuste: Ajuste { angulo: 181.0, ..self.ajuste }, ..*self }.linha(t);
        let mut contrario = t.clone();
        contrario.inverter();
        let esquerda = self.linha(&contrario);
        codigos.iter().flat_map(|&codigo| {
            let dois = !matches!(codigo, "513.1" | "104.9") && (COM_RISCOS.iter().any(|c| c.0 == codigo) || codigo == "104");
            let curva = matches!(codigo, "101" | "102" | "103") && sem_quinas.len() != direita.len();
            [Some(&direita), dois.then_some(&esquerda), curva.then_some(&sem_quinas)].into_iter().flatten().map(move |a| (codigo, a.clone()))
        }).filter_map(|(codigo, anel)| {
            mapa.peca_de(Objeto { codigo: codigo.into(), tipo: Tipo::Linha, aneis: vec![anel], angulo: 0.0 }).ok()
        }).filter(|p| {
            // Os pontos e os riscos têm de ficar do lado em que se vê mais tinta.
            let Simbolo::Linha(s) = &*p.simbolo else { return true };
            let Some((_, alcance)) = COM_RISCOS.iter().find(|c| *c.0 == *p.codigo).filter(|_| s.lado() != 0.0) else { return true };
            let tinta = self.tinta_ao_lado(&achatar(&p.aneis[0]), 0.75 * alcance * self.mm);
            s.lado() * tinta >= 0.0
        }).collect()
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
        let grupos: Vec<Vec<Peca>> = lista.par_iter().map(|(codigos, t)| self.hipoteses(mapa, t, codigos)).collect();
        let feitos = mapa.escolher(&grupos, |p| (0.12 * p.caixa.tamanho().sqrt()).clamp(3.0, 12.0));
        lista.into_iter().zip(feitos).filter(|(_, f)| f.is_none()).map(|((_, t), _)| t).collect()
    }

    fn campos_de_blocos(&self, preto: &Pintura, mapa: &mut Mapa) {
        for separar in [false, true] {
            let mut livre = preto.mascara.menos(&self.explicado(mapa));
            if separar {
                // Os que tocam num traço fino.
                livre = livre.abrir(0.1 * self.mm).dilatar(0.08 * self.mm).e(&livre);
            }
            let achados = blocos::campos_de_blocos(&livre, &preto.cobertura, self.mm);
            let grupos: Vec<Vec<Peca>> = achados.into_iter().filter_map(|o| mapa.peca_de(o).ok().map(|p| vec![p])).collect();
            mapa.escolher(&grupos, |p| 0.35 * p.caixa.tamanho());
        }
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

    fn finos(&self, preto: &Pintura, mapa: &mut Mapa) {
        let mm = self.mm;
        for volta in 0..3 {
            let mut explicado = self.explicado(mapa);
            if volta == 1 {
                self.cheios(preto, &explicado, mapa);
                explicado = self.explicado(mapa);
            }
            let resto = preto.mascara.menos(&explicado).so_manchas(true, |m| m.area as f64 >= 0.015 * mm * mm);
            let mut tracos = tracar(&resto, &preto.cobertura, mm);
            tracos.iter_mut().for_each(|t| self.ate_ao_traco(t, &explicado, preto));
            let mut lista: Vec<(Vec<&'static str>, Traco)> = Vec::new();
            if volta == 0 {
                let (series, resto) = self.tracejados(tracos);
                lista.extend(series.into_iter().map(|t| {
                    (if t.largura() < 0.175 { vec![BORDO_DE_CAMINHO, "506"] } else { vec!["506", BORDO_DE_CAMINHO] }, t)
                }));
                self.escolher(mapa, std::mem::take(&mut lista));
                tracos = resto;
            }
            let minimo = [2.0, 0.8, 0.25][volta] * mm;
            for t in tracos {
                for (classe, parte) in t.por_largura(&[0.178, 0.31], mm) {
                    if parte.comprimento() < minimo {
                        continue;
                    }
                    lista.push((match classe {
                        0 => vec!["501.1", MURO_LISO],
                        1 => vec![MURO_LISO, "513.1", "513.2", "518", "516", "501.1", "202.1", "506"],
                        _ => vec!["515", MURO_LISO, "513.1", "513.2", "202.1", "201"],
                    }, parte));
                }
            }
            self.escolher(mapa, lista);
        }
    }

    /// Pilares, triângulos, pedras e linhas de pontos.
    fn cheios(&self, preto: &Pintura, explicado: &Mascara, mapa: &mut Mapa) {
        let mm = self.mm;
        let livre = preto.mascara.menos(explicado);
        let soltos = blocos::blocos(&livre, &preto.cobertura, mm, 2.0);
        let linhas = blocos::pontilhados(&soltos, &Pontilhado { codigo: "512.2", passo: [0.34, 0.62], lado: [0.12, 0.36] }, &preto.cobertura, mm);
        let grupos: Vec<Vec<Peca>> = linhas.into_iter().filter_map(|o| mapa.peca_de(o).ok().map(|p| vec![p])).collect();
        mapa.escolher(&grupos, |_| 6.0);
        // Os que tocam em traços finos separam-se deles pela espessura.
        let presos = blocos::blocos(&livre.abrir(0.12 * mm), &preto.cobertura, mm, 2.0);
        blocos::acrescentar(&presos, mapa, mm);
        let explicado = self.explicado(mapa);
        blocos::acrescentar(&blocos::blocos(&preto.mascara.menos(&explicado), &preto.cobertura, mm, 1.4), mapa, mm);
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

    /// Junta os traços curtos, alinhados e seguidos: (linhas inteiras, os que não são de nenhuma).
    fn tracejados(&self, tracos: Vec<Traco>) -> (Vec<Traco>, Vec<Traco>) {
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
                series.push(cadeia);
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

    fn castanhos(&self, superficies: &Grelha<Cor>, mapa: &mut Mapa) {
        let mm = self.mm;
        let castanho = Pintura::de(self.o, superficies, Cor::Castanho);
        let tapado = self.tapado(&[Cor::Preto, Cor::Verde, Cor::Azul, Cor::RoxoEscuro]).ou(&mapa.onde(escuro));
        let soltos = blocos::blocos(&castanho.mascara, &castanho.cobertura, mm, 0.7);
        let sulcos = blocos::pontilhados(&soltos, &Pontilhado { codigo: "108", passo: [0.42, 0.72], lado: [0.10, 0.56] }, &castanho.cobertura, mm);
        let grupos: Vec<Vec<Peca>> = sulcos.into_iter().filter_map(|o| mapa.peca_de(o).ok().map(|p| vec![p])).collect();
        mapa.escolher(&grupos, |_| 4.0);
        let feito = mapa.onde(|c| c[0] - c[2] > 120.0 && c[1] < 0.72 * c[0]).dilatar(0.12 * mm);
        let mascara = castanho.mascara.menos(&feito).so_manchas(true, |m| m.area as f64 >= 0.02 * mm * mm);
        let tracos = continuar(tracar(&mascara, &castanho.cobertura, mm), &tapado, mm, 0.3, 1.1);
        let mut tracos = self.taludes(tracos, mapa);
        tracos.retain(|t| t.comprimento() > 0.2 * mm);
        let (compridos, curtos): (Vec<_>, Vec<_>) = tracos.into_iter().partition(|t| t.comprimento() > 1.2 * mm);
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
        let curtos: Vec<Traco> = curtos.into_iter().filter(|t| !feito.perto(t.pontos[t.pontos.len() / 2])).collect();
        let mut lista = Vec::new();
        // Um traço curto encostado a uma curva mostra o lado que desce.
        let mut declives = Vec::new();
        for t in curtos {
            match declive(&t, &compridos, mm) {
                Some((p, angulo)) => declives.extend(mapa.peca_de(Objeto {
                    codigo: "101.1".into(), tipo: Tipo::Ponto, aneis: vec![vec![Vertice::em(p, 0)]], angulo,
                }).ok().map(|p| vec![p])),
                None if t.comprimento() > 0.4 * mm => lista.push((codigos(&t), t)),
                None => {}
            }
        }
        liso.escolher(mapa, lista);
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

/// Posição e ângulo do traço de declive, se o traço curto sair de lado de uma curva.
fn declive(t: &Traco, curvas: &[Traco], mm: f64) -> Option<(Ponto, f64)> {
    let n = t.comprimento();
    if !(0.2 * mm..0.9 * mm).contains(&n) {
        return None;
    }
    let (a, b) = (t.pontos[0], t.pontos[t.pontos.len() - 1]);
    let mut melhor: Option<(f64, Ponto, f64)> = None;
    for (base, fim) in [(a, b), (b, a)] {
        let u = unitario(menos(fim, base));
        for c in curvas {
            let Some((i, d)) = c.pontos.iter().map(|&p| norma(menos(p, base))).enumerate().min_by(|x, y| x.1.total_cmp(&y.1)) else { continue };
            if d > 0.3 * mm || i <= 4 || i + 5 >= c.pontos.len() || melhor.is_some_and(|m| m.0 <= d) {
                continue;
            }
            let v = unitario(menos(c.pontos[i + 4], c.pontos[i - 4]));
            if escalar(u, v).abs() < 0.5 {
                melhor = Some((d, c.pontos[i], u[1].atan2(u[0]) + std::f64::consts::FRAC_PI_2));
            }
        }
    }
    melhor.map(|m| (m.1, m.2))
}
