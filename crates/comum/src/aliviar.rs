//! Alívio: retira os vértices que a imagem não justifica.
//!
//! Dois lados seguidos passam a um só, reto ou curvo, sempre que o desenho não se afaste da imagem.
//! Os troços tapados por outros objetos, onde a linha reconhecida sai torcida, ficam direitos.

use std::collections::HashSet;
use std::sync::Arc;

use rayon::prelude::*;

use crate::conferir::Comparador;
use crate::geometria::*;
use crate::mapa::{Mapa, Peca, Vista};
use crate::omap::Tipo;
use crate::refino::Fixo;
use crate::vetor::uma_curva;

/// Subida do erro, em píxeis totalmente errados, que se aceita por cada vértice retirado.
const PRECO: f64 = 0.4;
/// O mesmo, quando o vértice faz parte de um torcido.
const PRECO_TORCIDO: f64 = 1.0;
/// Distância entre as duas quinas contrárias de um torcido, em milímetros.
const TORCIDO: f64 = 0.7;
/// Maior afastamento da linha reconhecida, em milímetros.
const AFASTAMENTO: f64 = 0.7;
/// O mesmo nas áreas com trama: onde a cor é igual à do lado, a imagem não mostra a orla.
const AFASTAMENTO_TRAMA: f64 = 0.35;
const VOLTAS: usize = 4;
/// Vértices que se tentam retirar de uma vez num torcido: um a um, o meio-termo pode ser pior.
const SEGUIDOS: usize = 6;

/// Um lado do anel: onde começa, a marca desse vértice e, se for curvo, os pontos de controlo.
#[derive(Clone, Copy)]
struct Lado {
    inicio: Ponto,
    marca: u8,
    curva: Option<[Ponto; 2]>,
}

/// Anel como lista de lados; o último de uma linha aberta só guarda a ponta.
#[derive(Clone)]
struct Traco {
    lados: Vec<Lado>,
    fechado: bool,
}

impl Traco {
    fn de(anel: &[Vertice], area: bool) -> Self {
        let lados = vertices(anel).into_iter().map(|v| {
            let curva = (anel[v].curvo() && (area || v + 3 < anel.len())).then(|| {
                let c = curva_em(anel, v);
                [c[1], c[2]]
            });
            Lado { inicio: anel[v].p(), marca: anel[v].marca & !CURVA, curva }
        }).collect();
        Traco { lados, fechado: area }
    }

    fn anel(&self) -> Anel {
        let mut saida = Vec::new();
        for l in &self.lados {
            saida.push(Vertice::em(l.inicio, l.marca | if l.curva.is_some() { CURVA } else { 0 }));
            saida.extend(l.curva.iter().flatten().map(|&p| Vertice::em(p, 0)));
        }
        saida
    }

    fn n(&self) -> usize {
        self.lados.len()
    }

    fn pontos(&self, i: usize) -> [Ponto; 4] {
        let (a, b) = (self.lados[i].inicio, self.lados[(i + 1) % self.n()].inicio);
        let [c, d] = self.lados[i].curva.unwrap_or([soma(a, vezes(menos(b, a), 1.0 / 3.0)), soma(a, vezes(menos(b, a), 2.0 / 3.0))]);
        [a, c, d, b]
    }

    /// Direções à saída e à chegada de um lado.
    fn direcoes(&self, i: usize) -> [Ponto; 2] {
        let p = self.pontos(i);
        let de = |a: usize, b: usize, c: usize| {
            let v = menos(p[b], p[a]);
            unitario(if norma(v) > 0.05 { v } else { menos(p[c], p[a]) })
        };
        [de(0, 1, 3), vezes(de(3, 2, 0), -1.0)]
    }

    fn quina(&self, i: usize) -> f64 {
        let n = self.n();
        if !self.fechado && (i == 0 || i + 1 >= n) {
            return 0.0;
        }
        angulo(self.direcoes((i + n - 1) % n)[1], self.direcoes(i)[0])
    }

    /// Verdadeiro se a linha volta para trás, ou vira para um lado e logo a seguir para o outro.
    fn torcido(&self, i: usize, perto: f64) -> bool {
        if self.quina(i).abs() > 140.0 {
            return true;
        }
        let n = self.n();
        let q = |k: usize| {
            let (a, b, c) = (self.lados[(k + n - 1) % n].inicio, self.lados[k].inicio, self.lados[(k + 1) % n].inicio);
            angulo(menos(b, a), menos(c, b))
        };
        let livre = |k: usize| self.fechado || k > 0 && k + 1 < n;
        livre(i) && [(i + 1) % n, (i + n - 1) % n].into_iter().any(|j| {
            let (a, b) = (q(i), if livre(j) { q(j) } else { 0.0 });
            a * b < 0.0 && a.abs().min(b.abs()) > 15.0 && norma(menos(self.lados[i].inicio, self.lados[j].inicio)) < perto
        })
    }

