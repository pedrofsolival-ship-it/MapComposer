//! Corta os objetos de um mapa pela margem de um retângulo.

use crate::geometria::{bezier, Anel, Caixa, Ponto, Vertice, CURVA};
use crate::omap::{Objeto, Tipo};

/// Um lado de um objeto: uma reta (só contam o primeiro e o último ponto) ou uma curva.
#[derive(Clone, Copy)]
struct Lado {
    p: [Ponto; 4],
    curvo: bool,
    /// Marcas dos vértices das pontas, sem a de curva.
    marcas: [u8; 2],
}

const AMOSTRAS: usize = 24;

fn mistura(a: Ponto, b: Ponto, t: f64) -> Ponto {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

impl Lado {
    fn reto(a: Ponto, b: Ponto) -> Self {
        Lado { p: [a, a, b, b], curvo: false, marcas: [0; 2] }
    }

    fn em(&self, t: f64) -> Ponto {
        if self.curvo { bezier(&self.p, t) } else { mistura(self.p[0], self.p[3], t) }
    }

    /// A parte entre dois parâmetros.
    fn entre(&self, a: f64, b: f64) -> Self {
        let depois = |p: [Ponto; 4], t: f64| {
            let (q, r, s) = (mistura(p[0], p[1], t), mistura(p[1], p[2], t), mistura(p[2], p[3], t));
            let (u, v) = (mistura(q, r, t), mistura(r, s, t));
            let m = mistura(u, v, t);
            ([p[0], q, u, m], [m, v, s, p[3]])
        };
        let marcas = [if a > 0.0 { 0 } else { self.marcas[0] }, if b < 1.0 { 0 } else { self.marcas[1] }];
        if !self.curvo {
            return Lado { marcas, ..Lado::reto(self.em(a), self.em(b)) };
        }
        let direita = if a > 0.0 { depois(self.p, a).1 } else { self.p };
        let p = if b < 1.0 { depois(direita, (b - a) / (1.0 - a)).0 } else { direita };
        Lado { p, curvo: true, marcas }
    }

    /// As partes em que `dentro` é positivo.
    fn partes(&self, dentro: &impl Fn(Ponto) -> f64) -> Vec<Lado> {
        let valor = |t: f64| dentro(self.em(t));
        let n = if self.curvo { AMOSTRAS } else { 1 };
        let mut cortes = vec![0.0];
        for i in 0..n {
            let (mut a, mut b) = (i as f64 / n as f64, (i + 1) as f64 / n as f64);
            let sinal = valor(a) >= 0.0;
            if sinal != (valor(b) >= 0.0) {
                for _ in 0..40 {
                    let m = (a + b) / 2.0;
                    if (valor(m) >= 0.0) == sinal { a = m } else { b = m }
                }
                cortes.push((a + b) / 2.0);
            }
        }
        cortes.push(1.0);
        cortes.windows(2).filter(|w| w[1] - w[0] > 1e-9 && valor((w[0] + w[1]) / 2.0) >= 0.0).map(|w| self.entre(w[0], w[1])).collect()
    }
}

fn lados(anel: &[Vertice], fechado: bool) -> Vec<Lado> {
    let n = anel.len();
    crate::geometria::lados(anel, fechado).into_iter().filter(|&i| fechado || i + if anel[i].curvo() { 3 } else { 1 } < n).map(|i| {
        let v = |d: usize| anel[(i + d) % n];
        let fim = v(if v(0).curvo() { 3 } else { 1 });
        let marcas = [v(0).marca & !CURVA, fim.marca & !CURVA];
        if v(0).curvo() {
            Lado { p: [0, 1, 2, 3].map(|d| v(d).p()), curvo: true, marcas }
        } else {
            Lado { marcas, ..Lado::reto(v(0).p(), fim.p()) }
        }
    }).collect()
}

fn perto(a: Ponto, b: Ponto) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6
}

fn anel(lados: &[Lado], fechado: bool) -> Anel {
    let mut saida = Anel::new();
    for l in lados {
        saida.push(Vertice::em(l.p[0], l.marcas[0] | if l.curvo { CURVA } else { 0 }));
        if l.curvo {
            saida.extend([Vertice::em(l.p[1], 0), Vertice::em(l.p[2], 0)]);
        }
    }
    if let (false, Some(l)) = (fechado, lados.last()) {
        saida.push(Vertice::em(l.p[3], l.marcas[1]));
    }
    saida
}

/// Troços seguidos que ficam dentro da caixa.
fn cortar(mut trocos: Vec<Vec<Lado>>, caixa: &Caixa, fechado: bool) -> Vec<Vec<Lado>> {
    let c = caixa.0;
    for (e, limite, sinal) in [(0, c[0], 1.0), (1, c[1], 1.0), (0, c[2], -1.0), (1, c[3], -1.0)] {
        let dentro = |p: Ponto| (p[e] - limite) * sinal;
        trocos = trocos.into_iter().flat_map(|t| {
            let mut saida: Vec<Vec<Lado>> = Vec::new();
            for l in t.iter().flat_map(|l| l.partes(&dentro)) {
                match saida.last_mut() {
                    Some(u) if fechado => {
                        // Uma área fecha-se ao longo da margem.
                        let fim = u.last().unwrap().p[3];
                        if !perto(fim, l.p[0]) {
                            u.push(Lado::reto(fim, l.p[0]));
                        }
                        u.push(l);
                    }
                    Some(u) if perto(u.last().unwrap().p[3], l.p[0]) => u.push(l),
                    _ => saida.push(vec![l]),
                }
            }
            if let (true, Some(u)) = (fechado, saida.first_mut()) {
                let (inicio, fim) = (u[0].p[0], u.last().unwrap().p[3]);
                if !perto(inicio, fim) {
                    u.push(Lado::reto(fim, inicio));
                }
            }
            saida
        }).collect();
    }
    trocos
}

