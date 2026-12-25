//! Acerto fino: desloca os vértices até o desenho do mapa coincidir com a imagem.
//!
//! As incógnitas de cada objeto são as posições dos vértices e a direção e o tamanho das pegas das
//! curvas. O ajuste é de mínimos quadrados sobre as cores dos píxeis, com as derivadas medidas no
//! próprio desenho. Não se criam nem se apagam vértices: as retas continuam retas.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rayon::prelude::*;

use crate::desenho::{Forma, Janela, Tela, VAZIO};
use crate::geometria::*;
use crate::mapa::{escura, Mapa, Peca, Rgb, Vista};
use crate::omap::Tipo;
use crate::progresso::Conta;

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

    /// Procura, na grelha do desenho de origem, os nós em que ficam os vértices. Só faz sentido com o desenho nos nós.
    pub fn assentar(&mut self, voltas: usize, quais: Option<HashSet<usize>>, fixo: &Fixo) -> usize {
        self.percorrer(voltas, quais, fixo, |vista, peca, i| vista.assentada(peca, i))
    }

    pub(crate) fn percorrer(
        &mut self, voltas: usize, quais: Option<HashSet<usize>>, fixo: &Fixo,
        acertar: impl Fn(&Vista, &Peca, usize) -> Option<Peca> + Sync,
    ) -> usize {
        let mut mexer = quais.unwrap_or_else(|| (0..self.pecas.len()).collect());
        let mut mudados = HashSet::new();
        for volta in 0..voltas {
            let mut repetir = HashSet::new();
            let series = self.zonas(&mexer, volta);
            let conta = Conta::nova(series.iter().map(Vec::len).sum());
            for lotes in series {
                let resultados: Vec<(usize, Option<Arc<Peca>>)> = lotes.par_iter().flat_map_iter(|lote| {
                    let mut vista = self.vista();
                    for &i in lote {
                        let Some(peca) = vista.peca(i).filter(|p| !fixo(p)).cloned() else { continue };
                        if let Some(nova) = acertar(&vista, &peca, i) {
                            vista.mudadas.insert(i, Some(Arc::new(nova)));
                        }
                    }
                    conta.mais_um();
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

/// O erro numa janela, em azulejos: só se desenha onde o objeto passa.
pub(crate) struct Zona<'a> {
    vista: &'a Vista<'a>,
    fora: Option<usize>,
    /// Partes do objeto que não mudam.
    paradas: Vec<Forma>,
    pub(crate) janela: Janela,
    lado: i32,
    colunas: i32,
    azulejos: Vec<Option<Azulejo>>,
    pub(crate) atual: Desenho,
}

struct Azulejo {
    /// O mapa sem a parte do objeto que muda.
    em_volta: Tela,
    /// Cor desenhada menos cor da imagem, em cada píxel; zero onde não conta.
    resto: Vec<Rgb>,
}

/// Os azulejos em que o objeto pinta alguma coisa, por ordem.
pub(crate) type Desenho = Vec<(usize, Tela)>;
/// Azulejo, píxel nele, e quanto muda a cor.
pub(crate) type Esparso = Vec<(u32, u32, Rgb)>;

impl<'a> Zona<'a> {
    pub(crate) fn nova(vista: &'a Vista<'a>, fora: Option<usize>, paradas: Vec<Forma>, janela: Janela, peca: &Peca) -> Self {
        let lado = 48;
        let colunas = (janela.largura() as i32 + lado - 1) / lado;
        let linhas = (janela.altura() as i32 + lado - 1) / lado;
        let azulejos = (0..colunas * linhas).map(|_| None).collect();
        let mut zona = Zona { vista, fora, paradas, janela, lado, colunas, azulejos, atual: Vec::new() };
        let desenho = zona.pintar(peca, janela);
        let mudanca = zona.mudanca(&Vec::new(), &desenho, 1.0);
        zona.trocar(desenho, &mudanca);
        zona
    }

    fn janela_do_azulejo(&self, k: usize) -> Janela {
        let j = self.janela;
        let (x0, y0) = (j.x0 + k as i32 % self.colunas * self.lado, j.y0 + k as i32 / self.colunas * self.lado);
        Janela { x0, y0, x1: (x0 + self.lado).min(j.x1), y1: (y0 + self.lado).min(j.y1) }
    }

    pub(crate) fn quadrado(&self) -> f64 {
        self.azulejos.iter().flatten().flat_map(|a| &a.resto).map(|r| r.iter().map(|v| (v * v) as f64).sum::<f64>()).sum()
    }

    fn resto(&self, azulejo: u32, pixel: u32) -> &Rgb {
        &self.azulejos[azulejo as usize].as_ref().unwrap().resto[pixel as usize]
    }

    /// Quanto desce o erro com uma mudança. Um píxel muito errado conta sempre o mesmo.
    pub(crate) fn ganho(&self, mudanca: &Esparso) -> f64 {
        let quadrado = |v: f32| (v.abs().min(160.0) as f64).powi(2);
        mudanca.iter().map(|(k, i, d)| {
            let r = self.resto(*k, *i);
            (0..3).map(|e| quadrado(r[e]) - quadrado(r[e] + d[e])).sum::<f64>()
        }).sum()
    }

    pub(crate) fn trocar(&mut self, desenho: Desenho, mudanca: &Esparso) {
        self.atual = desenho;
        for (k, i, d) in mudanca {
            let r = &mut self.azulejos[*k as usize].as_mut().unwrap().resto[*i as usize];
            for e in 0..3 {
                r[e] += d[e];
            }
        }
    }

    /// Pinta um objeto por cima do que está em volta, numa parte da janela.
    pub(crate) fn pintar(&mut self, peca: &Peca, parte: Janela) -> Desenho {
        let (j, lado) = (self.janela, self.lado);
        let Some(p) = parte.comum(&j) else { return Vec::new() };
        // Azulejos inteiros, para que nenhuma parte do objeto falte neles.
        let parte = Janela {
            x0: j.x0 + (p.x0 - j.x0) / lado * lado, y0: j.y0 + (p.y0 - j.y0) / lado * lado,
            x1: (j.x0 + ((p.x1 - 1 - j.x0) / lado + 1) * lado).min(j.x1), y1: (j.y0 + ((p.y1 - 1 - j.y0) / lado + 1) * lado).min(j.y1),
        };
        let formas: Vec<(Janela, &Forma)> = peca.formas.iter()
            .filter_map(|f| Some((self.vista.mapa.janela(f.caixa)?.comum(&parte)?, f))).collect();
        let mut tocados: Vec<Vec<&Forma>> = vec![Vec::new(); self.azulejos.len()];
        for (f, forma) in formas {
            for y in (f.y0 - j.y0) / lado..=(f.y1 - 1 - j.y0) / lado {
                for x in (f.x0 - j.x0) / lado..=(f.x1 - 1 - j.x0) / lado {
                    tocados[(y * self.colunas + x) as usize].push(forma);
                }
            }
        }
        let mut desenho = Vec::new();
        for (k, formas) in tocados.into_iter().enumerate() {
            if formas.is_empty() {
                continue;
            }
            let mut tela = Tela::vazia(self.janela_do_azulejo(k), self.vista.mapa.fino);
            formas.into_iter().for_each(|f| tela.pintar(f));
            if tela.v.iter().all(|&t| t == VAZIO) {
                continue;
            }
            if self.azulejos[k].is_none() {
                self.azulejos[k] = Some(self.novo_azulejo(tela.janela));
            }
            tela.juntar(&self.azulejos[k].as_ref().unwrap().em_volta);
            desenho.push((k, tela));
        }
        desenho
    }

    fn novo_azulejo(&self, j: Janela) -> Azulejo {
        let mapa = self.vista.mapa;
        let mut em_volta = self.vista.desenhar(j, self.fora);
        self.paradas.iter().for_each(|f| em_volta.pintar(f));
        let mut resto = mapa.colorir(&em_volta);
        for (i, r) in resto.iter_mut().enumerate() {
            let (x, y) = (j.x0 + (i % j.largura()) as i32, j.y0 + (i / j.largura()) as i32);
            let alvo = mapa.alvo(x, y);
            // Onde há uma trama, compara-se com o que o resto do mapa lá põe.
            *r = if mapa.conta(x, y) { [r[0] - alvo[0], r[1] - alvo[1], r[2] - alvo[2]] } else { [0.0; 3] };
        }
        Azulejo { em_volta, resto }
    }

    /// Píxeis cuja cor muda entre dois desenhos da mesma parte, por ordem, e quanto.
    pub(crate) fn mudanca(&self, antes: &Desenho, depois: &Desenho, peso: f32) -> Esparso {
        let mut saida = Vec::new();
        let (mut p, mut q) = (antes.iter().peekable(), depois.iter().peekable());
        while let Some(k) = p.peek().map(|a| a.0).into_iter().chain(q.peek().map(|a| a.0)).min() {
            let em_volta = &self.azulejos[k].as_ref().unwrap().em_volta;
            let a = p.next_if(|a| a.0 == k).map_or(em_volta, |a| &a.1);
            let b = q.next_if(|a| a.0 == k).map_or(em_volta, |a| &a.1);
            self.mudanca_no_azulejo(k as u32, a, b, peso, &mut saida);
        }
        saida
    }

    fn mudanca_no_azulejo(&self, k: u32, antes: &Tela, depois: &Tela, peso: f32, saida: &mut Esparso) {
        let mapa = self.vista.mapa;
        let j = antes.janela;
        let (l, fino) = (j.largura(), antes.fino);
        let peso = peso / (fino * fino) as f32;
        let mut linha = vec![[0.0f32; 3]; l];
        let (mut mexida, mut preta) = (vec![false; l], vec![false; l]);
        for y in 0..j.altura() {
            let faixa = y * fino * l * fino..(y + 1) * fino * l * fino;
            let (a, b) = (&antes.v[faixa.clone()], &depois.v[faixa]);
            if a == b {
                continue;
            }
            for (i, (p, q)) in a.iter().zip(b).enumerate() {
                if p != q {
                    let x = i % (l * fino) / fino;
                    let (c, d) = (mapa.cores.de(*p), mapa.cores.de(*q));
                    for e in 0..3 {
                        linha[x][e] += (d[e] - c[e]) * peso;
                    }
                    mexida[x] = true;
                    preta[x] |= escura(c) || escura(d);
                }
            }
            for x in 0..l {
                if std::mem::take(&mut mexida[x]) {
                    let (v, preta) = (std::mem::take(&mut linha[x]), std::mem::take(&mut preta[x]));
                    let (gx, gy) = (j.x0 + x as i32, j.y0 + y as i32);
                    if mapa.conta(gx, gy) || preta && mapa.sem_preto(gx, gy) {
                        saida.push((k, (y * l + x) as u32, v));
                    }
                }
            }
        }
    }
}

fn produto(a: &Esparso, b: &Esparso) -> f64 {
    let (mut i, mut k, mut s) = (0, 0, 0.0f64);
    while i < a.len() && k < b.len() {
        match (a[i].0, a[i].1).cmp(&(b[k].0, b[k].1)) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => k += 1,
            std::cmp::Ordering::Equal => {
                s += (0..3).map(|e| (a[i].2[e] * b[k].2[e]) as f64).sum::<f64>();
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
        let grupos: Vec<&[Pega]> = todas.chunks(MAXIMO).collect();
        self.por_partes(peca, &grupos, 2, |g| g, |p, g| self.acertar_grupo(p, fora, g, &peca.aneis, alcance_mm * self.mapa.mm))
    }

    /// Acerta um objeto grupo a grupo. Nos objetos muito grandes, os grupos que não são seguidos
    /// (um em cada tantos) acertam-se ao mesmo tempo.
    fn por_partes<G: Sync>(
        &self, peca: &Peca, grupos: &[G], tantos: usize, pegas: impl Fn(&G) -> &[Pega],
        acertar: impl Fn(&Peca, &G) -> Option<(Vec<Anel>, Option<Peca>)> + Sync,
    ) -> Option<Peca> {
        let mut atual = peca.clone();
        if grupos.len() < 16 || !self.partes_soltas(peca) {
            let mut mudou = false;
            for g in grupos {
                if let Some(novo) = acertar(&atual, g) {
                    self.aplicar(&mut atual, novo);
                    mudou = true;
                }
            }
            return mudou.then_some(atual);
        }
        atual.formas.clear();
        let mut mudou = false;
        for p in 0..tantos {
            let vez: Vec<&G> = grupos.iter().skip(p).step_by(tantos).collect();
            let novos: Vec<(&G, Vec<Anel>)> = vez.par_iter().filter_map(|&g| Some((g, acertar(&atual, g)?.0))).collect();
            for (g, aneis) in novos {
                for pega in pegas(g) {
                    for &k in pega.juntos.iter().chain([&pega.v]) {
                        atual.aneis[pega.anel][k] = aneis[pega.anel][k];
                    }
                }
                mudou = true;
            }
        }
        atual.preparar(&self.mapa.desenhador);
        mudou.then_some(atual)
    }

    /// Mexer num vértice só altera o desenho perto dele.
    fn partes_soltas(&self, peca: &Peca) -> bool {
        peca.tipo == Tipo::Area || peca.simbolo.traco_simples()
    }

    fn aplicar(&self, peca: &mut Peca, (aneis, pronta): (Vec<Anel>, Option<Peca>)) {
        match pronta {
            Some(p) => *peca = p,
            None => {
                peca.aneis = aneis;
                peca.preparar(&self.mapa.desenhador);
            }
        }
    }

    /// Ajusta algumas incógnitas de um objeto, sem se afastar mais do que o alcance dos anéis iniciais.
    pub fn ajustar_grupo(&self, peca: &mut Peca, fora: Option<usize>, grupo: &[Pega], inicio: &[Anel], alcance: f64) -> bool {
        let novo = self.acertar_grupo(peca, fora, grupo, inicio, alcance);
        novo.map(|n| self.aplicar(peca, n)).is_some()
    }

    /// Se mexer nas pegas dá um nó que não existia: o erro desce, mas ninguém desenha assim.
    fn embaraca(&self, peca: &Peca, antes: &[Anel], depois: &[Anel], pegas: &[Pega]) -> bool {
        let quais: HashSet<usize> = pegas.iter().map(|p| p.anel).collect();
        let nos = |a: &[Anel]| quais.iter().map(|&k| embaracos(&a[k], peca.tipo == Tipo::Linha, self.mapa.mm)).sum::<usize>();
        peca.tipo != Tipo::Ponto && nos(depois) > nos(antes)
    }

    /// Os anéis com o grupo ajustado, se melhorarem, e o objeto já pronto quando se desenhou inteiro.
    fn acertar_grupo(
        &self, peca: &Peca, fora: Option<usize>, grupo: &[Pega], inicio: &[Anel], alcance: f64,
    ) -> Option<(Vec<Anel>, Option<Peca>)> {
        let mapa = self.mapa;
        let folga = 2.0 + mapa.mm * if peca.tipo == Tipo::Linha { 0.7 } else { 0.15 };
        let caixas: Vec<Caixa> = grupo.iter().map(|p| caixa_da_pega(peca, p, folga)).collect();
        let janela = mapa.janela(caixas.iter().fold(Caixa::VAZIA, |a, b| a.unir(*b)))?;
        if janela.pixeis() > 1_000_000 && grupo.len() > 2 {
            // Lados compridos: menos incógnitas de cada vez.
            let (a, b) = grupo.split_at(grupo.len() / 2);
            let mut nova = peca.clone();
            let mudou = self.ajustar_grupo(&mut nova, fora, a, inicio, alcance) | self.ajustar_grupo(&mut nova, fora, b, inicio, alcance);
            return mudou.then(|| (nova.aneis.clone(), Some(nova)));
        }
        // O que não muda pinta-se uma só vez; o objeto fica reduzido à parte que muda.
        let (local, paradas) = Local::novo(peca, grupo, janela, mapa);
        let partes: Vec<Option<Janela>> = caixas.iter().map(|c| mapa.janela(*c)).collect();
        let mut trabalho = local.peca(peca, &peca.aneis, mapa);
        let mut zona = Zona::nova(self, fora, paradas, janela, &trabalho);
        if zona.quadrado() < 200.0 {
            return None;
        }
        let (n, mut mudou) = (grupo.len(), false);
        let mut atuais = peca.aneis.clone();
        for _ in 0..3 {
            let derivadas: Vec<Esparso> = grupo.iter().zip(&partes).map(|(p, parte)| {
                let Some(parte) = parte else { return Vec::new() };
                let telas = [-PASSO, PASSO].map(|d| {
                    let aneis = mover(&atuais, std::slice::from_ref(p), &[d]);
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
            let b: Vec<f64> = derivadas.iter().map(|d| -d.iter().map(|(k, i, v)| {
                let r = zona.resto(*k, *i);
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
                let aneis = mover(&atuais, grupo, &passo);
                if desvio(&aneis, inicio) > alcance || self.embaraca(peca, &atuais, &aneis, grupo) {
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
            atuais = aneis;
            trabalho = candidata;
            zona.trocar(tela, &dif);
            mudou = true;
            if ganho < 0.02 * zona.quadrado() {
                break;
            }
        }
        mudou.then(|| (atuais, local.completa().then_some(trabalho)))
    }
}

/// Deslocações que o polimento experimenta, em píxeis.
const TOQUES: [f64; 8] = [0.5, -0.5, 0.25, -0.25, 0.12, -0.12, 0.06, -0.06];
/// Descida do erro que justifica um toque: cerca de um quarto de um píxel de alto contraste.
const GANHO_DO_TOQUE: f64 = 1500.0;

impl Vista<'_> {
    fn polida(&self, peca: &Peca, i: usize) -> Option<Peca> {
        if peca.formas.is_empty() || self.mapa.janela(peca.caixa).is_none() {
            return None;
        }
        self.por_partes(peca, &toques(peca), 3, |t| &t.pegas, |p, t| self.polir_lado(p, i, t, &peca.aneis))
    }

    fn polir_lado(&self, peca: &Peca, i: usize, lado: &Toque, inicio: &[Anel]) -> Option<(Vec<Anel>, Option<Peca>)> {
        let mapa = self.mapa;
        let folga = 2.0 + mapa.mm * if peca.tipo == Tipo::Linha { 0.7 } else { 0.15 };
        let caixa = lado.pegas.iter().fold(Caixa::VAZIA, |c, p| c.unir(caixa_da_pega(peca, p, folga)));
        let janela = mapa.janela(caixa).filter(|j| j.pixeis() < 1_000_000)?;
        let (local, paradas) = Local::novo(peca, &lado.pegas, janela, mapa);
        let mut trabalho = local.peca(peca, &peca.aneis, mapa);
        let mut zona = Zona::nova(self, Some(i), paradas, janela, &trabalho);
        let mut mudou = false;
        let mut atuais = peca.aneis.clone();
        for _ in 0..4 {
            if zona.quadrado() < 2.0 * GANHO_DO_TOQUE {
                break;
            }
            let mut melhor = None;
            for direcao in lado.direcoes(&atuais) {
                for d in TOQUES {
                    let aneis = mover(&atuais, &lado.pegas, &direcao.iter().map(|v| v * d).collect::<Vec<_>>());
                    if desvio(&aneis, inicio) > ALCANCE_MM * mapa.mm || self.embaraca(peca, &atuais, &aneis, &lado.pegas) {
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
            atuais = aneis;
            trabalho = candidata;
            zona.trocar(tela, &dif);
            mudou = true;
        }
        mudou.then(|| (atuais, local.completa().then_some(trabalho)))
    }
}

/// Nós vizinhos.
const VOLTA: [[f64; 2]; 8] = [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0], [1.0, 1.0], [-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0]];

impl Vista<'_> {
    /// O objeto com os vértices nos nós que melhor explicam a imagem.
    fn assentada(&self, peca: &Peca, i: usize) -> Option<Peca> {
        if peca.formas.is_empty() || self.mapa.janela(peca.caixa).is_none() {
            return None;
        }
        // Os vértices vão primeiro para o nó mais próximo; as pegas das curvas acompanham-nos.
        let d = &self.mapa.desenhador;
        let movidas: Vec<(Pega, f64)> = pegas(peca).into_iter().filter(|p| p.juntos[0] == p.v).filter_map(|p| match p.modo {
            Modo::Mover(e) => {
                let v = peca.aneis[p.anel][p.v].p();
                Some((p, d.no(v)[e] - v[e]))
            }
            _ => None,
        }).filter(|(_, d)| d.abs() > 1e-9).collect();
        let (quais, quanto): (Vec<Pega>, Vec<f64>) = movidas.into_iter().unzip();
        let peca = peca.com_aneis(d, mover(&peca.aneis, &quais, &quanto));
        let nova = self.por_partes(&peca, &toques(&peca), 4, |t| &t.pegas, |p, t| self.assentar_lado(p, i, t, &peca.aneis));
        nova.or_else(|| (!quais.is_empty()).then_some(peca))
    }

    fn assentar_lado(&self, peca: &Peca, i: usize, lado: &Toque, inicio: &[Anel]) -> Option<(Vec<Anel>, Option<Peca>)> {
        let mapa = self.mapa;
        let g = mapa.desenhador.grao;
        let folga = 2.0 + mapa.mm * if peca.tipo == Tipo::Linha { 0.7 } else { 0.15 };
        let caixa = lado.pegas.iter().fold(Caixa::VAZIA, |c, p| c.unir(caixa_da_pega(peca, p, folga)));
        let janela = mapa.janela(caixa).filter(|j| j.pixeis() < 1_000_000)?;
        let (local, paradas) = Local::novo(peca, &lado.pegas, janela, mapa);
        let mut trabalho = local.peca(peca, &peca.aneis, mapa);
        let mut zona = Zona::nova(self, Some(i), paradas, janela, &trabalho);
        let passos = lado.passos(peca.tipo == Tipo::Ponto);
        let mut mudou = false;
        let mut atuais = peca.aneis.clone();
        for _ in 0..8 {
            if zona.quadrado() < 2.0 * GANHO_DO_TOQUE {
                break;
            }
            let mut melhor = None;
            for passo in &passos {
                let aneis = mover(&atuais, &lado.pegas, &passo.iter().map(|v| v * g).collect::<Vec<_>>());
                if desvio(&aneis, inicio) > ALCANCE_MM * mapa.mm || self.embaraca(peca, &atuais, &aneis, &lado.pegas) {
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
            let Some((_, aneis, candidata, tela, dif)) = melhor else { break };
            atuais = aneis;
            trabalho = candidata;
            zona.trocar(tela, &dif);
            mudou = true;
        }
        mudou.then(|| (atuais, local.completa().then_some(trabalho)))
    }
}

/// Incógnitas que se experimentam em conjunto: as de um lado ou a de uma só pega.
struct Toque {
    pegas: Vec<Pega>,
    /// O lado, se for um lado: as quatro primeiras incógnitas movem os extremos dele.
    lado: bool,
}

impl Toque {
    /// Deslocações a experimentar na grelha, em nós: cada extremo do lado, o lado inteiro e o lado a rodar.
    fn passos(&self, ponto: bool) -> Vec<Vec<f64>> {
        let longe = || VOLTA[..4].iter().map(|d| d.map(|v| 2.0 * v));
        if ponto {
            return VOLTA.iter().copied().chain(longe()).map(|d| d.to_vec()).collect();
        }
        if !self.lado {
            let n = self.pegas.len();
            return (0..n).flat_map(|k| [1.0, -1.0, 2.0, -2.0, 0.5, -0.5].map(|d| (0..n).map(|i| if i == k { d } else { 0.0 }).collect())).collect();
        }
        VOLTA.iter().copied().chain(longe()).flat_map(|[x, y]| {
            [vec![x, y, x, y], vec![x, y, 0.0, 0.0], vec![0.0, 0.0, x, y], vec![x, y, -x, -y]]
        }).collect()
    }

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

/// Os índices que ficam de um anel, e se a curva que lá começa também fica.
type Resumo = Vec<(usize, bool)>;

/// A parte de um objeto grande que muda com um grupo de incógnitas.
struct Local {
    /// Primeiro e último índice da parte de uma linha comprida.
    corte: Option<(usize, usize)>,
    /// De uma área, o que basta de cada anel para a desenhar na janela.
    aneis: Option<Vec<(usize, Resumo)>>,
}

impl Local {
    /// Devolve também o que não muda e fica de fora.
    fn novo(peca: &Peca, grupo: &[Pega], janela: Janela, mapa: &Mapa) -> (Self, Vec<Forma>) {
        let mut local = Local { corte: None, aneis: None };
        let mut paradas = Vec::new();
        if peca.tipo == Tipo::Linha && peca.simbolo.traco_simples() && peca.aneis[0].len() > 24 {
            let anel = &peca.aneis[0];
            let (a, b) = corte(anel, grupo);
            for resto in [&anel[..a + 1], &anel[b..]] {
                if resto.len() > 1 {
                    let caixa = janela.caixa();
                    let parte = peca.com_aneis(&mapa.desenhador, vec![resto.to_vec()]);
                    paradas.extend(parte.formas.into_iter().filter(|f| f.caixa.toca(&caixa)));
                }
            }
            local.corte = Some((a, b));
        } else if peca.simbolo.so_cor().is_some() && peca.tipo == Tipo::Area && peca.aneis.iter().map(Vec::len).sum::<usize>() > 24 {
            let caixa = janela.caixa().alargar(4.0);
            local.aneis = Some(peca.aneis.iter().enumerate()
                .filter(|(_, anel)| Caixa::de(anel.iter().map(|v| v.p())).toca(&caixa))
                .map(|(r, anel)| (r, resumir(anel, &caixa))).collect());
        }
        (local, paradas)
    }

    fn completa(&self) -> bool {
        self.corte.is_none() && self.aneis.is_none()
    }

    fn peca(&self, peca: &Peca, aneis: &[Anel], mapa: &Mapa) -> Peca {
        let aneis = match (self.corte, &self.aneis) {
            (Some((a, b)), _) => vec![aneis[0][a..=b].to_vec()],
            (_, Some(lista)) => lista.iter().map(|(r, indices)| indices.iter().map(|&(k, curva)| {
                let v = aneis[*r][k];
                Vertice { marca: if curva { v.marca } else { v.marca & !CURVA }, ..v }
            }).collect()).collect(),
            _ => aneis.to_vec(),
        };
        peca.com_aneis(&mapa.desenhador, aneis)
    }
}

/// Um anel com menos lados e o mesmo interior dentro da caixa: os lados seguidos que ficam todos
/// para o mesmo lado dela fazem-se num só.
fn resumir(anel: &[Vertice], caixa: &Caixa) -> Resumo {
    let c = caixa.0;
    let n = anel.len();
    let mut saida = Vec::new();
    let mut seguidos = [false; 4]; // à esquerda, à direita, acima e abaixo da caixa
    for v in lados(anel, true) {
        let fim = if anel[v].curvo() { 3 } else { 1 };
        let mut fora = [true; 4];
        for d in 0..=fim {
            let p = anel[(v + d) % n];
            let este = [p.x < c[0], p.x > c[2], p.y < c[1], p.y > c[3]];
            (0..4).for_each(|k| fora[k] &= este[k]);
        }
        if !fora.contains(&true) {
            saida.extend((v..v + fim).map(|k| (k, true)));
            seguidos = fora;
            continue;
        }
        let comum = [0, 1, 2, 3].map(|k| seguidos[k] && fora[k]);
        if comum.contains(&true) {
            seguidos = comum;
        } else {
            saida.push((v, false));
            seguidos = fora;
        }
    }
    saida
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

#[cfg(test)]
mod testes {
    use super::*;
    use crate::desenho::{Desenhador, FINO};
    use crate::simbolos::{Simbolo, SimboloArea};

    #[test]
    fn um_anel_resumido_fica_igual_dentro_da_caixa() {
        // Uma estrela irregular, com lados curvos de três em três.
        let mut anel: Anel = (0..240).map(|k| {
            let a = k as f64 * std::f64::consts::TAU / 240.0;
            let r = 90.0 + 25.0 * (a * 9.0).sin() + 12.0 * (a * 31.0).cos();
            Vertice::novo(150.0 + r * a.cos(), 150.0 + r * a.sin())
        }).collect();
        (0..240).step_by(6).for_each(|k| anel[k].marca = CURVA);
        let desenhador = Desenhador::novo(500.0);
        let simbolo = Simbolo::Area(SimboloArea { cor: Some(3), ..Default::default() });
        for (x, y) in [(40, 60), (120, 30), (200, 150), (140, 140), (60, 200)] {
            let janela = Janela { x0: x, y0: y, x1: x + 50, y1: y + 40 };
            let resumo = resumir(&anel, &janela.caixa().alargar(2.0));
            assert!(resumo.len() < 150, "{}", resumo.len());
            let curto: Anel = resumo.iter().map(|&(k, curva)| Vertice { marca: if curva { anel[k].marca } else { 0 }, ..anel[k] }).collect();
            let telas = [&anel, &curto].map(|a| {
                let mut t = Tela::vazia(janela, FINO);
                desenhador.objeto(&simbolo, Tipo::Area, std::slice::from_ref(a), 0.0).iter().for_each(|f| t.pintar(f));
                t.v
            });
            assert!(telas[0] == telas[1], "{x} {y}");
        }
    }
}
