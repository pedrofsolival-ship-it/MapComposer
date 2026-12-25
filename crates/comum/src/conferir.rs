//! Conferência: retira, corrige e acrescenta objetos, comparando o desenho com a imagem.
//!
//! Cada alteração é desenhada e só fica se aproximar claramente o desenho da imagem: objetos a
//! mais, pontas compridas de mais, símbolos trocados por outros da mesma família, vértices em
//! falta e manchas ou traços que nenhum objeto desenha.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use rayon::prelude::*;

use crate::desenho::{falhas_em, Forma, Janela, Tela, Tinta};
use crate::geometria::*;
use crate::mapa::{Mapa, Peca, Rgb, Vista};
use crate::omap::{tipo_do_simbolo, Tipo};
use crate::progresso::Conta;
use crate::refino::{pegas, Fixo};
use crate::simbolos::{Simbolo, Tracejado};

/// Píxeis errados a menos que justificam uma alteração.
pub(crate) const GANHO: f64 = 3.0;
/// Erro de um píxel que conta para procurar objetos em falta.
const ERRADO: f32 = 0.2;
const BLOCO: i32 = 48;
/// Vezes que se procura emendar linhas: cada emenda pode dar lugar a outra.
const RONDAS: usize = 3;

/// Comprimento de um troço curto, em milímetros.
const CURTO: f64 = 2.5;

/// O que a conferência precisa de saber da norma do mapa. Só se usam os símbolos que o ficheiro tiver.
#[derive(Default)]
pub struct Norma {
    /// Símbolos que se confundem uns com os outros.
    pub familias: Vec<Vec<&'static str>>,
    /// Uma linha lisa e, a seguir, as que são ela com pontos ou riscos.
    pub com_pontos: Vec<Vec<&'static str>>,
    /// Uma linha pode passar a tracejada só por o erro descer, mesmo que se vejam menos de metade das falhas.
    pub tracejar_pelo_erro: bool,
    /// Linhas que podem continuar umas nas outras, com outro símbolo.
    pub trocos: Vec<Vec<&'static str>>,
    /// Linhas que nunca têm quinas.
    pub lisos: Vec<&'static str>,
    /// Símbolos com que se desenha o que falta, por ordem de preferência.
    pub areas: Vec<&'static str>,
    pub linhas: Vec<&'static str>,
    pub pontos: Vec<&'static str>,
    /// Pedras: nunca estão em cima de um muro nem umas nas outras.
    pub pedras: Vec<&'static str>,
    /// Símbolos pontuais que se confundem com uma pedra e outras coisas à volta dela.
    pub inteiros: Vec<&'static str>,
    /// Áreas com contorno: o símbolo completo, a área sem ele e a linha do contorno.
    pub contornados: Vec<[&'static str; 3]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Contas {
    pub mudados: usize,
    pub tirados: usize,
    pub novos: usize,
}

struct Ruido {
    /// Descida do erro que justifica uma alteração.
    minimo: f64,
    /// Erro ao longo de um lado a partir do qual se procura uma falha.
    falha: f64,
}

struct Conferente<'a> {
    vista: Vista<'a>,
    norma: &'a Norma,
    fixo: &'a Fixo,
    ruido: &'a Ruido,
    resto: &'a [f32],
    /// Blocos do mapa do erro que já mudaram.
    locais: HashMap<(i32, i32), Vec<f32>>,
}

impl Mapa {
    /// Uma passagem por todo o mapa. Devolve as contas e os objetos em que mexeu, para os refinar.
    pub fn conferir(&mut self, norma: &Norma, fixo: &Fixo) -> (Contas, HashSet<usize>) {
        let mut contas = Contas::default();
        let mut mexidos = HashSet::new();
        let resto = self.mapa_do_erro();
        let ruido = self.medir_ruido(norma, fixo, &resto);
        let todos: HashSet<usize> = (0..self.pecas.len()).filter(|&i| self.pecas[i].is_some()).collect();
        let zonas = self.zonas(&todos, 0);
        let conta = Conta::nova(zonas.iter().map(Vec::len).sum());
        for lotes in zonas {
            let resultados: Vec<_> = lotes.par_iter().map(|lote| {
                let mut c = Conferente { vista: self.vista(), norma, fixo, ruido: &ruido, resto: &resto, locais: HashMap::new() };
                lote.iter().for_each(|&i| c.conferir(i));
                conta.mais_um();
                (c.vista.mudadas, c.vista.novas)
            }).collect();
            let (mudadas, novas): (Vec<_>, Vec<_>) = resultados.into_iter().unzip();
            for p in novas.into_iter().flatten() {
                contas.novos += 1;
                mexidos.insert(self.acrescentar((*p).clone()));
            }
            for (i, peca) in mudadas.into_iter().flatten() {
                match &peca {
                    Some(_) => {
                        contas.mudados += 1;
                        mexidos.insert(i);
                    }
                    None => contas.tirados += 1,
                }
                self.trocar(i, peca.map(|p| (*p).clone()));
            }
        }
        // Só depois de cada linha ter o símbolo certo se sabe quais são a mesma.
        for _ in 0..RONDAS {
            let emendas = self.emendas(&norma.com_pontos, fixo, ruido.minimo);
            if emendas.is_empty() {
                break;
            }
            for e in emendas {
                contas.tirados += e.mudadas.values().filter(|p| p.is_none()).count();
                contas.mudados += 1;
                contas.novos += e.novas.len();
                for (i, nova) in e.mudadas {
                    mexidos.insert(i);
                    self.trocar(i, nova.map(|p| (*p).clone()));
                }
                mexidos.extend(e.novas.iter().map(|p| self.acrescentar((**p).clone())));
            }
        }
        let resto = self.mapa_do_erro();
        for lotes in series(self.manchas(&resto)) {
            let novas: Vec<Arc<Peca>> = lotes.par_iter().flat_map_iter(|manchas| {
                let mut c = Conferente { vista: self.vista(), norma, fixo, ruido: &ruido, resto: &resto, locais: HashMap::new() };
                for &m in manchas {
                    if let Some(p) = c.o_que_falta(m) {
                        c.vista.novas.push(Arc::new(p)); // os seguintes já contam com este
                    }
                }
                c.vista.novas
            }).collect();
            contas.novos += novas.len();
            for p in novas {
                mexidos.insert(self.acrescentar((*p).clone()));
            }
        }
        (contas, mexidos)
    }

    /// Erro de cada píxel do mapa inteiro.
    pub(crate) fn mapa_do_erro(&self) -> Vec<f32> {
        let vista = self.vista();
        let partes: Vec<(Janela, Vec<f32>)> = self.janelas(500).par_iter().map(|&j| (j, vista.erro(j))).collect();
        let mut saida = vec![0.0; self.imagem.rgb.len()];
        for (j, erro) in partes {
            for (y, linha) in erro.chunks_exact(j.largura()).enumerate() {
                let inicio = (j.y0 as usize + y) * self.imagem.largura + j.x0 as usize;
                saida[inicio..inicio + linha.len()].copy_from_slice(linha);
            }
        }
        saida
    }

    /// Erro habitual ao longo de um lado certo, que vem da imagem: uma falha tem de se destacar dele.
    fn medir_ruido(&self, norma: &Norma, fixo: &Fixo, resto: &[f32]) -> Ruido {
        let todos = Ruido { minimo: 0.0, falha: -1.0 };
        let mut lados: Vec<f64> = self.pecas.par_iter().flatten().flat_map_iter(|p| {
            let c = Conferente { vista: self.vista(), norma, fixo, ruido: &todos, resto, locais: HashMap::new() };
            c.lados_com_falha(p).into_iter().map(|f| f.erro).collect::<Vec<_>>()
        }).collect();
        lados.sort_by(f64::total_cmp);
        let ruido = lados.get(lados.len() / 2).copied().unwrap_or(0.0);
        Ruido { minimo: GANHO.max(0.7 * ruido), falha: GANHO.max(2.0 * ruido) }
    }

