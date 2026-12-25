use mapcomposer_comum::reler::Ciclo;
use mapcomposer_isom::{converter_com, desenho, imagem, omap::*, Convertido};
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
        return Err("Uso: mapcomposer-isom IMAGEM.png SIMBOLOS.omap PPP ESCALA SAIDA [PASSOS [CICLO]]".into());
    };
    let numero = |t: &str| t.parse::<f64>().map_err(|_| format!("Número inválido: {t}"));
    let (ppp, escala) = (numero(ppp)?, numero(escala)?);
    let inicio = Instant::now();
    let original = imagem::abrir(Path::new(entrada))?;
    let ciclo = Ciclo::default().com(passos.get(1).map_or("", |p| p.as_str()))?;
    let passos = passos.first().map_or("", |p| p.as_str());
    let ficheiro = format!("{saida}.omap");
    let c = converter_com(&original, Path::new(simbolos), ppp, escala, passos, &ciclo, Path::new(&ficheiro))?;
    gravar(&c.modelo.preencher(&c.objetos)?, Path::new(&ficheiro))?;
    let Convertido { modelo, igual, objetos, paleta, tramas, avivamento: k, limpa: i } = c;
    let d = desenho::Desenho::novo(&igual, &paleta).imagem(&objetos, i.w, i.h);
    let d = imagem::avivar(&d, k);
    if std::env::var("VER").is_ok() {
        gravar(&igual.preencher(&objetos)?, Path::new(&format!("{saida}-igual.omap")))?;
    }
    let todas = desenho::diferenca(&original, &d);
    let falhas = (todas.0.menos(&tramas), todas.1.menos(&tramas));
    println!("Diferença para a imagem: {:.3}%; sem as tramas de linhas: {:.3}%", desenho::erro(&original, &d, &todas), desenho::erro(&original, &d, &falhas));
    match modelo.para_ocad(&objetos, [i.w as f64 / 2.0, i.h as f64 / 2.0], true)? {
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
