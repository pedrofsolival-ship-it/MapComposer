//! Escadas: vãos claros seguidos, separados por degraus à mesma distância.

use std::collections::HashMap;

use mapcomposer_comum::escolha::Molde;
use mapcomposer_comum::geometria::*;
use mapcomposer_comum::manchas::{Grelha, Mascara};
use mapcomposer_comum::mapa::{Mapa, Peca};
use mapcomposer_comum::omap::{Ficheiro, Objeto, Resultado, Tipo};
use rayon::prelude::*;

use super::cores::Cor;
use crate::simbolos::{acrescentar_escada, codigo_da_escada, codigo_da_escada_apertada};

/// Distância entre degraus no símbolo da norma, e espessura dos traços, em mm.
const PASSO: f64 = 0.5;
const TRACO: f64 = 0.1;

/// O espaço entre dois degraus.
struct Vao {
    centro: Ponto,
    pontos: Vec<Ponto>,
}

impl Vao {
    /// Extensão na direção u e na perpendicular.
    fn medidas(&self, u: Ponto) -> (f64, f64) {
        let folga = u[0].abs() + u[1].abs(); // cada píxel tem dimensão
        let extensao = |e: Ponto| {
            let (a, b) = self.pontos.iter().map(|&p| escalar(p, e)).fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
            b - a + folga
        };
        (extensao(u), extensao([-u[1], u[0]]))
    }
}

fn vaos(tinta: &Mascara, mm: f64) -> Vec<Vao> {
    let (etiquetas, manchas) = tinta.nao().manchas(false);
    let (l, a) = (tinta.largura as i32, tinta.altura as i32);
    manchas.into_iter().filter(|m| {
        let j = m.janela;
        let area = m.area as f64 / (mm * mm);
        (0.06..0.6).contains(&area) && f64::from((j.x1 - j.x0).max(j.y1 - j.y0)) <= 1.4 * mm && j.x0 > 0 && j.y0 > 0 && j.x1 < l && j.y1 < a
    }).map(|m| {
        let j = m.janela;
        let pontos = (j.y0..j.y1).flat_map(|y| (j.x0..j.x1).map(move |x| (x, y)))
            .filter(|&(x, y)| etiquetas.em(x, y) == Some(m.etiqueta)).map(|(x, y)| [x as f64, y as f64]).collect();
        Vao { centro: m.centro, pontos }
    }).collect()
}

/// As escadas normais e, com os vãos que sobram, as que têm muitos degraus mais juntos.
fn todas(v: &[Vao], tinta: &Mascara, mm: f64) -> Vec<Vec<usize>> {
    let mut livres = vec![true; v.len()];
    let mut saida = sequencias(v, &livres, 0.3..0.64, tinta, mm);
    saida.iter().flatten().for_each(|&k| livres[k] = false);
    saida.extend(sequencias(v, &livres, 0.2..0.32, tinta, mm).into_iter().filter(|s| s.len() > 4));
    saida
}

