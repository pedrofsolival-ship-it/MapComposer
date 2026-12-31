//! Rever o mapa todo, zona a zona, para nenhum sítio ficar por ver.

use mapcomposer_comum::mapa::Imagem;

use super::*;
use crate::desenhar::desenhar;

/// Lado de cada zona, em milímetros do mapa.
const LADO: f64 = 40.0;
/// Parte da zona que tem de ter alguma coisa desenhada na imagem.
const DESENHADA: f64 = 0.005;

pub(super) struct Revisao {
    pub zonas: Vec<Caixa>,
    pub atual: usize,
}

/// Divide a área em zonas iguais e percorre-as aos ziguezagues, para a seguinte ficar sempre ao lado.
fn dividir(area: Caixa, lado: f64) -> Vec<Caixa> {
    let [x0, y0, x1, y1] = area.0;
    let [colunas, linhas] = [x1 - x0, y1 - y0].map(|t| (t / lado).ceil().max(1.0) as usize);
    let [l, a] = [(x1 - x0) / colunas as f64, (y1 - y0) / linhas as f64];
    (0..linhas).flat_map(|y| (0..colunas).map(move |x| if y % 2 == 0 { x } else { colunas - 1 - x }).map(move |x| {
        Caixa([x0 + x as f64 * l, y0 + y as f64 * a, x0 + (x + 1) as f64 * l, y0 + (y + 1) as f64 * a].map(f64::round))
    })).collect()
}

/// Se há alguma coisa nesta zona, além de papel branco. A cópia está reduzida f vezes.
fn desenhada(copia: &Imagem, f: f64, z: &Caixa) -> bool {
    let [x0, y0, x1, y1] = z.0.map(|v| (v / f) as usize);
    let (x1, y1) = (x1.min(copia.largura), y1.min(copia.altura));
    let escuros = (y0..y1).flat_map(|y| &copia.rgb[y * copia.largura + x0..y * copia.largura + x1]).filter(|c| c.iter().any(|&v| v < 235)).count();
    escuros as f64 > DESENHADA * ((x1 - x0) * (y1 - y0)) as f64
}

impl Janela {
    pub(super) fn trocar_revisao(&mut self) {
        if self.revisao.take().is_some() {
            self.a_assinalar = false;
            return;
        }
        let (Some(i), Some(m)) = (self.imagem.clone(), self.mapa.clone()) else { return };
        // Só a parte convertida, com uma folga para se ver o que falta nas margens.
        let (k, d) = (self.encaixe.escala(), self.encaixe.desvio);
        let mapa = Caixa([0, 1, 2, 3].map(|e| m.caixa.0[e] * k + d[e % 2])).alargar(self.encaixe.ppp / 25.4 * 2.0);
        let n = i.niveis.len().min(4) - 1; // uma cópia reduzida chega
        let (copia, f) = (&i.niveis[n], (1u32 << n) as f64);
        let mut zonas: Vec<Caixa> = self.na_imagem(mapa).map(|a| self.no_papel(a)).filter(|a| !a.vazia()).map(|a| dividir(a, LADO / 25.4 * self.encaixe.ppp)).unwrap_or_default()
            .into_iter().filter(|z| desenhada(copia, f, z)).collect();
        // Os títulos e os logótipos ficam para o fim: a imagem tem lá alguma coisa, mas o mapa não.
        let (largura, altura) = (copia.largura, copia.altura);
        let convertido = desenhar(&Pedido { imagem: None, mapa: Some(m), encaixe: self.encaixe, ocultos: Default::default(), origem: [0.0; 2],
            ampliacao: 1.0 / f, largura, altura, papel: self.papel() });
        if let Some(c) = convertido.mapa {
            let c = Imagem { largura, altura, rgb: c.pixels().iter().map(|p| if p.a() == 0 { [255; 3] } else { [p.r(), p.g(), p.b()] }).collect() };
            zonas.sort_by_key(|z| !desenhada(&c, f, z));
        }
        if zonas.is_empty() {
            self.aviso = "Não há nada para rever: o mapa não assenta na imagem. Confirme o painel Encaixe.".into();
            return;
        }
        self.relatorio.vistas.retain(|v| zonas.iter().any(|z| z.0 == *v));
        self.relatorio.zonas = zonas.len();
        let atual = self.por_ver(&zonas).unwrap_or(0);
        self.revisao = Some(Revisao { zonas, atual });
        (self.a_assinalar, self.a_selecionar, self.ancora) = (true, false, None);
        self.zona = self.zona.filter(|_| self.edicao.recortar);
        self.modo = Modo::LadoALado;
        self.camadas = [true; 2];
        self.ir_a_zona = true;
        self.aviso = "Compare os dois lados e carregue em cada erro. Espaço passa à zona seguinte.".into();
    }

