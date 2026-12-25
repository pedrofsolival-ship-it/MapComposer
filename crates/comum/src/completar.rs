//! O que a imagem tem e o mapa ainda não: volta às zonas em que os dois não coincidem.
//!
//! Cada zona é um grupo de píxeis errados que se tocam. Descobre-se que tinta explica melhor a diferença, e quanto
//! dela cobre cada píxel; com isso traçam-se uma linha, uma área, um ponto ou uma abertura na área que tapa o que se
//! vê. Só fica o que aproximar claramente o desenho da imagem, e repete-se enquanto houver ganho.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use rayon::prelude::*;

use crate::conferir::{contorno, simplificar, Comparador, Norma, GANHO};
use crate::desenho::{Janela, Tela, Tinta};
use crate::endireitar::{abrir, fechar, No};
use crate::geometria::*;
use crate::mapa::{Mapa, Peca, Rgb, Vista};
use crate::omap::{tipo_do_simbolo, Tipo};
use crate::reler::Ciclo;

/// Erro de um píxel que conta para procurar o que falta.
const ERRADO: f32 = 0.12;
/// Píxeis errados que uma zona tem de somar.
const ZONA: f32 = 2.2;
/// Comprimento mínimo de um traço novo, em milímetros.
const CURTO: f64 = 0.4;
/// Largura mínima de uma área nova, em milímetros: com a tinta dos traços (mais estreita, é um traço) e com as outras.
const ESTREITA: f64 = 0.17;
const MUITO_ESTREITA: f64 = 0.12;
const GRUPO: i32 = 400;
const MAIOR: usize = 250_000;

/// Píxeis errados que se tocam.
struct Falta {
    pontos: Vec<(i32, i32)>,
    erro: f32,
    janela: Janela,
}

enum Remendo {
    Nova(Peca),
    /// Uma linha que já existe, continuada.
    Troca(usize, Peca),
    /// Uma abertura num objeto e, se fizer falta, o que se vê por ela.
    Abertura(usize, Anel, Option<Peca>),
}

impl Mapa {
    /// Volta às zonas em que a imagem e o mapa não coincidem. Devolve os objetos novos ou mudados.
    pub fn completar(&mut self, norma: &Norma, ciclo: &Ciclo) -> HashSet<usize> {
        let mut mexidos = self.descobrir_cortados(&norma.contornados);
        // O que uma ronda não conseguiu explicar só se volta a tentar se alguma coisa mudou ali.
        let mut paradas: HashSet<(i32, i32, i32, i32, i32)> = HashSet::new();
        for _ in 0..ciclo.voltas {
            let resto = self.mapa_do_erro();
            let mut grupos: HashMap<(i32, i32), Vec<Falta>> = HashMap::new();
            for f in self.faltas(&resto) {
                let j = f.janela;
                if paradas.insert((j.x0, j.y0, j.x1, j.y1, (4.0 * f.erro) as i32)) {
                    grupos.entry((j.x0 / GRUPO, j.y0 / GRUPO)).or_default().push(f);
                }
            }
            let mut series: Vec<Vec<Vec<Falta>>> = (0..4).map(|_| Vec::new()).collect();
            for ((x, y), mut g) in grupos {
                g.sort_by(|a, b| b.erro.total_cmp(&a.erro).then((a.janela.y0, a.janela.x0).cmp(&(b.janela.y0, b.janela.x0))));
                series[((x & 1) + 2 * (y & 1)) as usize].push(g);
            }
            let mut novos = 0;
            for lotes in series {
                let remendos: Vec<Remendo> = lotes.par_iter().flat_map_iter(|faltas| {
                    let mut vista = self.vista();
                    let mut saida = Vec::new();
                    for f in faltas {
                        let Some(r) = vista.remendo(norma, f) else { continue };
                        // Os seguintes já contam com este.
                        match &r {
                            Remendo::Nova(p) => vista.novas.push(Arc::new(p.clone())),
                            Remendo::Troca(i, p) => {
                                vista.mudadas.insert(*i, Some(Arc::new(p.clone())));
                            }
                            Remendo::Abertura(i, anel, por_baixo) => {
                                let Some(p) = vista.peca(*i) else { continue };
                                let aberta = com_abertura(&vista, p, anel);
                                vista.mudadas.insert(*i, Some(Arc::new(aberta)));
                                vista.novas.extend(por_baixo.iter().map(|p| Arc::new(p.clone())));
                            }
                        }
                        saida.push(r);
                    }
                    saida
                }).collect();
                novos += remendos.len();
                let mut trocadas = HashSet::new();
                for r in remendos {
                    match r {
                        Remendo::Nova(p) => {
                            mexidos.insert(self.acrescentar(p));
                        }
                        Remendo::Troca(i, p) => {
                            // Duas zonas podem querer continuar a mesma linha; a segunda fica para a ronda seguinte.
                            if trocadas.insert(i) {
                                self.trocar(i, Some(p));
                                mexidos.insert(i);
                            }
                        }
                        Remendo::Abertura(i, anel, por_baixo) => {
                            let aberta = self.pecas[i].as_ref().map(|p| com_abertura(&self.vista(), p, &anel));
                            self.trocar(i, aberta);
                            mexidos.insert(i);
                            mexidos.extend(por_baixo.map(|p| self.acrescentar(p)));
                        }
                    }
                }
            }
            if novos == 0 {
                break;
            }
        }
        mexidos
    }

