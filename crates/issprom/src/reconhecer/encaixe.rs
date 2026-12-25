//! Símbolos pontuais que outros traços tapam em parte.
//!
//! Cada símbolo é um conjunto de setores que têm de estar pintados e de outros que têm de estar
//! limpos. Os píxeis tapados por outra tinta não contam nem a favor nem contra: decide-se com o
//! que está à vista.

use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

use mapcomposer_comum::manchas::{Grelha, Mascara};
use rayon::prelude::*;

use crate::simbolos::ARVORE_ESCURA;
use super::cores::Cor;
use super::Observada;

/// Símbolo achado: código, centro e ângulo.
#[derive(Clone, Debug)]
pub struct Achado {
    pub codigo: &'static str,
    pub x: f64,
    pub y: f64,
    pub angulo: f64,
}

/// Peso de cada píxel de um setor, à volta do centro do símbolo; a soma é 1.
struct Setor(Vec<(i32, i32, f32)>);

impl Setor {
    fn novo(raio: f64, mm: f64, dentro: impl Fn(f64, f64) -> bool) -> Self {
        let meio = (raio * mm).ceil() as i32 + 1;
        let mut v = Vec::new();
        for dy in -meio..=meio {
            for dx in -meio..=meio {
                let em = |d: i32, s: i32| (d as f64 + (s as f64 + 0.5) / 4.0 - 0.5) / mm;
                let n = (0..16).filter(|s| dentro(em(dx, s % 4), em(dy, s / 4))).count();
                if n > 0 {
                    v.push((dx, dy, n as f32 / 16.0));
                }
            }
        }
        let total: f32 = v.iter().map(|p| p.2).sum();
        v.iter_mut().for_each(|p| p.2 /= total);
        Setor(v)
    }

    fn aro(mm: f64, r0: f64, r1: f64, n: usize) -> Vec<Self> {
        (0..n).map(|k| Setor::novo(r1, mm, |x, y| {
            let (r, giro) = (x.hypot(y), y.atan2(x).rem_euclid(TAU));
            (r0..=r1).contains(&r) && (giro / (TAU / n as f64)) as usize % n == k
        })).collect()
    }

    fn disco(mm: f64, r: f64) -> Self {
        Setor::novo(r, mm, |x, y| x.hypot(y) <= r)
    }

    /// Traço entre dois pontos, em mm, rodado do ângulo dado.
    fn traco(mm: f64, [x1, y1, x2, y2]: [f64; 4], largura: f64, angulo: f64) -> Self {
        let (c, s) = (angulo.cos(), angulo.sin());
        let n = (x2 - x1).hypot(y2 - y1);
        Setor::novo(1.0, mm, |x, y| {
            let (x, y) = (x * c + y * s, y * c - x * s);
            let u = ((x - x1) * (x2 - x1) + (y - y1) * (y2 - y1)) / n;
            let w = ((x - x1) * (y2 - y1) - (y - y1) * (x2 - x1)).abs() / n;
            (0.0..=n).contains(&u) && w <= largura / 2.0
        })
    }
}

/// O que se vê à volta de um ponto da imagem.
struct Sitio<'a> {
    x: i32,
    y: i32,
    livre: &'a Grelha<f32>,
}

/// Resultado de um conjunto de setores pintados.
struct Pintados {
    nota: f32,
    a_vista: f32,
    falhas: usize,
}

