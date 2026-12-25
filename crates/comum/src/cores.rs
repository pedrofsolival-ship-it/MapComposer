//! As cores do mapa, medidas na imagem.
//!
//! Há imagens em que algumas tintas se somam às que estão por baixo, como na impressão: uma árvore
//! verde sobre pavimento castanho fica verde-escura. Essas tintas descobrem-se comparando a cor que
//! cada uma tem sobre fundos diferentes.

use std::collections::{HashMap, HashSet};

use rayon::prelude::*;

use crate::desenho::{Desenhador, Tinta, VAZIO};
use crate::mapa::{Mapa, Rgb};
use crate::simbolos::Conjunto;

/// Diferença entre cores a partir da qual uma tinta não tapa o que está por baixo.
const OUTRA: f32 = 24.0;

/// Cor de cada combinação de tintas.
#[derive(Clone)]
pub struct Cores(Box<[Rgb]>);

impl Cores {
    /// As cores escritas no ficheiro do mapa.
    pub fn novas(conjunto: &Conjunto, d: &Desenhador) -> Self {
        let medidas = conjunto.cores.iter().map(|(&p, c)| (p as Tinta, c.map(f32::from))).collect();
        Self::de_medidas(&medidas, d)
    }

    /// Completa as cores medidas, por prioridade ou por combinação de tintas, com as que faltam.
    fn de_medidas(medidas: &HashMap<Tinta, Rgb>, d: &Desenhador) -> Self {
        let papel = medidas.get(&VAZIO).copied().unwrap_or([255.0; 3]);
        let de = |p: Tinta| medidas.get(&p).copied().unwrap_or(papel);
        let ate = if d.transparentes.iter().any(|&t| t as Tinta != VAZIO) { 1 << 16 } else { 256 };
        Cores((0..ate as u32).into_par_iter().map(|t| {
            let t = d.visivel(t as Tinta);
            if let Some(&c) = medidas.get(&t) {
                return c;
            }
            // As tintas transparentes escurecem o que está por baixo tanto como escurecem o papel.
            (0..8).filter(|i| t & 256 << i != 0).fold(de(t & 255), |c, i| {
                let tinta = medidas.get(&(VAZIO | 256 << i)).copied().unwrap_or_else(|| de(d.transparentes[i] as Tinta));
                [0, 1, 2].map(|e| (c[e] * tinta[e] / papel[e].max(1.0)).clamp(0.0, 255.0))
            })
        }).collect())
    }

    #[inline]
    pub fn de(&self, t: Tinta) -> &Rgb {
        &self.0[t as usize]
    }
}

/// Amostras da imagem onde o desenho põe uma só tinta: no meio de uma mancha lisa e junto à orla.
type Amostras = HashMap<Tinta, [Vec<[u8; 3]>; 2]>;

impl Mapa {
    fn amostras_das_cores(&self) -> Amostras {
        let vista = self.vista();
        self.janelas(500).par_iter().map(|&j| {
            let tela = vista.desenhar(j, None);
            let (l, a, fino) = (j.largura(), j.altura(), tela.fino);
            // Tinta de cada píxel, se tiver uma só.
            let pura = |x: usize, y: usize| {
                let p = tela.v[y * fino * l * fino + x * fino];
                (0..fino * fino).all(|i| tela.v[(y * fino + i / fino) * l * fino + x * fino + i % fino] == p)
                    .then(|| self.desenhador.visivel(p))
            };
            let puras: Vec<Option<Tinta>> = (0..l * a).map(|i| pura(i % l, i / l)).collect();
            let mut saida = Amostras::new();
            for y in 1..a - 1 {
                for x in 1..l - 1 {
                    let Some(p) = puras[y * l + x] else { continue };
                    let (gx, gy) = (j.x0 + x as i32, j.y0 + y as i32);
                    if !self.conta(gx, gy) {
                        continue;
                    }
                    let lisa = (0..9).all(|i| puras[(y + i / 3 - 1) * l + x + i % 3 - 1] == Some(p));
                    let lista = &mut saida.entry(p).or_default()[usize::from(!lisa)];
                    if lista.len() < 2000 || (x * 7 + y * 13) % 41 == 0 {
                        lista.push(self.alvo(gx, gy).map(|v| v.round() as u8));
                    }
                }
            }
            saida
        }).reduce(HashMap::new, |mut a, b| {
            for (p, [lisas, quase]) in b {
                let e = a.entry(p).or_default();
                e[0].extend(lisas);
                e[1].extend(quase);
            }
            a
        })
    }

    /// Dá a cada tinta do mapa a cor que ela tem na imagem, medida onde o desenho a põe lisa.
    pub fn aprender_cores(&mut self) {
        self.aprender_cores_sabendo(&[]);
    }