    /// Junta num só os lados que se encontram em k vértices seguidos, a partir de i.
    fn sem(&self, i: usize, k: usize, curva: Option<[Ponto; 2]>) -> Traco {
        let mut t = self.clone();
        let antes = (i + self.n() - 1) % self.n();
        t.lados[antes].curva = curva;
        t.lados.drain(i..i + k);
        t
    }
}

/// Ângulo de u para v, em graus.
fn angulo(u: Ponto, v: Ponto) -> f64 {
    (u[0] * v[1] - u[1] * v[0]).atan2(escalar(u, v)).to_degrees()
}

fn ao_segmento(p: Ponto, a: Ponto, b: Ponto) -> f64 {
    let v = menos(b, a);
    let t = (escalar(menos(p, a), v) / escalar(v, v).max(1e-12)).clamp(0.0, 1.0);
    norma(menos(p, soma(a, vezes(v, t))))
}

/// Pontos ao longo de um lado, com o primeiro e sem o último.
fn seguir(c: &[Ponto; 4]) -> Vec<Ponto> {
    let comprido = norma(menos(c[1], c[0])) + norma(menos(c[2], c[1])) + norma(menos(c[3], c[2]));
    let n = (comprido.ceil() as usize).clamp(4, 60);
    (0..n).map(|k| bezier(c, k as f64 / n as f64)).collect()
}

impl Mapa {
    /// Retira vértices a mais. Os símbolos de `lisos` nunca ganham quinas. Devolve os objetos em que mexeu.
    pub fn aliviar(&mut self, lisos: &[&str], fixo: &Fixo) -> HashSet<usize> {
        let quais: HashSet<usize> = (0..self.pecas.len())
            .filter(|&i| self.pecas[i].as_ref().is_some_and(|p| p.tipo != Tipo::Ponto && !fixo(p)))
            .collect();
        let mut mexidos = HashSet::new();
        for lotes in self.zonas(&quais, 0) {
            let resultados: Vec<_> = lotes.par_iter().map(|lote| {
                let mut vista = self.vista();
                for &i in lote {
                    let Some(p) = vista.peca(i).cloned() else { continue };
                    if let Some(nova) = self.mais_leve(&vista, i, &p, lisos.contains(&&*p.codigo)) {
                        vista.mudadas.insert(i, Some(Arc::new(nova)));
                    }
                }
                vista.mudadas
            }).collect();
            for (i, peca) in resultados.into_iter().flatten() {
                mexidos.insert(i);
                self.trocar(i, peca.map(|p| (*p).clone()));
            }
        }
        mexidos
    }

    fn mais_leve(&self, vista: &Vista, qual: usize, peca: &Peca, liso: bool) -> Option<Peca> {
        let area = peca.tipo == Tipo::Area;
        let mut atual = peca.clone();
        let mut mudou = false;
        for a in 0..peca.aneis.len() {
            let original = achatar(&peca.aneis[a]);
            let mut t = Traco::de(&peca.aneis[a], area);
            for _ in 0..VOLTAS {
                let antes = t.n();
                if area {
                    // Muda o começo do anel, para também poder juntar os lados à volta dele.
                    t.lados.rotate_left(antes / 3);
                }
                // Primeiro os torcidos; depois os restantes, pela ordem da linha.
                for so_torcidos in [true, false] {
                    let mut i = if area { 0 } else { 1 };
                    while i < t.n() - if area { 0 } else { 1 } && t.n() > if area { 3 } else { 2 } {
                        let torcido = t.torcido(i, TORCIDO * self.mm);
                        // O começo de um traço só se perde num torcido, e se o desenho não o acusar.
                        if so_torcidos && !torcido || !torcido && t.lados[i].marca & TRACO != 0 {
                            i += 1;
                            continue;
                        }
                        let preco = if torcido { PRECO_TORCIDO } else { PRECO };
                        let muitos = if torcido { SEGUIDOS } else { 1 };
                        let resto = if area { t.n() - 3 } else { t.n() - 2 };
                        let livres = t.lados[i..t.n() - !area as usize].iter().take_while(|l| torcido || l.marca & TRACO == 0).count();
                        let junto = (1..=muitos.min(resto).min(livres))
                            .find_map(|k| self.juntar_lados(vista, qual, &atual, a, &t, i, k, liso, preco * k as f64, &original));
                        match junto {
                            Some((novo, p)) => {
                                (t, atual, mudou) = (novo, p, true);
                            }
                            None => i += 1,
                        }
                    }
                }
                if t.n() == antes {
                    break;
                }
            }
        }
        mudou.then_some(atual)
    }

