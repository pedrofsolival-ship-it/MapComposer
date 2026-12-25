//! Vedações e escarpas: um traço com riscos de um só lado é um só símbolo, com um significado próprio.
//!
//! Os riscos reconhecem-se primeiro como traços soltos. Aqui juntam-se à linha de onde saem: aos pares, é uma
//! vedação intransponível (518); um a um e inclinados, uma transponível (516); a direito e seguidos, uma escarpa
//! (201 ou 202.1). O símbolo distribui os riscos por igual; se na imagem estão noutro sítio, a linha recebe pontos
//! de traço, que dividem essa contagem.

use mapcomposer_comum::desenho::posicoes;
use mapcomposer_comum::geometria::*;
use mapcomposer_comum::omap::{Objeto, Tipo};
use mapcomposer_comum::vetor::cruzamento;
use rayon::prelude::*;

use crate::simbolos::MURO_LISO;

/// Da ponta ao primeiro símbolo e entre símbolos, em mm.
fn espacos(codigo: &str) -> (f64, f64) {
    match codigo {
        "513.1" | "516" | "518" => (1.875, 3.75),
        "513.2" => (0.95, 1.9),
        _ => (0.18, 0.75),
    }
}

/// Distância entre os dois riscos de um par, em mm.
const PAR: f64 = 0.9;

/// Onde o símbolo põe os riscos num troço. Diz-se de cada lado dele se é uma ponta da linha ou um ponto de traço.
fn riscos_do_simbolo(codigo: &str, comprimento: f64, pontas: [bool; 2]) -> Vec<f64> {
    let (fim, passo) = espacos(codigo);
    posicoes(comprimento, pontas.map(|ponta| if ponta { fim } else { passo / 2.0 }), passo, pontas == [true; 2])
}

/// Uma linha medida ao longo do seu comprimento.
pub struct Linha {
    anel: Anel,
    pontos: Vec<Ponto>,
    /// Distância de cada ponto ao início.
    s: Vec<f64>,
}

/// Um lado ou uma curva: do sítio onde começa àquele onde acaba.
struct Lado {
    s: (f64, f64),
    p: Vec<Ponto>,
}

impl Linha {
    pub fn nova(anel: Anel) -> Self {
        let mut pontos = Vec::new();
        for v in lados(&anel, false) {
            pontos.push(anel[v].p());
            if anel[v].curvo() {
                let p = curva_em(&anel, v);
                pontos.extend((1..8).map(|i| bezier(&p, f64::from(i) / 8.0)));
            }
        }
        pontos.extend(anel.last().map(|v| v.p()));
        let mut s = vec![0.0];
        pontos.windows(2).for_each(|w| s.push(s[s.len() - 1] + norma(menos(w[1], w[0])).max(1e-9)));
        Linha { anel, pontos, s }
    }

    pub fn total(&self) -> f64 {
        self.s[self.s.len() - 1]
    }

    fn direcao(&self, i: usize) -> Ponto {
        unitario(menos(self.pontos[i + 1], self.pontos[i]))
    }

    /// Ponto da linha mais próximo: posição e distância, positiva à direita de quem a segue.
    pub fn pe(&self, p: Ponto) -> (f64, f64) {
        (0..self.pontos.len() - 1).map(|i| {
            let u = self.direcao(i);
            let d = menos(p, self.pontos[i]);
            let t = escalar(d, u).clamp(0.0, self.s[i + 1] - self.s[i]);
            let longe = norma(menos(d, vezes(u, t)));
            (self.s[i] + t, if u[0] * d[1] - u[1] * d[0] >= 0.0 { longe } else { -longe })
        }).min_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap()
    }

    /// O ponto a uma distância do início, e a direção aí.
    pub fn em(&self, s: f64) -> (Ponto, Ponto) {
        let i = self.s.partition_point(|&x| x <= s).clamp(1, self.pontos.len() - 1) - 1;
        let u = self.direcao(i);
        (soma(self.pontos[i], vezes(u, s - self.s[i])), u)
    }

    fn lados(&self) -> Vec<Lado> {
        let mut k = 0;
        lados(&self.anel, false).into_iter().map(|v| {
            let curva = self.anel[v].curvo();
            let (de, ate) = (k, k + if curva { 8 } else { 1 });
            k = ate;
            Lado { s: (self.s[de], self.s[ate]), p: if curva { curva_em(&self.anel, v).to_vec() } else { vec![self.anel[v].p(), self.anel[v + 1].p()] } }
        }).collect()
    }

    /// A parte da linha entre duas posições.
    pub fn fatia(&self, a: f64, b: f64) -> Anel {
        let mut saida: Anel = Vec::new();
        let mut fim = None;
        for Lado { s, p } in self.lados() {
            let (x, y) = (a.max(s.0), b.min(s.1));
            if y - x < 1e-3 {
                continue;
            }
            let (t0, t1) = (self.parametro(s, x), self.parametro(s, y));
            let q = if let [p, q] = p[..] {
                [t0, t1].map(|t| soma(p, vezes(menos(q, p), t))).to_vec()
            } else {
                parte_da_curva(p, t0, t1)
            };
            saida.push(Vertice::em(q[0], if q.len() == 4 { CURVA } else { 0 }));
            saida.extend(q[1..q.len() - 1].iter().map(|&c| Vertice::em(c, 0)));
            fim = q.last().copied();
        }
        saida.extend(fim.map(|p| Vertice::em(p, 0)));
        saida
    }

