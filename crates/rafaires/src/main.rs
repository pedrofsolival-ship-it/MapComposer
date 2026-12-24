//! Rafaires: o programa com janela.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod abrir;
mod alinhar;
mod conversao;
mod desenhar;
mod janela;
mod nomes;
mod tema;
mod vista;

use eframe::egui;
use janela::{titulo, Janela, Tipo};

struct Programa {
    janela: Janela,
    titulo: String,
}

impl eframe::App for Programa {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.janela.mostrar(ui);
        let novo = titulo(&self.janela);
        if novo != self.titulo {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(novo.clone()));
            self.titulo = novo;
        }
        if let Some(tipo) = self.janela.escolher.take() {
            if tipo == Tipo::Gravar {
                let dialogo = rfd::FileDialog::new().set_title("Gravar o mapa").set_file_name(self.janela.nome_a_gravar())
                    .add_filter("OCAD 12 (.ocd)", &["ocd"]).add_filter("OpenOrienteering Mapper (.omap)", &["omap"]);
                if let Some(caminho) = dialogo.set_parent(frame).save_file() {
                    self.janela.gravar(&caminho);
                }
                return;
            }
            let dialogo = match tipo {
                Tipo::Imagem => rfd::FileDialog::new().set_title("Abrir imagem").add_filter("Imagens (PNG, JPEG)", &["png", "jpg", "jpeg"]),
                _ => rfd::FileDialog::new().set_title("Abrir mapa").add_filter("Mapas do Mapper (.omap)", &["omap", "xmap"]),
            };
            if let Some(caminho) = dialogo.set_parent(frame).pick_file() {
                self.janela.abrir(ui.ctx(), caminho);
            }
        }
    }
}

fn main() -> std::process::ExitCode {
    let mut argumentos = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned());
    if argumentos.next().as_deref() == Some("--converter") {
        return conversao::processo(argumentos.collect());
    }
    if janela_do_programa().is_err() {
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

fn janela_do_programa() -> eframe::Result {
    let (opcoes, ficheiros): (Vec<_>, Vec<_>) = std::env::args_os().skip(1).partition(|a| a.to_string_lossy().starts_with("--"));
    // Em Windows, o Direct3D funciona mesmo sem controlador da placa gráfica; --opengl serve de alternativa.
    let opengl = !cfg!(windows) || opcoes.iter().any(|o| o == "--opengl");
    let icone = image::load_from_memory_with_format(include_bytes!("../icone-64.png"), image::ImageFormat::Png).map(|i| i.into_rgba8()).ok();
    let mut ecra = egui::ViewportBuilder::default().with_title("Rafaires").with_app_id("rafaires")
        .with_inner_size([1280.0, 800.0]).with_min_inner_size([560.0, 360.0]);
    if let Some(i) = icone {
        ecra = ecra.with_icon(egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() });
    }
    let opcoes = eframe::NativeOptions {
        viewport: ecra,
        renderer: if opengl { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        ..Default::default()
    };
    eframe::run_native("Rafaires", opcoes, Box::new(move |cc| {
        let mut janela = Janela::nova(&cc.egui_ctx);
        ficheiros.into_iter().for_each(|f| janela.abrir(&cc.egui_ctx, f.into()));
        Ok(Box::new(Programa { janela, titulo: String::new() }))
    }))
}
