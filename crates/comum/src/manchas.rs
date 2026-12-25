//! Operações sobre imagens de sim ou não: distâncias, manchas ligadas, contornos e eixos de traços.

use std::collections::HashMap;

use rayon::prelude::*;

use crate::desenho::Janela;
use crate::geometria::{Caixa, Ponto};

/// Um valor por píxel, linha a linha.
#[derive(Clone, Debug, PartialEq)]
pub struct Grelha<T> {
    pub largura: usize,
    pub altura: usize,
    pub v: Vec<T>,
}

pub type Mascara = Grelha<bool>;

/// Um grupo de píxeis ligados.
#[derive(Clone, Debug)]
pub struct Mancha {
    /// O número que os píxeis dela têm na grelha das etiquetas.
    pub etiqueta: u32,
    pub janela: Janela,
    pub area: usize,
    pub centro: Ponto,
}

const LONGE: f32 = 1e12;

impl<T: Copy + Send + Sync> Grelha<T> {
    pub fn nova(largura: usize, altura: usize, valor: T) -> Self {
        Grelha { largura, altura, v: vec![valor; largura * altura] }
    }

    pub fn de<U: Send>(&self, f: impl Fn(T) -> U + Sync) -> Grelha<U> {
        Grelha { largura: self.largura, altura: self.altura, v: self.v.par_iter().map(|&t| f(t)).collect() }
    }

    /// Combina duas grelhas do mesmo tamanho.
    pub fn com<U: Copy + Sync, V: Send>(&self, outra: &Grelha<U>, f: impl Fn(T, U) -> V + Sync) -> Grelha<V> {
        debug_assert_eq!(self.v.len(), outra.v.len());
        Grelha { largura: self.largura, altura: self.altura, v: self.v.par_iter().zip(&outra.v).map(|(&a, &b)| f(a, b)).collect() }
    }

    pub fn em(&self, x: i32, y: i32) -> Option<T> {
        (x >= 0 && y >= 0 && (x as usize) < self.largura && (y as usize) < self.altura).then(|| self.v[y as usize * self.largura + x as usize])
    }

    /// O valor no píxel mais próximo do ponto, mesmo que ele fique fora da imagem.
    pub fn perto(&self, p: Ponto) -> T {
        let x = p[0].round().clamp(0.0, self.largura as f64 - 1.0) as usize;
        let y = p[1].round().clamp(0.0, self.altura as f64 - 1.0) as usize;
        self.v[y * self.largura + x]
    }

    pub fn por(&mut self, x: i32, y: i32, valor: T) {
        if x >= 0 && y >= 0 && (x as usize) < self.largura && (y as usize) < self.altura {
            self.v[y as usize * self.largura + x as usize] = valor;
        }
    }

    pub fn janela(&self) -> Janela {
        Janela { x0: 0, y0: 0, x1: self.largura as i32, y1: self.altura as i32 }
    }

    pub fn recortar(&self, j: Janela) -> Self {
        let v = (j.y0..j.y1).flat_map(|y| {
            let inicio = y as usize * self.largura;
            self.v[inicio + j.x0 as usize..inicio + j.x1 as usize].iter().copied()
        }).collect();
        Grelha { largura: j.largura(), altura: j.altura(), v }
    }

    /// Dá a cada píxel da máscara o valor do píxel mais próximo que esteja fora dela.
    pub fn preencher(&self, mascara: &Mascara) -> Self {
        let (_, origem) = mascara.distancias();
        Grelha { largura: self.largura, altura: self.altura, v: origem.par_iter().map(|&k| self.v[k as usize]).collect() }
    }

    /// Com as linhas no lugar das colunas.
    pub fn transposta(&self) -> Self {
        let (l, a) = (self.largura, self.altura);
        let mut v = Vec::with_capacity(l * a);
        for x in 0..l {
            v.extend((0..a).map(|y| self.v[y * l + x]));
        }
        Grelha { largura: a, altura: l, v }
    }
}

