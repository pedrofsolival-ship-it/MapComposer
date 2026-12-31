//! Desenha os objetos com cada píxel dividido em partes iguais.
//!
//! Cada parte fica com a tinta que está por cima; as cores só entram no fim.

use crate::caneta;
use crate::geometria::*;
use crate::omap::Tipo;
use crate::simbolos::{Cor, Meio, Ponta, Simbolo, SimboloLinha, SimboloPonto};

/// Subdivisões de cada lado do píxel, por omissão.
pub const FINO: usize = 4;
/// O que se vê num sítio: em baixo, a prioridade da cor opaca de cima; em cima, um bit por cada
/// tinta transparente que lá passa, porque algumas imagens somam as tintas em vez de as taparem.
pub type Tinta = u16;
/// Onde não há nada desenhado.
pub const VAZIO: Tinta = 255;

/// O que fica com as duas tintas no mesmo sítio, seja qual for a ordem.
#[inline]
pub fn sobrepor(a: Tinta, b: Tinta) -> Tinta {
    (a & 255).min(b & 255) | ((a | b) & !255)
}

#[derive(Clone, Debug)]
pub enum Figura {
    Quadrilatero([Ponto; 4]),
    Disco(Ponto, f64),
    Coroa(Ponto, f64, f64),
    /// Anéis de um polígono; onde se sobrepõem, alternam entre dentro e fora.
    Poligono(Vec<Vec<Ponto>>),
}

#[derive(Clone, Debug)]
pub struct Forma {
    pub cor: Tinta,
    pub figura: Figura,
    pub caixa: Caixa,
}

impl Forma {
    pub(crate) fn nova(cor: Tinta, figura: Figura) -> Self {
        let caixa = match &figura {
            Figura::Quadrilatero(p) => Caixa::de(*p),
            Figura::Disco(c, r) | Figura::Coroa(c, r, _) => Caixa::de([*c]).alargar(*r),
            Figura::Poligono(aneis) => Caixa::de(aneis.iter().flatten().copied()),
        };
        Forma { cor, figura, caixa }
    }

    /// A mesma forma, k vezes maior e depois deslocada.
    pub fn ampliada(&self, k: f64, desvio: Ponto) -> Self {
        let p = |p: &Ponto| soma(vezes(*p, k), desvio);
        let figura = match &self.figura {
            Figura::Quadrilatero(q) => Figura::Quadrilatero([p(&q[0]), p(&q[1]), p(&q[2]), p(&q[3])]),
            Figura::Disco(c, r) => Figura::Disco(p(c), r * k),
            Figura::Coroa(c, fora, dentro) => Figura::Coroa(p(c), fora * k, dentro * k),
            Figura::Poligono(aneis) => Figura::Poligono(aneis.iter().map(|a| a.iter().map(p).collect()).collect()),
        };
        let [x0, y0, x1, y1] = self.caixa.0;
        let (a, b) = (p(&[x0, y0]), p(&[x1, y1]));
        Forma { cor: self.cor, figura, caixa: Caixa([a[0], a[1], b[0], b[1]]) }
    }
}

/// Retângulo de píxeis: de (x0, y0) até antes de (x1, y1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Janela {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Janela {
    /// Píxeis que a caixa toca, dentro da imagem; None se não sobrar nada.
    pub fn de(caixa: Caixa, largura: usize, altura: usize) -> Option<Self> {
        if caixa.vazia() {
            return None;
        }
        let c = caixa.0;
        let j = Janela {
            x0: (c[0] + 0.5).floor().max(0.0) as i32,
            y0: (c[1] + 0.5).floor().max(0.0) as i32,
            x1: (c[2] + 0.5).ceil().min(largura as f64) as i32,
            y1: (c[3] + 0.5).ceil().min(altura as f64) as i32,
        };
        (j.x1 > j.x0 && j.y1 > j.y0).then_some(j)
    }

    pub fn largura(&self) -> usize {
        (self.x1 - self.x0) as usize
    }

    pub fn altura(&self) -> usize {
        (self.y1 - self.y0) as usize
    }

    pub fn pixeis(&self) -> usize {
        self.largura() * self.altura()
    }

    /// A parte comum a duas janelas.
    pub fn comum(&self, outra: &Janela) -> Option<Janela> {
        let j = Janela { x0: self.x0.max(outra.x0), y0: self.y0.max(outra.y0), x1: self.x1.min(outra.x1), y1: self.y1.min(outra.y1) };
        (j.x1 > j.x0 && j.y1 > j.y0).then_some(j)
    }

    pub fn caixa(&self) -> Caixa {
        Caixa([self.x0 as f64 - 0.5, self.y0 as f64 - 0.5, self.x1 as f64 - 0.5, self.y1 as f64 - 0.5])
    }
}

/// Passa um ponto para subdivisões de uma janela: os centros ficam nos números inteiros.
#[inline]
pub(crate) fn fina(janela: &Janela, fino: usize, p: Ponto) -> Ponto {
    let f = fino as f64;
    [(p[0] - janela.x0 as f64 + 0.5) * f - 0.5, (p[1] - janela.y0 as f64 + 0.5) * f - 0.5]
}

