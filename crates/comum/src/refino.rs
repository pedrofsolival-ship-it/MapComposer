//! Acerto fino: desloca os vértices até o desenho do mapa coincidir com a imagem.
//!
//! As incógnitas de cada objeto são as posições dos vértices e a direção e o tamanho das pegas das
//! curvas. O ajuste é de mínimos quadrados sobre as cores dos píxeis, com as derivadas medidas no
//! próprio desenho. Não se criam nem se apagam vértices: as retas continuam retas.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rayon::prelude::*;

use crate::desenho::{sobrepor, Janela, Tela};
use crate::geometria::*;
use crate::mapa::{Mapa, Peca, Rgb, Vista};
use crate::omap::Tipo;

const PASSO: f64 = 0.5; // píxeis, para medir as derivadas
const MAXIMO: usize = 14; // incógnitas ajustadas de cada vez
const ALCANCE_MM: f64 = 0.2;
const LADO_DA_ZONA: f64 = 420.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Modo {
    /// Desloca num eixo.
    Mover(usize),
    /// Roda as duas pegas de um vértice liso.
    Rodar,
    /// Afasta uma pega do vértice.
    Esticar,
}

/// Uma incógnita: o vértice `v` do anel, e os índices que se movem com ele.
#[derive(Clone, Debug)]
pub struct Pega {
    pub modo: Modo,
    pub anel: usize,
    pub v: usize,
    pub juntos: Vec<usize>,
}

/// Objetos em que não se mexe, porque a norma lhes fixa a forma.
pub type Fixo = dyn Fn(&Peca) -> bool + Sync;

impl Mapa {
    /// Ajusta os objetos (todos, ou só os indicados). Devolve quantos mudaram.
    pub fn refinar(&mut self, voltas: usize, quais: Option<HashSet<usize>>, fixo: &Fixo) -> usize {
        self.percorrer(voltas, quais, fixo, |vista, peca, i| vista.ajustada(peca, Some(i), ALCANCE_MM))
    }

    /// Último acerto: experimenta deslocações de frações de píxel em cada lado e fica com as que
    /// aproximam o desenho da imagem. Serve quando as derivadas já não dizem para onde ir.
    pub fn polir(&mut self, voltas: usize, quais: Option<HashSet<usize>>, fixo: &Fixo) -> usize {
        self.percorrer(voltas, quais, fixo, |vista, peca, i| vista.polida(peca, i))
    }

    fn percorrer(
        &mut self, voltas: usize, quais: Option<HashSet<usize>>, fixo: &Fixo,
        acertar: impl Fn(&Vista, &Peca, usize) -> Option<Peca> + Sync,
    ) -> usize {
        let mut mexer = quais.unwrap_or_else(|| (0..self.pecas.len()).collect());
        let mut mudados = HashSet::new();
        for volta in 0..voltas {
            let mut repetir = HashSet::new();
            for lotes in self.zonas(&mexer, volta) {
                let resultados: Vec<(usize, Option<Arc<Peca>>)> = lotes.par_iter().flat_map_iter(|lote| {
                    let mut vista = self.vista();
                    for &i in lote {
                        let Some(peca) = vista.peca(i).filter(|p| !fixo(p)).cloned() else { continue };
                        if let Some(nova) = acertar(&vista, &peca, i) {
                            vista.mudadas.insert(i, Some(Arc::new(nova)));
                        }
                    }
                    vista.mudadas
                }).collect();
                for (i, peca) in resultados {
                    let (Some(nova), Some(antiga)) = (&peca, &self.pecas[i]) else { continue };
                    if desvio(&nova.aneis, &antiga.aneis) > 0.1 {
                        repetir.insert(i); // os que quase não se mexeram já estão no lugar
                    }
                    mudados.insert(i);
                    self.trocar(i, peca.map(|p| (*p).clone()));
                }
            }
            mexer = repetir;
        }
        mudados.len()
    }

