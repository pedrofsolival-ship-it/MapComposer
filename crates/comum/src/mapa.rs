//! O mapa obtido e a imagem com que se compara.

use std::collections::HashMap;
use std::sync::Arc;

use rayon::prelude::*;

use crate::cores::Cores;
use crate::desenho::{Desenhador, Forma, Janela, Tela, FINO};
use crate::geometria::{Anel, Caixa};
use crate::medida::erro_do_pixel;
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

    pub(crate) fn tracejada(&self) -> bool {
        self.tipo == Tipo::Linha && matches!(&*self.simbolo, Simbolo::Linha(l) if l.tracejado.is_some())
    }

    pub fn com_simbolo(&self, d: &Desenhador, simbolo: Arc<Simbolo>) -> Self {
        Peca::nova(d, self.codigo.clone(), simbolo, self.tipo, self.aneis.clone(), self.angulo)
    }

    pub fn com_aneis(&self, d: &Desenhador, aneis: Vec<Anel>) -> Self {
        Peca::nova(d, self.codigo.clone(), self.simbolo.clone(), self.tipo, aneis, self.angulo)
    }
}

pub type Rgb = [f32; 3];

/// A partir daqui, uma cor não é preto nem o meio-tom de um traço preto.
const CLARO: f32 = 140.0;

/// O preto dos traços.
pub(crate) fn escura(c: &Rgb) -> bool {
    c.iter().all(|&v| v < 60.0)
}

fn maior(c: Rgb) -> f32 {
    c[0].max(c[1]).max(c[2])
}

pub struct Mapa {
    /// A imagem, tal como foi recebida.
    pub imagem: Imagem,
    /// A imagem sem o avivamento dos contornos: é com ela que o desenho se ajusta.
    alvo: Vec<Rgb>,
    pub nitidez: Nitidez,
    /// Píxeis que contam: os das tramas ficam de fora.
    pub conta: Vec<bool>,
    /// Se o preto desenhado onde a trama não o tem é um erro, apesar de o píxel não contar.
    pub ver_preto_nas_tramas: bool,
    /// Se a calibração também mede os riscos e pontos ao longo das linhas.
    pub calibrar_riscos: bool,
    /// Os pontos das tramas de cada símbolo: o raio e os centros. Não se comparam com a imagem, mas mostram por onde
    /// passa o limite da área, que nada mais marca.
    pub pontos_das_tramas: HashMap<String, (f64, Vec<crate::geometria::Ponto>)>,
    pub desenhador: Desenhador,
    pub conjunto: Arc<Conjunto>,
    /// Píxeis por milímetro.
    pub mm: f64,
    /// Subdivisões de cada lado do píxel: as mesmas com que a imagem foi feita, se se souberem.
    pub fino: usize,
    /// Cor de cada tinta, na imagem.
    pub cores: Cores,
    /// None: o objeto foi retirado.
    pub pecas: Vec<Option<Arc<Peca>>>,
    grelha: HashMap<(i32, i32), Vec<u32>>,
}

impl Mapa {
    pub fn novo(imagem: Imagem, conta: Option<Vec<bool>>, conjunto: Arc<Conjunto>, objetos: &[Objeto], ppp: f64) -> Resultado<Self> {
        let desenhador = Desenhador::novo(ppp);
        let cores = Cores::novas(&conjunto, &desenhador);
        let conta = conta.unwrap_or_else(|| vec![true; imagem.rgb.len()]);
        if conta.len() != imagem.rgb.len() {
            return Err("A máscara não tem o tamanho da imagem.".into());
        }
        let pecas = objetos.par_iter().map(|o| {
            let simbolo = conjunto.por_codigo.get(&o.codigo).ok_or_else(|| format!("Símbolo desconhecido: {}", o.codigo))?;
            Ok(Some(Arc::new(Peca::nova(&desenhador, o.codigo.as_str().into(), simbolo.clone(), o.tipo, o.aneis.clone(), o.angulo))))
        }).collect::<Resultado<Vec<_>>>()?;
        let alvo = Nitidez::default().desfazer(&imagem);
        let mut mapa = Mapa { imagem, alvo, nitidez: Nitidez::default(), conta, ver_preto_nas_tramas: true, calibrar_riscos: false, pontos_das_tramas: HashMap::new(), desenhador, conjunto, mm: ppp / 25.4, fino: FINO, cores, pecas, grelha: HashMap::new() };
        mapa.arrumar();
        Ok(mapa)
    }

    /// Muda o modo como se desenha: subdivisões do píxel e se os traços têm um número inteiro delas.
    pub fn amostrar(&mut self, fino: usize, inteiros: bool) {
        self.fino = fino;
        self.desenhador.grao = if inteiros { 1.0 / fino as f64 } else { 0.0 };
        self.desenhador.inteiro = false;
        self.preparar();
    }

