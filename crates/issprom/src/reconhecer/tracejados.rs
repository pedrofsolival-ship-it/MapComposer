//! Caminhos tracejados: as falhas ficam onde a imagem as tem.
//!
//! O símbolo distribui os riscos por igual ao longo da linha, e por isso basta que ela seja um pouco mais comprida,
//! ou que junte duas do original, para que as falhas fiquem todas fora do sítio. Aqui medem-se na imagem; onde o
//! ritmo muda, a linha divide-se em duas.

use mapcomposer_comum::desenho::falhas_em;
use mapcomposer_comum::geometria::*;
use mapcomposer_comum::omap::{Objeto, Tipo};
use mapcomposer_comum::simbolos::{Conjunto, Simbolo, Tracejado};
use rayon::prelude::*;

use super::vedacoes::Linha;
use crate::simbolos::BORDO_DE_CAMINHO;

/// O que uma falha se pode afastar do lugar em que o símbolo a põe, em mm.
const DESVIO: f64 = 0.13;

/// Onde o símbolo põe o meio de cada falha numa linha com este comprimento.
fn falhas_do_simbolo(comprimento: f64, t: Tracejado) -> Vec<f64> {
    let n = falhas_em(comprimento, t.traco, t.falha, t.meias_pontas);
    if n < 1.0 {
        return Vec::new();
    }
    // O símbolo encolhe ou estica por igual os riscos e as falhas.
    let nominal = if t.meias_pontas { n * (t.traco + t.falha) } else { n * (t.traco + t.falha) + t.traco };
    let primeira = if t.meias_pontas { t.traco / 2.0 } else { t.traco } + t.falha / 2.0;
    (0..n as usize).map(|i| (primeira + i as f64 * (t.traco + t.falha)) * comprimento / nominal).collect()
}

/// O meio de cada falha que se vê ao longo da linha, em mm.
fn falhas_a_vista(linha: &Linha, claridade: &impl Fn(Ponto) -> f32, mm: f64) -> Vec<f64> {
    const PASSO: f64 = 0.25;
    let n = (linha.total() / PASSO) as usize;
    // Um traço fino pode estar um pouco ao lado: vale o mais escuro que se encontre perto.
    let claro: Vec<bool> = (0..=n).map(|k| {
        let (p, u) = linha.em(k as f64 * PASSO);
        [-1.0, -0.5, 0.0, 0.5, 1.0].iter().all(|&d| claridade(soma(p, vezes([-u[1], u[0]], d))) > 105.0)
    }).collect();
    claro.chunk_by(|a, b| a == b).scan(0, |de, g| {
        let a = *de;
        *de += g.len();
        Some((a, *de, g[0]))
    }).filter(|&(a, b, claro)| claro && a > 0 && b <= n && (0.05..0.6).contains(&((b - a) as f64 * PASSO / mm)))
        .map(|(a, b, _)| (a + b - 1) as f64 * PASSO / 2.0 / mm).collect()
}

/// Quantas das falhas que se veem não têm nenhuma do símbolo no mesmo sítio.
fn fora_do_sitio(vistas: &[f64], previstas: &[f64]) -> usize {
    vistas.iter().filter(|v| previstas.iter().all(|p| (p - *v).abs() > DESVIO)).count()
}

/// Quanto as falhas que se veem se afastam, ao todo, das do símbolo. Uma que ele não tenha conta como meio milímetro.
fn desacerto(vistas: &[f64], previstas: &[f64]) -> f64 {
    vistas.iter().map(|v| previstas.iter().map(|p| (p - v).abs()).fold(0.5, f64::min)).sum()
}

