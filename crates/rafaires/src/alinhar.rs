//! Descobre onde o mapa assenta na imagem.
//!
//! A resolução nem sempre vem no ficheiro da imagem. A origem do mapa é o canto da imagem que o conversor leu,
//! que pode ser uma parte da recebida; e nos mapas de floresta é outra, por causa das tramas. As linhas pretas do mapa dizem
//! qual é o encaixe certo: é o que põe mais delas sobre preto da imagem.

use mapcomposer_comum::geometria::{Caixa, Ponto};
use mapcomposer_comum::mapa::Imagem;
use rayon::prelude::*;

use crate::abrir::{ImagemAberta, MapaAberto, BASE};

/// Como se passa do mapa para os píxeis da imagem.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Encaixe {
    pub ppp: f64,
    /// Em píxeis da imagem.
    pub desvio: Ponto,
}

impl Encaixe {
    pub fn novo(ppp: f64) -> Self {
        Encaixe { ppp, desvio: [0.0; 2] }
    }

    pub fn escala(&self) -> f64 {
        self.ppp / BASE
    }
}

/// O que os pares de pontos dizem: quanto a imagem está rodada em relação ao mapa e, depois de a pôr direita, o encaixe.
#[derive(Clone, Copy, Debug)]
pub struct PorPares {
    /// Graus, no sentido dos ponteiros do relógio.
    pub angulo: f64,
    pub ppp: f64,
    /// O maior afastamento de um par, em píxeis da imagem.
    pub erro: f64,
    centros: [Ponto; 2],
}

impl PorPares {
    /// O encaixe com que o centro dos pontos do mapa cai neste sítio da imagem.
    pub fn encaixe(&self, centro: Ponto) -> Encaixe {
        let e = Encaixe::novo(self.ppp);
        Encaixe { desvio: [0, 1].map(|i| centro[i] - 0.5 - self.centros[1][i] * e.escala()), ..e }
    }

    pub fn centro_na_imagem(&self) -> Ponto {
        self.centros[0]
    }
}

/// A rotação e a escala que melhor juntam os pontos da imagem (em píxeis, contados do canto) aos do mapa (em unidades BASE), por mínimos quadrados.
pub fn por_pares(pares: &[[Ponto; 2]]) -> Option<PorPares> {
    let n = pares.len() as f64;
    let centros = [0, 1].map(|q| [0, 1].map(|e| pares.iter().map(|p| p[q][e]).sum::<f64>() / n));
    let [mut a, mut b, mut c] = [0.0; 3];
    let soltos: Vec<[Ponto; 2]> = pares.iter().map(|p| [0, 1].map(|q| [0, 1].map(|e| p[q][e] - centros[q][e]))).collect();
    for [i, m] in &soltos {
        a += i[0] * m[0] + i[1] * m[1];
        b += i[1] * m[0] - i[0] * m[1];
        c += m[0] * m[0] + m[1] * m[1];
    }
    if pares.len() < 2 || c < 1.0 {
        return None;
    }
    let (s, t) = (a / c, b / c);
    let erro = soltos.iter().map(|[i, m]| (i[0] - s * m[0] + t * m[1]).hypot(i[1] - t * m[0] - s * m[1])).fold(0.0, f64::max);
    let ppp = s.hypot(t) * BASE;
    mapcomposer_comum::leitura::RESOLUCOES.contains(&ppp).then_some(PorPares { angulo: t.atan2(s).to_degrees(), ppp, erro, centros })
}

/// Quanto as linhas têm de cair em preto, a mais do que por acaso, para o encaixe ser aceite.
const CERTO: f64 = 0.45;
const PONTOS: usize = 4000;

struct Escuro {
    largura: usize,
    altura: usize,
    v: Vec<u8>,
    media: f64,
}

impl Escuro {
    fn de(i: &Imagem) -> Self {
        // O preto é escuro nas três cores; o castanho e o azul não contam.
        let v: Vec<u8> = i.rgb.par_iter().map(|c| 255 - *c.iter().max().unwrap()).collect();
        let media = v.par_iter().map(|&v| v as u64).sum::<u64>() as f64 / v.len() as f64;
        Escuro { largura: i.largura, altura: i.altura, v, media }
    }

