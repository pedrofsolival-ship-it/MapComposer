//! Procura exata, na grelha em que o programa de origem desenhou.
//!
//! Quando a imagem foi feita com o dobro da resolução e com os vértices em pontos inteiros, o mapa certo reproduz-se
//! sem erro nenhum. Já não basta descer pelas derivadas: experimentam-se os nós vizinhos de cada vértice, tiram-se os
//! vértices que não fazem falta e juntam-se os que a imagem pede. Uma troca que ao princípio piora o desenho só se
//! avalia depois de os vértices à volta se acomodarem a ela.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use crate::desenho::{Janela, Tela, Tinta};
use crate::endireitar::{a_passo, abrir, direcoes, fechar, No};
use crate::geometria::*;
use crate::mapa::{Mapa, Peca, Vista};
use crate::mascara::{Mascara, Tabela, PARTES};
use crate::omap::Tipo;
use crate::refino::{Fixo, Zona};
use crate::vetor::{cruzamento, uma_curva};

/// Quartos de píxel errados que valem um vértice: o que se aceita para o tirar e o que se pede para o juntar.
const TIRAR: f64 = 3.0;
const JUNTAR: f64 = 7.0;
/// Descida do erro, em quartos de píxel, que justifica mudar um vértice de nó.
const MUDAR: f64 = 0.35;
/// Vértices que se tiram de uma só vez.
const MAIOR_TROCO: usize = 9;
/// Afastamento, em píxeis, entre o que se tira e o lado direito que fica.
const PERTO: f64 = 1.8;
/// Graus que uma linha vira num vértice para ele ser uma quina.
const QUINA: f64 = 40.0;
const VOLTA: [Ponto; 12] = [
    [1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0], [1.0, 1.0], [-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0],
    [2.0, 0.0], [-2.0, 0.0], [0.0, 2.0], [0.0, -2.0],
];

impl Mapa {
    /// Uma passagem por todos os objetos. Devolve quantos vértices saíram a mais do que entraram, e os objetos mudados.
    ///
    /// Só faz sentido quando a imagem foi desenhada em meios píxeis (`por_nos_nos`); nas outras, não muda nada.
    /// Com `rapida`, só se mexem e tiram vértices: chega para preparar o mapa para outro passo.
    pub fn procurar_nos(&mut self, rapida: bool, fixo: &Fixo) -> (usize, HashSet<usize>) {
        if !self.desenhador.inteiro || self.fino != PARTES {
            return Default::default();
        }
        self.um_a_um(true, fixo, |vista, i| vista.na_grelha(i, rapida).map(|p| {
            let antes = vista.peca(i).map_or(0, |p| p.aneis.iter().map(Vec::len).sum::<usize>());
            let depois = p.aneis.iter().map(Vec::len).sum::<usize>();
            (p, antes.saturating_sub(depois))
        }))
    }
}

/// O mapa sem um dos objetos, desenhado em azulejos à medida que faz falta.
struct Fundo<'a> {
    vista: &'a Vista<'a>,
    fora: Option<usize>,
    azulejos: RefCell<HashMap<(i32, i32), Tela>>,
}

const AZULEJO: i32 = 48;

impl<'a> Fundo<'a> {
    fn novo(vista: &'a Vista<'a>, fora: Option<usize>) -> Self {
        Fundo { vista, fora, azulejos: RefCell::new(HashMap::new()) }
    }

    fn tela(&self, j: Janela) -> Tela {
        let mapa = self.vista.mapa;
        let mut saida = Tela::vazia(j, PARTES);
        let mut azulejos = self.azulejos.borrow_mut();
        for y in j.y0 / AZULEJO..=(j.y1 - 1) / AZULEJO {
            for x in j.x0 / AZULEJO..=(j.x1 - 1) / AZULEJO {
                let inteiro = Janela {
                    x0: x * AZULEJO, y0: y * AZULEJO,
                    x1: ((x + 1) * AZULEJO).min(mapa.imagem.largura as i32), y1: ((y + 1) * AZULEJO).min(mapa.imagem.altura as i32),
                };
                let Some(c) = inteiro.comum(&j) else { continue };
                let t = azulejos.entry((x, y)).or_insert_with(|| self.vista.desenhar(inteiro, self.fora));
                let n = c.largura() * PARTES;
                let (de, para) = (t.largura(), saida.largura());
                for l in 0..c.altura() * PARTES {
                    let i = ((c.y0 - inteiro.y0) as usize * PARTES + l) * de + (c.x0 - inteiro.x0) as usize * PARTES;
                    let k = ((c.y0 - j.y0) as usize * PARTES + l) * para + (c.x0 - j.x0) as usize * PARTES;
                    saida.v[k..k + n].copy_from_slice(&t.v[i..i + n]);
                }
            }
        }
        saida
    }
}

