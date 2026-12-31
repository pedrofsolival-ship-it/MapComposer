//! Desenha, num fio à parte, a parte visível da imagem e do mapa.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use eframe::egui::{Color32, ColorImage};
use mapcomposer_comum::desenho::{Forma, Janela, Tela};
use mapcomposer_comum::geometria::{Caixa, Ponto};
use mapcomposer_comum::tramas::Trama;
use rayon::prelude::*;

use crate::abrir::{ImagemAberta, MapaAberto};
use crate::alinhar::Encaixe;

const LADO: usize = 192;
/// Subdivisões de cada píxel do ecrã, em cada direção: mais quando o mapa está reduzido e as linhas são finas.
fn subdivisoes(ampliacao: f64) -> usize {
    if ampliacao < 0.3 { 5 } else { 3 }
}

/// O que é preciso desenhar. As coordenadas são as da vista: píxeis da imagem, contados do canto dela.
#[derive(Clone)]
pub struct Pedido {
    pub imagem: Option<Arc<ImagemAberta>>,
    pub mapa: Option<Arc<MapaAberto>>,
    pub encaixe: Encaixe,
    /// Símbolos escondidos, pela posição na lista do mapa.
    pub ocultos: Arc<Vec<bool>>,
    /// O que fica no canto de cima, à esquerda.
    pub origem: Ponto,
    pub ampliacao: f64,
    pub largura: usize,
    pub altura: usize,
    /// Onde há papel; fora dele não se desenha nada.
    pub papel: Caixa,
}

impl Pedido {
    fn mesmo<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
        a.as_ref().map(Arc::as_ptr) == b.as_ref().map(Arc::as_ptr)
    }

    /// Se os dois mostram os mesmos ficheiros com as mesmas opções, seja qual for a zona.
    pub fn mesmo_conteudo(&self, o: &Pedido) -> bool {
        Self::mesmo(&self.imagem, &o.imagem) && Self::mesmo(&self.mapa, &o.mapa) && self.encaixe == o.encaixe
            && self.ocultos == o.ocultos && self.papel == o.papel
    }

    /// Se este desenho chega para o que o outro pede.
    pub fn serve(&self, o: &Pedido) -> bool {
        let fim = |p: &Pedido, e: usize| p.origem[e] + [p.largura, p.altura][e] as f64 / p.ampliacao;
        self.mesmo_conteudo(o) && self.ampliacao == o.ampliacao
            && (0..2).all(|e| self.origem[e] <= o.origem[e] + 1e-6 && fim(self, e) >= fim(o, e) - 1e-6)
    }
}

pub struct Resposta {
    pub pedido: Pedido,
    pub imagem: Option<ColorImage>,
    pub mapa: Option<ColorImage>,
}

pub fn desenhar(p: &Pedido) -> Resposta {
    Resposta { imagem: p.imagem.as_ref().map(|i| a_imagem(p, i)), mapa: p.mapa.as_ref().map(|m| o_mapa(p, m)), pedido: p.clone() }
}

/// Colunas e linhas do ecrã onde há papel.
fn com_papel(p: &Pedido) -> [std::ops::Range<usize>; 2] {
    [0, 1].map(|e| {
        let limite = [p.largura, p.altura][e];
        let v = |c: f64| ((c - p.origem[e]) * p.ampliacao).round().clamp(0.0, limite as f64) as usize;
        v(p.papel.0[e])..v(p.papel.0[e + 2])
    })
}