    #[allow(clippy::too_many_arguments)]
    fn juntar_lados(&self, vista: &Vista, qual: usize, atual: &Peca, a: usize, t: &Traco, i: usize, k: usize, liso: bool, preco: f64, original: &[Ponto]) -> Option<(Traco, Peca)> {
        let n = t.n();
        let antes = (i + n - 1) % n;
        let ultimo = i + k - 1;
        let (de, ate) = (t.pontos(antes), t.pontos(ultimo));
        let mut velhos = seguir(&de);
        velhos.extend((i..=ultimo).flat_map(|j| seguir(&t.pontos(j))));
        velhos.push(ate[3]);
        let corda = norma(menos(ate[3], de[0]));
        if corda < 0.5 {
            return None;
        }
        // Reta, curva com as direções que já tinha e curva que continua os lados vizinhos.
        let mut opcoes: Vec<Option<[Ponto; 2]>> = vec![None];
        let mut curva = |u: Ponto, v: Ponto| {
            let (c, _) = uma_curva(&velhos, u, v);
            let maos = [menos(c[1], c[0]), menos(c[3], c[2])];
            if escalar(maos[0], u) > 0.0 && escalar(maos[1], v) > 0.0 && maos.iter().all(|&m| norma(m) < 1.2 * corda) {
                opcoes.push(Some([c[1], c[2]]));
            }
        };
        let (u, v) = (t.direcoes(antes)[0], t.direcoes(ultimo)[1]);
        curva(u, v);
        let livre = |k: usize| t.fechado || k > 0 && k + 1 < n;
        let seguinte = (ultimo + 1) % n;
        let u2 = if livre(antes) { t.direcoes((antes + n - 1) % n)[1] } else { u };
        let v2 = if livre(seguinte) { t.direcoes(seguinte)[0] } else { v };
        if angulo(u, u2).abs().max(angulo(v, v2).abs()) > 3.0 {
            curva(u2, v2);
        }
        let limites = Caixa::de(velhos.iter().copied());
        let folga = 1.5 + if atual.tipo == Tipo::Area { 1.0 } else { 0.35 * self.mm };
        let limites = opcoes.iter().flatten().flatten().fold(limites, |c, &p| c.com(p)).alargar(folga);
        let comparador = Comparador::novo(vista, Some(qual), Some(self.janela(limites)?));
        let base = comparador.custo(atual).0;
        let quinas = |t: &Traco, k: [usize; 2]| k.map(|k| t.quina(k).abs()).into_iter().fold(0.0, f64::max);
        let mut melhor: Option<(f64, Traco, Peca)> = None;
        for c in opcoes {
            let novo = t.sem(i, k, c);
            if liso {
                let em = |j: usize| if j > i { j - k } else { j };
                if quinas(&novo, [em(antes), em(seguinte)]) > quinas(t, [antes, seguinte]).max(6.0) {
                    continue;
                }
            }
            let troco = seguir(&novo.pontos(if antes > i { antes - k } else { antes }));
            let limite = self.mm * if atual.simbolo.tem_padroes() { AFASTAMENTO_TRAMA } else { AFASTAMENTO };
            let longe = |p: Ponto| (0..original.len()).all(|k| ao_segmento(p, original[k], original[(k + 1) % original.len()]) > limite);
            let perto = |p: Ponto| troco.windows(2).any(|s| ao_segmento(p, s[0], s[1]) <= limite) || norma(menos(p, ate[3])) <= limite;
            if troco.iter().any(|&p| longe(p)) || !velhos.iter().all(|&p| perto(p)) {
                continue;
            }
            let mut aneis = atual.aneis.clone();
            aneis[a] = novo.anel();
            let peca = atual.com_aneis(&self.desenhador, aneis);
            let sobe = comparador.custo(&peca).0 - base;
            if sobe <= preco && melhor.as_ref().is_none_or(|m| sobe < m.0) {
                let reta = c.is_none();
                melhor = Some((sobe, novo, peca));
                if reta {
                    break; // a mais simples chega
                }
            }
        }
        melhor.map(|(_, t, p)| (t, p))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn anel(p: &[[f64; 2]]) -> Anel {
        p.iter().map(|&p| Vertice::em(p, 0)).collect()
    }

    #[test]
    fn reconhece_um_torcido() {
        let t = Traco::de(&anel(&[[0.0, 0.0], [20.0, 0.0], [22.0, 3.0], [24.0, 0.0], [44.0, 0.0]]), false);
        assert!(t.torcido(1, 8.0) && t.torcido(2, 8.0));
        let t = Traco::de(&anel(&[[0.0, 0.0], [20.0, 0.0], [40.0, 10.0], [40.0, 30.0]]), false);
        assert!((0..4).all(|i| !t.torcido(i, 8.0)));
    }

    #[test]
    fn juntar_dois_lados_tira_um_vertice() {
        let t = Traco::de(&anel(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]), true);
        // Tirar o primeiro vértice junta o último lado ao primeiro.
        let s = t.sem(0, 1, None);
        assert_eq!(s.anel(), anel(&[[10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]));
        assert_eq!(t.sem(2, 1, Some([[12.0, 3.0], [3.0, 12.0]])).anel().len(), 5);
    }
}