    /// As áreas com contorno que a margem do mapa cortou: na imagem, os lados do corte não têm contorno. Passam a ser
    /// a área sem ele e uma linha nos outros lados.
    fn descobrir_cortados(&mut self, contornados: &[[&'static str; 3]]) -> HashSet<usize> {
        let vista = self.vista();
        let trocas: Vec<(usize, Peca, Vec<Peca>)> = (0..self.pecas.len()).into_par_iter().filter_map(|i| {
            let p = self.pecas[i].as_ref()?;
            let [_, area, linha] = contornados.iter().find(|c| c[0] == &*p.codigo)?;
            let (area, linhas) = vista.sem_contorno_cortado(i, p, area, linha)?;
            Some((i, area, linhas))
        }).collect();
        let mut mexidos = HashSet::new();
        for (i, area, linhas) in trocas {
            self.trocar(i, Some(area));
            mexidos.insert(i);
            mexidos.extend(linhas.into_iter().map(|p| self.acrescentar(p)));
        }
        mexidos
    }

    fn faltas(&self, resto: &[f32]) -> Vec<Falta> {
        let (l, a) = (self.imagem.largura as i32, self.imagem.altura as i32);
        let mut marca: Vec<bool> = resto.iter().map(|&e| e > ERRADO).collect();
        let mut saida = Vec::new();
        for i in 0..marca.len() {
            if !std::mem::take(&mut marca[i]) {
                continue;
            }
            let mut pontos = vec![((i as i32) % l, (i as i32) / l)];
            let mut erro = 0.0;
            let mut janela = Janela { x0: l, y0: a, x1: 0, y1: 0 };
            let mut k = 0;
            while k < pontos.len() {
                let (x, y) = pontos[k];
                k += 1;
                erro += resto[(y * l + x) as usize].min(1.0);
                janela = Janela { x0: janela.x0.min(x), y0: janela.y0.min(y), x1: janela.x1.max(x + 1), y1: janela.y1.max(y + 1) };
                for (u, v) in em_volta(x, y) {
                    if u >= 0 && v >= 0 && u < l && v < a && std::mem::take(&mut marca[(v * l + u) as usize]) {
                        pontos.push((u, v));
                    }
                }
            }
            if erro >= ZONA {
                saida.push(Falta { pontos, erro, janela });
            }
        }
        saida
    }
}

fn em_volta(x: i32, y: i32) -> impl Iterator<Item = (i32, i32)> {
    (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| (x + dx, y + dy))).filter(move |&p| p != (x, y))
}

fn com_abertura(vista: &Vista, peca: &Peca, anel: &Anel) -> Peca {
    let mut aneis = peca.aneis.clone();
    aneis.push(anel.clone());
    peca.com_aneis(&vista.mapa.desenhador, aneis)
}

/// Onde é que as provas mudam de um valor para o outro, se mudarem uma só vez e as duas partes forem compridas.
fn mudanca(provas: &[(f64, bool)]) -> Option<f64> {
    const PARTE: usize = 4;
    let n = provas.len();
    if n < 2 * PARTE {
        return None;
    }
    let certos = |k: usize, antes: bool| provas.iter().enumerate().filter(|(i, p)| (*i < k) == (p.1 == antes)).count();
    let (k, _, c) = (PARTE..=n - PARTE).flat_map(|k| [true, false].map(|antes| (k, antes, certos(k, antes)))).max_by_key(|m| m.2)?;
    let iguais = provas.iter().filter(|p| p.1).count().max(provas.iter().filter(|p| !p.1).count());
    (c as f64 >= 0.88 * n as f64 && c > iguais + 2).then(|| (provas[k - 1].0 + provas[k].0) / 2.0)
}

/// O contorno inteiro de uma área, como linha que acaba onde começa.
fn fechada(nos: &[No]) -> Anel {
    let mut nos = nos.to_vec();
    nos.push(No { curva: None, ..nos[0] });
    fechar(&nos)
}

/// Uma tinta que pode explicar o que falta, e a parte de cada píxel da janela que ela cobre.
struct Hipotese {
    tinta: Tinta,
    /// Parte do erro que ela explica.
    explica: f64,
    parte: Vec<f32>,
}

impl Vista<'_> {
    fn sem_contorno_cortado(&self, i: usize, peca: &Peca, area: &str, linha: &str) -> Option<(Peca, Vec<Peca>)> {
        let mapa = self.mapa;
        let (area, linha) = (mapa.conjunto.por_codigo.get_key_value(area)?, mapa.conjunto.por_codigo.get_key_value(linha)?);
        let tinta = linha.1.cor_principal()? as Tinta;
        let cor = *mapa.cores.de(tinta);
        // Um ponto do contorno: se ele se vê no desenho e, nesse caso, se falta na imagem.
        let falta = |p: Ponto| -> Option<bool> {
            let j = mapa.janela(Caixa::de([p]).alargar(0.1))?;
            let (x, y) = (p[0].round() as i32, p[1].round() as i32);
            if x < 1 || y < 1 || x + 1 >= mapa.imagem.largura as i32 || y + 1 >= mapa.imagem.altura as i32 {
                return Some(true);
            }
            let t = self.desenhar(j, None);
            t.v.contains(&tinta).then(|| (-1..=1).all(|dy| (-1..=1).all(|dx| {
                let a = mapa.alvo(x + dx, y + dy);
                (0..3).map(|e| (a[e] - cor[e]).abs()).fold(0.0, f32::max) > 90.0
            })))
        };
        let (mut novos, mut linhas) = (Vec::new(), Vec::new());
        let mut cortados = 0;
        for anel in &peca.aneis {
            // Em cada lado, os sítios em que o contorno devia ver-se e se falta.
            let provar = |a: &No, b: Ponto| -> Vec<(f64, bool)> {
                let provas = (norma(menos(b, a.p)) / 1.5) as usize + 1;
                (0..provas).map(|k| (k as f64 + 0.5) / provas as f64).filter_map(|t| {
                    let p = a.curva.map_or_else(|| soma(a.p, vezes(menos(b, a.p), t)), |[c, d]| bezier(&[a.p, c, d, b], t));
                    Some((t, falta(p)?))
                }).collect()
            };
            // Um lado que só em parte foi cortado divide-se.
            let mut nos: Vec<No> = Vec::new();
            let inteiros = abrir(anel);
            for (s, no) in inteiros.iter().enumerate() {
                let (a, b) = (no.p, inteiros[(s + 1) % inteiros.len()].p);
                nos.push(*no);
                if no.curva.is_none() {
                    if let Some(t) = mudanca(&provar(no, b)) {
                        nos.push(No { p: soma(a, vezes(menos(b, a), t)), marca: 0, curva: None });
                    }
                }
            }
            let n = nos.len();
            let mut lado_cortado: Vec<bool> = (0..n).map(|s| {
                let vistos = provar(&nos[s], nos[(s + 1) % n].p);
                vistos.len() >= 3 && vistos.iter().filter(|f| f.1).count() as f64 > 0.7 * vistos.len() as f64
            }).collect();
            // Um lado curto entre dois cortados também o foi.
            for s in 0..n {
                let comprido = norma(menos(nos[(s + 1) % n].p, nos[s].p));
                lado_cortado[s] |= comprido < 6.0 && n > 2 && lado_cortado[(s + n - 1) % n] && lado_cortado[(s + 1) % n];
            }
            novos.push(fechar(&nos));
            let quantos = lado_cortado.iter().filter(|c| **c).count();
            cortados += quantos;
            if quantos == 0 {
                linhas.push(fechada(&nos));
                continue;
            }
            // Os lados seguidos com contorno fazem uma linha.
            for s in (0..n).filter(|&s| !lado_cortado[s] && lado_cortado[(s + n - 1) % n]) {
                let quantos = (0..n).take_while(|k| !lado_cortado[(s + k) % n]).count();
                let mut parte: Vec<No> = (0..=quantos).map(|k| nos[(s + k) % n]).collect();
                parte.last_mut()?.curva = None;
                linhas.push(fechar(&parte));
            }
        }
        if cortados == 0 {
            return None;
        }
        let nova = |(codigo, simbolo): (&String, &Arc<_>), tipo, aneis| Peca::nova(&mapa.desenhador, codigo.as_str().into(), Arc::clone(simbolo), tipo, aneis, 0.0);
        let sem = nova(area, Tipo::Area, novos);
        let linhas: Vec<Peca> = linhas.into_iter().map(|a| nova(linha, Tipo::Linha, vec![a])).collect();
        let formas: Vec<_> = sem.formas.iter().chain(linhas.iter().flat_map(|l| &l.formas)).cloned().collect();
        let comparador = Comparador::novo(self, Some(i), None);
        (comparador.custo(peca).0 - comparador.custo_das_formas(&formas).0 > GANHO).then_some((sem, linhas))
    }

