//! Da imagem aos objetos do mapa.
//!
//! Primeiro os símbolos pontuais e as áreas; depois os traços, dos mais compridos para os mais
//! curtos. Cada hipótese é desenhada sobre o que já se reconheceu e só fica se o desenho se
//! aproximar da imagem. As posições só têm de ficar perto: o acerto fino trata do resto.

pub mod areas;
mod blocos;
pub mod cores;
pub mod encaixe;
mod escadas;
mod ferrovia;
mod linhas;
mod taludes;
mod tracejados;
mod tracos;
mod tramas;
mod vedacoes;

use std::collections::HashMap;

use mapcomposer_comum::desenho::Janela;
use mapcomposer_comum::geometria::{Anel, Vertice};
use mapcomposer_comum::manchas::{Grelha, Mascara};
use mapcomposer_comum::mapa::{Imagem, Mapa, Rgb};
use mapcomposer_comum::omap::{Ficheiro, Objeto, Resultado, Tipo};

use rayon::prelude::*;

use crate::simbolos::{acrescentar_arvore_escura, ARVORE_ESCURA};
use cores::{ampliar, classificar, Cor, Paleta};
use encaixe::Achado;

/// Resolução abaixo da qual a imagem se amplia para separar os traços finos.
const PPP_MINIMO: f64 = 450.0;

/// A imagem, ampliada se for preciso, e o que se sabe das cores dela.
pub struct Observada {
    /// Píxeis por milímetro.
    pub mm: f64,
    pub rgb: Grelha<Rgb>,
    pub paleta: Paleta,
    pub cores: Grelha<Cor>,
    /// A componente mais clara de cada píxel: só o preto a tem baixa.
    pub claridade: Grelha<f32>,
    /// O que já se tirou da imagem: tramas, que têm outra cor por baixo.
    pub apagado: Mascara,
}

/// O que se encontrou numa imagem.
pub struct Reconhecido {
    pub objetos: Vec<Objeto>,
    /// Os pontos e as riscas das tramas, que não têm de coincidir com os do desenho.
    pub tramas: Mascara,
}

impl Observada {
    /// A imagem, com as cores que ela tem, e quantas vezes se ampliou.
    pub fn nova(imagem: &Imagem, ppp: f64) -> (Self, usize) {
        let k = (PPP_MINIMO / ppp).ceil().max(1.0) as usize;
        (Observada::ampliada(imagem, ppp, k, Paleta::aprender(imagem)), k)
    }

    fn ampliada(imagem: &Imagem, ppp: f64, k: usize, paleta: Paleta) -> Self {
        let rgb = ampliar(imagem, k);
        let cores = classificar(&rgb, &paleta);
        let claridade = rgb.de(|c| c[0].max(c[1]).max(c[2]));
        let apagado = Mascara::nova(rgb.largura, rgb.altura, false);
        Observada { mm: ppp / 25.4 * k as f64, rgb, paleta, cores, claridade, apagado }
    }

    pub fn largura(&self) -> usize {
        self.rgb.largura
    }

    pub fn altura(&self) -> usize {
        self.rgb.altura
    }

    /// Tira da imagem o que a máscara indica e os meios-tons à volta. Fica a cor de área mais próxima ou,
    /// se dos dois lados houver o mesmo traço, a dele (o preto imprime-se por cima de tudo).
    fn apagar(&mut self, riscas: &Mascara) {
        self.apagar_menos(riscas, &[]);
    }

