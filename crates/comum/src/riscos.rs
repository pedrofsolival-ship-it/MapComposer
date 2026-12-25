//! Riscos e pontos ao longo de uma linha: de onde a onde vai cada símbolo e onde recomeça a contagem.
//!
//! Entre dois limites (uma ponta do objeto ou um ponto de traço), o lugar dos riscos só depende da posição deles. Mede-se
//! uma vez quanto o desenho ganha ou perde com um risco em cada sítio da linha, e com isso acha-se a melhor divisão de
//! todas, em vez de mexer num limite de cada vez.

use std::sync::Arc;

use crate::conferir::{com_marca, Comparador};
use crate::desenho::{comprimento_do_lado, lugares_entre, Caminho};
use crate::geometria::*;
use crate::mapa::{Peca, Vista};
use crate::omap::Tipo;
use crate::simbolos::{Meio, Simbolo, SimboloLinha};

/// Quanto custa cada objeto e cada ponto de traço, em descidas do erro que justificam uma alteração. Quem desenha põe os
/// pontos de traço nos vértices.
pub(crate) const OBJETO: f64 = 3.0;
pub(crate) const MARCA: f64 = 0.7;
const FORA_DE_VERTICE: f64 = 0.8;
/// O mesmo para um troço de vedação tão curto que não tem riscos: se forem precisos muitos, é um muro liso.
const SEM_RISCOS: f64 = 0.7;
/// Até que distância, em mm, o centro de um traço solto é o de um risco.
const NO_LUGAR: f64 = 0.3;
/// Até que diferença, em relação à do muro liso, a largura de uma vedação é a mesma: cada uma mede-se à parte na imagem.
const MESMA_LARGURA: f64 = 0.1;
/// Sítios que se experimentam numa linha: a partir daí ficam a mais de um píxel uns dos outros.
const SITIOS: f64 = 2500.0;
/// Acertos de cada limite, em píxeis, depois de escolhida a divisão.
const ACERTOS: [f64; 6] = [0.8, -0.8, 0.4, -0.4, 0.2, -0.2];

/// Um modo de desenhar um troço: o símbolo e, se ele tiver riscos, o custo de um risco em cada sítio.
struct Modo<'a> {
    codigo: &'a str,
    simbolo: &'a Arc<Simbolo>,
    ao_contrario: bool,
    riscos: Option<Riscos>,
}

struct Riscos {
    custo: Vec<f64>,
    /// Sítios por píxel e píxeis entre riscos.
    escala: f64,
    passo: f64,
    /// Da ponta do objeto ao primeiro risco; de um ponto de traço, é sempre meio passo.
    fim: f64,
    /// O que custa um troço sem riscos.
    vazio: f64,
}

impl Riscos {
    fn em(&self, s: f64) -> f64 {
        let x = (s * self.escala).clamp(0.0, (self.custo.len() - 1) as f64);
        let i = (x as usize).min(self.custo.len() - 2);
        let t = x - i as f64;
        self.custo[i] * (1.0 - t) + self.custo[i + 1] * t
    }

    fn entre(&self, [a, b]: [f64; 2], limites: [Limite; 2]) -> f64 {
        let mut riscos = lugares_entre(b - a, limites.map(|l| if l == Limite::Ponta { self.fim } else { self.passo / 2.0 }), self.passo).peekable();
        if riscos.peek().is_none() { self.vazio } else { riscos.map(|d| self.em(a + d)).sum() }
    }
}

/// Onde acaba um troço: num ponto de traço ou na ponta do objeto.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Limite {
    Marca,
    Ponta,
}

const LIMITES: [Limite; 2] = [Limite::Marca, Limite::Ponta];

/// Sítio onde uma linha se pode dividir: distância ao início, lado e posição no lado (0 num vértice).
#[derive(Clone, Copy, Debug)]
struct Sitio {
    s: f64,
    v: usize,
    t: f64,
}

/// O símbolo repetido de uma linha que, sem ele, é como a lisa.
pub(crate) fn meio_sobre<'a>(simbolo: &'a Simbolo, liso: &SimboloLinha) -> Option<(&'a SimboloLinha, &'a Meio)> {
    let Simbolo::Linha(l) = simbolo else { return None };
    let meio = l.meio.as_ref()?;
    let igual = l.cor == liso.cor && (l.largura - liso.largura).abs() <= MESMA_LARGURA * liso.largura && l.bordas.is_empty() && l.tracejado.is_none();
    (igual && meio.fim > 0.0).then_some((l, meio))
}

