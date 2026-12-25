//! Desenho de uma só tinta, com um bit por subdivisão do píxel.
//!
//! Serve para experimentar muitas posições de um traço ou de um lado de uma área: o erro de cada píxel fica calculado de
//! antemão para as dezasseis maneiras de a tinta cobrir as suas quatro partes, e cada ensaio só soma o que lá está.

use crate::desenho::{faixas, fina, sobrepor, Figura, Forma, Janela, Tela, Tinta};
use crate::geometria::Ponto;
use crate::mapa::{escura, Mapa, Rgb};

/// Partes de cada lado do píxel.
pub(crate) const PARTES: usize = 2;
/// Um píxel muito errado conta sempre o mesmo.
const TETO: f32 = 160.0;

#[derive(Clone)]
pub(crate) struct Mascara {
    pub janela: Janela,
    palavras: usize,
    v: Vec<u64>,
    lixo: Vec<u64>,
}

impl Mascara {
    pub fn nova(janela: Janela) -> Self {
        let palavras = (janela.largura() * PARTES).div_ceil(64);
        Mascara { janela, palavras, v: vec![0; palavras * janela.altura() * PARTES], lixo: Vec::new() }
    }

    fn altura(&self) -> usize {
        self.janela.altura() * PARTES
    }

    pub fn limpar(&mut self) {
        self.v.fill(0);
    }

    /// Passa a ter o mesmo que outra com a mesma janela.
    pub fn copiar(&mut self, outra: &Mascara) {
        self.v.copy_from_slice(&outra.v);
    }

    /// As quatro partes de um píxel: as de cima nos dois primeiros bits, as de baixo nos seguintes.
    #[inline]
    fn pixel(&self, x: usize, y: usize) -> usize {
        let (k, b) = (x / 32, 2 * (x % 32));
        let i = 2 * y * self.palavras + k;
        ((self.v[i] >> b & 3) | (self.v[i + self.palavras] >> b & 3) << 2) as usize
    }

    /// Acrescenta uma forma ao que já está coberto.
    pub fn pintar(&mut self, forma: &Forma) {
        if !forma.caixa.toca(&self.janela.caixa()) {
            return;
        }
        let (janela, altura, palavras) = (self.janela, self.altura(), self.palavras);
        let largura = janela.largura() * PARTES;
        if let Figura::Poligono(aneis) = &forma.figura {
            // O interior acha-se à parte e junta-se depois, porque pode passar por cima do que já lá está.
            let p = |y: f64| fina(&janela, PARTES, [0.0, y])[1];
            let y0 = p(forma.caixa.0[1]).ceil().clamp(0.0, altura as f64) as usize;
            let y1 = (p(forma.caixa.0[3]).floor() + 1.0).clamp(0.0, altura as f64) as usize;
            if y0 >= y1 {
                return;
            }
            let mut lixo = std::mem::take(&mut self.lixo);
            lixo.clear();
            lixo.resize(palavras * altura, 0);
            for anel in aneis {
                for i in 0..anel.len() {
                    cruzar(&mut lixo, palavras, janela, anel[i], anel[(i + 1) % anel.len()]);
                }
            }
            for (a, b) in self.v[y0 * palavras..y1 * palavras].iter_mut().zip(&lixo[y0 * palavras..y1 * palavras]) {
                *a |= b;
            }
            self.lixo = lixo;
            return;
        }
        let v = &mut self.v;
        faixas(&forma.figura, |p| fina(&janela, PARTES, p), PARTES as f64, altura, &mut |y, de, ate| {
            let a = de.ceil().max(0.0) as usize;
            let b = ate.floor() + 1.0;
            if b <= 0.0 || a >= largura {
                return;
            }
            let b = (b as usize).min(largura);
            if a >= b {
                return;
            }
            let linha = &mut v[y * palavras..(y + 1) * palavras];
            let (p, q) = (a / 64, (b - 1) / 64);
            let (primeira, ultima) = (!0u64 << (a % 64), !0u64 >> (63 - (b - 1) % 64));
            if p == q {
                linha[p] |= primeira & ultima;
            } else {
                linha[p] |= primeira;
                linha[p + 1..q].fill(!0);
                linha[q] |= ultima;
            }
        });
    }

