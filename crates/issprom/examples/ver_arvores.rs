use mapcomposer_comum::mapa::Imagem;
use mapcomposer_issprom::reconhecer::Observada;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (o, _) = Observada::nova(&Imagem::abrir(&a[1]).unwrap(), a[2].parse().unwrap());
    println!("{:?}", o.paleta.cores);
    for t in o.procurar_vegetacao() { println!("{} {:.1} {:.1}", t.codigo, t.x, t.y); }
}