    /// A mesma linha sem as torções das pontas. Onde ela encosta a outro traço fica às vezes um gancho, que a faz mais
    /// comprida do que é e tira os riscos do sítio.
    fn sem_ganchos(self, mm: f64) -> Self {
        let total = self.total();
        let gancho = |ponta: f64, sentido: f64| {
            let inicio = self.em(ponta).0;
            (4..=20).map(|k| 0.05 * f64::from(k) * mm).filter(|&d| d < 0.5 * total).filter_map(|d| {
                let corda = menos(self.em(ponta + sentido * d).0, inicio);
                let (u, sobra) = (unitario(corda), d - norma(corda));
                let desvio = (1..20).map(|i| {
                    let q = menos(self.em(ponta + sentido * d * f64::from(i) / 20.0).0, inicio);
                    (q[0] * u[1] - q[1] * u[0]).abs()
                }).fold(0.0, f64::max);
                // Um arco também é mais comprido do que a corda, mas muito menos para o mesmo desvio.
                let de_arco = 8.0 * desvio * desvio / (3.0 * d);
                (sobra > (0.06 * mm).max(2.5 * de_arco) && desvio < 0.15 * mm).then_some((sobra, d))
            }).reduce(|a, b| if b.0 > a.0 + 0.01 * mm { b } else { a }).map(|g| g.1)
        };
        let (a, b) = (gancho(0.0, 1.0), gancho(total, -1.0));
        if a.is_none() && b.is_none() {
            return self;
        }
        let mut anel = self.fatia(a.unwrap_or(0.0), total - b.unwrap_or(0.0));
        if a.is_some() {
            anel.insert(0, Vertice::em(self.pontos[0], 0));
        }
        if b.is_some() {
            anel.push(Vertice::em(self.em(total).0, 0));
        }
        Linha::nova(anel)
    }

    /// A mesma linha com as quinas vivas que se perderam numa curva muito apertada, onde a imagem as tem.
    fn com_quinas(self, escuro: &impl Fn(Ponto) -> bool, mm: f64) -> Self {
        let total = self.total();
        // Onde se cruzam os dois braços à volta de cada sítio, e a que distância da linha.
        let quina = |s: f64| {
            let braco = |a: f64, b: f64| {
                let (p, q) = (self.em(a).0, self.em(b).0);
                let u = unitario(menos(q, p));
                let torto = (1..6).any(|i| {
                    let x = menos(self.em(a + (b - a) * f64::from(i) / 6.0).0, p);
                    (x[0] * u[1] - x[1] * u[0]).abs() > 0.04 * mm
                });
                (!torto).then_some((p, u))
            };
            let (antes, depois) = (braco(s - 0.6 * mm, s - 0.22 * mm)?, braco(s + 0.22 * mm, s + 0.6 * mm)?);
            let x = cruzamento(antes, depois).filter(|_| escalar(antes.1, depois.1) < 0.7)?;
            let longe = norma(menos(x, self.em(s).0));
            // Numa quina arredondada não há tinta no bico de fora.
            let fora = unitario(menos(antes.1, depois.1));
            (longe < 0.15 * mm && escuro(soma(x, vezes(fora, 0.19 * mm)))).then_some((longe, s, x))
        };
        let candidatas = (0..).map(|k| (0.6 + 0.02 * f64::from(k)) * mm).take_while(|s| *s < total - 0.6 * mm)
            .filter_map(quina);
        let mut achadas: Vec<(f64, f64, Ponto)> = Vec::new();
        for c in candidatas {
            match achadas.last_mut() {
                Some(a) if c.1 - a.1 < 0.6 * mm => if c.0 < a.0 { *a = c },
                _ => achadas.push(c),
            }
        }
        achadas.retain(|a| a.0 > 0.04 * mm); // as outras já lá estão
        if achadas.is_empty() {
            return self;
        }
        let (mut anel, mut inicio) = (Anel::new(), 0.0);
        for (_, s, x) in achadas {
            anel.extend(self.fatia(inicio, s - 0.25 * mm));
            anel.push(Vertice::em(x, 0));
            inicio = s + 0.25 * mm;
        }
        anel.extend(self.fatia(inicio, total));
        Linha::nova(anel)
    }

    /// Parâmetro de um lado, de 0 a 1, a uma distância do início da linha.
    fn parametro(&self, lado: (f64, f64), s: f64) -> f64 {
        if s <= lado.0 {
            return 0.0;
        } else if s >= lado.1 {
            return 1.0;
        }
        let (i, j) = (self.s.partition_point(|&x| x < lado.0), self.s.partition_point(|&x| x < lado.1));
        let k = self.s.partition_point(|&x| x <= s) - 1;
        ((k - i) as f64 + (s - self.s[k]) / (self.s[k + 1] - self.s[k])) / (j - i) as f64
    }