/// Séries de falhas a distâncias iguais; cada uma, com a primeira, a última e a distância entre elas.
fn series(vistas: &[f64], periodo: f64) -> Vec<(f64, f64, f64)> {
    let mut saida = Vec::new();
    let mut resto = vistas;
    while resto.len() > 1 {
        // A série mais comprida que começa nesta falha: pode faltar uma ou outra, tapada ou mal vista.
        let mut melhor = (1, 0, periodo);
        let mut lugares = vec![(0.0, resto[0])];
        for (k, &v) in resto.iter().enumerate().skip(1) {
            let (i, antes) = lugares[lugares.len() - 1];
            let d = (v - antes) / melhor.2;
            if d > 4.4 {
                break;
            }
            // De duas falhas muito próximas, conta a que está no ritmo; a outra é uma falha da imagem.
            let fora = |d: f64| (d - d.round()).abs();
            let outra = resto.get(k + 1).map(|w| (w - antes) / melhor.2).filter(|o| o.round() == d.round());
            if d.round() < 1.0 || fora(d) > 0.17 || outra.is_some_and(|o| fora(o) < fora(d)) {
                continue;
            }
            lugares.push((i + d.round(), v));
            let m = lugares.len() as f64;
            let (si, sv) = lugares.iter().fold((0.0, 0.0), |s, l| (s.0 + l.0 / m, s.1 + l.1 / m));
            let (sii, siv) = lugares.iter().fold((0.0, 0.0), |s, l| (s.0 + (l.0 - si).powi(2), s.1 + (l.0 - si) * (l.1 - sv)));
            let (passo, inicio) = (siv / sii, sv - siv / sii * si);
            if (passo / periodo - 1.0).abs() > 0.15 || lugares.iter().any(|l| (inicio + passo * l.0 - l.1).abs() > DESVIO) {
                lugares.pop();
                // Uma falha a mais, solta, não acaba a série; duas seguidas fora do ritmo, sim.
                if resto.get(k + 1).is_none_or(|&w| (w - antes) / melhor.2 > 2.5) {
                    break;
                }
                continue;
            }
            melhor = (k + 1, lugares.len(), passo);
        }
        if melhor.1 > 1 {
            let (primeiro, ultimo) = (lugares[0].1, resto[melhor.0 - 1]);
            saida.push((primeiro, ultimo, melhor.2));
        }
        resto = &resto[melhor.0..];
    }
    saida
}

/// Os troços em que a linha se divide para as falhas ficarem onde se veem, se o símbolo não o fizer sozinho.
fn trocos(total: f64, vistas: &[f64], t: Tracejado) -> Option<Vec<[f64; 2]>> {
    let previstas = falhas_do_simbolo(total, t);
    let mal = desacerto(vistas, &previstas);
    if vistas.len() < 2 || fora_do_sitio(vistas, &previstas) * 8 <= vistas.len() {
        return None;
    }
    let series = series(vistas, t.traco + t.falha);
    let mut saida: Vec<[f64; 2]> = series.iter().map(|&(a, b, periodo)| {
        // Até ao meio do traço seguinte, ou até ao fim dele se o símbolo começa e acaba com traços inteiros.
        let fora = if t.meias_pontas { periodo / 2.0 } else { periodo - t.falha / 2.0 };
        [a - fora, b + fora]
    }).collect();
    let (primeira, ultima) = (series.first()?, series.last()?);
    // O que sobra nas pontas é pouco: fica com o troço ao lado, e só o primeiro ou o último período o absorve.
    let cabe = |sobra: f64| (0.08..0.3).contains(&sobra.abs()) || sobra < 0.0;
    if t.meias_pontas && cabe(total - saida[saida.len() - 1][1]) {
        let meio = ultima.1 - ultima.2 / 2.0;
        saida.last_mut()?[1] = meio;
        saida.push([meio, total]);
    }
    if t.meias_pontas && cabe(saida[0][0]) {
        let meio = primeira.0 + primeira.2 / 2.0;
        saida[0][0] = meio;
        saida.insert(0, [0.0, meio]);
    }
    let n = saida.len() - 1;
    if saida[0][0] < 0.3 {
        saida[0][0] = 0.0;
    }
    if saida[n][1] > total - 0.3 {
        saida[n][1] = total;
    }
    for i in 1..=n {
        let (a, b) = (saida[i - 1][1], saida[i][0]);
        // Dois troços de riscos inteiros podem sobrepor-se: o risco é o mesmo.
        if b - a < 0.3 && (t.meias_pontas || b > a) {
            let m = (a + b) / 2.0;
            (saida[i - 1][1], saida[i][0]) = (m, m);
        }
    }
    let mut completos: Vec<[f64; 2]> = Vec::new();
    let mut fim = 0.0;
    for s in &saida {
        // Entre as séries, bocados tão curtos que o símbolo os faz contínuos.
        if s[0] > fim {
            let curto = 0.4 * (t.traco + t.falha);
            let partes = ((s[0] - fim) / curto).ceil();
            completos.extend((0..partes as usize).map(|i| [i, i + 1].map(|i| fim + (s[0] - fim) * i as f64 / partes)));
        }
        completos.push(*s);
        fim = s[1];
    }
    if fim < total {
        completos.push([fim, total]);
    }
    let feitas: Vec<f64> = completos.iter().flat_map(|s| falhas_do_simbolo(s[1] - s[0], t).into_iter().map(move |f| s[0] + f)).collect();
    (desacerto(vistas, &feitas) < 0.5 * mal).then_some(completos)
}

/// O que custa cada divisão de uma linha, em mm de falhas fora do sítio.
const POR_DIVISAO: f64 = 0.25;