impl Vista<'_> {
    /// Desenha uma linha com os símbolos de uma família, no menor número de objetos. O primeiro é a linha lisa; sem código,
    /// não se pode usar. As linhas que ela substitui já não podem estar no mapa, nem os traços soltos encostados a ela:
    /// cada um que um risco desenhe é um objeto a menos. Devolve também o custo: o erro que muda e o que valem objetos e marcas.
    pub(crate) fn distribuir_riscos(&mut self, anel: &Anel, familia: &[(&str, Arc<Simbolo>)], soltos: &[Ponto], minimo: f64) -> Option<(f64, Vec<Peca>)> {
        let desenhador = self.mapa.desenhador;
        let anel: Anel = anel.iter().map(|v| Vertice { marca: v.marca & !TRACO, ..*v }).collect();
        let pontos = achatar(&anel);
        let caminho = Caminho::novo(&pontos);
        let total = caminho.total();
        let (codigo, simbolo) = familia.first()?;
        let Simbolo::Linha(liso) = &**simbolo else { return None };
        if total < 2.0 {
            return None;
        }
        let nova = |codigo: &str, simbolo: &Arc<Simbolo>, a: Anel| Peca::nova(&desenhador, codigo.into(), simbolo.clone(), Tipo::Linha, vec![a], 0.0);
        let lisa = nova(codigo, simbolo, anel.clone());
        let base = Comparador::novo(self, None, None).custo(&lisa).0;

        // Quanto custa um risco em cada sítio, sobre a linha lisa.
        let n = total.min(SITIOS).ceil() as usize;
        let escala = n as f64 / total;
        let mut modos: Vec<Modo> = Vec::new();
        if !codigo.is_empty() {
            modos.push(Modo { codigo, simbolo, ao_contrario: false, riscos: None });
        }
        self.novas.push(Arc::new(lisa));
        let comparador = Comparador::novo(self, None, None);
        for (codigo, simbolo) in &familia[1..] {
            let Some((linha, meio)) = meio_sobre(simbolo, liso) else { continue };
            for ao_contrario in [false, true].into_iter().take(if linha.lado() == 0.0 { 1 } else { 2 }) {
                let sentido = if ao_contrario { -1.0 } else { 1.0 };
                let custo: Vec<f64> = (0..=n).map(|i| {
                    let (p, u) = caminho.em(i as f64 / escala);
                    let formas = desenhador.meio_em(meio, p, vezes(u, sentido));
                    let no_lugar = soltos.iter().filter(|&&c| formas.iter().any(|f| norma(menos(f.caixa.centro(), c)) < NO_LUGAR * self.mapa.mm)).count();
                    comparador.custo_das_formas(&formas).0 - OBJETO * minimo * no_lugar as f64
                }).collect();
                if custo.iter().any(|&c| c < -0.5 * minimo) {
                    modos.push(Modo { codigo, simbolo, ao_contrario, riscos: Some(Riscos { custo, escala, passo: meio.passo * desenhador.k, fim: meio.fim * desenhador.k, vazio: SEM_RISCOS * minimo }) });
                }
            }
        }
        drop(comparador);
        self.novas.pop();
        if modos.is_empty() {
            return None;
        }

        let sitios = sitios(&anel, n, escala);
        let (custo, limites) = melhor_divisao(&sitios, &modos, minimo);
        let partes = partes(&anel, &limites).into_iter().map(|(a, m)| {
            let modo = &modos[m];
            nova(modo.codigo, modo.simbolo, if modo.ao_contrario { invertida(&a) } else { a })
        }).collect();
        Some((base + custo, partes))
    }
}

