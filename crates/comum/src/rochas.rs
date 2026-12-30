//! Pedras, triângulos e falésias curtas que se tocam: a leitura mancha a mancha confunde-os com caminhos partidos e
//! põe pedras umas dentro das outras. Aqui, cada grupo volta a explicar-se com o menor número de símbolos.

use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Arc;

use rayon::prelude::*;

use crate::conferir::Comparador;
use crate::desenho::Forma;
use crate::geometria::*;
use crate::mapa::{Mapa, Peca};
use crate::omap::Tipo;

/// Quanto custa cada símbolo, em píxeis errados.
const PRECO: f64 = 4.0;
/// Quanto custa um caminho de um só traço, solto, que não existe num mapa, ou uma pedra dentro de outra.
const ESTRANHO: f64 = 8.0;
/// Direções que se experimentam num triângulo.
const VOLTAS: usize = 24;
/// Um traço com menos do que esta parte do traço do seu símbolo é curto de mais para ser dele.
const CURTO: f64 = 0.75;
/// Quanto pode virar um caminho de um traço para o seguinte, em graus.
const DESVIO: f64 = 60.0;
/// A que distância do eixo de outra linha uma ponta lhe toca, em milímetros.
const TOCA: f64 = 0.3;
/// Símbolos por grupo.
const MAXIMO: usize = 5;

/// O que a norma do mapa diz das rochas.
pub struct Rochas<'a> {
    /// Triângulos de qualquer direção.
    pub girar: &'a [&'a str],
    /// Pedras com uma só direção.
    pub direitas: &'a [&'a str],
    /// Falésias sem dentes.
    pub falesias: &'a [&'a str],
    /// Caminhos e o comprimento de um traço, em milímetros da imagem.
    pub caminhos: &'a [(&'a str, f64)],
    /// Linhas pretas de que um traço solto pode ser a continuação.
    pub continuam: &'a [&'a str],
    /// Edifício e bloco gigante, que se desenham da mesma maneira.
    pub gigante: (&'a str, &'a str),
}

#[derive(Debug, Default, PartialEq)]
pub struct ContasDasRochas {
    pub grupos: usize,
    pub mudados: usize,
    pub sobrepostas: usize,
    pub gigantes: usize,
}

fn comprimento(p: &Peca) -> f64 {
    achatar(&p.aneis[0]).windows(2).map(|s| norma(menos(s[1], s[0]))).sum()
}

/// Metade do tamanho de um símbolo pontual.
fn raio(p: &Peca) -> f64 {
    let c = p.caixa.0;
    (c[2] - c[0] + c[3] - c[1]) / 4.0
}

/// Uma pedra ocupa em parte o lugar de outra.
fn sobrepostas(a: &Peca, b: &Peca) -> bool {
    a.tipo == Tipo::Ponto && b.tipo == Tipo::Ponto && norma(menos(a.caixa.centro(), b.caixa.centro())) < 0.7 * (raio(a) + raio(b))
}

/// Que parte do contorno segue duas direções perpendiculares, como o de um edifício.
fn esquadria(anel: &[Vertice]) -> f64 {
    let p = achatar(anel);
    let lados: Vec<(f64, f64)> = p.windows(2).map(|s| menos(s[1], s[0])).map(|d| (norma(d), d[1].atan2(d[0]))).filter(|l| l.0 > 0.0).collect();
    let total: f64 = lados.iter().map(|l| l.0).sum();
    (0..45).map(|k| {
        let g = k as f64 * PI / 90.0;
        lados.iter().filter(|l| {
            let r = (l.1 - g).rem_euclid(PI / 2.0);
            r.min(PI / 2.0 - r) < 0.17
        }).map(|l| l.0).sum::<f64>()
    }).fold(0.0, f64::max) / total.max(1e-9)
}