/// O que uma figura, que não seja um polígono, cobre em cada linha: de onde até onde, em subdivisões.
pub(crate) fn faixas(figura: &Figura, fina: impl Fn(Ponto) -> Ponto, fino: f64, altura: usize, risca: &mut impl FnMut(usize, f64, f64)) {
    let linhas = |de: f64, ate: f64| (de.ceil().max(0.0) as usize)..((ate.floor() + 1.0).clamp(0.0, altura as f64) as usize);
    match figura {
        Figura::Quadrilatero(p) => {
            let q = p.map(&fina);
            let (de, ate) = q.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
            for y in linhas(de, ate) {
                let (mut a, mut b, v) = (f64::MAX, f64::MIN, y as f64);
                for i in 0..4 {
                    let (p, r) = (q[i], q[(i + 1) % 4]);
                    if (p[1] <= v) != (r[1] <= v) {
                        let x = p[0] + (r[0] - p[0]) * (v - p[1]) / (r[1] - p[1]);
                        a = a.min(x);
                        b = b.max(x);
                    }
                }
                if a < b {
                    risca(y, a, b.ceil() - 1.0); // a margem direita já não conta
                }
            }
        }
        Figura::Disco(c, r) => {
            let (c, r) = (fina(*c), r * fino);
            for y in linhas(c[1] - r, c[1] + r) {
                let m = (r * r - (y as f64 - c[1]).powi(2)).max(0.0).sqrt();
                risca(y, c[0] - m, c[0] + m);
            }
        }
        Figura::Coroa(c, fora, dentro) => {
            let (c, r, d) = (fina(*c), fora * fino, dentro * fino);
            for y in linhas(c[1] - r, c[1] + r) {
                let dy = (y as f64 - c[1]).powi(2);
                let m = (r * r - dy).max(0.0).sqrt();
                if dy >= d * d {
                    risca(y, c[0] - m, c[0] + m);
                } else {
                    let n = (d * d - dy).sqrt();
                    risca(y, c[0] - m, c[0] - n);
                    risca(y, c[0] + n, c[0] + m);
                }
            }
        }
        Figura::Poligono(_) => {}
    }
}

/// Tintas numa janela, por subdivisões de píxel.
#[derive(Clone)]
pub struct Tela {
    pub janela: Janela,
    /// Subdivisões de cada lado do píxel.
    pub fino: usize,
    pub v: Vec<Tinta>,
}

impl Tela {
    pub fn vazia(janela: Janela, fino: usize) -> Self {
        Tela { janela, fino, v: vec![VAZIO; janela.pixeis() * fino * fino] }
    }

    pub fn largura(&self) -> usize {
        self.janela.largura() * self.fino
    }

    pub fn altura(&self) -> usize {
        self.janela.altura() * self.fino
    }

    pub fn limpar(&mut self) {
        self.v.fill(VAZIO);
    }

    /// Passa um ponto para subdivisões: os centros ficam nos números inteiros.
    fn fina(&self, p: Ponto) -> Ponto {
        fina(&self.janela, self.fino, p)
    }

    #[inline]
    fn risca(&mut self, linha: usize, de: f64, ate: f64, cor: Tinta) {
        let largura = self.largura();
        let a = de.ceil().max(0.0) as usize;
        let b = ate.floor();
        if b < 0.0 || a >= largura {
            return;
        }
        let b = (b as usize + 1).min(largura);
        if a < b {
            for v in &mut self.v[linha * largura + a..linha * largura + b] {
                *v = sobrepor(*v, cor);
            }
        }
    }

    pub fn pintar(&mut self, forma: &Forma) {
        if !forma.caixa.toca(&self.janela.caixa()) {
            return;
        }
        match &forma.figura {
            Figura::Poligono(aneis) => self.poligono(aneis, forma.cor, forma.caixa),
            figura => {
                let (janela, fino, altura) = (self.janela, self.fino, self.altura());
                faixas(figura, |p| fina(&janela, fino, p), fino as f64, altura, &mut |y, a, b| self.risca(y, a, b, forma.cor));
            }
        }
    }

    fn poligono(&mut self, aneis: &[Vec<Ponto>], cor: Tinta, caixa: Caixa) {
        let (largura, altura) = (self.largura(), self.altura());
        let (a, b) = (self.fina([caixa.0[0], caixa.0[1]]), self.fina([caixa.0[2], caixa.0[3]]));
        let limite = |v: f64, maximo: usize| v.clamp(0.0, maximo as f64) as usize;
        let (x0, x1) = (limite(a[0].ceil(), largura), limite(b[0].floor() + 1.0, largura));
        let (y0, y1) = (limite(a[1].ceil(), altura), limite(b[1].floor() + 1.0, altura));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        // Em cada linha, assinala-se onde o contorno a cruza; entre dois cruzamentos está-se dentro.
        let passo = x1 - x0 + 1;
        let mut cruza = vec![0u8; passo * (y1 - y0)];
        for anel in aneis {
            let mut p = match anel.last() {
                Some(p) => self.fina(*p),
                None => continue,
            };
            for r in anel {
                let r = self.fina(*r);
                let (cima, baixo) = if p[1] < r[1] { (p, r) } else { (r, p) };
                let (de, ate) = (cima[1].ceil().max(y0 as f64), baixo[1].ceil().min(y1 as f64));
                if de < ate {
                    let declive = (baixo[0] - cima[0]) / (baixo[1] - cima[1]);
                    for y in de as usize..ate as usize {
                        let x = (cima[0] + declive * (y as f64 - cima[1])).ceil();
                        cruza[(y - y0) * passo + (x - x0 as f64).clamp(0.0, (x1 - x0) as f64) as usize] ^= 1;
                    }
                }
                p = r;
            }
        }
        for y in y0..y1 {
            let linha = &mut self.v[y * largura + x0..y * largura + x1];
            let mut dentro = 0;
            for (v, c) in linha.iter_mut().zip(&cruza[(y - y0) * passo..]) {
                dentro ^= c;
                if dentro != 0 {
                    *v = sobrepor(*v, cor);
                }
            }
        }
    }