impl Grelha<f32> {
    /// Média num quadrado com cerca de `raio` píxeis para cada lado.
    pub fn media(&self, raio: f64) -> Self {
        let r = raio.round().max(0.0) as usize;
        let linhas = |g: &Self| {
            let mut saida = g.clone();
            saida.v.par_chunks_mut(g.largura).zip(g.v.par_chunks(g.largura)).for_each(|(saida, linha)| {
                let mut somas = Vec::with_capacity(linha.len() + 1);
                somas.push(0.0f64);
                linha.iter().for_each(|&v| somas.push(somas[somas.len() - 1] + v as f64));
                for (x, s) in saida.iter_mut().enumerate() {
                    let (a, b) = (x.saturating_sub(r), (x + r + 1).min(linha.len()));
                    *s = ((somas[b] - somas[a]) / (b - a) as f64) as f32;
                }
            });
            saida
        };
        linhas(&linhas(self).transposta()).transposta()
    }

    /// O valor num ponto qualquer, entre os quatro píxeis à volta.
    pub fn valor(&self, p: Ponto) -> f32 {
        let x = p[0].clamp(0.0, self.largura as f64 - 1.001);
        let y = p[1].clamp(0.0, self.altura as f64 - 1.001);
        let (i, j) = (x as usize, y as usize);
        let (u, w) = ((x - i as f64) as f32, (y - j as f64) as f32);
        let em = |i: usize, j: usize| self.v[j.min(self.altura - 1) * self.largura + i.min(self.largura - 1)];
        (em(i, j) * (1.0 - u) + em(i + 1, j) * u) * (1.0 - w) + (em(i, j + 1) * (1.0 - u) + em(i + 1, j + 1) * u) * w
    }
}

impl Mascara {
    /// Os troços verticais com pelo menos n píxeis.
    pub fn abrir_vertical(&self, n: usize) -> Self {
        let mut colunas = self.transposta();
        colunas.v.par_chunks_mut(self.altura).for_each(|c| {
            let mut inicio = 0;
            for y in 0..=c.len() {
                if y == c.len() || !c[y] {
                    if y - inicio < n {
                        c[inicio..y].fill(false);
                    }
                    inicio = y + 1;
                }
            }
        });
        colunas.transposta()
    }

    pub fn conta(&self) -> usize {
        self.v.par_iter().filter(|&&b| b).count()
    }

    pub fn nao(&self) -> Self {
        self.de(|b| !b)
    }

    pub fn e(&self, outra: &Self) -> Self {
        self.com(outra, |a, b| a && b)
    }

    pub fn ou(&self, outra: &Self) -> Self {
        self.com(outra, |a, b| a || b)
    }

    pub fn menos(&self, outra: &Self) -> Self {
        self.com(outra, |a, b| a && !b)
    }

    /// Quadrado da distância de cada píxel da máscara ao mais próximo de fora dela, e qual ele é.
    ///
    /// A margem da imagem não conta como fora. Sem nenhum píxel de fora, a distância é enorme.
    pub fn distancias(&self) -> (Grelha<f32>, Vec<u32>) {
        let (l, a) = (self.largura, self.altura);
        // Primeiro ao longo de cada linha, depois juntam-se as linhas em cada coluna.
        let mut linhas = Grelha::nova(l, a, (LONGE, 0u32));
        linhas.v.par_chunks_mut(l).zip(self.v.par_chunks(l)).enumerate().for_each(|(y, (saida, entrada))| {
            let mut ultimo: Option<usize> = None;
            for x in 0..l {
                if !entrada[x] {
                    ultimo = Some(x);
                }
                if let Some(u) = ultimo {
                    saida[x] = (((x - u) as f32).powi(2), (y * l + u) as u32);
                }
            }
            ultimo = None;
            for x in (0..l).rev() {
                if !entrada[x] {
                    ultimo = Some(x);
                }
                if let Some(u) = ultimo {
                    let d = ((u - x) as f32).powi(2);
                    if d < saida[x].0 {
                        saida[x] = (d, (y * l + u) as u32);
                    }
                }
            }
        });
        let mut colunas = linhas.transposta();
        colunas.v.par_chunks_mut(a).for_each(envolver);
        let juntas = colunas.transposta();
        (juntas.de(|(d, _)| d), juntas.v.par_iter().map(|p| p.1).collect())
    }

