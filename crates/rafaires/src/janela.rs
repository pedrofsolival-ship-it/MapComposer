//! A janela do programa: menus, barras, painéis e área do mapa.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use eframe::egui::{self, Align, Color32, Key, KeyboardShortcut, Layout, Modifiers, Panel, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Vec2};
use mapcomposer_comum::geometria::{Caixa, Ponto};

use crate::abrir::{self, ImagemAberta, MapaAberto};
use crate::alinhar::{encaixar, Encaixe};
use crate::desenhar::{Desenhista, Pedido};
use crate::tema::{self, forte, Icone};
use crate::vista::Vista;

/// Quando nem a imagem nem o mapa dizem a resolução.
const PPP_POR_OMISSAO: f64 = 300.0;
/// Parte do painel que se desenha a mais de cada lado, para se poder arrastar sem esperar.
const FOLGA: f64 = 0.12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Modo {
    LadoALado,
    Sobrepor,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tipo {
    Imagem,
    Mapa,
}

/// O que os fios à parte entregam.
enum Chegada {
    Imagem(Result<ImagemAberta, String>),
    Mapa(Result<MapaAberto, String>),
    Encaixe(Option<Encaixe>, u64),
}

/// O último desenho recebido, com as texturas de cada camada.
struct Desenho {
    pedido: Pedido,
    texturas: [Option<TextureHandle>; 2],
}

pub struct Janela {
    pub imagem: Option<Arc<ImagemAberta>>,
    pub mapa: Option<Arc<MapaAberto>>,
    pub encaixe: Encaixe,
    pub vista: Vista,
    pub modo: Modo,
    /// Parte do painel, a contar da esquerda, onde a imagem fica por cima do mapa.
    pub corte: f32,
    pub camadas: [bool; 2],
    pub ocultos: Arc<Vec<bool>>,
    pub painel_lateral: bool,
    pub aviso: String,
    pub erro: Option<String>,
    /// Ficheiro que a pessoa quer escolher; trata disso quem tem acesso às janelas do sistema.
    pub escolher: Option<Tipo>,
    sobre: bool,
    enquadrar: bool,
    cursor: Option<Ponto>,
    painel: Ponto,
    trabalhos: usize,
    /// Muda sempre que o encaixe em cálculo deixa de interessar.
    vez: u64,
    enviar: Sender<Chegada>,
    chegadas: Receiver<Chegada>,
    desenhista: Desenhista,
    pedido: Option<Pedido>,
    desenho: Option<Desenho>,
}

fn atalho(tecla: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND, tecla)
}

/// Número com vírgula decimal, como se escreve em português.
fn decimal(valor: f64, casas: usize) -> String {
    format!("{valor:.casas$}").replace('.', ",")
}

impl Janela {
    pub fn nova(ctx: &egui::Context) -> Self {
        tema::aplicar(ctx);
        egui_extras::install_image_loaders(ctx);
        let (enviar, chegadas) = channel();
        let avisar = ctx.clone();
        Janela {
            imagem: None,
            mapa: None,
            encaixe: Encaixe::novo(PPP_POR_OMISSAO),
            vista: Vista { centro: [0.0; 2], ampliacao: 1.0 },
            modo: Modo::LadoALado,
            corte: 0.5,
            camadas: [true; 2],
            ocultos: Default::default(),
            painel_lateral: true,
            aviso: "Pronto".into(),
            erro: None,
            escolher: None,
            sobre: false,
            enquadrar: false,
            cursor: None,
            painel: [1.0; 2],
            trabalhos: 0,
            vez: 0,
            enviar,
            chegadas,
            desenhista: Desenhista::novo(move || avisar.request_repaint()),
            pedido: None,
            desenho: None,
        }
    }

    /// Faz um trabalho demorado noutro fio, para a janela não parar.
    fn trabalhar(&mut self, ctx: &egui::Context, trabalho: impl FnOnce() -> Chegada + Send + 'static) {
        let (enviar, ctx) = (self.enviar.clone(), ctx.clone());
        self.trabalhos += 1;
        std::thread::spawn(move || {
            let _ = enviar.send(trabalho());
            ctx.request_repaint();
        });
    }