    /// Junta outra tela com a mesma janela.
    pub fn juntar(&mut self, outra: &Tela) {
        debug_assert_eq!(self.janela, outra.janela);
        for (a, b) in self.v.iter_mut().zip(&outra.v) {
            *a = sobrepor(*a, *b);
        }
    }
}

/// Transforma os objetos em formas, com os símbolos na escala da imagem.
#[derive(Clone, Copy, Debug)]
pub struct Desenhador {
    /// Píxeis por milésimo de milímetro.
    pub k: f64,
    /// Se não for zero, a largura de cada traço é um múltiplo inteiro desta medida, em píxeis.
    ///
    /// Alguns programas desenham com o dobro da resolução, com penas de largura inteira, e reduzem
    /// depois a imagem a metade.
    pub grao: f64,
    /// Se verdadeiro, os pontos ficam em nós dessa grelha e os traços têm as margens que a pena do Windows lhes dá.
    pub inteiro: bool,
    /// Se não for zero, os traços com esta largura ou mais, em nós da grelha, engrossam e estreitam com a direção como
    /// os da pena do Windows, mesmo com os pontos fora dos nós.
    pub pena: i32,
    /// Prioridades das tintas transparentes, a partir do primeiro bit; VAZIO nas que não se usam.
    pub transparentes: [u8; 8],
}

impl Desenhador {
    pub fn novo(ppp: f64) -> Self {
        Desenhador { k: ppp / 25400.0, grao: 0.0, inteiro: false, pena: 0, transparentes: [VAZIO as u8; 8] }
    }

    /// O nó da grelha mais próximo: as coordenadas inteiras do desenho com que a imagem foi feita.
    pub fn no(&self, p: Ponto) -> Ponto {
        if !self.inteiro {
            return p;
        }
        p.map(|v| (((v + 0.5) / self.grao - 0.5 + 0.5).floor() + 0.5) * self.grao - 0.5)
    }

    /// O centro de um círculo: na grelha fica entre quatro partes do píxel, porque o diâmetro é um número par delas.
    fn centro(&self, p: Ponto) -> Ponto {
        if !self.inteiro {
            return p;
        }
        p.map(|v| ((v + 0.5) / self.grao).floor() * self.grao - 0.5)
    }

    pub fn tinta(&self, prioridade: u8) -> Tinta {
        match self.transparentes.iter().position(|&t| t == prioridade) {
            Some(i) if prioridade as Tinta != VAZIO => VAZIO | 256 << i,
            _ => prioridade as Tinta,
        }
    }

    /// A tinta sem as transparentes que a cor opaca tapa.
    pub fn visivel(&self, t: Tinta) -> Tinta {
        (0..8).filter(|&i| t & 256 << i != 0 && (self.transparentes[i] as Tinta) < t & 255).fold(t & 255, |v, i| v | 256 << i)
    }

    pub fn objeto(&self, s: &Simbolo, tipo: Tipo, aneis: &[Anel], angulo: f64) -> Vec<Forma> {
        let mut saida = Vec::new();
        if tipo == Tipo::Ponto {
            if let Simbolo::Ponto(p) = s {
                self.ponto(p, aneis[0][0].p(), angulo, &mut saida);
            }
            return saida;
        }
        // Os vértices e as pegas das curvas vão para os nós antes de as curvas se dividirem em segmentos.
        let nos: Vec<Anel>;
        let aneis = if self.inteiro {
            nos = aneis.iter().map(|a| a.iter().map(|v| Vertice::em(self.no(v.p()), v.marca)).collect()).collect();
            &nos[..]
        } else {
            aneis
        };
        let partes: Vec<Parte> = aneis.iter().filter(|a| !a.is_empty()).map(|a| {
            let mut pontos = achatar(a);
            let fechado = tipo == Tipo::Area || volta_ao_inicio(a);
            if tipo == Tipo::Area {
                pontos.push(pontos[0]);
            }
            Parte { divisoes: divisoes(a), pontos, fechado }
        }).collect();
        self.partes(s, &partes, angulo, &mut saida);
        saida
    }

    fn partes(&self, s: &Simbolo, partes: &[Parte], angulo: f64, saida: &mut Vec<Forma>) {
        match s {
            Simbolo::Ponto(p) => {
                if let Some(c) = partes.first().and_then(|p| p.pontos.first()) {
                    self.ponto(p, *c, angulo, saida);
                }
            }
            Simbolo::Linha(l) => partes.iter().for_each(|p| self.linha(l, p, saida)),
            Simbolo::Area(a) => {
                if let Some(cor) = a.cor {
                    let aneis: Vec<Vec<Ponto>> = partes.iter().map(|p| p.pontos.clone()).collect();
                    if !aneis.is_empty() {
                        saida.push(Forma::nova(self.tinta(cor), Figura::Poligono(aneis)));
                    }
                }
            }
            Simbolo::Composto(simbolos) => simbolos.iter().for_each(|s| self.partes(s, partes, angulo, saida)),
            Simbolo::Outro => {}
        }
    }

