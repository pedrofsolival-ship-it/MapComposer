//! O mapa obtido e a imagem com que se compara.

use std::collections::HashMap;
use std::sync::Arc;

use rayon::prelude::*;

use crate::desenho::{Desenhador, Forma, Janela, Tela, FINO, VAZIO};
use crate::geometria::{Anel, Caixa};
use crate::nitidez::Nitidez;
use crate::omap::{Objeto, Resultado, Tipo};
use crate::simbolos::{Conjunto, Simbolo};

const CELULA: f64 = 64.0;

pub struct Imagem {
    pub largura: usize,
    pub altura: usize,
    pub rgb: Vec<[u8; 3]>,
}

impl Imagem {
    /// Abre uma imagem; o que for transparente fica com a cor do papel.
    pub fn abrir(caminho: &str) -> Resultado<Self> {
        let mut leitor = image::ImageReader::open(caminho).map_err(|e| format!("{caminho}: {e}"))?
            .with_guessed_format().map_err(|e| format!("{caminho}: {e}"))?;
        leitor.no_limits();
        let rgba = leitor.decode().map_err(|e| format!("{caminho}: {e}"))?.into_rgba8();
        let (largura, altura) = (rgba.width() as usize, rgba.height() as usize);
        let rgb = rgba.pixels().map(|p| {
            let a = p[3] as u32;
            [0, 1, 2].map(|i| ((p[i] as u32 * a + 255 * (255 - a) + 127) / 255) as u8)
        }).collect();
        Ok(Imagem { largura, altura, rgb })
    }

    pub fn gravar(&self, caminho: &str) -> Resultado<()> {
        image::save_buffer(caminho, self.rgb.as_flattened(), self.largura as u32, self.altura as u32, image::ColorType::Rgb8)
            .map_err(|e| format!("{caminho}: {e}"))
    }

    pub fn recortar(&self, j: Janela) -> Imagem {
        let rgb = (j.y0..j.y1).flat_map(|y| self.linha(y, j).iter().copied()).collect();
        Imagem { largura: j.largura(), altura: j.altura(), rgb }
    }

    pub fn linha(&self, y: i32, j: Janela) -> &[[u8; 3]] {
        let inicio = y as usize * self.largura;
        &self.rgb[inicio + j.x0 as usize..inicio + j.x1 as usize]
    }
}

/// Um objeto com as suas formas prontas a desenhar.
#[derive(Clone)]
pub struct Peca {
    pub codigo: Arc<str>,
    pub simbolo: Arc<Simbolo>,
    pub tipo: Tipo,
    pub aneis: Vec<Anel>,
    pub angulo: f64,
    pub formas: Vec<Forma>,
    pub caixa: Caixa,
}

impl Peca {
    pub fn nova(d: &Desenhador, codigo: Arc<str>, simbolo: Arc<Simbolo>, tipo: Tipo, aneis: Vec<Anel>, angulo: f64) -> Self {
        let mut p = Peca { codigo, simbolo, tipo, aneis, angulo, formas: Vec::new(), caixa: Caixa::VAZIA };
        p.preparar(d);
        p
    }

    pub fn preparar(&mut self, d: &Desenhador) {
        self.formas = d.objeto(&self.simbolo, self.tipo, &self.aneis, self.angulo);
        self.caixa = self.formas.iter().fold(Caixa::VAZIA, |c, f| c.unir(f.caixa));
    }

    pub fn com_aneis(&self, d: &Desenhador, aneis: Vec<Anel>) -> Self {
        Peca::nova(d, self.codigo.clone(), self.simbolo.clone(), self.tipo, aneis, self.angulo)
    }
}

pub type Rgb = [f32; 3];