impl Sitio<'_> {
    /// Média da tinta à vista e fração à vista do setor.
    fn media(&self, tinta: &Grelha<f32>, setor: &Setor) -> (f32, f32) {
        let (mut soma, mut vista) = (0.0, 0.0);
        for &(dx, dy, w) in &setor.0 {
            // O que fica fora da imagem não se vê.
            let (x, y) = (self.x + dx, self.y + dy);
            if x < 0 || y < 0 || x as usize >= tinta.largura || y as usize >= tinta.altura {
                continue;
            }
            let k = y as usize * tinta.largura + x as usize;
            let v = w * self.livre.v[k];
            soma += v * tinta.v[k];
            vista += v;
        }
        (soma / vista.max(1e-3), vista)
    }

    /// Só serve se os setores à vista estiverem pintados, salvo as falhas que se admitem.
    fn pintados(&self, tinta: &Grelha<f32>, setores: &[Setor], a_vista: f32, minimo: f32, falhas: usize) -> Option<Pintados> {
        let (mut soma, mut vistos, mut maus) = (0.0, 0.0, 0);
        for s in setores {
            let (m, v) = self.media(tinta, s);
            if v > 0.35 {
                maus += usize::from(m < minimo);
                if maus > falhas {
                    return None;
                }
                soma += m * v;
                vistos += v;
            }
        }
        let parte = vistos / setores.len() as f32;
        (parte >= a_vista).then(|| Pintados { nota: soma / vistos.max(1e-3), a_vista: parte, falhas: maus })
    }

    /// Setores com tinta a mais, e quantos se veem.
    fn sujos(&self, tinta: &Grelha<f32>, setores: &[Setor], limite: f32) -> (usize, usize) {
        setores.iter().map(|s| self.media(tinta, s)).filter(|m| m.1 > 0.35)
            .fold((0, 0), |(sujos, vistos), (m, _)| (sujos + usize::from(m > limite), vistos + 1))
    }
}

/// Avalia todos os sítios possíveis e devolve os máximos: (nota, x, y).
fn procurar(candidatos: &Mascara, livre: &Grelha<f32>, margem: i32, raio: f64, minimo: f32, avaliar: impl Fn(&Sitio) -> Option<f32> + Sync) -> Vec<(f32, f64, f64)> {
    let (l, a) = (candidatos.largura as i32, candidatos.altura as i32);
    let notas: HashMap<(i32, i32), f32> = (margem..a - margem).into_par_iter().flat_map_iter(|y| {
        let avaliar = &avaliar;
        (margem..l - margem).filter(move |x| candidatos.v[(y * l + x) as usize])
            .filter_map(move |x| Some(((x, y), avaliar(&Sitio { x, y, livre })?)))
    }).collect();
    let n = raio as i32;
    let nota = |x: i32, y: i32| notas.get(&(x, y)).copied().unwrap_or(0.0);
    let mut topos: Vec<(f32, i32, i32)> = notas.iter().filter(|&(&(x, y), &v)| {
        v >= minimo && (-n..=n).all(|dy| (-n..=n).all(|dx| nota(x + dx, y + dy) <= v))
    }).map(|(&(x, y), &v)| (v, x, y)).collect();
    topos.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.2, a.1).cmp(&(b.2, b.1))));
    let mut saida: Vec<(f32, i32, i32)> = Vec::new();
    for t in topos {
        if saida.iter().all(|s| ((s.1 - t.1) as f64).hypot((s.2 - t.2) as f64) > raio) {
            saida.push(t);
        }
    }
    // O centro com precisão inferior ao píxel.
    saida.into_iter().map(|(v, x, y)| {
        let (mut total, mut cx, mut cy) = (0.0, 0.0, 0.0);
        for dy in -2..=2 {
            for dx in -2..=2 {
                let p = (nota(x + dx, y + dy) - (v - 0.12)).max(0.0) as f64;
                (total, cx, cy) = (total + p, cx + p * dx as f64, cy + p * dy as f64);
            }
        }
        (v, x as f64 + cx / total, y as f64 + cy / total)
    }).collect()
}

fn perto(a: &Achado, x: f64, y: f64, raio: f64) -> bool {
    (a.x - x).hypot(a.y - y) < raio
}