/// Os sítios de uma linha, igualmente espaçados; os mais próximos de um vértice passam para ele.
fn sitios(anel: &Anel, n: usize, escala: f64) -> Vec<Sitio> {
    let mut saida: Vec<Sitio> = Vec::with_capacity(n + 1);
    let mut antes = 0.0;
    for v in lados(anel, false) {
        let lado = comprimento_do_lado(anel, v);
        let primeiro = ((antes * escala).round() as usize).min(n - 1);
        if primeiro > 0 || v == 0 {
            saida.truncate(primeiro);
            saida.push(Sitio { s: antes, v, t: 0.0 });
        }
        let ultimo = (((antes + lado) * escala).round() as usize).min(n);
        saida.extend((primeiro + 1..ultimo).map(|i| Sitio { s: i as f64 / escala, v, t: ((i as f64 / escala - antes) / lado).clamp(1e-3, 0.999) }));
        antes += lado;
    }
    saida.truncate(n);
    saida.push(Sitio { s: antes, v: anel.len() - 1, t: 0.0 });
    saida
}

/// O menor custo até um sítio, e o troço que aí acaba: onde começa, com que limite e, se for uma ponta, o modo anterior.
#[derive(Clone, Copy)]
struct Chegada {
    custo: f64,
    inicio: usize,
    limite: Limite,
    antes: usize,
}

const IMPOSSIVEL: Chegada = Chegada { custo: f64::INFINITY, inicio: 0, limite: Limite::Ponta, antes: 0 };

fn menor(a: Chegada, b: Chegada) -> Chegada {
    if b.custo < a.custo { b } else { a }
}

/// Onde começa cada troço e com que modo se desenha; no fim, o último sítio da linha.
fn melhor_divisao(sitios: &[Sitio], modos: &[Modo], minimo: f64) -> (f64, Vec<(Sitio, usize)>) {
    let ultimo = sitios.len() - 1;
    // Por sítio e modo, conforme o troço que aí acaba (ou começa) o faz num ponto de traço ou numa ponta.
    let mut ate: Vec<Vec<[Chegada; 2]>> = vec![vec![[IMPOSSIVEL; 2]; modos.len()]];
    let mut comeca: Vec<Vec<[Chegada; 2]>> = vec![vec![[IMPOSSIVEL, Chegada { custo: OBJETO * minimo, ..IMPOSSIVEL }]; modos.len()]];
    for b in 1..=ultimo {
        let aqui: Vec<[Chegada; 2]> = modos.iter().enumerate().map(|(m, modo)| {
            let mut melhor = [IMPOSSIVEL; 2];
            // Se as pontas contarem como pontos de traço, os riscos são os mesmos.
            let igual = modo.riscos.as_ref().is_none_or(|r| (2.0 * r.fim - r.passo).abs() < 0.05);
            for (a, partidas) in comeca.iter().enumerate() {
                let riscos = |limites| modo.riscos.as_ref().map_or(0.0, |r| r.entre([sitios[a].s, sitios[b].s], limites));
                if igual {
                    let de = menor(partidas[m][0], partidas[m][1]);
                    let chegada = Chegada { custo: de.custo + riscos(LIMITES), inicio: a, ..de };
                    melhor = melhor.map(|c| menor(c, chegada));
                    continue;
                }
                for de in partidas[m].into_iter().filter(|p| p.custo < f64::INFINITY) {
                    for (c, fim) in melhor.iter_mut().zip(LIMITES) {
                        *c = menor(*c, Chegada { custo: de.custo + riscos([de.limite, fim]), inicio: a, ..de });
                    }
                }
            }
            melhor
        }).collect();
        let fora = if sitios[b].t == 0.0 { 0.0 } else { FORA_DE_VERTICE * minimo };
        comeca.push((0..modos.len()).map(|m| {
            let marca = Chegada { custo: aqui[m][0].custo + MARCA * minimo + fora, inicio: b, limite: Limite::Marca, antes: m };
            let ponta = (0..modos.len()).filter(|&antes| antes != m)
                .map(|antes| Chegada { custo: aqui[antes][1].custo + OBJETO * minimo + fora, inicio: b, limite: Limite::Ponta, antes }).fold(IMPOSSIVEL, menor);
            [marca, ponta]
        }).collect());
        ate.push(aqui);
    }
    let (mut m, mut este) = ate[ultimo].iter().map(|c| c[1]).enumerate().min_by(|x, y| x.1.custo.total_cmp(&y.1.custo)).unwrap();
    let custo = este.custo;
    let mut limites = vec![(sitios[ultimo], m)];
    loop {
        limites.push((sitios[este.inicio], m));
        if este.inicio == 0 {
            break;
        }
        m = este.antes;
        este = ate[este.inicio][m][usize::from(este.limite == Limite::Ponta)];
    }
    limites.reverse();
    acertar(&mut limites, modos);
    (custo, limites)
}