    fn no_papel(&self, c: Caixa) -> Caixa {
        let p = self.papel().0;
        Caixa([c.0[0].max(p[0]), c.0[1].max(p[1]), c.0[2].min(p[2]), c.0[3].min(p[3])])
    }

    fn por_ver(&self, zonas: &[Caixa]) -> Option<usize> {
        zonas.iter().position(|z| !self.relatorio.vistas.contains(&z.0))
    }

    /// Dá a zona por vista e passa à seguinte; no fim, às que tenham ficado para trás.
    pub(super) fn zona_seguinte(&mut self) {
        let Some(mut r) = self.revisao.take() else { return };
        let z = r.zonas[r.atual].0;
        if !self.relatorio.vistas.contains(&z) {
            self.relatorio.vistas.push(z);
            self.relatorio.por_guardar = true;
        }
        let seguinte = if r.atual + 1 < r.zonas.len() { Some(r.atual + 1) } else { self.por_ver(&r.zonas) };
        match seguinte {
            Some(n) => {
                r.atual = n;
                self.revisao = Some(r);
                self.ir_a_zona = true;
            }
            None => {
                self.a_assinalar = false;
                self.enquadrar = true;
                self.aviso = if self.relatorio.pontos.is_empty() { "Mapa todo visto, sem erros assinalados.".into() }
                    else { "Mapa todo visto. Exporte o relatório para o enviar.".into() };
            }
        }
    }

    pub(super) fn zona_anterior(&mut self) {
        if let Some(r) = &mut self.revisao {
            r.atual = r.atual.saturating_sub(1);
            self.ir_a_zona = true;
        }
    }

    pub(super) fn faixa_da_revisao(&mut self, ui: &mut egui::Ui) {
        let Some(r) = &self.revisao else { return };
        let (n, total, z) = (r.atual, r.zonas.len(), r.zonas[r.atual].0);
        let aqui = self.relatorio.pontos.iter().map(|p| p.posicao_px).filter(|p| p[0] >= z[0] && p[1] >= z[1] && p[0] < z[2] && p[1] < z[3]).count();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(forte(format!("Zona {} de {total}", n + 1)));
            ui.label(match aqui { 0 => "sem erros assinalados".to_string(), 1 => "1 erro".into(), n => format!("{n} erros") });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(egui::Button::new("Zona seguinte").shortcut_text("Espaço").fill(tema::ATIVO)).on_hover_text("Dar esta zona por vista e passar à seguinte").clicked() {
                    self.zona_seguinte();
                }
                if ui.add_enabled(n > 0, egui::Button::new("Anterior")).on_hover_text("Voltar à zona anterior (Backspace)").clicked() {
                    self.zona_anterior();
                }
                if ui.button("Interromper").on_hover_text("Parar aqui. Ao carregar outra vez em \"Rever mapa\", continua nas zonas por ver.").clicked() {
                    self.trocar_revisao();
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(format!("{} vistas. Segure X para trocar os lados.", self.relatorio.vistas.len())).color(tema::FRACO)).truncate());
                });
            });
        });
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn as_zonas_cobrem_a_area_e_seguem_se_lado_a_lado() {
        let z = dividir(Caixa([10.0, 20.0, 1010.0, 520.0]), 400.0);
        assert_eq!(z.len(), 6);
        assert_eq!((z[0].0, z[5].0), ([10.0, 20.0, 343.0, 270.0], [10.0, 270.0, 343.0, 520.0]));
        assert!(z.windows(2).all(|w| w[0].alargar(1.0).toca(&w[1])));
    }
}
