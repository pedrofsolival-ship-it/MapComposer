//! O visualizador da imagem: zoom e deslocamento com o `PanZoom` do purplepen-rust, ladrilhos de textura e o pixel
//! sob o cursor.
//!
//! Coordenadas do mundo: 1 unidade = 1 pixel da imagem, x para a direita e y para cima (como o `PanZoom` espera); a
//! imagem ocupa x em [0, largura] e y em [-altura, 0], por isso a linha `r` da imagem está em y = -r.

use crate::imagem::{ImagemRaster, Ladrilho, ladrilhos};
use crate::tema::Paleta;
use egui::{Color32, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use pp_ui::map_viewer::geom::{PointD, RectD};
use pp_ui::map_viewer::pan_zoom::{ConstrainedScrolling, PanZoom, ScrollBarVisibility};

/// Píxeis lógicos por milímetro do `PanZoom` a zoom 1 (96 / 25,4).
const PIXEIS_POR_MM: f64 = 96.0 / 25.4;
/// Pontos de deslocamento da roda que correspondem a um entalhe.
const PONTOS_POR_ENTALHE: f32 = 40.0;

/// Um mapa pronto a mostrar: a imagem e as suas texturas.
pub struct MapaVisivel {
    /// A imagem completa.
    pub imagem: ImagemRaster,
    /// As texturas, uma por ladrilho.
    pub texturas: Vec<(Ladrilho, TextureHandle)>,
}

impl MapaVisivel {
    /// Envia a imagem para a placa gráfica, em ladrilhos de lado não superior a `lado_max`.
    pub fn novo(ctx: &egui::Context, nome: &str, imagem: ImagemRaster, lado_max: usize) -> MapaVisivel {
        let opcoes = TextureOptions { magnification: egui::TextureFilter::Nearest, ..TextureOptions::LINEAR };
        let lado = u32::try_from(lado_max).unwrap_or(u32::MAX);
        let texturas = ladrilhos(imagem.largura, imagem.altura, lado)
            .into_iter()
            .enumerate()
            .map(|(i, l)| (l, ctx.load_texture(format!("{nome}#{i}"), imagem.recortar(l), opcoes)))
            .collect();
        MapaVisivel { imagem, texturas }
    }

    /// Os limites da imagem no mundo.
    pub fn limites(&self) -> RectD {
        limites(self.imagem.largura, self.imagem.altura)
    }
}

/// Os limites no mundo de uma imagem.
pub fn limites(largura: u32, altura: u32) -> RectD {
    RectD::new(0.0, -f64::from(altura), f64::from(largura), f64::from(altura))
}

/// O pixel (coluna, linha) de um ponto do mundo, se estiver dentro de uma imagem com estas dimensões.
pub fn pixel_do_mundo(p: PointD, largura: u32, altura: u32) -> Option<(u32, u32)> {
    let (coluna, linha) = (p.x.floor(), (-p.y).floor());
    (coluna >= 0.0 && linha >= 0.0 && coluna < f64::from(largura) && linha < f64::from(altura))
        .then_some((coluna as u32, linha as u32))
}

/// O estado do visualizador.
pub struct Visualizador {
    pz: PanZoom,
    /// Ajustar a imagem à janela no próximo desenho (depois de saber o tamanho da área).
    ajustar_pendente: bool,
    /// O pixel sob o cursor no último desenho.
    pixel_cursor: Option<(u32, u32)>,
}

impl Default for Visualizador {
    fn default() -> Visualizador {
        Visualizador::novo()
    }
}

impl Visualizador {
    /// Um visualizador sem imagem.
    pub fn novo() -> Visualizador {
        let mut pz = PanZoom::new();
        pz.set_zoom_limits(0.005, 50.0);
        pz.set_constrained_scrolling(ConstrainedScrolling::KeepSome);
        pz.set_scroll_bar_visibility(ScrollBarVisibility::Hidden, ScrollBarVisibility::Hidden);
        Visualizador { pz, ajustar_pendente: false, pixel_cursor: None }
    }

    /// Muda a imagem mostrada (`None`: nenhuma) e ajusta-a à janela.
    pub fn definir_imagem(&mut self, dimensoes: Option<(u32, u32)>) {
        self.pz.set_drawing(dimensoes.map(|(l, a)| limites(l, a)));
        self.ajustar_pendente = dimensoes.is_some();
        self.pixel_cursor = None;
    }

    /// Ajusta a imagem à janela.
    pub fn ajustar(&mut self) {
        self.ajustar_pendente = self.pz.drawing_bounds().is_some();
    }

    /// Zoom a 100 %: um pixel da imagem por pixel lógico do ecrã.
    pub fn tamanho_real(&mut self) {
        self.pz.set_zoom((1.0 / PIXEIS_POR_MM) as f32);
    }

    /// Píxeis do ecrã por pixel da imagem (1,0 = 100 %).
    pub fn escala(&self) -> f64 {
        f64::from(self.pz.world_to_pixel_distance(1.0))
    }

    /// O pixel sob o cursor.
    pub fn pixel_cursor(&self) -> Option<(u32, u32)> {
        self.pixel_cursor
    }

    /// Desenha o visualizador em toda a área disponível e trata o rato.
    pub fn mostrar(&mut self, ui: &mut Ui, mapa: Option<&MapaVisivel>) {
        let (resposta, pintor) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let area = resposta.rect;
        let pintor = pintor.with_clip_rect(area);
        self.pz.arrange(f64::from(area.width()), f64::from(area.height()), 0.0, f64::from(ui.pixels_per_point()));
        let paleta = Paleta::do_ui(ui);
        pintor.rect_filled(area, 0.0, paleta.superficie);

        let Some(mapa) = mapa else {
            pintor.text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                "Abra uma imagem (botão «Abrir imagem…» ou arraste um ficheiro para a janela)",
                egui::FontId::proportional(14.0),
                paleta.texto_secundario,
            );
            self.pixel_cursor = None;
            return;
        };

        if self.ajustar_pendente && area.width() > 0.0 && area.height() > 0.0 {
            self.pz.fit_rectangle(mapa.limites());
            self.ajustar_pendente = false;
        }

        let local = |p: Pos2| PointD::new(f64::from(p.x - area.min.x), f64::from(p.y - area.min.y));
        // Rato: arrastar desloca; roda e gesto de pinça fazem zoom em torno do cursor.
        if let Some(p) = resposta.interact_pointer_pos() {
            if resposta.drag_started() {
                // O egui só reconhece o arrasto depois de o cursor se mover um pouco: começa no ponto onde o botão
                // foi premido, para a imagem seguir o cursor desde o início.
                let origem = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
                self.pz.begin_panning(local(origem), 0);
                self.pz.pan_move(local(p));
            } else if resposta.dragged() {
                self.pz.pan_move(local(p));
            }
        }
        if resposta.drag_stopped() {
            self.pz.end_panning();
        }
        if let Some(p) = resposta.hover_pos() {
            let (rolar, pinca) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
            if rolar.y != 0.0 {
                self.pz.zoom_with_wheel(local(p), f64::from(rolar.y / PONTOS_POR_ENTALHE));
            }
            if pinca != 1.0 {
                let mundo = self.pz.pixel_to_world(local(p));
                self.pz.zoom_around_point(mundo, self.pz.zoom() * pinca);
            }
        }
        if resposta.double_clicked() {
            self.ajustar_pendente = true;
        }

        // Os ladrilhos.
        for (l, textura) in &mapa.texturas {
            let mundo =
                RectD::new(f64::from(l.x), -f64::from(l.y + l.altura), f64::from(l.largura), f64::from(l.altura));
            let r = self.pz.world_to_pixel_rect(mundo);
            let ecra = Rect::from_min_size(
                area.min + vec2(r.x as f32, r.y as f32),
                Vec2::new(r.width as f32, r.height as f32),
            );
            if ecra.intersects(area) {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                pintor.image(textura.id(), ecra, uv, Color32::WHITE);
            }
        }

        // Contorno da imagem, para a distinguir do fundo quando as margens são da mesma cor.
        let r = self.pz.world_to_pixel_rect(mapa.limites());
        let ecra =
            Rect::from_min_size(area.min + vec2(r.x as f32, r.y as f32), Vec2::new(r.width as f32, r.height as f32));
        pintor.rect_stroke(ecra, 0.0, egui::Stroke::new(1.0, paleta.contorno), egui::StrokeKind::Outside);

        self.pixel_cursor = resposta
            .hover_pos()
            .and_then(|p| pixel_do_mundo(self.pz.pixel_to_world(local(p)), mapa.imagem.largura, mapa.imagem.altura));
        if resposta.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn pixel_do_mundo_e_limites() {
        assert_eq!(pixel_do_mundo(PointD::new(0.5, -0.5), 10, 20), Some((0, 0)));
        assert_eq!(pixel_do_mundo(PointD::new(9.99, -19.99), 10, 20), Some((9, 19)));
        assert_eq!(pixel_do_mundo(PointD::new(10.0, -1.0), 10, 20), None);
        assert_eq!(pixel_do_mundo(PointD::new(1.0, 0.5), 10, 20), None);
        assert_eq!(pixel_do_mundo(PointD::new(-0.1, -1.0), 10, 20), None);
    }

    #[test]
    fn ajustar_mostra_a_imagem_inteira_centrada() {
        let mut v = Visualizador::novo();
        v.pz.arrange(800.0, 600.0, 0.0, 1.0);
        v.pz.set_drawing(Some(limites(1953, 2000)));
        v.pz.fit_rectangle(limites(1953, 2000));
        // A altura limita: 600 px de ecrã para 2000 px de imagem.
        assert!((v.escala() - 0.3).abs() < 1e-4, "escala {}", v.escala());
        // O centro do ecrã é o centro da imagem.
        let c = v.pz.pixel_to_world(PointD::new(400.0, 300.0));
        assert_eq!(pixel_do_mundo(c, 1953, 2000), Some((976, 1000)));
        // O canto superior esquerdo da imagem fica na margem superior do ecrã.
        let canto = v.pz.world_to_pixel(PointD::new(0.0, 0.0));
        assert!(canto.y.abs() < 1e-3);
    }

    #[test]
    fn tamanho_real_e_um_para_um() {
        let mut v = Visualizador::novo();
        v.pz.arrange(800.0, 600.0, 0.0, 1.0);
        v.tamanho_real();
        assert!((v.escala() - 1.0).abs() < 1e-5);
    }
}