/// Junta os vãos alinhados, à distância de um degrau.
fn sequencias(v: &[Vao], livres: &[bool], passo: std::ops::Range<f64>, tinta: &Mascara, mm: f64) -> Vec<Vec<usize>> {
    let mut pares: Vec<(f64, usize, usize, Ponto)> = Vec::new();
    let livres: Vec<usize> = (0..v.len()).filter(|&k| livres[k]).collect();
    for (n, &i) in livres.iter().enumerate() {
        for &j in &livres[n + 1..] {
            let d = menos(v[j].centro, v[i].centro);
            let n = norma(d);
            if !passo.contains(&(n / mm)) {
                continue;
            }
            let u = vezes(d, 1.0 / n);
            let meio = soma(v[i].centro, vezes(d, 0.5));
            if !(-2..=2).any(|k| tinta.perto(soma(meio, vezes(u, k as f64)))) {
                continue;
            }
            let ((a, b), (c, e)) = (v[i].medidas(u), v[j].medidas(u));
            // Os vãos têm a mesma largura, e o seu comprimento é o passo menos um traço.
            if (b - e).abs() > 0.16 * mm || b.min(e) < 0.22 * mm || (a - n).abs().max((c - n).abs()) > 0.2 * mm {
                continue;
            }
            if (v[i].pontos.len() as f64) < 0.62 * a * b || (v[j].pontos.len() as f64) < 0.62 * c * e {
                continue;
            }
            pares.push(((b - e).abs() + (a - c).abs(), i, j, u));
        }
    }
    pares.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut ligacoes: HashMap<usize, Vec<(usize, Ponto)>> = HashMap::new();
    for (_, i, j, u) in pares {
        // Quem já está numa escada só continua para o outro lado, na mesma direção.
        let livre = |k: usize, sentido: Ponto| ligacoes.get(&k).is_none_or(|l| l.iter().all(|(_, w)| escalar(*w, sentido) < -0.95));
        if livre(i, u) && livre(j, vezes(u, -1.0)) {
            ligacoes.entry(i).or_default().push((j, u));
            ligacoes.entry(j).or_default().push((i, vezes(u, -1.0)));
        }
    }
    let mut pontas: Vec<usize> = ligacoes.iter().filter(|(_, l)| l.len() == 1).map(|(&k, _)| k).collect();
    pontas.sort_unstable();
    let mut vistas = vec![false; v.len()];
    let mut saida = Vec::new();
    for k in pontas {
        if vistas[k] {
            continue;
        }
        let mut fila = vec![k];
        vistas[k] = true;
        while let Some(&(j, _)) = ligacoes[&fila[fila.len() - 1]].iter().find(|(j, _)| !vistas[*j]) {
            vistas[j] = true;
            fila.push(j);
        }
        saida.push(fila);
    }
    saida
}

/// A linha que passa pelo meio dos vãos, com meio degrau a mais em cada ponta: direita ou, se a escada for em curva,
/// uma curva só. Os números que a definem são os que se podem afinar.
#[derive(Clone, Copy, Debug)]
enum Eixo {
    Reto { centro: Ponto, giro: f64, comprido: f64 },
    /// Início e fim, e em cada um a direção e a distância a que fica o ponto de controlo.
    Curvo { pontas: [Ponto; 2], giros: [f64; 2], bracos: [f64; 2] },
}

impl Eixo {
    fn de(centros: &[Ponto], mm: f64) -> Self {
        let n = centros.len();
        let (a, b) = (centros[0], centros[n - 1]);
        let u = unitario(menos(b, a));
        let flecha = centros.iter().map(|&c| { let d = menos(c, a); (d[0] * u[1] - d[1] * u[0]).abs() }).fold(0.0, f64::max);
        if n < 4 || flecha < 0.08 * mm {
            let centro = centros.iter().fold([0.0; 2], |s, &c| soma(s, vezes(c, 1.0 / n as f64)));
            return Eixo::Reto { centro, giro: u[1].atan2(u[0]), comprido: norma(menos(b, a)) * n as f64 / (n - 1) as f64 };
        }
        // Nas pontas a curva continua a dobrar como entre os dois degraus seguintes.
        let ponta = |c: [Ponto; 3]| {
            let (d, e) = (menos(c[0], c[1]), menos(c[1], c[2]));
            let meio = vezes(soma(vezes(d, 1.25), vezes(e, -0.25)), 0.5);
            (soma(c[0], meio), soma(vezes(d, -2.0), e))
        };
        let (p, v) = ponta([centros[0], centros[1], centros[2]]);
        let (q, w) = ponta([centros[n - 1], centros[n - 2], centros[n - 3]]);
        let comprido: f64 = centros.windows(2).map(|c| norma(menos(c[1], c[0]))).sum::<f64>() * n as f64 / (n - 1) as f64;
        Eixo::Curvo { pontas: [p, q], giros: [v[1].atan2(v[0]), w[1].atan2(w[0])], bracos: [comprido / 3.0; 2] }
    }

    fn valores(&self) -> (Vec<f64>, Vec<f64>) {
        match *self {
            Eixo::Reto { centro, giro, comprido } => (vec![centro[0], centro[1], giro, comprido], vec![1.0, 1.0, 0.04, 1.0]),
            Eixo::Curvo { pontas: [p, q], giros, bracos } => {
                (vec![p[0], p[1], q[0], q[1], giros[0], giros[1], bracos[0], bracos[1]], vec![1.0, 1.0, 1.0, 1.0, 0.08, 0.08, 2.0, 2.0])
            }
        }
    }