    pub(crate) fn ponto(&self, s: &SimboloPonto, centro: Ponto, angulo: f64, saida: &mut Vec<Forma>) {
        if let Some(cor) = s.cor.filter(|_| s.raio > 0.0) {
            saida.push(Forma::nova(self.tinta(cor), Figura::Disco(self.centro(centro), s.raio * self.k)));
        }
        if let Some(cor) = s.cor_da_borda.filter(|_| s.borda > 0.0) {
            saida.push(Forma::nova(self.tinta(cor), Figura::Coroa(self.centro(centro), (s.raio + s.borda) * self.k, s.raio * self.k)));
        }
        let (seno, cosseno) = angulo.sin_cos();
        for (simbolo, tracos) in &s.elementos {
            let partes: Vec<Parte> = tracos.iter().map(|t| Parte {
                pontos: t.pontos.iter().map(|p| soma(centro, vezes([p[0] * cosseno - p[1] * seno, p[0] * seno + p[1] * cosseno], self.k))).collect(),
                fechado: t.fechado,
                divisoes: Vec::new(),
            }).collect();
            self.partes(simbolo, &partes, angulo, saida);
        }
    }

    fn linha(&self, s: &SimboloLinha, parte: &Parte, saida: &mut Vec<Forma>) {
        let caminho = Caminho::novo(&parte.pontos);
        if caminho.pontos.len() < 2 {
            return;
        }
        let largura = s.largura * self.k;
        let tracos = match s.tracejado {
            Some(t) => caminho.tracejar(t.traco * self.k, t.falha * self.k, t.meias_pontas, &parte.divisoes),
            None => Vec::new(),
        };
        let desenhar = |pontos: &[Ponto], fechado: bool, saida: &mut Vec<Forma>| {
            self.traco(s.cor, pontos, largura, fechado, s.ponta, s.uniao_redonda, saida);
            for &(cor, largura, desvio) in &s.bordas {
                self.traco(cor, &deslocar(pontos, desvio * self.k), largura * self.k, false, Ponta::Reta, false, saida);
            }
        };
        if s.tracejado.is_some() {
            tracos.iter().for_each(|t| {
                let mut t = t.clone();
                let n = t.len();
                if n > 0 {
                    (t[0], t[n - 1]) = (self.no(t[0]), self.no(t[n - 1]));
                }
                desenhar(&t, false, saida)
            });
        } else {
            desenhar(&parte.pontos, parte.fechado, saida);
        }
        if let Some(meio) = &s.meio {
            let lugares = match s.tracejado {
                // Numa linha tracejada, há um a meio de cada traço.
                Some(t) => caminho.divisao(t.traco * self.k, t.falha * self.k, t.meias_pontas, &parte.divisoes).into_iter().map(|(a, b)| (a + b) / 2.0).collect(),
                None => self.lugares(meio, caminho.total(), &parte.divisoes),
            };
            for d in lugares {
                let (p, u) = caminho.em(d);
                self.ponto(&meio.ponto, p, u[1].atan2(u[0]), saida);
            }
        }
        if let Some(ponto) = &s.no_traco {
            for &d in &parte.divisoes {
                let (p, u) = caminho.em(d);
                self.ponto(ponto, p, u[1].atan2(u[0]), saida);
            }
        }
        for (ponta, d) in s.pontas.iter().zip([0.0, caminho.total()]) {
            if let Some(ponto) = ponta {
                let (p, u) = caminho.em(d);
                self.ponto(ponto, p, u[1].atan2(u[0]), saida);
            }
        }
    }

    /// Um só dos símbolos repetidos ao longo de uma linha, num ponto dela em que a direção é u.
    pub(crate) fn meio_em(&self, meio: &Meio, p: Ponto, u: Ponto) -> Vec<Forma> {
        let mut saida = Vec::new();
        self.ponto(&meio.ponto, p, u[1].atan2(u[0]), &mut saida);
        saida
    }

    /// Distâncias, desde o início da linha, a que ficam os símbolos repetidos.
    fn lugares(&self, meio: &Meio, total: f64, divisoes: &[f64]) -> Vec<f64> {
        let (fim, passo) = (meio.fim * self.k, meio.passo * self.k);
        if fim <= 0.0 {
            let n = (total / passo).round().max(1.0);
            return (0..=n as usize).map(|j| total * j as f64 / n).collect();
        }
        // Regra do OCAD, medida num mapa exportado por ele: entre dois pontos de traço ficam tantos símbolos quantos
        // os que lá cabem, a meio intervalo de cada ponto de traço; e a linha tem sempre pelo menos um, no troço
        // mais comprido.
        let limites: Vec<f64> = [0.0].into_iter().chain(divisoes.iter().copied()).chain([total]).collect();
        let ultimo = limites.len() - 2;
        let no_troco = |i: usize, sempre: bool| {
            let pontas = [i == 0, i == ultimo].map(|ponta| if ponta { fim } else { passo / 2.0 });
            let de = limites[i];
            posicoes(limites[i + 1] - de, pontas, passo, sempre).into_iter().map(move |d| de + d)
        };
        let saida: Vec<f64> = (0..=ultimo).flat_map(|i| no_troco(i, false)).collect();
        if !saida.is_empty() || !meio.sempre {
            return saida;
        }
        let comprido = |i: usize| limites[i + 1] - limites[i];
        (0..=ultimo).max_by(|&i, &j| comprido(i).total_cmp(&comprido(j))).map(|i| no_troco(i, true).collect()).unwrap_or_default()
    }