    /// O mesmo, mas ficam como estão os píxeis entre as riscas que têm uma das cores `fundos`, lisa: não pode ser
    /// de nenhum meio-tom delas.
    fn apagar_menos(&mut self, riscas: &Mascara, fundos: &[Cor]) {
        const ESCURO: f32 = 0.8;
        let claras = riscas.v.iter().zip(&self.cores.v).find(|(r, _)| **r).is_some_and(|(_, c)| *c == Cor::Branco);
        let lisa = self.rgb.com(&self.cores, |c, cor| {
            let p = self.paleta.de(cor);
            !cor.de_traco() && (0..3).all(|e| (c[e] - p[e]).abs() < 9.0)
        });
        let fundo = self.cores.com(&lisa, |c, lisa| lisa && fundos.contains(&c));
        let tirar = riscas.dilatar(2.3).com(&self.claridade, |m, c| m && c > 90.0).menos(&fundo).ou(riscas);
        let origem = origens(&tirar, &lisa, (3.0 * self.mm) as i32);
        let longe = (0.35 * self.mm) as i32;
        // O que está à vista numa direção, a seguir ao que se apaga.
        let traco = |x: i32, y: i32, d: [f32; 2]| (1..=longe).find_map(|n| {
            let (x, y) = (x + (d[0] * n as f32).round() as i32, y + (d[1] * n as f32).round() as i32);
            (!tirar.em(x, y)?).then(|| self.cores.em(x, y)).flatten()
        }).filter(|c| matches!(c, Cor::Castanho | Cor::Azul));
        let novas: Vec<(usize, Rgb, Cor)> = (0..tirar.v.len()).into_par_iter().filter(|&k| tirar.v[k]).map(|k| {
            let (x, y) = ((k % tirar.largura) as i32, (k / tirar.largura) as i32);
            let ponte = (0..8).find_map(|a| {
                let (s, c) = (a as f32 * std::f32::consts::PI / 8.0).sin_cos();
                traco(x, y, [c, s]).filter(|&t| traco(x, y, [-c, -s]) == Some(t))
            });
            match ponte {
                Some(t) => (k, self.paleta.de(t), t),
                None => {
                    let o = origem.get(&k).copied().unwrap_or(k);
                    // Entre um ponto branco e um traço preto, a orla do traço continua escura.
                    let luz = if claras { (self.claridade.v[k] / self.claridade.v[o]).min(1.0) } else { 1.0 };
                    if luz > ESCURO { (k, self.rgb.v[o], self.cores.v[o]) } else { (k, self.rgb.v[o].map(|c| c * luz), self.cores.v[k]) }
                }
            }
        }).collect();
        for (k, rgb, cor) in novas {
            (self.rgb.v[k], self.cores.v[k], self.apagado.v[k]) = (rgb, cor, true);
            self.claridade.v[k] = rgb[0].max(rgb[1]).max(rgb[2]);
        }
    }

    /// Os píxeis da imagem recebida em que se apagou alguma coisa.
    fn tramas(&self, k: usize) -> Mascara {
        let (l, a) = (self.largura() / k, self.altura() / k);
        let v = (0..l * a).map(|i| (0..k * k).any(|s| self.apagado.v[((i / l) * k + s / k) * l * k + (i % l) * k + s % k])).collect();
        Grelha { largura: l, altura: a, v }
    }

    /// 1 na cor indicada, 0 a partir da distância `longe`.
    fn tinta(&self, cor: Cor, perto: f32, longe: f32) -> Grelha<f32> {
        let t = self.paleta.de(cor);
        self.rgb.de(|c| {
            let d = (0..3).map(|e| (c[e] - t[e]).abs()).fold(0.0, f32::max);
            ((longe - d) / (longe - perto)).clamp(0.0, 1.0)
        })
    }

    /// Onde um símbolo tapa o que está por baixo.
    fn escondido(&self, achados: &[Achado]) -> Mascara {
        let mut m = Mascara::nova(self.largura(), self.altura(), false);
        for a in achados {
            let raio = match a.codigo {
                "417" => 0.74,
                "418" | ARVORE_ESCURA => 0.46,
                "419" => 0.9,
                "313" => 0.68,
                "311" => 0.66,
                "526" | "530" => 0.62,
                _ => continue,
            };
            m.disco([a.x, a.y], raio * self.mm);
        }
        // Um edifício pode tapar parte da árvore, e não o contrário: a cor dele está à vista.
        let outras = self.cores.de(|c| !c.de_traco() && c != Cor::Branco);
        let (etiquetas, manchas) = m.e(&outras).abrir(1.6).manchas(false);
        // Com o contorno preto dele.
        let tapam = etiquetas.de(|e| e > 0 && manchas[e as usize - 1].area as f64 > 0.03 * self.mm * self.mm).dilatar(0.2 * self.mm);
        m.menos(&tapam)
    }
}

