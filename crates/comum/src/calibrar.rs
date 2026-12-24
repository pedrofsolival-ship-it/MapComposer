//! Calibração: mede na imagem o tamanho com que o programa de origem desenhou cada símbolo.
//!
//! Dois mapas da mesma norma podem ter árvores, muros ou traços com medidas um pouco diferentes. Uma
//! medida errada repete-se em todos os objetos do símbolo; por isso só se muda se ficarem mais certos
//! em conjunto, e a medida nova fica escrita no ficheiro do mapa.

use std::collections::HashMap;
use std::sync::Arc;

use rayon::prelude::*;
use xmltree::Element;

use crate::conferir::{Comparador, GANHO};
use crate::mapa::{Mapa, Peca, Vista};
use crate::omap::{com_filhos_mut, Ficheiro};
use crate::simbolos::{simbolo_isolado, simbolos_do_mapa, Simbolo};

/// Objetos de cada símbolo que servem de amostra.
const AMOSTRA: usize = 90;

/// Pares de medidas de um símbolo que se experimentam em conjunto.
const PARES: usize = 10;

/// Uma medida de um símbolo: o caminho até ao elemento dela, pelos índices dos filhos, e o atributo.
type Lugar = (Vec<usize>, &'static str);

#[derive(Clone, Debug, PartialEq)]
pub struct Calibrada {
    pub codigo: String,
    pub medida: &'static str,
    /// Milésimos de milímetro.
    pub antes: i32,
    pub depois: i32,
    /// Píxeis errados a menos na amostra.
    pub ganho: f64,
}

fn valor(e: &Element, atributo: &str) -> i32 {
    e.attributes.get(atributo).and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// As medidas que o desenho usa, no símbolo e nos que ele tem dentro. Sem `riscos`, ficam de fora as dos riscos e pontos ao
/// longo de uma linha: enquanto ela não começa e acaba onde deve, eles estão ao lado do sítio, e quanto mais finos, menos erro.
fn medidas(e: &Element, riscos: bool, caminho: &mut Vec<usize>, saida: &mut Vec<Lugar>) {
    let mut juntar = |nomes: &[&'static str]| {
        saida.extend(nomes.iter().filter(|n| valor(e, n) > 0).map(|&n| (caminho.clone(), n)));
    };
    match e.name.as_str() {
        "point_symbol" => juntar(&["inner_radius", "outer_width"]),
        "border" => juntar(&["width", "shift"]),
        "line_symbol" => {
            juntar(&["line_width"]);
            if e.attributes.get("dashed").is_some_and(|d| d == "true") {
                juntar(&["dash_length", "break_length"]);
            }
            if riscos && e.get_child("mid_symbol").is_some() {
                juntar(&["segment_length", "end_length"]);
            }
        }
        _ => {}
    }
    for (i, f) in e.children.iter().enumerate() {
        if let Some(f) = f.as_element().filter(|f| f.name != "description" && f.name != "object" && (riscos || f.name != "mid_symbol")) {
            caminho.push(i);
            medidas(f, riscos, caminho, saida);
            caminho.pop();
        }
    }
}

fn por_medida(e: &mut Element, (caminho, atributo): &Lugar, valor: i32) {
    let alvo = caminho.iter().fold(e, |e, &i| e.children[i].as_mut_element().expect("o caminho leva a um elemento"));
    alvo.attributes.insert(atributo.to_string(), valor.to_string());
}

fn ler_medida(e: &Element, (caminho, atributo): &Lugar) -> i32 {
    valor(caminho.iter().fold(e, |e, &i| e.children[i].as_element().expect("o caminho leva a um elemento")), atributo)
}

/// Uma medida que muda muito mais do que isto mostra objetos mal reconhecidos, e não outra norma.
fn plausivel(antes: i32, depois: i32) -> bool {
    (0.6 * antes as f64..=1.6 * antes as f64).contains(&(depois as f64))
}

impl Mapa {
    /// Escolhe, para cada símbolo que se pode desenhar de duas formas, a que condiz com a imagem. `outra`: troca a forma
    /// do símbolo pela outra, se ele tiver duas. Devolve os que mudaram, com os píxeis errados a menos na amostra.
    pub fn escolher_formas(&mut self, ficheiro: &mut Ficheiro, outra: impl Fn(&mut Element) -> bool) -> Vec<(String, f64)> {
        let mut trocados: Vec<(Element, f64)> = Vec::new();
        for s in simbolos_do_mapa(ficheiro.raiz()) {
            let mut novo = s.clone();
            let Some(codigo) = s.attributes.get("code").filter(|_| outra(&mut novo)) else { continue };
            let usos: Vec<usize> = (0..self.pecas.len())
                .filter(|&i| self.pecas[i].as_ref().is_some_and(|p| *p.codigo == **codigo && self.janela(p.caixa).is_some() && p.caixa.tamanho() < 4e6)).collect();
            let amostra: Vec<usize> = usos.iter().step_by(usos.len().div_ceil(AMOSTRA).max(1)).copied().collect();
            let custo = |s: &Element| -> f64 {
                let simbolo = Arc::new(simbolo_isolado(s));
                amostra.par_iter().map(|&i| self.custo_com_a_forma(i, &simbolo)).sum()
            };
            let ganho = custo(s) - custo(&novo);
            if ganho > (0.15 * amostra.len() as f64).max(4.0) {
                trocados.push((novo, ganho));
            }
        }
        self.trocar_simbolos(ficheiro, trocados.iter().map(|t| &t.0));
        trocados.into_iter().map(|(s, ganho)| (s.attributes["code"].clone(), ganho)).collect()
    }

    /// Custo de um objeto desenhado com outro símbolo. Se ele tiver riscos, contam no melhor lugar que puderem ter: o
    /// que têm agora foi escolhido para a forma antiga.
    fn custo_com_a_forma(&self, i: usize, simbolo: &Arc<Simbolo>) -> f64 {
        let Some(peca) = self.pecas[i].as_deref() else { return 0.0 };
        let mut vista = self.vista();
        let desenhada = |vista: &Vista| Comparador::novo(vista, Some(i), None).custo(&peca.com_simbolo(&self.desenhador, simbolo.clone())).0;
        let Some(liso) = simbolo.sem_riscos() else { return desenhada(&vista) };
        vista.mudadas.insert(i, None);
        let familia = [("", Arc::new(liso)), (&*peca.codigo, simbolo.clone())];
        // Sem comparar com a distribuição atual: ela foi escolhida para a forma antiga e favorecia-a.
        vista.distribuir_riscos(&peca.aneis[0], &familia, GANHO).map_or_else(|| desenhada(&vista), |(custo, _)| custo)
    }

    /// Põe no ficheiro e no mapa os símbolos dados, no lugar dos que têm o mesmo id.
    fn trocar_simbolos<'a>(&mut self, ficheiro: &mut Ficheiro, novos: impl Iterator<Item = &'a Element>) {
        let novos: HashMap<&String, &Element> = novos.filter_map(|s| Some((s.attributes.get("id")?, s))).collect();
        if novos.is_empty() {
            return;
        }
        ficheiro.alterar(|raiz| com_filhos_mut(raiz, "symbol", &mut |s| {
            if let Some(&novo) = s.attributes.get("id").and_then(|id| novos.get(id)) {
                *s = novo.clone();
            }
        }));
        self.trocar_conjunto(ficheiro.conjunto.clone());
    }

    /// Calibra os símbolos usados no mapa, exceto os que a função indicar.
    pub fn calibrar(&mut self, ficheiro: &mut Ficheiro, fixo: impl Fn(&str) -> bool) -> Vec<Calibrada> {
        let mut usos: HashMap<Arc<str>, Vec<usize>> = HashMap::new();
        for (i, p) in self.pecas.iter().enumerate() {
            if let Some(p) = p.as_ref().filter(|p| !fixo(&p.codigo) && self.janela(p.caixa).is_some()) {
                usos.entry(p.codigo.clone()).or_default().push(i);
            }
        }
        let elementos: Vec<Element> = simbolos_do_mapa(ficheiro.raiz())
            .filter(|s| s.attributes.get("code").and_then(|c| usos.get(c.as_str())).is_some_and(|u| u.len() >= 3)).cloned().collect();
        let resultados: Vec<(Element, Vec<Calibrada>)> = elementos.into_par_iter().map(|mut s| {
            let codigo = s.attributes["code"].clone();
            let mudancas = self.calibrar_simbolo(&mut s, &codigo, &usos[codigo.as_str()]);
            (s, mudancas)
        }).filter(|(_, m)| !m.is_empty()).collect();
        self.trocar_simbolos(ficheiro, resultados.iter().map(|r| &r.0));
        let mut saida: Vec<Calibrada> = resultados.into_iter().flat_map(|(_, m)| m).collect();
        saida.sort_by(|a, b| b.ganho.total_cmp(&a.ganho));
        saida
    }

    fn calibrar_simbolo(&self, s: &mut Element, codigo: &str, usos: &[usize]) -> Vec<Calibrada> {
        let vista = self.vista();
        let passo = usos.len().div_ceil(AMOSTRA);
        let amostra: Vec<(&Peca, Comparador)> = usos.iter().step_by(passo).filter_map(|&i| self.pecas[i].as_deref().map(|p| (p, i)))
            .filter(|(p, _)| p.caixa.tamanho() < 4e6).map(|(p, i)| (p, Comparador::novo(&vista, Some(i), None))).collect();
        let custo = |s: &Element| -> f64 {
            let simbolo: Arc<Simbolo> = Arc::new(simbolo_isolado(s));
            amostra.iter().map(|(p, c)| c.custo(&p.com_simbolo(&self.desenhador, simbolo.clone())).0).sum()
        };
        let mut lugares = Vec::new();
        medidas(s, self.calibrar_riscos, &mut Vec::new(), &mut lugares);
        if lugares.is_empty() || amostra.len() < 3 {
            return Vec::new();
        }
        let iniciais: Vec<i32> = lugares.iter().map(|l| ler_medida(s, l)).collect();
        let mut atual = custo(s);
        let minimo = (0.15 * amostra.len() as f64).max(4.0);
        let mut ganhos = vec![0.0; lugares.len()];
        for _ in 0..4 {
            let mut mudou = false;
            for (l, lugar) in lugares.iter().enumerate() {
                let v = ler_medida(s, lugar);
                let passos = [(20, 0.02), (45, 0.05), (90, 0.1)].map(|(p, f)| p.max((v as f64 * f) as i32));
                let melhor = passos.iter().flat_map(|p| [v - p, v + p]).filter(|&n| n > 10 && plausivel(iniciais[l], n)).map(|n| {
                    let mut novo = s.clone();
                    por_medida(&mut novo, lugar, n);
                    (custo(&novo), novo)
                }).min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((c, novo)) = melhor.filter(|(c, _)| atual - c > minimo) {
                    ganhos[l] += atual - c;
                    (*s, atual, mudou) = (novo, c, true);
                }
            }
            // Medidas que se compensam (raio de dentro e espessura do anel, por exemplo) só melhoram juntas.
            for (a, b) in (0..lugares.len()).flat_map(|a| (a + 1..lugares.len()).map(move |b| (a, b))).take(PARES) {
                let (va, vb) = (ler_medida(s, &lugares[a]), ler_medida(s, &lugares[b]));
                let melhor = [-60, -30, 30, 60].into_iter().flat_map(|p| [-p, -p / 2, p / 2, p].map(|q| (va + p, vb + q)))
                    .filter(|&(x, y)| x > 10 && y > 10 && plausivel(iniciais[a], x) && plausivel(iniciais[b], y)).map(|(x, y)| {
                        let mut novo = s.clone();
                        por_medida(&mut novo, &lugares[a], x);
                        por_medida(&mut novo, &lugares[b], y);
                        (custo(&novo), novo)
                    }).min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((c, novo)) = melhor.filter(|(c, _)| atual - c > minimo) {
                    ganhos[a] += atual - c;
                    ganhos[b] += atual - c;
                    (*s, atual, mudou) = (novo, c, true);
                }
            }
            if !mudou {
                break;
            }
        }
        lugares.iter().enumerate().filter(|(l, _)| ganhos[*l] > 0.0).map(|(l, lugar)| Calibrada {
            codigo: codigo.into(), medida: lugar.1, antes: iniciais[l], depois: ler_medida(s, lugar), ganho: ganhos[l],
        }).filter(|c| c.antes != c.depois).collect()
    }
}