    #[allow(clippy::too_many_arguments)]
    fn traco(&self, cor: Cor, pontos: &[Ponto], largura: f64, fechado: bool, ponta: Ponta, redonda: bool, saida: &mut Vec<Forma>) {
        let Some(cor) = cor.filter(|_| largura > 0.0) else { return };
        let largura = if self.grao > 0.0 { (largura / self.grao).round().max(1.0) * self.grao } else { largura };
        if self.inteiro {
            return self.traco_inteiro(self.tinta(cor), pontos, largura, fechado, ponta, redonda, saida);
        }
        let mut p: Vec<Ponto> = Vec::with_capacity(pontos.len());
        for &q in pontos {
            if p.last().is_none_or(|a| norma(menos(q, *a)) > 0.5 * self.k) {
                p.push(q);
            }
        }
        if p.len() < 2 {
            return;
        }
        let fechado = fechado && p.len() > 2 && norma(menos(p[0], p[p.len() - 1])) < self.k;
        if fechado {
            p.pop();
        }
        let n = p.len();
        let segmentos = if fechado { n } else { n - 1 };
        let meia = largura / 2.0;
        let u: Vec<Ponto> = (0..segmentos).map(|i| unitario(menos(p[(i + 1) % n], p[i]))).collect();
        let pena = if self.grao > 0.0 { (largura / self.grao).round() as i32 } else { 0 };
        let meias: Vec<f64> = u.iter().map(|&u| {
            if self.pena == 0 || pena < self.pena {
                return meia;
            }
            let v = caneta::vetor(pena, u, false).map(f64::from);
            (u[0] * v[1] - u[1] * v[0]).abs() * self.grao / 2.0
        }).collect();
        for i in 0..segmentos {
            let meia = meias[i];
            let (mut a, mut b) = (p[i], p[(i + 1) % n]);
            if ponta == Ponta::Quadrada && !fechado {
                if i == 0 {
                    a = menos(a, vezes(u[i], meia));
                }
                if i == segmentos - 1 {
                    b = soma(b, vezes(u[i], meia));
                }
            }
            let l = [-u[i][1] * meia, u[i][0] * meia];
            saida.push(Forma::nova(self.tinta(cor), Figura::Quadrilatero([soma(a, l), soma(b, l), menos(b, l), menos(a, l)])));
        }
        for i in 0..segmentos {
            let j = if i + 1 < segmentos { i + 1 } else if fechado { 0 } else { break };
            let (q, a, b) = (p[(i + 1) % n], u[i], u[j]);
            let meia = (meias[i] + meias[j]) / 2.0;
            // Entre dois segmentos quase alinhados, a falha não chega a uma subdivisão.
            if norma(menos(a, b)) * meia * (FINO as f64) < 0.15 {
                continue;
            }
            if redonda {
                saida.push(Forma::nova(self.tinta(cor), Figura::Disco(q, meia)));
                continue;
            }
            if escalar(a, b) < -0.7 {
                continue; // nos ângulos muito agudos, o bico é cortado
            }
            let lado = if a[0] * b[1] - a[1] * b[0] > 0.0 { -meia } else { meia };
            let (l1, l2) = ([-a[1] * lado, a[0] * lado], [-b[1] * lado, b[0] * lado]);
            let s = soma(l1, l2);
            let bico = vezes(s, 2.0 * meia * meia / escalar(s, s).max(1e-9));
            saida.push(Forma::nova(self.tinta(cor), Figura::Quadrilatero([q, soma(q, l1), soma(q, bico), soma(q, l2)])));
        }
        if ponta == Ponta::Redonda && !fechado {
            saida.push(Forma::nova(self.tinta(cor), Figura::Disco(p[0], meia)));
            saida.push(Forma::nova(self.tinta(cor), Figura::Disco(p[n - 1], meia)));
        }
    }

    /// Um traço com os pontos nos nós da grelha e as margens que a pena do Windows lhe dá.
    #[allow(clippy::too_many_arguments)]
    fn traco_inteiro(&self, cor: Tinta, pontos: &[Ponto], largura: f64, fechado: bool, ponta: Ponta, redonda: bool, saida: &mut Vec<Forma>) {
        let mut p: Vec<Ponto> = Vec::with_capacity(pontos.len());
        for &q in pontos {
            if p.last().is_none_or(|a| norma(menos(q, *a)) > 0.1 * self.grao) {
                p.push(q);
            }
        }
        if p.len() < 2 {
            return;
        }
        let fechado = fechado && p.len() > 2 && norma(menos(p[0], p[p.len() - 1])) < 0.1 * self.grao;
        if fechado {
            p.pop();
        }
        let pena = (largura / self.grao).round() as i32;
        let meio = |v: [i32; 2]| v.map(|v| v as f64 * self.grao / 2.0);
        let n = p.len();
        let segmentos = if fechado { n } else { n - 1 };
        let u: Vec<Ponto> = (0..segmentos).map(|i| unitario(menos(p[(i + 1) % n], p[i]))).collect();
        // Um segmento de uma curva quase nunca acaba em nós da grelha; um lado direito acaba sempre.
        let em_no = |q: Ponto| norma(menos(q, self.no(q))) < 0.02 * self.grao;
        let l: Vec<Ponto> = (0..segmentos).map(|i| {
            let curva = !(em_no(p[i]) && em_no(p[(i + 1) % n]));
            meio(caneta::vetor(pena, u[i], curva))
        }).collect();
        for i in 0..segmentos {
            let (mut a, mut b) = (p[i], p[(i + 1) % n]);
            if ponta == Ponta::Quadrada && !fechado {
                if i == 0 {
                    a = self.no(menos(a, vezes(u[i], largura / 2.0)));
                }
                if i == segmentos - 1 {
                    b = self.no(soma(b, vezes(u[i], largura / 2.0)));
                }
            }
            saida.push(Forma::nova(cor, Figura::Quadrilatero([soma(a, l[i]), soma(b, l[i]), menos(b, l[i]), menos(a, l[i])])));
        }
        let roda = || caneta::roda(pena).into_iter().map(meio).collect::<Vec<Ponto>>();
        let pena_em = |q: Ponto, roda: &[Ponto]| Forma::nova(cor, Figura::Poligono(vec![roda.iter().map(|&v| soma(q, v)).collect()]));
        let mut feita = None;
        for i in 0..segmentos {
            let j = if i + 1 < segmentos { i + 1 } else if fechado { 0 } else { break };
            let (q, a, b) = (p[(i + 1) % n], u[i], u[j]);
            if l[i] == l[j] && escalar(a, b) > 0.0 {
                continue;
            }
            if redonda {
                saida.push(pena_em(q, feita.get_or_insert_with(roda)));
                continue;
            }
            let lado = if a[0] * b[1] - a[1] * b[0] > 0.0 { -1.0 } else { 1.0 };
            let (l1, l2) = (vezes(l[i], lado), vezes(l[j], lado));
            // O bico é onde se cruzam as margens de fora dos dois segmentos.
            let cruz = a[0] * b[1] - a[1] * b[0];
            let mut volta = vec![q, soma(q, l1)];
            if escalar(a, b) >= -0.7 && cruz.abs() > 1e-6 {
                let d = menos(l2, l1);
                let t = (d[0] * b[1] - d[1] * b[0]) / cruz;
                if t > 0.0 {
                    volta.push(soma(soma(q, l1), vezes(a, t.min(2.0 * largura))));
                }
            }
            volta.push(soma(q, l2));
            saida.push(Forma::nova(cor, Figura::Poligono(vec![volta])));
        }
        if ponta == Ponta::Redonda && !fechado {
            let roda = feita.unwrap_or_else(roda);
            saida.push(pena_em(p[0], &roda));
            saida.push(pena_em(p[n - 1], &roda));
        }
    }
}