    /// Dá aos traços com esta largura ou mais, em nós da grelha, a grossura da pena do Windows; zero deixa de o fazer.
    pub fn engrossar_com_a_direcao(&mut self, largura: i32) {
        self.desenhador.pena = largura;
        self.preparar();
    }

    /// Passa a desenhar com os pontos nos nós da grelha e a pena do Windows, ou deixa de o fazer. Só tem efeito quando
    /// os traços têm larguras inteiras e cada píxel as partes com que a procura nos nós trabalha.
    pub fn por_nos_nos(&mut self, sim: bool) {
        self.desenhador.inteiro = sim && self.desenhador.grao > 0.0 && self.fino == crate::mascara::PARTES;
        self.preparar();
    }

    /// Se está a desenhar com os pontos nos nós da grelha.
    pub fn nos_nos(&self) -> bool {
        self.desenhador.inteiro
    }

    /// Refaz as formas de todos os objetos, depois de mudar o modo de desenhar ou os símbolos.
    pub(crate) fn preparar(&mut self) {
        let d = self.desenhador;
        self.pecas.par_iter_mut().flatten().for_each(|p| Arc::make_mut(p).preparar(&d));
        self.arrumar();
    }

    /// Passa a usar outra versão dos símbolos, com os mesmos códigos.
    pub fn trocar_conjunto(&mut self, conjunto: Arc<Conjunto>) {
        self.pecas.par_iter_mut().flatten().for_each(|p| {
            if let Some(s) = conjunto.por_codigo.get(&*p.codigo) {
                Arc::make_mut(p).simbolo = s.clone();
            }
        });
        self.conjunto = conjunto;
        self.preparar();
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
                    let c = self.cores.de(p);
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

    /// Se o píxel é de uma trama, que o desenho não tem, mas se vê que não há lá preto: o preto imprime-se por cima
    /// de tudo, e um traço não pode alargar para lá.
    pub fn sem_preto(&self, x: i32, y: i32) -> bool {
        self.ver_preto_nas_tramas && !self.conta(x, y) && maior(self.alvo(x, y)) > CLARO
    }

    /// Quanto está errada a cor desenhada num píxel.
    pub fn erro(&self, x: i32, y: i32, cor: Rgb) -> f32 {
        let alvo = self.alvo(x, y);
        if self.conta(x, y) || self.sem_preto(x, y) && maior(cor) < 0.55 * maior(alvo) { erro_do_pixel(cor, alvo) } else { 0.0 }
    }

    /// 1 se a cor desenhada num píxel não for a da imagem, por pouco que seja; até 10 níveis, a parte deles.
    pub fn outro_tom(&self, x: i32, y: i32, cor: Rgb) -> f32 {
        let alvo = self.alvo(x, y);
        if self.conta(x, y) { (0..3).map(|e| (cor[e] - alvo[e]).abs() / 10.0).fold(0.0, f32::max).min(1.0) } else { 0.0 }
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

    /// Índices dos objetos do mapa que podem tocar na janela.
    pub fn indices(&self, j: Janela) -> impl Iterator<Item = usize> {
        let mut indices: Vec<u32> = Vec::new();
        for y in (j.y0 as f64 / CELULA) as i32..=((j.y1 - 1) as f64 / CELULA) as i32 {
            for x in (j.x0 as f64 / CELULA) as i32..=((j.x1 - 1) as f64 / CELULA) as i32 {
                indices.extend(self.mapa.grelha.get(&(x, y)).into_iter().flatten());
            }
        }
        indices.sort_unstable();
        indices.dedup();
        indices.into_iter().map(|i| i as usize)
    }

    /// Objetos que tocam na janela, exceto o indicado.
    pub fn vizinhos(&self, j: Janela, fora: Option<usize>) -> Vec<&Arc<Peca>> {
        let caixa = j.caixa();
        let antigas = self.indices(j).filter(|&i| Some(i) != fora).filter_map(|i| self.peca(i));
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

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_se_usam_os_nos_com_as_partes_da_procura() {
        let imagem = Imagem { largura: 20, altura: 20, rgb: vec![[255; 3]; 400] };
        let conjunto = Conjunto { por_codigo: HashMap::new(), cores: [(0, [0; 3])].into(), nomes_das_cores: HashMap::new() };
        let mut mapa = Mapa::novo(imagem, None, Arc::new(conjunto), &[], 300.0).unwrap();
        // Uma imagem sem orlas suavizadas lê-se sem dividir os píxeis: a procura nos nós não serve.
        for (fino, serve) in [(1, false), (2, true), (3, false)] {
            mapa.amostrar(fino, true);
            mapa.por_nos_nos(true);
            assert_eq!(mapa.nos_nos(), serve, "{fino}");
        }
    }
}
