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
mod linhas;
mod taludes;
mod tracos;

use mapcomposer_comum::geometria::{Anel, Vertice};
use mapcomposer_comum::manchas::{Grelha, Mascara};
use mapcomposer_comum::mapa::{Imagem, Mapa, Rgb};
use mapcomposer_comum::omap::{Ficheiro, Objeto, Resultado, Tipo};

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
}

impl Observada {
    pub fn nova(imagem: &Imagem, ppp: f64) -> (Self, usize) {
        let k = (PPP_MINIMO / ppp).ceil().max(1.0) as usize;
        let paleta = Paleta::aprender(imagem);
        let rgb = ampliar(imagem, k);
        let cores = classificar(&rgb, &paleta);
        let claridade = rgb.de(|c| c[0].max(c[1]).max(c[2]));
        (Observada { mm: ppp / 25.4 * k as f64, rgb, paleta, cores, claridade }, k)
    }

    pub fn largura(&self) -> usize {
        self.rgb.largura
    }

    pub fn altura(&self) -> usize {
        self.rgb.altura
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
                "418" => 0.46,
                "419" => 0.9,
                "313" => 0.68,
                "311" => 0.66,
                "526" | "530" => 0.54,
                _ => continue,
            };
            m.disco([a.x, a.y], raio * self.mm);
        }
        m
    }
}

/// Os objetos reconhecidos na imagem, em píxeis dela.
pub fn reconhecer(imagem: &Imagem, ppp: f64, ficheiro: &Ficheiro) -> Resultado<Vec<Objeto>> {
    let (o, k) = Observada::nova(imagem, ppp);
    let mut achados = o.procurar_vegetacao();
    achados.extend(o.procurar_aros());
    achados.extend(o.procurar_cruzes());
    achados.extend(o.procurar_agua());
    let escondido = o.escondido(&achados);
    let superficies = areas::mapa_de_areas(&o.cores, &escondido, o.mm);

    let mut objetos: Vec<Objeto> = areas::extrair_areas(&superficies, &escondido, o.mm).into_iter()
        .filter(|a| a.0 != "405") // o papel já é branco
        .map(|(codigo, aneis)| Objeto { codigo: codigo.into(), tipo: Tipo::Area, aneis, angulo: 0.0 }).collect();
    objetos.extend(achados.iter().map(|a| Objeto {
        codigo: a.codigo.into(), tipo: Tipo::Ponto, aneis: vec![vec![Vertice::novo(a.x, a.y)]], angulo: a.angulo,
    }));

    let ampliada = Imagem { largura: o.largura(), altura: o.altura(), rgb: o.rgb.v.iter().map(|c| c.map(|v| v.round() as u8)).collect() };
    let mut mapa = Mapa::novo(ampliada, None, ficheiro.conjunto.clone(), &objetos, ppp * k as f64)?;
    mapa.amostrar(2, false);
    // Os traços ainda não estão no mapa: a cor deles vem da paleta.
    let da_paleta = [("101", Cor::Castanho), ("305", Cor::Azul), ("410", Cor::Verde), ("708", Cor::RoxoEscuro)];
    mapa.aprender_cores_sabendo(&da_paleta.map(|(codigo, cor)| (codigo, o.paleta.de(cor))));
    linhas::acrescentar(&o, &superficies, &mut mapa);

    let mut objetos = mapa.objetos();
    objetos.iter_mut().flat_map(|o| &mut o.aneis).for_each(|a| reduzir(a, k));
    Ok(objetos)
}

/// Passa da imagem ampliada para a original.
fn reduzir(anel: &mut Anel, k: usize) {
    let k = k as f64;
    anel.iter_mut().for_each(|v| (v.x, v.y) = ((v.x + 0.5) / k - 0.5, (v.y + 0.5) / k - 0.5));
}