    fn remendo(&self, regras: &Norma, falta: &Falta) -> Option<Remendo> {
        let mapa = self.mapa;
        let j = mapa.janela(falta.janela.caixa().alargar(3.0))?;
        if j.pixeis() > MAIOR {
            return None;
        }
        let l = j.largura();
        let tela = self.desenhar(j, None);
        let desenho = mapa.colorir(&tela);
        let errados: Vec<usize> = falta.pontos.iter().map(|&(x, y)| (y - j.y0) as usize * l + (x - j.x0) as usize).collect();
        // Uma parte pode já estar certa, graças ao que se acrescentou por causa de outra zona.
        let ainda: f64 = errados.iter().map(|&k| mapa.erro(j.x0 + (k % l) as i32, j.y0 + (k / l) as i32, desenho[k]) as f64).sum();
        if ainda < 0.5 * falta.erro as f64 {
            return None;
        }
        let alvo: Vec<Rgb> = (0..desenho.len()).map(|k| mapa.alvo(j.x0 + (k % l) as i32, j.y0 + (k / l) as i32)).collect();
        let tinta_de = |c: &str| mapa.conjunto.por_codigo.get(c).and_then(|s| s.cor_principal()).map(|t| t as Tinta);
        let mut tintas: Vec<Tinta> = regras.linhas.iter().chain(&regras.areas).chain(&regras.pontos).filter_map(|c| tinta_de(c)).collect();
        tintas.sort_unstable();
        tintas.dedup();
        let mut hipoteses: Vec<Hipotese> = tintas.into_iter().filter_map(|t| explicar(t, *mapa.cores.de(t), &desenho, &alvo, &errados)).collect();
        hipoteses.sort_by(|a, b| b.explica.total_cmp(&a.explica));
        let maior = hipoteses.first()?.explica;
        hipoteses.retain(|h| h.explica > 0.5 && h.explica > maior - 0.12);
        hipoteses.truncate(3);

        let comparador = Comparador::novo(self, None, None);
        let mut provas: Vec<(f64, f64, Peca)> = Vec::new();
        let mut continuadas: Vec<(f64, usize, Peca)> = Vec::new();
        let mut melhor: Option<(f64, Remendo)> = None;
        for h in &hipoteses {
            let ligado = ligados(&h.parte, l, &errados, 0.3);
            let mut juntar = |codigo: &str, anel: Anel| {
                let Some(s) = mapa.conjunto.por_codigo.get(codigo) else { return };
                let p = Peca::nova(&mapa.desenhador, codigo.into(), s.clone(), tipo_do_simbolo(s), vec![anel], 0.0);
                let custo = comparador.custo(&p).0;
                if custo < 0.0 {
                    provas.push((custo * h.explica.powi(2), h.explica.powi(2), p));
                }
            };
            let desta = |lista: &[&'static str]| -> Vec<&'static str> { lista.iter().copied().filter(|c| tinta_de(c) == Some(h.tinta)).collect() };
            let centro = |k: usize| [(k % l) as f64 + j.x0 as f64, (k / l) as f64 + j.y0 as f64];
            for codigo in desta(&regras.pontos) {
                let peso: f64 = ligado.iter().map(|&k| h.parte[k] as f64).sum();
                let c = ligado.iter().fold([0.0; 2], |a, &k| soma(a, vezes(centro(k), h.parte[k] as f64 / peso.max(1e-6))));
                juntar(codigo, vec![Vertice::em(c, 0)]);
            }
            for caminho in caminhos(&ligado, &h.parte, l) {
                let pontos: Vec<Ponto> = caminho.into_iter().map(|p| soma(p, [j.x0 as f64, j.y0 as f64])).collect();
                self.continuar(&pontos, h.tinta, j, &mut continuadas);
                // Um resto mais curto do que isto não é um traço.
                if pontos.windows(2).map(|w| norma(menos(w[1], w[0]))).sum::<f64>() < CURTO * mapa.mm {
                    continue;
                }
                let anel: Anel = pontos.into_iter().map(|p| Vertice::em(p, 0)).collect();
                for codigo in desta(&regras.linhas) {
                    juntar(codigo, anel.clone());
                }
            }
            let estreita = if desta(&regras.linhas).is_empty() { MUITO_ESTREITA } else { ESTREITA } * mapa.mm;
            let contornos: Vec<Anel> = [(0.5, 0), (0.3, 0), (0.5, 1)].into_iter().filter_map(|(limite, a_mais)| {
                let dentro = ligados(&h.parte, l, &errados, limite);
                let mut m = vec![false; h.parte.len()];
                for &k in &dentro {
                    // Com mais um píxel a toda a volta, para as aberturas em áreas com contorno.
                    for dy in -a_mais..=a_mais {
                        for dx in -a_mais..=a_mais {
                            let (x, y) = ((k % l) as i32 + dx, (k / l) as i32 + dy);
                            if x >= 0 && y >= 0 && (x as usize) < l && (y as usize) < j.altura() {
                                m[y as usize * l + x as usize] = true;
                            }
                        }
                    }
                }
                let anel: Anel = simplificar(&contorno(&m, l), 0.7).into_iter()
                    .map(|p| Vertice::novo(p[0] + j.x0 as f64, p[1] + j.y0 as f64)).collect();
                (anel.len() >= 3 && largura_media(&anel) > estreita).then_some(anel)
            }).collect();
            let area = desta(&regras.areas).first().copied();
            if let Some(codigo) = area {
                contornos.iter().take(2).for_each(|anel| juntar(codigo, anel.clone()));
            }
            // A área que tapa o que se vê na imagem.
            let Some(tapa) = tinta_mais_vista(&tela, &errados) else { continue };
            for i in self.indices(j).collect::<Vec<_>>() {
                let Some(p) = self.peca(i).filter(|p| p.tipo == Tipo::Area && p.caixa.toca(&j.caixa()) && p.formas.first().is_some_and(|f| p.formas.iter().any(|g| g.cor == tapa) && f.caixa.toca(&j.caixa()))) else { continue };
                let so_isto = Comparador::novo(self, Some(i), Some(j));
                let antes = so_isto.custo(p).0;
                for anel in &contornos {
                    let mut formas = com_abertura(self, p, anel).formas;
                    let por_baixo = area.and_then(|c| Some((c, mapa.conjunto.por_codigo.get(c)?)))
                        .map(|(c, s)| Peca::nova(&mapa.desenhador, c.into(), s.clone(), Tipo::Area, vec![anel.clone()], 0.0));
                    let so_aberta = antes - so_isto.custo_das_formas(&formas).0;
                    formas.extend(por_baixo.iter().flat_map(|p| p.formas.iter().cloned()));
                    let com_fundo = antes - so_isto.custo_das_formas(&formas).0;
                    let (ganho, fundo) = if com_fundo > so_aberta + 1.0 { (com_fundo, por_baixo) } else { (so_aberta, None) };
                    // Uma abertura é uma mudança maior do que um objeto novo, mas ainda se há de ajustar à imagem.
                    let valor = 1.2 * ganho * h.explica.powi(2);
                    if ganho > 2.0 * GANHO && valor > melhor.as_ref().map_or(0.0, |m| m.0) {
                        melhor = Some((valor, Remendo::Abertura(i, anel.clone(), fundo)));
                    }
                }
            }
        }
        provas.sort_by(|a, b| a.0.total_cmp(&b.0));
        provas.truncate(4);
        for (_, certeza, p) in provas {
            let p = if mapa.desenhador.inteiro { self.na_grelha_de(&p, None, false) } else { self.ajustada(&p, None, 0.3) }.unwrap_or(p);
            let ganho = -comparador.custo(&p).0;
            if p.tipo == Tipo::Area && largura_media(&p.aneis[0]) < MUITO_ESTREITA * mapa.mm {
                continue;
            }
            // Os pontos têm significado próprio: uma linha ou uma área quase tão certas são mais prováveis.
            let exige = if p.tipo == Tipo::Ponto { 2.0 * GANHO } else { GANHO };
            let valor = certeza * if p.tipo == Tipo::Ponto { 0.85 * ganho } else { ganho };
            if ganho > exige && valor > melhor.as_ref().map_or(0.0, |m| m.0) {
                melhor = Some((valor, Remendo::Nova(p)));
            }
        }
        continuadas.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, i, p) in continuadas.into_iter().take(3) {
            let p = if mapa.desenhador.inteiro { self.na_grelha_de(&p, Some(i), false) } else { self.ajustada(&p, Some(i), 0.3) }.unwrap_or(p);
            let ganho = self.ganho_da_troca(i, &p);
            // Entre continuar uma linha e juntar outra, continuar.
            if ganho > 0.7 * GANHO && 1.4 * ganho > melhor.as_ref().map_or(0.0, |m| m.0) {
                melhor = Some((1.4 * ganho, Remendo::Troca(i, p)));
            }
        }
        melhor.map(|(_, r)| r)
    }