    /// Posições das quinas.
    fn quinas(&self) -> Vec<f64> {
        self.lados().windows(2).filter_map(|w| {
            let (p, q) = (&w[0].p, &w[1].p);
            let (u, v) = (menos(p[p.len() - 1], p[p.len() - 2]), menos(q[1], q[0]));
            ((u[0] * v[1] - u[1] * v[0]).atan2(escalar(u, v)).abs() > 35f64.to_radians()).then_some(w[0].s.1)
        }).collect()
    }

    fn inversa(&self) -> Linha {
        let mut anel: Anel = Vec::new();
        for l in self.lados().iter().rev() {
            anel.push(Vertice::em(l.p[l.p.len() - 1], if l.p.len() == 4 { CURVA } else { 0 }));
            anel.extend(l.p[1..l.p.len() - 1].iter().rev().map(|&p| Vertice::em(p, 0)));
        }
        anel.push(Vertice::em(self.pontos[0], 0));
        Linha::nova(anel)
    }

    /// A linha com pontos de traço nas posições indicadas.
    pub fn dividida(&self, cortes: &[f64]) -> Anel {
        let limites: Vec<f64> = [0.0].into_iter().chain(cortes.iter().copied()).chain([self.total()]).collect();
        let mut saida: Anel = Vec::new();
        for w in limites.windows(2) {
            let mut parte = self.fatia(w[0], w[1]);
            if parte.is_empty() {
                continue;
            }
            if saida.pop().is_some() {
                parte[0].marca |= TRACO;
            }
            saida.append(&mut parte);
        }
        saida
    }
}

/// A parte de uma curva de Bézier entre dois valores do parâmetro.
fn parte_da_curva(p: Vec<Ponto>, a: f64, b: f64) -> Vec<Ponto> {
    let dividir = |q: Vec<Ponto>, t: f64| {
        let (mut antes, mut depois, mut n) = (vec![q[0]], vec![q[q.len() - 1]], q);
        while n.len() > 1 {
            n = n.windows(2).map(|w| soma(w[0], vezes(menos(w[1], w[0]), t))).collect();
            antes.push(n[0]);
            depois.insert(0, n[n.len() - 1]);
        }
        (antes, depois)
    };
    let p = if b < 1.0 { dividir(p, b).0 } else { p };
    if a > 0.0 { dividir(p, a / b).1 } else { p }
}

/// Um traço curto que pode ser o risco de um símbolo.
struct Risco {
    /// O objeto de onde vem.
    objeto: usize,
    p: Ponto,
    q: Ponto,
}

/// Um risco que sai de uma linha: onde, de que lado e qual.
#[derive(Clone, Copy)]
struct Saida {
    s: f64,
    lado: f64,
    risco: usize,
}

/// Troca as linhas com riscos soltos pelos símbolos que os têm.
pub fn juntar_riscos(objetos: &mut Vec<Objeto>, mm: f64) {
    juntar(objetos, mm, escarpas);
    juntar(objetos, mm, vedacoes);
}

/// Uma parte de uma linha que passa a ter outro símbolo.
struct Parte {
    a: f64,
    b: f64,
    lado: f64,
    codigo: &'static str,
    /// Onde se veem os riscos, ou o meio dos pares.
    vistos: Vec<f64>,
    riscos: Vec<usize>,
}

fn juntar(objetos: &mut Vec<Objeto>, mm: f64, procurar: fn(&Linha, bool, &[&Risco], f64) -> Vec<Parte>) {
    let riscos: Vec<Risco> = objetos.iter().enumerate().filter(|(_, o)| {
        o.tipo == Tipo::Linha && matches!(o.codigo.as_str(), "501.1" | MURO_LISO | "505.9" | "202.3") && o.aneis[0].len() <= 7
    }).filter_map(|(k, o)| {
        let a = &o.aneis[0];
        (0.28 * mm..0.95 * mm).contains(&Linha::nova(a.clone()).total()).then(|| Risco { objeto: k, p: a[0].p(), q: a[a.len() - 1].p() })
    }).collect();
    let mut usados = vec![false; objetos.len()];
    let mut novos = Vec::new();
    for k in 0..objetos.len() {
        let o = &objetos[k];
        if usados[k] || o.tipo != Tipo::Linha || !matches!(o.codigo.as_str(), "515" | MURO_LISO | "202.3") {
            continue;
        }
        let linha = Linha::nova(o.aneis[0].clone());
        let caixa = Caixa::de(linha.pontos.iter().copied()).alargar(mm);
        let perto: Vec<&Risco> = riscos.iter().filter(|r| r.objeto != k && !usados[r.objeto] && caixa.toca(&Caixa::de([r.p, r.q]))).collect();
        let mut partes = procurar(&linha, o.codigo == "515", &perto, mm);
        partes.sort_by(|x, y| x.a.total_cmp(&y.a));
        let novo = |codigo: &str, anel| Objeto { codigo: codigo.into(), tipo: Tipo::Linha, aneis: vec![anel], angulo: 0.0 };
        let mut fim = 0.0;
        for mut p in partes {
            p.a = p.a.max(fim);
            if p.b - p.a < 0.5 * mm {
                continue;
            }
            if p.a - fim > 0.3 * mm {
                novos.push(novo(&o.codigo, linha.fatia(fim, p.a)));
            }
            let mut parte = Linha::nova(linha.fatia(p.a, p.b));
            let mut vistos: Vec<f64> = p.vistos.iter().map(|s| s - p.a).collect();
            // Os riscos ficam à direita de quem segue a linha.
            if p.lado < 0.0 {
                parte = parte.inversa();
                vistos = vistos.iter().rev().map(|s| parte.total() - s).collect();
            }
            let cortes = cortes(p.codigo, &parte, &vistos, mm);
            novos.push(novo(p.codigo, parte.dividida(&cortes)));
            p.riscos.iter().for_each(|&r| usados[r] = true);
            usados[k] = true;
            fim = p.b;
        }
        if usados[k] && linha.total() - fim > 0.3 * mm {
            novos.push(novo(&o.codigo, linha.fatia(fim, linha.total())));
        }
    }
    let mut fica = usados.iter().map(|u| !u);
    objetos.retain(|_| fica.next().unwrap());
    objetos.append(&mut novos);
}