    /// Grupos de objetos vizinhos, em quatro séries: as zonas de uma série não se tocam.
    pub fn zonas(&self, quais: &HashSet<usize>, volta: usize) -> Vec<Vec<Vec<usize>>> {
        let mut grupos: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for &i in quais {
            let Some(p) = &self.pecas[i] else { continue };
            let c = p.caixa.centro().map(|v| ((v + volta as f64 * LADO_DA_ZONA / 2.0) / LADO_DA_ZONA).floor() as i32);
            grupos.entry((c[0], c[1])).or_default().push(i);
        }
        let mut series = vec![Vec::new(); 4];
        let peca = |i: usize| self.pecas[i].as_ref().unwrap();
        for ((x, y), mut g) in grupos {
            // Primeiro as áreas, das maiores para as menores.
            g.sort_by(|&a, &b| (peca(a).tipo != Tipo::Area).cmp(&(peca(b).tipo != Tipo::Area))
                .then(peca(b).caixa.tamanho().total_cmp(&peca(a).caixa.tamanho())).then(a.cmp(&b)));
            series[((x & 1) + 2 * (y & 1)) as usize].push(g);
        }
        let peso = |g: &Vec<usize>| g.iter().map(|&i| peca(i).aneis.iter().map(Vec::len).sum::<usize>()).sum::<usize>();
        series.iter_mut().for_each(|s: &mut Vec<Vec<usize>>| s.sort_by_key(|g| (std::cmp::Reverse(peso(g)), g[0])));
        series
    }
}

/// Maior deslocação de um vértice entre duas versões do mesmo objeto.
pub fn desvio(a: &[Anel], b: &[Anel]) -> f64 {
    a.iter().flatten().zip(b.iter().flatten()).map(|(p, q)| (p.x - q.x).abs().max((p.y - q.y).abs())).fold(0.0, f64::max)
}

/// O erro numa janela, com a parte do mapa que não muda já pintada.
struct Zona<'a> {
    mapa: &'a Mapa,
    em_volta: Tela,
    atual: Tela,
    /// Cor desenhada menos cor da imagem, em cada píxel; zero onde não conta.
    resto: Vec<Rgb>,
}

type Esparso = Vec<(u32, Rgb)>;

impl<'a> Zona<'a> {
    fn nova(mapa: &'a Mapa, em_volta: Tela, atual: Tela) -> Self {
        let j = atual.janela;
        let l = j.largura();
        let mut resto = mapa.colorir(&atual);
        for (i, r) in resto.iter_mut().enumerate() {
            let (x, y) = (j.x0 + (i % l) as i32, j.y0 + (i / l) as i32);
            let alvo = mapa.alvo(x, y);
            *r = if mapa.conta(x, y) { [r[0] - alvo[0], r[1] - alvo[1], r[2] - alvo[2]] } else { [0.0; 3] };
        }
        Zona { mapa, em_volta, atual, resto }
    }

    fn quadrado(&self) -> f64 {
        self.resto.iter().map(|r| r.iter().map(|v| (v * v) as f64).sum::<f64>()).sum()
    }

    /// Quanto desce o erro com uma mudança. Um píxel muito errado conta sempre o mesmo.
    fn ganho(&self, mudanca: &Esparso) -> f64 {
        let quadrado = |v: f32| (v.abs().min(160.0) as f64).powi(2);
        mudanca.iter().map(|(i, d)| {
            let r = &self.resto[*i as usize];
            (0..3).map(|e| quadrado(r[e]) - quadrado(r[e] + d[e])).sum::<f64>()
        }).sum()
    }

    fn somar(&mut self, mudanca: &Esparso) {
        for (i, d) in mudanca {
            let r = &mut self.resto[*i as usize];
            for e in 0..3 {
                r[e] += d[e];
            }
        }
    }

    /// Pinta um objeto por cima do que está em volta, numa parte da janela.
    fn pintar(&self, peca: &Peca, parte: Janela) -> Tela {
        let mut tela = Tela::vazia(parte, self.mapa.fino);
        peca.formas.iter().for_each(|f| tela.pintar(f));
        let j = self.em_volta.janela;
        let (l, lt) = (tela.largura(), self.em_volta.largura());
        let (dx, dy) = ((parte.x0 - j.x0) as usize * tela.fino, (parte.y0 - j.y0) as usize * tela.fino);
        for (y, linha) in tela.v.chunks_exact_mut(l).enumerate() {
            let inicio = (y + dy) * lt + dx;
            for (a, b) in linha.iter_mut().zip(&self.em_volta.v[inicio..inicio + l]) {
                *a = sobrepor(*a, *b);
            }
        }
        tela
    }