    fn ganho_da_troca(&self, i: usize, nova: &Peca) -> f64 {
        let comparador = Comparador::novo(self, Some(i), None);
        self.peca(i).map_or(0.0, |p| comparador.custo(p).0) - comparador.custo(nova).0
    }

    /// As linhas da mesma tinta que acabam junto deste caminho, levadas até à outra ponta dele.
    fn continuar(&self, caminho: &[Ponto], tinta: Tinta, j: Janela, saida: &mut Vec<(f64, usize, Peca)>) {
        const PERTO: f64 = 3.0;
        for i in self.indices(j).collect::<Vec<_>>() {
            let Some(p) = self.peca(i).filter(|p| p.tipo == Tipo::Linha && p.simbolo.cor_principal() == Some(tinta as _) && p.simbolo.traco_simples()) else { continue };
            let anel = &p.aneis[0];
            if anel.len() < 2 || norma(menos(anel[0].p(), anel[anel.len() - 1].p())) < 1e-6 {
                continue;
            }
            for do_fim in [true, false] {
                let ponta = if do_fim { anel[anel.len() - 1] } else { anel[0] };
                for ao_contrario in [false, true] {
                    let mut c = caminho.to_vec();
                    if ao_contrario {
                        c.reverse();
                    }
                    if norma(menos(c[0], ponta.p())) > PERTO {
                        continue;
                    }
                    // Com a ponta onde está, ou a deslizar até à do caminho.
                    for desliza in [true, false] {
                        let curva = if do_fim { anel.len() > 3 && anel[anel.len() - 4].curvo() } else { anel[0].curvo() };
                        if desliza && curva {
                            continue;
                        }
                        let mut novos: Vec<Vertice> = c[1..].iter().map(|&q| Vertice::em(q, 0)).collect();
                        let resto = if desliza { 1 } else { 0 };
                        let novo: Anel = if do_fim {
                            anel[..anel.len() - resto].iter().copied().chain(novos).collect()
                        } else {
                            novos.reverse();
                            novos.into_iter().chain(anel[resto..].iter().copied()).collect()
                        };
                        if novo.len() < 2 {
                            continue;
                        }
                        let nova = p.com_aneis(&self.mapa.desenhador, vec![novo]);
                        let ganho = self.ganho_da_troca(i, &nova);
                        if ganho > 0.0 {
                            saida.push((ganho, i, nova));
                        }
                    }
                }
            }
        }
    }
}