    /// Distância de cada píxel da máscara ao mais próximo de fora dela.
    pub fn distancia(&self) -> Grelha<f32> {
        self.distancias().0.de(f32::sqrt)
    }

    /// Os píxeis a não mais do que r da máscara.
    pub fn dilatar(&self, r: f64) -> Self {
        let q = (r * r) as f32 + 1e-3;
        self.por_ladrilhos(r, |m| m.nao().distancias().0.de(|d| d <= q))
    }

    /// Os píxeis da máscara a mais do que r de fora dela.
    pub fn erodir(&self, r: f64) -> Self {
        let q = (r * r) as f32 + 1e-3;
        self.por_ladrilhos(r, |m| m.distancias().0.de(|d| d > q))
    }

    /// Faz uma operação que só depende dos píxeis até à distância r, parte a parte. As partes todas
    /// cheias ou todas vazias, que são quase todas, ficam como estão.
    fn por_ladrilhos(&self, r: f64, fazer: impl Fn(&Self) -> Self + Sync) -> Self {
        const LADO: usize = 256;
        let (l, a, margem) = (self.largura, self.altura, r.max(0.0).ceil() as usize + 1);
        let mut saida = Grelha::nova(l, a, false);
        saida.v.par_chunks_mut(l * LADO).enumerate().for_each(|(k, faixa)| {
            let (y0, y1) = (k * LADO, ((k + 1) * LADO).min(a));
            for x0 in (0..l).step_by(LADO) {
                let x1 = (x0 + LADO).min(l);
                let j = Janela {
                    x0: x0.saturating_sub(margem) as i32, y0: y0.saturating_sub(margem) as i32,
                    x1: (x1 + margem).min(l) as i32, y1: (y1 + margem).min(a) as i32,
                };
                let parte = self.recortar(j);
                let primeiro = parte.v[0];
                let igual = parte.v.iter().all(|&v| v == primeiro);
                let feita = if igual { parte } else { fazer(&parte) };
                for y in y0..y1 {
                    let de = (y - j.y0 as usize) * feita.largura + x0 - j.x0 as usize;
                    faixa[(y - y0) * l + x0..(y - y0) * l + x1].copy_from_slice(&feita.v[de..de + x1 - x0]);
                }
            }
        });
        saida
    }

    /// A parte da máscara em que cabe um disco de raio r.
    pub fn abrir(&self, r: f64) -> Self {
        self.erodir(r).dilatar(r).e(self)
    }

    pub fn fechar(&self, r: f64) -> Self {
        self.dilatar(r).erodir(r).ou(self)
    }