    /// Píxeis cuja cor muda entre dois desenhos da mesma parte, por ordem, e quanto.
    fn mudanca(&self, antes: &Tela, depois: &Tela, peso: f32) -> Esparso {
        let (parte, j) = (antes.janela, self.em_volta.janela);
        let (l, fino) = (parte.largura(), antes.fino);
        let peso = peso / (fino * fino) as f32;
        let mut saida = Vec::new();
        let mut linha = vec![[0.0f32; 3]; l];
        let mut mexida = vec![false; l];
        for y in 0..parte.altura() {
            let faixa = y * fino * l * fino..(y + 1) * fino * l * fino;
            let (a, b) = (&antes.v[faixa.clone()], &depois.v[faixa]);
            if a == b {
                continue;
            }
            for (i, (p, q)) in a.iter().zip(b).enumerate() {
                if p != q {
                    let x = i % (l * fino) / fino;
                    let (c, d) = (self.mapa.cores.de(*p), self.mapa.cores.de(*q));
                    for e in 0..3 {
                        linha[x][e] += (d[e] - c[e]) * peso;
                    }
                    mexida[x] = true;
                }
            }
            for x in 0..l {
                if std::mem::take(&mut mexida[x]) {
                    let v = std::mem::take(&mut linha[x]);
                    let (gx, gy) = (parte.x0 + x as i32, parte.y0 + y as i32);
                    if self.mapa.conta(gx, gy) {
                        saida.push(((gy - j.y0) as u32 * j.largura() as u32 + (gx - j.x0) as u32, v));
                    }
                }
            }
        }
        saida
    }
}

fn produto(a: &Esparso, b: &Esparso) -> f64 {
    let (mut i, mut k, mut s) = (0, 0, 0.0f64);
    while i < a.len() && k < b.len() {
        match a[i].0.cmp(&b[k].0) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => k += 1,
            std::cmp::Ordering::Equal => {
                s += (0..3).map(|e| (a[i].1[e] * b[k].1[e]) as f64).sum::<f64>();
                i += 1;
                k += 1;
            }
        }
    }
    s
}