/// Põe os riscos das escarpas onde a imagem os tem. O símbolo distribui-os por igual em toda a linha; quem desenha
/// o mapa muda isso com pontos de traço, e com vários muito juntos onde não quer riscos, como nas quinas.
pub fn acertar_escarpas(objetos: &mut [Objeto], escuro: impl Fn(Ponto) -> bool + Sync, mm: f64) {
    objetos.par_iter_mut().filter(|o| o.tipo == Tipo::Linha && matches!(o.codigo.as_str(), "201" | "202.1")).for_each(|o| {
        let anel = &mut o.aneis[0];
        anel.iter_mut().for_each(|v| v.marca &= !TRACO);
        let linha = Linha::nova(anel.clone()).sem_ganchos(mm).com_quinas(&escuro, mm);
        *anel = linha.anel.clone();
        if let Some(cortes) = cortes_da_escarpa(&o.codigo, &linha, &escuro, mm) {
            *anel = linha.dividida(&cortes);
        }
    });
}

/// Os riscos que se veem à direita da linha, e os troços em que outro traço os pode tapar, em mm.
fn riscos_a_vista(linha: &Linha, escuro: &impl Fn(Ponto) -> bool, mm: f64) -> (Vec<f64>, Vec<[f64; 2]>) {
    [0.34, 0.42, 0.5, 0.6].map(|longe| {
        let (mut riscos, mut tapado, mut inicio) = (Vec::new(), Vec::new(), None);
        let n = (linha.total() / 0.25) as usize;
        for k in 0..=n + 1 {
            let s = k as f64 * 0.25;
            let (p, u) = linha.em(s.min(linha.total()));
            let preto = k <= n && escuro(soma(p, vezes([-u[1], u[0]], longe * mm)));
            match (inicio, preto) {
                (None, true) => inicio = Some(s),
                (Some(a), false) => {
                    let (a, b): (f64, f64) = (a / mm, s / mm);
                    if (0.07..0.32).contains(&(b - a)) {
                        riscos.push((a + b) / 2.0);
                    } else if b - a >= 0.32 {
                        tapado.push([a, b]);
                    }
                    inicio = None;
                }
                _ => {}
            }
        }
        (riscos, tapado)
    }).into_iter().rev().max_by_key(|m| m.0.len()).expect("há quatro distâncias")
}