    /// Manchas de píxeis ligados pelos lados ou, com `cantos`, também pelos cantos.
    pub fn manchas(&self, cantos: bool) -> (Grelha<u32>, Vec<Mancha>) {
        let (l, a) = (self.largura, self.altura);
        // Troços seguidos de cada linha, unidos aos da linha de cima em que tocam.
        let mut trocos: Vec<(usize, usize, usize)> = Vec::new();
        let mut inicio_da_linha = Vec::with_capacity(a + 1);
        for y in 0..a {
            inicio_da_linha.push(trocos.len());
            let linha = &self.v[y * l..(y + 1) * l];
            let mut x = 0;
            while x < l {
                if linha[x] {
                    let x0 = x;
                    while x < l && linha[x] {
                        x += 1;
                    }
                    trocos.push((y, x0, x));
                } else {
                    x += 1;
                }
            }
        }
        inicio_da_linha.push(trocos.len());
        let mut pai: Vec<u32> = (0..trocos.len() as u32).collect();
        fn raiz(pai: &mut [u32], mut k: u32) -> u32 {
            while pai[k as usize] != k {
                pai[k as usize] = pai[pai[k as usize] as usize];
                k = pai[k as usize];
            }
            k
        }
        let folga = usize::from(cantos);
        for y in 1..a {
            let (mut i, fim_i) = (inicio_da_linha[y - 1], inicio_da_linha[y]);
            for k in inicio_da_linha[y]..inicio_da_linha[y + 1] {
                let (_, x0, x1) = trocos[k];
                while i < fim_i && trocos[i].2 + folga <= x0 {
                    i += 1;
                }
                let mut m = i;
                while m < fim_i && trocos[m].1 < x1 + folga {
                    let (p, q) = (raiz(&mut pai, m as u32), raiz(&mut pai, k as u32));
                    pai[p.max(q) as usize] = p.min(q);
                    m += 1;
                }
            }
        }
        let mut etiquetas = Grelha::nova(l, a, 0u32);
        let mut numero = vec![0u32; trocos.len()];
        let mut manchas: Vec<Mancha> = Vec::new();
        for (k, &(y, x0, x1)) in trocos.iter().enumerate() {
            let r = raiz(&mut pai, k as u32) as usize;
            if numero[r] == 0 {
                numero[r] = manchas.len() as u32 + 1;
                manchas.push(Mancha { etiqueta: numero[r], janela: Janela { x0: x0 as i32, y0: y as i32, x1: x1 as i32, y1: y as i32 + 1 }, area: 0, centro: [0.0; 2] });
            }
            let m = &mut manchas[numero[r] as usize - 1];
            let j = &mut m.janela;
            *j = Janela { x0: j.x0.min(x0 as i32), y0: j.y0, x1: j.x1.max(x1 as i32), y1: y as i32 + 1 };
            m.area += x1 - x0;
            m.centro[0] += (x0 + x1 - 1) as f64 * (x1 - x0) as f64 / 2.0;
            m.centro[1] += (y * (x1 - x0)) as f64;
            etiquetas.v[y * l + x0..y * l + x1].fill(numero[r]);
        }
        manchas.iter_mut().for_each(|m| m.centro = m.centro.map(|c| c / m.area as f64));
        (etiquetas, manchas)
    }

    /// Só as manchas que servem.
    pub fn so_manchas(&self, cantos: bool, serve: impl Fn(&Mancha) -> bool) -> Self {
        let (etiquetas, manchas) = self.manchas(cantos);
        let boas: Vec<bool> = std::iter::once(false).chain(manchas.iter().map(serve)).collect();
        etiquetas.de(|e| boas[e as usize])
    }

    /// Tapa os buracos, que são as partes de fora que não chegam à margem, se servirem.
    pub fn tapar(&self, serve: impl Fn(&Mancha) -> bool) -> Self {
        let (l, a) = (self.largura as i32, self.altura as i32);
        let buracos = self.nao().so_manchas(false, |m| {
            let j = m.janela;
            j.x0 > 0 && j.y0 > 0 && j.x1 < l && j.y1 < a && serve(m)
        });
        self.ou(&buracos)
    }

    /// Acrescenta os píxeis de `dentro` até à distância r, dos mais próximos para os mais distantes, sem juntar o
    /// que está separado: entre duas partes fica sempre uma linha por preencher.
    pub fn engrossar(&self, dentro: &Self, r: f64) -> Self {
        let distancia = self.nao().distancias().0;
        let mut faltam: Vec<usize> = (0..self.v.len()).filter(|&k| !self.v[k] && dentro.v[k] && f64::from(distancia.v[k]) <= r * r + 1e-3).collect();
        faltam.sort_by(|&a, &b| distancia.v[a].total_cmp(&distancia.v[b]));
        let mut saida = self.clone();
        loop {
            let antes = faltam.len();
            faltam.retain(|&k| {
                let (x, y) = ((k % self.largura) as i32, (k / self.largura) as i32);
                let vazio = [(0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1)].map(|(i, j)| saida.em(x + i, y + j) != Some(true));
                // Um só grupo de vizinhos cheios, com uma só parte vazia à volta: não junta nem fecha nada.
                let grupos = [0, 2, 4, 6].into_iter().filter(|&i| vazio[i] && !(vazio[i + 1] && vazio[(i + 2) % 8])).count();
                saida.v[k] = grupos == 1;
                !saida.v[k]
            });
            if faltam.len() == antes {
                return saida;
            }
        }
    }

