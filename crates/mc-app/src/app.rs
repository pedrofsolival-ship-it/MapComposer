//! A janela principal: barra superior, barra lateral esquerda (mapas e processos), visualizador e barra de estado.

use crate::imagem::ImagemRaster;
use crate::visualizador::{MapaVisivel, Visualizador};
use egui::{RichText, Ui};
use mc_core::{EstadoProcesso, MapaEntrada, Projeto};
use std::path::PathBuf;

/// Extensões de imagem aceites.
pub const EXTENSOES: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

/// O estado do programa.
pub struct MapComposerApp {
    projeto: Projeto,
    /// As imagens e texturas, pela ordem de `projeto.mapas`.
    visiveis: Vec<MapaVisivel>,
    visualizador: Visualizador,
    /// A última mensagem de erro (mostrada na barra de estado até à próxima ação).
    erro: Option<String>,
    escuro: bool,
    /// Ficheiros por abrir no próximo desenho (os da linha de comandos).
    pendentes: Vec<PathBuf>,
}

impl MapComposerApp {
    /// O programa, com ficheiros a abrir no arranque.
    pub fn novo(ficheiros: Vec<PathBuf>, escuro: bool) -> MapComposerApp {
        MapComposerApp {
            projeto: Projeto::novo(),
            visiveis: Vec::new(),
            visualizador: Visualizador::novo(),
            erro: None,
            escuro,
            pendentes: ficheiros,
        }
    }

    /// Abre uma imagem, acrescenta-a ao projeto e mostra-a.
    fn abrir(&mut self, ctx: &egui::Context, caminho: PathBuf) {
        match ImagemRaster::carregar(&caminho) {
            Ok(imagem) => {
                let entrada = MapaEntrada::novo(caminho, imagem.largura, imagem.altura);
                let lado = ctx.input(|i| i.max_texture_side);
                self.visiveis.push(MapaVisivel::novo(ctx, &entrada.nome, imagem, lado));
                self.projeto.adicionar_mapa(entrada);
                self.mostrar_ativo();
                self.erro = None;
            }
            Err(e) => self.erro = Some(e),
        }
    }

    /// Mostra no visualizador o mapa ativo.
    fn mostrar_ativo(&mut self) {
        self.visualizador.definir_imagem(self.projeto.mapa().map(|m| (m.largura, m.altura)));
    }

    fn dialogo_abrir(&mut self, ctx: &egui::Context) {
        let ficheiros = rfd::FileDialog::new().add_filter("Imagens", &EXTENSOES).set_title("Abrir imagem").pick_files();
        for f in ficheiros.unwrap_or_default() {
            self.abrir(ctx, f);
        }
    }