/// Os objetos que ficam na caixa; os que passam a margem são cortados por ela.
pub fn recortar(objetos: Vec<Objeto>, caixa: &Caixa) -> Vec<Objeto> {
    let mut saida = Vec::new();
    for o in objetos {
        let c = Caixa::de(o.aneis.iter().flatten().map(Vertice::p));
        let dentro = |p: Ponto| (0..2).all(|e| p[e] >= caixa.0[e] && p[e] <= caixa.0[e + 2]);
        if dentro([c.0[0], c.0[1]]) && dentro([c.0[2], c.0[3]]) {
            saida.push(o);
        } else if o.tipo == Tipo::Ponto || !c.toca(caixa) {
            continue;
        } else if o.tipo == Tipo::Linha {
            for a in &o.aneis {
                let trocos = cortar(vec![lados(a, false)], caixa, false);
                saida.extend(trocos.iter().map(|t| Objeto { aneis: vec![anel(t, false)], ..o.clone() }));
            }
        } else {
            // Um anel que fica todo de fora desaparece; se for o de fora da área, desaparece ela.
            let aneis: Vec<Anel> = o.aneis.iter().map(|a| {
                cortar(vec![lados(a, true)], caixa, true).first().map(|t| anel(t, true)).filter(|a| superficie(a) > 0.05).unwrap_or_default()
            }).collect();
            if !aneis[0].is_empty() {
                saida.push(Objeto { aneis: aneis.into_iter().filter(|a| !a.is_empty()).collect(), ..o });
            }
        }
    }
    saida
}

fn superficie(a: &[Vertice]) -> f64 {
    let p = crate::geometria::achatar(a);
    (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum::<f64>().abs() / 2.0
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::geometria::TRACO;

    const CAIXA: Caixa = Caixa([0.0, 0.0, 10.0, 10.0]);

    fn objeto(tipo: Tipo, v: &[(f64, f64, u8)]) -> Objeto {
        Objeto { codigo: "1".into(), tipo, aneis: vec![v.iter().map(|&(x, y, marca)| Vertice { x, y, marca }).collect()], angulo: 0.0 }
    }

    #[test]
    fn uma_linha_que_sai_e_volta_fica_em_duas() {
        let r = recortar(vec![objeto(Tipo::Linha, &[(5.0, 5.0, TRACO), (5.0, 15.0, 0), (8.0, 15.0, 0), (8.0, 5.0, TRACO)])], &CAIXA);
        assert_eq!(r.len(), 2);
        assert!(perto(r[0].aneis[0][1].p(), [5.0, 10.0]) && perto(r[1].aneis[0][0].p(), [8.0, 10.0]));
        assert_eq!([r[0].aneis[0][0].marca, r[0].aneis[0][1].marca, r[1].aneis[0][1].marca], [TRACO, 0, TRACO]);
    }

    #[test]
    fn uma_curva_cortada_segue_o_mesmo_caminho() {
        let v = [(2.0, 5.0, CURVA), (6.0, 1.0, 0), (12.0, 1.0, 0), (16.0, 5.0, 0)];
        let r = recortar(vec![objeto(Tipo::Linha, &v)], &CAIXA);
        let a = &r[0].aneis[0];
        assert!(r.len() == 1 && a.len() == 4 && a[0].curvo() && (a[3].x - 10.0).abs() < 1e-6);
        let inteira = v.map(|(x, y, _)| [x, y]);
        let meio = bezier(&[0, 1, 2, 3].map(|i| a[i].p()), 0.5);
        assert!((0..2000).any(|i| { let q = bezier(&inteira, i as f64 / 2000.0); (q[0] - meio[0]).hypot(q[1] - meio[1]) < 0.01 }));
    }

    #[test]
    fn uma_area_maior_do_que_a_caixa_fica_com_a_forma_dela() {
        let grande = [(-5.0, -5.0, 0), (15.0, -5.0, 0), (15.0, 15.0, 0), (-5.0, 15.0, 0)];
        // Com a origem dentro e com um canto só.
        for (v, superficie_certa) in [(grande, 100.0), ([(5.0, 5.0, 0), (15.0, 5.0, 0), (15.0, 15.0, 0), (5.0, 15.0, 0)], 25.0)] {
            let r = recortar(vec![objeto(Tipo::Area, &v)], &CAIXA);
            assert!(r.len() == 1 && (superficie(&r[0].aneis[0]) - superficie_certa).abs() < 1e-3, "{}", r.len());
        }
    }

    #[test]
    fn o_que_esta_dentro_nao_muda_e_o_que_esta_fora_desaparece() {
        let dentro = objeto(Tipo::Area, &[(1.0, 1.0, 0), (2.0, 1.0, 0), (2.0, 2.0, 0)]);
        let fora = [objeto(Tipo::Ponto, &[(11.0, 1.0, 0)]), objeto(Tipo::Linha, &[(11.0, 1.0, 0), (20.0, 2.0, 0)]),
            objeto(Tipo::Linha, &[(8.0, 13.0, 0), (13.0, 8.0, 0)])];
        let r = recortar([vec![dentro.clone()], fora.to_vec()].concat(), &CAIXA);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].aneis, dentro.aneis);
    }
}