struct Parte {
    pontos: Vec<Ponto>,
    fechado: bool,
    divisoes: Vec<f64>,
}

/// Distâncias, desde o início da linha, dos pontos de traço.
fn divisoes(anel: &[Vertice]) -> Vec<f64> {
    if anel.iter().all(|v| v.marca & TRACO == 0) {
        return Vec::new();
    }
    let (mut saida, mut s) = (Vec::new(), 0.0);
    let lista = lados(anel, false);
    for (i, &v) in lista.iter().enumerate() {
        if anel[v].marca & TRACO != 0 && i > 0 {
            saida.push(s);
        }
        s += comprimento_do_lado(anel, v);
    }
    saida
}

/// A linha com um ponto de traço à distância dada do início.
pub fn com_ponto_de_traco(anel: &[Vertice], distancia: f64) -> Anel {
    let mut s = 0.0;
    for v in lados(anel, false) {
        let c = comprimento_do_lado(anel, v);
        if s + c > distancia {
            if distancia - s < 0.5 && v > 0 {
                let mut novo = anel.to_vec();
                novo[v].marca |= TRACO;
                return novo;
            }
            let t = if anel[v].curvo() {
                let p = curva_em(anel, v);
                let q: Vec<Ponto> = (0..=64).map(|i| bezier(&p, i as f64 / 64.0)).collect();
                Caminho::novo(&q).fracao((distancia - s).max(0.0)) / 64.0
            } else {
                (distancia - s) / c
            };
            return crate::conferir::com_marca(anel, v, t.clamp(0.02, 0.98));
        }
        s += c;
    }
    anel.to_vec()
}

/// Comprimento do lado que começa em v, medido como é desenhado.
pub fn comprimento_do_lado(anel: &[Vertice], v: usize) -> f64 {
    let fim = anel[(v + 1) % anel.len()].p();
    if !anel[v].curvo() {
        return norma(menos(fim, anel[v].p()));
    }
    let p = curva_em(anel, v);
    let mut lado = [anel[v], anel[(v + 1) % anel.len()], anel[(v + 2) % anel.len()], Vertice::em(p[3], 0)].to_vec();
    lado[1].marca = 0;
    lado[2].marca = 0;
    achatar(&lado).windows(2).map(|w| norma(menos(w[1], w[0]))).sum()
}

/// Onde ficam os símbolos ao longo de um troço, dada a distância das pontas dele ao primeiro e ao último.
pub fn posicoes(comprimento: f64, pontas: [f64; 2], passo: f64, sempre: bool) -> Vec<f64> {
    if comprimento <= 0.0 {
        return Vec::new();
    }
    let fora = pontas[0] + pontas[1];
    let cabem = (comprimento - fora).max(0.0) / passo;
    let (baixo, alto) = (cabem.floor(), cabem.ceil());
    let erro = |k: f64| (comprimento - k * passo - fora).abs();
    let n = if erro(baixo) < erro(alto) { baixo } else { alto };
    if !(sempre || alto > 0.0 || comprimento > fora - passo / 2.0) {
        return Vec::new();
    }
    let escala = comprimento / (n * passo + fora);
    (0..=n as usize).map(|i| (pontas[0] + i as f64 * passo) * escala).collect()
}

/// O mesmo que `posicoes`, sem guardar a lista e sem obrigar a haver um.
pub(crate) fn lugares_entre(comprimento: f64, pontas: [f64; 2], passo: f64) -> impl Iterator<Item = f64> {
    let fora = pontas[0] + pontas[1];
    let cabem = (comprimento - fora).max(0.0) / passo;
    // Entre dois números igualmente bons, o maior.
    let n = (cabem + 0.5).floor();
    let quantos = if cabem > 0.0 || comprimento > fora - passo / 2.0 { n + 1.0 } else { 0.0 };
    let escala = comprimento / (n * passo + fora);
    (0..quantos as usize).map(move |i| (pontas[0] + i as f64 * passo) * escala)
}