    fn com(&self, v: &[f64]) -> Self {
        match self {
            Eixo::Reto { .. } => Eixo::Reto { centro: [v[0], v[1]], giro: v[2], comprido: v[3] },
            Eixo::Curvo { .. } => Eixo::Curvo { pontas: [[v[0], v[1]], [v[2], v[3]]], giros: [v[4], v[5]], bracos: [v[6], v[7]] },
        }
    }

    /// A linha do símbolo, que passa meio traço para lá do primeiro e do último degrau.
    fn linha(&self, mm: f64) -> Vec<Vertice> {
        let mais = TRACO * mm / 2.0;
        match *self {
            Eixo::Reto { centro, giro, comprido } => {
                let meio = vezes([giro.cos(), giro.sin()], comprido / 2.0 + mais);
                vec![Vertice::em(menos(centro, meio), 0), Vertice::em(soma(centro, meio), 0)]
            }
            Eixo::Curvo { pontas: [p, q], giros, bracos } => {
                let [u, w] = giros.map(|g| [g.cos(), g.sin()]);
                let (p, q) = (menos(p, vezes(u, mais)), menos(q, vezes(w, mais)));
                vec![Vertice::em(p, CURVA), Vertice::em(soma(p, vezes(u, bracos[0])), 0), Vertice::em(soma(q, vezes(w, bracos[1])), 0), Vertice::em(q, 0)]
            }
        }
    }
}

/// Dá ao chão da escada inteira a cor dos vãos: entre degraus tão juntos, só por si, ela perdia-se.
pub fn pintar(cores: &Grelha<Cor>, superficies: &mut Grelha<Cor>, mm: f64) {
    let tinta = cores.de(|c| c == Cor::Preto);
    let v = vaos(&tinta, mm);
    for s in todas(&v, &tinta, mm).into_iter().filter(|s| s.len() > 2) {
        let mut contas: HashMap<Cor, usize> = HashMap::new();
        let dentro: Vec<usize> = s.iter().flat_map(|&k| &v[k].pontos).map(|p| p[1] as usize * cores.largura + p[0] as usize).collect();
        for c in dentro.iter().map(|&k| cores.v[k]).filter(|c| !c.de_traco()) {
            *contas.entry(c).or_default() += 1;
        }
        let Some((cor, _)) = contas.into_iter().max_by_key(|c| c.1).filter(|c| 2 * c.1 > dentro.len()) else { continue };
        if 2 * dentro.iter().filter(|&&k| superficies.v[k] == cor).count() > dentro.len() {
            continue;
        }
        // Cada vão, até ao meio dos degraus que o limitam, na direção que a escada tem aí.
        let centros: Vec<Ponto> = s.iter().map(|&k| v[k].centro).collect();
        let largo = s.iter().zip(direcoes(&centros)).map(|(&k, u)| v[k].medidas(u).1).sum::<f64>() / s.len() as f64;
        let comprido = centros.windows(2).map(|c| norma(menos(c[1], c[0]))).sum::<f64>() / (s.len() - 1) as f64 + 1.0;
        let raio = (0.5 * comprido + largo) as i32 + 1;
        for (meio, u) in centros.iter().zip(direcoes(&centros)) {
            for y in meio[1] as i32 - raio..=meio[1] as i32 + raio {
                for x in meio[0] as i32 - raio..=meio[0] as i32 + raio {
                    let d = menos([x as f64, y as f64], *meio);
                    let (ao_longo, ao_lado) = (escalar(d, u).abs(), (d[0] * u[1] - d[1] * u[0]).abs());
                    if ao_longo <= 0.5 * comprido && ao_lado <= 0.5 * (largo + TRACO * mm) && superficies.em(x, y).is_some() {
                        superficies.v[y as usize * cores.largura + x as usize] = cor;
                    }
                }
            }
        }
    }
}

/// A direção da escada em cada vão, tirada dos que tem ao lado.
fn direcoes(centros: &[Ponto]) -> Vec<Ponto> {
    let n = centros.len();
    (0..n).map(|i| unitario(menos(centros[(i + 1).min(n - 1)], centros[i.saturating_sub(1)]))).collect()
}