impl Mapa {
    pub fn rever_rochas(&mut self, r: &Rochas) -> ContasDasRochas {
        let mut contas = ContasDasRochas::default();
        let e_rocha = |p: &Peca| p.tipo == Tipo::Ponto && (r.girar.contains(&&*p.codigo) || r.direitas.contains(&&*p.codigo));
        let e_caminho = |c: &str| r.caminhos.iter().any(|k| k.0 == c);
        let pontas = |p: &Peca| [p.aneis[0][0].p(), p.aneis[0][p.aneis[0].len() - 1].p()];
        // Um traço que não chega ao tamanho de um traço do seu símbolo.
        let curtos: Vec<usize> = (0..self.pecas.len()).filter(|&i| self.pecas[i].as_deref().is_some_and(|p| {
            p.tipo == Tipo::Linha && r.caminhos.iter().any(|k| k.0 == &*p.codigo && comprimento(p) < CURTO * k.1 * self.mm)
        })).collect();
        let compridos: Vec<Vec<Ponto>> = self.pecas.iter().enumerate().filter_map(|(i, p)| Some((i, p.as_deref()?)))
            .filter(|(i, p)| p.tipo == Tipo::Linha && r.continuam.contains(&&*p.codigo) && curtos.binary_search(i).is_err())
            .map(|(_, p)| achatar(&p.aneis[0])).collect();
        let alcance = 0.9 * self.mm;
        let continua = |p: &Peca| {
            let caixa = p.caixa.alargar(alcance);
            let perto: Vec<&Vec<Ponto>> = compridos.iter().filter(|l| Caixa::de(l.iter().copied()).toca(&caixa)).collect();
            // Dois traços soltos em fila também são um caminho.
            let em_fila = |q: Ponto, para: Ponto| curtos.iter().filter_map(|&k| self.pecas[k].as_deref()).any(|o| {
                let o = pontas(o);
                [(o[0], o[1]), (o[1], o[0])].iter().any(|&(a, b)| {
                    let falha = norma(menos(a, q));
                    falha > 1.5 && falha < alcance && viragem(menos(q, para), menos(a, q)).abs() < DESVIO && viragem(menos(q, para), menos(b, a)).abs() < DESVIO
                })
            });
            let [a, b] = pontas(p);
            em_fila(a, b) || em_fila(b, a) || [(a, b), (b, a)].iter().any(|&(q, para)| perto.iter().any(|l| {
                // Continua a linha se lhe toca ou se está no prolongamento de uma ponta dela; ao lado, é outra coisa.
                let fim = |p: Ponto, antes: Ponto| {
                    let falha = menos(p, q);
                    norma(falha) < alcance && viragem(menos(q, para), falha).abs() < DESVIO && viragem(menos(q, para), menos(antes, p)).abs() < DESVIO
                };
                let n = l.len() - 1;
                l.windows(2).any(|s| ao_segmento(q, s[0], s[1]) < TOCA * self.mm) || n > 0 && (fim(l[0], l[1]) || fim(l[n], l[n - 1]))
            }))
        };
        let mut membros: Vec<usize> = curtos.iter().copied().filter(|&i| self.pecas[i].as_deref().is_some_and(|p| !continua(p))).collect();
        membros.extend((0..self.pecas.len()).filter(|&i| self.pecas[i].as_deref().is_some_and(e_rocha)));
        // Grupos do que se toca.
        let mut grupos: Vec<Vec<usize>> = vec![];
        let mut livre = vec![true; membros.len()];
        for k in 0..membros.len() {
            if !std::mem::replace(&mut livre[k], false) {
                continue;
            }
            let mut g = vec![membros[k]];
            let mut n = 0;
            while n < g.len() {
                let caixa = self.pecas[g[n]].as_deref().map_or(Caixa::VAZIA, |p| p.caixa.alargar(1.0));
                for j in 0..membros.len() {
                    if livre[j] && self.pecas[membros[j]].as_deref().is_some_and(|p| p.caixa.toca(&caixa)) {
                        livre[j] = false;
                        g.push(membros[j]);
                    }
                }
                n += 1;
            }
            // Uma pedra redonda sozinha não tem outra leitura.
            let so_uma = g.len() == 1 && self.pecas[g[0]].as_deref().is_some_and(|p| r.direitas.contains(&&*p.codigo));
            if !so_uma && g.len() <= 8 {
                grupos.push(g);
            }
        }
        contas.grupos = grupos.len();
        let este = &*self;
        let trocas: Vec<(Vec<usize>, Vec<Peca>)> = grupos.into_par_iter()
            .filter_map(|g| este.explicar(&g, r, &e_caminho).map(|novas| (g, novas))).collect();
        for (g, novas) in trocas {
            contas.mudados += 1;
            g.iter().for_each(|&i| self.trocar(i, None));
            novas.into_iter().for_each(|p| {
                self.acrescentar(p);
            });
        }
        // Pedras que não se veem, por estarem dentro do traço ou da mancha de outro símbolo.
        for i in 0..self.pecas.len() {
            let Some(p) = self.pecas[i].clone().filter(|p| e_rocha(p)) else { continue };
            let falta = -Comparador::novo(&self.vista(), Some(i), None).custo(&p).0;
            if falta < 0.2 * PI * raio(&p).powi(2) {
                self.trocar(i, None);
                contas.sobrepostas += 1;
            }
        }
        // Um edifício tem cantos retos; uma pedra enorme, não.
        if let Some(simbolo) = self.conjunto.por_codigo.get(r.gigante.1).cloned() {
            for i in 0..self.pecas.len() {
                let Some(p) = self.pecas[i].clone().filter(|p| p.tipo == Tipo::Area && &*p.codigo == r.gigante.0) else { continue };
                if p.aneis.len() == 1 && esquadria(&p.aneis[0]) < 0.75 {
                    let nova = Peca::nova(&self.desenhador, r.gigante.1.into(), simbolo.clone(), p.tipo, p.aneis.clone(), p.angulo);
                    self.trocar(i, Some(nova));
                    contas.gigantes += 1;
                }
            }
        }
        contas
    }