/// Resolve A x = b, com A simétrica e definida positiva (Cholesky).
fn resolver(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Vec<f64> {
    let n = b.len();
    for i in 0..n {
        for j in 0..=i {
            let s: f64 = (0..j).map(|k| a[i][k] * a[j][k]).sum();
            a[i][j] = if i == j { (a[i][i] - s).max(1e-9).sqrt() } else { (a[i][j] - s) / a[j][j] };
        }
        b[i] = (b[i] - (0..i).map(|k| a[i][k] * b[k]).sum::<f64>()) / a[i][i];
    }
    for i in (0..n).rev() {
        b[i] = (b[i] - (i + 1..n).map(|k| a[k][i] * b[k]).sum::<f64>()) / a[i][i];
    }
    b
}

impl Vista<'_> {
    /// O objeto ajustado, se houver melhoria. fora: índice do objeto que ele substitui.
    pub fn ajustada(&self, peca: &Peca, fora: Option<usize>, alcance_mm: f64) -> Option<Peca> {
        if peca.formas.is_empty() {
            return None;
        }
        let todas = pegas(peca);
        let mut atual = peca.clone();
        let mut mudou = false;
        for grupo in todas.chunks(MAXIMO) {
            mudou |= self.ajustar_grupo(&mut atual, fora, grupo, &peca.aneis, alcance_mm * self.mapa.mm);
        }
        mudou.then_some(atual)
    }

    /// Ajusta algumas incógnitas de um objeto, sem se afastar mais do que o alcance dos anéis iniciais.
    pub fn ajustar_grupo(&self, peca: &mut Peca, fora: Option<usize>, grupo: &[Pega], inicio: &[Anel], alcance: f64) -> bool {
        let mapa = self.mapa;
        let folga = 2.0 + mapa.mm * if peca.tipo == Tipo::Linha { 0.7 } else { 0.15 };
        let caixas: Vec<Caixa> = grupo.iter().map(|p| caixa_da_pega(peca, p, folga)).collect();
        let Some(janela) = mapa.janela(caixas.iter().fold(Caixa::VAZIA, |a, b| a.unir(*b))) else { return false };
        if janela.pixeis() > 200_000 && grupo.len() > 2 {
            // Lados compridos: menos incógnitas de cada vez.
            let (a, b) = grupo.split_at(grupo.len() / 2);
            let mudou = self.ajustar_grupo(peca, fora, a, inicio, alcance);
            return self.ajustar_grupo(peca, fora, b, inicio, alcance) | mudou;
        }
        // O que não muda pinta-se uma só vez; o objeto fica reduzido à parte que muda.
        let mut em_volta = self.desenhar(janela, fora);
        let local = Local::novo(peca, grupo, janela, mapa, &mut em_volta);
        let partes: Vec<Option<Janela>> = caixas.iter().map(|c| mapa.janela(*c)).collect();
        let mut trabalho = local.peca(peca, &peca.aneis, mapa);
        let vazia = Tela::vazia(Janela { x0: 0, y0: 0, x1: 0, y1: 0 }, mapa.fino);
        let mut zona = Zona { mapa, em_volta, atual: vazia, resto: Vec::new() };
        let tela = zona.pintar(&trabalho, janela);
        zona = Zona::nova(mapa, zona.em_volta, tela);
        if zona.quadrado() < 200.0 {
            return false;
        }
        let (n, mut mudou) = (grupo.len(), false);
        for _ in 0..3 {
            let derivadas: Vec<Esparso> = grupo.iter().zip(&partes).map(|(p, parte)| {
                let Some(parte) = parte else { return Vec::new() };
                let telas = [-PASSO, PASSO].map(|d| {
                    let aneis = mover(&peca.aneis, std::slice::from_ref(p), &[d]);
                    zona.pintar(&local.peca(peca, &aneis, mapa), *parte)
                });
                zona.mudanca(&telas[0], &telas[1], (0.5 / PASSO) as f32)
            }).collect();
            let mut a = vec![vec![0.0; n]; n];
            for p in 0..n {
                for q in 0..=p {
                    a[p][q] = produto(&derivadas[p], &derivadas[q]);
                    a[q][p] = a[p][q];
                }
            }
            if (0..n).all(|p| a[p][p] == 0.0) {
                break;
            }
            let b: Vec<f64> = derivadas.iter().map(|d| -d.iter().map(|(i, v)| {
                let r = &zona.resto[*i as usize];
                (0..3).map(|e| (v[e] * r[e]) as f64).sum::<f64>()
            }).sum::<f64>()).collect();
            // O que a imagem não mostra (lados tapados, deslizar ao longo de uma reta) fica quieto.
            for (p, linha) in a.iter_mut().enumerate() {
                linha[p] += 0.02 * linha[p] + 3e4;
            }
            let delta: Vec<f64> = resolver(a, b).iter().map(|d| d.clamp(-1.5, 1.5)).collect();
            let mut aceite = None;
            for fracao in [1.0, 0.5, 0.2] {
                let passo: Vec<f64> = delta.iter().map(|d| d * fracao).collect();
                let aneis = mover(&peca.aneis, grupo, &passo);
                if desvio(&aneis, inicio) > alcance {
                    continue;
                }
                let candidata = local.peca(peca, &aneis, mapa);
                let tela = zona.pintar(&candidata, janela);
                let dif = zona.mudanca(&zona.atual, &tela, 1.0);
                let ganho = zona.ganho(&dif);
                if ganho > 50.0 {
                    aceite = Some((aneis, candidata, tela, dif, ganho));
                    break;
                }
            }
            let Some((aneis, candidata, tela, dif, ganho)) = aceite else { break };
            peca.aneis = aneis;
            trabalho = candidata;
            zona.atual = tela;
            zona.somar(&dif);
            mudou = true;
            if ganho < 0.02 * zona.quadrado() {
                break;
            }
        }
        if mudou {
            if local.completa() {
                *peca = trabalho;
            } else {
                peca.preparar(&mapa.desenhador);
            }
        }
        mudou
    }
}

/// Deslocações que o polimento experimenta, em píxeis.
const TOQUES: [f64; 6] = [0.5, -0.5, 0.25, -0.25, 0.12, -0.12];
/// Descida do erro que justifica um toque: cerca de um quarto de um píxel de alto contraste.
const GANHO_DO_TOQUE: f64 = 1500.0;