/// Os pontos de traço que põem os riscos de uma escarpa onde se veem, se o símbolo não o fizer sozinho.
fn cortes_da_escarpa(codigo: &str, linha: &Linha, escuro: &impl Fn(Ponto) -> bool, mm: f64) -> Option<Vec<f64>> {
    /// Mais curto do que isto, um troço não tem riscos; na ponta da linha, nem com metade.
    const VAZIO: f64 = 0.33;
    let (total, (_, passo)) = (linha.total() / mm, espacos(codigo));
    let (vistos, tapado) = riscos_a_vista(linha, escuro, mm);
    let escondido = |s: f64| tapado.iter().any(|t| (t[0] - 0.12..t[1] + 0.12).contains(&s));
    let falhas = |cortes: &[f64]| {
        let limites: Vec<f64> = [0.0].into_iter().chain(cortes.iter().copied()).chain([total]).collect();
        let ultimo = limites.len() - 2;
        let previstos: Vec<f64> = (0..=ultimo).flat_map(|i| {
            riscos_do_simbolo(codigo, limites[i + 1] - limites[i], [i == 0, i == ultimo]).into_iter().map(move |s| (i, s))
        }).map(|(i, s)| limites[i] + s).collect();
        let longe = |s: f64, de: &[f64]| de.iter().all(|d| (d - s).abs() > 0.13);
        vistos.iter().filter(|&&v| longe(v, &previstos)).count() + previstos.iter().filter(|&&p| !escondido(p) && longe(p, &vistos)).count()
    };
    let antes = falhas(&[]);
    if vistos.is_empty() || antes == 0 {
        return None;
    }
    // Cada série de riscos seguidos é um troço, que começa e acaba meio intervalo para lá deles.
    let mut series: Vec<(f64, f64, usize)> = Vec::new();
    for &v in &vistos {
        if let Some((_, fim, n)) = series.last_mut() {
            let d = (v - *fim) / passo;
            let faltam = d.round().max(1.0) as usize - 1;
            let previsto = |i: usize| *fim + (v - *fim) * i as f64 / (faltam + 1) as f64;
            if (0.78..1.25).contains(&(d / (faltam + 1) as f64)) && (1..=faltam).all(|i| escondido(previsto(i))) {
                (*fim, *n) = (v, *n + faltam + 1);
                continue;
            }
        }
        series.push((v, v, 1));
    }
    let inteiros: Vec<([f64; 2], usize)> = series.iter().map(|&(a, b, n)| {
        let meio = if n > 1 { (b - a) / (n - 1) as f64 / 2.0 } else { passo / 2.0 };
        ([a - meio, b + meio], n)
    }).collect();
    let cortar = |[inicio, fim, a_meio]: [bool; 3]| {
        let mut trocos = inteiros.clone();
        for i in 1..trocos.len() {
            let ([a, b], n, antes) = (trocos[i].0, trocos[i].1, trocos[i - 1].1);
            let ate = trocos[i - 1].0[1];
            if a < ate {
                // Encurtar um troço comprido desloca-lhe os riscos todos; num curto quase não se nota.
                let m = if a_meio { (a + ate) / 2.0 } else if antes > n { ate } else { a };
                (trocos[i - 1].0[1], trocos[i].0) = (m, [m, b]);
            }
        }
        let mut trocos: Vec<[f64; 2]> = trocos.into_iter().map(|t| [t.0[0].max(0.0), t.0[1].min(total)]).filter(|t| t[1] - t[0] > 0.05).collect();
        // Junto às pontas da linha, o primeiro risco fica mais perto.
        if let Some(t) = trocos.first_mut().filter(|t| t[0] < 0.28) {
            t[0] = if inicio { 0.0 } else { t[0].max(0.04) };
        }
        if let Some(t) = trocos.last_mut().filter(|t| t[1] > total - 0.28) {
            t[1] = if fim { total } else { t[1].min(total - 0.04) };
        }
        let mut cortes: Vec<f64> = Vec::new();
        let mut vazio = |a: f64, b: f64| {
            let (primeiro, ultimo) = (a <= 0.0, b >= total);
            let (de, ate) = (if primeiro { b.min(0.12) } else { a }, if ultimo { a.max(total - 0.12) } else { b });
            let partes = ((ate - de) / VAZIO).ceil().max(1.0) as usize;
            cortes.extend((0..=partes).map(|i| de + (ate - de) * i as f64 / partes as f64));
        };
        let mut fim = 0.0;
        for t in &trocos {
            if t[0] > fim + 0.02 {
                vazio(fim, t[0]);
            } else if t[0] > 0.0 {
                vazio(t[0], t[0]);
            }
            fim = t[1];
        }
        if fim < total - 0.02 {
            vazio(fim, total);
        }
        cortes.sort_by(f64::total_cmp);
        cortes.dedup_by(|a, b| *a - *b < 0.03);
        cortes.retain(|c| (0.03..total - 0.03).contains(c));
        cortes
    };
    let (depois, cortes) = (0..8).map(|k| cortar([k & 1 == 0, k & 2 == 0, k & 4 == 0])).map(|c| (falhas(&c), c)).min_by_key(|c| (c.0, c.1.len()))?;
    (depois < antes).then(|| cortes.into_iter().map(|c| c * mm).collect())
}