/// Um anel de um objeto, com a zona à volta do troço em que se está a mexer.
struct Banca<'a> {
    peca: &'a Peca,
    mapa: &'a Mapa,
    k: usize,
    /// Primeiro nó que se desenha e nós que há depois do último: numa linha comprida, só os que ficam perto do troço.
    parte: Option<(usize, usize)>,
    /// Numa área: se o primeiro vértice se mexe, o primeiro lado que muda e quantos nós parados há no fim.
    lados: (bool, usize, usize),
    pintura: Pintura<'a>,
    atual: f64,
}

enum Pintura<'a> {
    /// O objeto tem uma só tinta: o que dele não muda, o que está desenhado, onde se experimenta e o erro de cada píxel.
    Uma { parada: Mascara, atual: Mascara, ensaio: Mascara, tabela: Tabela<'a> },
    /// Tem várias: a cobertura de cada uma, agora e no ensaio.
    Varias { tintas: Vec<Tinta>, atual: Vec<Mascara>, ensaio: Vec<Mascara>, tabela: Tabela<'a> },
}

/// A tinta do objeto, se for uma só.
fn tinta_de(peca: &Peca) -> Option<Tinta> {
    let cor = peca.formas.first()?.cor;
    peca.formas.iter().all(|f| f.cor == cor).then_some(cor)
}

impl<'a> Banca<'a> {
    /// `troco`: primeiro e último nós que se vão mexer.
    fn nova(fundo: &Fundo<'a>, peca: &'a Peca, k: usize, nos: &[No], troco: (usize, usize)) -> Option<Self> {
        let mapa = fundo.vista.mapa;
        let n = nos.len();
        let linha = peca.tipo == Tipo::Linha;
        let folga = 2.0 + mapa.mm * if linha { peca.simbolo.meia_largura() / 1000.0 + 0.12 } else { 0.1 };
        let (de, ate) = (troco.0.saturating_sub(1), (troco.1 + 1).min(n - 1));
        let depois = n - 1 - troco.1.min(n - 1);
        let nas_pontas = troco.0 == 0 || troco.1 + 1 >= n;
        let mut caixa = if peca.tipo == Tipo::Ponto { peca.caixa } else { caixa_dos(&nos[de..=ate]) };
        if nas_pontas && (!linha || volta_de(peca, nos)) {
            caixa = caixa.unir(caixa_dos(&nos[n - 1..])).unir(caixa_dos(&nos[..1]));
            if linha {
                caixa = caixa.unir(caixa_dos(&nos[n - 2..])).unir(caixa_dos(&nos[..2]));
            }
        }
        let janela = mapa.janela(caixa.alargar(folga)).filter(|j| j.pixeis() < 600_000)?;
        let mut em_volta = fundo.tela(janela);
        let mut parte = None;
        if linha && peca.simbolo.traco_simples() && !(volta_de(peca, nos) && nas_pontas) && n > 6 {
            // Os troços parados e o que muda têm um lado em comum, para as uniões ficarem desenhadas.
            let (a, b) = (troco.0.saturating_sub(3), (troco.1 + 3).min(n - 1));
            for resto in [(a > 0).then(|| &nos[..=a + 1]), (b < n - 1).then(|| &nos[b - 1..])].into_iter().flatten() {
                peca.com_aneis(&mapa.desenhador, vec![sem_curva_no_fim(resto)]).formas.iter().for_each(|f| em_volta.pintar(f));
            }
            parte = Some((a, n - 1 - b));
        }
        let lados = (troco.0 == 0, troco.0.saturating_sub(1), depois);
        let pintura = match tinta_de(peca) {
            Some(tinta) => {
                let mut parada = Mascara::nova(janela);
                if !linha {
                    let limites = janela.caixa();
                    // Um lado à esquerda da janela conta, porque troca dentro por fora em tudo o que tem à direita.
                    let toca = |c: Caixa| c.0[1] <= limites.0[3] && c.0[3] >= limites.0[1] && c.0[0] <= limites.0[2];
                    for (_, anel) in peca.aneis.iter().enumerate().filter(|(i, _)| *i != k) {
                        let nos = abrir(anel);
                        (0..nos.len()).for_each(|s| pintar_lado(&mut parada, &nos, s, &toca));
                    }
                    let mudam = lados_que_mudam(lados, n);
                    (0..n).filter(|s| !mudam(*s)).for_each(|s| pintar_lado(&mut parada, nos, s, &toca));
                }
                Pintura::Uma { ensaio: parada.clone(), atual: parada.clone(), parada, tabela: Tabela::nova(mapa, em_volta, tinta) }
            }
            None => {
                let mut tintas: Vec<Tinta> = peca.formas.iter().map(|f| f.cor).collect();
                tintas.sort_unstable();
                tintas.dedup();
                let vazias = vec![Mascara::nova(janela); tintas.len()];
                Pintura::Varias { atual: vazias.clone(), ensaio: vazias, tabela: Tabela::nova(mapa, em_volta, tintas[0]), tintas }
            }
        };
        let mut banca = Banca { peca, mapa, k, parte, lados, pintura, atual: 0.0 };
        banca.ensaiar(nos);
        banca.atual = match &mut banca.pintura {
            Pintura::Uma { ensaio, tabela, .. } => tabela.erro(ensaio),
            Pintura::Varias { tintas, ensaio, tabela, .. } => tabela.erro_de_varias(tintas, ensaio),
        };
        banca.trocar();
        Some(banca)
    }

    fn montar(&self, nos: &[No]) -> Peca {
        if let Some((a, depois)) = self.parte {
            return self.peca.com_aneis(&self.mapa.desenhador, vec![sem_curva_no_fim(&nos[a..nos.len() - depois])]);
        }
        let mut aneis = self.peca.aneis.clone();
        aneis[self.k] = fechar(nos);
        self.peca.com_aneis(&self.mapa.desenhador, aneis)
    }

    /// Desenha o objeto com os nós dados.
    fn ensaiar(&mut self, nos: &[No]) {
        let area = self.peca.tipo == Tipo::Area;
        if let (true, Pintura::Uma { parada, ensaio, .. }) = (area, &mut self.pintura) {
            ensaio.copiar(parada);
            let mudam = lados_que_mudam(self.lados, nos.len());
            (0..nos.len()).filter(|s| mudam(*s)).for_each(|s| pintar_lado(ensaio, nos, s, &|_| true));
            return;
        }
        let formas = self.montar(nos).formas;
        match &mut self.pintura {
            Pintura::Uma { ensaio, .. } => {
                ensaio.limpar();
                formas.iter().for_each(|f| ensaio.pintar(f));
            }
            Pintura::Varias { tintas, ensaio, .. } => {
                ensaio.iter_mut().for_each(Mascara::limpar);
                for f in &formas {
                    if let Ok(t) = tintas.binary_search(&f.cor) {
                        ensaio[t].pintar(f);
                    }
                }
            }
        }
    }

    /// O que se ensaiou passa a ser o que está desenhado.
    fn trocar(&mut self) {
        match &mut self.pintura {
            Pintura::Uma { atual, ensaio, .. } => std::mem::swap(atual, ensaio),
            Pintura::Varias { atual, ensaio, .. } => std::mem::swap(atual, ensaio),
        }
    }

    /// Passa a ter os nós dados, com o erro que `erro` devolveu para eles.
    fn ficar(&mut self, nos: &[No], erro: f64) {
        self.ensaiar(nos);
        self.trocar();
        self.atual = erro;
    }

    /// O erro na janela com os nós dados.
    fn erro(&mut self, nos: &[No]) -> f64 {
        self.ensaiar(nos);
        self.atual + match &mut self.pintura {
            Pintura::Uma { atual, ensaio, tabela, .. } => tabela.diferenca(atual, ensaio),
            Pintura::Varias { tintas, atual, ensaio, tabela } => tabela.diferenca_de_varias(tintas, atual, ensaio),
        }
    }

    /// Passa os nós livres para os vizinhos enquanto o erro descer. Devolve quanto desceu.
    fn acomodar(&mut self, nos: &mut [No], livres: (usize, usize), minimo: f64) -> f64 {
        let g = self.mapa.desenhador.grao;
        let volta = volta_de(self.peca, nos);
        let area = self.peca.tipo == Tipo::Area;
        let inicio = self.atual;
        for _ in 0..12 {
            let antes = self.atual;
            // Cada vértice, e cada lado entre dois vértices livres, a deslizar e a rodar.
            for v in livres.0..=livres.1 {
                for outro in [None, Some(1.0), Some(-1.0)] {
                    if outro.is_some() && v + 1 > livres.1 {
                        continue;
                    }
                    let por = |nos: &mut [No], d: Ponto| {
                        deslocar(nos, v, d, volta, area);
                        if let Some(sinal) = outro {
                            deslocar(nos, v + 1, vezes(d, sinal), volta, area);
                        }
                    };
                    self.melhor_passo(nos, &VOLTA, vezes([1.0, 1.0], g), minimo, por);
                }
            }
            for v in livres.0..=livres.1 {
                if nos[v].curva.is_some() {
                    for quais in [[1.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, -1.0]] {
                        let por = |nos: &mut [No], d: Ponto| {
                            if let Some(c) = &mut nos[v].curva {
                                for e in 0..2 {
                                    c[e] = soma(c[e], vezes(d, quais[e]));
                                }
                            }
                        };
                        self.melhor_passo(nos, &VOLTA_DAS_PEGAS, [g, g], minimo, por);
                    }
                    self.esticar_pegas(nos, v, minimo);
                }
            }
            if antes - self.atual <= minimo {
                break;
            }
        }
        inicio - self.atual
    }

    /// Afasta ou aproxima do vértice as pegas da curva que começa em `v`. Numa curva comprida isso quase não muda o
    /// desenho, e por isso os passos pequenos para os lados não chegam lá.
    fn esticar_pegas(&mut self, nos: &mut [No], v: usize, minimo: f64) {
        let g = self.mapa.desenhador.grao;
        let fim = nos[(v + 1) % nos.len()].p;
        let Some(c) = nos[v].curva else { return };
        let rumos = [menos(c[0], nos[v].p), menos(c[1], fim)].map(|d| if norma(d) < 2.0 * g { [0.0; 2] } else { unitario(d) });
        for quais in [[1.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, -1.0]] {
            // O passo vai no primeiro número; cada pega segue o seu rumo e fica num nó da grelha.
            let por = |nos: &mut [No], d: Ponto| {
                if let Some(c) = &mut nos[v].curva {
                    for e in 0..2 {
                        c[e] = soma(c[e], vezes(rumos[e], d[0] * quais[e]).map(|x| (x / g).round() * g));
                    }
                }
            };
            self.melhor_passo(nos, &ESTICOES, [g, g], minimo, por);
        }
    }

    /// Dá o passo que mais desce o erro, se algum o descer mais do que o mínimo.
    fn melhor_passo(&mut self, nos: &mut [No], passos: &[Ponto], g: Ponto, minimo: f64, por: impl Fn(&mut [No], Ponto)) {
        let mut melhor: Option<(f64, Ponto)> = None;
        for d in passos {
            let d = [d[0] * g[0], d[1] * g[1]];
            por(nos, d);
            let erro = self.erro(nos);
            por(nos, vezes(d, -1.0));
            if erro < melhor.map_or(self.atual - minimo, |m| m.0) {
                melhor = Some((erro, d));
            }
        }
        if let Some((erro, d)) = melhor {
            por(nos, d);
            self.ficar(nos, erro);
        }
    }
}

const VOLTA_DAS_PEGAS: [Ponto; 16] = [
    [1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0], [1.0, 1.0], [-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0],
    [2.0, 0.0], [-2.0, 0.0], [0.0, 2.0], [0.0, -2.0], [4.0, 0.0], [-4.0, 0.0], [0.0, 4.0], [0.0, -4.0],
];

/// Erro, em quartos de píxel à volta de uma curva, abaixo do qual não vale a pena procurar outra.
const SACUDIR: f64 = 6.0;
/// Deslocações das duas pegas, em nós da grelha: ao longo da pega e para o lado.
const ABANOES: [[Ponto; 2]; 8] = [
    [[8.0, 2.0], [8.0, -2.0]], [[-8.0, 2.0], [-8.0, -2.0]], [[0.0, 3.0], [0.0, 3.0]], [[0.0, -3.0], [0.0, -3.0]],
    [[12.0, 0.0], [-12.0, 0.0]], [[-12.0, 0.0], [12.0, 0.0]], [[4.0, -4.0], [4.0, 4.0]], [[-4.0, -4.0], [-4.0, 4.0]],
];
const ESTICOES: [Ponto; 8] = [[3.0, 0.0], [-3.0, 0.0], [6.0, 0.0], [-6.0, 0.0], [12.0, 0.0], [-12.0, 0.0], [24.0, 0.0], [-24.0, 0.0]];

/// Numa área com `n` nós, quais são os lados que mudam quando se mexe no troço. O lado `s` começa no nó `s`.
fn lados_que_mudam((primeiro, de, depois): (bool, usize, usize), n: usize) -> impl Fn(usize) -> bool {
    let ate = if depois > 0 { n - depois } else { n };
    move |s| s >= de && s < ate || primeiro && s == n - 1
}

fn pintar_lado(m: &mut Mascara, nos: &[No], s: usize, toca: &impl Fn(Caixa) -> bool) {
    let (a, b) = (&nos[s], &nos[(s + 1) % nos.len()]);
    match a.curva {
        None => {
            if toca(Caixa::de([a.p, b.p])) {
                m.lado(a.p, b.p);
            }
        }
        Some([c, d]) => {
            if toca(Caixa::de([a.p, c, d, b.p])) {
                let pontos = achatar(&[Vertice::em(a.p, CURVA), Vertice::em(c, 0), Vertice::em(d, 0), Vertice::em(b.p, 0)]);
                pontos.windows(2).for_each(|w| m.lado(w[0], w[1]));
            }
        }
    }
}

/// Uma linha que acaba onde começa: o primeiro e o último nó são o mesmo vértice.
fn volta_de(peca: &Peca, nos: &[No]) -> bool {
    peca.tipo == Tipo::Linha && nos.len() > 2 && norma(menos(nos[0].p, nos[nos.len() - 1].p)) < 1e-6
}

fn sem_curva_no_fim(nos: &[No]) -> Anel {
    let mut n = nos.to_vec();
    if let Some(u) = n.last_mut() {
        u.curva = None;
    }
    fechar(&n)
}

fn caixa_dos(nos: &[No]) -> Caixa {
    Caixa::de(nos.iter().flat_map(|n| std::iter::once(n.p).chain(n.curva.into_iter().flatten())))
}

/// Desloca um vértice, com as pegas das curvas que lhe tocam.
fn deslocar(nos: &mut [No], v: usize, d: Ponto, volta: bool, area: bool) {
    let n = nos.len();
    let mut um = |v: usize| {
        nos[v].p = soma(nos[v].p, d);
        if let Some(c) = &mut nos[v].curva {
            c[0] = soma(c[0], d);
        }
        let antes = if v > 0 { Some(v - 1) } else if area { Some(n - 1) } else { None };
        if let Some(c) = antes.and_then(|a| nos[a].curva.as_mut()) {
            c[1] = soma(c[1], d);
        }
    };
    um(v);
    if volta && (v == 0 || v == n - 1) {
        um(n - 1 - v);
    }
}

impl Vista<'_> {
    /// O objeto com os vértices nos nós que explicam a imagem, sem os que não fazem falta.
    fn na_grelha(&self, i: usize, rapida: bool) -> Option<Peca> {
        self.na_grelha_de(self.peca(i)?, Some(i), rapida)
    }

    /// O mesmo, com um objeto que ainda pode não estar no mapa. `fora`: índice do objeto que ele substitui.
    pub(crate) fn na_grelha_de(&self, original: &Peca, fora: Option<usize>, rapida: bool) -> Option<Peca> {
        let mapa = self.mapa;
        if original.formas.is_empty() || mapa.janela(original.caixa).is_none() {
            return None;
        }
        let quarto = self.quarto(fora, original)?;
        let fundo = Fundo::novo(self, fora);
        let mut peca = original.clone();
        let area = peca.tipo == Tipo::Area;
        for k in 0..peca.aneis.len() {
            let mut nos = abrir(&peca.aneis[k]);
            for no in &mut nos {
                no.p = mapa.desenhador.no(no.p);
                no.curva = no.curva.map(|c| c.map(|p| mapa.desenhador.no(p)));
            }
            peca.aneis[k] = fechar(&nos);
            Percurso { fundo: &fundo, peca: &peca, k, quarto, minimo: if area { 3 } else { 2 }, rapida }.fazer(&mut nos);
            peca.aneis[k] = fechar(&nos);
        }
        peca.preparar(&mapa.desenhador);
        // Numa linha com riscos ou falhas, uma ponta que anda muda-os a todos: só fica se o conjunto não piorar.
        if !area && !original.simbolo.traco_simples() {
            let tirados = (original.aneis.iter().map(Vec::len).sum::<usize>() as f64 - peca.aneis.iter().map(Vec::len).sum::<usize>() as f64).max(0.0);
            let caixa = original.caixa.unir(peca.caixa).alargar(1.0);
            let janela = mapa.janela(caixa)?;
            let mut zona = Zona::nova(self, fora, Vec::new(), janela, original);
            let novo = zona.pintar(&peca, janela);
            let mudanca = zona.mudanca(&zona.atual, &novo, 1.0);
            if zona.ganho(&mudanca) < -TIRAR * quarto * tirados {
                return None;
            }
        }
        Some(peca)
    }

    /// O erro que dá um quarto de píxel com a tinta errada, para a cor deste objeto e o que está à volta dele.
    fn quarto(&self, fora: Option<usize>, peca: &Peca) -> Option<f64> {
        let mapa = self.mapa;
        let fundo = |caixa: Caixa| {
            let t = self.desenhar(mapa.janela(Caixa::de([caixa.centro()]).alargar(1.5))?, fora);
            let cores = mapa.colorir(&t);
            Some([0, 1, 2].map(|e| cores.iter().map(|c| c[e]).sum::<f32>() / cores.len() as f32))
        };
        let mut soma: Vec<f64> = peca.formas.iter().step_by(peca.formas.len() / 12 + 1).filter_map(|f| {
            let (b, c) = (fundo(f.caixa)?, mapa.cores.de(f.cor));
            Some((0..3).map(|e| ((c[e] - b[e]) as f64).powi(2)).sum::<f64>())
        }).collect();
        soma.sort_by(f64::total_cmp);
        let meio = soma.get(soma.len() / 2).copied().unwrap_or(0.0);
        Some((meio / (mapa.fino as f64).powi(4)).max(600.0))
    }
}