    /// Reduz os traços a linhas com um píxel de espessura.
    ///
    /// O método de Zhang e Suen dá linhas mais limpas, mas apaga traços inclinados com dois píxeis de
    /// largura. Nesses sítios fica o resultado do de Guo e Hall.
    pub fn esqueleto(&self) -> Self {
        let limpo = self.adelgacar(|p, vez| {
            let n = p.iter().filter(|&&b| b).count();
            let grupos = (0..8).filter(|&i| !p[i] && p[(i + 1) % 8]).count();
            let (c, e, b, d) = (p[0], p[6], p[4], p[2]);
            (2..=6).contains(&n) && grupos == 1
                && if vez == 0 { !(c && d && b) && !(d && b && e) } else { !(c && d && e) && !(c && b && e) }
        });
        let inteiro = self.adelgacar(|p, vez| {
            let grupos = [0, 2, 4, 6].iter().filter(|&&i| !p[i] && (p[i + 1] || p[(i + 2) % 8])).count();
            let pares = |de: usize| (0..4).filter(|i| p[(2 * i + de) % 8] || p[(2 * i + de + 1) % 8]).count();
            let i = if vez == 0 { 4 } else { 0 };
            grupos == 1 && (2..=3).contains(&pares(7).min(pares(0))) && !((p[i] || p[i + 1] || !p[(i + 3) % 8]) && p[(i + 2) % 8])
        });
        // Perdeu-se um traço onde o outro resultado tem um que está mais longe do que a espessura.
        let raio = self.distancias().0;
        let perdidos = inteiro.com(&limpo.dilatar(3.0), |i, l| i && !l);
        if !perdidos.v.contains(&true) {
            return limpo;
        }
        let (longe, origem) = limpo.nao().distancias();
        let mut sem = perdidos;
        sem.v.par_iter_mut().enumerate().filter(|(_, p)| **p).for_each(|(k, p)| {
            let r = if longe.v[k] < LONGE { raio.v[origem[k] as usize].sqrt() } else { 0.0 };
            *p = longe.v[k].sqrt() > 1.6 * r + 2.0;
        });
        let sitios = sem.so_manchas(true, |m| m.area >= 4).dilatar(5.0);
        inteiro.e(&sitios).ou(&limpo.menos(&sitios))
    }

    /// Tira os píxeis da orla que o critério indicar, em duas vezes alternadas, até não sair nenhum.
    fn adelgacar(&self, sai: impl Fn([bool; 8], usize) -> bool + Sync) -> Self {
        let (l, a) = (self.largura + 2, self.altura + 2);
        let mut v = vec![false; l * a];
        for y in 0..self.altura {
            v[(y + 1) * l + 1..(y + 2) * l - 1].copy_from_slice(&self.v[y * self.largura..(y + 1) * self.largura]);
        }
        let volta = [-(l as isize), 1 - l as isize, 1, 1 + l as isize, l as isize, l as isize - 1, -1, -(l as isize) - 1];
        let mut activos: Vec<usize> = (0..v.len()).filter(|&k| v[k]).collect();
        loop {
            let mut mudou = false;
            for vez in 0..2 {
                let tirar: Vec<usize> = activos.par_iter().copied().filter(|&k| sai(volta.map(|d| v[(k as isize + d) as usize]), vez)).collect();
                mudou |= !tirar.is_empty();
                tirar.into_iter().for_each(|k| v[k] = false);
                activos.retain(|&k| v[k]);
            }
            if !mudou {
                break;
            }
        }
        // Nos degraus ficam dois píxeis onde basta um.
        for &k in &activos {
            let p = volta.map(|d| v[(k as isize + d) as usize]);
            for i in [0, 2, 4, 6] {
                let (r, s) = ((i + 2) % 8, (i + 4) % 8);
                // Um canto entre dois vizinhos já ligados pela diagonal.
                if v[k] && p[i] && p[r] && !p[(i + 5) % 8] && !p[s] && !p[(i + 6) % 8] {
                    v[k] = false;
                }
            }
        }
        let mut saida = Grelha::nova(self.largura, self.altura, false);
        for y in 0..self.altura {
            saida.v[y * self.largura..(y + 1) * self.largura].copy_from_slice(&v[(y + 1) * l + 1..(y + 2) * l - 1]);
        }
        saida
    }