    /// Manchas do erro, das maiores para as menores, por zonas.
    fn manchas(&self, resto: &[f32]) -> HashMap<(i32, i32), Vec<Janela>> {
        let (l, a) = (self.imagem.largura, self.imagem.altura);
        let errado = |x: usize, y: usize| resto[y * l + x] > ERRADO;
        // Só contam os píxeis de um quadrado de 2 × 2 errado: os riscos de meio píxel ficam de fora.
        let mut marca = vec![false; l * a];
        for y in 1..a {
            for x in 1..l {
                if errado(x, y) && errado(x - 1, y) && errado(x, y - 1) && errado(x - 1, y - 1) {
                    [y * l + x, y * l + x - 1, (y - 1) * l + x, (y - 1) * l + x - 1].iter().for_each(|&i| marca[i] = true);
                }
            }
        }
        let minimo = (0.012 * self.mm * self.mm).max(5.0) as usize;
        let mut grupos: HashMap<(i32, i32), Vec<(usize, Janela)>> = HashMap::new();
        for i in 0..l * a {
            if !marca[i] {
                continue;
            }
            marca[i] = false;
            let (mut fila, mut n) = (vec![i], 0);
            let mut j = Janela { x0: i32::MAX, y0: i32::MAX, x1: 0, y1: 0 };
            while let Some(k) = fila.pop() {
                let (x, y) = ((k % l) as i32, (k / l) as i32);
                n += 1;
                j = Janela { x0: j.x0.min(x), y0: j.y0.min(y), x1: j.x1.max(x + 1), y1: j.y1.max(y + 1) };
                for (u, v) in vizinhos8(x, y, l, a) {
                    let q = v * l + u;
                    if std::mem::take(&mut marca[q]) {
                        fila.push(q);
                    }
                }
            }
            if n >= minimo {
                grupos.entry((j.x0 / 400, j.y0 / 400)).or_default().push((n, j));
            }
        }
        grupos.into_iter().map(|(z, mut g)| {
            g.sort_by_key(|(n, j)| (std::cmp::Reverse(*n), j.y0, j.x0));
            (z, g.into_iter().map(|(_, j)| j).collect())
        }).collect()
    }
}

fn vizinhos8(x: i32, y: i32, l: usize, a: usize) -> impl Iterator<Item = (usize, usize)> {
    (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| (x + dx, y + dy)))
        .filter(move |&(u, v)| (u, v) != (x, y) && u >= 0 && v >= 0 && (u as usize) < l && (v as usize) < a)
        .map(|(u, v)| (u as usize, v as usize))
}

/// Separa as zonas em quatro séries, para que as de uma série não se toquem.
fn series<T>(grupos: HashMap<(i32, i32), Vec<T>>) -> Vec<Vec<Vec<T>>> {
    let mut saida: Vec<Vec<Vec<T>>> = (0..4).map(|_| Vec::new()).collect();
    for ((x, y), g) in grupos {
        saida[((x & 1) + 2 * (y & 1)) as usize].push(g);
    }
    saida
}

impl Vista<'_> {
    /// Erro de cada píxel de uma janela.
    pub(crate) fn erro(&self, j: Janela) -> Vec<f32> {
        let cores = self.mapa.colorir(&self.desenhar(j, None));
        self.erro_das_cores(j, &cores, Mapa::erro)
    }

    pub(crate) fn erro_das_cores(&self, j: Janela, cores: &[Rgb], medida: Medida) -> Vec<f32> {
        cores.iter().enumerate().map(|(i, &c)| {
            let (x, y) = (j.x0 + (i % j.largura()) as i32, j.y0 + (i / j.largura()) as i32);
            medida(self.mapa, x, y, c)
        }).collect()
    }
}

struct Bloco {
    fundo: Tela,
    erro: Vec<f32>,
}

/// Quanto está errada a cor desenhada num píxel do mapa.
type Medida = fn(&Mapa, i32, i32, Rgb) -> f32;

/// Compara versões de um objeto: quanto sobe ou desce o erro quando cada uma se junta ao resto do mapa.
pub(crate) struct Comparador<'a> {
    vista: &'a Vista<'a>,
    medida: Medida,
    fora: Option<usize>,
    zona: Option<Janela>,
    blocos: RefCell<HashMap<(i32, i32), Bloco>>,
}

impl<'a> Comparador<'a> {
    pub fn novo(vista: &'a Vista<'a>, fora: Option<usize>, zona: Option<Janela>) -> Self {
        Comparador { vista, medida: Mapa::erro, fora, zona, blocos: RefCell::new(HashMap::new()) }
    }

    /// Outro, que só olha para uma parte da imagem.
    pub fn na_zona(&self, zona: Janela) -> Self {
        Comparador { medida: self.medida, ..Comparador::novo(self.vista, self.fora, Some(zona)) }
    }

    /// Outro, para o qual trocar duas cores parecidas é um erro como os outros. O custo é o número de píxeis errados.
    pub fn em_tons(&self) -> Self {
        Comparador { medida: Mapa::outro_tom, ..Comparador::novo(self.vista, self.fora, self.zona) }
    }

    pub fn mapa(&self) -> &'a Mapa {
        self.vista.mapa
    }

    /// Diferença do erro com e sem o objeto (negativa se ele fizer falta) e se alguma parte dele se vê.
    pub fn custo(&self, peca: &Peca) -> (f64, bool) {
        self.custo_das_formas(&peca.formas)
    }

    pub fn custo_das_formas(&self, formas: &[Forma]) -> (f64, bool) {
        let mapa = self.vista.mapa;
        let limite = self.zona.unwrap_or(Janela { x0: 0, y0: 0, x1: mapa.imagem.largura as i32, y1: mapa.imagem.altura as i32 });
        let mut por_bloco: HashMap<(i32, i32), Vec<&Forma>> = HashMap::new();
        for f in formas {
            let Some(j) = mapa.janela(f.caixa) else { continue };
            let (x0, y0, x1, y1) = (j.x0.max(limite.x0), j.y0.max(limite.y0), j.x1.min(limite.x1), j.y1.min(limite.y1));
            if x0 < x1 && y0 < y1 {
                for by in y0 / BLOCO..=(y1 - 1) / BLOCO {
                    for bx in x0 / BLOCO..=(x1 - 1) / BLOCO {
                        por_bloco.entry((bx, by)).or_default().push(f);
                    }
                }
            }
        }
        let (mut total, mut visto) = (0.0, false);
        let mut blocos = self.blocos.borrow_mut();
        for (chave, formas) in por_bloco {
            let bloco = blocos.entry(chave).or_insert_with(|| {
                let j = Janela {
                    x0: (chave.0 * BLOCO).max(limite.x0), y0: (chave.1 * BLOCO).max(limite.y0),
                    x1: ((chave.0 + 1) * BLOCO).min(limite.x1), y1: ((chave.1 + 1) * BLOCO).min(limite.y1),
                };
                let fundo = self.vista.desenhar(j, self.fora);
                let erro = self.vista.erro_das_cores(j, &mapa.colorir(&fundo), self.medida);
                Bloco { fundo, erro }
            });
            let mut tela = bloco.fundo.clone();
            formas.iter().for_each(|f| tela.pintar(f));
            let j = tela.janela;
            let fino = tela.fino;
            let (l, lf) = (j.largura(), j.largura() * fino);
            for y in 0..j.altura() {
                let faixa = y * fino * lf..(y + 1) * fino * lf;
                let (a, b) = (&bloco.fundo.v[faixa.clone()], &tela.v[faixa]);
                if a == b {
                    continue;
                }
                visto = true;
                for x in 0..l {
                    let parte = |s: usize| s * lf + x * fino..s * lf + (x + 1) * fino;
                    if (0..fino).all(|s| a[parte(s)] == b[parte(s)]) {
                        continue;
                    }
                    let (gx, gy) = (j.x0 + x as i32, j.y0 + y as i32);
                    if !mapa.conta(gx, gy) && !mapa.sem_preto(gx, gy) {
                        continue;
                    }
                    let mut cor = [0.0f32; 3];
                    for s in 0..fino {
                        for &p in &b[parte(s)] {
                            let c = mapa.cores.de(p);
                            (0..3).for_each(|e| cor[e] += c[e]);
                        }
                    }
                    let cor = cor.map(|v| v / (fino * fino) as f32);
                    total += ((self.medida)(mapa, gx, gy, cor) - bloco.erro[y * l + x]) as f64;
                }
            }
        }
        (total, visto)
    }
}