impl Vista<'_> {
    fn polida(&self, peca: &Peca, i: usize) -> Option<Peca> {
        if peca.formas.is_empty() || self.mapa.janela(peca.caixa).is_none() {
            return None;
        }
        let mut atual = peca.clone();
        let mut mudou = false;
        for grupo in toques(peca) {
            mudou |= self.polir_lado(&mut atual, i, &grupo, &peca.aneis);
        }
        mudou.then_some(atual)
    }

    fn polir_lado(&self, peca: &mut Peca, i: usize, lado: &Toque, inicio: &[Anel]) -> bool {
        let mapa = self.mapa;
        let folga = 2.0 + mapa.mm * if peca.tipo == Tipo::Linha { 0.7 } else { 0.15 };
        let caixa = lado.pegas.iter().fold(Caixa::VAZIA, |c, p| c.unir(caixa_da_pega(peca, p, folga)));
        let Some(janela) = mapa.janela(caixa).filter(|j| j.pixeis() < 1_000_000) else { return false };
        let mut em_volta = self.desenhar(janela, Some(i));
        let local = Local::novo(peca, &lado.pegas, janela, mapa, &mut em_volta);
        let mut trabalho = local.peca(peca, &peca.aneis, mapa);
        let mut zona = Zona { mapa, em_volta, atual: Tela::vazia(Janela { x0: 0, y0: 0, x1: 0, y1: 0 }, mapa.fino), resto: Vec::new() };
        let tela = zona.pintar(&trabalho, janela);
        zona = Zona::nova(mapa, zona.em_volta, tela);
        let mut mudou = false;
        for _ in 0..4 {
            if zona.quadrado() < 2.0 * GANHO_DO_TOQUE {
                break;
            }
            let mut melhor = None;
            for direcao in lado.direcoes(&peca.aneis) {
                for d in TOQUES {
                    let aneis = mover(&peca.aneis, &lado.pegas, &direcao.iter().map(|v| v * d).collect::<Vec<_>>());
                    if desvio(&aneis, inicio) > ALCANCE_MM * mapa.mm {
                        continue;
                    }
                    let candidata = local.peca(peca, &aneis, mapa);
                    let tela = zona.pintar(&candidata, janela);
                    let dif = zona.mudanca(&zona.atual, &tela, 1.0);
                    let ganho = zona.ganho(&dif);
                    if ganho > melhor.as_ref().map_or(GANHO_DO_TOQUE, |m: &(f64, _, _, _, _)| m.0) {
                        melhor = Some((ganho, aneis, candidata, tela, dif));
                    }
                }
            }
            let Some((_, aneis, candidata, tela, dif)) = melhor else { break };
            peca.aneis = aneis;
            trabalho = candidata;
            zona.atual = tela;
            zona.somar(&dif);
            mudou = true;
        }
        if mudou {
            if local.completa() {
                *peca = trabalho;
            } else {
                peca.preparar(&mapa.desenhador);
            }
        }
        mudou
    }
}

/// Incógnitas que se experimentam em conjunto: as de um lado ou a de uma só pega.
struct Toque {
    pegas: Vec<Pega>,
    /// O lado, se for um lado: as quatro primeiras incógnitas movem os extremos dele.
    lado: bool,
}

impl Toque {
    /// Combinações de incógnitas a experimentar, com deslocação unitária.
    fn direcoes(&self, aneis: &[Anel]) -> Vec<Vec<f64>> {
        if !self.lado {
            return (0..self.pegas.len()).map(|k| (0..self.pegas.len()).map(|i| f64::from(i == k)).collect()).collect();
        }
        let ponto = |p: &Pega| aneis[p.anel][p.v].p();
        let u = unitario(menos(ponto(&self.pegas[2]), ponto(&self.pegas[0])));
        let n = [-u[1], u[0]];
        vec![
            vec![n[0], n[1], n[0], n[1]], vec![n[0], n[1], 0.0, 0.0], vec![0.0, 0.0, n[0], n[1]], vec![n[0], n[1], -n[0], -n[1]],
            vec![u[0], u[1], 0.0, 0.0], vec![0.0, 0.0, u[0], u[1]],
        ]
    }
}

