use mapcomposer_comum::mapa::Imagem;
use mapcomposer_issprom::reconhecer::cores::*;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let im = Imagem::abrir(&a[1]).unwrap();
    let k: usize = a[2].parse().unwrap();
    let t = std::time::Instant::now();
    let p = Paleta::aprender(&im);
    for (c, r) in &p.cores { println!("{c:?} {r:?}"); }
    println!("sem par {:?} {:?}", p.sem_par, t.elapsed());
    let g = ampliar(&im, k);
    println!("{:?}", t.elapsed());
    let c = classificar(&g, &p);
    println!("{:?}", t.elapsed());
    pintar(&c, &p).gravar(&a[3]).unwrap();
}