    /// Caminhos do esqueleto entre pontas e cruzamentos.
    pub fn caminhos(&self) -> Vec<Vec<[i32; 2]>> {
        const VOLTA: [[i32; 2]; 8] = [[0, -1], [1, 0], [0, 1], [-1, 0], [1, -1], [1, 1], [-1, 1], [-1, -1]];
        let vizinhos = |p: [i32; 2]| -> Vec<[i32; 2]> {
            let todos: Vec<[i32; 2]> = VOLTA.iter().map(|d| [p[0] + d[0], p[1] + d[1]]).filter(|q| self.em(q[0], q[1]) == Some(true)).collect();
            let retos: Vec<[i32; 2]> = todos.iter().copied().filter(|q| q[0] == p[0] || q[1] == p[1]).collect();
            // Uma diagonal já ligada por um vizinho reto não é outro ramo.
            let longe = |q: &[i32; 2]| q[0] != p[0] && q[1] != p[1] && retos.iter().all(|r| (q[0] - r[0]).abs() + (q[1] - r[1]).abs() != 1);
            retos.iter().copied().chain(todos.iter().copied().filter(longe)).collect()
        };
        let pontos: Vec<[i32; 2]> = (0..self.v.len()).filter(|&k| self.v[k]).map(|k| [(k % self.largura) as i32, (k / self.largura) as i32]).collect();
        let grafo: HashMap<[i32; 2], Vec<[i32; 2]>> = pontos.iter().map(|&p| (p, vizinhos(p))).collect();
        let mut vistos = std::collections::HashSet::new();
        let mut saida = Vec::new();
        for passagem in 0..2 {
            for &p in &pontos {
                if passagem == 0 && grafo[&p].len() == 2 {
                    continue; // primeiro os que começam numa ponta ou num cruzamento; os outros são voltas
                }
                for &q in &grafo[&p] {
                    if vistos.contains(&(p, q)) {
                        continue;
                    }
                    let mut caminho = vec![p, q];
                    let (mut a, mut b) = (p, q);
                    vistos.extend([(a, b), (b, a)]);
                    while grafo[&b].len() == 2 {
                        let Some(&c) = grafo[&b].iter().find(|&&c| c != a) else { break };
                        if !vistos.insert((b, c)) {
                            break;
                        }
                        vistos.insert((c, b));
                        caminho.push(c);
                        (a, b) = (b, c);
                    }
                    saida.push(caminho);
                }
            }
        }
        saida
    }

