//! Sair de um patamar: desarruma um pouco os vértices, mesmo que o desenho piore, e volta a acertá-los.
//!
//! O acerto fino só anda para onde o erro desce, por isso pode parar numa posição de que nenhum passo
//! pequeno o tira. Aqui experimenta-se recomeçar ao lado, e fica-se com o melhor dos dois.

use crate::conferir::Comparador;
use crate::aliviar::angulo;
use crate::geometria::{achatar, menos, norma, Ponto};
use crate::mapa::{Mapa, Peca, Vista};
use crate::refino::{mover, pegas, Fixo};

/// Maior deslocação de um vértice, em píxeis.
const AGITAR: f64 = 0.6;
const TENTATIVAS: u64 = 3;
/// Incógnitas que se desarrumam de cada vez.
const JUNTAS: usize = 14;
/// Descida do erro, em píxeis totalmente errados, que justifica a troca.
const GANHO: f64 = 0.15;
/// Quanto pode o objeto passar a virar a mais, em graus.
const VIRAR: f64 = 10.0;

impl Mapa {
    /// Devolve quantos objetos mudaram.
    pub fn agitar(&mut self, fixo: &Fixo) -> usize {
        self.percorrer(1, None, fixo, agitada)
    }
}

/// Um número entre -1 e 1, sempre o mesmo para a mesma semente.
fn acaso(semente: u64) -> f64 {
    let mut z = semente.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 52) as f64 - 1.0
}

/// Soma do que as linhas viram, para um lado e para o outro, em graus.
fn viragem(peca: &Peca) -> f64 {
    peca.aneis.iter().map(|a| {
        let mut p: Vec<Ponto> = achatar(a);
        p.dedup_by(|a, b| norma(menos(*a, *b)) < 1e-6);
        p.windows(3).map(|t| angulo(menos(t[1], t[0]), menos(t[2], t[1])).abs()).sum::<f64>()
    }).sum()
}

fn agitada(vista: &Vista, peca: &Peca, i: usize) -> Option<Peca> {
    let mapa = vista.mapa;
    if peca.formas.is_empty() || mapa.janela(peca.caixa).is_none() {
        return None;
    }
    let comparador = Comparador::novo(vista, Some(i), None);
    let mut atual = peca.clone();
    let mut custo = comparador.custo(&atual).0;
    let mut mudou = false;
    for (g, grupo) in pegas(peca).chunks(JUNTAS).enumerate() {
        for t in 0..TENTATIVAS {
            let semente = ((i as u64) << 32) + ((g as u64) << 12) + (t << 8);
            let quanto: Vec<f64> = (0..grupo.len()).map(|k| AGITAR * acaso(semente + k as u64 + 1)).collect();
            let mut nova = atual.com_aneis(&mapa.desenhador, mover(&atual.aneis, grupo, &quanto));
            let inicio = nova.aneis.clone();
            vista.ajustar_grupo(&mut nova, Some(i), grupo, &inicio, 0.2 * mapa.mm);
            let novo = comparador.custo(&nova).0;
            // Uma linha que passa a virar mais explica o ruído da imagem, não o mapa.
            if novo < custo - GANHO && viragem(&nova) < viragem(&atual) + VIRAR {
                (atual, custo, mudou) = (nova, novo, true);
            }
        }
    }
    mudou.then_some(atual)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_acaso_repete_se_e_nao_sai_dos_limites() {
        let v: Vec<f64> = (0..10_000).map(acaso).collect();
        assert_eq!(v, (0..10_000).map(acaso).collect::<Vec<_>>());
        assert!(v.iter().all(|x| (-1.0..=1.0).contains(x)));
        assert!((v.iter().sum::<f64>() / v.len() as f64).abs() < 0.03);
    }
}