/// A melhor divisão de uma linha com poucas falhas, em que não há séries: um caminho que acaba onde outro começa, ou
/// que passa a outro num cruzamento. Divide-se a meio de um traço ou numa falha, que fica entre as duas linhas.
fn divisao(total: f64, vistas: &[f64], t: Tracejado) -> Option<Vec<[f64; 2]>> {
    const MENOR: f64 = 0.4;
    let custo = |a: f64, b: f64| {
        let dentro: Vec<f64> = vistas.iter().filter(|v| (a..b).contains(*v)).map(|v| v - a).collect();
        let previstas = falhas_do_simbolo(b - a, t);
        let longe = |v: &f64, outras: &[f64]| outras.iter().map(|p| (p - v).abs()).fold(0.5, f64::min);
        dentro.iter().map(|v| Some(longe(v, &previstas)).filter(|d| *d > DESVIO / 2.0).unwrap_or(0.0)).sum::<f64>()
            + previstas.iter().filter(|p| longe(p, &dentro) > 2.0 * DESVIO).count() as f64 * POR_DIVISAO
    };
    let inteira = custo(0.0, total);
    if inteira <= POR_DIVISAO {
        return None;
    }
    // Onde acaba uma linha e começa a seguinte.
    let meia = t.falha / 2.0;
    let mut cortes: Vec<[f64; 2]> = (0..(total / 0.1) as usize).map(|k| k as f64 * 0.1)
        .filter(|x| vistas.iter().all(|v| (v - x).abs() > 2.0 * meia)).map(|x| [x, x])
        .chain(vistas.iter().map(|v| [v - meia, v + meia])).filter(|c| c[0] >= MENOR && c[1] <= total - MENOR).collect();
    cortes.sort_by(|a, b| a[0].total_cmp(&b[0]));
    cortes.insert(0, [0.0, 0.0]);
    cortes.push([total, total]);
    let mut melhor = vec![(0.0, 0)];
    for (j, fim) in cortes.iter().enumerate().skip(1) {
        let ate_aqui = cortes[..j].iter().enumerate().filter(|(i, c)| *i == 0 || fim[0] - c[1] >= MENOR)
            .map(|(i, c)| (melhor[i].0 + custo(c[1], fim[0]) + if i > 0 { POR_DIVISAO } else { 0.0 }, i));
        melhor.push(ate_aqui.min_by(|a, b| a.0.total_cmp(&b.0))?);
    }
    let mut partes = Vec::new();
    let mut j = cortes.len() - 1;
    while j > 0 {
        let i = melhor[j].1;
        partes.insert(0, [cortes[i][1], cortes[j][0]]);
        j = i;
    }
    (partes.len() > 1 && melhor[cortes.len() - 1].0 < 0.8 * inteira).then_some(partes)
}

/// Acerta o ritmo dos caminhos tracejados com o da imagem, dividindo as linhas onde for preciso.
pub fn acertar(objetos: &mut Vec<Objeto>, conjunto: &Conjunto, claridade: impl Fn(Ponto) -> f32 + Sync, mm: f64) {
    let novos: Vec<Option<Vec<Objeto>>> = objetos.par_iter().map(|o| {
        if o.tipo != Tipo::Linha || !matches!(o.codigo.as_str(), "506" | BORDO_DE_CAMINHO) {
            return None;
        }
        let Simbolo::Linha(s) = &**conjunto.por_codigo.get(o.codigo.as_str())? else { return None };
        let t = s.tracejado?;
        let t = Tracejado { traco: t.traco / 1000.0, falha: t.falha / 1000.0, ..t };
        let linha = Linha::nova(o.aneis[0].clone());
        let vistas = falhas_a_vista(&linha, &claridade, mm);
        let total = linha.total() / mm;
        let partes = trocos(total, &vistas, t).or_else(|| divisao(total, &vistas, t))?;
        Some(partes.iter().filter(|p| p[1] - p[0] > 0.1).map(|p| Objeto { aneis: vec![linha.fatia(p[0] * mm, p[1] * mm)], ..o.clone() }).collect())
    }).collect();
    let antigos = std::mem::take(objetos);
    objetos.extend(antigos.into_iter().zip(novos).flat_map(|(o, n)| n.unwrap_or_else(|| vec![o])));
}

#[cfg(test)]
mod testes {
    use super::*;

    const BORDO: Tracejado = Tracejado { traco: 2.0, falha: 0.25, meias_pontas: true };

