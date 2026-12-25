//! Símbolos que o conjunto do Mapper não tem ou que têm outras medidas nos mapas de sprint.

use mapcomposer_comum::omap::{com_filhos_mut, Ficheiro, Resultado};
use mapcomposer_comum::simbolos::{Simbolo, SimboloLinha};
use xmltree::Element;

/// Bordo tracejado dos caminhos não pavimentados (505), quando o caminho não é uma linha só.
pub const BORDO_DE_CAMINHO: &str = "505.9";
/// Vegetação impenetrável da edição 2019-2, que falta no conjunto de símbolos do Mapper.
pub const IMPENETRAVEL: &str = "411";
/// Talude em que os riscos foram omitidos, como a norma permite.
pub const TALUDE_SEM_RISCOS: &str = "104.9";
/// Muralha com 0,70 mm.
pub const MURALHA: &str = "515.9";
/// Muro transponível sem os pontos, e os pontos soltos dele.
pub const MURO_LISO: &str = "513.7";
pub const PONTO_DE_MURO: &str = "513.8";
/// A margem da água que não se pode atravessar.
pub const CONTORNO_DA_AGUA: &str = "301.6";
/// Triângulo da entrada de uma ponte ou de um túnel (512.1 na edição 2019-2).
pub const TRIANGULO: &str = "512.9";
pub const PILAR_ALONGADO: &str = "522.2";
/// Ponto preto redondo, mais pequeno do que a pedra (204).
pub const PONTO_REDONDO: &str = "204.9";
/// Arbusto ou árvore pequena com outro verde: há mapas que distinguem dois tipos.
pub const ARVORE_ESCURA: &str = "418.9";
/// Terreno aberto com um amarelo entre o do 401 e o do 403.
pub const ABERTO_CLARO: &str = "401.9";
/// Pavimento com uma trama de pontos cinzentos.
pub const PONTOS_CINZENTOS: &str = "501.30";
/// A mesma trama sem o pavimento, para pôr sobre outra cor.
pub const PONTOS_CINZENTOS_SOLTOS: &str = "501.31";

fn por(e: &mut Element, atributo: &str, valor: impl ToString) {
    e.attributes.insert(atributo.into(), valor.to_string());
}

fn em_todos(e: &mut Element, nome: &str, mut fazer: impl FnMut(&mut Element)) {
    com_filhos_mut(e, nome, &mut |f| fazer(f));
}

/// Código da escada com esta largura entre os eixos dos bordos, arredondada a 0,05 mm.
pub fn codigo_da_escada(largura_mm: f64) -> String {
    format!("532.{:03}", 5 * (largura_mm * 20.0).round() as u32)
}

/// O mesmo para uma escada com outra distância entre degraus, arredondada a 0,01 mm.
pub fn codigo_da_escada_apertada(largura_mm: f64, passo_mm: f64) -> String {
    format!("{}.{}", codigo_da_escada(largura_mm), (passo_mm * 100.0).round() as u32)
}

pub fn acrescentar_escada(f: &mut Ficheiro, largura_mm: f64, passo_mm: f64) -> Resultado<()> {
    let nome = format!("Stairway, {largura_mm:.2} mm wide, steps {passo_mm:.2} mm apart");
    f.acrescentar_simbolo(&codigo_da_escada(largura_mm), &codigo_da_escada_apertada(largura_mm, passo_mm), &nome, |s| {
        em_todos(s, "line_symbol", |l| por(l, "segment_length", (passo_mm * 100.0).round() as u32 * 10));
    })
}

/// O símbolo 418 com o verde medido na imagem.
pub fn acrescentar_arvore_escura(f: &mut Ficheiro, rgb: [f32; 3]) -> Resultado<()> {
    let verde = |f: &Ficheiro| f.conjunto.nomes_das_cores.iter().find(|(_, n)| *n == "Green 100%").map(|(p, _)| p.to_string());
    let maior = rgb.iter().fold(1.0f32, |m, &c| m.max(c)) as f64;
    let [c, m, y] = rgb.map(|c| ((1.0 - c as f64 / maior) * 100.0).round() / 100.0);
    let k = ((1.0 - maior / 255.0) * 100.0).round() / 100.0;
    // O modelo soma o preto às outras tintas.
    let escuro = f.acrescentar_cor("Green 100%", "Dark green for small trees", [c, m, y].map(|t| t * (1.0 - k)).into_iter().chain([k]).collect::<Vec<_>>().try_into().unwrap_or_default())?;
    let claro = verde(f).ok_or("Cor inexistente no modelo: Green 100%")?;
    f.acrescentar_simbolo("418", ARVORE_ESCURA, "Prominent bush or small tree, dark green", |s| trocar_cores(s, &[claro], &escuro.to_string()))
}