/// O píxel liso mais próximo de cada um dos que se vão tirar, se houver algum a menos do que `alcance`.
fn origens(tirar: &Mascara, lisa: &Mascara, alcance: i32) -> HashMap<usize, usize> {
    const LADO: i32 = 256;
    let (l, a) = (tirar.largura as i32, tirar.altura as i32);
    let ladrilhos: Vec<(i32, i32)> = (0..a).step_by(LADO as usize).flat_map(|y| (0..l).step_by(LADO as usize).map(move |x| (x, y))).collect();
    ladrilhos.par_iter().flat_map_iter(|&(x, y)| {
        let dentro = Janela { x0: x, y0: y, x1: (x + LADO).min(l), y1: (y + LADO).min(a) };
        let mut saida = Vec::new();
        if tirar.recortar(dentro).conta() > 0 {
            let j = Janela { x0: (x - alcance).max(0), y0: (y - alcance).max(0), x1: (dentro.x1 + alcance).min(l), y1: (dentro.y1 + alcance).min(a) };
            let falta = lisa.recortar(j).com(&tirar.recortar(j), |lisa, tirar| !lisa || tirar);
            let (distancia, origem) = falta.distancias();
            for y in dentro.y0..dentro.y1 {
                for x in dentro.x0..dentro.x1 {
                    let k = (y - j.y0) as usize * falta.largura + (x - j.x0) as usize;
                    if tirar.em(x, y) == Some(true) && distancia.v[k] < 1e11 {
                        let o = origem[k] as i32;
                        let (ox, oy) = (j.x0 + o % falta.largura as i32, j.y0 + o / falta.largura as i32);
                        saida.push(((y * l + x) as usize, (oy * l + ox) as usize));
                    }
                }
            }
        }
        saida
    }).collect()
}

/// Os objetos reconhecidos na imagem, em píxeis dela. As medidas de símbolos que forem próprias deste
/// mapa ficam escritas no ficheiro.
pub fn reconhecer(imagem: &Imagem, ppp: f64, ficheiro: &mut Ficheiro) -> Resultado<Reconhecido> {
    let (o, k) = Observada::nova(imagem, ppp);
    interpretar(o, k, ppp, ficheiro)
}

/// Uma função que lê só uma parte da imagem, com cada píxel dividido em tantas partes de lado, para reler as zonas
/// problemáticas. As cores são as do mapa inteiro.
pub fn leitor(imagem: &Imagem, ppp: f64, ficheiro: &Ficheiro) -> impl Fn(Janela, usize) -> Vec<Objeto> + Sync {
    let paleta = Paleta::aprender(imagem);
    let (imagem, ficheiro) = (imagem.recortar(Janela { x0: 0, y0: 0, x1: imagem.largura as i32, y1: imagem.altura as i32 }), ficheiro.so_simbolos());
    move |j, k| {
        let o = Observada::ampliada(&imagem.recortar(j), ppp, k, paleta.clone());
        let mut objetos = interpretar(o, k, ppp, &mut ficheiro.clone()).map_or_else(|_| Vec::new(), |r| r.objetos);
        for v in objetos.iter_mut().flat_map(|o| &mut o.aneis).flatten() {
            (v.x, v.y) = (v.x + j.x0 as f64, v.y + j.y0 as f64);
        }
        objetos
    }
}

