//! Conversão de imagens de mapas de floresta, com os símbolos da norma ISOM 2017-2.
//!
//! As medidas são as da norma, na escala base de 1:15 000. `u` é o número de píxeis por
//! milímetro da norma: num mapa a 1:7500 os símbolos são ampliados a 200% e `u` duplica.

use std::path::Path;

use mapcomposer_comum::desenho::Janela;
use mapcomposer_comum::geometria::Caixa;
use mapcomposer_comum::progresso;
use mapcomposer_comum::recorte::recortar;
use mapcomposer_comum::reler::Ciclo;

pub mod acerto;
pub mod areas;
pub mod converter;
pub mod curvas;
pub mod desenho;
pub mod discos;
pub mod grafo;
pub mod imagem;
pub mod linhas;
pub mod morfologia;
pub mod omap;
pub mod origem;
pub mod tintas;
pub mod tramas;

pub const ESCALA_BASE: f64 = 15000.0;

pub fn pixeis_por_unidade(ppp: f64, escala: f64) -> f64 {
    ppp / 25.4 * ESCALA_BASE / escala
}

/// Quanto se amplia a imagem antes de a reconhecer.
fn ampliacao(u: f64) -> f64 {
    std::env::var("AMPLIAR").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(if u < 20.0 { 2.0 } else { 1.0 })
}

/// Os passos do acerto de uma conversão completa.
pub const PASSOS: &str = "rrdrzjscapfzjcapfkmpmpl";
/// Os mesmos, sem reler as zonas problemáticas nem procurar sair dos patamares: o que mais demora para o que melhora.
pub const PASSOS_RAPIDOS: &str = "rrdrjscapjcapfkpl";
/// Quanto demora o reconhecimento, em segundos: medido, como os passos, no mapa de Mira Norte.
const RECONHECER: f64 = 14.0;

/// Quanto demora cada passo, em segundos.
fn tempo(passo: char) -> f64 {
    match passo {
        'z' => 95.0,
        'm' => 40.0,
        'a' => 30.0,
        'p' => 20.0,
        'c' => 8.0,
        'r' => 5.0,
        'd' => 5.0,
        'f' | 'k' | 's' => 2.0,
        _ => 1.0,
    }
}

/// Os ajustes do ciclo na ISOM. Sem as hipóteses de outro símbolo: um só traço de um caminho 504 é igual a uma estrada
/// 503, e a imagem não os distingue.
pub fn ciclo() -> Ciclo {
    Ciclo { hipoteses: 0, ..Ciclo::default() }
}

/// Uma imagem convertida.
pub struct Convertido {
    /// Os símbolos com as medidas da norma.
    pub modelo: omap::Modelo,
    /// Os símbolos com as medidas da imagem.
    pub igual: omap::Modelo,
    pub objetos: Vec<omap::Objeto>,
    pub paleta: tintas::Paleta,
    pub tramas: imagem::Mascara,
    pub avivamento: f32,
    /// A imagem sem o avivamento.
    pub limpa: imagem::Imagem,
}

/// O desenho do mapa, com o mesmo avivamento da imagem, e as diferenças para ela fora das tramas.
pub struct Comparado {
    pub desenho: imagem::Imagem,
    pub todas: (imagem::Mascara, imagem::Mascara),
    pub falhas: (imagem::Mascara, imagem::Mascara),
}

impl Convertido {
    pub fn comparar(&self, original: &imagem::Imagem) -> Comparado {
        let d = desenho::Desenho::novo(&self.igual, &self.paleta).imagem(&self.objetos, original.w, original.h);
        let desenho = imagem::avivar(&d, self.avivamento);
        let todas = desenho::diferenca(original, &desenho);
        let falhas = (todas.0.menos(&self.tramas), todas.1.menos(&self.tramas));
        Comparado { desenho, todas, falhas }
    }

    /// Fica só o que está na caixa, em píxeis; o que passa a margem é cortado por ela.
    pub fn recortar(&mut self, caixa: &Caixa) {
        let objetos = std::mem::take(&mut self.objetos).into_iter().map(acerto::escrever).collect();
        self.objetos = recortar(objetos, caixa).into_iter().map(acerto::ler).collect();
    }
}

/// Converte uma imagem. Sem passos, fica só o reconhecimento; com eles, usa `ficheiro` pelo meio.
pub fn converter_imagem(original: &imagem::Imagem, simbolos: &Path, ppp: f64, escala: f64, passos: &str, ficheiro: &Path) -> Result<Convertido, String> {
    converter_com(original, simbolos, ppp, escala, passos, &ciclo(), ficheiro)
}

