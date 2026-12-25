//! Anéis de vértices com as marcas do formato OMAP.

/// O vértice começa uma curva de Bézier: os dois seguintes são os pontos de controlo.
pub const CURVA: u8 = 1;
/// Ponto de traço: divide a contagem dos símbolos ao longo de uma linha.
pub const TRACO: u8 = 32;
const PASSOS: usize = 8;

pub type Ponto = [f64; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertice {
    pub x: f64,
    pub y: f64,
    pub marca: u8,
}

pub type Anel = Vec<Vertice>;

impl Vertice {
    pub fn novo(x: f64, y: f64) -> Self {
        Vertice { x, y, marca: 0 }
    }

    pub fn em(p: Ponto, marca: u8) -> Self {
        Vertice { x: p[0], y: p[1], marca }
    }

    pub fn p(&self) -> Ponto {
        [self.x, self.y]
    }

    pub fn curvo(&self) -> bool {
        self.marca & CURVA != 0
    }
}

pub fn soma(a: Ponto, b: Ponto) -> Ponto {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn menos(a: Ponto, b: Ponto) -> Ponto {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn vezes(a: Ponto, k: f64) -> Ponto {
    [a[0] * k, a[1] * k]
}

pub fn escalar(a: Ponto, b: Ponto) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn norma(a: Ponto) -> f64 {
    a[0].hypot(a[1])
}

pub fn unitario(a: Ponto) -> Ponto {
    vezes(a, 1.0 / norma(a).max(1e-9))
}

/// Ponto da curva de Bézier no parâmetro t.
pub fn bezier(p: &[Ponto; 4], t: f64) -> Ponto {
    let s = 1.0 - t;
    let c = [s * s * s, 3.0 * t * s * s, 3.0 * t * t * s, t * t * t];
    [0, 1].map(|e| (0..4).map(|i| c[i] * p[i][e]).sum())
}

/// Índice do vértice onde começa cada lado; num anel aberto, o último vértice não começa nenhum.
pub fn lados(anel: &[Vertice], fechado: bool) -> Vec<usize> {
    let fim = if fechado { anel.len() } else { anel.len().saturating_sub(1) };
    let (mut saida, mut i) = (Vec::new(), 0);
    while i < fim {
        saida.push(i);
        i += if anel[i].curvo() { 3 } else { 1 };
    }
    saida
}

/// Índices dos vértices, sem os pontos de controlo das curvas.
pub fn vertices(anel: &[Vertice]) -> Vec<usize> {
    lados(anel, true)
}

/// Os quatro pontos da curva que começa em v.
pub fn curva_em(anel: &[Vertice], v: usize) -> [Ponto; 4] {
    [0, 1, 2, 3].map(|d| anel[(v + d) % anel.len()].p())
}

/// Converte as curvas em segmentos, sem repetir o primeiro ponto nos anéis fechados.
pub fn achatar(anel: &[Vertice]) -> Vec<Ponto> {
    let mut saida = Vec::with_capacity(anel.len() * 3);
    for v in vertices(anel) {
        saida.push(anel[v].p());
        if anel[v].curvo() {
            let p = curva_em(anel, v);
            saida.extend((1..PASSOS).map(|i| bezier(&p, i as f64 / PASSOS as f64)));
        }
    }
    saida
}

/// Quanto se vira, em graus, para passar de uma direção para a outra.
pub fn viragem(u: Ponto, v: Ponto) -> f64 {
    (u[0] * v[1] - u[1] * v[0]).atan2(escalar(u, v)).to_degrees()
}

/// A linha percorrida ao contrário.
pub fn invertida(anel: &[Vertice]) -> Anel {
    let mut saida: Anel = anel.iter().rev().map(|v| Vertice { marca: v.marca & !CURVA, ..*v }).collect();
    for v in lados(anel, false).into_iter().filter(|&v| anel[v].curvo()) {
        saida[anel.len() - 1 - (v + 3)].marca |= CURVA;
    }
    saida
}

/// Uma curva pequena com as pegas para trás ou mais compridas do que ela: dá um nó em vez de uma curva.
pub fn embaracada([a, b, c, d]: [Ponto; 4], mm: f64) -> bool {
    let corda = menos(d, a);
    let (u, comprida) = (unitario(corda), norma(corda));
    let [sai, meio, chega] = [menos(b, a), menos(c, b), menos(d, c)];
    let total = norma(sai) + norma(meio) + norma(chega);
    total < 0.9 * mm && (total > 1.5 * comprida + 0.5 || escalar(sai, u) < -0.5 || escalar(chega, u) < -0.5)
}

/// Quantas curvas embaraçadas tem um anel e, se for uma linha, quantas vezes volta para trás num lado curto. Um lado
/// de um ou dois píxeis não conta: não se vê, e é assim que um ponto de traço fica mesmo na ponta da linha.
pub fn embaracos(anel: &[Vertice], linha: bool, mm: f64) -> usize {
    let lista = lados(anel, !linha);
    let fim = |v: usize| (v + if anel[v].curvo() { 3 } else { 1 }) % anel.len();
    let curvas = lista.iter().filter(|&&v| anel[v].curvo() && embaracada(curva_em(anel, v), mm)).count();
    let voltas = lista.windows(2).filter(|w| {
        let [a, b, c] = [w[0], w[1], fim(w[1])].map(|v| anel[v].p());
        let (u, v) = (menos(b, a), menos(c, b));
        linha && (0.08 * mm..0.3 * mm).contains(&norma(u).min(norma(v))) && escalar(u, v) < -0.5 * norma(u) * norma(v)
    }).count();
    curvas + voltas
}

/// Comprimento, em mm, do maior laço que não faz parte de uma linha.
const LACO: f64 = 1.2;

/// Os pontos de uma linha que ficam sem os laços: os sítios em que ela dá uma volta curta e regressa quase ao mesmo ponto.
pub fn sem_lacos(p: &[Ponto], mm: f64) -> Vec<usize> {
    let (mut ficam, mut k) = (Vec::new(), 0);
    while k < p.len() {
        ficam.push(k);
        let (mut andado, mut segue) = (0.0, k + 1);
        for j in k + 1..p.len() {
            andado += norma(menos(p[j], p[j - 1]));
            if andado > LACO * mm {
                break;
            }
            if andado > 3.0 * norma(menos(p[j], p[k])) + 0.1 * mm {
                segue = j + 1;
            }
        }
        k = segue;
    }
    ficam
}

/// Distância de um ponto a um segmento.
pub fn ao_segmento(p: Ponto, a: Ponto, b: Ponto) -> f64 {
    let (d, e) = (menos(b, a), menos(p, a));
    let t = (escalar(e, d) / escalar(d, d).max(1e-9)).clamp(0.0, 1.0);
    norma(menos(e, vezes(d, t)))
}

/// A linha aberta com menos lados direitos que não se afasta dos pontos mais do que a tolerância.
pub fn poligonal(p: &[Ponto], tolerancia: f64) -> Vec<Ponto> {
    let ultimo = p.len() - 1;
    let longe = (1..ultimo).map(|k| (ao_segmento(p[k], p[0], p[ultimo]), k)).max_by(|x, y| x.0.total_cmp(&y.0));
    match longe.filter(|l| l.0 > tolerancia) {
        Some((_, k)) => [&poligonal(&p[..=k], tolerancia)[..], &poligonal(&p[k..], tolerancia)[1..]].concat(),
        None => vec![p[0], p[ultimo]],
    }
}

/// Verdadeiro se a linha acabar onde começa.
pub fn volta_ao_inicio(anel: &[Vertice]) -> bool {
    anel.len() > 3 && norma(menos(anel[0].p(), anel[anel.len() - 1].p())) < 1e-3
}

/// Caixa (x0, y0, x1, y1) de um conjunto de pontos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caixa(pub [f64; 4]);

impl Caixa {
    pub const VAZIA: Caixa = Caixa([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY]);

    pub fn de(pontos: impl IntoIterator<Item = Ponto>) -> Self {
        pontos.into_iter().fold(Self::VAZIA, |c, p| c.com(p))
    }

    pub fn com(self, p: Ponto) -> Self {
        let c = self.0;
        Caixa([c[0].min(p[0]), c[1].min(p[1]), c[2].max(p[0]), c[3].max(p[1])])
    }

    pub fn unir(self, o: Self) -> Self {
        let (a, b) = (self.0, o.0);
        Caixa([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
    }

    pub fn alargar(self, d: f64) -> Self {
        let c = self.0;
        Caixa([c[0] - d, c[1] - d, c[2] + d, c[3] + d])
    }

    pub fn toca(&self, o: &Self) -> bool {
        let (a, b) = (self.0, o.0);
        a[0] <= b[2] && a[1] <= b[3] && a[2] >= b[0] && a[3] >= b[1]
    }

    pub fn vazia(&self) -> bool {
        self.0[0] > self.0[2] || self.0[1] > self.0[3]
    }

    pub fn tamanho(&self) -> f64 {
        (self.0[2] - self.0[0]).max(0.0) * (self.0[3] - self.0[1]).max(0.0)
    }

    pub fn centro(&self) -> Ponto {
        [(self.0[0] + self.0[2]) / 2.0, (self.0[1] + self.0[3]) / 2.0]
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn um_laco_no_meio_da_linha_desaparece() {
        let p = [[0.0, 0.0], [20.0, 0.0], [22.0, 5.0], [22.5, 6.0], [22.0, 6.5], [20.0, 0.5], [40.0, 0.0], [40.0, 30.0]];
        assert_eq!(sem_lacos(&p, 19.5), [0, 1, 6, 7]);
        assert_eq!(sem_lacos(&p[..2], 19.5), [0, 1]);
    }

    #[test]
    fn uma_linha_em_u_guarda_as_pontas() {
        let u = [[0.0, 10.0], [0.0, 0.0], [20.0, 0.3], [40.0, 0.0], [40.0, 50.0], [20.0, 50.0]];
        assert_eq!(poligonal(&u, 0.5), [u[0], u[1], u[3], u[4], u[5]]);
        assert_eq!(poligonal(&u[..2], 0.5), u[..2]);
    }

    #[test]
    fn inverter_duas_vezes_da_a_mesma_linha() {
        let mut a: Anel = [[0.0, 0.0], [1.0, 2.0], [3.0, 2.0], [4.0, 0.0], [9.0, 0.0]].map(|p| Vertice::em(p, 0)).to_vec();
        a[0].marca = CURVA;
        a[3].marca = TRACO;
        let b = invertida(&a);
        assert_eq!(b.iter().map(|v| (v.x, v.marca)).collect::<Vec<_>>(), [(9.0, 0), (4.0, CURVA | TRACO), (3.0, 0), (1.0, 0), (0.0, 0)]);
        assert_eq!(invertida(&b), a);
    }

    #[test]
    fn a_curva_do_ultimo_lado_fecha_no_primeiro_vertice() {
        let anel = [Vertice::novo(0.0, 0.0), Vertice::em([10.0, 0.0], CURVA), Vertice::novo(10.0, 8.0), Vertice::novo(0.0, 8.0)];
        let p = achatar(&anel);
        assert_eq!(p.len(), 9);
        assert!((p[5][0] - 5.0).abs() < 1e-9 && (p[5][1] - 6.0).abs() < 1e-9);
        assert_eq!(vertices(&anel), [0, 1]);
    }
}