/// Os sítios, ao longo da linha, onde a contagem dos símbolos tem de recomeçar para eles caírem nos que se veem.
pub fn cortes(codigo: &str, linha: &Linha, vistos: &[f64], mm: f64) -> Vec<f64> {
    let total = linha.total() / mm;
    let vistos: Vec<f64> = vistos.iter().map(|s| s / mm).collect();
    let quinas: Vec<f64> = linha.quinas().into_iter().map(|c| c / mm).filter(|c| (0.4..total - 0.4).contains(c)).collect();
    // Nas quinas é natural que a contagem recomece; os muros e as vedações podem fazê-lo em qualquer sítio, mas os
    // riscos de uma escarpa são tantos que não se sabe onde.
    let mut nos: Vec<(f64, f64)> = quinas.iter().map(|&c| (c, 0.3)).collect();
    if espacos(codigo).1 > 1.0 {
        let passo = f64::max(0.1, total / 300.0);
        nos.extend((0..).map(|i| 0.5 + f64::from(i) * passo).take_while(|&s| s < total - 0.45).map(|s| (s, 1.5)));
    }
    nos.sort_by(|a, b| a.0.total_cmp(&b.0));
    nos.insert(0, (0.0, 0.0));
    nos.push((total, 0.0));
    let ultimo = nos.len() - 1;
    let custo = |i: usize, j: usize| {
        let (a, b) = (nos[i].0, nos[j].0);
        let previstos: Vec<f64> = riscos_do_simbolo(codigo, b - a, [i == 0, j == ultimo]).into_iter().map(|s| a + s).collect();
        let (mut desvio, mut n) = (0.0, 0);
        for v in vistos.iter().filter(|v| (a..b).contains(*v)) {
            let longe = previstos.iter().map(|p| (p - v).abs()).fold(1.0, f64::min);
            desvio += (longe / 0.15).powi(2).min(25.0);
            n += 1;
        }
        // Um símbolo previsto pode estar tapado na imagem; os que se veem têm de lá estar. Num troço muito curto o
        // OCAD não desenha nenhum, mas o Mapper desenha.
        desvio + 4.0 * previstos.len().saturating_sub(n) as f64 + if previstos.is_empty() { 1.0 } else { 0.0 }
    };
    // O melhor modo de chegar a cada nó: custo e nó anterior.
    let mut melhor: Vec<(f64, usize)> = vec![(0.0, 0)];
    for j in 1..=ultimo {
        melhor.push((0..j).map(|i| (melhor[i].0 + custo(i, j) + nos[i].1, i)).min_by(|x, y| x.0.total_cmp(&y.0)).unwrap());
    }
    let (mut saida, mut j) = (Vec::new(), melhor[ultimo].1);
    while j > 0 {
        saida.push(nos[j].0 * mm);
        j = melhor[j].1;
    }
    saida.reverse();
    saida
}

/// Riscos que saem da linha a direito, seguidos e do mesmo lado: pelo menos três.
fn escarpas(linha: &Linha, grossa: bool, riscos: &[&Risco], mm: f64) -> Vec<Parte> {
    if linha.total() < 1.6 * mm {
        return Vec::new();
    }
    let passo = 0.75 * mm;
    let mut achados: Vec<Saida> = riscos.iter().filter_map(|r| {
        let (p, q, a, b) = virar(linha, r);
        if a.abs() > 0.45 * mm || !(0.55 * mm..0.95 * mm).contains(&b.abs()) {
            return None;
        }
        let (s, _) = linha.pe(p);
        let (x, u) = linha.em(s);
        let d = menos(q, p);
        (escalar(d, u).abs() < 0.27 * norma(d)).then(|| Saida { s: s + escalar(menos(p, x), u), lado: b.signum(), risco: r.objeto })
    }).collect();
    achados.sort_by(|x, y| x.s.total_cmp(&y.s));
    let mut partes = Vec::new();
    for lado in [1.0, -1.0] {
        let mut filas: Vec<Vec<Saida>> = vec![Vec::new()];
        for r in achados.iter().filter(|r| r.lado == lado) {
            let fila = filas.last_mut().unwrap();
            if let Some(ultimo) = fila.last() {
                let saltos = (r.s - ultimo.s) / passo;
                if saltos < 0.4 {
                    continue; // o mesmo risco partido em dois
                }
                // A última distância antes de uma quina pode ser outra; os do meio podem estar tapados.
                if !((0.7..1.3).contains(&saltos) || saltos < 4.3 && (saltos - saltos.round()).abs() < 0.22) {
                    filas.push(vec![*r]);
                    continue;
                }
            }
            fila.push(*r);
        }
        partes.extend(filas.into_iter().filter(|f| f.len() >= 3).map(|f| Parte {
            a: f[0].s - 0.18 * mm,
            b: f[f.len() - 1].s + 0.18 * mm,
            lado,
            codigo: if grossa { "201" } else { "202.1" },
            vistos: f.iter().map(|r| r.s).collect(),
            riscos: f.iter().map(|r| r.risco).collect(),
        }));
    }
    partes.sort_by(|x, y| x.a.total_cmp(&y.a));
    let mut fim = 0.0;
    partes.retain_mut(|p| {
        p.a = if p.a - fim < mm { fim } else { p.a };
        p.b = if linha.total() - p.b < mm { linha.total() } else { p.b };
        let serve = p.b - p.a > 1.6 * mm;
        fim = if serve { p.b } else { fim };
        serve
    });
    partes
}

/// O risco com a ponta mais próxima da linha primeiro, e as distâncias das duas a ela.
fn virar(linha: &Linha, r: &Risco) -> (Ponto, Ponto, f64, f64) {
    let (a, b) = (linha.pe(r.p).1, linha.pe(r.q).1);
    if a.abs() > b.abs() { (r.q, r.p, b, a) } else { (r.p, r.q, a, b) }
}