    /// A melhor explicação do que está neste grupo, se for melhor do que a que lá está.
    fn explicar(&self, grupo: &[usize], r: &Rochas, e_caminho: &dyn Fn(&str) -> bool) -> Option<Vec<Peca>> {
        let antigas: Vec<Arc<Peca>> = grupo.iter().filter_map(|&i| self.pecas[i].clone()).collect();
        let mut vista = self.vista();
        vista.mudadas = grupo.iter().map(|&i| (i, None)).collect::<HashMap<_, _>>();
        let comparador = Comparador::novo(&vista, None, None);
        let custo = |v: &[&Peca]| {
            let formas: Vec<Forma> = v.iter().flat_map(|p| p.formas.iter().cloned()).collect();
            let estranhos = v.iter().filter(|p| e_caminho(&p.codigo)).count()
                + (0..v.len()).map(|i| (0..i).filter(|&j| sobrepostas(v[i], v[j])).count()).sum::<usize>();
            comparador.custo_das_formas(&formas).0 + PRECO * v.len() as f64 + ESTRANHO * estranhos as f64
        };
        let antes = custo(&antigas.iter().map(|p| &**p).collect::<Vec<_>>());
        let ponto = |codigo: &str, c: Ponto, angulo: f64| {
            let simbolo = self.conjunto.por_codigo.get(codigo)?.clone();
            Some(Peca::nova(&self.desenhador, codigo.into(), simbolo, Tipo::Ponto, vec![vec![Vertice::em(c, 0)]], angulo))
        };
        let caixa = antigas.iter().fold(Caixa::VAZIA, |c, p| c.unir(p.caixa)).alargar(1.0);
        let mut centros = vec![];
        for y in caixa.0[1].max(0.0) as i32..=(caixa.0[3].ceil() as i32).min(self.imagem.altura as i32 - 1) {
            for x in caixa.0[0].max(0.0) as i32..=(caixa.0[2].ceil() as i32).min(self.imagem.largura as i32 - 1) {
                if self.alvo(x, y).iter().all(|&c| c < 130.0) {
                    centros.push([x as f64, y as f64]);
                }
            }
        }
        if centros.len() > 400 {
            return None;
        }
        let mut candidatos: Vec<Peca> = antigas.iter().map(|p| (**p).clone()).collect();
        for p in antigas.iter().filter(|p| p.tipo == Tipo::Linha) {
            candidatos.extend(r.falesias.iter().filter_map(|&c| {
                Some(Peca::nova(&self.desenhador, c.into(), self.conjunto.por_codigo.get(c)?.clone(), Tipo::Linha, p.aneis.clone(), 0.0))
            }));
        }
        for &c in &centros {
            candidatos.extend(r.direitas.iter().filter_map(|&k| ponto(k, c, 0.0)));
            candidatos.extend(r.girar.iter().flat_map(|&k| (0..VOLTAS).map(move |g| (k, g as f64 * 2.0 * PI / VOLTAS as f64))).filter_map(|(k, g)| ponto(k, c, g)));
        }
        let mut feito: Vec<Peca> = vec![];
        let mut depois = 0.0;
        while feito.len() < MAXIMO {
            let com = |p: &Peca| custo(&feito.iter().chain([p]).collect::<Vec<_>>());
            let mut notas: Vec<(f64, &Peca)> = candidatos.iter().map(|p| (com(p), p)).collect();
            notas.sort_by(|a, b| a.0.total_cmp(&b.0));
            // Os melhores de cada lugar ainda se podem afinar.
            let melhor = notas.iter().take(6).map(|(n, p)| {
                let (mut n, mut p) = (*n, (*p).clone());
                if p.tipo != Tipo::Ponto {
                    return (n, p);
                }
                for (d, g) in [(0.5, 0.13), (0.25, 0.065)] {
                    for _ in 0..4 {
                        let c = p.aneis[0][0].p();
                        let giros: &[f64] = if r.girar.contains(&&*p.codigo) { &[-1.0, 1.0] } else { &[] };
                        let passos = [[d, 0.0], [-d, 0.0], [0.0, d], [0.0, -d]];
                        let outros = passos.iter().map(|&v| (soma(c, v), p.angulo))
                            .chain(giros.iter().map(|s| (c, p.angulo + s * g))).filter_map(|(c, a)| ponto(&p.codigo, c, a));
                        match outros.map(|q| (com(&q), q)).min_by(|a, b| a.0.total_cmp(&b.0)) {
                            Some((m, q)) if m < n - 0.05 => (n, p) = (m, q),
                            _ => break,
                        }
                    }
                }
                (n, p)
            }).min_by(|a, b| a.0.total_cmp(&b.0));
            match melhor {
                Some((n, p)) if n < depois - 1.0 => {
                    feito.push(p);
                    depois = n;
                }
                _ => break,
            }
        }
        (!feito.is_empty() && depois < antes - 1.0).then_some(feito)
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::mapa::Imagem;
    use crate::omap::Objeto;
    use crate::simbolos::{Conjunto, Simbolo, SimboloLinha, SimboloPonto};

    const ROCHAS: Rochas = Rochas {
        girar: &[], direitas: &["204"], falesias: &["202"], caminhos: &[("505", 2.0)], continuam: &["505"], gigante: ("521", "206"),
    };

    fn traco(codigo: &str, x: [f64; 2]) -> Objeto {
        Objeto { codigo: codigo.into(), tipo: Tipo::Linha, aneis: vec![x.iter().map(|&x| Vertice::em([x, 40.0], 0)).collect()], angulo: 0.0 }
    }

    fn pedra(x: f64) -> Objeto {
        Objeto { codigo: "204".into(), tipo: Tipo::Ponto, aneis: vec![vec![Vertice::em([x, 40.0], 0)]], angulo: 0.0 }
    }

    fn revistos(certos: &[Objeto], lidos: &[Objeto]) -> Vec<String> {
        let linha = || Arc::new(Simbolo::Linha(SimboloLinha { cor: Some(0), largura: 350.0, ..Default::default() }));
        let ponto = Arc::new(Simbolo::Ponto(SimboloPonto { raio: 200.0, cor: Some(0), ..Default::default() }));
        let por_codigo = [("202".into(), linha()), ("505".into(), linha()), ("204".into(), ponto)].into();
        let conjunto = Arc::new(Conjunto { por_codigo, cores: [(0, [0; 3])].into(), nomes_das_cores: HashMap::new() });
        let branca = Imagem { largura: 200, altura: 80, rgb: vec![[255; 3]; 200 * 80] };
        let imagem = Mapa::novo(branca, None, conjunto.clone(), certos, 495.3).unwrap().desenhar();
        let mut mapa = Mapa::novo(imagem, None, conjunto, lidos, 495.3).unwrap();
        mapa.rever_rochas(&ROCHAS);
        let mut codigos: Vec<String> = mapa.objetos().into_iter().map(|o| o.codigo).collect();
        codigos.sort();
        codigos
    }

    #[test]
    fn um_traco_solto_com_pedras_por_cima_e_uma_falesia() {
        assert_eq!(revistos(&[traco("202", [60.0, 80.0])], &[traco("505", [60.0, 80.0]), pedra(66.0), pedra(71.0)]), ["202"]);
    }

    #[test]
    fn os_tracos_em_fila_continuam_a_ser_um_caminho() {
        let fila = [traco("505", [30.0, 60.0]), traco("505", [68.0, 98.0]), pedra(150.0)];
        assert_eq!(revistos(&fila, &fila), ["204", "505", "505"]);
    }

    #[test]
    fn so_um_edificio_tem_cantos_retos() {
        let anel = |p: &[Ponto]| p.iter().chain(&p[..1]).map(|&p| Vertice::em(p, 0)).collect::<Vec<_>>();
        let roda: Vec<Ponto> = (0..12).map(|i| (i as f64 * PI / 6.0).sin_cos()).map(|(s, c)| [9.0 * c, 7.0 * s]).collect();
        assert!(esquadria(&anel(&[[0.0, 0.0], [10.0, 2.0], [9.0, 7.0], [-1.0, 5.0]])) > 0.95);
        assert!(esquadria(&anel(&roda)) < 0.75);
    }
}