/// Acerta os limites que não estão em vértices, sem sair do lado em que estão.
fn acertar(limites: &mut [(Sitio, usize)], modos: &[Modo]) {
    let ultimo = limites.len() - 1;
    for _ in 0..3 {
        for k in 1..ultimo {
            if limites[k].0.t == 0.0 {
                continue;
            }
            let limite = |k: usize| if k > 0 && k < ultimo && limites[k - 1].1 == limites[k].1 { Limite::Marca } else { Limite::Ponta };
            let troco = |k: usize, s: [f64; 2]| modos[limites[k].1].riscos.as_ref().map_or(0.0, |r| r.entre(s, [limite(k), limite(k + 1)]));
            let custo = |s: f64| troco(k - 1, [limites[k - 1].0.s, s]) + troco(k, [s, limites[k + 1].0.s]);
            let s = limites[k].0.s;
            let melhor = ACERTOS.iter().map(|d| (custo(s + d), s + d)).min_by(|x, y| x.0.total_cmp(&y.0)).unwrap();
            if melhor.0 < custo(s) - 1e-6 {
                limites[k].0.s = melhor.1;
            }
        }
    }
}

/// Divide a linha: cada parte, com os pontos de traço, e o modo dela.
fn partes(anel: &Anel, limites: &[(Sitio, usize)]) -> Vec<(Anel, usize)> {
    let mut comeca = vec![0.0; anel.len()];
    lados(anel, false).into_iter().fold(0.0, |s, v| {
        comeca[v] = s;
        s + comprimento_do_lado(anel, v)
    });
    // Do fim para o princípio, os índices dos vértices que faltam não mudam.
    let mut marcado = anel.clone();
    for (sitio, _) in limites[1..limites.len() - 1].iter().rev() {
        if sitio.t == 0.0 {
            marcado[sitio.v].marca |= TRACO;
        } else {
            let t = posicao_no_lado(&marcado, sitio.v, sitio.s - comeca[sitio.v]);
            marcado = com_marca(&marcado, sitio.v, t);
        }
    }
    let marcas: Vec<usize> = (0..marcado.len()).filter(|&k| marcado[k].marca & TRACO != 0).collect();
    let mut saida = Vec::new();
    let (mut inicio, mut m) = (0, limites[0].1);
    let mut parte = |de: usize, ate: usize, m: usize| {
        let mut a = marcado[de..=ate].to_vec();
        a[0].marca &= !TRACO;
        a[ate - de].marca = 0;
        saida.push((a, m));
    };
    for (&k, &(_, este)) in marcas.iter().zip(&limites[1..]) {
        if este != m {
            parte(inicio, k, m);
            (inicio, m) = (k, este);
        }
    }
    parte(inicio, marcado.len() - 1, m);
    saida
}