    fn barra_superior(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.button("Abrir imagem…").clicked() {
                self.dialogo_abrir(ui.ctx());
            }
            ui.separator();
            let com_mapa = self.projeto.mapa().is_some();
            if ui.add_enabled(com_mapa, egui::Button::new("Ajustar")).on_hover_text("Ajustar à janela").clicked() {
                self.visualizador.ajustar();
            }
            if ui.add_enabled(com_mapa, egui::Button::new("100 %")).on_hover_text("Um pixel por pixel").clicked() {
                self.visualizador.tamanho_real();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let texto = if self.escuro { "Tema claro" } else { "Tema escuro" };
                if ui.button(texto).clicked() {
                    self.escuro = !self.escuro;
                    ui.ctx().set_theme(if self.escuro { egui::Theme::Dark } else { egui::Theme::Light });
                }
            });
        });
    }

    fn barra_lateral(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.heading("Mapas");
        let mut ativar = None;
        let mut remover = None;
        if self.projeto.mapas.is_empty() {
            ui.label(RichText::new("Nenhum mapa aberto.").weak());
        }
        egui::ScrollArea::vertical().id_salt("mapas").max_height(ui.available_height() * 0.45).show(ui, |ui| {
            for (i, m) in self.projeto.mapas.iter().enumerate() {
                ui.horizontal(|ui| {
                    let ativo = self.projeto.mapa_ativo == Some(i);
                    let r = ui.selectable_label(ativo, &m.nome).on_hover_text(m.caminho.display().to_string());
                    if r.clicked() {
                        ativar = Some(i);
                    }
                    ui.label(RichText::new(m.dimensoes()).weak().small());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text("Fechar este mapa").clicked() {
                            remover = Some(i);
                        }
                    });
                });
            }
        });
        if let Some(i) = ativar
            && self.projeto.ativar_mapa(i)
        {
            self.mostrar_ativo();
        }
        if let Some(i) = remover
            && self.projeto.remover_mapa(i).is_some()
        {
            self.visiveis.remove(i);
            self.mostrar_ativo();
        }

        ui.add_space(8.0);
        ui.separator();
        ui.heading("Processos");
        let mut selecionar = None;
        egui::ScrollArea::vertical().id_salt("processos").show(ui, |ui| {
            for (i, p) in self.projeto.processos.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}.", i + 1)).weak());
                    let sel = self.projeto.processo_selecionado == Some(i);
                    if ui.selectable_label(sel, &p.nome).on_hover_text(&p.descricao).clicked() {
                        selecionar = Some(i);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(p.estado.texto()).small().color(cor_estado(ui, p.estado)));
                    });
                });
            }
            if let Some(p) = self.projeto.processo_selecionado.and_then(|i| self.projeto.processos.get(i)) {
                ui.add_space(6.0);
                ui.label(RichText::new(&p.descricao).weak());
                ui.label(RichText::new("Ainda sem implementação.").weak().italics());
            }
        });
        if let Some(i) = selecionar {
            self.projeto.selecionar_processo(i);
        }
    }

    fn barra_estado(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(e) = &self.erro {
                ui.colored_label(ui.visuals().error_fg_color, e);
                return;
            }
            let Some(m) = self.projeto.mapa() else {
                ui.label(RichText::new("Sem mapa").weak());
                return;
            };
            ui.label(&m.nome);
            ui.separator();
            ui.label(m.dimensoes());
            ui.separator();
            ui.label(format!("Zoom {:.0} %", self.visualizador.escala() * 100.0));
            ui.separator();
            let visivel = self.projeto.mapa_ativo.and_then(|i| self.visiveis.get(i));
            match (self.visualizador.pixel_cursor(), visivel) {
                (Some((x, y)), Some(v)) => {
                    let texto = match v.imagem.pixel(x, y) {
                        Some([r, g, b, _]) => format!("Pixel ({x}, {y})  RGB {r} {g} {b}  #{r:02X}{g:02X}{b:02X}"),
                        None => format!("Pixel ({x}, {y})"),
                    };
                    ui.label(RichText::new(texto).monospace());
                }
                _ => {
                    ui.label(RichText::new("Pixel fora da imagem").weak());
                }
            }
        });
    }
}

/// A cor do texto de um estado.
fn cor_estado(ui: &Ui, estado: EstadoProcesso) -> egui::Color32 {
    match estado {
        EstadoProcesso::Pendente => ui.visuals().weak_text_color(),
        EstadoProcesso::EmCurso => ui.visuals().warn_fg_color,
        EstadoProcesso::Concluido => egui::Color32::from_rgb(40, 150, 70),
        EstadoProcesso::Falhou => ui.visuals().error_fg_color,
    }
}

impl eframe::App for MapComposerApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        for f in std::mem::take(&mut self.pendentes) {
            self.abrir(&ctx, f);
        }
        let largados: Vec<PathBuf> = ctx.input(|i| {
            i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect()
        });
        for f in largados {
            self.abrir(&ctx, f);
        }

        egui::Panel::top("barra-superior").show(ui, |ui| {
            ui.add_space(2.0);
            self.barra_superior(ui);
            ui.add_space(2.0);
        });
        egui::Panel::bottom("barra-estado").show(ui, |ui| self.barra_estado(ui));
        egui::Panel::left("barra-lateral").resizable(true).default_size(260.0).min_size(180.0).show(ui, |ui| {
            self.barra_lateral(ui);
        });
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let mapa = self.projeto.mapa_ativo.and_then(|i| self.visiveis.get(i));
            self.visualizador.mostrar(ui, mapa);
        });
    }
}
