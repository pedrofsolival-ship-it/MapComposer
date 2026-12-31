//! Rafaires: o programa com janela.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod abrir;
mod alinhar;
mod arranque;
mod conversao;
mod desenhar;
mod guardados;
mod janela;
mod nomes;
mod relatorio;
mod resolucao;
mod tema;
mod vista;

use eframe::egui;
use janela::{titulo, Janela, Tipo};

struct Programa {
    janela: Janela,
    titulo: String,
    /// Quantas vezes a janela já se desenhou, até duas.
    vezes: u8,
}

impl eframe::App for Programa {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // À segunda vez, o primeiro desenho já chegou ao ecrã.
        if self.vezes < 2 {
            self.vezes += 1;
            if self.vezes == 2 {
                arranque::aberta();
            }
            ui.ctx().request_repaint();
        }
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
            if tipo == Tipo::Exportar {
                let dialogo = rfd::FileDialog::new().set_title("Exportar o relatório de erros").set_file_name(self.janela.nome_do_relatorio())
                    .add_filter("Relatório de erros (.json)", &["json"]);
                if let Some(caminho) = dialogo.set_parent(frame).save_file() {
                    self.janela.exportar(&caminho);
                }
                return;
            }
            if tipo == Tipo::Pasta {
                if let Some(caminho) = rfd::FileDialog::new().set_title("Escolher a pasta com as imagens").set_parent(frame).pick_folder() {
                    self.janela.pedir_pasta(caminho);
                }
                return;
            }
            let dialogo = match tipo {
                Tipo::Imagem => rfd::FileDialog::new().set_title("Abrir imagem").add_filter("Imagens (PNG, JPEG)", &["png", "jpg", "jpeg"]),
                Tipo::Relatorio => rfd::FileDialog::new().set_title("Abrir relatório de erros").add_filter("Relatório de erros (.json)", &["json"]),
                _ => rfd::FileDialog::new().set_title("Abrir mapa").add_filter("Mapas (.omap, .ocd)", &["omap", "xmap", "ocd"]),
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
    arranque::abrir(std::env::args_os().skip(1).collect(), janela_do_programa)
}

/// Onde os relatórios por acabar e os ajustes das imagens se guardam sozinhos, na conta de quem usa o computador.
fn pasta_do_programa() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from)
        .or_else(|| Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))?;
    Some(base.join("Rafaires"))
}

fn janela_do_programa(opcoes: eframe::NativeOptions, ficheiros: Vec<std::ffi::OsString>) -> eframe::Result {
    let icone = image::load_from_memory_with_format(include_bytes!("../icone-64.png"), image::ImageFormat::Png).map(|i| i.into_rgba8()).ok();
    let mut ecra = egui::ViewportBuilder::default().with_title("Rafaires").with_app_id("rafaires")
        .with_inner_size([1280.0, 800.0]).with_min_inner_size([560.0, 360.0]);
    if let Some(i) = icone {
        ecra = ecra.with_icon(egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() });
    }
    eframe::run_native("Rafaires", eframe::NativeOptions { viewport: ecra, ..opcoes }, Box::new(move |cc| {
        let mut janela = Janela::nova(&cc.egui_ctx);
        janela.rascunhos = pasta_do_programa().map(|p| p.join("relatorios"));
        janela.ajustes = pasta_do_programa().map(|p| p.join("ajustes"));
        ficheiros.into_iter().for_each(|f| janela.abrir(&cc.egui_ctx, f.into()));
        Ok(Box::new(Programa { janela, titulo: String::new(), vezes: 0 }))
    }))
}