    /// De 0 (como se fosse ao acaso) a 1 (todos os pontos em preto).
    fn acerto(&self, pontos: &[Ponto], k: f64, d: Ponto) -> f64 {
        let soma: u64 = pontos.iter().map(|p| {
            let (x, y) = ((p[0] * k + d[0]).round(), (p[1] * k + d[1]).round());
            let dentro = x >= 0.0 && y >= 0.0 && x < self.largura as f64 && y < self.altura as f64;
            if dentro { self.v[y as usize * self.largura + x as usize] as u64 } else { 0 }
        }).sum();
        (soma as f64 / pontos.len() as f64 - self.media) / (255.0 - self.media).max(1.0)
    }
}

/// Uma hipótese: a resolução e o ponto da imagem onde fica o centro do mapa.
type Hipotese = (f64, Ponto);

/// Encaixe do mapa na imagem, ou None se não se perceber qual é.
pub fn encaixar(imagem: &ImagemAberta, mapa: &MapaAberto) -> Option<Encaixe> {
    if mapa.pretos.len() < 5 {
        return None;
    }
    let salto = mapa.pretos.len().div_ceil(PONTOS);
    let pontos: Vec<Ponto> = mapa.pretos.iter().copied().step_by(salto).collect();
    let niveis: Vec<Escuro> = imagem.niveis.iter().map(Escuro::de).collect();
    if let Some(ppp) = imagem.ppp {
        if niveis[0].acerto(&pontos, ppp / BASE, [0.0; 2]) > CERTO {
            return Some(Encaixe::novo(ppp));
        }
    }
    let sabida = imagem.ppp.and_then(|ppp| procurar(&niveis, mapa.caixa, &pontos, Some(ppp)));
    // Com poucos lados, há resoluções erradas que encaixam tão bem como a certa.
    sabida.or_else(|| if pontos.len() < 20 { None } else { procurar(&niveis, mapa.caixa, &pontos, None) })
}