pub struct Mapa {
    /// A imagem, tal como foi recebida.
    pub imagem: Imagem,
    /// A imagem sem o avivamento dos contornos: é com ela que o desenho se ajusta.
    alvo: Vec<Rgb>,
    pub nitidez: Nitidez,
    /// Píxeis que contam: os das tramas ficam de fora.
    pub conta: Vec<bool>,
    pub desenhador: Desenhador,
    pub conjunto: Arc<Conjunto>,
    /// Píxeis por milímetro.
    pub mm: f64,
    /// Subdivisões de cada lado do píxel: as mesmas com que a imagem foi feita, se se souberem.
    pub fino: usize,
    /// Cor de cada prioridade, na imagem.
    pub cores: Box<[Rgb; 256]>,
    /// None: o objeto foi retirado.
    pub pecas: Vec<Option<Arc<Peca>>>,
    grelha: HashMap<(i32, i32), Vec<u32>>,
}

impl Mapa {
    pub fn novo(imagem: Imagem, conta: Option<Vec<bool>>, conjunto: Arc<Conjunto>, objetos: &[Objeto], ppp: f64) -> Resultado<Self> {
        let desenhador = Desenhador::novo(ppp);
        let mut cores = Box::new([[255.0; 3]; 256]);
        for (&p, c) in &conjunto.cores {
            cores[p as usize] = c.map(f32::from);
        }
        let conta = conta.unwrap_or_else(|| vec![true; imagem.rgb.len()]);
        if conta.len() != imagem.rgb.len() {
            return Err("A máscara não tem o tamanho da imagem.".into());
        }
        let pecas = objetos.par_iter().map(|o| {
            let simbolo = conjunto.por_codigo.get(&o.codigo).ok_or_else(|| format!("Símbolo desconhecido: {}", o.codigo))?;
            Ok(Some(Arc::new(Peca::nova(&desenhador, o.codigo.as_str().into(), simbolo.clone(), o.tipo, o.aneis.clone(), o.angulo))))
        }).collect::<Resultado<Vec<_>>>()?;
        let alvo = Nitidez::default().desfazer(&imagem);
        let mut mapa = Mapa { imagem, alvo, nitidez: Nitidez::default(), conta, desenhador, conjunto, mm: ppp / 25.4, fino: FINO, cores, pecas, grelha: HashMap::new() };
        mapa.arrumar();
        Ok(mapa)
    }

    /// Muda o modo como se desenha: subdivisões do píxel e se os traços têm um número inteiro delas.
    pub fn amostrar(&mut self, fino: usize, inteiros: bool) {
        self.fino = fino;
        self.desenhador.grao = if inteiros { 1.0 / fino as f64 } else { 0.0 };
        let d = self.desenhador;
        self.pecas.par_iter_mut().flatten().for_each(|p| Arc::make_mut(p).preparar(&d));
        self.arrumar();
    }

    pub fn definir_nitidez(&mut self, nitidez: Nitidez) {
        self.nitidez = nitidez;
        self.alvo = nitidez.desfazer(&self.imagem);
    }

    /// Volta a distribuir os objetos pelas células da grelha.
    pub fn arrumar(&mut self) {
        self.grelha.clear();
        for i in 0..self.pecas.len() {
            self.por_na_grelha(i);
        }
    }

    fn por_na_grelha(&mut self, i: usize) {
        let Some(p) = &self.pecas[i] else { return };
        // Com folga, para as deslocações pequenas não obrigarem a refazer a grelha.
        let limites = Caixa([0.0, 0.0, self.imagem.largura as f64, self.imagem.altura as f64]);
        let c = p.caixa.alargar(8.0);
        if p.caixa.vazia() || !c.toca(&limites) {
            return;
        }
        let celula = |v: f64, maximo: f64| (v.clamp(0.0, maximo) / CELULA) as i32;
        for y in celula(c.0[1], limites.0[3])..=celula(c.0[3], limites.0[3]) {
            for x in celula(c.0[0], limites.0[2])..=celula(c.0[2], limites.0[2]) {
                let lista = self.grelha.entry((x, y)).or_default();
                if !lista.contains(&(i as u32)) {
                    lista.push(i as u32);
                }
            }
        }
    }

    pub fn trocar(&mut self, i: usize, nova: Option<Peca>) {
        self.pecas[i] = nova.map(Arc::new);
        self.por_na_grelha(i);
    }