    /// Um lado do contorno de uma área: troca dentro por fora em tudo o que lhe fica à direita.
    pub fn lado(&mut self, a: Ponto, b: Ponto) {
        cruzar(&mut self.v, self.palavras, self.janela, a, b);
    }
}

#[inline]
fn cruzar(v: &mut [u64], palavras: usize, janela: Janela, a: Ponto, b: Ponto) {
    let (a, b) = (fina(&janela, PARTES, a), fina(&janela, PARTES, b));
    let (cima, baixo) = if a[1] < b[1] { (a, b) } else { (b, a) };
    let altura = (v.len() / palavras) as f64;
    let (de, ate) = (cima[1].ceil().max(0.0), baixo[1].ceil().min(altura));
    if de >= ate {
        return;
    }
    let largura = janela.largura() * PARTES;
    let declive = (baixo[0] - cima[0]) / (baixo[1] - cima[1]);
    for y in de as usize..ate as usize {
        let x = (cima[0] + declive * (y as f64 - cima[1])).ceil().max(0.0) as usize;
        if x >= largura {
            continue;
        }
        let linha = &mut v[y * palavras..(y + 1) * palavras];
        linha[x / 64] ^= !0u64 << (x % 64);
        linha[x / 64 + 1..].iter_mut().for_each(|p| *p ^= !0);
    }
}

/// O erro de cada píxel de uma janela para cada maneira de o cobrir com uma tinta. Só se calcula onde faz falta.
pub(crate) struct Tabela<'a> {
    mapa: &'a Mapa,
    /// O que o resto do mapa põe na janela.
    em_volta: Tela,
    tinta: Tinta,
    v: Vec<Option<[f32; 16]>>,
}

impl<'a> Tabela<'a> {
    pub fn nova(mapa: &'a Mapa, em_volta: Tela, tinta: Tinta) -> Self {
        let v = vec![None; em_volta.janela.pixeis()];
        Tabela { mapa, em_volta, tinta, v }
    }

    /// Como a tinta muda a cor de cada parte do píxel e o que lhe falta, sem ela, para ter a cor da imagem.
    /// None se o píxel não conta.
    #[inline]
    fn partes(&self, x: usize, y: usize) -> Option<([Rgb; 4], Rgb)> {
        let j = self.em_volta.janela;
        let (gx, gy) = (j.x0 + x as i32, j.y0 + y as i32);
        let mapa = self.mapa;
        let conta = mapa.conta(gx, gy);
        if !conta && !(escura(mapa.cores.de(self.tinta)) && mapa.sem_preto(gx, gy)) {
            return None;
        }
        let l = j.largura() * PARTES;
        let i = y * PARTES * l + x * PARTES;
        let v = &self.em_volta.v;
        let partes = [v[i], v[i + 1], v[i + l], v[i + l + 1]];
        let mut muda: [Rgb; 4] = [[0.0; 3]; 4];
        let mut resto = [0.0; 3];
        for i in 0..4 {
            let (antes, depois) = (mapa.cores.de(partes[i]), mapa.cores.de(sobrepor(partes[i], self.tinta)));
            for e in 0..3 {
                muda[i][e] = (depois[e] - antes[e]) * 0.25;
                resto[e] += antes[e] * 0.25;
            }
        }
        let alvo = mapa.alvo(gx, gy);
        Some((muda, if conta { [0, 1, 2].map(|e| resto[e] - alvo[e]) } else { [0.0; 3] }))
    }

    #[inline]
    fn um(muda: &[Rgb; 4], resto: &Rgb, m: usize) -> f32 {
        (0..3).map(|e| {
            let v = (0..4).filter(|i| m >> i & 1 != 0).fold(resto[e], |v, i| v + muda[i][e]);
            v.abs().min(TETO).powi(2)
        }).sum()
    }

    fn pixel(&mut self, x: usize, y: usize) -> &[f32; 16] {
        let i = y * self.em_volta.janela.largura() + x;
        if self.v[i].is_none() {
            let t = self.partes(x, y).map_or([0.0; 16], |(muda, resto)| std::array::from_fn(|m| Self::um(&muda, &resto, m)));
            self.v[i] = Some(t);
        }
        self.v[i].as_ref().unwrap()
    }