/// Como `converter_imagem`, com outros ajustes para o ciclo que relê as zonas problemáticas.
pub fn converter_com(original: &imagem::Imagem, simbolos: &Path, ppp: f64, escala: f64, passos: &str, ciclo: &Ciclo, ficheiro: &Path) -> Result<Convertido, String> {
    use morfologia::dilatar;
    let ate = |n: usize| {
        let soma = |n: usize| passos.chars().take(n).map(tempo).sum::<f64>();
        if n == 0 { 0.0 } else { (RECONHECER + soma(n - 1)) / (RECONHECER + soma(usize::MAX)) }
    };
    progresso::etapa("Reconhecer os símbolos", 0.0, ate(1));
    let k = imagem::avivamento(original);
    let i = imagem::desavivar(original, k);
    let mut u = pixeis_por_unidade(ppp, escala);
    // As regras do reconhecimento são para símbolos com um certo tamanho: os mais pequenos ampliam-se.
    let f = ampliacao(u);
    u *= f;
    let grande = if f == 1.0 { i.clone() } else { imagem::ampliar(&i, f) };
    let mut modelo = omap::Modelo::abrir(simbolos, escala, ppp * f)?;
    let (mut objetos, paleta, outros_tons, tramas, pontos, na_orla, limpa, malhas) = {
        let mut c = converter::Conversor::novo(&grande, u, &mut modelo);
        c.converter();
        let reduzir = |m: &imagem::Mascara| imagem::reduzir(m, f, i.w, i.h);
        // Só muda onde se tiraram pontos.
        let limpa = if f == 1.0 { c.limpa } else {
            let mudou = reduzir(&c.limpa.com(&grande, |a, b| a != b));
            let em = |p: usize| c.limpa.em(((p % i.w) as f64 * f).round() as usize, ((p / i.w) as f64 * f).round() as usize);
            imagem::Grelha { w: i.w, h: i.h, v: (0..i.v.len()).map(|p| if mudou.v[p] { em(p) } else { i.v[p] }).collect() }
        };
        (std::mem::take(&mut c.objetos), c.t.paleta, std::mem::take(&mut c.t.outros_tons), dilatar(&reduzir(&c.tramas), 2.0), dilatar(&reduzir(&c.pontos), 2.0), reduzir(&c.na_orla), limpa, c.malhas)
    };
    modelo.reduzir(f);
    objetos.iter_mut().for_each(|o| o.reduzir(f));
    let malhas = malhas.into_iter().map(|(codigo, raio, nos)| {
        let centros = nos.into_iter().map(|p| p.map(|v| v / f));
        (codigo.to_string(), (raio / f, centros.collect()))
    }).collect();
    let mut igual = modelo.como_na_imagem();
    if !passos.is_empty() {
        // As larguras contam como na imagem; ao gravar voltam a ser as da norma.
        omap::gravar(&igual.preencher(&objetos)?, ficheiro)?;
        // Só muda a imagem original onde se tiraram pontos.
        let mudou = dilatar(&limpa.com(&i, |a, b| a != b), 1.0);
        // Para reler um bocado: sem as tramas, que só se conhecem no mapa inteiro.
        let fundo = |c: imagem::Cor| {
            let longe = |t: usize| (0..3).map(|e| (c[e] as i32 - paleta[t][e] as i32).abs()).max();
            !matches!(tintas::TINTAS[(0..tintas::TINTAS.len()).min_by_key(|&t| longe(t)).unwrap()], tintas::Tinta::Preto | tintas::Tinta::Castanho)
        };
        let sem_tramas = limpa.com(&tramas, |c, t| if t && fundo(c) { paleta[tintas::Tinta::Branco as usize] } else { c });
        let modelos: Vec<omap::Modelo> = ciclo.niveis.iter().map(|&n| omap::Modelo::abrir(simbolos, escala, ppp * n as f64)).collect::<Result<_, _>>()?;
        let ler = |j: Janela, n: usize| -> Vec<mapcomposer_comum::omap::Objeto> {
            let (w, h) = (j.largura(), j.altura());
            let bocado = imagem::Grelha { w, h, v: (0..w * h).map(|p| sem_tramas.em(j.x0 as usize + p % w, j.y0 as usize + p / w)).collect() };
            let f = n as f64;
            let bocado = if n == 1 { bocado } else { imagem::ampliar(&bocado, f) };
            let mut modelo = modelos[ciclo.niveis.iter().position(|&m| m == n).unwrap_or(0)].clone();
            let t = tintas::Tintas::separar_com(&bocado, paleta, outros_tons.clone());
            let mut c = converter::Conversor::com_tintas(&bocado, t, pixeis_por_unidade(ppp, escala) * f, &mut modelo);
            c.converter();
            std::mem::take(&mut c.objetos).into_iter().map(|mut o| {
                o.reduzir(f);
                o.deslocar([j.x0 as f64, j.y0 as f64]);
                acerto::escrever(o)
            }).collect()
        };
        let mut limpa = imagem::avivar(&limpa, k);
        (0..limpa.v.len()).filter(|&p| !mudou.v[p]).for_each(|p| limpa.v[p] = original.v[p]);
        let comecar = |n: usize, nome: &str| progresso::etapa(nome, ate(n + 1), ate(n + 2));
        let (novos, medidos) = acerto::acertar(&ficheiro.to_string_lossy(), &limpa, &tramas.ou_tambem(&na_orla), &pontos, &malhas, ppp, pixeis_por_unidade(ppp, escala), passos, (&ler, ciclo), &comecar)?;
        objetos = novos;
        igual.trocar(medidos);
    }
    Ok(Convertido { modelo, igual, objetos, paleta, tramas, avivamento: k, limpa: i })
}
