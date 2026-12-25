//! Procura exata, na grelha em que o programa de origem desenhou.
//!
//! Quando a imagem foi feita com o dobro da resolução e com os vértices em pontos inteiros, o mapa certo reproduz-se
//! sem erro nenhum. Já não basta descer pelas derivadas: experimentam-se os nós vizinhos de cada vértice, tiram-se os
//! vértices que não fazem falta e juntam-se os que a imagem pede. Uma troca que ao princípio piora o desenho só se
//! avalia depois de os vértices à volta se acomodarem a ela.

use std::collections::HashSet;

use crate::desenho::{Forma, Janela};
use crate::endireitar::{abrir, fechar, No};
use crate::geometria::*;
use crate::mapa::{Mapa, Peca, Vista};
use crate::omap::Tipo;
use crate::refino::{Desenho, Esparso, Fixo, Zona};
use crate::vetor::cruzamento;

/// Quartos de píxel errados que valem um vértice: o que se aceita para o tirar e o que se pede para o juntar.
const TIRAR: f64 = 3.0;
const JUNTAR: f64 = 7.0;
/// Descida do erro, em quartos de píxel, que justifica mudar um vértice de nó.
const MUDAR: f64 = 0.35;
/// Vértices que se tiram de uma só vez.
const MAIOR_TROCO: usize = 9;
/// Afastamento, em píxeis, entre o que se tira e o lado direito que fica.
const PERTO: f64 = 1.8;
const VOLTA: [Ponto; 12] = [
    [1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0], [1.0, 1.0], [-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0],
    [2.0, 0.0], [-2.0, 0.0], [0.0, 2.0], [0.0, -2.0],
];

impl Mapa {
    /// Uma passagem por todos os objetos. Devolve quantos vértices saíram a mais do que entraram, e os objetos mudados.
    pub fn procurar_nos(&mut self, fixo: &Fixo) -> (usize, HashSet<usize>) {
        self.um_a_um(fixo, |vista, i| vista.na_grelha(i).map(|p| {
            let antes = vista.peca(i).map_or(0, |p| p.aneis.iter().map(Vec::len).sum::<usize>());
            let depois = p.aneis.iter().map(Vec::len).sum::<usize>();
            (p, antes.saturating_sub(depois))
        }))
    }
}

/// Um anel de um objeto, com a zona à volta do troço em que se está a mexer.
struct Banca<'a> {
    peca: &'a Peca,
    mapa: &'a Mapa,
    k: usize,
    /// A parte dos nós que se desenha: numa linha comprida, só os que ficam perto do troço.
    parte: Option<(usize, usize)>,
    /// Nós que há a seguir à parte.
    depois: usize,
    zona: Zona<'a>,
}

impl<'a> Banca<'a> {
    fn nova(vista: &'a Vista<'a>, i: usize, peca: &'a Peca, k: usize, nos: &[No], troco: (usize, usize)) -> Option<Self> {
        let mapa = vista.mapa;
        let linha = peca.tipo == Tipo::Linha;
        let (de, ate) = (troco.0.saturating_sub(1), (troco.1 + 1).min(nos.len() - 1));
        let folga = 2.0 + mapa.mm * if linha { 0.7 } else { 0.15 };
        let volta = volta_de(peca, nos);
        let todos = linha && (!peca.simbolo.traco_simples() || volta && (troco.0 == 0 || troco.1 + 1 >= nos.len()));
        let caixa = if todos || !linha && (troco.0 == 0 || troco.1 + 1 >= nos.len()) && nos.len() < 12 {
            caixa_dos(nos)
        } else if !linha && (troco.0 == 0 || troco.1 + 1 >= nos.len()) {
            let n = nos.len();
            caixa_dos(&nos[de..=ate]).unir(caixa_dos(&[nos[0], nos[1]])).unir(caixa_dos(&[nos[n - 2], nos[n - 1]]))
        } else {
            caixa_dos(&nos[de..=ate])
        };
        let janela: Janela = mapa.janela(caixa.alargar(folga)).filter(|j| j.pixeis() < 1_500_000)?;
        let mut paradas: Vec<Forma> = Vec::new();
        let mut parte = None;
        if linha && !todos && nos.len() > 8 {
            let (a, b) = (troco.0.saturating_sub(3), (troco.1 + 3).min(nos.len() - 1));
            for resto in [&nos[..=a], &nos[b..]] {
                if resto.len() > 1 {
                    let caixa = janela.caixa();
                    let p = peca.com_aneis(&mapa.desenhador, vec![sem_curva_no_fim(resto)]);
                    paradas.extend(p.formas.into_iter().filter(|f| f.caixa.toca(&caixa)));
                }
            }
            parte = Some((a, b));
        }
        let depois = parte.map_or(0, |(_, b)| nos.len() - 1 - b);
        let mut banca = Banca { peca, mapa, k, parte, depois, zona: Zona::nova(vista, Some(i), paradas, janela, &vazia(peca)) };
        let (_, desenho, mudanca) = banca.provar(nos);
        banca.zona.trocar(desenho, &mudanca);
        Some(banca)
    }