/// Largura de uma faixa com a mesma área e o mesmo contorno.
fn largura_media(anel: &Anel) -> f64 {
    let (mut dobro, mut volta) = (0.0, 0.0);
    for (i, a) in anel.iter().enumerate() {
        let b = anel[(i + 1) % anel.len()];
        dobro += a.x * b.y - b.x * a.y;
        volta += (a.x - b.x).hypot(a.y - b.y);
    }
    dobro.abs() / f64::max(volta, 1e-6)
}

/// Que parte do erro se explica com uma tinta por cima do que está desenhado.
fn explicar(tinta: Tinta, cor: Rgb, desenho: &[Rgb], alvo: &[Rgb], errados: &[usize]) -> Option<Hipotese> {
    let quadrado = |a: Rgb, b: Rgb| (0..3).map(|e| (a[e] - b[e]).powi(2)).sum::<f32>();
    let parte: Vec<f32> = desenho.iter().zip(alvo).map(|(d, a)| {
        let n = quadrado(cor, *d);
        if n < 300.0 { 0.0 } else { ((0..3).map(|e| (a[e] - d[e]) * (cor[e] - d[e])).sum::<f32>() / n).clamp(0.0, 1.0) }
    }).collect();
    let (mut total, mut fica) = (0.0f64, 0.0f64);
    for &k in errados {
        let t = parte[k];
        let mistura = [0, 1, 2].map(|e| desenho[k][e] + t * (cor[e] - desenho[k][e]));
        total += quadrado(alvo[k], desenho[k]) as f64;
        fica += quadrado(alvo[k], mistura) as f64;
    }
    (total > 0.0).then(|| Hipotese { tinta, explica: 1.0 - fica / total, parte })
}