/// Troca algumas cores por outra, num símbolo e em tudo o que ele tem dentro.
pub fn trocar_cores(e: &mut Element, antigas: &[String], nova: &str) {
    for (nome, valor) in e.attributes.iter_mut() {
        if nome.ends_with("color") && antigas.contains(valor) {
            *valor = nova.into();
        }
    }
    for filho in e.children.iter_mut().filter_map(|c| c.as_mut_element()) {
        trocar_cores(filho, antigas, nova);
    }
}

/// Código da faixa de riscas brancas com esta inclinação (y para baixo), arredondada a 5 graus.
pub fn codigo_da_passagem(graus: f64) -> String {
    format!("512.8{:02}", ((graus / 5.0).round() as i32).rem_euclid(36))
}

/// Muda a distância entre os pontos de uma linha, em mm. Devolve se a mudou.
pub fn espacar(f: &mut Ficheiro, codigo: &str, passo: f64) -> bool {
    let Some(Simbolo::Linha(SimboloLinha { meio: Some(meio), .. })) = f.conjunto.por_codigo.get(codigo).map(|s| &**s) else { return false };
    let novo = (passo * 1000.0).round();
    if (novo - meio.passo).abs() < 0.03 * meio.passo {
        return false;
    }
    f.alterar(|raiz| com_filhos_mut(raiz, "symbol", &mut |s| {
        if s.attributes.get("code").is_some_and(|c| c == codigo) {
            em_todos(s, "line_symbol", |l| por(l, "segment_length", novo));
        }
    }));
    true
}

/// Acrescenta ao ficheiro os símbolos de que o acerto e a conferência precisam e que ele não tenha.
pub fn completar(f: &mut Ficheiro) -> Resultado<()> {
    // Cor medida em duas exportações do OCAD: (0, 115, 74) e (0, 128, 83).
    let verde = f.acrescentar_cor("Brown 100%", "Dark green", [1.0, 0.0, 0.2, 0.52])?;
    f.acrescentar_simbolo("410", IMPENETRAVEL, "Vegetation: impassable (ISSprOM 2019-2)", |s| {
        em_todos(s, "area_symbol", |a| por(a, "inner_color", verde));
    })?;
    let amarelo = f.acrescentar_cor("Yellow 100%", "Yellow 75%", [0.0, 0.2025, 0.5925, 0.0])?;
    f.acrescentar_simbolo("401", ABERTO_CLARO, "Open land, lighter yellow", |s| {
        em_todos(s, "area_symbol", |a| por(a, "inner_color", amarelo));
    })?;
    f.acrescentar_simbolo("104", TALUDE_SEM_RISCOS, "Earth bank, tags omitted", |s| {
        em_todos(s, "line_symbol", |l| l.children.retain(|c| c.as_element().is_none_or(|c| c.name != "mid_symbol")));
    })?;
    f.acrescentar_simbolo("501.1", BORDO_DE_CAMINHO, "Unpaved footpath or track, edge", |s| {
        em_todos(s, "line_symbol", |l| {
            por(l, "line_width", 140);
            l.attributes.insert("dashed".into(), "true".into());
            por(l, "dash_length", 2000);
            por(l, "break_length", 250);
            por(l, "half_outer_dashes", true);
        });
    })
}

/// Riscos de muros e vedações e meio ponto de um muro: como o modelo os desenha e como outros mapas os têm, em µm, medido
/// no ficheiro de um deles. Nesses, o risco está centrado no lugar dele e o meio ponto começa na borda do muro.
const FORMAS: [[&str; 2]; 4] = [
    ["0 0;375 650;", "-190 0;190 650;"],
    ["450 0;825 650;", "260 0;640 640;"],
    ["-450 0;-75 650;", "-640 0;-260 640;"],
    ["-300 0 1;-300 166;-166 300;0 300 1;166 300;300 166;300 0;-300 0;-300 0 18;",
     "-300 0;-300 90 1;-300 256;-166 390;0 390 1;166 390;300 256;300 90;300 0;-300 0 18;"],
];
/// O mesmo para a distância da ponta de um talude ao primeiro risco.
const PONTA_DO_TALUDE: [i32; 2] = [100, 200];