/// Riscos inclinados: aos pares numa linha grossa, um a um numa fina.
fn vedacoes(linha: &Linha, grossa: bool, riscos: &[&Risco], mm: f64) -> Vec<Parte> {
    let mut achados: Vec<Saida> = riscos.iter().filter_map(|r| {
        let (p, q, a, b) = virar(linha, r);
        if a.abs() > 0.5 * mm || !(0.4 * mm..0.85 * mm).contains(&b.abs()) {
            return None;
        }
        let (s, _) = linha.pe(p);
        let (x, u) = linha.em(s);
        let lado = b.signum();
        let d = menos(q, p);
        let (ao_longo, afastar) = (escalar(d, u), escalar(d, [-u[1], u[0]]) * lado);
        // O símbolo só existe com os riscos inclinados para a frente quando ficam à direita.
        (afastar > 0.0 && (0.2..1.2).contains(&(lado * ao_longo / afastar))).then(|| {
            // Prolonga-se o risco até ao eixo.
            Saida { s: s + escalar(menos(p, x), u) - ao_longo / afastar * a.abs(), lado, risco: r.objeto }
        })
    }).collect();
    achados.sort_by(|x, y| x.s.total_cmp(&y.s));
    let mut partes = Vec::new();
    for lado in [1.0, -1.0] {
        let deste: Vec<Saida> = achados.iter().filter(|r| r.lado == lado).copied().collect();
        let (codigo, vistos, riscos): (_, Vec<f64>, Vec<usize>) = if grossa {
            let pares: Vec<&[Saida]> = deste.windows(2).filter(|w| (w[1].s - w[0].s - PAR * mm).abs() < 0.25 * mm).collect();
            ("518", pares.iter().map(|w| (w[0].s + w[1].s) / 2.0).collect(), pares.iter().flat_map(|w| [w[0].risco, w[1].risco]).collect())
        } else {
            // Um só risco numa das pontas é um traço vizinho, não o risco de uma vedação.
            if deste.len() == 1 && !(0.2..0.8).contains(&(deste[0].s / linha.total())) {
                continue;
            }
            ("516", deste.iter().map(|r| r.s).collect(), deste.iter().map(|r| r.risco).collect())
        };
        if !vistos.is_empty() {
            let (a, b) = troco(codigo, linha, &vistos, mm);
            partes.push(Parte { a, b, lado, codigo, vistos, riscos });
        }
    }
    partes
}