/// Os píxeis com tinta a partir do limite que se ligam aos errados.
fn ligados(parte: &[f32], l: usize, errados: &[usize], limite: f32) -> Vec<usize> {
    let mut livre: Vec<bool> = parte.iter().map(|&t| t >= limite).collect();
    let mut saida: Vec<usize> = errados.iter().copied().filter(|&k| std::mem::take(&mut livre[k])).collect();
    let mut i = 0;
    while i < saida.len() {
        let (x, y) = ((saida[i] % l) as i32, (saida[i] / l) as i32);
        i += 1;
        for (u, v) in em_volta(x, y) {
            if u >= 0 && v >= 0 && (u as usize) < l && (v as usize) < livre.len() / l {
                let k = v as usize * l + u as usize;
                if std::mem::take(&mut livre[k]) {
                    saida.push(k);
                }
            }
        }
    }
    saida
}

/// A tinta que mais se vê nos píxeis errados.
fn tinta_mais_vista(tela: &Tela, errados: &[usize]) -> Option<Tinta> {
    let (l, fino) = (tela.janela.largura(), tela.fino);
    let mut conta: HashMap<Tinta, usize> = HashMap::new();
    for &k in errados {
        for s in 0..fino * fino {
            *conta.entry(tela.v[((k / l) * fino + s / fino) * l * fino + (k % l) * fino + s % fino]).or_default() += 1;
        }
    }
    conta.into_iter().max_by_key(|&(t, n)| (n, t)).map(|(t, _)| t)
}