    pub fn abrir(&mut self, ctx: &egui::Context, caminho: PathBuf) {
        self.aviso = format!("A abrir {}", caminho.file_name().unwrap_or_default().to_string_lossy());
        if abrir::e_mapa(&caminho) {
            self.trabalhar(ctx, move || Chegada::Mapa(sem_panico(|| abrir::mapa(&caminho))));
        } else {
            self.trabalhar(ctx, move || Chegada::Imagem(sem_panico(|| abrir::imagem(&caminho))));
        }
    }

    /// Procura o encaixe do mapa na imagem.
    pub fn acertar(&mut self, ctx: &egui::Context) {
        if let (Some(i), Some(m)) = (self.imagem.clone(), self.mapa.clone()) {
            self.vez += 1;
            let vez = self.vez;
            self.aviso = "A acertar o mapa com a imagem".into();
            self.trabalhar(ctx, move || Chegada::Encaixe(encaixar(&i, &m), vez));
        }
    }

    pub fn ocupada(&self) -> bool {
        self.trabalhos > 0
    }

    fn receber(&mut self, ctx: &egui::Context) {
        while let Ok(chegada) = self.chegadas.try_recv() {
            self.trabalhos -= 1;
            match chegada {
                Chegada::Imagem(Ok(i)) => {
                    let n = &i.niveis[0];
                    self.aviso = format!("{} aberta: {} x {} px", i.nome, n.largura, n.altura);
                    self.encaixe = Encaixe::novo(i.ppp.unwrap_or(if self.mapa.is_some() { self.encaixe.ppp } else { PPP_POR_OMISSAO }));
                    self.imagem = Some(Arc::new(i));
                    self.enquadrar = true;
                    self.acertar(ctx);
                }
                Chegada::Mapa(Ok(m)) => {
                    self.aviso = match m.textos {
                        0 => format!("{} aberto: {} objetos", m.nome, m.objetos.len()),
                        n => format!("{} aberto: {} objetos. Os textos ({n}) não se mostram.", m.nome, m.objetos.len()),
                    };
                    self.ocultos = Arc::new(vec![false; m.simbolos.len()]);
                    self.encaixe = Encaixe::novo(self.imagem.as_ref().and_then(|i| i.ppp).unwrap_or(PPP_POR_OMISSAO));
                    self.mapa = Some(Arc::new(m));
                    // A imagem pode ter chegado neste mesmo instante, ainda por enquadrar.
                    self.enquadrar |= self.imagem.is_none();
                    self.acertar(ctx);
                }
                Chegada::Imagem(Err(e)) | Chegada::Mapa(Err(e)) => {
                    self.aviso = "O ficheiro não foi aberto.".into();
                    self.erro = Some(e);
                }
                Chegada::Encaixe(_, vez) if vez != self.vez => {}
                Chegada::Encaixe(Some(e), _) => {
                    self.encaixe = e;
                    self.aviso = "O mapa foi acertado com a imagem.".into();
                }
                Chegada::Encaixe(None, _) => {
                    self.aviso = "Não foi possível acertar o mapa com a imagem. Indique a resolução no painel Encaixe.".into();
                }
            }
        }
        while let Ok(r) = self.desenhista.respostas.try_recv() {
            let mut antigas = self.desenho.take().map(|d| d.texturas).unwrap_or_default();
            // Ampliada, cada píxel do desenho vale um do ecrã; só enquanto se amplia é que se estica.
            let texturas = [(r.imagem, "imagem"), (r.mapa, "mapa")].map(|(c, nome)| {
                let antiga = antigas[usize::from(nome == "mapa")].take();
                c.map(|c| match antiga {
                    Some(mut t) => {
                        t.set(c, TextureOptions::LINEAR);
                        t
                    }
                    None => ctx.load_texture(nome, c, TextureOptions::LINEAR),
                })
            });
            self.desenho = Some(Desenho { pedido: r.pedido, texturas });
        }
    }

    /// Onde há papel: a imagem inteira ou, sem ela, o que o mapa ocupa.
    fn papel(&self) -> Caixa {
        if let Some(i) = &self.imagem {
            return Caixa([0.0, 0.0, i.niveis[0].largura as f64, i.niveis[0].altura as f64]);
        }
        self.mapa.as_ref().map_or(Caixa([0.0, 0.0, 1.0, 1.0]), |m| {
            let k = self.encaixe.escala();
            Caixa(m.caixa.0.map(|v| v * k)).alargar(0.02 * k * (m.caixa.0[2] - m.caixa.0[0]))
        })
    }