/// Posição, de 0 a 1, do ponto do lado que começa em v à distância d dele.
fn posicao_no_lado(anel: &Anel, v: usize, d: f64) -> f64 {
    const PASSOS: usize = 64;
    let t = if anel[v].curvo() {
        let curva = curva_em(anel, v);
        let p: Vec<Ponto> = (0..=PASSOS).map(|i| bezier(&curva, i as f64 / PASSOS as f64)).collect();
        let caminho = Caminho::novo(&p);
        caminho.fracao(d) / PASSOS as f64
    } else {
        d / comprimento_do_lado(anel, v)
    };
    t.clamp(1e-3, 0.999)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn riscos(certos: &[f64], total: f64, fim: f64) -> Riscos {
        // Um risco desenhado a menos de 2 px do sítio certo desce o erro; noutro sítio, sobe-o.
        let custo = (0..=total as usize).map(|i| {
            let d = certos.iter().map(|c| (c - i as f64).abs()).fold(f64::INFINITY, f64::min);
            if d < 4.0 { 10.0 * d - 20.0 } else { 20.0 }
        }).collect();
        Riscos { custo, escala: 1.0, passo: 20.0, fim, vazio: 3.5 }
    }

    fn divididos(certos: &[f64], vertices: &[f64]) -> Vec<(f64, usize)> {
        divididos_com(certos, vertices, 10.0)
    }

    /// `fim`: da ponta ao primeiro risco.
    fn divididos_com(certos: &[f64], vertices: &[f64], fim: f64) -> Vec<(f64, usize)> {
        let simbolo = Arc::new(Simbolo::Outro);
        let modo = |riscos| Modo { codigo: "", simbolo: &simbolo, ao_contrario: false, riscos };
        let anel: Anel = vertices.iter().map(|&x| Vertice::novo(x, 0.0)).collect();
        let total = vertices[vertices.len() - 1];
        let modos = [modo(None), modo(Some(riscos(certos, total, fim)))];
        melhor_divisao(&sitios(&anel, total as usize, 1.0), &modos, 5.0).1.into_iter().map(|(s, m)| (s.s, m)).collect()
    }

    #[test]
    fn a_vedacao_pode_ter_uma_largura_medida_um_pouco_diferente_da_do_muro() {
        let meio = || Some(Meio { ponto: Default::default(), passo: 3750.0, fim: 1875.0, sempre: true });
        let vedacao = |largura| Simbolo::Linha(SimboloLinha { cor: Some(0), largura, meio: meio(), ..Default::default() });
        let muro = SimboloLinha { cor: Some(0), largura: 400.0, ..Default::default() };
        assert!(meio_sobre(&vedacao(402.0), &muro).is_some());
        assert!(meio_sobre(&vedacao(300.0), &muro).is_none());
    }

    #[test]
    fn uma_vedacao_inteira_nao_se_divide() {
        assert_eq!(divididos(&[10.0, 30.0, 50.0, 70.0, 90.0], &[0.0, 47.0, 100.0]), [(0.0, 1), (100.0, 1)]);
    }

    #[test]
    fn a_contagem_recomeca_no_vertice() {
        assert_eq!(divididos(&[12.0, 36.0, 58.0, 78.0, 98.0], &[0.0, 48.0, 108.0]), [(0.0, 1), (48.0, 1), (108.0, 1)]);
    }

    #[test]
    fn a_vedacao_comeca_a_meio_de_um_lado() {
        let feito = divididos(&[50.0, 70.0, 90.0], &[0.0, 100.0]);
        assert_eq!(feito.iter().map(|f| f.1).collect::<Vec<_>>(), [0, 1, 1]);
        assert!((feito[1].0 - 40.0).abs() < 1.5, "{feito:?}");
    }

    #[test]
    fn numa_escarpa_o_primeiro_risco_fica_mais_perto_da_ponta() {
        assert_eq!(divididos_com(&[4.0, 24.0, 44.0, 64.0], &[0.0, 30.0, 68.0], 4.0), [(0.0, 1), (68.0, 1)]);
        // De um ponto de traço ao risco seguinte vai meio passo.
        assert_eq!(divididos_com(&[4.4, 26.7, 48.9, 70.0, 90.0, 110.0, 130.0], &[0.0, 60.0, 134.0], 4.0), [(0.0, 1), (60.0, 1), (134.0, 1)]);
    }

    #[test]
    fn os_pontos_de_traco_ficam_onde_se_pediu() {
        let anel = vec![Vertice::em([0.0, 0.0], CURVA), Vertice::novo(10.0, 0.0), Vertice::novo(80.0, 0.0), Vertice::novo(90.0, 0.0), Vertice::novo(190.0, 0.0)];
        let sitio = |s, v, t| Sitio { s, v, t };
        let limites = [(sitio(0.0, 0, 0.0), 0), (sitio(20.0, 0, 0.2), 1), (sitio(60.0, 0, 0.6), 1), (sitio(130.0, 3, 0.4), 1), (sitio(190.0, 4, 0.0), 1)];
        let feito = partes(&anel, &limites);
        assert_eq!(feito.iter().map(|p| p.1).collect::<Vec<_>>(), [0, 1]);
        let x = |a: &Anel| a.iter().filter(|v| v.marca & TRACO != 0).map(|v| v.x.round()).collect::<Vec<_>>();
        assert!(x(&feito[0].0).is_empty());
        assert_eq!(x(&feito[1].0), [60.0, 130.0]);
        assert_eq!(feito[1].0[0].x.round(), 20.0);
    }
}