    #[test]
    fn duas_linhas_seguidas_voltam_a_ser_duas() {
        // Um caminho de 20,25 mm e outro de 11,25 mm, lidos como uma só linha com mais 0,8 mm numa ponta.
        let vistas: Vec<f64> = (0..9).map(|i| 1.125 + 2.25 * f64::from(i)).chain((0..5).map(|i| 20.25 + 1.125 + 2.25 * f64::from(i))).collect();
        assert!(trocos(31.5, &vistas, BORDO).is_none());
        let desviadas: Vec<f64> = vistas.iter().enumerate().map(|(i, v)| if i < 9 { *v } else { v + 0.8 }).collect();
        let partes = trocos(32.3, &desviadas, BORDO).expect("o ritmo muda a meio");
        let feitas: Vec<f64> = partes.iter().flat_map(|p| falhas_do_simbolo(p[1] - p[0], BORDO).into_iter().map(move |f| p[0] + f)).collect();
        assert_eq!(feitas.len(), 14, "{partes:.2?}");
        assert!(feitas.iter().zip(&desviadas).all(|(a, b)| (a - b).abs() < DESVIO), "{feitas:.2?}");
    }

    #[test]
    fn um_caminho_que_passa_por_um_cruzamento_divide_se_nele() {
        // Três linhas do OriJovem: na primeira, o caminho seguinte começa no cruzamento, a 2,45 mm.
        const CAMINHO: Tracejado = Tracejado { traco: 1.5, falha: 0.375, meias_pontas: false };
        for (total, vistas, partes) in [
            (7.05, vec![1.62, 3.94, 5.63], 3), (8.25, vec![0.99, 2.87, 4.73, 6.58], 2), (4.40, vec![0.90, 2.76], 2),
        ] {
            let achadas = divisao(total, &vistas, CAMINHO).expect("as falhas estão fora do sítio");
            assert_eq!(achadas.len(), partes, "{achadas:.2?}");
            let feitas = achadas.iter().flat_map(|p| falhas_do_simbolo(p[1] - p[0], CAMINHO).into_iter().map(move |f| p[0] + f));
            let entre = achadas.windows(2).filter(|w| w[1][0] > w[0][1]).map(|w| (w[0][1] + w[1][0]) / 2.0);
            assert_eq!(fora_do_sitio(&vistas, &feitas.chain(entre).collect::<Vec<_>>()), 0, "{achadas:.2?}");
        }
        // Um caminho certo fica inteiro, mesmo com uma falha tapada.
        assert!(divisao(9.0, &[1.6875, 3.5625, 7.3125], CAMINHO).is_none());
    }

    #[test]
    fn falhas_a_mais_nao_estragam_a_serie() {
        // Linhas do OriJovem em que outros traços abrem falhas que não são do símbolo (10,65; 5,80 e 5,94).
        for (total, vistas, certas) in [
            (14.03, vec![2.10, 4.31, 6.50, 8.73, 10.65, 10.94, 13.12], 6),
            (23.52, vec![1.85, 4.07, 5.80, 5.94, 6.27, 8.51, 10.67, 12.81, 15.01, 17.17, 19.37, 21.58], 10),
        ] {
            assert_eq!(series(&vistas, 2.25).len(), 1);
            let partes = trocos(total, &vistas, BORDO).expect("as falhas estão fora do sítio");
            let feitas: Vec<f64> = partes.iter().flat_map(|p| falhas_do_simbolo(p[1] - p[0], BORDO).into_iter().map(move |f| p[0] + f)).collect();
            assert_eq!(feitas.len(), certas);
            assert_eq!(vistas.len() - fora_do_sitio(&vistas, &feitas), certas, "{feitas:.2?}");
        }
    }

    #[test]
    fn uma_falha_por_ver_nao_divide_a_linha() {
        let vistas: Vec<f64> = (0..12).filter(|i| *i != 5).map(|i| 1.125 + 2.25 * f64::from(i)).collect();
        assert!(trocos(27.0, &vistas, BORDO).is_none());
        assert_eq!(series(&vistas, 2.25).len(), 1);
    }

    #[test]
    fn um_traco_mais_curto_na_ponta_nao_desloca_os_outros() {
        // Linhas do OriJovem: a primeira falha fica 0,2 mm antes do que o símbolo a poria.
        for (total, vistas) in [(43.79, (0..19).map(|i| 0.95 + 2.266 * f64::from(i)).collect::<Vec<_>>()), (6.52, vec![2.14, 4.38])] {
            let partes = trocos(total, &vistas, BORDO).expect("as falhas estão fora do sítio");
            let feitas: Vec<f64> = partes.iter().flat_map(|p| falhas_do_simbolo(p[1] - p[0], BORDO).into_iter().map(move |f| p[0] + f)).collect();
            assert_eq!(fora_do_sitio(&vistas, &feitas), 0, "{partes:.2?} {feitas:.2?}");
            assert_eq!(feitas.len(), vistas.len());
            assert!((partes[partes.len() - 1][1] - total).abs() < 1e-9 && partes[0][0] == 0.0);
        }
    }
}