/// Uma linha sem curvas, percorrida pela distância ao início.
pub(crate) struct Caminho<'a> {
    pontos: &'a [Ponto],
    s: Vec<f64>,
}

impl<'a> Caminho<'a> {
    pub fn novo(pontos: &'a [Ponto]) -> Self {
        let mut s = vec![0.0];
        for w in pontos.windows(2) {
            s.push(s[s.len() - 1] + norma(menos(w[1], w[0])));
        }
        Caminho { pontos, s }
    }

    pub fn total(&self) -> f64 {
        self.s[self.s.len() - 1]
    }

    /// Ponto e direção à distância d do início.
    pub fn em(&self, d: f64) -> (Ponto, Ponto) {
        let i = self.s.partition_point(|&s| s <= d).clamp(1, self.pontos.len() - 1) - 1;
        let v = menos(self.pontos[i + 1], self.pontos[i]);
        let u = unitario(v);
        (soma(self.pontos[i], vezes(u, d - self.s[i])), u)
    }

    /// Em que lado fica o ponto à distância d do início, e em que parte dele.
    pub fn fracao(&self, d: f64) -> f64 {
        let i = self.s.partition_point(|&s| s <= d).clamp(1, self.s.len() - 1) - 1;
        i as f64 + (d - self.s[i]) / (self.s[i + 1] - self.s[i]).max(1e-9)
    }

    /// Onde começa e acaba cada traço de uma linha tracejada. `pontos` são as distâncias dos pontos de traço: em cada um
    /// há sempre o meio de um traço, e entre dois deles as falhas repartem-se por igual.
    fn divisao(&self, traco: f64, falha: f64, meias_pontas: bool, pontos: &[f64]) -> Vec<(f64, f64)> {
        let total = self.total();
        let limites: Vec<f64> = [0.0].into_iter().chain(pontos.iter().copied()).chain([total]).collect();
        let mut saida: Vec<(f64, f64)> = Vec::new();
        for (i, l) in limites.windows(2).enumerate() {
            let comprimento = l[1] - l[0];
            let (antes, depois) = (i > 0 || meias_pontas, i + 2 < limites.len() || meias_pontas);
            let meias = (f64::from(antes) + f64::from(depois)) * traco / 2.0;
            let falhas = if pontos.is_empty() { falhas_em(comprimento, traco, falha, meias_pontas) } else { ((comprimento - traco + meias) / (traco + falha)).round().max(0.0) };
            let inicio = if antes { traco / 2.0 } else { 0.0 };
            let natural = falhas * (traco + falha) + traco - meias;
            let escala = if natural > 0.0 { comprimento / natural } else { 1.0 };
            for j in 0..=falhas as usize {
                let a = l[0] + (j as f64 * (traco + falha) - inicio).max(0.0) * escala;
                let b = if j as f64 == falhas { l[1] } else { l[0] + (j as f64 * (traco + falha) + traco - inicio) * escala };
                match saida.last_mut() {
                    // A outra metade do traço que está no ponto.
                    Some(u) if i > 0 && j == 0 => u.1 = b,
                    _ => saida.push((a, b)),
                }
            }
        }
        saida
    }

    fn tracejar(&self, traco: f64, falha: f64, meias_pontas: bool, pontos: &[f64]) -> Vec<Vec<Ponto>> {
        self.divisao(traco, falha, meias_pontas, pontos).into_iter().map(|(a, b)| {
            let meio = self.pontos.iter().zip(&self.s).filter(|(_, &s)| a < s && s < b).map(|(p, _)| *p);
            std::iter::once(self.em(a).0).chain(meio).chain([self.em(b).0]).collect()
        }).collect()
    }
}

/// Quantas falhas tem uma linha tracejada com este comprimento, pela regra do OCAD.
pub fn falhas_em(comprimento: f64, traco: f64, falha: f64, meias_pontas: bool) -> f64 {
    ((comprimento + falha) / (traco + falha) - if meias_pontas { falha / (traco + falha) } else { 1.0 }).round().max(0.0)
}