/// Os lados de um objeto e as pegas das curvas.
fn toques(peca: &Peca) -> Vec<Toque> {
    let todas = pegas(peca);
    if peca.tipo == Tipo::Ponto {
        return vec![Toque { pegas: todas, lado: false }];
    }
    let extremo = |anel: usize, v: usize| -> Vec<Pega> {
        todas.iter().filter(|p| p.anel == anel && p.v == v && matches!(p.modo, Modo::Mover(_)) && p.juntos[0] == v).cloned().collect()
    };
    let mut saida = Vec::new();
    for (r, anel) in peca.aneis.iter().enumerate() {
        let lista = vertices(anel);
        let repetido = peca.tipo == Tipo::Linha && volta_ao_inicio(anel);
        for (k, &v) in lista.iter().enumerate() {
            let w = match lista.get(k + 1) {
                Some(&w) if repetido && k + 2 == lista.len() => if w == lista[0] { break } else { lista[0] },
                Some(&w) => w,
                None if peca.tipo == Tipo::Area => lista[0],
                None => break,
            };
            let juntas: Vec<Pega> = extremo(r, v).into_iter().chain(extremo(r, w)).collect();
            if juntas.len() == 4 {
                saida.push(Toque { pegas: juntas, lado: true });
            }
        }
    }
    saida.extend(todas.iter().filter(|p| matches!(p.modo, Modo::Rodar | Modo::Esticar) || p.juntos[0] != p.v)
        .map(|p| Toque { pegas: vec![p.clone()], lado: false }));
    saida
}

/// A parte de um objeto grande que muda com um grupo de incógnitas.
struct Local {
    /// Primeiro e último índice da parte de uma linha comprida.
    corte: Option<(usize, usize)>,
    /// Anéis de uma área que passam na janela.
    aneis: Option<Vec<usize>>,
}

impl Local {
    fn novo(peca: &Peca, grupo: &[Pega], janela: Janela, mapa: &Mapa, em_volta: &mut Tela) -> Self {
        let mut local = Local { corte: None, aneis: None };
        if peca.tipo == Tipo::Linha && peca.simbolo.traco_simples() && peca.aneis[0].len() > 24 {
            let anel = &peca.aneis[0];
            let (a, b) = corte(anel, grupo);
            for resto in [&anel[..a + 1], &anel[b..]] {
                if resto.len() > 1 {
                    let parte = peca.com_aneis(&mapa.desenhador, vec![resto.to_vec()]);
                    parte.formas.iter().for_each(|f| em_volta.pintar(f));
                }
            }
            local.corte = Some((a, b));
        } else if peca.tipo == Tipo::Area && peca.aneis.len() > 3 {
            let caixa = janela.caixa().alargar(4.0);
            local.aneis = Some((0..peca.aneis.len())
                .filter(|&r| r == 0 || Caixa::de(peca.aneis[r].iter().map(|v| v.p())).toca(&caixa)).collect());
        }
        local
    }

    fn completa(&self) -> bool {
        self.corte.is_none() && self.aneis.is_none()
    }

    fn peca(&self, peca: &Peca, aneis: &[Anel], mapa: &Mapa) -> Peca {
        let aneis = match (self.corte, &self.aneis) {
            (Some((a, b)), _) => vec![aneis[0][a..=b].to_vec()],
            (_, Some(lista)) => lista.iter().map(|&r| aneis[r].clone()).collect(),
            _ => aneis.to_vec(),
        };
        peca.com_aneis(&mapa.desenhador, aneis)
    }
}

/// Primeiro e último índice da parte da linha que as pegas do grupo alteram, com folga.
fn corte(anel: &[Vertice], grupo: &[Pega]) -> (usize, usize) {
    let fim = anel.len() - 1;
    if grupo.iter().any(|p| p.v == 0 && p.juntos.contains(&fim)) {
        return (0, fim); // a volta fecha aqui
    }
    let lista = vertices(anel);
    let posicoes: Vec<usize> = grupo.iter().filter_map(|p| lista.binary_search(&p.v).ok()).collect();
    let (a, b) = (posicoes.iter().min().unwrap(), posicoes.iter().max().unwrap());
    (lista[a.saturating_sub(2)], lista[(b + 2).min(lista.len() - 1)])
}

