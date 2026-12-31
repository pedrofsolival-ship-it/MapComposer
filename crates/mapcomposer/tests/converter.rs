//! A linha de comandos, tal como a pessoa a usa.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Papel branco com três curvas de nível e um muro, a 254 pontos por polegada (10 píxeis por milímetro).
fn imagem(nome: &str) -> PathBuf {
    let pasta = std::env::temp_dir().join(format!("mapcomposer-ensaio-{}-{nome}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    let mut i = image::RgbImage::from_pixel(700, 500, image::Rgb([255; 3]));
    for (x, y, c) in i.enumerate_pixels_mut() {
        let onda = 20.0 * (x as f64 / 40.0).sin();
        if [100.0, 160.0, 220.0].iter().any(|a| (y as f64 - a - onda).abs() < 1.1) {
            *c = image::Rgb([200, 100, 20]);
        }
        if (300..304).contains(&y) && (50..650).contains(&x) {
            *c = image::Rgb([0; 3]);
        }
    }
    let caminho = pasta.join("mapa.png");
    i.save(&caminho).unwrap();
    caminho
}

fn correr(imagem: &Path, resto: &[&str]) -> (bool, String) {
    let s = Command::new(env!("CARGO_BIN_EXE_mapcomposer")).arg("converter").arg("--imagem").arg(imagem).args(resto).output().unwrap();
    (s.status.success(), String::from_utf8_lossy(&[s.stdout, s.stderr].concat()).into_owned())
}

fn largura_em_mm(omap: &Path) -> f64 {
    let f = mapcomposer_comum::omap::Ficheiro::abrir(omap).unwrap();
    let x: Vec<f64> = f.objetos(25.4).iter().flat_map(|o| o.aneis.iter().flatten().map(|v| v.x)).collect();
    x.iter().copied().fold(f64::MIN, f64::max) - x.iter().copied().fold(f64::MAX, f64::min)
}

#[test]
fn as_duas_normas_convertem_se_com_o_mesmo_comando() {
    for (norma, resto) in [("sprint", &[][..]), ("floresta", &["--norma", "floresta", "--escala", "10000"])] {
        let i = imagem(norma);
        let (bem, texto) = correr(&i, &[&["--ppp", "254", "--modo", "rapido"], resto].concat());
        assert!(bem, "{norma}: {texto}");
        // O nome por omissão fica ao lado da imagem e não tapa um .ocd que já lá esteja.
        let saida = i.with_file_name("mapa-convertido.ocd");
        assert!(texto.contains("mapa-convertido.ocd") && std::fs::read(&saida).unwrap().starts_with(&[0xad, 0x0c]), "{norma}: {texto}");
        std::fs::remove_dir_all(i.parent().unwrap()).unwrap();
    }
}

#[test]
fn um_recorte_converte_so_essa_parte() {
    let i = imagem("recorte");
    let saida = i.with_file_name("parte.omap");
    let (bem, texto) = correr(&i, &["--ppp", "254", "--modo", "rapido", "--recorte", "100,50,300,300", "--saida", saida.to_str().unwrap()]);
    assert!(bem, "{texto}");
    let largura = largura_em_mm(&saida);
    assert!((largura - 30.0).abs() < 0.3, "{largura}");
    std::fs::remove_dir_all(i.parent().unwrap()).unwrap();
}

#[test]
fn so_as_curvas_de_nivel_no_sitio_certo() {
    let i = imagem("curvas");
    let saida = i.with_file_name("curvas.omap");
    let (bem, texto) = correr(&i, &["--ppp", "254", "--modo", "rapido", "--so", "curvas", "--saida", saida.to_str().unwrap()]);
    assert!(bem, "{texto}");
    let objetos = mapcomposer_comum::omap::Ficheiro::abrir(&saida).unwrap().objetos(254.0);
    assert!(objetos.len() == 3 && objetos.iter().all(|o| o.codigo == "101"), "{:?}", objetos.iter().map(|o| (&o.codigo, o.aneis[0].first(), o.aneis[0].last())).collect::<Vec<_>>());
    // Cada ponto das curvas cai na onda que se desenhou.
    for v in objetos.iter().flat_map(|o| mapcomposer_comum::geometria::achatar(&o.aneis[0])) {
        let onda = 20.0 * (v[0] / 40.0).sin();
        let desvio = [100.0, 160.0, 220.0].iter().map(|a| (v[1] - a - onda).abs()).fold(f64::MAX, f64::min);
        assert!(desvio < 1.0, "{v:?}: {desvio} px");
    }
    std::fs::remove_dir_all(i.parent().unwrap()).unwrap();
}

#[test]
fn o_que_nao_faz_sentido_diz_se_logo() {
    let i = imagem("erros");
    for (resto, parte) in [
        (&["--norma", "praia"][..], "sprint"), (&["--escala", "123"], "1:4000"), (&["--modo", "lento"], "rapido"),
        (&["--ppp", "254", "--recorte", "1,2,3"], "X,Y,LARGURA,ALTURA"), (&["--ppp", "254", "--recorte", "9000,0,100,100"], "fora da imagem"),
        (&["--ppp", "254", "--norma", "floresta", "--passos", "r"], "--passos"), (&[], "--ppp"),
    ] {
        let (bem, texto) = correr(&i, resto);
        assert!(!bem && texto.contains(parte), "{resto:?}: {texto}");
    }
    std::fs::remove_dir_all(i.parent().unwrap()).unwrap();
}