fn interpretar(mut o: Observada, k: usize, ppp: f64, ficheiro: &mut Ficheiro) -> Resultado<Reconhecido> {
    let (ferrovias, sobre_ferrovias) = ferrovia::extrair(&mut o, ficheiro);
    let contornos = linhas::contornos_roxos(&o);
    let tramas = tramas::extrair(&mut o, &contornos);
    let mut achados = o.procurar_vegetacao();
    if let Some(verde) = o.separar_arvores_escuras(&mut achados) {
        acrescentar_arvore_escura(ficheiro, verde)?;
    }
    achados.extend(o.procurar_aros());
    achados.extend(o.procurar_cruzes());
    // O azul dentro de um aro é a água de uma fonte redonda, e não o símbolo com pontas.
    let (fontes, estrelas): (Vec<Achado>, Vec<Achado>) = o.procurar_agua().into_iter()
        .partition(|a| achados.iter().any(|b| matches!(b.codigo, "526" | "530") && (a.x - b.x).hypot(a.y - b.y) < 0.4 * o.mm));
    achados.extend(estrelas);
    let mut a_vista = Mascara::nova(o.largura(), o.altura(), false);
    fontes.iter().for_each(|a| a_vista.disco([a.x, a.y], 0.4 * o.mm));
    let escondido = o.escondido(&achados).menos(&a_vista);
    let mut superficies = areas::mapa_de_areas(&o.cores, &escondido, o.mm);
    escadas::pintar(&o.cores, &mut superficies, o.mm);
    // Ao lado de uma passagem inferior há filas de poucos triângulos.
    let passagens = tramas.iter().filter(|t| t.codigo.starts_with("512.8"))
        .fold(Mascara::nova(o.largura(), o.altura(), false), |m, t| m.ou(&t.zona)).dilatar(1.2 * o.mm);
    let soltas = areas::juntar_tramas(&mut superficies, tramas, o.mm);

    let area = |codigo: &str, aneis| Objeto { codigo: codigo.into(), tipo: Tipo::Area, aneis, angulo: 0.0 };
    let areas: Vec<(&str, Vec<Anel>)> = areas::extrair_areas(&superficies, &o.cores, &escondido, &o.apagado, o.mm).into_iter()
        .filter(|a| a.0 != "405").collect(); // o papel já é branco
    // Enquanto se procura o resto, as áreas não têm os pontos, tal como a imagem limpa.
    let mut objetos: Vec<Objeto> = areas.iter().map(|(codigo, aneis)| area(areas::sem_trama(codigo), aneis.clone())).collect();
    objetos.extend(achados.iter().map(|a| Objeto {
        codigo: a.codigo.into(), tipo: Tipo::Ponto, aneis: vec![vec![Vertice::novo(a.x, a.y)]], angulo: a.angulo,
    }));

    let ampliada = Imagem { largura: o.largura(), altura: o.altura(), rgb: o.rgb.v.iter().map(|c| c.map(|v| v.round() as u8)).collect() };
    let mut mapa = Mapa::novo(ampliada, Some(o.apagado.v.iter().map(|a| !a).collect()), ficheiro.conjunto.clone(), &objetos, ppp * k as f64)?;
    mapa.amostrar(2, false);
    // Os traços ainda não estão no mapa: a cor deles vem da paleta.
    let da_paleta = [("101", Cor::Castanho), ("305", Cor::Azul), ("410", Cor::Verde), ("708", Cor::RoxoEscuro)];
    mapa.aprender_cores_sabendo(&da_paleta.map(|(codigo, cor)| (codigo, o.paleta.de(cor))));
    linhas::acrescentar(&o, &superficies, &passagens, &contornos, &mut mapa, ficheiro)?;

    let mut objetos = mapa.objetos();
    objetos.iter_mut().zip(&areas).for_each(|(o, a)| o.codigo = a.0.into());
    vedacoes::juntar_riscos(&mut objetos, o.mm);
    areas::contornos_da_agua(&mut objetos, &superficies, o.mm);
    tracejados::acertar(&mut objetos, &ficheiro.conjunto, |p| o.claridade.valor(p), o.mm);
    vedacoes::acertar_escarpas(&mut objetos, |p| o.claridade.valor(p) < 100.0, o.mm);
    objetos.extend(ferrovias);
    objetos.extend(soltas.into_iter().map(|(codigo, aneis)| area(&codigo, aneis)));
    objetos.iter_mut().flat_map(|o| &mut o.aneis).for_each(|a| reduzir(a, k));
    // Ao contrário das tramas, as linhas de caminho de ferro têm de coincidir com o desenho.
    o.apagado = o.apagado.menos(&sobre_ferrovias);
    Ok(Reconhecido { objetos, tramas: o.tramas(k) })
}

/// Passa da imagem ampliada para a original.
fn reduzir(anel: &mut Anel, k: usize) {
    let k = k as f64;
    anel.iter_mut().for_each(|v| (v.x, v.y) = ((v.x + 0.5) / k - 0.5, (v.y + 0.5) / k - 0.5));
}