    fn montar(&self, nos: &[No]) -> Peca {
        if let Some((a, _)) = self.parte {
            return self.peca.com_aneis(&self.mapa.desenhador, vec![sem_curva_no_fim(&nos[a..nos.len() - self.depois])]);
        }
        let mut aneis = self.peca.aneis.clone();
        aneis[self.k] = fechar(nos);
        self.peca.com_aneis(&self.mapa.desenhador, aneis)
    }

    fn provar(&mut self, nos: &[No]) -> (f64, Desenho, Esparso) {
        let peca = self.montar(nos);
        let janela = self.zona.janela;
        let desenho = self.zona.pintar(&peca, janela);
        let mudanca = self.zona.mudanca(&self.zona.atual, &desenho, 1.0);
        (self.zona.ganho(&mudanca), desenho, mudanca)
    }

    /// Passa os nós livres para os vizinhos enquanto o erro descer. Devolve quanto desceu.
    fn acomodar(&mut self, nos: &mut Vec<No>, livres: (usize, usize), minimo: f64) -> f64 {
        let g = self.mapa.desenhador.grao;
        let volta = volta_de(self.peca, nos);
        let mut total = 0.0;
        for _ in 0..12 {
            let mut desceu = 0.0;
            // Cada vértice, e cada lado entre dois vértices livres, a deslizar e a rodar.
            for v in livres.0..=livres.1 {
                for outro in [None, Some(1.0), Some(-1.0)] {
                    let w = v + 1;
                    if outro.is_some() && w > livres.1 {
                        continue;
                    }
                    let mut melhor: Option<(f64, Vec<No>, Desenho, Esparso)> = None;
                    for d in VOLTA {
                        let mut novos = nos.clone();
                        deslocar(&mut novos, v, vezes(d, g), volta, self.peca.tipo == Tipo::Area);
                        if let Some(sinal) = outro {
                            deslocar(&mut novos, w, vezes(d, g * sinal), volta, self.peca.tipo == Tipo::Area);
                        }
                        let (ganho, desenho, mudanca) = self.provar(&novos);
                        if ganho > melhor.as_ref().map_or(minimo, |m| m.0) {
                            melhor = Some((ganho, novos, desenho, mudanca));
                        }
                    }
                    if let Some((ganho, novos, desenho, mudanca)) = melhor {
                        *nos = novos;
                        self.zona.trocar(desenho, &mudanca);
                        desceu += ganho;
                    }
                }
            }
            total += desceu;
            if desceu <= minimo {
                break;
            }
        }
        total
    }
}

/// Uma linha que acaba onde começa: o primeiro e o último nó são o mesmo vértice.
fn volta_de(peca: &Peca, nos: &[No]) -> bool {
    peca.tipo == Tipo::Linha && nos.len() > 2 && norma(menos(nos[0].p, nos[nos.len() - 1].p)) < 1e-6
}