/// Lado com erro ao longo dele.
struct Falha {
    erro: f64,
    anel: usize,
    v: usize,
    seguinte: usize,
    /// Parâmetro do sítio pior.
    t: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Divisao {
    /// Dois lados retos.
    Quina,
    /// Uma só curva em vez do lado.
    Arco,
    /// Duas curvas com um vértice liso.
    Curva,
    /// O mesmo lado, com um ponto de traço, que recomeça a contagem dos símbolos.
    Contagem,
}

impl Conferente<'_> {
    fn conferir(&mut self, i: usize) {
        let Some(peca) = self.vista.peca(i).cloned() else { return };
        if self.vista.mapa.janela(peca.caixa).is_none() {
            return; // fora da imagem não há com que comparar
        }
        let pequena = peca.caixa.tamanho() < 1.5e5;
        if pequena && !Comparador::novo(&self.vista, Some(i), None).custo(&peca).1 {
            self.vista.mudadas.insert(i, None); // está todo tapado
            return;
        }
        if !(self.fixo)(&peca) {
            self.juntar_pedacos(i);
            self.trocar_simbolo(i);
            match peca.tipo {
                Tipo::Ponto => {}
                Tipo::Area => self.dividir_lados(i),
                Tipo::Linha => {
                    self.cortar_pontas(i);
                    self.partir(i);
                    self.marcar_contagens(i);
                    self.dividir_lados(i);
                }
            }
        }
        if pequena || peca.tipo != Tipo::Area {
            let atual = self.vista.peca(i).unwrap();
            if Comparador::novo(&self.vista, Some(i), None).custo(atual).0 > self.ruido.minimo {
                self.vista.mudadas.insert(i, None);
            }
        }
    }

    fn peca(&self, i: usize) -> &Arc<Peca> {
        self.vista.peca(i).expect("o objeto existe")
    }

    /// Fica com a nova versão e atualiza o mapa do erro à volta das duas.
    fn aceitar(&mut self, i: usize, nova: Peca, zona: Option<Janela>) {
        let caixa = zona.map_or_else(|| nova.caixa.unir(self.peca(i).caixa), |z| z.caixa());
        self.vista.mudadas.insert(i, Some(Arc::new(nova)));
        self.atualizar(caixa);
    }

    fn atualizar(&mut self, caixa: Caixa) {
        let Some(j) = self.vista.mapa.janela(caixa) else { return };
        if j.pixeis() > 1_000_000 {
            return; // o mapa do erro fica desatualizado; as tentativas seguintes decidem na mesma
        }
        let (l, a) = (self.vista.mapa.imagem.largura as i32, self.vista.mapa.imagem.altura as i32);
        for by in j.y0 / BLOCO..=(j.y1 - 1) / BLOCO {
            for bx in j.x0 / BLOCO..=(j.x1 - 1) / BLOCO {
                let b = Janela { x0: bx * BLOCO, y0: by * BLOCO, x1: ((bx + 1) * BLOCO).min(l), y1: ((by + 1) * BLOCO).min(a) };
                self.locais.insert((bx, by), self.vista.erro(b));
            }
        }
    }

    fn erro_em(&self, x: i32, y: i32) -> f32 {
        let largura = self.vista.mapa.imagem.largura as i32;
        if x < 0 || y < 0 || x >= largura || y >= self.vista.mapa.imagem.altura as i32 {
            return 0.0;
        }
        match self.locais.get(&(x / BLOCO, y / BLOCO)) {
            Some(b) => {
                let l = BLOCO.min(largura - x / BLOCO * BLOCO);
                b[(y % BLOCO * l + x % BLOCO) as usize]
            }
            None => self.resto[(y * largura + x) as usize],
        }
    }

    // Símbolos

    fn com_simbolo(&self, codigo: &str, peca: &Peca) -> Option<Peca> {
        let simbolo = self.vista.mapa.conjunto.por_codigo.get(codigo)?;
        Some(Peca::nova(&self.vista.mapa.desenhador, codigo.into(), simbolo.clone(), peca.tipo, peca.aneis.clone(), peca.angulo))
    }

    fn juntar_pedacos(&mut self, i: usize) {
        let codigo = self.peca(i).codigo.clone();
        let Some(familia) = self.norma.com_pontos.iter().find(|f| f.contains(&&*codigo)) else { return };
        if let Some(caixa) = self.vista.juntar_pedacos(i, familia, self.ruido.minimo) {
            self.atualizar(caixa);
        }
    }

    fn trocar_simbolo(&mut self, i: usize) {
        let peca = self.peca(i).clone();
        let mut candidatos: Vec<Peca> = Vec::new();
        if peca.tipo == Tipo::Area {
            candidatos.extend(self.cor_que_se_ve(&peca).and_then(|c| self.com_simbolo(c, &peca)));
        } else if let Some(f) = self.norma.familias.iter().find(|f| f.contains(&&*peca.codigo)) {
            candidatos.extend(f.iter().filter(|c| **c != &*peca.codigo).filter_map(|c| self.com_simbolo(c, &peca)));
            // Um troço curto encostado a outros não chega para dizer que o traço é mais largo.
            let largura = |p: &Peca| if let Simbolo::Linha(l) = &*p.simbolo { l.largura } else { 0.0 };
            let caixa = Caixa::de(peca.aneis.iter().flatten().map(Vertice::p));
            if norma([caixa.0[2] - caixa.0[0], caixa.0[3] - caixa.0[1]]) < CURTO * self.vista.mapa.mm {
                candidatos.retain(|c| largura(c) <= largura(&peca));
            }
        }
        // Um tracejado com as falhas um pouco ao lado fica pior do que uma linha contínua, mas é um tracejado.
        if tracejado(&peca).is_some() && self.falhas_a_vista(&peca) {
            candidatos.retain(|c| tracejado(c).is_some());
        } else if !self.norma.tracejar_pelo_erro {
            // E só há tracejados onde se virem as falhas, ainda que tenham a largura mais certa.
            candidatos.retain(|c| tracejado(c).is_none() || self.falhas_a_vista(c));
        }
        if candidatos.is_empty() {
            return;
        }
        let comparador = Comparador::novo(&self.vista, Some(i), None);
        let atual = comparador.custo(&peca).0;
        // Com outra largura, a posição certa também é outra: ajusta-se antes de comparar.
        let mal = peca.tipo == Tipo::Linha && self.lados_com_falha(&peca).iter().any(|f| f.erro > 2.0 * self.ruido.falha);
        let mut candidatos: Vec<(f64, Peca)> = candidatos.into_iter().map(|c| (comparador.custo(&c).0, c)).collect();
        if mal {
            // Ajustar uma linha comprida demora: só os símbolos que já ficam perto.
            candidatos.sort_by(|a, b| a.0.total_cmp(&b.0));
            candidatos.truncate(2);
            candidatos.retain(|(custo, _)| *custo < atual + 0.3 * atual.abs().max(self.ruido.falha));
            for (custo, c) in &mut candidatos {
                if let Some(nova) = self.vista.ajustada(c, Some(i), 0.25) {
                    (*custo, *c) = (comparador.custo(&nova).0, nova);
                }
            }
        }
        let melhor = candidatos.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((custo, nova)) = melhor {
            // Entre um tracejado sem falhas nenhumas à vista e uma linha contínua que fica quase igual, é a contínua.
            let exigido = if tracejado(&peca).is_some() && tracejado(&nova).is_none() && !self.falhas_a_vista(&peca) {
                -self.ruido.minimo
            } else {
                self.ruido.minimo * if mal { 2.0 } else { 1.0 }
            };
            if atual - custo > exigido {
                self.aceitar(i, nova, None);
            }
        }
    }