    fn teclas(&mut self, ctx: &egui::Context) {
        if self.erro.is_some() || self.sobre {
            return;
        }
        let [imagem, mapa] = ctx.input_mut(|i| [Key::O, Key::M].map(|t| i.consume_shortcut(&atalho(t))));
        if imagem || mapa {
            self.escolher = Some(if imagem { Tipo::Imagem } else { Tipo::Mapa });
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let meio = self.painel.map(|v| v / 2.0);
        ctx.input(|i| {
            if i.modifiers.command || i.modifiers.alt {
                return;
            }
            let k = |t: Key| i.key_pressed(t);
            if k(Key::Num1) {
                self.modo = Modo::LadoALado;
            } else if k(Key::Num2) {
                self.modo = Modo::Sobrepor;
            } else if k(Key::Plus) || k(Key::Equals) {
                self.vista.ampliar(1.4, meio, self.painel);
            } else if k(Key::Minus) {
                self.vista.ampliar(1.0 / 1.4, meio, self.painel);
            } else if k(Key::F) {
                self.enquadrar = true;
            }
        });
    }

    pub fn mostrar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.receber(&ctx);
        self.teclas(&ctx);
        let largados: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        largados.into_iter().for_each(|c| self.abrir(&ctx, c));

        let faixa = |cor: Color32, x: i8, y: i8| egui::Frame::new().fill(cor).inner_margin(egui::Margin::symmetric(x, y));
        Panel::top("menus").frame(faixa(tema::PAINEL, 6, 3)).show(ui, |ui| self.menus(ui));
        Panel::top("barra").frame(faixa(tema::BARRA, 8, 4)).show(ui, |ui| self.barra(ui));
        Panel::bottom("estado").frame(faixa(tema::BARRA, 10, 3)).show(ui, |ui| self.estado(ui));
        // Numa janela estreita, o mapa precisa do espaço todo.
        if self.painel_lateral && ui.available_width() > 700.0 {
            Panel::left("lateral").default_size(300.0).size_range(210.0..=460.0).resizable(true)
                .frame(egui::Frame::new().fill(tema::PAINEL)).show(ui, |ui| self.lateral(ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(tema::RISCO)).show(ui, |ui| {
            if self.imagem.is_none() && self.mapa.is_none() {
                self.vazio(ui);
            } else {
                self.paineis(ui);
            }
        });
        self.mensagens(&ctx);
    }

    fn menus(&mut self, ui: &mut egui::Ui) {
        let item = |ui: &mut egui::Ui, ativo: bool, nome: &str, tecla: &str| {
            let carregou = ui.add_enabled(ativo, egui::Button::new(nome).shortcut_text(tecla)).clicked();
            if carregou {
                ui.close();
            }
            carregou
        };
        let aberto = self.imagem.is_some() || self.mapa.is_some();
        let ambos = self.imagem.is_some() && self.mapa.is_some();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Ficheiro", |ui| {
                ui.set_min_width(220.0);
                if item(ui, true, "Abrir imagem...", "Ctrl+O") {
                    self.escolher = Some(Tipo::Imagem);
                }
                if item(ui, true, "Abrir mapa...", "Ctrl+M") {
                    self.escolher = Some(Tipo::Mapa);
                }
                ui.separator();
                if item(ui, self.imagem.is_some(), "Fechar imagem", "") {
                    self.imagem = None;
                    self.vez += 1;
                    self.enquadrar = true;
                }
                if item(ui, self.mapa.is_some(), "Fechar mapa", "") {
                    self.mapa = None;
                    self.vez += 1;
                }
                ui.separator();
                if item(ui, true, "Sair", "Alt+F4") {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Ver", |ui| {
                ui.set_min_width(220.0);
                for (modo, nome, tecla) in [(Modo::LadoALado, "Lado a lado", "1"), (Modo::Sobrepor, "Sobrepor", "2")] {
                    if ui.add(egui::Button::new(nome).shortcut_text(tecla).selected(self.modo == modo)).clicked() {
                        self.modo = modo;
                        ui.close();
                    }
                }
                ui.separator();
                let meio = self.painel.map(|v| v / 2.0);
                if item(ui, aberto, "Aumentar", "+") {
                    self.vista.ampliar(1.4, meio, self.painel);
                }
                if item(ui, aberto, "Diminuir", "-") {
                    self.vista.ampliar(1.0 / 1.4, meio, self.painel);
                }
                if item(ui, aberto, "Tamanho real", "") {
                    self.vista.ampliar(1.0 / self.vista.ampliacao, meio, self.painel);
                }
                if item(ui, aberto, "Mapa inteiro", "F") {
                    self.enquadrar = true;
                }
                ui.separator();
                ui.checkbox(&mut self.painel_lateral, "Painel lateral");
            });
            ui.menu_button("Mapa", |ui| {
                ui.set_min_width(220.0);
                if item(ui, ambos, "Acertar com a imagem", "") {
                    self.acertar(ui.ctx());
                }
                if item(ui, self.mapa.is_some(), "Mostrar todos os símbolos", "") {
                    Arc::make_mut(&mut self.ocultos).fill(false);
                }
            });
            ui.menu_button("Ajuda", |ui| {
                if item(ui, true, "Sobre o Rafaires", "") {
                    self.sobre = true;
                }
            });
        });
    }

    fn barra(&mut self, ui: &mut egui::Ui) {
        let botao = |ui: &mut egui::Ui, icone: Icone, texto: &str, nome: &str, ligado: bool, ativo: bool| {
            let mut b = if texto.is_empty() { egui::Button::image(icone.desenho()) } else { egui::Button::image_and_text(icone.desenho(), texto) };
            b = b.selected(ligado).min_size(egui::vec2(32.0, 30.0)).frame_when_inactive(ligado);
            let r = ui.add_enabled(ativo, b).on_hover_text(nome);
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ativo, ligado, if texto.is_empty() { nome } else { texto }));
            r.clicked()
        };
        let aberto = self.imagem.is_some() || self.mapa.is_some();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if botao(ui, Icone::Imagem, "Abrir imagem", "Abrir a imagem do mapa (Ctrl+O)", false, true) {
                self.escolher = Some(Tipo::Imagem);
            }
            if botao(ui, Icone::Mapa, "Abrir mapa", "Abrir o mapa convertido (Ctrl+M)", false, true) {
                self.escolher = Some(Tipo::Mapa);
            }
            ui.separator();
            if botao(ui, Icone::LadoALado, "Lado a lado", "Imagem à esquerda e mapa à direita (1)", self.modo == Modo::LadoALado, true) {
                self.modo = Modo::LadoALado;
            }
            if botao(ui, Icone::Sobrepor, "Sobrepor", "Imagem por cima do mapa (2)", self.modo == Modo::Sobrepor, true) {
                self.modo = Modo::Sobrepor;
            }
            ui.separator();
            let meio = self.painel.map(|v| v / 2.0);
            if botao(ui, Icone::Aumentar, "", "Aumentar (+)", false, aberto) {
                self.vista.ampliar(1.4, meio, self.painel);
            }
            if botao(ui, Icone::Diminuir, "", "Diminuir (-)", false, aberto) {
                self.vista.ampliar(1.0 / 1.4, meio, self.painel);
            }
            if botao(ui, Icone::Inteiro, "", "Mapa inteiro (F)", false, aberto) {
                self.enquadrar = true;
            }
        });
    }

    fn estado(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if self.ocupada() {
                ui.add(egui::Spinner::new().size(14.0));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                if self.imagem.is_some() || self.mapa.is_some() {
                    ui.label(format!("{} %", decimal(self.vista.ampliacao * 100.0, 0)));
                    ui.label(format!("{} ppp", decimal(self.encaixe.ppp, if self.encaixe.ppp.fract() == 0.0 { 0 } else { 1 })));
                    if let Some(m) = &self.mapa {
                        ui.label(format!("{}, 1:{}", m.norma, m.escala));
                    }
                    let c = self.cursor.map_or(String::new(), |c| format!("x {} y {} px", c[0].floor(), c[1].floor()));
                    ui.label(c);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(&self.aviso).truncate()));
            });
        });
    }

    fn titulo(ui: &mut egui::Ui, texto: &str, a_direita: &str) {
        egui::Frame::new().fill(tema::TITULO).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(forte(texto)).truncate());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(a_direita));
            });
        });
    }

    fn lateral(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let dentro = egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 7));
        Self::titulo(ui, "Camadas", "");
        dentro.show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.checkbox(&mut self.camadas[0], "Imagem recebida");
            ui.checkbox(&mut self.camadas[1], "Mapa convertido");
        });
        Self::titulo(ui, "Encaixe", "");
        dentro.show(ui, |ui| self.encaixe(ui));
        let Some(mapa) = self.mapa.clone() else {
            Self::titulo(ui, "Símbolos no mapa", "");
            dentro.show(ui, |ui| ui.label(egui::RichText::new("Abra um mapa para ver os símbolos.").color(tema::FRACO)));
            return;
        };
        Self::titulo(ui, "Símbolos no mapa", &format!("{} objetos", mapa.objetos.len()));
        dentro.show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Mostrar todos").clicked() {
                    Arc::make_mut(&mut self.ocultos).fill(false);
                }
                if ui.button("Esconder todos").clicked() {
                    Arc::make_mut(&mut self.ocultos).fill(true);
                }
            });
        });
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 24.0, mapa.simbolos.len(), |ui, linhas| {
            for i in linhas {
                self.simbolo(ui, &mapa, i);
            }
        });
    }

    fn simbolo(&mut self, ui: &mut egui::Ui, mapa: &MapaAberto, i: usize) {
        let s = &mapa.simbolos[i];
        let (linha, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), Sense::hover());
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(linha.shrink2(egui::vec2(10.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
        let mut visivel = !self.ocultos[i];
        let caixa = ui.checkbox(&mut visivel, "").on_hover_text("Mostrar ou esconder este símbolo");
        caixa.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, visivel, format!("{} {}", s.codigo, s.nome)));
        if caixa.changed() {
            Arc::make_mut(&mut self.ocultos)[i] = !visivel;
        }
        let (cor, _) = ui.allocate_exact_size(egui::vec2(18.0, 12.0), Sense::hover());
        ui.painter().rect(cor, 0.0, Color32::from_rgb(s.cor[0], s.cor[1], s.cor[2]), Stroke::new(1.0, Color32::from_gray(0x6e)), egui::StrokeKind::Inside);
        let codigo = ui.allocate_exact_size(egui::vec2(48.0, 24.0), Sense::hover()).0;
        ui.painter().text(codigo.left_center(), egui::Align2::LEFT_CENTER, &s.codigo, egui::TextStyle::Body.resolve(ui.style()), tema::TEXTO);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(egui::RichText::new(s.objetos.to_string()).color(tema::FRACO));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(&s.nome).truncate()).on_hover_text(&s.nome);
            });
        });
    }

    fn encaixe(&mut self, ui: &mut egui::Ui) {
        let antes = self.encaixe;
        ui.add_enabled_ui(self.mapa.is_some(), |ui| {
            egui::Grid::new("encaixe").num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
                let campo = |ui: &mut egui::Ui, nome: &str, valor: &mut f64, limites: std::ops::RangeInclusive<f64>, unidade: &str| {
                    let r = ui.label(nome);
                    ui.add(egui::DragValue::new(valor).range(limites).speed(0.1).suffix(unidade).max_decimals(1)
                        .custom_formatter(|v, _| decimal(v, 1)).custom_parser(|t| t.trim().replace(',', ".").parse().ok())).labelled_by(r.id);
                    ui.end_row();
                };
                campo(ui, "Resolução", &mut self.encaixe.ppp, 50.0..=2400.0, " ppp");
                campo(ui, "Desvio na horizontal", &mut self.encaixe.desvio[0], -20000.0..=20000.0, " px");
                campo(ui, "Desvio na vertical", &mut self.encaixe.desvio[1], -20000.0..=20000.0, " px");
            });
        });
        if self.encaixe != antes {
            self.vez += 1; // o que a pessoa escreve vale mais do que um cálculo em curso
        }
        ui.add_space(5.0);
        let ambos = self.imagem.is_some() && self.mapa.is_some();
        if ui.add_enabled(ambos, egui::Button::new("Acertar com a imagem")).on_hover_text("Procura a resolução e o desvio, pelas linhas pretas").clicked() {
            self.acertar(ui.ctx());
        }
    }

    fn vazio(&mut self, ui: &mut egui::Ui) {
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, tema::MESA);
        ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_center_size(area.center(), egui::vec2(380.0, 130.0).min(area.size()))), |ui| {
            ui.vertical_centered(|ui| {
                ui.label(forte("Abra a imagem de um mapa e o mapa convertido (.omap)").size(15.0));
                ui.label(egui::RichText::new("Também pode arrastar os ficheiros para esta janela.").color(tema::FRACO));
            });
        });
    }

    fn paineis(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if self.modo == Modo::Sobrepor {
            Panel::bottom("corte").frame(egui::Frame::new().fill(tema::PAINEL).inner_margin(egui::Margin::symmetric(10, 4))).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let r = ui.label("Imagem");
                    ui.spacing_mut().slider_width = (ui.available_width() - 60.0).max(60.0);
                    ui.add(egui::Slider::new(&mut self.corte, 0.0..=1.0).show_value(false)).labelled_by(r.id);
                    ui.label("Mapa");
                });
            });
        }
        let nome = |n: Option<&String>, falta: &str| n.cloned().unwrap_or_else(|| falta.into());
        let (a, b) = (nome(self.imagem.as_ref().map(|i| &i.nome), "Sem imagem"), nome(self.mapa.as_ref().map(|m| &m.nome), "Sem mapa"));
        let area = ui.available_rect_before_wrap();
        let paineis = match self.modo {
            Modo::LadoALado => {
                let l = ((area.width() - 4.0) / 2.0).floor();
                vec![(Rect::from_min_size(area.min, egui::vec2(l, area.height())), a, 0..1),
                    (Rect::from_min_max(Pos2::new(area.min.x + l + 4.0, area.min.y), area.max), b, 1..2)]
            }
            Modo::Sobrepor => vec![(area, format!("{a} sobre {b}"), 0..2)],
        };
        let mut sobre_o_mapa = None;
        for (i, (r, titulo, camadas)) in paineis.into_iter().enumerate() {
            let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(i).max_rect(r));
            Self::titulo(&mut ui, &titulo, "");
            if let Some(c) = self.tela(&mut ui, camadas, i == 0) {
                sobre_o_mapa = Some(c);
            }
        }
        self.cursor = sobre_o_mapa;
    }

    /// Mostra as camadas num painel. Devolve o ponto do mapa sob o cursor.
    fn tela(&mut self, ui: &mut egui::Ui, camadas: std::ops::Range<usize>, primeira: bool) -> Option<Ponto> {
        let area = ui.available_rect_before_wrap();
        let r = ui.interact(area, ui.scope_id().with("tela"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Grab);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, if camadas.contains(&0) { "Imagem" } else { "Mapa" }));
        if area.width() < 2.0 || area.height() < 2.0 {
            return None;
        }
        let ppp = ui.ctx().pixels_per_point() as f64;
        let painel = [area.width() as f64 * ppp, area.height() as f64 * ppp];
        if primeira {
            self.painel = painel;
            if std::mem::take(&mut self.enquadrar) {
                self.vista = Vista::enquadrar(self.papel(), painel);
            }
        }
        if r.dragged() {
            let d = r.drag_delta();
            self.vista.deslocar([d.x as f64 * ppp, d.y as f64 * ppp]);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        let no_painel = |p: Pos2| [(p.x - area.min.x) as f64 * ppp, (p.y - area.min.y) as f64 * ppp];
        let cursor = r.hover_pos().map(no_painel);
        if let Some(c) = cursor {
            let (roda, dedos) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            let k = (roda as f64 * 0.0035).exp() * dedos as f64;
            if k != 1.0 {
                self.vista.ampliar(k, c, painel);
            }
            if r.double_clicked() {
                self.vista.ampliar(2.0, c, painel);
            }
        }
        if primeira {
            self.pedir(painel);
        }
        let pintor = ui.painter().with_clip_rect(area);
        pintor.rect_filled(area, 0.0, tema::MESA);
        let ponto = |p: Ponto| {
            let e = self.vista.para_ecra(p, painel);
            area.min + egui::vec2((e[0] / ppp) as f32, (e[1] / ppp) as f32)
        };
        let papel = self.papel().0;
        let folha = Rect::from_min_max(ponto([papel[0], papel[1]]), ponto([papel[2], papel[3]]));
        let divisao = area.min.x + area.width() * self.corte;
        let sobrepostas = camadas.len() > 1;
        if camadas.clone().any(|c| self.camadas[c] && [self.imagem.is_some(), self.mapa.is_some()][c]) {
            pintor.rect_filled(folha, 0.0, Color32::WHITE);
        }
        if let Some(d) = &self.desenho {
            let p = &d.pedido;
            let fim = [0, 1].map(|e| p.origem[e] + [p.largura, p.altura][e] as f64 / p.ampliacao);
            let onde = Rect::from_min_max(ponto(p.origem), ponto(fim));
            for c in camadas.rev().filter(|&c| self.camadas[c] && [self.imagem.is_some(), self.mapa.is_some()][c]) {
                let Some(t) = &d.texturas[c] else { continue };
                let mut limite = area;
                if sobrepostas && c == 0 && self.camadas[1] && self.mapa.is_some() {
                    limite.max.x = divisao;
                }
                pintor.with_clip_rect(limite).image(t.id(), onde, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
        }
        if sobrepostas && self.camadas == [true; 2] && self.imagem.is_some() && self.mapa.is_some() {
            pintor.vline(divisao, area.y_range(), Stroke::new(1.0, tema::DESTAQUE));
        }
        cursor.map(|c| self.vista.para_mapa(c, painel))
    }

    /// Pede um desenho novo, se o que há não chegar para o que se vê.
    fn pedir(&mut self, painel: Ponto) {
        let a = self.vista.ampliacao;
        // A origem fica num píxel inteiro do ecrã, para o desenho não tremer.
        let canto = [0, 1].map(|e| ((self.vista.centro[e] * a - painel[e] / 2.0).floor()) / a);
        let novo = |margem: Ponto| Pedido {
            imagem: self.imagem.clone(),
            mapa: self.mapa.clone(),
            encaixe: self.encaixe,
            ocultos: self.ocultos.clone(),
            origem: [0, 1].map(|e| canto[e] - margem[e] / a),
            ampliacao: a,
            largura: (painel[0] + 2.0 * margem[0]).ceil() as usize + 1,
            altura: (painel[1] + 2.0 * margem[1]).ceil() as usize + 1,
            papel: self.papel(),
        };
        if self.pedido.as_ref().is_none_or(|p| !p.serve(&novo([0.0; 2]))) {
            let p = novo(painel.map(|v| (v * FOLGA).round()));
            self.pedido = Some(p.clone());
            self.desenhista.pedir(p);
        }
    }

    fn mensagens(&mut self, ctx: &egui::Context) {
        let mut fechar = false;
        let mut dialogo = |titulo: &str, texto: &str| {
            let r = egui::Modal::new(egui::Id::unique("mensagem")).show(ctx, |ui| {
                ui.set_width(420.0f32.min(ui.ctx().content_rect().width() - 40.0));
                ui.label(forte(titulo));
                ui.add_space(6.0);
                ui.label(texto);
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.button("Fechar").clicked()).inner
            });
            fechar = r.inner || r.should_close() || ctx.input(|i| i.key_pressed(Key::Enter));
        };
        if let Some(e) = &self.erro {
            dialogo("Não foi possível abrir o ficheiro", e);
        } else if self.sobre {
            dialogo("Rafaires", &format!("Versão {}.\nMostra a imagem de um mapa de orientação ao lado do mapa convertido. \
                Funciona neste computador, sem Internet.", env!("CARGO_PKG_VERSION")));
        }
        if fechar {
            self.erro = None;
            self.sobre = false;
        }
    }
}