/// Experimenta todas as posições na imagem mais reduzida e afina as melhores até à imagem inteira.
fn procurar(niveis: &[Escuro], caixa: Caixa, pontos: &[Ponto], sabida: Option<f64>) -> Option<Encaixe> {
    let [x0, y0, x1, y1] = caixa.0;
    let (centro, tamanho) = (caixa.centro(), [x1 - x0, y1 - y0]);
    let desvio = |(ppp, c): Hipotese| [0, 1].map(|e| c[e] - centro[e] * ppp / BASE);
    // Num nível, cada píxel vale f da imagem inteira, e o centro dele não fica num múltiplo de f.
    let acerto = |n: usize, pontos: &[Ponto], h: Hipotese| {
        let f = (1u32 << n) as f64;
        niveis[n].acerto(pontos, h.0 / BASE / f, desvio(h).map(|v| (v + 0.5) / f - 0.5))
    };
    let mut n = niveis.len() - 1;
    let f = (1u32 << n) as f64;
    let imagem = [niveis[0].largura as f64, niveis[0].altura as f64];
    // Com que resolução o mapa ocupa a imagem toda, na dimensão que primeiro a enche.
    let cheia = (0..2).map(|e| imagem[e] / tamanho[e].max(1.0) * BASE).fold(f64::MAX, f64::min);
    // De uma resolução para a seguinte, a orla do mapa anda um píxel reduzido.
    let raio = (tamanho[0].max(tamanho[1]) / BASE / 2.0).max(1e-6);
    let mut resolucoes = Vec::new();
    match sabida {
        Some(ppp) => resolucoes.push(ppp),
        None => {
            let mut ppp = (cheia * 0.3).max(50.0);
            while ppp < (cheia * 1.03).min(2400.0) {
                resolucoes.push(ppp);
                ppp += f / raio;
            }
        }
    }
    let poucos: Vec<Ponto> = pontos.iter().copied().step_by(pontos.len().div_ceil(400)).collect();
    let mut hipoteses: Vec<(f64, Hipotese)> = resolucoes.par_iter().flat_map_iter(|&ppp| {
        // O mapa tem de caber na imagem, com uma folga.
        let limites = [0, 1].map(|e| {
            let meio = (tamanho[e] * ppp / BASE / 2.0 - 3.0 * f).min(imagem[e] / 2.0);
            ((meio / f).floor() as i64, ((imagem[e] - meio) / f).ceil() as i64)
        });
        let mut melhores: Vec<(f64, Hipotese)> = (limites[1].0..=limites[1].1).flat_map(|y| (limites[0].0..=limites[0].1).map(move |x| (x, y)))
            .map(|(x, y)| (ppp, [x as f64 * f, y as f64 * f])).map(|h| (acerto(n, &poucos, h), h)).collect();
        melhores.sort_by(|a, b| b.0.total_cmp(&a.0));
        melhores.truncate(if sabida.is_some() { 400 } else { 12 });
        melhores
    }).collect();
    let mut quantas = 400;
    loop {
        hipoteses.par_sort_by(|a, b| b.0.total_cmp(&a.0));
        hipoteses.truncate(quantas);
        if n == 0 {
            break;
        }
        n -= 1;
        quantas = (quantas / 3).max(8);
        let f = (1u32 << n) as f64;
        hipoteses = hipoteses.par_iter().filter_map(|&(_, h)| {
            let resolucoes = if sabida.is_some() { 0..=0 } else { -2..=2 };
            let vizinhas = resolucoes.flat_map(|r| (0..25).map(move |i| (r, i % 5 - 2, i / 5 - 2)));
            vizinhas.map(|(r, x, y)| (h.0 + r as f64 * f / raio / 2.0, [h.1[0] + x as f64 * f / 2.0, h.1[1] + y as f64 * f / 2.0]))
                .map(|h| (acerto(n, pontos, h), h)).max_by(|a, b| a.0.total_cmp(&b.0))
        }).collect();
    }
    let (_, mut h) = *hipoteses.first()?;
    // O preto tem largura: o encaixe certo fica a meio dos que são quase tão bons como o melhor.
    for passo in [1.0, 0.7, 0.4] {
        if sabida.is_none() {
            h.0 = meio(|v| acerto(0, pontos, (h.0 + v / raio, h.1)), passo).mul_add(1.0 / raio, h.0);
        }
        for e in 0..2 {
            let deslocada = |v: f64| { let mut c = h.1; c[e] += v; (h.0, c) };
            h = deslocada(meio(|v| acerto(0, pontos, deslocada(v)), passo));
        }
    }
    if acerto(0, pontos, h) < CERTO {
        return None;
    }
    let arredondar = |v: f64| (v * 10.0).round() / 10.0;
    let no_canto = (arredondar(h.0), centro.map(|c| c * arredondar(h.0) / BASE));
    let e_no_canto = desvio(h).iter().all(|d| d.abs() < 3.0) && acerto(0, pontos, no_canto) > acerto(0, pontos, h) - 0.02;
    let (ppp, c) = if e_no_canto { no_canto } else { (arredondar(h.0), h.1) };
    Some(Encaixe { ppp, desvio: desvio((ppp, c)).map(|v| arredondar(v) + 0.0) })
}