    /// Contornos pelos lados dos píxeis: os de fora com o interior à direita, os dos buracos ao contrário.
    ///
    /// Os píxeis que só se tocam pelos cantos ficam separados. Cada ponto é o meio de um lado de píxel.
    pub fn contornos(&self) -> Vec<Vec<Ponto>> {
        // Direções: direita, baixo, esquerda, cima; o lado (x, y, d) é o do píxel (x, y) à esquerda de d.
        const PASSO: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
        let dentro = |x: i32, y: i32| self.em(x, y) == Some(true);
        let mut vistos = vec![0u8; self.v.len()];
        let mut saida = Vec::new();
        for y in 0..self.altura as i32 {
            for x in 0..self.largura as i32 {
                for d0 in [0, 2] {
                    // Todos os contornos têm pelo menos um lado horizontal.
                    let k = y as usize * self.largura + x as usize;
                    if !dentro(x, y) || dentro(x, y + if d0 == 0 { -1 } else { 1 }) || vistos[k] & 1 << d0 != 0 {
                        continue;
                    }
                    let (mut px, mut py, mut d) = (x, y, d0);
                    let mut pontos = Vec::new();
                    loop {
                        let k = py as usize * self.largura + px as usize;
                        if vistos[k] & 1 << d != 0 {
                            break;
                        }
                        vistos[k] |= 1 << d;
                        let (fx, fy) = PASSO[(d + 3) % 4];
                        pontos.push([px as f64 + 0.5 * fx as f64, py as f64 + 0.5 * fy as f64]);
                        let (dx, dy) = PASSO[d];
                        if !dentro(px + dx, py + dy) {
                            d = (d + 1) % 4;
                        } else if dentro(px + dx + fx, py + dy + fy) {
                            (px, py) = (px + dx + fx, py + dy + fy);
                            d = (d + 3) % 4;
                        } else {
                            (px, py) = (px + dx, py + dy);
                        }
                    }
                    saida.push(pontos);
                }
            }
        }
        saida
    }

    /// Junta à máscara os píxeis dentro de um disco.
    pub fn disco(&mut self, centro: Ponto, r: f64) {
        self.pintar_se(Caixa::de([centro]).alargar(r), |p| (p[0] - centro[0]).hypot(p[1] - centro[1]) <= r);
    }

    /// Junta à máscara os píxeis a menos de r de uma linha.
    pub fn risco(&mut self, pontos: &[Ponto], r: f64) {
        for w in pontos.windows(2) {
            let (a, v) = (w[0], [w[1][0] - w[0][0], w[1][1] - w[0][1]]);
            let n = (v[0] * v[0] + v[1] * v[1]).max(1e-12);
            self.pintar_se(Caixa::de([w[0], w[1]]).alargar(r), |p| {
                let d = [p[0] - a[0], p[1] - a[1]];
                let t = ((d[0] * v[0] + d[1] * v[1]) / n).clamp(0.0, 1.0);
                (d[0] - v[0] * t).hypot(d[1] - v[1] * t) <= r
            });
        }
    }

    fn pintar_se(&mut self, caixa: Caixa, dentro: impl Fn(Ponto) -> bool) {
        let Some(j) = Janela::de(caixa, self.largura, self.altura) else { return };
        for y in j.y0..j.y1 {
            for x in j.x0..j.x1 {
                if dentro([x as f64, y as f64]) {
                    self.v[y as usize * self.largura + x as usize] = true;
                }
            }
        }
    }
}