/// Eixos possíveis de um traço com estes píxeis: o caminho entre as duas pontas, com poucos vértices, e o lado direito.
fn caminhos(quais: &[usize], parte: &[f32], l: usize) -> Vec<Vec<Ponto>> {
    if quais.len() < 3 {
        return Vec::new();
    }
    let lugar: HashMap<usize, usize> = quais.iter().enumerate().map(|(i, &k)| (k, i)).collect();
    // Caminho mais curto a partir de um píxel, preferindo os que têm mais tinta.
    let percorrer = |de: usize| -> (Vec<f32>, Vec<usize>) {
        let mut custo = vec![f32::INFINITY; quais.len()];
        let mut antes = vec![usize::MAX; quais.len()];
        custo[de] = 0.0;
        let mut fila = VecDeque::from([de]);
        while let Some(i) = fila.pop_front() {
            let (x, y) = ((quais[i] % l) as i32, (quais[i] / l) as i32);
            for (u, v) in em_volta(x, y) {
                if u < 0 || v < 0 || u as usize >= l {
                    continue;
                }
                let Some(&n) = lugar.get(&(v as usize * l + u as usize)) else { continue };
                let passo = if u != x && v != y { 1.41 } else { 1.0 };
                let c = custo[i] + passo * (1.6 - parte[quais[n]]);
                if c + 1e-4 < custo[n] {
                    (custo[n], antes[n]) = (c, i);
                    fila.push_back(n);
                }
            }
        }
        (custo, antes)
    };
    let longe = |custo: &[f32]| custo.iter().enumerate().filter(|c| c.1.is_finite()).max_by(|a, b| a.1.total_cmp(b.1)).map(|c| c.0);
    let (Some(a), centro) = (longe(&percorrer(0).0), |i: usize| {
        // O meio da tinta à volta do píxel.
        let (x, y) = ((quais[i] % l) as i32, (quais[i] / l) as i32);
        let (mut s, mut t) = ([0.0; 2], 0.0);
        for (u, v) in em_volta(x, y).chain([(x, y)]) {
            if u >= 0 && v >= 0 && (u as usize) < l && lugar.contains_key(&(v as usize * l + u as usize)) {
                let w = parte[v as usize * l + u as usize] as f64;
                (s, t) = (soma(s, vezes([u as f64, v as f64], w)), t + w);
            }
        }
        vezes(s, 1.0 / f64::max(t, 1e-6))
    }) else { return Vec::new() };
    let (custo, antes) = percorrer(a);
    let Some(mut i) = longe(&custo) else { return Vec::new() };
    let mut pontos = Vec::new();
    while i != usize::MAX {
        pontos.push(centro(i));
        i = antes[i];
    }
    if pontos.len() < 3 {
        return Vec::new();
    }
    let mut saida = vec![vec![pontos[0], pontos[pontos.len() - 1]]];
    let dobrado = simplificar_aberto(&pontos, 0.8);
    if dobrado.len() > 2 {
        saida.push(dobrado);
    }
    for c in &mut saida {
        // O meio da tinta fica aquém das pontas.
        let n = c.len();
        c[0] = soma(c[0], vezes(unitario(menos(c[0], c[1])), 0.8));
        c[n - 1] = soma(c[n - 1], vezes(unitario(menos(c[n - 1], c[n - 2])), 0.8));
    }
    saida
}

