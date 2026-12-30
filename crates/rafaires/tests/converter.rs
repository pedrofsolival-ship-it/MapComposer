//! O programa a converter num processo à parte, tal como a janela o chama.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

fn pasta(nome: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("rafaires-ensaio-{}-{nome}", std::process::id()));
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// Papel branco com curvas de nível e muros pretos, a 254 pontos por polegada (10 píxeis por milímetro).
fn imagem(p: &std::path::Path) -> PathBuf {
    let mut i = image::RgbImage::from_pixel(700, 500, image::Rgb([255; 3]));
    for (x, y, c) in i.enumerate_pixels_mut() {
        let onda = 20.0 * (x as f64 / 40.0).sin();
        if [100.0, 160.0, 220.0].iter().any(|a| (y as f64 - a - onda).abs() < 1.1) {
            *c = image::Rgb([200, 100, 20]);
        }
        if (300..304).contains(&y) && (50..650).contains(&x) || (400..404).contains(&x) && (300..450).contains(&y) {
            *c = image::Rgb([0; 3]);
        }
    }
    let caminho = p.join("ensaio.png");
    i.save(&caminho).unwrap();
    caminho
}

fn comecar(p: &std::path::Path, resto: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_rafaires")).arg("--converter").arg(imagem(p)).arg(p).args(resto)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap()
}

fn linhas(c: &mut Child) -> Vec<String> {
    BufReader::new(c.stdout.take().unwrap()).lines().map(Result::unwrap).collect()
}

#[test]
fn uma_zona_da_um_mapa_que_nao_passa_da_margem() {
    for (norma, escala) in [("sprint", "4000"), ("floresta", "15000")] {
        let p = pasta(norma);
        let mut c = comecar(&p, &[norma, escala, "254", "200,60,600,420"]);
        let l = linhas(&mut c);
        assert!(l.last().unwrap().starts_with("F\t"), "{norma}: {:?}", l.last());
        let partes: Vec<f64> = l.iter().filter_map(|l| l.strip_prefix("P\t")?.split('\t').next()?.parse().ok()).collect();
        assert!(partes.len() > 14 && partes.windows(2).all(|w| w[0] <= w[1]) && *partes.last().unwrap() < 1.0, "{partes:?}");
        // A parte lida começa 4 mm antes da zona, ou no canto da imagem.
        let mapa = std::fs::read_to_string(p.join("mapa.omap")).unwrap();
        let (mut objetos, mut limites) = (0, [i32::MAX, i32::MAX, i32::MIN, i32::MIN]);
        let mapa = mapa.split_once("<parts").unwrap().1; // os símbolos também têm coordenadas
        for t in mapa.split("<coords").skip(1).filter_map(|t| t.split_once('>')?.1.split_once('<')) {
            objetos += 1;
            for v in t.0.split(';').filter(|v| !v.is_empty()) {
                let n: Vec<i32> = v.split(' ').map(|n| n.parse().unwrap()).collect();
                limites = [limites[0].min(n[0]), limites[1].min(n[1]), limites[2].max(n[0]), limites[3].max(n[1])];
            }
        }
        // Zona de 40 x 36 mm; as pegas das curvas podem sair um pouco.
        assert!(objetos >= 4, "{norma}: {objetos} objetos");
        assert!(limites[0] >= 3900 && limites[2] <= 44100 && limites[2] - limites[0] > 39000 && limites[3] <= 40100, "{norma}: {limites:?}");
        assert_eq!(&std::fs::read(p.join("mapa.ocd")).unwrap()[..2], &[0xad, 0x0c]);
        std::fs::remove_dir_all(p).unwrap();
    }
}

#[test]
fn a_conversao_para_quando_a_janela_se_fecha() {
    let p = pasta("parar");
    let mut c = comecar(&p, &["sprint", "4000", "254", "tudo"]);
    drop(c.stdin.take());
    assert_eq!(c.wait().unwrap().code(), Some(2));
    std::fs::remove_dir_all(p).unwrap();
}

#[test]
fn uma_imagem_que_nao_existe_da_uma_explicacao() {
    let p = pasta("falta");
    let mut c = Command::new(env!("CARGO_BIN_EXE_rafaires")).args(["--converter", "nada.png"]).arg(&p).args(["sprint", "4000", "300", "tudo"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    assert!(linhas(&mut c).last().unwrap().starts_with("E\tNão foi possível abrir a imagem"));
    std::fs::remove_dir_all(p).unwrap();
}