/// Troca a forma de um símbolo pela outra que ele costuma ter. Devolve se ele tem duas.
pub fn outra_forma(s: &mut Element) -> bool {
    let mut trocada = false;
    match s.attributes.get("code").map(String::as_str) {
        Some("513.2" | "516" | "518") => com_filhos_mut(s, "line_symbol", &mut |l| com_filhos_mut(l, "mid_symbol", &mut |m| em_todos(m, "coords", |c| {
            let texto = c.get_text().unwrap_or_default().trim().to_string();
            if let Some(nova) = FORMAS.iter().find_map(|f| (0..2).find(|&k| f[k] == texto).map(|k| f[1 - k])) {
                por(c, "count", nova.matches(';').count());
                c.children = vec![xmltree::XMLNode::Text(nova.into())];
                trocada = true;
            }
        }))),
        Some("104" | "104.1") => em_todos(s, "line_symbol", |l| {
            let ponta = |k: usize| PONTA_DO_TALUDE[k].to_string();
            if let Some(k) = (0..2).find(|&k| l.attributes.get("end_length").is_some_and(|p| *p == ponta(k))) {
                por(l, "end_length", ponta(1 - k));
                trocada = true;
            }
        }),
        _ => {}
    }
    trocada
}

/// Prepara um conjunto de símbolos acabado de abrir: medidas usadas pelo OCAD e símbolos auxiliares.
pub fn preparar(f: &mut Ficheiro) -> Resultado<()> {
    completar(f)?;
    let cor = |f: &Ficheiro, nome: &str| f.conjunto.nomes_das_cores.iter().find(|(_, n)| *n == nome).map(|(p, _)| *p)
        .ok_or_else(|| format!("Cor inexistente no modelo: {nome}"));
    let (cinzento, preto, branco, branco_verde) =
        (cor(f, "Black 50%")?, cor(f, "Black 100%")?, cor(f, "White for railway")?, cor(f, "White over green")?);
    f.alterar(|raiz| com_filhos_mut(raiz, "symbol", &mut |s| {
        match s.attributes.get("code").map(String::as_str) {
            Some("521.3") => em_todos(s, "area_symbol", |a| por(a, "inner_color", cinzento)), // o modelo tem 60 %
            // Raio interior e espessura dos anéis e largura das sebes, medidos em exportações do OCAD.
            // O OCAD começa e acaba a linha com meio intervalo e desenha sempre pelo menos um ponto ou risco.
            Some(codigo @ ("513.1" | "513.2" | "516" | "518")) => {
                let fim = if codigo == "513.2" { 950 } else { 1875 };
                com_filhos_mut(s, "line_symbol", &mut |l| if l.attributes.get("segment_length").is_some_and(|p| *p == (2 * fim).to_string()) {
                    por(l, "end_length", fim);
                    por(l, "show_at_least_one_symbol", true);
                });
            }
            // O OCAD roda qualquer símbolo pontual; o Mapper, só os que o dizem.
            Some("311") => em_todos(s, "point_symbol", |p| por(p, "rotatable", true)),
            Some("530") => em_todos(s, "point_symbol", |p| {
                por(p, "inner_radius", 280);
                por(p, "outer_width", 220);
            }),
            Some(codigo @ ("417" | "418")) => {
                // O branco das árvores tapa o pavimento e as áreas, e não só o verde.
                let branquear = |p: &mut Element| if p.attributes.get("inner_color").is_some_and(|c| *c == branco_verde.to_string()) {
                    por(p, "inner_color", branco);
                };
                let grande = codigo == "417";
                em_todos(s, "point_symbol", |p| {
                    branquear(p);
                    if grande {
                        por(p, "inner_radius", 350);
                        por(p, "outer_width", 250);
                        em_todos(p, "point_symbol", |p| {
                            branquear(p);
                            por(p, "inner_radius", 700);
                        });
                    }
                });
            }
            // Os cantos de uma piscina são vivos.
            Some(CONTORNO_DA_AGUA) => em_todos(s, "line_symbol", |l| por(l, "join_style", 1)),
            Some("410.1" | "408.3") => em_todos(s, "line_symbol", |l| por(l, "line_width", 260)),
            // Riscas da zona proibida: 0,20 mm a cada 1,25 mm.
            Some("709") => em_todos(s, "pattern", |p| {
                por(p, "line_spacing", 1250);
                por(p, "line_width", 200);
            }),
            _ => {}
        }
    }));
    f.acrescentar_simbolo("515", MURALHA, "Impassable wall, thick (0.70 mm)", |s| em_todos(s, "line_symbol", |l| por(l, "line_width", 700)))?;
    f.acrescentar_simbolo("204", PONTO_REDONDO, "Small round object, meaning to be confirmed", |s| {
        em_todos(s, "point_symbol", |p| por(p, "inner_radius", 240));
    })?;
    f.acrescentar_simbolo("501.3", PONTOS_CINZENTOS, "Paved area with gray dots", |s| em_todos(s, "point_symbol", |p| por(p, "inner_color", cinzento)))?;
    f.acrescentar_simbolo(PONTOS_CINZENTOS, PONTOS_CINZENTOS_SOLTOS, "Gray dots", |s| em_todos(s, "area_symbol", |a| por(a, "inner_color", -1)))?;
    f.acrescentar_simbolo("521.3", TRIANGULO, "Bridge or tunnel entrance (ISSprOM 2019-2: 512.1)", |s| {
        em_todos(s, "area_symbol", |a| por(a, "inner_color", preto));
    })?;
    f.acrescentar_simbolo("515", PILAR_ALONGADO, "Pillar, elongated", |_| {})?;
    f.acrescentar_simbolo("513.1", MURO_LISO, "Passable wall, without dots", |s| {
        em_todos(s, "line_symbol", |l| l.children.retain(|c| c.as_element().is_none_or(|c| c.name != "mid_symbol")));
    })?;
    f.acrescentar_simbolo("513.1", PONTO_DE_MURO, "Passable wall, dot", |s| {
        let mut ponto = None;
        com_filhos_mut(s, "mid_symbol", &mut |m| com_filhos_mut(m, "point_symbol", &mut |p| ponto = Some(p.clone())));
        if let Some(mut ponto) = ponto {
            por(s, "type", 1);
            por(&mut ponto, "rotatable", true);
            if let Some(n) = s.children.iter_mut().find(|c| c.as_element().is_some_and(|c| c.name == "line_symbol")) {
                *n = xmltree::XMLNode::Element(ponto);
            }
        }
    })?;
    for largura in (300..=1400).step_by(50) {
        let codigo = codigo_da_escada(largura as f64 / 1000.0);
        f.acrescentar_simbolo("532.7", &codigo, &format!("Stairway, {:.2} mm wide", largura as f64 / 1000.0), |s| {
            em_todos(s, "line_symbol", |l| {
                if l.children.iter().all(|c| c.as_element().is_none_or(|c| c.name != "borders")) {
                    return; // o traço do próprio degrau
                }
                por(l, "color", -1);
                por(l, "line_width", largura - 100);
                por(l, "minimum_mid_symbol_count", 0);
                em_todos(l, "border", |b| {
                    por(b, "width", 100);
                    por(b, "shift", 0);
                });
                com_filhos_mut(l, "mid_symbol", &mut |m| com_filhos_mut(m, "coords", &mut |c| {
                    c.children = vec![xmltree::XMLNode::Text(format!("0 {};0 {};", largura / 2, -largura / 2))];
                }));
            });
        })?;
    }
    for k in 0..36i32 {
        let graus = (-5 * k).rem_euclid(180);
        f.acrescentar_simbolo("709", &codigo_da_passagem(5.0 * k as f64), &format!("Two-level passage, white stripes at {graus} degrees"), |s| {
            em_todos(s, "area_symbol", |a| {
                por(a, "min_area", 0);
                por(a, "patterns", 1);
                let mut primeira = true;
                a.children.retain(|c| c.as_element().is_none_or(|c| c.name != "pattern" || std::mem::take(&mut primeira)));
            });
            em_todos(s, "pattern", |p| {
                por(p, "angle", format!("{:.6}", (graus as f64).to_radians()));
                por(p, "line_spacing", 710);
                por(p, "line_width", 360);
                por(p, "color", branco);
            });
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_outra_forma_da_outra_e_a_primeira() {
        let vedacao = r#"<symbol code="518"><line_symbol><mid_symbol><symbol><point_symbol>
            <element><object><coords count="2">450 0;825 650;</coords></object></element>
            <element><object><coords count="2">-450 0;-75 650;</coords></object></element>
            </point_symbol></symbol></mid_symbol></line_symbol></symbol>"#;
        let talude = r#"<symbol code="104"><line_symbol segment_length="750" end_length="100"/></symbol>"#;
        for texto in [vedacao, talude] {
            let modelo = Element::parse(texto.as_bytes()).unwrap();
            let mut s = modelo.clone();
            assert!(outra_forma(&mut s));
            assert_ne!(s, modelo);
            assert!(outra_forma(&mut s));
            assert_eq!(s, modelo);
        }
        let mut muro = Element::parse(r#"<symbol code="515"><line_symbol end_length="100"/></symbol>"#.as_bytes()).unwrap();
        assert!(!outra_forma(&mut muro));
    }
}