fn simplificar_aberto(p: &[Ponto], tolerancia: f64) -> Vec<Ponto> {
    let (a, b) = (p[0], p[p.len() - 1]);
    let pior = p.iter().enumerate().map(|(i, q)| (i, ao_segmento(*q, a, b))).max_by(|x, y| x.1.total_cmp(&y.1));
    match pior {
        Some((i, d)) if d > tolerancia && i > 0 && i + 1 < p.len() => {
            let mut saida = simplificar_aberto(&p[..=i], tolerancia);
            saida.pop();
            saida.extend(simplificar_aberto(&p[i..], tolerancia));
            saida
        }
        _ => vec![a, b],
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn um_traco_dobrado_tem_tres_vertices() {
        let l = 30;
        let mut parte = vec![0.0; l * 30];
        (3..20).for_each(|x| parte[5 * l + x] = 1.0);
        (5..22).for_each(|y| parte[y * l + 19] = 1.0);
        let quais: Vec<usize> = (0..parte.len()).filter(|&k| parte[k] > 0.0).collect();
        let c = caminhos(&quais, &parte, l);
        assert_eq!(c.len(), 2);
        assert_eq!(c[1].len(), 3, "{:?}", c[1]);
        assert!(norma(menos(c[1][1], [19.0, 5.0])) < 1.5);
    }

    #[test]
    fn a_tinta_que_falta_explica_o_erro() {
        let (bege, preto) = ([240.0, 200.0, 165.0], [0.0, 0.0, 0.0]);
        let desenho = vec![bege; 4];
        let alvo = vec![bege, preto, bege.map(|v| v / 2.0), bege];
        let h = explicar(1, preto, &desenho, &alvo, &[1, 2]).unwrap();
        assert!(h.explica > 0.99 && (h.parte[2] - 0.5).abs() < 0.01 && h.parte[0] == 0.0);
        assert!(explicar(2, [0.0, 160.0, 230.0], &desenho, &alvo, &[1, 2]).unwrap().explica < 0.8);
    }
}