    fn falhas_a_vista(&self, peca: &Peca) -> bool {
        self.vista.mapa.falhas_a_vista(peca)
    }

    /// Símbolo da área com a cor que a imagem mostra onde esta está à vista, se for outra.
    fn cor_que_se_ve(&self, peca: &Peca) -> Option<&'static str> {
        let cor = peca.simbolo.so_cor()? as Tinta;
        if !self.norma.areas.contains(&&*peca.codigo) || peca.caixa.tamanho() > 1e6 {
            return None;
        }
        let j = self.vista.mapa.janela(peca.caixa)?;
        let mapa = self.vista.mapa;
        let fino = mapa.fino;
        let mut propria = Tela::vazia(j, fino);
        peca.formas.iter().for_each(|f| propria.pintar(f));
        let tudo = self.vista.desenhar(j, None);
        let (mut amostra, mut erro) = (Vec::new(), 0.0);
        for y in 0..j.altura() {
            for x in 0..j.largura() {
                let k = (y * fino + fino / 2) * j.largura() * fino + x * fino + fino / 2;
                let (gx, gy) = (j.x0 + x as i32, j.y0 + y as i32);
                if propria.v[k] == cor && tudo.v[k] == cor && mapa.conta(gx, gy) {
                    amostra.push(mapa.alvo(gx, gy));
                    erro += self.erro_em(gx, gy);
                }
            }
        }
        if amostra.len() < 6 || erro < 0.15 * amostra.len() as f32 {
            return None;
        }
        self.codigo_da_cor(mediana(&mut amostra), &self.norma.areas, 60.0).filter(|c| **c != *peca.codigo)
    }

    /// Primeiro símbolo da lista com a cor mais próxima da dada.
    fn codigo_da_cor(&self, cor: Rgb, lista: &[&'static str], limite: f32) -> Option<&'static str> {
        let d = |c: &str| self.cor_do_codigo(c).map_or(f32::MAX, |q| distancia(cor, q));
        lista.iter().copied().map(|c| (d(c), c)).filter(|(d, _)| *d < limite)
            .reduce(|a, b| if b.0 < a.0 { b } else { a }).map(|(_, c)| c)
    }

    fn cor_do_codigo(&self, codigo: &str) -> Option<Rgb> {
        let s = self.vista.mapa.conjunto.por_codigo.get(codigo)?;
        Some(*self.vista.mapa.cores.de(s.cor_principal()? as Tinta))
    }

    // Linhas

    fn cortar_pontas(&mut self, i: usize) {
        for fim in [true, false] {
            loop {
                let peca = self.peca(i).clone();
                let anel = &peca.aneis[0];
                let inicios = lados(anel, false);
                if inicios.len() < 2 || volta_ao_inicio(anel) {
                    break;
                }
                let mut resto = if fim { anel[..=inicios[inicios.len() - 1]].to_vec() } else { anel[inicios[1]..].to_vec() };
                resto.last_mut().unwrap().marca &= !CURVA;
                let nova = peca.com_aneis(&self.vista.mapa.desenhador, vec![resto]);
                let c = Comparador::novo(&self.vista, Some(i), None);
                if c.custo(&peca).0 - c.custo(&nova).0 < self.ruido.minimo {
                    break;
                }
                self.aceitar(i, nova, None);
            }
        }
    }

    /// Divide uma linha que a meio passa a ter outro símbolo, como um talude que continua em curva de nível.
    fn partir(&mut self, i: usize) {
        let peca = self.peca(i).clone();
        let Some(familia) = self.norma.trocos.iter().find(|f| f.contains(&&*peca.codigo)) else { return };
        let anel = &peca.aneis[0];
        if volta_ao_inicio(anel) || !self.lados_com_falha(&peca).iter().any(|f| f.erro > 2.0 * self.ruido.falha) {
            return;
        }
        // Os símbolos ao longo da linha mudam de lugar com o comprimento dela: há que tentar muitos cortes.
        let inicios = lados(anel, false);
        let total: usize = inicios.iter().map(|&v| pontos_do_lado(anel, v).len()).sum();
        let passo = (total as f64 / 60.0).max(1.5);
        let mut cortes: Vec<(usize, f64)> = Vec::new();
        for &v in &inicios {
            let n = (pontos_do_lado(anel, v).len() as f64 / passo).round().max(1.0) as usize;
            cortes.extend((0..n).map(|k| (v, k as f64 / n as f64)));
        }
        cortes.push((anel.len() - 1, 0.0));
        let d = &self.vista.mapa.desenhador;
        let c = Comparador::novo(&self.vista, Some(i), None);
        let simbolos: Vec<Peca> = familia.iter()
            .filter_map(|&codigo| if codigo == &*peca.codigo { Some((*peca).clone()) } else { self.com_simbolo(codigo, &peca) })
            .collect();
        // O melhor conjunto de troços até cada corte; os troços quase não se tocam e os custos somam-se.
        // Numa linha simples, o de um troço é a diferença entre os da linha até ao fim e até ao início dele.
        let custo = |q: usize, inicio: usize, fim: usize| c.custo(&simbolos[q].com_aneis(d, vec![troco(anel, cortes[inicio], cortes[fim])])).0;
        let somas: Vec<Option<Vec<f64>>> = (0..simbolos.len()).map(|q| simbolos[q].simbolo.linha_simples().then(|| {
            std::iter::once(0.0).chain((1..cortes.len()).map(|k| custo(q, 0, k))).collect()
        })).collect();
        let por_troco = 4.0 * self.ruido.minimo;
        let mut ate: Vec<(f64, usize, usize)> = vec![(0.0, 0, 0)];
        for fim in 1..cortes.len() {
            let mut melhor = (f64::INFINITY, 0, 0);
            for (q, soma) in somas.iter().enumerate() {
                for inicio in 0..fim {
                    let este = soma.as_ref().map_or_else(|| custo(q, inicio, fim), |s| s[fim] - s[inicio]);
                    let total = ate[inicio].0 + por_troco + este;
                    if total < melhor.0 {
                        melhor = (total, inicio, q);
                    }
                }
            }
            ate.push(melhor);
        }
        let mut partes = Vec::new();
        let mut fim = cortes.len() - 1;
        while fim > 0 {
            let (_, inicio, q) = ate[fim];
            partes.push(simbolos[q].com_aneis(d, vec![troco(anel, cortes[inicio], cortes[fim])]));
            fim = inicio;
        }
        let mut juntas = partes[0].clone();
        juntas.formas.extend(partes[1..].iter().flat_map(|p| p.formas.iter().cloned()));
        if partes.len() == 1 || c.custo(&peca).0 - c.custo(&juntas).0 < por_troco * partes.len() as f64 {
            return;
        }
        let fica = partes.pop().unwrap();
        self.vista.novas.extend(partes.into_iter().map(Arc::new));
        self.aceitar(i, fica, None);
    }

    /// Põe ou tira pontos de traço nos vértices, se os símbolos ao longo da linha ficarem mais certos.
    fn marcar_contagens(&mut self, i: usize) {
        if !self.peca(i).simbolo.tem_meio() {
            return;
        }
        for _ in 0..8 {
            let peca = self.peca(i).clone();
            let anel = &peca.aneis[0];
            let lista = vertices(anel);
            if lista.len() < 3 || lista.len() > 60 {
                return;
            }
            let c = Comparador::novo(&self.vista, Some(i), None);
            let atual = c.custo(&peca).0;
            let melhor = lista[1..lista.len() - 1].iter().map(|&v| {
                let mut novo = anel.clone();
                novo[v].marca ^= TRACO;
                let nova = peca.com_aneis(&self.vista.mapa.desenhador, vec![novo]);
                (c.custo(&nova).0, nova)
            }).min_by(|a, b| a.0.total_cmp(&b.0));
            match melhor {
                Some((custo, nova)) if atual - custo > self.ruido.minimo => self.aceitar(i, nova, None),
                _ => return,
            }
        }
    }

    // Vértices em falta

    fn dividir_lados(&mut self, i: usize) {
        let mut rejeitados: HashSet<[i64; 4]> = HashSet::new();
        let mut tentativas = 40;
        while tentativas > 0 {
            let peca = self.peca(i).clone();
            // Numa linha com riscos ou pontos cada tentativa desenha-a toda: desiste-se mais cedo.
            let mut seguidas = if peca.tipo == Tipo::Linha && !peca.simbolo.traco_simples() { 6 } else { tentativas };
            let chave = |f: &Falha| {
                let (a, b) = (peca.aneis[f.anel][f.v], peca.aneis[f.anel][f.seguinte]);
                [a.x, a.y, b.x, b.y].map(|v| (v * 8.0).round() as i64)
            };
            let mut faltas = self.lados_com_falha(&peca);
            faltas.retain(|f| !rejeitados.contains(&chave(f)));
            faltas.sort_by(|a, b| b.erro.total_cmp(&a.erro));
            if faltas.is_empty() {
                return;
            }
            for f in &faltas {
                if tentativas == 0 || seguidas == 0 {
                    return;
                }
                tentativas -= 1;
                seguidas -= 1;
                if self.dividir_lado(i, &peca, f) {
                    break; // os índices mudaram
                }
                rejeitados.insert(chave(f));
            }
        }
    }

    fn lados_com_falha(&self, peca: &Peca) -> Vec<Falha> {
        const JANELA: usize = 9;
        let alcance = (0.27 * self.vista.mapa.mm).round().max(3.0) as i32;
        let mut saida = Vec::new();
        if peca.tipo == Tipo::Ponto {
            return saida;
        }
        for (r, anel) in peca.aneis.iter().enumerate() {
            for v in lados(anel, peca.tipo == Tipo::Area) {
                let p = pontos_do_lado(anel, v);
                if p.len() < 6 {
                    continue;
                }
                let perfil: Vec<f64> = (0..p.len()).map(|k| {
                    let u = unitario(menos(p[(k + 1).min(p.len() - 1)], p[k.saturating_sub(1)]));
                    (-alcance..=alcance).map(|d| {
                        let q = soma(p[k], vezes([-u[1], u[0]], d as f64));
                        self.erro_em(q[0].round() as i32, q[1].round() as i32) as f64
                    }).sum()
                }).collect();
                let soma_em = |k: usize| perfil[k.saturating_sub(JANELA / 2)..(k + JANELA / 2 + 1).min(perfil.len())].iter().sum::<f64>();
                let (erro, k) = (2..p.len() - 2).map(|k| (soma_em(k), k)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                if erro > self.ruido.falha {
                    let passo = if anel[v].curvo() { 3 } else { 1 };
                    saida.push(Falha { erro, anel: r, v, seguinte: (v + passo) % anel.len(), t: k as f64 / (p.len() - 1) as f64 });
                }
            }
        }
        saida
    }

    fn dividir_lado(&mut self, i: usize, peca: &Arc<Peca>, falha: &Falha) -> bool {
        let mapa = self.vista.mapa;
        let anel = &peca.aneis[falha.anel];
        let inteira = peca.tipo == Tipo::Linha && !peca.simbolo.traco_simples();
        let caixa = Caixa::de(pontos_do_lado(anel, falha.v)).alargar(1.2 * mapa.mm.max(8.0));
        let Some(janela) = mapa.janela(caixa) else { return false };
        // Os riscos e os pontos de uma linha mudam de lugar em toda ela.
        let zona = (!inteira).then_some(janela);
        if janela.pixeis() > 1_500_000 {
            return false;
        }
        let liso = self.norma.lisos.contains(&&*peca.codigo);
        let mut modos = match (anel[falha.v].curvo(), liso) {
            (true, _) => vec![Divisao::Curva],
            (false, true) => vec![Divisao::Arco, Divisao::Curva],
            (false, false) => vec![Divisao::Quina, Divisao::Arco],
        };
        if peca.simbolo.tem_meio() {
            modos.push(Divisao::Contagem);
        }
        let comparador = Comparador::novo(&self.vista, Some(i), zona);
        let inicial = comparador.custo(peca).0;
        let com = |novo: Anel| {
            let mut aneis = peca.aneis.clone();
            aneis[falha.anel] = novo;
            peca.com_aneis(&mapa.desenhador, aneis)
        };
        let mut melhor: Option<(f64, Peca)> = None;
        for modo in modos {
            let ensaios: Vec<(f64, f64)> = if modo == Divisao::Contagem {
                (1..12).map(|k| (k as f64 / 12.0, 0.0)).collect()
            } else {
                [0.05, 0.1, 0.18, 0.28, 0.42].iter().flat_map(|d| [-d * mapa.mm, d * mapa.mm]).map(|d| (falha.t, d)).collect()
            };
            let Some((custo, mut nova, meio)) = ensaios.into_iter().map(|(t, d)| {
                let (novo, meio) = com_vertice(anel, falha.v, t, d, modo);
                let nova = com(novo);
                (comparador.custo(&nova).0, nova, meio)
            }).min_by(|a, b| a.0.total_cmp(&b.0)) else { continue };
            if custo > inicial + 0.5 * inicial.abs().max(falha.erro) {
                continue; // nem perto: o erro é de outro objeto
            }
            // Acerta-se o vértice novo com os dois do lado que dividiu.
            let mais = nova.aneis[falha.anel].len() - anel.len();
            let fim = if falha.seguinte > falha.v { falha.seguinte + mais } else { falha.seguinte };
            let mexer: Vec<_> = pegas(&nova).into_iter().filter(|p| p.anel == falha.anel && [falha.v, meio, fim].contains(&p.v)).collect();
            for _ in 0..2 {
                let inicio = nova.aneis.clone();
                let grupos = mexer.chunks(14);
                if grupos.filter(|g| self.vista.ajustar_grupo(&mut nova, Some(i), g, &inicio, 0.3 * mapa.mm)).count() == 0 {
                    break;
                }
            }
            let custo = comparador.custo(&nova).0;
            let nos = |p: &Peca| embaracos(&p.aneis[falha.anel], p.tipo == Tipo::Linha, mapa.mm);
            if nos(&nova) > nos(peca) {
                continue;
            }
            if inicial - custo > self.ruido.minimo && melhor.as_ref().is_none_or(|m| custo < m.0) {
                melhor = Some((custo, nova));
            }
        }
        let Some((_, nova)) = melhor else { return false };
        self.aceitar(i, nova, zona);
        true
    }

    // O que falta desenhar

    fn o_que_falta(&mut self, mancha: Janela) -> Option<Peca> {
        let mapa = self.vista.mapa;
        let j = mapa.janela(mancha.caixa().alargar(6.0))?;
        if j.pixeis() > 400_000 {
            return None;
        }
        let l = j.largura();
        let erro = self.vista.erro(j);
        let ponto = |k: usize| (j.x0 + (k % l) as i32, j.y0 + (k / l) as i32);
        let alvo: Vec<Rgb> = (0..erro.len()).map(&ponto).map(|(x, y)| mapa.alvo(x, y)).collect();
        let mut amostra: Vec<Rgb> = (0..erro.len()).filter(|&k| erro[k] > ERRADO).map(|k| alvo[k]).collect();
        if amostra.len() < 5 {
            return None;
        }
        let cor = mediana(&mut amostra);
        // A mancha da imagem com esta cor em que cai a maior parte do erro.
        let etiquetas = componentes(l, &alvo.iter().map(|&c| distancia(c, cor) < 60.0).collect::<Vec<_>>());
        let mut contagem: HashMap<u32, usize> = HashMap::new();
        for k in (0..erro.len()).filter(|&k| erro[k] > ERRADO && etiquetas[k] > 0) {
            *contagem.entry(etiquetas[k]).or_default() += 1;
        }
        let (&forma, &n) = contagem.iter().max_by_key(|(e, n)| (**n, std::cmp::Reverse(**e)))?;
        if n < 5 {
            return None;
        }
        // Só a parte que falta, até dois píxeis para lá dela.
        let falta: Vec<bool> = (0..erro.len()).map(|k| etiquetas[k] == forma && erro[k] > ERRADO).collect();
        let parte: Vec<bool> = (0..erro.len()).map(|k| {
            let (x, y) = ((k % l) as i32, (k / l) as i32);
            etiquetas[k] == forma && (-2..=2).any(|dy| (-2..=2).any(|dx| {
                let (u, v) = (x + dx, y + dy);
                u >= 0 && v >= 0 && (u as usize) < l && (v as usize) < j.altura() && falta[v as usize * l + u as usize]
            }))
        }).collect();
        let pontos: Vec<Ponto> = (0..parte.len()).filter(|&k| parte[k]).map(ponto).map(|(x, y)| [x as f64, y as f64]).collect();
        let centro = vezes(pontos.iter().fold([0.0; 2], |a, &b| soma(a, b)), 1.0 / pontos.len() as f64);
        let mut candidatos: Vec<Peca> = Vec::new();
        let mut juntar = |codigo: &'static str, anel: Anel| {
            if let Some(s) = mapa.conjunto.por_codigo.get(codigo) {
                candidatos.push(Peca::nova(&mapa.desenhador, codigo.into(), s.clone(), tipo_do_simbolo(s), vec![anel], 0.0));
            }
        };
        let parecidos = |lista: &[&'static str]| -> Vec<&'static str> {
            let d = |c: &str| self.cor_do_codigo(c).map_or(f32::MAX, |q| distancia(cor, q));
            let menor = lista.iter().map(|c| d(c)).fold(f32::MAX, f32::min);
            lista.iter().copied().filter(|c| d(c) < 40.0 && d(c) <= menor + 2.0).collect()
        };
        for codigo in parecidos(&self.norma.pontos) {
            juntar(codigo, vec![Vertice::em(centro, 0)]);
        }
        for eixo in eixos(&pontos, centro) {
            for codigo in parecidos(&self.norma.linhas) {
                juntar(codigo, eixo.map(|p| Vertice::em(p, 0)).to_vec());
            }
        }
        if let Some(codigo) = self.codigo_da_cor(cor, &self.norma.areas, 40.0) {
            let anel: Anel = simplificar(&contorno(&parte, l), 0.7).into_iter()
                .map(|p| Vertice::novo(p[0] + j.x0 as f64, p[1] + j.y0 as f64)).collect();
            if anel.len() >= 3 {
                juntar(codigo, anel);
            }
        }
        let comparador = Comparador::novo(&self.vista, None, None);
        let mut melhor: Option<(f64, Peca)> = None;
        for c in candidatos {
            if comparador.custo(&c).0 >= 0.0 {
                continue;
            }
            let c = self.vista.ajustada(&c, None, 0.3).unwrap_or(c);
            let ganho = -comparador.custo(&c).0;
            // Entre um ponto e uma linha quase tão certa, a linha: os pontos têm significado próprio.
            let exige = melhor.as_ref().map_or(1.5 * self.ruido.minimo, |(g, p)| if p.tipo == c.tipo { *g } else { 0.9 * g });
            if ganho > exige.max(1.5 * self.ruido.minimo) {
                melhor = Some((ganho, c));
            }
        }
        melhor.map(|(_, p)| p)
    }
}

pub(crate) fn distancia(a: Rgb, b: Rgb) -> f32 {
    (0..3).map(|e| (a[e] - b[e]).abs()).fold(0.0, f32::max)
}

fn mediana(amostra: &mut [Rgb]) -> Rgb {
    [0, 1, 2].map(|e| {
        amostra.sort_unstable_by(|a, b| a[e].total_cmp(&b[e]));
        amostra[amostra.len() / 2][e]
    })
}

impl Mapa {
    /// Se a imagem mostra, ao longo da linha, pelo menos metade das falhas que o símbolo tem.
    pub(crate) fn falhas_a_vista(&self, peca: &Peca) -> bool {
        let (Some(t), Some(tinta)) = (tracejado(peca), peca.simbolo.cor_principal()) else { return false };
        let (mapa, cor) = (self, *self.cores.de(tinta as Tinta));
        let micra = mapa.mm / 1000.0;
        let anel = &peca.aneis[0];
        let p: Vec<Ponto> = lados(anel, false).into_iter().flat_map(|v| pontos_do_lado(anel, v)).collect();
        let total: f64 = p.windows(2).map(|w| norma(menos(w[1], w[0]))).sum();
        let previstas = falhas_em(total, t.traco * micra, t.falha * micra, t.meias_pontas);
        // Para cada ponto, a que distância da cor do símbolo está a imagem, na linha e ao lado dela.
        let perfil: Vec<[f32; 2]> = p.windows(2).filter(|w| w[0] != w[1]).map(|w| {
            let u = unitario(menos(w[1], w[0]));
            let em = |d: f64| {
                let q = soma(w[0], vezes([-u[1], u[0]], d));
                let (x, y) = (q[0].round() as i32, q[1].round() as i32);
                let dentro = x >= 0 && y >= 0 && (x as usize) < mapa.imagem.largura && (y as usize) < mapa.imagem.altura;
                dentro.then(|| mapa.alvo(x, y))
            };
            let longe = |c: Option<Rgb>| c.map_or(0.0, |c| distancia(c, cor));
            // Numa falha vê-se o fundo, que é mais claro; o que for mais escuro é outra coisa que passa por cima.
            let na_linha = [-0.7, 0.0, 0.7].map(em);
            if na_linha.iter().flatten().any(|&c| claridade(c) < claridade(cor)) {
                return [0.0, 0.0];
            }
            let lado = 0.3 * mapa.mm;
            [na_linha.into_iter().map(longe).fold(f32::MAX, f32::min), longe(em(-lado)).max(longe(em(lado)))]
        }).collect();
        previstas > 0.0 && interrupcoes(&perfil, 2.5 * t.falha * micra) as f64 >= (0.5 * previstas).max(1.0)
    }
}

fn claridade(c: Rgb) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

/// Quantas vezes a linha se interrompe, sem contar as interrupções mais compridas do que o limite.
/// O perfil tem, para cada ponto, a diferença entre a cor do símbolo e a da imagem, na linha e ao lado dela.
fn interrupcoes(perfil: &[[f32; 2]], limite: f64) -> usize {
    let clara = |p: &[f32; 2]| p[0] > 0.5 * p[1];
    perfil.chunk_by(|a, b| clara(a) == clara(b)).filter(|g| clara(&g[0]) && (g.len() as f64) < limite).count()
}

fn tracejado(peca: &Peca) -> Option<Tracejado> {
    match &*peca.simbolo {
        Simbolo::Linha(l) => l.tracejado,
        _ => None,
    }
}

/// Pontos ao longo de um lado, a cerca de um píxel uns dos outros.
fn pontos_do_lado(anel: &[Vertice], v: usize) -> Vec<Ponto> {
    if anel[v].curvo() {
        let p = curva_em(anel, v);
        let n = (0..3).map(|i| norma(menos(p[i + 1], p[i]))).sum::<f64>().max(2.0) as usize;
        return (0..=n).map(|i| bezier(&p, i as f64 / n as f64)).collect();
    }
    let (a, b) = (anel[v].p(), anel[(v + 1) % anel.len()].p());
    let n = norma(menos(b, a)).max(2.0) as usize;
    (0..=n).map(|i| soma(a, vezes(menos(b, a), i as f64 / n as f64))).collect()
}

/// O anel com o lado que começa em v dividido em t, e o vértice novo afastado d do lado.
/// Devolve também o índice do vértice novo.
fn com_vertice(anel: &[Vertice], v: usize, t: f64, d: f64, modo: Divisao) -> (Anel, usize) {
    let marca = anel[v].marca;
    let passo = if anel[v].curvo() { 3 } else { 1 };
    let (p0, p3) = (anel[v].p(), anel[(v + passo) % anel.len()].p());
    let entre = |a: Ponto, b: Ponto, t: f64| soma(a, vezes(menos(b, a), t));
    let [_, p1, p2, _] = if passo == 3 { curva_em(anel, v) } else { [p0, entre(p0, p3, 1.0 / 3.0), entre(p0, p3, 2.0 / 3.0), p3] };
    let corda = unitario(menos(p3, p0));
    let w = vezes([-corda[1], corda[0]], d);
    let inicio = Vertice::em(p0, marca | CURVA);
    let (a, b, c) = (entre(p0, p1, t), entre(p1, p2, t), entre(p2, p3, t));
    let (e, f) = (entre(a, b, t), entre(b, c, t));
    let curvas = |marca_do_meio: u8| vec![
        inicio, Vertice::em(soma(a, vezes(w, 0.5)), 0), Vertice::em(soma(e, w), 0),
        Vertice::em(soma(entre(e, f, t), w), CURVA | marca_do_meio), Vertice::em(soma(f, w), 0), Vertice::em(soma(c, vezes(w, 0.5)), 0),
    ];
    let (meio, novo) = match modo {
        Divisao::Quina => (vec![anel[v], Vertice::em(soma(entre(p0, p3, t), w), 0)], v + 1),
        Divisao::Arco => {
            let w = vezes(w, 4.0 / 3.0);
            (vec![inicio, Vertice::em(soma(p1, w), 0), Vertice::em(soma(p2, w), 0)], v)
        }
        Divisao::Curva => (curvas(0), v + 3),
        Divisao::Contagem if passo == 3 => (curvas(TRACO), v + 3),
        Divisao::Contagem => (vec![anel[v], Vertice::em(entre(p0, p3, t), TRACO)], v + 1),
    };
    let mut saida = anel[..v].to_vec();
    saida.extend(meio);
    saida.extend_from_slice(&anel[(v + passo).min(anel.len())..]);
    (saida, novo)
}

/// O anel com um ponto de traço novo no lado que começa em v.
pub(crate) fn com_marca(anel: &[Vertice], v: usize, t: f64) -> Anel {
    com_vertice(anel, v, t, 0.0, Divisao::Contagem).0
}

/// A parte de uma linha aberta entre dois sítios, dados pelo início do lado e pelo parâmetro nele.
pub(crate) fn troco(anel: &[Vertice], (v0, t0): (usize, f64), (v1, t1): (usize, f64)) -> Anel {
    let cortar = |anel: &[Vertice], v: usize, t: f64| match t {
        0.0 => (anel.to_vec(), v),
        _ => com_vertice(anel, v, t, 0.0, if anel[v].curvo() { Divisao::Curva } else { Divisao::Quina }),
    };
    let (mut antes, fim) = cortar(anel, v1, t1);
    antes.truncate(fim + 1);
    if fim + 1 < anel.len() || t1 > 0.0 {
        antes[fim].marca = 0;
    }
    let (parte, inicio) = cortar(&antes, v0, if v0 == v1 { t0 / t1 } else { t0 });
    parte[inicio..].to_vec()
}

/// Extremos dos eixos de uma mancha: o mais comprido e, se ela não for estreita, também o outro.
fn eixos(pontos: &[Ponto], centro: Ponto) -> Vec<[Ponto; 2]> {
    if pontos.len() < 6 {
        return Vec::new();
    }
    let n = pontos.len() as f64;
    let (mut xx, mut xy, mut yy) = (1e-6, 0.0, 1e-6);
    for p in pontos {
        let d = menos(*p, centro);
        xx += d[0] * d[0] / n;
        xy += d[0] * d[1] / n;
        yy += d[1] * d[1] / n;
    }
    let raiz = ((xx - yy).powi(2) / 4.0 + xy * xy).sqrt();
    let (maior, menor) = ((xx + yy) / 2.0 + raiz, (xx + yy) / 2.0 - raiz);
    let angulo = 0.5 * (2.0 * xy).atan2(xx - yy);
    let mut direcoes = vec![[angulo.cos(), angulo.sin()]];
    if maior < 4.0 * menor {
        direcoes.push([-angulo.sin(), angulo.cos()]);
    }
    direcoes.into_iter().map(|u| {
        let (a, b) = pontos.iter().map(|p| escalar(menos(*p, centro), u)).fold((f64::MAX, f64::MIN), |(a, b), s| (a.min(s), b.max(s)));
        [soma(centro, vezes(u, a - 0.5)), soma(centro, vezes(u, b + 0.5))]
    }).collect()
}

/// Etiqueta de cada mancha de píxeis ligados pelos lados, a partir de 1.
fn componentes(largura: usize, mascara: &[bool]) -> Vec<u32> {
    let mut etiquetas = vec![0; mascara.len()];
    let mut proxima = 0;
    for i in 0..mascara.len() {
        if !mascara[i] || etiquetas[i] != 0 {
            continue;
        }
        proxima += 1;
        etiquetas[i] = proxima;
        let mut fila = VecDeque::from([i]);
        while let Some(k) = fila.pop_front() {
            let x = k % largura;
            let perto = [(x > 0).then(|| k - 1), (x + 1 < largura).then(|| k + 1), k.checked_sub(largura), Some(k + largura)];
            for q in perto.into_iter().flatten() {
                if q < mascara.len() && mascara[q] && etiquetas[q] == 0 {
                    etiquetas[q] = proxima;
                    fila.push_back(q);
                }
            }
        }
    }
    etiquetas
}

/// Contorno exterior da maior mancha, pelos pontos médios dos lados dos píxeis.
pub fn contorno(mascara: &[bool], largura: usize) -> Vec<Ponto> {
    let altura = mascara.len() / largura;
    let dentro = |x: i32, y: i32| x >= 0 && y >= 0 && (x as usize) < largura && (y as usize) < altura && mascara[y as usize * largura + x as usize];
    // Os lados percorrem-se com o interior à direita. Direções: direita, baixo, esquerda, cima.
    const PASSO: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    let mut vistos: HashSet<(i32, i32, usize)> = HashSet::new();
    let mut melhor: Vec<Ponto> = Vec::new();
    for y in 0..altura as i32 {
        for x in 0..largura as i32 {
            if !dentro(x, y) || dentro(x, y - 1) || vistos.contains(&(x, y, 0)) {
                continue;
            }
            let (mut px, mut py, mut d) = (x, y, 0);
            let mut pontos = Vec::new();
            while vistos.insert((px, py, d)) {
                // Lado de cima do píxel (px, py) quando d = 0, da direita quando d = 1, e assim por diante.
                let (fx, fy) = PASSO[(d + 3) % 4];
                pontos.push([px as f64 + 0.5 * fx as f64, py as f64 + 0.5 * fy as f64]);
                let (dx, dy) = PASSO[d];
                if !dentro(px + dx, py + dy) {
                    d = (d + 1) % 4;
                } else if dentro(px + dx + fx, py + dy + fy) {
                    (px, py) = (px + dx + fx, py + dy + fy);
                    d = (d + 3) % 4;
                } else {
                    (px, py) = (px + dx, py + dy);
                }
            }
            if pontos.len() > melhor.len() {
                melhor = pontos;
            }
        }
    }
    melhor
}

/// Douglas-Peucker num contorno fechado.
pub fn simplificar(pontos: &[Ponto], tolerancia: f64) -> Vec<Ponto> {
    if pontos.len() < 4 {
        return pontos.to_vec();
    }
    let longe = |de: Ponto| (0..pontos.len()).max_by(|&a, &b| norma(menos(pontos[a], de)).total_cmp(&norma(menos(pontos[b], de)))).unwrap();
    let a = longe(pontos[0]);
    let b = longe(pontos[a]);
    let (a, b) = (a.min(b), a.max(b));
    let n = pontos.len();
    let mut ficam = HashSet::from([a, b]);
    let mut pilha = vec![(a, b), (b, a + n)];
    while let Some((i, k)) = pilha.pop() {
        let (p, q) = (pontos[i % n], pontos[k % n]);
        let u = unitario(menos(q, p));
        let desvio = |m: usize| {
            let d = menos(pontos[m % n], p);
            (d[0] * u[1] - d[1] * u[0]).abs()
        };
        if let Some(m) = (i + 1..k).max_by(|&a, &b| desvio(a).total_cmp(&desvio(b))).filter(|&m| desvio(m) > tolerancia) {
            ficam.insert(m % n);
            pilha.extend([(i, m), (m, k)]);
        }
    }
    let mut ficam: Vec<usize> = ficam.into_iter().collect();
    ficam.sort_unstable();
    ficam.into_iter().map(|i| pontos[i]).collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_contorno_de_um_retangulo_tem_quatro_cantos() {
        let mascara: Vec<bool> = (0..200).map(|k| (3..15).contains(&(k % 20)) && (2..8).contains(&(k / 20))).collect();
        let p = simplificar(&contorno(&mascara, 20), 0.8);
        assert!((4..=5).contains(&p.len()), "{p:?}");
    }

    #[test]
    fn so_contam_as_interrupcoes_curtas() {
        // Traços de 20 píxeis com falhas de 3, e no fim um espaço que já não é uma falha do símbolo.
        let mut perfil: Vec<[f32; 2]> = (0..92).map(|k| [if k % 23 < 20 { 30.0 } else { 180.0 }, 200.0]).collect();
        assert_eq!(interrupcoes(&perfil, 7.5), 4);
        perfil.extend([[180.0, 200.0]; 12]);
        assert_eq!(interrupcoes(&perfil, 7.5), 3);
    }

    /// Uma linha contínua atravessada por linhas pretas não é um tracejado; com falhas de verdade, é.
    #[test]
    fn uma_linha_preta_por_cima_nao_e_uma_falha() {
        use crate::{omap::Objeto, simbolos::{Conjunto, SimboloLinha}};
        let linha = |cor, largura, tracejado| Arc::new(Simbolo::Linha(SimboloLinha { cor, largura, tracejado, ..Default::default() }));
        let falhas = Tracejado { traco: 3000.0, falha: 300.0, meias_pontas: false };
        let conjunto = Arc::new(Conjunto {
            por_codigo: [("101".into(), linha(Some(1), 210.0, None)), ("103".into(), linha(Some(1), 210.0, Some(falhas))), ("p".into(), linha(Some(0), 250.0, None))].into(),
            cores: [(0, [0; 3]), (1, [199, 104, 38])].into(), nomes_das_cores: HashMap::new(),
        });
        let em = |codigo: &str, a: Ponto, b: Ponto| Objeto {
            codigo: codigo.into(), tipo: Tipo::Linha, aneis: vec![vec![Vertice::em(a, 0), Vertice::em(b, 0)]], angulo: 0.0,
        };
        let ve_falhas = |desenhados: &[Objeto]| {
            let branco = crate::mapa::Imagem { largura: 260, altura: 80, rgb: vec![[255; 3]; 260 * 80] };
            let imagem = Mapa::novo(branco, None, conjunto.clone(), desenhados, 300.0).unwrap().desenhar_simples();
            let mapa = Mapa::novo(imagem, None, conjunto.clone(), &[em("103", [10.0, 40.0], [240.0, 40.0])], 300.0).unwrap();
            mapa.falhas_a_vista(mapa.pecas[0].as_ref().unwrap())
        };
        assert!(ve_falhas(&[em("103", [10.0, 40.0], [240.0, 40.0])]));
        let mut tapada = vec![em("101", [10.0, 40.0], [240.0, 40.0])];
        assert!(!ve_falhas(&tapada));
        tapada.extend((0..6).map(|k| em("p", [40.0 + 35.0 * k as f64, 10.0], [44.0 + 35.0 * k as f64, 70.0])));
        assert!(!ve_falhas(&tapada));
    }

    #[test]
    fn um_troco_fica_sobre_a_linha() {
        let anel = vec![
            Vertice::em([0.0, 0.0], 0), Vertice::em([10.0, 0.0], CURVA), Vertice::em([20.0, 0.0], 0),
            Vertice::em([30.0, 10.0], 0), Vertice::em([30.0, 20.0], 0), Vertice::em([30.0, 40.0], 0),
        ];
        let p = curva_em(&anel, 1);
        let dentro = troco(&anel, (1, 0.25), (1, 0.75));
        assert_eq!(dentro.len(), 4);
        let meio = bezier(&curva_em(&dentro, 0), 0.5);
        assert!(norma(menos(meio, bezier(&p, 0.5))) < 1e-9);
        let varios = troco(&anel, (0, 0.5), (4, 0.5));
        assert_eq!((varios[0].p(), varios.last().unwrap().p()), ([5.0, 0.0], [30.0, 30.0]));
        assert_eq!(troco(&anel, (0, 0.0), (5, 0.0)).len(), anel.len());
    }

    #[test]
    fn dividir_uma_curva_sem_desvio_nao_a_altera() {
        let anel = [Vertice::em([0.0, 0.0], CURVA), Vertice::novo(10.0, 0.0), Vertice::novo(20.0, 10.0), Vertice::novo(20.0, 20.0)];
        let (novo, meio) = com_vertice(&anel, 0, 0.4, 0.0, Divisao::Curva);
        assert_eq!((novo.len(), meio), (7, 3));
        let p = curva_em(&anel, 0);
        assert!(norma(menos(novo[3].p(), bezier(&p, 0.4))) < 1e-9);
        assert!(norma(menos(bezier(&curva_em(&novo, 3), 0.5), bezier(&p, 0.7))) < 1e-9);
    }
}