/// Em cada coluna, a distância mais curta a partir das distâncias já medidas nas linhas
/// (envolvente de parábolas, Felzenszwalb e Huttenlocher).
fn envolver(coluna: &mut [(f32, u32)]) {
    let n = coluna.len();
    let f: Vec<(f32, u32)> = coluna.to_vec();
    let mut v = Vec::with_capacity(n);
    let mut z: Vec<f64> = Vec::with_capacity(n + 1);
    let cruza = |q: usize, p: usize| {
        let g = |k: usize| f[k].0 as f64 + (k * k) as f64;
        (g(q) - g(p)) / (2.0 * (q as f64 - p as f64))
    };
    for q in (0..n).filter(|&q| f[q].0 < LONGE) {
        while let Some(&p) = v.last() {
            let s = cruza(q, p);
            if s <= *z.last().unwrap() {
                v.pop();
                z.pop();
            } else {
                z.push(s);
                break;
            }
        }
        if v.is_empty() {
            z.push(f64::NEG_INFINITY);
        }
        v.push(q);
    }
    if v.is_empty() {
        return;
    }
    let mut k = 0;
    for (q, saida) in coluna.iter_mut().enumerate() {
        while k + 1 < v.len() && z[k + 1] < q as f64 {
            k += 1;
        }
        let p = v[k];
        *saida = ((q as f32 - p as f32).powi(2) + f[p].0, f[p].1);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn de_texto(texto: &str) -> Mascara {
        let linhas: Vec<&str> = texto.split_whitespace().collect();
        Grelha { largura: linhas[0].len(), altura: linhas.len(), v: linhas.iter().flat_map(|l| l.chars().map(|c| c == '#')).collect() }
    }

    #[test]
    fn a_distancia_e_a_do_pixel_de_fora_mais_proximo() {
        let mut m = Mascara::nova(40, 30, true);
        let fora = [[3i32, 4], [30, 7], [12, 25], [13, 25]];
        fora.iter().for_each(|f| m.por(f[0], f[1], false));
        let (d, origem) = m.distancias();
        for y in 0..30i32 {
            for x in 0..40i32 {
                let certo = fora.iter().map(|f| (f[0] - x).pow(2) + (f[1] - y).pow(2)).min().unwrap();
                let k = (y * 40 + x) as usize;
                assert_eq!(d.v[k] as i32, certo);
                let o = [origem[k] as i32 % 40, origem[k] as i32 / 40];
                assert_eq!((o[0] - x).pow(2) + (o[1] - y).pow(2), certo);
            }
        }
    }

    #[test]
    fn as_manchas_separam_se_ou_nao_pelos_cantos() {
        let m = de_texto("##..#  ##..#  ..#.#  #.#.#  ..###");
        let (e, lados) = m.manchas(false);
        assert_eq!(lados.len(), 3);
        assert_eq!(m.manchas(true).1.len(), 2);
        assert_eq!((lados[1].area, lados[1].janela), (9, Janela { x0: 2, y0: 0, x1: 5, y1: 5 }));
        assert_eq!(e.em(2, 2), e.em(4, 0));
    }

    #[test]
    fn um_anel_tem_dois_contornos_e_um_eixo_fechado() {
        let mut m = Mascara::nova(41, 41, false);
        m.disco([20.0, 20.0], 15.0);
        let mut buraco = Mascara::nova(41, 41, false);
        buraco.disco([20.0, 20.0], 9.0);
        let anel = m.menos(&buraco);
        assert_eq!(anel.contornos().len(), 2);
        assert_eq!(anel.tapar(|_| true), m);
        let caminhos = anel.esqueleto().caminhos();
        assert_eq!(caminhos.len(), 1);
        assert_eq!(caminhos[0].first(), caminhos[0].last());
        assert!(caminhos[0].iter().all(|p| ((p[0] as f64 - 20.0).hypot(p[1] as f64 - 20.0) - 12.0).abs() < 1.5));
    }

    #[test]
    fn a_abertura_tira_os_tracos_finos() {
        let mut m = Mascara::nova(60, 40, false);
        m.risco(&[[5.0, 20.0], [55.0, 20.0]], 1.0);
        m.disco([30.0, 20.0], 8.0);
        let aberta = m.abrir(3.0);
        assert_eq!(aberta.em(10, 20), Some(false));
        assert_eq!(aberta.em(30, 13), Some(true));
    }

    #[test]
    fn um_traco_inclinado_nao_desaparece() {
        for largura in 1..6 {
            let mut m = Mascara::nova(60, 60, false);
            (5..50).for_each(|k| (0..largura).for_each(|d| m.por(k + d, k, true)));
            let c = m.esqueleto().caminhos();
            assert_eq!(c.len(), 1, "largura {largura}: {c:?}");
            assert!(c[0].len() >= 40, "largura {largura}: {}", c[0].len());
        }
    }

    #[test]
    fn dilatar_e_erodir_por_partes_da_o_mesmo() {
        let mut m = Mascara::nova(600, 300, false);
        m.disco([255.0, 256.0], 20.0);
        m.disco([500.0, 10.0], 4.0);
        m.risco(&[[10.0, 250.0], [590.0, 262.0]], 3.0);
        let q = 7.3f32 * 7.3 + 1e-3;
        assert!(m.dilatar(7.3) == m.nao().distancias().0.de(|d| d <= q));
        assert!(m.erodir(7.3) == m.distancias().0.de(|d| d > q));
    }
}