/// Junta ao mapa as escadas que se virem. As que têm outra distância entre degraus ganham um símbolo próprio.
pub fn acrescentar(tinta: &Mascara, mapa: &mut Mapa, mm: f64, ficheiro: &mut Ficheiro) -> Resultado<()> {
    let v = vaos(tinta, mm);
    let mut lista = todas(&v, tinta, mm);
    lista.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let larguras = |largo: f64| (-1..=1).map(move |d| largo + 0.05 * d as f64).filter(|l| (0.3..1.4).contains(l));
    // Quanto mede cada escada: largura e, se não for a normal, distância entre degraus.
    let mut medidas: Vec<(f64, Option<f64>)> = Vec::new();
    for s in &lista {
        let n = s.len() as f64;
        let centros: Vec<Ponto> = s.iter().map(|&k| v[k].centro).collect();
        let passo = centros.windows(2).map(|c| norma(menos(c[1], c[0]))).sum::<f64>() / (n - 1.0) / mm;
        let largo = s.iter().zip(direcoes(&centros)).map(|(&k, u)| v[k].medidas(u).1).sum::<f64>() / n / mm + 0.08;
        // O símbolo só desenha o número certo de degraus se a distância entre eles for a dele.
        let normal = (passo * n / PASSO).round() == n;
        medidas.push((largo, (!normal).then_some(passo)));
        if !normal && s.len() > 3 {
            for l in larguras(largo) {
                acrescentar_escada(ficheiro, l, passo)?;
            }
        }
    }
    mapa.trocar_conjunto(ficheiro.conjunto.clone());
    let grupos: Vec<Vec<Peca>> = lista.par_iter().zip(&medidas).map(|(s, &(largo, passo))| {
        let n = s.len() as f64;
        let centros: Vec<Ponto> = s.iter().map(|&k| v[k].centro).collect();
        let eixo = Eixo::de(&centros, mm);
        let comprido = centros.windows(2).map(|c| norma(menos(c[1], c[0]))).sum::<f64>() * n / (n - 1.0);
        let moldes: Vec<Molde> = larguras(largo).map(|largo| {
            let codigo = passo.map_or(codigo_da_escada(largo), |p| codigo_da_escada_apertada(largo, p));
            let (valores, passos) = eixo.valores();
            let fazer = Box::new(move |v: &[f64]| Some(Objeto { codigo: codigo.clone(), tipo: Tipo::Linha, aneis: vec![eixo.com(v).linha(mm)], angulo: 0.0 }));
            Molde { valores, passos, fazer }
        }).collect();
        // A tinta da escada: um degrau a mais do que os vãos e dois bordos. Numa escada comprida estes podem
        // já lá estar, se forem o contorno de um edifício.
        let degraus = (n + 1.0) * largo * mm * TRACO * mm;
        let exige = if s.len() > 4 { 0.25 * degraus } else { 0.35 * (degraus + 2.0 * comprido * TRACO * mm) };
        mapa.afinar(&moldes, 3).into_iter().flatten().filter(|f| f.0 > exige).map(|f| f.1).collect()
    }).collect();
    mapa.escolher(&grupos, |_| 4.0);
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn uma_escada_em_curva_e_uma_curva_so() {
        // Vãos a 10 px uns dos outros, num arco com 100 px de raio e depois numa linha reta.
        let arco: Vec<Ponto> = (0..10).map(|i| f64::from(i) * 0.1).map(|t| [100.0 * t.cos(), 100.0 * t.sin()]).collect();
        let linha = Eixo::de(&arco, 20.0).linha(20.0);
        assert_eq!(linha.len(), 4);
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let p = bezier(&[0, 1, 2, 3].map(|i| linha[i].p()), t);
            assert!((norma(p) - 100.0).abs() < 1.0, "{p:?}");
        }
        // Meio degrau a mais em cada ponta, e meio traço.
        assert!((norma(menos(linha[0].p(), arco[0])) - 6.0).abs() < 0.3);
        let reta: Vec<Ponto> = (0..10).map(|i| [10.0 * f64::from(i), 0.3 * f64::from(i % 2)]).collect();
        let linha = Eixo::de(&reta, 20.0).linha(20.0);
        assert_eq!(linha.len(), 2);
        assert!((linha[0].x + 6.0).abs() < 0.1 && (linha[1].x - 96.0).abs() < 0.1, "{linha:?}");
    }
}