fn vazia(peca: &Peca) -> Peca {
    Peca { formas: Vec::new(), caixa: Caixa::VAZIA, ..peca.clone() }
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
    fn na_grelha(&self, i: usize) -> Option<Peca> {
        let mapa = self.mapa;
        let original = self.peca(i)?;
        if original.formas.is_empty() || mapa.janela(original.caixa).is_none() {
            return None;
        }
        let quarto = self.quarto(i, original)?;
        let mut peca = (**original).clone();
        let area = peca.tipo == Tipo::Area;
        for k in 0..peca.aneis.len() {
            let mut nos = abrir(&peca.aneis[k]);
            for v in 0..nos.len() {
                let d = menos(mapa.desenhador.no(nos[v].p), nos[v].p);
                deslocar(&mut nos, v, d, false, area);
            }
            peca.aneis[k] = fechar(&nos);
            self.percorrer_nos(i, &peca, k, &mut nos, quarto);
            peca.aneis[k] = fechar(&nos);
        }
        peca.preparar(&mapa.desenhador);
        Some(peca)
    }

    /// O erro que dá um quarto de píxel com a tinta errada, para a cor deste objeto e o que está à volta dele.
    fn quarto(&self, i: usize, peca: &Peca) -> Option<f64> {
        let mapa = self.mapa;
        let j = mapa.janela(peca.caixa.alargar(2.0))?;
        let fundo = |f: &Forma| {
            let c = f.caixa.centro();
            let caixa = Caixa::de([c]).alargar(1.5);
            let t = self.desenhar(mapa.janela(caixa)?, Some(i));
            let cores = mapa.colorir(&t);
            Some((0..3).map(|e| cores.iter().map(|c| c[e]).sum::<f32>() / cores.len() as f32).collect::<Vec<_>>())
        };
        let mut soma = Vec::new();
        for f in peca.formas.iter().step_by(peca.formas.len() / 12 + 1) {
            let Some(b) = fundo(f) else { continue };
            let c = mapa.cores.de(f.cor);
            soma.push((0..3).map(|e| ((c[e] - b[e]) as f64).powi(2)).sum::<f64>());
        }
        let _ = j;
        soma.sort_by(f64::total_cmp);
        let meio = soma.get(soma.len() / 2).copied().unwrap_or(0.0);
        Some((meio / (mapa.fino as f64).powi(4)).max(600.0))
    }

    fn percorrer_nos(&self, i: usize, peca: &Peca, k: usize, nos: &mut Vec<No>, quarto: f64) {
        let area = peca.tipo == Tipo::Area;
        let minimo = if area { 3 } else { 2 };
        self.mover_todos(i, peca, k, nos, quarto);
        // Tirar vértices.
        let mut a = 0;
        while a + 1 < nos.len() {
            if self.sem_vertices(i, peca, k, nos, a, minimo, quarto) {
                a = a.saturating_sub(1);
            } else {
                a += 1;
            }
        }
        self.mover_todos(i, peca, k, nos, quarto);
        // Juntar vértices.
        let mut a = 0;
        while a + usize::from(!area) < nos.len() && nos.len() < 4000 {
            a += if self.mais_um(i, peca, k, nos, a, quarto) { 2 } else { 1 };
        }
    }

    fn mover_todos(&self, i: usize, peca: &Peca, k: usize, nos: &mut Vec<No>, quarto: f64) {
        let mut a = 0;
        while a < nos.len() {
            let b = (a + 2).min(nos.len() - 1);
            if let Some(mut banca) = Banca::nova(self, i, peca, k, nos, (a, b)) {
                if banca.zona.quadrado() > 2.0 * quarto {
                    banca.acomodar(nos, (a, b), MUDAR * quarto);
                }
            }
            a += 2;
        }
    }

    /// Tenta passar do nó `a` a um dos seguintes com um lado direito, ou desfazer um canto cortado.
    #[allow(clippy::too_many_arguments)]
    fn sem_vertices(&self, i: usize, peca: &Peca, k: usize, nos: &mut Vec<No>, a: usize, minimo: usize, quarto: f64) -> bool {
        let n = nos.len();
        let mut provas: Vec<(usize, Vec<No>, usize)> = Vec::new(); // último nó mexido no fim, nós, vértices a menos
        for b in ((a + 1)..=(a + MAIOR_TROCO).min(n - 1)).rev() {
            let curvas = nos[a..b].iter().filter(|n| n.curva.is_some()).count();
            let menos_ = b - a - 1 + curvas;
            if menos_ == 0 || n - (b - a - 1) < minimo || nos[a + 1..b].iter().any(|n| n.marca & TRACO != 0) {
                continue;
            }
            let pontos = achatar(&sem_curva_no_fim(&nos[a..=b]));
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
            && nos[a].marca & TRACO == 0 && nos[a + 1].marca & TRACO == 0 && n > minimo {
            let reta = |p: usize, q: usize| (nos[p].p, unitario(menos(nos[q].p, nos[p].p)));
            if let Some(x) = cruzamento(reta(a - 1, a), reta(a + 1, a + 2)) {
                if norma(menos(x, nos[a].p)).max(norma(menos(x, nos[a + 1].p))) < 4.0 {
                    let mut novos = nos.clone();
                    novos[a].p = self.mapa.desenhador.no(x);
                    novos.remove(a + 1);
                    provas.push((a, novos, 1));
                }
            }
        }
        for (ate, mut novos, menos_) in provas {
            let fim = n - novos.len() + ate;
            let Some(mut banca) = Banca::nova(self, i, peca, k, nos, (a, fim)) else { continue };
            let (ganho, desenho, mudanca) = banca.provar(&novos);
            let aceita = TIRAR * quarto * menos_ as f64;
            // O que piora demasiado não se compõe com pequenas deslocações.
            let comprido = norma(menos(novos[ate].p, novos[a.min(ate)].p)).max(4.0);
            if -ganho > aceita + quarto * 4.0 * comprido {
                continue;
            }
            banca.zona.trocar(desenho, &mudanca);
            let ganho = ganho + banca.acomodar(&mut novos, (a, ate), MUDAR * quarto);
            if ganho > -aceita {
                *nos = novos;
                return true;
            }
        }
        false
    }

    /// Tenta dividir o lado que começa no nó `a`.
    fn mais_um(&self, i: usize, peca: &Peca, k: usize, nos: &mut Vec<No>, a: usize, quarto: f64) -> bool {
        let n = nos.len();
        let b = (a + 1) % n;
        if nos[a].curva.is_some() {
            return false;
        }
        let (p, q) = (nos[a].p, nos[b].p);
        let comprido = norma(menos(q, p));
        if comprido < 3.0 {
            return false;
        }
        let Some(banca) = Banca::nova(self, i, peca, k, nos, (a, b.max(a))) else { return false };
        if banca.zona.quadrado() < 1.5 * JUNTAR * quarto {
            return false;
        }
        drop(banca);
        let perto = (2.0 / comprido).min(0.4);
        let mut melhor: Option<(f64, Vec<No>)> = None;
        for t in [0.5, perto, 1.0 - perto, 0.25, 0.75] {
            let mut novos = nos.clone();
            novos.insert(a + 1, No { p: self.mapa.desenhador.no(soma(p, vezes(menos(q, p), t))), marca: 0, curva: None });
            let ate = (a + 2).min(novos.len() - 1);
            let Some(mut banca) = Banca::nova(self, i, peca, k, nos, (a, (a + 1).min(n - 1))) else { continue };
            let (ganho, desenho, mudanca) = banca.provar(&novos);
            banca.zona.trocar(desenho, &mudanca);
            let ganho = ganho + banca.acomodar(&mut novos, (a, ate), MUDAR * quarto);
            if ganho > melhor.as_ref().map_or(JUNTAR * quarto, |m| m.0) {
                melhor = Some((ganho, novos));
            }
        }
        match melhor {
            Some((_, novos)) => {
                *nos = novos;
                true
            }
            None => false,
        }
    }
}