    /// O erro na janela toda.
    pub fn erro(&self, m: &Mascara) -> f64 {
        let j = self.em_volta.janela;
        let mut total = 0.0;
        for y in 0..j.altura() {
            let mut soma = 0.0f32;
            for x in 0..j.largura() {
                if let Some((muda, resto)) = self.partes(x, y) {
                    soma += Self::um(&muda, &resto, m.pixel(x, y));
                }
            }
            total += soma as f64;
        }
        total
    }

    /// Quanto sobe o erro ao passar de uma cobertura para outra.
    pub fn diferenca(&mut self, antes: &Mascara, depois: &Mascara) -> f64 {
        let (p, altura) = (antes.palavras, self.em_volta.janela.altura());
        let mut total = 0.0;
        for y in 0..altura {
            let faixa = 2 * y * p..(2 * y + 2) * p;
            let (a, d) = (&antes.v[faixa.clone()], &depois.v[faixa]);
            if a == d {
                continue;
            }
            for k in 0..p {
                let mut muda = (a[k] ^ d[k]) | (a[k + p] ^ d[k + p]);
                while muda != 0 {
                    let b = muda.trailing_zeros() as usize / 2;
                    muda &= !(3u64 << (2 * b));
                    let x = k * 32 + b;
                    if x >= antes.janela.largura() {
                        break;
                    }
                    let parte = |v: &[u64]| ((v[k] >> (2 * b) & 3) | (v[k + p] >> (2 * b) & 3) << 2) as usize;
                    let t = self.pixel(x, y);
                    total += (t[parte(d)] - t[parte(a)]) as f64;
                }
            }
        }
        total
    }

    /// O erro de um píxel com várias tintas, cada uma com a sua cobertura.
    fn de_varias(&self, tintas: &[Tinta], x: usize, y: usize, coberto: impl Fn(usize) -> usize) -> f32 {
        let j = self.em_volta.janela;
        let (gx, gy) = (j.x0 + x as i32, j.y0 + y as i32);
        if !self.mapa.conta(gx, gy) {
            return 0.0;
        }
        let l = j.largura() * PARTES;
        let i = y * PARTES * l + x * PARTES;
        let v = &self.em_volta.v;
        let mut partes = [v[i], v[i + 1], v[i + l], v[i + l + 1]];
        for (t, &tinta) in tintas.iter().enumerate() {
            let m = coberto(t);
            for (i, p) in partes.iter_mut().enumerate() {
                if m >> i & 1 != 0 {
                    *p = sobrepor(*p, tinta);
                }
            }
        }
        let alvo = self.mapa.alvo(gx, gy);
        let cores = partes.map(|p| self.mapa.cores.de(p));
        (0..3).map(|e| (cores.iter().map(|c| c[e]).sum::<f32>() * 0.25 - alvo[e]).abs().min(TETO).powi(2)).sum()
    }

    /// O erro na janela toda, com várias tintas.
    pub fn erro_de_varias(&self, tintas: &[Tinta], m: &[Mascara]) -> f64 {
        let j = self.em_volta.janela;
        (0..j.altura()).map(|y| (0..j.largura()).map(|x| self.de_varias(tintas, x, y, |t| m[t].pixel(x, y))).sum::<f32>() as f64).sum()
    }

    /// Quanto sobe o erro ao passar de umas coberturas para outras.
    pub fn diferenca_de_varias(&self, tintas: &[Tinta], antes: &[Mascara], depois: &[Mascara]) -> f64 {
        let (p, j) = (antes[0].palavras, self.em_volta.janela);
        let mut total = 0.0;
        for y in 0..j.altura() {
            for k in 0..p {
                let i = 2 * y * p + k;
                let mut muda = antes.iter().zip(depois).fold(0, |m, (a, d)| m | (a.v[i] ^ d.v[i]) | (a.v[i + p] ^ d.v[i + p]));
                while muda != 0 {
                    let b = muda.trailing_zeros() as usize / 2;
                    muda &= !(3u64 << (2 * b));
                    let x = k * 32 + b;
                    if x >= j.largura() {
                        break;
                    }
                    let erro = |m: &[Mascara]| self.de_varias(tintas, x, y, |t| m[t].pixel(x, y));
                    total += (erro(depois) - erro(antes)) as f64;
                }
            }
        }
        total
    }
}