fn a_imagem(p: &Pedido, imagem: &ImagemAberta) -> ColorImage {
    let [xs, ys] = com_papel(p);
    let mut n = 0;
    while n + 1 < imagem.niveis.len() && p.ampliacao * ((1u32 << n) as f64) < 0.6 {
        n += 1;
    }
    let (nivel, passo) = (&imagem.niveis[n], 1.0 / (p.ampliacao * (1u32 << n) as f64));
    let em = |v: usize, e: usize| (p.origem[e] + (v as f64 + 0.5) / p.ampliacao) / (1u32 << n) as f64;
    // Ampliada, a imagem mostra os píxeis tal como são.
    let exata = p.ampliacao >= 2.0 || (passo - 1.0).abs() < 1e-9;
    let mut pontos = vec![Color32::TRANSPARENT; p.largura * p.altura];
    pontos.par_chunks_exact_mut(p.largura.max(1)).enumerate().filter(|(y, _)| ys.contains(y)).for_each(|(y, linha)| {
        let v = em(y, 1);
        for x in xs.clone() {
            let u = em(x, 0);
            let ler = |x: f64, y: f64| {
                let (x, y) = (x.clamp(0.0, nivel.largura as f64 - 1.0) as usize, y.clamp(0.0, nivel.altura as f64 - 1.0) as usize);
                nivel.rgb[y * nivel.largura + x]
            };
            let c = if exata {
                ler(u.floor(), v.floor())
            } else {
                let (a, b) = ((u - 0.5).floor(), (v - 0.5).floor());
                let (s, t) = ((u - 0.5 - a) as f32, (v - 0.5 - b) as f32);
                let q = [ler(a, b), ler(a + 1.0, b), ler(a, b + 1.0), ler(a + 1.0, b + 1.0)];
                [0, 1, 2].map(|e| {
                    let q = q.map(|c| c[e] as f32);
                    ((q[0] * (1.0 - s) + q[1] * s) * (1.0 - t) + (q[2] * (1.0 - s) + q[3] * s) * t + 0.5) as u8
                })
            };
            linha[x] = Color32::from_rgb(c[0], c[1], c[2]);
        }
    });
    ColorImage::new([p.largura, p.altura], pontos)
}

fn o_mapa(p: &Pedido, mapa: &MapaAberto) -> ColorImage {
    let [xs, ys] = com_papel(p);
    let k = p.encaixe.escala() * p.ampliacao;
    // O desenhador conta do centro do primeiro píxel; a vista, do canto.
    let desvio = [0, 1].map(|e| (p.encaixe.desvio[e] + 0.5 - p.origem[e]) * p.ampliacao - 0.5);
    let tudo = Caixa([xs.start as f64 - 1.0, ys.start as f64 - 1.0, xs.end as f64, ys.end as f64]);
    let ampliada = |c: &Caixa| Caixa([0, 1, 2, 3].map(|i| c.0[i] * k + desvio[i % 2]));
    let (mut formas, mut tramas): (Vec<Forma>, Vec<Trama>) = (Vec::new(), Vec::new());
    let visiveis: Vec<_> = mapa.objetos.par_iter()
        .filter(|o| !p.ocultos.get(o.simbolo).copied().unwrap_or(false) && ampliada(&o.caixa).toca(&tudo))
        .map(|o| (
            o.formas.iter().filter(|f| ampliada(&f.caixa).toca(&tudo)).map(|f| f.ampliada(k, desvio)).collect::<Vec<_>>(),
            o.tramas.iter().map(|t| t.ampliada(k, desvio)).collect::<Vec<_>>(),
        )).collect();
    for (f, t) in visiveis {
        formas.extend(f);
        tramas.extend(t);
    }
    let blocos: Vec<Janela> = ys.clone().step_by(LADO).flat_map(|y| {
        let (xs, ys) = (xs.clone(), ys.clone());
        xs.clone().step_by(LADO).map(move |x| Janela {
            x0: x as i32, y0: y as i32, x1: (x + LADO).min(xs.end) as i32, y1: (y + LADO).min(ys.end) as i32,
        })
    }).collect();
    let pintados: Vec<(Janela, Vec<Color32>)> = blocos.par_iter().map(|&j| {
        let mut tela = Tela::vazia(j, subdivisoes(p.ampliacao));
        formas.iter().for_each(|f| tela.pintar(f));
        tramas.iter().for_each(|t| tela.pintar_trama(t));
        (j, colorir(&tela, mapa))
    }).collect();
    let mut pontos = vec![Color32::TRANSPARENT; p.largura * p.altura];
    for (j, cores) in pintados {
        for (y, linha) in cores.chunks_exact(j.largura()).enumerate() {
            let inicio = (j.y0 as usize + y) * p.largura + j.x0 as usize;
            pontos[inicio..inicio + linha.len()].copy_from_slice(linha);
        }
    }
    ColorImage::new([p.largura, p.altura], pontos)
}