/// A linha deslocada d para o lado.
fn deslocar(p: &[Ponto], d: f64) -> Vec<Ponto> {
    let normais: Vec<Ponto> = p.windows(2).map(|w| unitario(menos(w[1], w[0]))).map(|u| [-u[1], u[0]]).collect();
    let ultima = normais.len() - 1;
    (0..p.len()).map(|i| {
        if i == 0 || i > ultima {
            return soma(p[i], vezes(normais[i.min(ultima)], d));
        }
        let m = unitario(soma(normais[i - 1], normais[i]));
        soma(p[i], vezes(m, d / escalar(m, normais[i]).max(0.4)))
    }).collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn janela(l: i32) -> Janela {
        Janela { x0: 0, y0: 0, x1: l, y1: l }
    }

    fn partes(f: &[Forma]) -> f64 {
        let mut t = Tela::vazia(janela(60), FINO);
        f.iter().for_each(|f| t.pintar(f));
        t.v.iter().filter(|&&v| v != VAZIO).count() as f64 / (FINO * FINO) as f64
    }

    #[test]
    fn num_ponto_de_traco_ha_o_meio_de_um_traco() {
        let caminho = Caminho::novo(&[[0.0, 0.0], [60.0, 0.0]]);
        // De 10 a 30 há dois meios traços e a falha entre eles; os dois pontos a 30 e 38 fazem um traço mais comprido.
        let d = caminho.divisao(16.0, 4.0, false, &[10.0, 30.0]);
        assert_eq!(d.len(), 3, "{d:?}");
        assert!((d[0].1 - 18.0).abs() < 1e-9 && (d[1].0 - 22.0).abs() < 1e-9, "{d:?}");
        let d = caminho.divisao(16.0, 4.0, false, &[30.0, 38.0]);
        assert!(d.len() == 3 && d[1].1 - d[1].0 > 22.0, "{d:?}");
    }

    #[test]
    fn os_lugares_entre_pontos_de_traco_sao_os_do_ocad() {
        for pontas in [[5.0, 5.0], [2.4, 5.0], [2.4, 2.4]] {
            for comprimento in [0.1, 3.0, 5.1, 9.0, 14.9, 15.0, 15.1, 40.0, 127.3] {
                let certos = posicoes(comprimento, pontas, 10.0, false);
                let feitos: Vec<f64> = lugares_entre(comprimento, pontas, 10.0).collect();
                assert_eq!(feitos.len(), certos.len(), "{comprimento} {pontas:?}");
                assert!(feitos.iter().zip(&certos).all(|(a, b)| (a - b).abs() < 1e-9), "{feitos:?} {certos:?}");
            }
        }
    }

    #[test]
    fn os_tracos_das_pontas_podem_ter_metade() {
        let caminho = Caminho::novo(&[[0.0, 0.0], [45.0, 0.0]]);
        let xs = |meias| caminho.tracejar(20.0, 2.5, meias, &[]).iter().map(|t| [t[0][0], t[t.len() - 1][0]]).collect::<Vec<_>>();
        assert_eq!(xs(true), [[0.0, 10.0], [12.5, 32.5], [35.0, 45.0]]);
        let inteiros = xs(false);
        assert_eq!(inteiros.len(), 2);
        assert!((inteiros[0][1] - 45.0 * 20.0 / 42.5).abs() < 1e-9);
    }

    #[test]
    fn as_formas_ficam_com_a_area_certa() {
        let q = Forma::nova(3, Figura::Quadrilatero([[10.3, 10.1], [40.2, 14.6], [37.0, 41.3], [8.1, 38.8]]));
        let p = Forma::nova(3, Figura::Poligono(vec![vec![[10.3, 10.1], [40.2, 14.6], [37.0, 41.3], [8.1, 38.8]]]));
        let area = 0.5 * ((40.2 - 8.1) * (38.8 - 14.6) - (14.6 - 38.8) * (8.1 - 40.2)
            + (37.0f64 - 10.3) * (38.8 - 10.1) - (41.3 - 10.1) * (8.1 - 10.3)).abs();
        assert!((partes(std::slice::from_ref(&q)) - partes(std::slice::from_ref(&p))).abs() < 0.2);
        assert!((partes(&[q]) - 811.0).abs() < 60.0, "{area}");
        let r = 12.3;
        assert!((partes(&[Forma::nova(1, Figura::Disco([30.2, 29.7], r))]) - std::f64::consts::PI * r * r).abs() < 2.0);
        let coroa = Forma::nova(1, Figura::Coroa([30.2, 29.7], r, 6.0));
        assert!((partes(&[coroa]) - std::f64::consts::PI * (r * r - 36.0)).abs() < 2.0);
    }

    #[test]
    fn os_buracos_ficam_vazios_e_a_janela_corta() {
        let fora = vec![[-100.0, -100.0], [100.0, -100.0], [100.0, 100.0], [-100.0, 100.0]];
        let dentro = vec![[9.5, 9.5], [19.5, 9.5], [19.5, 19.5], [9.5, 19.5]];
        assert_eq!(partes(&[Forma::nova(1, Figura::Poligono(vec![fora, dentro]))]), 3500.0);
    }

    #[test]
    fn um_traco_tem_a_largura_e_a_quina_certas() {
        let d = Desenhador { k: 1.0, ..Desenhador::novo(300.0) };
        let mut f = Vec::new();
        d.traco(Some(2), &[[9.5, 9.5], [39.5, 9.5], [39.5, 39.5]], 4.0, false, Ponta::Reta, false, &mut f);
        assert!((partes(&f) - (32.0 * 4.0 + 28.0 * 4.0)).abs() < 1.0, "{}", partes(&f));
    }

    #[test]
    fn os_simbolos_repetidos_seguem_a_regra_do_ocad() {
        assert_eq!(posicoes(7.5, [1.875; 2], 3.75, false), [1.875, 5.625]);
        assert!(posicoes(1.0, [1.875; 2], 3.75, false).is_empty());
        assert_eq!(posicoes(1.0, [1.875; 2], 3.75, true).len(), 1);
        // Riscos de escarpas (a cada 0,75 mm) medidos num mapa feito no OCAD: entre dois pontos de traço, entre duas
        // pontas e da ponta a um ponto de traço.
        let certo = |a: &[f64], b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.05);
        assert!(certo(&posicoes(3.30, [0.375; 2], 0.75, false), &[0.42, 1.24, 2.07, 2.89]));
        assert!(certo(&posicoes(2.90, [0.18; 2], 0.75, false), &[0.19, 1.02, 1.86, 2.69]));
        assert!(certo(&posicoes(2.49, [0.18, 0.375], 0.75, false), &[0.17, 0.83, 1.50, 2.16]));
        assert!(posicoes(0.34, [0.375; 2], 0.75, false).is_empty());
    }
}