/// Um ficheiro estranho não pode fechar o programa.
fn sem_panico<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err("O ficheiro tem um conteúdo inesperado e não pôde ser lido.".into()))
}

/// Nome da janela do programa.
pub fn titulo(j: &Janela) -> String {
    let nome = j.mapa.as_ref().map(|m| &m.nome).or(j.imagem.as_ref().map(|i| &i.nome));
    nome.map_or("Rafaires".into(), |n| format!("{} - Rafaires", Path::new(n).file_stem().unwrap_or_default().to_string_lossy()))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::abrir::testes::MAPA;
    use egui_kittest::kittest::{NodeT, Queryable};
    use egui_kittest::Harness;

    fn harness() -> Harness<'static, Option<Janela>> {
        Harness::builder().with_size(egui::vec2(1200.0, 700.0)).build_ui_state(|ui, j: &mut Option<Janela>| {
            j.get_or_insert_with(|| Janela::nova(ui.ctx())).mostrar(ui);
        }, None)
    }

    fn esperar(h: &mut Harness<'static, Option<Janela>>) {
        for _ in 0..500 {
            h.step();
            if !h.state().as_ref().unwrap().ocupada() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!h.state().as_ref().unwrap().ocupada());
        h.run_steps(3);
    }

    fn abrir_dados(h: &mut Harness<'static, Option<Janela>>, nome: &str, dados: &[u8]) {
        let c = std::env::temp_dir().join(format!("rafaires-j{}-{:?}-{nome}", std::process::id(), std::thread::current().id()));
        std::fs::write(&c, dados).unwrap();
        let ctx = h.ctx.clone();
        h.state_mut().as_mut().unwrap().abrir(&ctx, c.clone());
        esperar(h);
        std::fs::remove_file(c).unwrap();
    }

    #[test]
    fn sem_ficheiros_diz_como_comecar() {
        let mut h = harness();
        h.run_steps(3);
        h.get_by_label("Também pode arrastar os ficheiros para esta janela.");
        assert!(h.get_by_label("Aumentar (+)").accesskit_node().is_disabled());
        h.get_by_label("Abrir imagem").click();
        h.run_steps(2);
        assert_eq!(h.state().as_ref().unwrap().escolher, Some(Tipo::Imagem));
    }

    #[test]
    fn um_mapa_aberto_mostra_e_esconde_simbolos() {
        let mut h = harness();
        h.run_steps(2);
        abrir_dados(&mut h, "a.omap", MAPA.as_bytes());
        h.get_by_label("417 Árvore grande").click();
        h.run_steps(2);
        assert_eq!(**h.state().as_ref().unwrap().ocultos, vec![false, true, false]);
        h.get_by_label("Mostrar todos").click();
        h.run_steps(2);
        assert_eq!(**h.state().as_ref().unwrap().ocultos, vec![false; 3]);
        h.get_by_label("Sobrepor").click();
        h.run_steps(2);
        assert_eq!(h.state().as_ref().unwrap().modo, Modo::Sobrepor);
        h.key_press(Key::Num1);
        h.run_steps(2);
        assert_eq!(h.state().as_ref().unwrap().modo, Modo::LadoALado);
        let antes = h.state().as_ref().unwrap().vista.ampliacao;
        h.get_by_label("Aumentar (+)").click();
        h.run_steps(2);
        assert!(h.state().as_ref().unwrap().vista.ampliacao > antes * 1.3);
    }

    #[test]
    fn a_imagem_e_o_mapa_que_chegam_juntos_ficam_enquadrados() {
        let mut h = harness();
        h.run_steps(2);
        let (ctx, j) = (h.ctx.clone(), h.state_mut().as_mut().unwrap());
        let branca = mapcomposer_comum::mapa::Imagem { largura: 4000, altura: 3000, rgb: vec![[255; 3]; 12_000_000] };
        j.trabalhos += 2;
        j.enviar.send(Chegada::Imagem(Ok(ImagemAberta { nome: "a.png".into(), niveis: vec![branca], ppp: Some(300.0) }))).unwrap();
        j.enviar.send(Chegada::Mapa(Ok(crate::abrir::testes::mapa_de_ensaio()))).unwrap();
        j.receber(&ctx);
        esperar(&mut h);
        let vista = h.state().as_ref().unwrap().vista;
        assert!(vista.centro == [2000.0, 1500.0] && vista.ampliacao < 0.2, "{vista:?}");
    }

    #[test]
    fn um_ficheiro_errado_nao_estraga_o_que_esta_aberto() {
        let mut h = harness();
        h.run_steps(2);
        abrir_dados(&mut h, "a.omap", MAPA.as_bytes());
        abrir_dados(&mut h, "b.omap", b"<map>");
        h.get_by_label("Não foi possível abrir o ficheiro");
        assert!(h.state().as_ref().unwrap().mapa.is_some());
        h.get_by_label("Fechar").click();
        h.run_steps(3);
        assert!(h.state().as_ref().unwrap().erro.is_none());
    }

    #[test]
    fn numa_janela_pequena_nada_falha() {
        let mut h = harness();
        h.run_steps(2);
        abrir_dados(&mut h, "a.omap", MAPA.as_bytes());
        for tamanho in [[560.0, 360.0], [120.0, 90.0], [1900.0, 1000.0]] {
            h.set_size(tamanho.into());
            h.run_steps(3);
        }
    }
}