fn colorir(tela: &Tela, mapa: &MapaAberto) -> Vec<Color32> {
    let (l, fino) = (tela.janela.largura(), tela.fino);
    let mut soma = vec![[0.0f32; 3]; l * tela.janela.altura()];
    for (y, linha) in tela.v.chunks_exact(l * fino).enumerate() {
        for (s, partes) in soma[y / fino * l..].iter_mut().zip(linha.chunks_exact(fino)) {
            for &t in partes {
                let c = mapa.cores.de(t);
                (0..3).for_each(|e| s[e] += c[e]);
            }
        }
    }
    let peso = 1.0 / (fino * fino) as f32;
    soma.iter().map(|c| { let c = c.map(|v| (v * peso + 0.5) as u8); Color32::from_rgb(c[0], c[1], c[2]) }).collect()
}

/// Um fio que desenha sempre só o último pedido.
pub struct Desenhista {
    pedidos: Sender<Pedido>,
    pub respostas: Receiver<Resposta>,
}

impl Desenhista {
    pub fn novo(avisar: impl Fn() + Send + 'static) -> Self {
        let (pedidos, chegados) = channel::<Pedido>();
        let (enviar, respostas) = channel();
        std::thread::spawn(move || {
            while let Ok(mut pedido) = chegados.recv() {
                while let Ok(mais_novo) = chegados.try_recv() {
                    pedido = mais_novo;
                }
                if enviar.send(desenhar(&pedido)).is_err() {
                    return;
                }
                avisar();
            }
        });
        Desenhista { pedidos, respostas }
    }

    pub fn pedir(&self, p: Pedido) {
        let _ = self.pedidos.send(p);
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::abrir::testes::mapa_de_ensaio;
    use mapcomposer_comum::mapa::Imagem;

    fn pedido(ampliacao: f64) -> Pedido {
        Pedido { imagem: None, mapa: Some(Arc::new(mapa_de_ensaio())), encaixe: Encaixe::novo(254.0), ocultos: Default::default(),
            origem: [0.0; 2], ampliacao, largura: 100, altura: 100, papel: Caixa([0.0, 0.0, 100.0, 90.0]) }
    }

    #[test]
    fn o_mapa_fica_no_sitio_e_com_a_cor_certa() {
        // A 254 ppp, 1 mm são 10 píxeis.
        let c = desenhar(&pedido(1.0)).mapa.unwrap();
        assert_eq!(c[(50, 65)], Color32::from_rgb(0, 166, 81));
        assert_eq!(c[(50, 10)], Color32::BLACK);
        assert_eq!(c[(50, 30)], Color32::WHITE);
        assert_eq!(c[(50, 95)], Color32::TRANSPARENT);
        let c = desenhar(&Pedido { origem: [40.0, 55.0], ..pedido(5.0) }).mapa.unwrap();
        assert_eq!(c[(50, 50)], Color32::from_rgb(0, 166, 81));
    }

    #[test]
    fn um_simbolo_escondido_nao_se_desenha() {
        let c = desenhar(&Pedido { ocultos: Arc::new(vec![false, true, false]), ..pedido(1.0) }).mapa.unwrap();
        assert_eq!(c[(50, 65)], Color32::WHITE);
        assert_eq!(c[(50, 10)], Color32::BLACK);
    }

    #[test]
    fn a_imagem_ampliada_mostra_os_pixeis() {
        let rgb = (0..100 * 90).map(|i| if i == 10 * 100 + 10 { [255, 0, 0] } else { [9; 3] }).collect();
        let imagem = ImagemAberta { caminho: Default::default(), nome: String::new(), niveis: vec![Imagem { largura: 100, altura: 90, rgb }], ppp: None, passo: None, ..Default::default() };
        let p = Pedido { imagem: Some(Arc::new(imagem)), mapa: None, origem: [8.0, 8.0], ..pedido(10.0) };
        let c = desenhar(&p).imagem.unwrap();
        assert_eq!([c[(20, 20)], c[(29, 29)]], [Color32::RED; 2]);
        assert_eq!([c[(19, 20)], c[(30, 29)]], [Color32::from_rgb(9, 9, 9); 2]);
    }

    #[test]
    fn um_desenho_maior_serve_para_uma_parte_dele() {
        let grande = pedido(1.0);
        let parte = Pedido { origem: [10.0, 10.0], largura: 50, altura: 50, ..grande.clone() };
        assert!(grande.serve(&parte) && !parte.serve(&grande));
        assert!(!grande.serve(&Pedido { ampliacao: 2.0, ..parte }));
    }
}
