use mapcomposer_isom::{acerto, converter::Conversor, desenho, imagem, morfologia::dilatar, omap::*, pixeis_por_unidade};
use std::path::Path;
use std::time::Instant;

fn main() {
    if let Err(e) = correr() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn correr() -> Result<(), String> {
    let a: Vec<String> = std::env::args().collect();
    let [_, entrada, simbolos, ppp, escala, saida, passos @ ..] = &a[..] else {
        return Err("Uso: mapcomposer-isom IMAGEM.png SIMBOLOS.omap PPP ESCALA SAIDA [PASSOS]".into());
    };
    let numero = |t: &str| t.parse::<f64>().map_err(|_| format!("Número inválido: {t}"));
    let (ppp, escala) = (numero(ppp)?, numero(escala)?);
    let inicio = Instant::now();
    let i = imagem::abrir(Path::new(entrada))?;
    let k = imagem::avivamento(&i);
    eprintln!("avivamento {k:.3}, {:.1} s", inicio.elapsed().as_secs_f64());
    let original = i.clone();
    let i = imagem::desavivar(&i, k);
    let mut modelo = Modelo::abrir(Path::new(simbolos), escala, ppp)?;
    let (mut objetos, paleta, tramas, pontos, na_orla, limpa) = {
        let mut c = Conversor::novo(&i, pixeis_por_unidade(ppp, escala), &mut modelo);
        c.converter();
        (std::mem::take(&mut c.objetos), c.t.paleta, dilatar(&c.tramas, 2.0), dilatar(&c.pontos, 2.0), c.na_orla, c.limpa)
    };
    eprintln!("{} objetos, {:.1} s", objetos.len(), inicio.elapsed().as_secs_f64());
    gravar(&modelo.preencher(&objetos)?, Path::new(&format!("{saida}.omap")))?;
    let mut igual = modelo.como_na_imagem();
    let medir = |igual: &Modelo, objetos: &[Objeto]| {
        let d = desenho::Desenho::novo(igual, &paleta).imagem(objetos, i.w, i.h);
        let d = imagem::avivar(&d, k);
        let todas = desenho::diferenca(&original, &d);
        let falhas = (todas.0.menos(&tramas), todas.1.menos(&tramas));
        println!("Diferença para a imagem: {:.3}%; sem as tramas de linhas: {:.3}%", desenho::erro(&original, &d, &todas), desenho::erro(&original, &d, &falhas));
        (d, falhas)
    };
    let (mut d, mut falhas) = medir(&igual, &objetos);
    if let Some(p) = passos.first() {
        let ficheiro = format!("{saida}.omap");
        // As larguras contam como na imagem; ao gravar voltam a ser as da norma.
        gravar(&igual.preencher(&objetos)?, Path::new(&ficheiro))?;
        // Só muda a imagem original onde se tiraram pontos.
        let mudou = dilatar(&limpa.com(&i, |a, b| a != b), 1.0);
        let mut limpa = imagem::avivar(&limpa, k);
        (0..limpa.v.len()).filter(|&p| !mudou.v[p]).for_each(|p| limpa.v[p] = original.v[p]);
        let (novos, simbolos) = acerto::acertar(&ficheiro, &limpa, &tramas.ou_tambem(&na_orla), &pontos, ppp, p)?;
        objetos = novos;
        igual.trocar(simbolos);
        gravar(&modelo.preencher(&objetos)?, Path::new(&ficheiro))?;
        (d, falhas) = medir(&igual, &objetos);
    }
    match modelo.para_ocad(&objetos, [i.w as f64 / 2.0, i.h as f64 / 2.0])? {
        Some(m) => gravar(&m, Path::new(&format!("{saida}-ocad.omap")))?,
        None => eprintln!("As tramas não chegam para saber a origem das coordenadas: no OCAD ficam deslocadas."),
    }
    imagem::gravar(&d, Path::new(&format!("{saida}.png")))?;
    imagem::gravar(&tramas.mapa(|t| [t as u8 * 255; 3]), Path::new(&format!("{saida}-tramas.png")))?;
    // Vermelho: falta no mapa; azul: está a mais.
    let mut v = i.mapa(|c| c.map(|x| 200 + (x / 5)));
    for k in 0..v.v.len() {
        if falhas.0.v[k] {
            v.v[k] = [230, 0, 0];
        } else if falhas.1.v[k] {
            v.v[k] = [0, 60, 255];
        }
    }
    imagem::gravar(&v, Path::new(&format!("{saida}-falhas.png")))?;
    eprintln!("{:.1} s", inicio.elapsed().as_secs_f64());
    Ok(())
}