    /// O mesmo, com a cor já conhecida de alguns símbolos, para quando o desenho ainda não os tem.
    pub fn aprender_cores_sabendo(&mut self, sabidas: &[(&str, Rgb)]) {
        let amostras = self.amostras_das_cores();
        // As cores que o mapa imprime de forma igual partilham a medida, se lhes faltarem amostras.
        let mut grupos: HashMap<[u8; 3], Vec<[u8; 3]>> = HashMap::new();
        let mut medidas: HashMap<Tinta, Rgb> = HashMap::new();
        let impressa = |p: Tinta| self.conjunto.cores.get(&(p as u8)).copied().unwrap_or([255; 3]);
        for (&t, [lisas, quase]) in &amostras {
            if t > VAZIO {
                if let Some(m) = [lisas, quase].into_iter().find(|l| l.len() >= 25) {
                    medidas.insert(t, mediana(m));
                }
                continue;
            }
            grupos.entry(impressa(t)).or_default().extend(if lisas.len() >= 30 { lisas } else { quase });
            if lisas.len() >= 200 {
                medidas.insert(t, mediana(lisas));
            }
        }
        // Os traços brancos de uma linha de caminho de ferro desenhados ao lado do sítio mediriam o preto dela.
        let escurecida = |t: Tinta, c: &Rgb| t <= VAZIO && impressa(t) == [255; 3] && c.iter().all(|&v| v < 128.0);
        medidas.retain(|&t, c| !escurecida(t, c));
        grupos.retain(|impressa, g| *impressa != [255; 3] || mediana(g).iter().any(|&v| v >= 128.0));
        let sabidas: HashMap<[u8; 3], Rgb> = sabidas.iter().filter_map(|&(codigo, cor)| {
            Some((impressa(self.conjunto.por_codigo.get(codigo)?.cor_principal()? as Tinta), cor))
        }).collect();
        for p in self.conjunto.cores.keys().map(|&p| p as Tinta).chain([VAZIO]) {
            let medida = grupos.get(&impressa(p)).filter(|g| g.len() >= 12).map(|g| mediana(g))
                .or_else(|| sabidas.get(&impressa(p)).copied());
            medidas.entry(p).or_insert_with(|| medida.unwrap_or_else(|| *self.cores.de(p)));
        }
        self.cores = Cores::de_medidas(&medidas, &self.desenhador);
    }

    /// Descobre que tintas a imagem soma às que estão por baixo. Devolve as prioridades delas.
    pub fn descobrir_transparentes(&mut self) -> Vec<u8> {
        let usadas: HashSet<u8> = self.pecas.iter().flatten().filter(|p| p.simbolo.so_cor().is_none())
            .flat_map(|p| p.formas.iter()).map(|f| {
                let bits = f.cor >> 8;
                if bits == 0 { f.cor as u8 } else { self.desenhador.transparentes[bits.trailing_zeros() as usize] }
            }).collect();
        // O preto e o branco não mudam com o que têm por baixo.
        let mut candidatas: Vec<u8> = usadas.into_iter().filter(|p| self.conjunto.cores.get(p).is_some_and(|c| {
            c.iter().any(|&v| v > 60) && c.iter().any(|&v| v < 245)
        })).collect();
        candidatas.sort_unstable();
        candidatas.truncate(8);
        self.usar_transparentes(&candidatas);
        let amostras = self.amostras_das_cores();
        let escolhidas: Vec<u8> = candidatas.iter().enumerate().filter(|(i, _)| {
            let mut fundos: Vec<(usize, Rgb)> = amostras.iter().filter(|(t, _)| **t >> 8 == 1 << i).filter_map(|(_, [lisas, quase])| {
                let lista = if lisas.len() >= 25 { lisas } else { quase };
                (lista.len() >= 25).then(|| (lista.len(), mediana(lista)))
            }).collect();
            fundos.sort_by_key(|f| std::cmp::Reverse(f.0));
            let Some(&(_, principal)) = fundos.first() else { return false };
            let total: usize = fundos.iter().map(|f| f.0).sum();
            let outros: usize = fundos.iter().filter(|f| (0..3).any(|e| (f.1[e] - principal[e]).abs() > OUTRA)).map(|f| f.0).sum();
            outros * 20 > total
        }).map(|(_, &p)| p).collect();
        self.usar_transparentes(&escolhidas);
        self.aprender_cores();
        escolhidas
    }

    fn usar_transparentes(&mut self, prioridades: &[u8]) {
        self.desenhador.transparentes = std::array::from_fn(|i| prioridades.get(i).copied().unwrap_or(VAZIO as u8));
        self.cores = Cores::novas(&self.conjunto, &self.desenhador);
        self.preparar();
    }
}

fn mediana(amostra: &[[u8; 3]]) -> Rgb {
    [0, 1, 2].map(|e| {
        let mut contagem = [0usize; 256];
        amostra.iter().for_each(|c| contagem[c[e] as usize] += 1);
        let mut soma = 0;
        contagem.iter().position(|n| {
            soma += n;
            2 * soma >= amostra.len()
        }).unwrap_or(255) as f32
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_tinta_transparente_escurece_o_fundo_e_a_opaca_tapa_a() {
        let mut d = Desenhador::novo(300.0);
        d.transparentes[0] = 3;
        let medidas = HashMap::from([(3, [60.0, 160.0, 70.0]), (14, [240.0, 200.0, 160.0]), (2, [0.0; 3]), (VAZIO, [255.0; 3])]);
        let cores = Cores::de_medidas(&medidas, &d);
        assert_eq!(*cores.de(d.tinta(3)), [60.0, 160.0, 70.0]);
        assert_eq!(*cores.de(2 | 256), [0.0; 3]);
        let sobre = cores.de(14 | 256);
        assert!((sobre[0] - 56.5).abs() < 0.1 && (sobre[1] - 125.5).abs() < 0.1, "{sobre:?}");
    }
}