/// Parte da linha a que os riscos pertencem: entre quinas, a mais longa em que a contagem bate certo.
fn troco(codigo: &str, linha: &Linha, vistos: &[f64], mm: f64) -> (f64, f64) {
    let (primeiro, ultimo, total) = (vistos[0], vistos[vistos.len() - 1], linha.total());
    let mut limites: Vec<f64> = [0.0, total].into_iter().chain(linha.quinas()).collect();
    limites.sort_by(f64::total_cmp);
    let mut antes: Vec<f64> = limites.iter().copied().filter(|&s| s < primeiro - 0.4 * mm).collect();
    let mut depois: Vec<f64> = limites.iter().copied().filter(|&s| s > ultimo + 0.4 * mm).collect();
    if antes.is_empty() {
        antes.push(0.0);
    }
    if depois.is_empty() {
        depois.push(total);
    }
    let certos = antes.iter().flat_map(|&a| depois.iter().map(move |&b| (a, b))).filter(|&(a, b)| {
        let previstos = riscos_do_simbolo(codigo, (b - a) / mm, [true; 2]);
        previstos.len() == vistos.len() && previstos.iter().zip(vistos).all(|(p, v)| (p - (v - a) / mm).abs() < 0.45)
    });
    certos.max_by(|x, y| (x.1 - x.0).total_cmp(&(y.1 - y.0))).unwrap_or_else(|| {
        // Muda de símbolo a meio de um lado: fica com o comprimento que os riscos pedem.
        let folga = espacos(codigo).0 * mm;
        (antes[antes.len() - 1].max(primeiro - folga), depois[0].min(ultimo + folga))
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_contagem_recomeca_na_quina_quando_os_riscos_o_mostram() {
        const MM: f64 = 20.0;
        let l = [[0.0, 0.0], [5.0 * MM, 0.0], [5.0 * MM, 8.0 * MM]];
        let linha = Linha::nova(l.map(|p| Vertice::em(p, 0)).to_vec());
        // Um risco a meio do primeiro lado e dois no segundo: 5 mm e 8 mm, com um risco a cada 3,75 mm.
        let vistos = [2.5, 5.0 + 2.0, 5.0 + 6.0].map(|s| s * MM);
        let feitos = cortes("516", &linha, &vistos, MM);
        assert_eq!(feitos.len(), 1);
        assert!((feitos[0] - 5.0 * MM).abs() < 1e-6);
        // Riscos por igual em toda a linha: não há onde cortar.
        let iguais = [13.0 / 6.0, 13.0 / 2.0, 13.0 * 5.0 / 6.0].map(|s| s * MM);
        assert!(cortes("516", &linha, &iguais, MM).is_empty());
    }

    #[test]
    fn junto_a_uma_quina_sem_riscos_a_escarpa_tambem_nao_os_tem() {
        const MM: f64 = 20.0;
        // Duas séries de riscos, a cada 0,75 mm, com 2 mm sem nenhum no meio, onde a linha faz uma quina.
        let linha = Linha::nova([[0.0, 0.0], [120.0, 0.0], [120.0, 120.0]].map(|p| Vertice::em(p, 0)).to_vec());
        let certos: Vec<f64> = (0..7).map(|i| 0.18 + 0.75 * f64::from(i)).chain((0..7).rev().map(|i| 12.0 - 0.18 - 0.75 * f64::from(i))).collect();
        let feitos = riscos_acertados(&linha, &certos, MM);
        assert_eq!(feitos.len(), certos.len(), "{feitos:.2?}");
        assert!(feitos.iter().zip(&certos).all(|(a, b)| (a - b).abs() < 0.05), "{feitos:.2?}");
    }

    #[test]
    fn um_risco_solto_na_ponta_nao_desloca_os_de_uma_escarpa_comprida() {
        const MM: f64 = 20.0;
        // Medido em Machico: uma falha de 1,7 mm entre duas séries e, no fim, um traço que não é da escarpa.
        let linha = Linha::nova([[0.0, 0.0], [31.0 * MM, 0.0]].map(|p| Vertice::em(p, 0)).to_vec());
        let certos: Vec<f64> = (0..10).map(|i| 0.31 + 0.787 * f64::from(i)).chain((0..28).map(|i| 9.1 + 0.745 * f64::from(i))).collect();
        let vistos: Vec<f64> = certos.iter().copied().chain([29.67]).collect();
        let feitos = riscos_acertados(&linha, &vistos, MM);
        let longe = |s: &&f64, de: &[f64]| de.iter().all(|d| (d - **s).abs() > 0.13);
        let falhas = [certos.iter().filter(|s| longe(s, &feitos)).count(), feitos.iter().filter(|s| longe(s, &vistos)).count()];
        assert!(falhas[0] + falhas[1] <= 1, "{falhas:?} em {feitos:.2?}");
    }

    /// Os riscos que a escarpa tem depois de acertada com uma imagem em que se veem os indicados, em mm.
    fn riscos_acertados(linha: &Linha, vistos: &[f64], mm: f64) -> Vec<f64> {
        let escuro = |p: Ponto| vistos.iter().any(|&s| {
            let (q, u) = linha.em(s * mm);
            let d = menos(p, q);
            escalar(d, u).abs() < 0.08 * mm && (0.0..0.8 * mm).contains(&escalar(d, [-u[1], u[0]]))
        });
        let cortes = cortes_da_escarpa("201", linha, &escuro, mm).expect("o símbolo não serve tal como é");
        let limites: Vec<f64> = [0.0].into_iter().chain(cortes.iter().map(|c| c / mm)).chain([linha.total() / mm]).collect();
        let ultimo = limites.len() - 2;
        (0..=ultimo).flat_map(|i| {
            let de = limites[i];
            riscos_do_simbolo("201", limites[i + 1] - de, [i == 0, i == ultimo]).into_iter().map(move |s| de + s)
        }).collect()
    }

    /// O eixo de uma escarpa com 8 píxeis de espessura corta a quina; a imagem diz se ela é viva ou redonda.
    #[test]
    fn uma_quina_cortada_volta_a_ser_viva_so_onde_a_imagem_a_tem() {
        let cortada = || Linha::nova([[60.0, 0.0], [4.0, 0.0], [1.3, 1.3], [0.0, 4.0], [0.0, 60.0]].map(|p| Vertice::em(p, 0)).to_vec());
        let viva = cortada().com_quinas(&|p: Ponto| p[0] > -4.0 && p[1] > -4.0, 19.5);
        assert!(viva.anel.iter().any(|v| norma(v.p()) < 0.5), "{:?}", viva.anel);
        let redonda = cortada().com_quinas(&|p: Ponto| norma(menos(p, [6.0, 6.0])) < 10.0, 19.5);
        assert_eq!(redonda.anel, cortada().anel);
    }

    #[test]
    fn um_gancho_na_ponta_endireita_se_e_uma_curva_nao() {
        let linha = |p: &[[f64; 2]]| Linha::nova(p.iter().map(|&p| Vertice::em(p, 0)).collect()).sem_ganchos(20.0);
        // Uma escarpa que encosta a um muro (Machico): 22 px até ao segundo risco, que está a 16.
        let torta = linha(&[[109.0, 99.0], [110.0, 97.0], [113.0, 101.0], [117.0, 101.0], [116.0, 100.0], [120.0, 101.0], [170.0, 123.0], [220.0, 160.0]]);
        let direta = [[109.0, 99.0], [120.0, 101.0], [170.0, 123.0], [220.0, 160.0]];
        let certo: f64 = direta.windows(2).map(|w| norma(menos(w[1], w[0]))).sum();
        assert!((torta.total() - certo).abs() < 0.5, "{} em vez de {certo}", torta.total());
        assert_eq!(torta.pontos[0], [109.0, 99.0]);
        // Um arco apertado e uma quina ficam como estão.
        let arco: Vec<Ponto> = (0..30).map(|i| f64::from(i) * 0.1).map(|t| [20.0 * t.cos(), 20.0 * t.sin()]).collect();
        assert_eq!(linha(&arco).pontos.len(), 30);
        assert_eq!(linha(&[[0.0, 0.0], [0.0, 8.0], [60.0, 8.0]]).pontos.len(), 3);
    }
}