/// A procura ao longo de um anel de um objeto.
struct Percurso<'a> {
    fundo: &'a Fundo<'a>,
    peca: &'a Peca,
    k: usize,
    /// O erro que dá um quarto de píxel com a tinta errada.
    quarto: f64,
    /// Nós que o anel tem de ter.
    minimo: usize,
    /// Sem juntar vértices nem baralhar curvas.
    rapida: bool,
}

impl Percurso<'_> {
    fn banca(&self, nos: &[No], troco: (usize, usize)) -> Option<Banca<'_>> {
        Banca::nova(self.fundo, self.peca, self.k, nos, troco)
    }

    fn fazer(&self, nos: &mut Vec<No>) {
        self.mover_todos(nos);
        if self.peca.tipo == Tipo::Ponto {
            return;
        }
        let mut a = 0;
        while a + 1 < nos.len() {
            if self.sem_vertices(nos, a) {
                a = a.saturating_sub(1);
            } else {
                a += 1;
            }
        }
        if self.rapida {
            return;
        }
        self.mover_todos(nos);
        let mut a = 0;
        while a + usize::from(self.peca.tipo != Tipo::Area) < nos.len() && nos.len() < 4000 {
            a += if self.mais_um(nos, a) { 2 } else { 1 };
        }
        (0..nos.len()).for_each(|a| self.sacudir(nos, a));
    }

    /// As pegas da curva que passa por onde passam estes nós, se nenhum deles for uma quina.
    fn numa_curva(&self, nos: &[No], pontos: &[Ponto]) -> Option<[Ponto; 2]> {
        let quina = nos.windows(3).any(|w| viragem(direcoes(&w[0], &w[1])[1], direcoes(&w[1], &w[2])[0]).abs() > QUINA);
        if quina {
            return None;
        }
        let n = nos.len();
        let (c, _) = uma_curva(&a_passo(pontos), direcoes(&nos[0], &nos[1])[0], direcoes(&nos[n - 2], &nos[n - 1])[1]);
        let nova = achatar(&[Vertice::em(c[0], CURVA), Vertice::em(c[1], 0), Vertice::em(c[2], 0), Vertice::em(c[3], 0)]);
        let longe = |p: &Ponto| nova.windows(2).all(|w| ao_segmento(*p, w[0], w[1]) > PERTO);
        let no = |p| self.fundo.vista.mapa.desenhador.no(p);
        (!pontos.iter().any(longe)).then(|| [no(c[1]), no(c[2])])
    }

    fn mover_todos(&self, nos: &mut [No]) {
        let mut a = 0;
        while a < nos.len() {
            let b = (a + 2).min(nos.len() - 1);
            if let Some(mut banca) = self.banca(nos, (a, b)) {
                if banca.atual > 2.0 * self.quarto {
                    banca.acomodar(nos, (a, b), MUDAR * self.quarto);
                }
            }
            a += 2;
        }
    }

    /// Tenta passar do nó `a` a um dos seguintes com um lado direito, ou desfazer um canto cortado.
    fn sem_vertices(&self, nos: &mut Vec<No>, a: usize) -> bool {
        let n = nos.len();
        let mut provas: Vec<(usize, Vec<No>, usize)> = Vec::new(); // último nó mexido no fim, nós, vértices a menos
        for b in ((a + 1)..=(a + MAIOR_TROCO).min(n - 1)).rev() {
            let curvas = nos[a..b].iter().filter(|n| n.curva.is_some()).count();
            let menos_ = b - a - 1 + curvas;
            if menos_ == 0 || n - (b - a - 1) < self.minimo || nos[a + 1..b].iter().any(|n| n.marca & TRACO != 0) {
                continue;
            }
            let pontos = achatar(&sem_curva_no_fim(&nos[a..=b]));
            // Várias curvas ou lados curtos seguidos, sem quinas, costumam ser uma só curva no mapa de origem.
            if menos_ > 1 && b > a + 1 {
                if let Some(curva) = self.numa_curva(&nos[a..=b], &pontos) {
                    let mut novos = nos.clone();
                    novos[a].curva = Some(curva);
                    novos.drain(a + 1..b);
                    provas.push((a + 1, novos, menos_ - 1));
                }
            }
            if pontos.iter().any(|p| ao_segmento(*p, nos[a].p, nos[b].p) > PERTO) {
                continue;
            }
            let mut novos = nos.clone();
            novos[a].curva = None;
            novos.drain(a + 1..b);
            provas.push((a + 1, novos, menos_));
        }
        // Um canto cortado por um lado curto.
        if a > 0 && a + 2 < n && nos[a - 1].curva.is_none() && nos[a].curva.is_none() && nos[a + 1].curva.is_none()
            && nos[a].marca & TRACO == 0 && nos[a + 1].marca & TRACO == 0 && n > self.minimo {
            let reta = |p: usize, q: usize| (nos[p].p, unitario(menos(nos[q].p, nos[p].p)));
            if let Some(x) = cruzamento(reta(a - 1, a), reta(a + 1, a + 2)) {
                if norma(menos(x, nos[a].p)).max(norma(menos(x, nos[a + 1].p))) < 4.0 {
                    let mut novos = nos.clone();
                    novos[a].p = self.fundo.vista.mapa.desenhador.no(x);
                    novos.remove(a + 1);
                    provas.push((a, novos, 1));
                }
            }
        }
        for (ate, mut novos, menos_) in provas {
            let fim = n - novos.len() + ate;
            let Some(mut banca) = self.banca(nos, (a, fim)) else { continue };
            let antes = banca.atual;
            let erro = banca.erro(&novos);
            let aceita = TIRAR * self.quarto * menos_ as f64;
            // O que piora demasiado não se compõe com pequenas deslocações.
            let comprido = norma(menos(novos[ate].p, novos[a.min(ate)].p)).max(4.0);
            if erro - antes > aceita + self.quarto * 4.0 * comprido {
                continue;
            }
            banca.ficar(&novos, erro);
            banca.acomodar(&mut novos, (a, ate), MUDAR * self.quarto);
            if banca.atual - antes < aceita {
                *nos = novos;
                return true;
            }
        }
        false
    }

    /// Piora de propósito a curva que começa no nó `a`, em várias direções, e volta a descer a partir de cada uma: é
    /// assim que se sai de um ponto em que nenhum passo pequeno melhora. Fica a melhor, se for melhor.
    fn sacudir(&self, nos: &mut Vec<No>, a: usize) {
        let g = self.fundo.vista.mapa.desenhador.grao;
        let n = nos.len();
        let Some(curva) = nos[a].curva else { return };
        let fim = nos[(a + 1) % n].p;
        if norma(menos(fim, nos[a].p)) < 6.0 {
            return;
        }
        let troco = (a, (a + 1).min(n - 1));
        let Some(mut banca) = self.banca(nos, troco) else { return };
        let inicio = nos.clone();
        let mut melhor = banca.atual;
        let rumos = [unitario(menos(curva[0], nos[a].p)), unitario(menos(curva[1], fim))];
        for abanao in ABANOES {
            if melhor < SACUDIR * self.quarto {
                return;
            }
            let mut novos = inicio.clone();
            let nova = [0, 1].map(|e| {
                let [ao_longo, ao_lado] = abanao[e];
                let u = rumos[e];
                let d = soma(vezes(u, ao_longo * g), vezes([-u[1], u[0]], ao_lado * g));
                self.fundo.vista.mapa.desenhador.no(soma(curva[e], d))
            });
            novos[a].curva = Some(nova);
            let erro = banca.erro(&novos);
            banca.ficar(&novos, erro);
            banca.acomodar(&mut novos, troco, MUDAR * self.quarto);
            if banca.atual < melhor - MUDAR * self.quarto {
                melhor = banca.atual;
                *nos = novos;
            }
        }
    }

    /// Tenta dividir o lado que começa no nó `a`.
    fn mais_um(&self, nos: &mut Vec<No>, a: usize) -> bool {
        let n = nos.len();
        let (p, q) = (nos[a].p, nos[(a + 1) % n].p);
        let comprido = norma(menos(q, p));
        if comprido < 3.0 || nos[a].curva.is_some() && comprido < 8.0 {
            return false;
        }
        let troco = (a, (a + 1).min(n - 1));
        let Some(mut banca) = self.banca(nos, troco) else { return false };
        let antes = banca.atual;
        if antes < 1.5 * JUNTAR * self.quarto {
            return false;
        }
        let perto = (2.0 / comprido).min(0.4);
        let mut melhor: Option<(f64, Vec<No>)> = None;
        let no = |p: Ponto| self.fundo.vista.mapa.desenhador.no(p);
        let mut provas: Vec<Vec<No>> = Vec::new();
        if let Some([c, d]) = nos[a].curva {
            for t in [0.5, 0.3, 0.7] {
                let m = |a: Ponto, b: Ponto| soma(a, vezes(menos(b, a), t));
                let (e, f, g) = (m(p, c), m(c, d), m(d, q));
                let (h, i) = (m(e, f), m(f, g));
                let mut novos = nos.clone();
                novos[a].curva = Some([no(e), no(h)]);
                novos.insert(a + 1, No { p: no(m(h, i)), marca: 0, curva: Some([no(i), no(g)]) });
                provas.push(novos);
            }
        } else {
            for t in [0.5, perto, 1.0 - perto, 0.25, 0.75] {
                let mut novos = nos.clone();
                novos.insert(a + 1, No { p: no(soma(p, vezes(menos(q, p), t))), marca: 0, curva: None });
                provas.push(novos);
            }
            // Um lado comprido pode ser uma curva muito aberta.
            if comprido > 12.0 {
                let u = vezes(unitario(menos(q, p)), comprido / 3.0);
                let lado = vezes([-u[1], u[0]], 3.0 * self.fundo.vista.mapa.desenhador.grao / comprido);
                for sinal in [1.0, -1.0] {
                    let mut novos = nos.clone();
                    novos[a].curva = Some([no(soma(soma(p, u), vezes(lado, sinal))), no(soma(menos(q, u), vezes(lado, sinal)))]);
                    provas.push(novos);
                }
            }
        }
        for mut novos in provas {
            let ate = (a + 1 + novos.len() - n).min(novos.len() - 1);
            let erro = banca.erro(&novos);
            banca.ficar(&novos, erro);
            banca.acomodar(&mut novos, (a, ate), MUDAR * self.quarto);
            if banca.atual < melhor.as_ref().map_or(antes - JUNTAR * self.quarto, |m| m.0) {
                melhor = Some((banca.atual, novos));
            }
        }
        match melhor {
            Some((_, novos)) => {
                let entrou = novos.len() > n;
                *nos = novos;
                entrou
            }
            None => false,
        }
    }
}