/// As incógnitas de um objeto.
pub fn pegas(peca: &Peca) -> Vec<Pega> {
    let mover = |anel, v, juntos: Vec<usize>| [0, 1].map(|e| Pega { modo: Modo::Mover(e), anel, v, juntos: juntos.clone() });
    if peca.tipo == Tipo::Ponto {
        return mover(0, 0, vec![0]).to_vec();
    }
    let mut saida = Vec::new();
    for (r, anel) in peca.aneis.iter().enumerate() {
        let n = anel.len();
        let lista = vertices(anel);
        let repetido = peca.tipo == Tipo::Linha && volta_ao_inicio(anel);
        let fechado = peca.tipo == Tipo::Area || repetido;
        for (pos, &v) in lista.iter().enumerate() {
            if repetido && pos == lista.len() - 1 {
                continue;
            }
            let antes = match pos {
                0 if repetido => Some(lista[lista.len() - 2]),
                0 if fechado => Some(lista[lista.len() - 1]),
                0 => None,
                _ => Some(lista[pos - 1]),
            };
            let sai = (anel[v].curvo() && (fechado || v + 3 < n)).then(|| v + 1);
            let entra = antes.filter(|&a| anel[a].curvo()).map(|a| (a + 2) % n);
            let manipulos: Vec<usize> = sai.into_iter().chain(entra).collect();
            let mut juntos = vec![v];
            if repetido && v == 0 {
                juntos.push(n - 1);
            }
            juntos.extend(&manipulos);
            saida.extend(mover(r, v, juntos));
            if manipulos.len() == 2 && liso(anel, v, &manipulos) {
                saida.push(Pega { modo: Modo::Rodar, anel: r, v, juntos: manipulos.clone() });
                saida.extend(manipulos.iter().map(|&p| Pega { modo: Modo::Esticar, anel: r, v, juntos: vec![p] }));
            } else {
                saida.extend(manipulos.iter().flat_map(|&p| mover(r, v, vec![p])));
            }
        }
    }
    saida
}

/// A curva passa pelo vértice sem quina.
fn liso(anel: &[Vertice], v: usize, manipulos: &[usize]) -> bool {
    let (a, b) = (menos(anel[manipulos[0]].p(), anel[v].p()), menos(anel[manipulos[1]].p(), anel[v].p()));
    let (na, nb) = (norma(a), norma(b));
    na.min(nb) > 0.5 && escalar(a, b) < -0.985 * na * nb
}

/// Os anéis com cada incógnita deslocada do valor dado, em píxeis.
pub fn mover(aneis: &[Anel], pegas: &[Pega], deltas: &[f64]) -> Vec<Anel> {
    let mut novos = aneis.to_vec();
    for (pega, &d) in pegas.iter().zip(deltas) {
        let a = &mut novos[pega.anel];
        let centro = a[pega.v].p();
        let braco = |a: &Anel, k: usize| menos(a[k].p(), centro);
        let por = |a: &mut Anel, k: usize, p: Ponto| (a[k].x, a[k].y) = (p[0], p[1]);
        match pega.modo {
            Modo::Mover(0) => pega.juntos.iter().for_each(|&k| a[k].x += d),
            Modo::Mover(_) => pega.juntos.iter().for_each(|&k| a[k].y += d),
            Modo::Esticar => for &k in &pega.juntos {
                let u = braco(a, k);
                let n = norma(u).max(0.5);
                por(a, k, soma(centro, vezes(u, ((n + d) / n).max(0.2))));
            },
            Modo::Rodar => {
                let maior = pega.juntos.iter().map(|&k| norma(braco(a, k))).fold(1.0, f64::max);
                let (s, c) = (d / maior).sin_cos();
                for &k in &pega.juntos {
                    let u = braco(a, k);
                    por(a, k, soma(centro, [c * u[0] - s * u[1], s * u[0] + c * u[1]]));
                }
            }
        }
    }
    novos
}

/// Caixa do que muda quando a incógnita varia.
fn caixa_da_pega(peca: &Peca, pega: &Pega, folga: f64) -> Caixa {
    if peca.tipo == Tipo::Ponto {
        return peca.caixa.alargar(2.0);
    }
    let anel = &peca.aneis[pega.anel];
    let n = anel.len();
    if peca.tipo == Tipo::Linha && !peca.simbolo.traco_simples() {
        return Caixa::de(anel.iter().map(|v| v.p())).alargar(folga); // os traços e os símbolos mudam em toda a linha
    }
    let lista = vertices(anel);
    let m = lista.len() as i64;
    let pos = lista.binary_search(&pega.v).unwrap_or(0) as i64;
    let fechado = peca.tipo == Tipo::Area || volta_ao_inicio(anel);
    let alcance = if fechado && peca.tipo == Tipo::Linha { 2 } else { 1 };
    let perto = (-alcance..=alcance).map(|d| pos + d).filter(|p| fechado || (0..m).contains(p)).map(|p| lista[p.rem_euclid(m) as usize]);
    Caixa::de(perto.flat_map(|w| (w..w + if anel[w].curvo() { 3 } else { 1 }).filter(|&q| q < n)).map(|q| anel[q].p())).alargar(folga)
}