impl Observada {
    /// 1 nos píxeis sem outra tinta por cima.
    fn livre(&self, tintas: &[Cor], propria: &Grelha<f32>) -> Grelha<f32> {
        let mut tapado = Grelha::nova(self.largura(), self.altura(), false);
        // O verde-azeitona das áreas privadas é próximo do castanho.
        let azeitona = self.tinta(Cor::Interdita, 25.0, 75.0);
        for &t in tintas {
            let desta = if t == Cor::Preto { self.claridade.de(|c| c < 120.0) } else { self.tinta(t, 25.0, 75.0).com(&azeitona, |v, a| v > 0.3 && a < 0.9) };
            tapado = tapado.ou(&desta);
        }
        tapado.dilatar(1.5).com(propria, |t, p| if t && p <= 0.9 { 0.0 } else { 1.0 })
    }

    /// Árvores (417), arbustos (418) e outros objetos de vegetação (419).
    pub fn procurar_vegetacao(&self) -> Vec<Achado> {
        let mm = self.mm;
        // Há mapas com árvores de outro verde, mais escuro e sem azul.
        let verde = self.tinta(Cor::Verde, 30.0, 100.0).com(&self.rgb, |v, c| {
            v.max(((c[1] - c[0] - 20.0).min(c[1] - c[2] - 60.0) / 40.0).clamp(0.0, 1.0))
        });
        let mut achados: Vec<Achado> = Vec::new();
        if verde.v.iter().all(|&v| v < 0.9) || self.largura().min(self.altura()) < (2.0 * mm) as usize {
            return achados;
        }
        let livre = self.livre(&[Cor::Preto, Cor::Castanho, Cor::Azul], &verde);
        let branco = self.rgb.de(|c| (1.0 - (255.0 - c[0].min(c[1]).min(c[2])) / 70.0).clamp(0.0, 1.0));
        let volta = verde.media(0.45 * mm);
        let margem = 0;

        // 417: aro verde com o centro branco.
        let (aro, centro, fora) = (Setor::aro(mm, 0.35, 0.51, 12), Setor::disco(mm, 0.18), Setor::aro(mm, 0.63, 0.73, 8));
        let onde = volta.com(&verde, |p, v| p > 0.12 && v < 0.5);
        // As coberturas roxas imprimem-se por cima destas árvores, e o que se apagou já não as mostra bem.
        let roxo = self.cores.de(|c| c == Cor::Roxo).abrir(0.1 * mm).dilatar(1.5).ou(&self.apagado);
        let a_vista = livre.com(&roxo, |l, r| if r { 0.0 } else { l });
        let grandes = procurar(&onde, &a_vista, margem, 0.6 * mm, 0.66, |s| {
            let p = s.pintados(&verde, &aro, 0.28, 0.5, 1)?;
            let (c, visto) = s.media(&branco, &centro);
            // Com o centro branco todo à vista, basta ver uma parte menor do aro.
            let certo = if c > 0.85 && visto > 0.7 {
                p.a_vista > 0.6 && p.nota > 0.66 || p.nota > 0.8
            } else {
                p.a_vista > 0.45 && p.falhas == 0 && p.nota > 0.72
            };
            // Entre as duas linhas de um passeio, vê-se só metade do aro, mas o que se vê está todo certo.
            let entre_linhas = c > 0.95 && visto > 0.9 && p.falhas == 0 && p.a_vista > 0.42 && p.nota > 0.7;
            (visto > 0.15 && c > 0.55 && certo || entre_linhas).then_some(())?;
            (s.sujos(&verde, &fora, 0.5).0 <= 3).then_some(p.nota)
        });
        achados.extend(grandes.into_iter().map(|(_, x, y)| Achado { codigo: "417", x, y, angulo: 0.0 }));

        // 419: um x verde com orla branca.
        let a = 0.512;
        const CANTOS: [[f64; 2]; 4] = [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]];
        const LADOS: [[f64; 2]; 4] = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]];
        let bracos = CANTOS.map(|[p, q]| Setor::traco(mm, [0.0, 0.0, a * p, a * q], 0.2, 0.0));
        let vaos = LADOS.map(|[p, q]| Setor::traco(mm, [0.32 * p, 0.32 * q, 0.6 * p, 0.6 * q], 0.2, 0.0));
        let orla: Vec<Setor> = CANTOS.iter().flat_map(|&[p, q]| [0.13, -0.13].map(|d| {
            Setor::traco(mm, [0.25 * p - d * q, 0.25 * q + d * p, 0.45 * p - d * q, 0.45 * q + d * p], 0.08, 0.0)
        })).collect();
        let onde = volta.com(&verde.com(&livre, |v, l| v > 0.7 || l == 0.0), |p, v| v && p > 0.12 && p < 0.8);
        let cruzes = procurar(&onde, &livre, margem, 0.6 * mm, 0.75, |s| {
            let p = s.pintados(&verde, &bracos, 0.55, 0.6, 0)?;
            // Sem a orla é só uma área verde entre outros traços.
            let (soma, vista) = orla.iter().map(|k| s.media(&branco, k)).fold((0.0, 0.0), |(m, v), k| (m + k.0 * k.1, v + k.1));
            (s.sujos(&verde, &vaos, 0.3).0 == 0 && soma > 0.35 * vista).then_some(p.nota)
        });
        achados.extend(cruzes.into_iter().map(|(_, x, y)| Achado { codigo: "419", x, y, angulo: 0.0 }));

        // 418: disco verde com um ponto branco, que em baixa resolução quase não se vê.
        let (aro, centro) = (Setor::aro(mm, 0.16, 0.34, 8), Setor::disco(mm, 0.07));
        let (fora, cantos) = (Setor::aro(mm, 0.50, 0.58, 8), Setor::aro(mm, 0.42, 0.48, 8));
        // O ponto do meio é uma mistura de verde e branco, nunca a cor do terreno.
        // Se o próprio verde tender para o amarelo, como no OpenOrienteering Mapper, a mistura também tende.
        let verde_puro = self.paleta.de(Cor::Verde);
        let limite = (verde_puro[2] - verde_puro[0] - 15.0).min(-20.0);
        let frio = self.rgb.de(|c| if c[2] - c[0] > limite { 1.0 } else { 0.0 });
        let pequenas = procurar(&volta.de(|p| p > 0.1), &livre, margem, 0.45 * mm, 0.75, |s| {
            let p = s.pintados(&verde, &aro, 0.2, 0.55, 0)?;
            let (cheio, visto) = s.media(&verde, &centro);
            let frio = s.media(&frio, &centro).0;
            // Para que lado pende o que se vê do disco: 0 se o que o tapa o atravessa a meio.
            let (mut u, mut w, mut total) = (0.0, 0.0, 0.0f64);
            for (k, setor) in aro.iter().enumerate() {
                let v = s.media(&verde, setor).1 as f64;
                let giro = PI / 4.0 * k as f64;
                (u, w, total) = (u + v * giro.cos(), w + v * giro.sin(), total + v);
            }
            let pender = u.hypot(w) / total.max(1e-3);
            let normal = p.a_vista >= 0.4 && visto >= 0.3 && cheio < 0.93 && cheio < p.nota - 0.08 && frio > 0.6
                && (visto > 0.6 || cheio < 0.5) && (cheio < 0.7 || pender < 0.35);
            // Com o ponto branco à vista basta uma parte do disco; com o disco à vista, o ponto pode estar tapado.
            let com_ponto = visto > 0.7 && cheio < 0.3 && (frio > 0.9 && p.nota > 0.9 || frio > 0.6 && p.nota > 0.94);
            let sem_ponto = visto < 0.1 && pender < 0.22 && (p.a_vista >= 0.6 && p.nota > 0.86 || p.a_vista >= 0.5 && p.nota > 0.95);
            (normal || com_ponto || sem_ponto).then_some(())?;
            let entalado = com_ponto && p.nota > 0.94; // entre dois traços vê-se pouco do que está à volta
            let (sujos, vistos) = s.sujos(&verde, &fora, 0.45);
            (sujos <= 2 && vistos >= if entalado { 1 } else { 3 }).then_some(())?;
            // Sem o ponto à vista pode ser uma área verde, que tem cantos.
            let sem_cantos = || cantos.iter().map(|k| s.media(&verde, k)).all(|(m, v)| v <= 0.35 || m < 0.3);
            (normal || com_ponto || sujos == 0 && sem_cantos()).then_some(p.nota)
        });
        for (_, x, y) in pequenas {
            if achados.iter().all(|a| !perto(a, x, y, if a.codigo == "418" { 0.4 } else { 0.75 } * mm)) {
                achados.push(Achado { codigo: "418", x, y, angulo: 0.0 });
            }
        }
        achados
    }

    /// Separa as árvores pequenas (418) que tenham outro verde, se forem várias. Devolve esse verde.
    pub fn separar_arvores_escuras(&self, achados: &mut [Achado]) -> Option<[f32; 3]> {
        const DIFERENTE: f32 = 28.0;
        let claro = self.paleta.de(Cor::Verde);
        let diferenca = |c: &[f32; 3]| (0..3).map(|e| (c[e] - claro[e]).abs()).fold(0.0, f32::max);
        let mediana = |cores: &[[f32; 3]]| [0, 1, 2].map(|e| {
            let mut v: Vec<f32> = cores.iter().map(|c| c[e]).collect();
            v.sort_by(f32::total_cmp);
            v[v.len() / 2]
        });
        let raio = (0.4 * self.mm).ceil() as i32;
        let escuras: Vec<(usize, [f32; 3])> = achados.iter().enumerate().filter(|(_, a)| a.codigo == "418").filter_map(|(i, a)| {
            // A cor cheia está a meio do aro; as orlas misturam-na com o que está à volta.
            let verdes: Vec<[f32; 3]> = (-raio..=raio).flat_map(|dy| (-raio..=raio).map(move |dx| (dx, dy)))
                .filter(|&(dx, dy)| (0.2..0.32).contains(&((dx as f64).hypot(dy as f64) / self.mm)))
                .filter_map(|(dx, dy)| self.rgb.em(a.x.round() as i32 + dx, a.y.round() as i32 + dy))
                .filter(|c| c[1] > c[0] + 40.0 && c[1] > c[2] + 40.0).collect();
            let cor = (verdes.len() > 6).then(|| mediana(&verdes))?;
            (diferenca(&cor) > DIFERENTE).then_some((i, cor))
        }).collect();
        if escuras.len() < 3 {
            return None;
        }
        escuras.iter().for_each(|&(i, _)| achados[i].codigo = ARVORE_ESCURA);
        Some(mediana(&escuras.iter().map(|e| e.1).collect::<Vec<_>>()))
    }

    /// Cruzes pretas (531), soltas, encostadas ou sobrepostas a outros traços.
    pub fn procurar_cruzes(&self) -> Vec<Achado> {
        let mm = self.mm;
        let preto = self.claridade.de(|c| ((150.0 - c) / 90.0).clamp(0.0, 1.0));
        let livre = self.livre(&[Cor::Azul, Cor::Verde], &preto);
        let volta = preto.media(0.4 * mm);
        let onde = volta.com(&preto.media(0.05 * mm), |v, p| p > 0.75 && v > 0.25 && v < 0.8);
        let margem = 0;
        const CANTOS: [[f64; 2]; 4] = [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]];
        const LADOS: [[f64; 2]; 4] = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]];
        let mut todas: Vec<(f32, f64, f64, f64)> = (0..9).flat_map(|k| {
            let giro = (10.0 * k as f64).to_radians();
            let em = |[p, q]: [f64; 2], de: f64, ate: f64, lado: f64, largura: f64| {
                Setor::traco(mm, [de * p - lado * q, de * q + lado * p, ate * p - lado * q, ate * q + lado * p], largura, giro)
            };
            let bracos = CANTOS.map(|c| em(c, 0.0, 0.50, 0.0, 0.17));
            let vaos = LADOS.map(|c| em(c, 0.27, 0.42, 0.0, 0.16));
            // Ao lado de cada braço não há preto: um muro é mais largo do que a cruz.
            let juntos: Vec<Setor> = CANTOS.iter().flat_map(|&c| [0.125, -0.125].map(|d| em(c, 0.32, 0.46, d, 0.08))).collect();
            // Os braços acabam: um cruzamento de linhas continua a direito para lá deles.
            let seguem = CANTOS.map(|c| [0.62, 0.80].map(|r| em(c, r, r + 0.07, 0.0, 0.24)));
            procurar(&onde, &livre, margem, 0.5 * mm, 0.84, |s| {
                let p = s.pintados(&preto, &bracos, 0.88, 0.72, 0).filter(|p| p.nota > 0.84)?;
                // Quanto mais tinta houver à volta, melhor têm de se ver os braços: dois triângulos encostados também têm bicos.
                let (nos_vaos, ao_lado) = (s.sujos(&preto, &vaos, 0.35).0, s.sujos(&preto, &juntos, 0.6).0);
                (nos_vaos <= 1 && ao_lado <= 1 && p.nota > 0.84 + 0.04 * (nos_vaos + ao_lado) as f32).then_some(())?;
                let continuam = seguem.iter().filter(|r| r.iter().all(|r| s.media(&preto, r).0 > 0.3)).count();
                (continuam <= 1).then_some(p.nota)
            }).into_iter().map(|(v, x, y)| (v, x, y, giro)).collect::<Vec<_>>()
        }).collect();
        todas.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut achados: Vec<Achado> = Vec::new();
        for (_, x, y, angulo) in todas {
            if achados.iter().all(|a| !perto(a, x, y, 0.55 * mm)) {
                achados.push(Achado { codigo: "531", x, y, angulo });
            }
        }
        achados
    }

    /// Aros pretos (530), com um ponto no meio (526), e quadrados azuis (311).
    pub fn procurar_aros(&self) -> Vec<Achado> {
        let mm = self.mm;
        let preto = self.claridade.de(|c| ((150.0 - c) / 90.0).clamp(0.0, 1.0));
        let livre = self.livre(&[Cor::Azul, Cor::Verde], &preto);
        let (aro, meio) = (Setor::aro(mm, 0.31, 0.46, 12), Setor::aro(mm, 0.13, 0.23, 4));
        let (centro, fora) = (Setor::disco(mm, 0.07), Setor::aro(mm, 0.56, 0.66, 12));
        let margem = 0;
        let onde = preto.media(0.45 * mm).de(|v| v > 0.3 && v < 0.85);
        let mut achados: Vec<Achado> = procurar(&onde, &livre, margem, 0.6 * mm, 0.75, |s| {
            let p = s.pintados(&preto, &aro, 0.75, 0.62, 0)?;
            (s.sujos(&preto, &meio, 0.25).0 == 0 && s.sujos(&preto, &fora, 0.5).0 <= 5).then_some(p.nota)
        }).into_iter().map(|(_, x, y)| {
            let s = Sitio { x: x.round() as i32, y: y.round() as i32, livre: &livre };
            Achado { codigo: if s.media(&preto, &centro).0 > 0.6 { "526" } else { "530" }, x, y, angulo: 0.0 }
        }).collect();

        let azul = self.tinta(Cor::Azul, 40.0, 110.0);
        if azul.v.iter().any(|&v| v > 0.9) {
            let livre = self.livre(&[Cor::Preto, Cor::Verde], &azul);
            let lados = |y: f64, largura: f64, giro: f64| -> Vec<Setor> {
                (0..4).map(|k| Setor::traco(mm, [-0.4, y, 0.4, y], largura, giro + PI / 2.0 * k as f64)).collect()
            };
            // O quadrado pode estar rodado.
            const GIROS: usize = 18;
            let giros: Vec<(f64, Vec<Setor>, Vec<Setor>)> = (0..GIROS).map(|k| {
                let giro = PI / 2.0 * k as f64 / GIROS as f64;
                (giro, lados(0.325, 0.18, giro), lados(0.56, 0.1, giro))
            }).collect();
            let quadrado = |s: &Sitio| {
                giros.iter().filter_map(|(giro, quadro, fora)| {
                    let p = s.pintados(&azul, quadro, 0.7, 0.6, 0)?;
                    (s.sujos(&azul, fora, 0.4).0 <= 1).then_some((p.nota, *giro))
                }).max_by(|a, b| a.0.total_cmp(&b.0))
            };
            let vazio = Setor::disco(mm, 0.12);
            let onde = azul.media(0.45 * mm).de(|v| v > 0.3 && v < 0.95);
            achados.extend(procurar(&onde, &livre, margem, 0.6 * mm, 0.7, |s| {
                (s.media(&azul, &vazio).0 < 0.3).then(|| quadrado(s)).flatten().map(|q| q.0)
            }).into_iter().map(|(_, x, y)| {
                let angulo = quadrado(&Sitio { x: x.round() as i32, y: y.round() as i32, livre: &livre }).map_or(0.0, |q| q.1);
                Achado { codigo: "311", x, y, angulo }
            }));
        }
        achados
    }

    /// Asteriscos azuis (313).
    pub fn procurar_agua(&self) -> Vec<Achado> {
        let mm = self.mm;
        // As áreas de água são mais largas do que os braços do símbolo e maiores do que o centro dele.
        let areas = self.cores.de(|c| matches!(c, Cor::Azul | Cor::Agua)).abrir(0.22 * mm).so_manchas(true, |m| m.area as f64 > mm * mm);
        let azul = self.tinta(Cor::Azul, 40.0, 110.0).com(&areas.dilatar(3.0), |v, a| if a { 0.0 } else { v });
        if azul.v.iter().all(|&v| v < 0.9) {
            return Vec::new();
        }
        // Uma linha de norte que passe por cima não conta nem a favor nem contra.
        let norte = azul.de(|v| v > 0.5).abrir_vertical((1.6 * mm) as usize).dilatar(3.0);
        let livre = self.livre(&[Cor::Preto, Cor::Verde], &azul).com(&norte, |l, n| if n { 0.0 } else { l });
        let raio = |k: f64, de: f64, ate: f64, largura: f64| {
            let t = (-90.0 + 36.0 * k).to_radians();
            Setor::traco(mm, [de * t.cos(), de * t.sin(), ate * t.cos(), ate * t.sin()], largura, 0.0)
        };
        let pontas: Vec<Setor> = (0..5).map(|k| raio(2.0 * k as f64, 0.0, 0.57, 0.18)).collect();
        let vaos: Vec<Setor> = (0..5).map(|k| raio(2.0 * k as f64 + 1.0, 0.36, 0.55, 0.16)).collect();
        let margem = 0;
        procurar(&azul.media(0.4 * mm).de(|v| v > 0.12), &livre, margem, 0.6 * mm, 0.8, |s| {
            let p = s.pintados(&azul, &pontas, 0.5, 0.6, 0)?;
            let sujos = s.sujos(&azul, &vaos, 0.35).0;
            (sujos == 0 || sujos == 1 && p.nota > 0.85).then_some(p.nota)
        }).into_iter().map(|(_, x, y)| Achado { codigo: "313", x, y, angulo: 0.0 }).collect()
    }
}