    pub fn acrescentar(&mut self, peca: Peca) -> usize {
        self.pecas.push(Some(Arc::new(peca)));
        self.por_na_grelha(self.pecas.len() - 1);
        self.pecas.len() - 1
    }

    pub fn objetos(&self) -> Vec<Objeto> {
        self.pecas.iter().flatten().map(|p| Objeto {
            codigo: p.codigo.to_string(), tipo: p.tipo, aneis: p.aneis.clone(), angulo: p.angulo,
        }).collect()
    }

    pub fn vista(&self) -> Vista<'_> {
        Vista { mapa: self, mudadas: HashMap::new(), novas: Vec::new() }
    }

    pub fn janela(&self, caixa: Caixa) -> Option<Janela> {
        Janela::de(caixa, self.imagem.largura, self.imagem.altura)
    }

    /// Divide o mapa em janelas quadradas.
    pub fn janelas(&self, lado: i32) -> Vec<Janela> {
        let (l, a) = (self.imagem.largura as i32, self.imagem.altura as i32);
        (0..a).step_by(lado as usize).flat_map(|y| (0..l).step_by(lado as usize).map(move |x| Janela {
            x0: x, y0: y, x1: (x + lado).min(l), y1: (y + lado).min(a),
        })).collect()
    }

    /// Passa das prioridades às cores, com os meios-tons das orlas.
    pub fn colorir(&self, tela: &Tela) -> Vec<Rgb> {
        let (l, a, fino) = (tela.janela.largura(), tela.janela.altura(), tela.fino);
        let mut saida = vec![[0.0; 3]; l * a];
        for (y, linha) in tela.v.chunks_exact(l * fino).enumerate() {
            let destino = &mut saida[(y / fino) * l..(y / fino + 1) * l];
            for (pixel, partes) in destino.iter_mut().zip(linha.chunks_exact(fino)) {
                for &p in partes {
                    let c = &self.cores[p as usize];
                    for e in 0..3 {
                        pixel[e] += c[e];
                    }
                }
            }
        }
        let peso = 1.0 / (fino * fino) as f32;
        saida.iter_mut().for_each(|p| p.iter_mut().for_each(|v| *v *= peso));
        saida
    }

    pub fn alvo(&self, x: i32, y: i32) -> Rgb {
        self.alvo[y as usize * self.imagem.largura + x as usize]
    }

    pub fn conta(&self, x: i32, y: i32) -> bool {
        self.conta[y as usize * self.imagem.largura + x as usize]
    }

    /// Dá a cada cor do mapa a cor que ela tem na imagem, medida onde o desenho a põe lisa.
    pub fn aprender_cores(&mut self) {
        type Amostras = HashMap<u8, [Vec<[u8; 3]>; 2]>;
        let vista = self.vista();
        let amostras: Amostras = self.janelas(500).par_iter().map(|&j| {
            let tela = vista.desenhar(j, None);
            let (l, a, fino) = (j.largura(), j.altura(), tela.fino);
            // Prioridade de cada píxel, se tiver uma só cor.
            let pura = |x: usize, y: usize| {
                let p = tela.v[y * fino * l * fino + x * fino];
                (0..fino * fino).all(|i| tela.v[(y * fino + i / fino) * l * fino + x * fino + i % fino] == p).then_some(p)
            };
            let puras: Vec<Option<u8>> = (0..l * a).map(|i| pura(i % l, i / l)).collect();
            let mut saida: Amostras = HashMap::new();
            for y in 1..a - 1 {
                for x in 1..l - 1 {
                    let Some(p) = puras[y * l + x] else { continue };
                    let (gx, gy) = (j.x0 + x as i32, j.y0 + y as i32);
                    if !vista.mapa.conta(gx, gy) {
                        continue;
                    }
                    let lisa = (0..9).all(|i| puras[(y + i / 3 - 1) * l + x + i % 3 - 1] == Some(p));
                    let lista = &mut saida.entry(p).or_default()[usize::from(!lisa)];
                    if lista.len() < 2000 || (x * 7 + y * 13) % 41 == 0 {
                        lista.push(vista.mapa.alvo(gx, gy).map(|v| v.round() as u8));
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
        });
        // As cores que o mapa imprime de forma igual partilham a medida, se lhes faltarem amostras.
        let mut grupos: HashMap<[u8; 3], Vec<[u8; 3]>> = HashMap::new();
        let mut medidas: HashMap<u8, Rgb> = HashMap::new();
        let impressa = |p: u8| self.conjunto.cores.get(&p).copied().unwrap_or([255; 3]);
        for (&p, [lisas, quase]) in &amostras {
            let grupo = grupos.entry(impressa(p)).or_default();
            grupo.extend(if lisas.len() >= 30 { lisas } else { quase });
            if lisas.len() >= 200 {
                medidas.insert(p, mediana(lisas));
            }
        }
        for &p in self.conjunto.cores.keys().chain([&VAZIO]) {
            if let Some(g) = grupos.get(&impressa(p)).filter(|g| g.len() >= 12) {
                medidas.entry(p).or_insert_with(|| mediana(g));
            }
        }
        for (p, c) in medidas {
            self.cores[p as usize] = c;
        }
    }

    /// O mapa desenhado como o programa de origem fez a imagem.
    pub fn desenhar(&self) -> Imagem {
        self.nitidez.avivar(self.desenhar_simples())
    }

    /// O mapa desenhado com as cores da imagem, sem avivar os contornos.
    pub fn desenhar_simples(&self) -> Imagem {
        let vista = self.vista();
        let partes: Vec<(Janela, Vec<Rgb>)> = self.janelas(500).par_iter()
            .map(|&j| (j, self.colorir(&vista.desenhar(j, None)))).collect();
        let mut rgb = vec![[255; 3]; self.imagem.rgb.len()];
        for (j, cores) in partes {
            for (y, linha) in cores.chunks_exact(j.largura()).enumerate() {
                let inicio = (j.y0 as usize + y) * self.imagem.largura + j.x0 as usize;
                for (d, c) in rgb[inicio..].iter_mut().zip(linha) {
                    *d = c.map(|v| v.round() as u8);
                }
            }
        }
        Imagem { largura: self.imagem.largura, altura: self.imagem.altura, rgb }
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

/// O mapa com as alterações feitas por um grupo de trabalho, que os outros ainda não veem.
pub struct Vista<'a> {
    pub mapa: &'a Mapa,
    pub mudadas: HashMap<usize, Option<Arc<Peca>>>,
    pub novas: Vec<Arc<Peca>>,
}

impl Vista<'_> {
    pub fn peca(&self, i: usize) -> Option<&Arc<Peca>> {
        match self.mudadas.get(&i) {
            Some(p) => p.as_ref(),
            None => self.mapa.pecas[i].as_ref(),
        }
    }

    /// Objetos que tocam na janela, exceto o indicado.
    pub fn vizinhos(&self, j: Janela, fora: Option<usize>) -> Vec<&Arc<Peca>> {
        let caixa = j.caixa();
        let mut indices: Vec<u32> = Vec::new();
        for y in (j.y0 as f64 / CELULA) as i32..=((j.y1 - 1) as f64 / CELULA) as i32 {
            for x in (j.x0 as f64 / CELULA) as i32..=((j.x1 - 1) as f64 / CELULA) as i32 {
                indices.extend(self.mapa.grelha.get(&(x, y)).into_iter().flatten());
            }
        }
        indices.sort_unstable();
        indices.dedup();
        let antigas = indices.into_iter().map(|i| i as usize).filter(|&i| Some(i) != fora).filter_map(|i| self.peca(i));
        antigas.chain(&self.novas).filter(|p| p.caixa.toca(&caixa)).collect()
    }

    /// Desenha uma janela, sem o objeto indicado.
    pub fn desenhar(&self, j: Janela, fora: Option<usize>) -> Tela {
        let mut tela = Tela::vazia(j, self.mapa.fino);
        for p in self.vizinhos(j, fora) {
            p.formas.iter().for_each(|f| tela.pintar(f));
        }
        tela
    }
}