/// O meio dos valores, à volta de zero, em que a função fica perto do máximo.
fn meio(valor: impl Fn(f64) -> f64, passo: f64) -> f64 {
    let v: Vec<(f64, f64)> = (-10..=10).map(|i| i as f64 * passo).map(|x| (x, valor(x))).collect();
    let maximo = v.iter().map(|v| v.1).fold(f64::MIN, f64::max);
    let bons: Vec<f64> = v.iter().filter(|v| v.1 > maximo - 0.02).map(|v| v.0).collect();
    bons.iter().sum::<f64>() / bons.len() as f64
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::abrir::{niveis, testes::{mapa_com_muros, mapa_de_ensaio}};
    use crate::desenhar::{desenhar, Pedido};
    use std::sync::Arc;

    fn imagem_do_mapa(mapa: &Arc<MapaAberto>, encaixe: Encaixe, ppp: Option<f64>) -> ImagemAberta {
        let pedido = Pedido { imagem: None, mapa: Some(mapa.clone()), encaixe, ocultos: Default::default(), origem: [0.0; 2],
            ampliacao: 1.0, largura: 700, altura: 600, papel: Caixa([0.0, 0.0, 700.0, 600.0]) };
        let rgb = desenhar(&pedido).mapa.unwrap().pixels().iter().map(|c| [c.r(), c.g(), c.b()]).collect();
        let grande = Imagem { largura: 700, altura: 600, rgb };
        ImagemAberta { nome: String::new(), caminho: Default::default(), niveis: niveis(grande), ppp, passo: None, ..Default::default() }
    }

    #[test]
    fn os_pares_de_pontos_dao_a_rotacao_e_a_resolucao() {
        let (sen, cos) = 3f64.to_radians().sin_cos();
        let k = 250.0 / BASE;
        let mapa = [[100.0, 100.0], [2100.0, 300.0], [900.0, 1500.0]];
        let na_imagem = |m: Ponto| [40.0 + k * (m[0] * cos - m[1] * sen), 25.0 + k * (m[0] * sen + m[1] * cos)];
        let mut pares: Vec<[Ponto; 2]> = mapa.iter().map(|&m| [na_imagem(m), m]).collect();
        for n in [2, 3] {
            let r = por_pares(&pares[..n]).unwrap();
            assert!((r.angulo - 3.0).abs() < 1e-9 && (r.ppp - 250.0).abs() < 1e-9 && r.erro < 1e-9, "{r:?}");
        }
        // Um ponto mal posto nota-se.
        pares[2][0][0] += 30.0;
        assert!(por_pares(&pares).unwrap().erro > 8.0);
        // Um par só, ou dois no mesmo sítio, não chegam.
        assert!(por_pares(&pares[..1]).is_none() && por_pares(&[pares[0], pares[0]]).is_none() && por_pares(&[]).is_none());
        // Direita, o centro dos pontos do mapa cai no centro dos da imagem.
        let r = por_pares(&[[[10.5, 20.5], [0.0, 0.0]], [[110.5, 20.5], [600.0, 0.0]]]).unwrap();
        let e = r.encaixe(r.centro_na_imagem());
        assert!((e.ppp - 100.0).abs() < 1e-9 && (e.desvio[0] - 10.0).abs() < 1e-9 && (e.desvio[1] - 20.0).abs() < 1e-9, "{e:?}");
    }

    #[test]
    fn descobre_a_resolucao() {
        let mapa = Arc::new(mapa_com_muros());
        let e = encaixar(&imagem_do_mapa(&mapa, Encaixe::novo(495.3), None), &mapa).unwrap();
        assert!((e.ppp - 495.3).abs() < 4.0 && e.desvio == [0.0; 2], "{e:?}");
    }

    #[test]
    fn descobre_o_desvio() {
        let mapa = Arc::new(mapa_de_ensaio());
        let certo = Encaixe { ppp: 495.3, desvio: [120.0, -5.0] };
        let e = encaixar(&imagem_do_mapa(&mapa, certo, Some(495.3)), &mapa).unwrap();
        assert!((e.desvio[0] - 120.0).abs() < 2.0 && (e.desvio[1] + 5.0).abs() < 2.0, "{e:?}");
    }

    #[test]
    fn descobre_a_resolucao_e_o_desvio() {
        let mapa = Arc::new(mapa_com_muros());
        let e = encaixar(&imagem_do_mapa(&mapa, Encaixe { ppp: 495.3, desvio: [220.0, 95.0] }, None), &mapa).unwrap();
        assert!((e.ppp - 495.3).abs() < 6.0 && (e.desvio[0] - 220.0).abs() < 2.0 && (e.desvio[1] - 95.0).abs() < 2.0, "{e:?}");
    }

    #[test]
    fn nao_adivinha_a_resolucao_com_poucas_linhas() {
        let mapa = Arc::new(mapa_de_ensaio());
        assert_eq!(encaixar(&imagem_do_mapa(&mapa, Encaixe::novo(495.3), None), &mapa), None);
    }

    #[test]
    fn nao_inventa_um_encaixe() {
        let mapa = mapa_de_ensaio();
        let branca = Imagem { largura: 700, altura: 600, rgb: vec![[255; 3]; 700 * 600] };
        assert_eq!(encaixar(&ImagemAberta { nome: String::new(), caminho: Default::default(), niveis: vec![branca], ppp: Some(300.0), passo: None, ..Default::default() }, &mapa), None);
    }
}
