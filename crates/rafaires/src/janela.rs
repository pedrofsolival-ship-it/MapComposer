//! A janela do programa: menus, barras, painéis e área do mapa.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Color32, Key, KeyboardShortcut, Layout, Modifiers, Panel, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Vec2};
use mapcomposer_comum::desenho::Janela as Retangulo;
use mapcomposer_comum::geometria::{Caixa, Ponto};
use mapcomposer_comum::leitura::RESOLUCOES;

use mapcomposer_conversor::{entre_linhas, pontos_por_polegada};

use crate::resolucao::tamanho;
use crate::abrir::{self, ImagemAberta, MapaAberto};
use crate::alinhar::{encaixar, Encaixe};
use crate::conversao::{self, Convertida, Definicoes, EmCurso, Norma, Repasse};
use crate::desenhar::{Desenhista, Pedido};
use crate::relatorio::{DaConversao, DaImagem, Relatorio, TipoDeErro};
use crate::tema::{self, forte, Icone};
use crate::vista::Vista;

mod ajustes;
mod erros;
mod revisao;

use ajustes::{Edicao, Seguinte};
use revisao::Revisao;
mod pasta;

use pasta::{campo_da_resolucao, campos_da_norma, campos_do_repasse, OpcoesDaPasta, Pasta};

/// Quando nem a imagem nem o mapa dizem a resolução.
const PPP_POR_OMISSAO: f64 = 300.0;
/// Parte do painel que se desenha a mais de cada lado, para se poder arrastar sem esperar.
const FOLGA: f64 = 0.12;
/// Menor lado de uma zona a converter, em píxeis da imagem.
const ZONA_MINIMA: f64 = 80.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Modo {
    LadoALado,
    Sobrepor,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tipo {
    Imagem,
    Mapa,
    /// Onde gravar o mapa convertido.
    Gravar,
    Relatorio,
    /// Onde gravar o relatório de erros.
    Exportar,
    /// Uma pasta de imagens a converter.
    Pasta,
}

/// O que os fios à parte entregam.
enum Chegada {
    Imagem(Result<ImagemAberta, String>),
    Mapa(Result<MapaAberto, String>),
    /// O mapa que resultou de uma conversão, com o encaixe certo.
    Convertido(Result<MapaAberto, String>, Encaixe),
    Encaixe(Option<Encaixe>, u64),
    /// A imagem aberta, com outro ajuste.
    Ajustada(Box<ImagemAberta>, Seguinte),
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
    /// Título e texto da mensagem a mostrar.
    pub erro: Option<(&'static str, String)>,
    /// Ficheiro que a pessoa quer escolher; trata disso quem tem acesso às janelas do sistema.
    pub escolher: Option<Tipo>,
    sobre: bool,
    pub definicoes: Definicoes,
    /// A janela com as opções da conversão está aberta.
    opcoes: bool,
    /// Zona escolhida para converter, em píxeis da imagem.
    pub zona: Option<Caixa>,
    a_selecionar: bool,
    /// Onde começou o retângulo que se está a desenhar.
    ancora: Option<Ponto>,
    edicao: Edicao,
    /// Pasta onde se guardam os ajustes de cada imagem; sem ela, não se guardam.
    pub ajustes: Option<PathBuf>,
    pub conversao: Option<EmCurso>,
    pub convertida: Option<Convertida>,
    gravada: bool,
    /// A pasta que se está a converter, ou a última que se converteu.
    pasta: Option<Pasta>,
    /// Mostra-se a tabela da pasta, em vez da imagem e do mapa.
    ver_pasta: bool,
    opcoes_da_pasta: Option<OpcoesDaPasta>,
    /// Como se converteu o mapa aberto, se veio da tabela da pasta.
    da_pasta: Option<Definicoes>,
    pub relatorio: Relatorio,
    a_assinalar: bool,
    /// Número do ponto do relatório que está escolhido.
    escolhido: Option<u32>,
    /// O campo da descrição deve receber o que se escrever.
    focar: bool,
    /// O que se escreveu para procurar um símbolo da norma.
    procura: String,
    /// Pasta onde o relatório se guarda sozinho; sem ela, não se guarda.
    pub rascunhos: Option<PathBuf>,
    guardado: Instant,
    revisao: Option<Revisao>,
    /// Mostrar a zona que se está a rever, assim que se souber o tamanho do painel.
    ir_a_zona: bool,
    /// O que se faz ao trabalho por gravar assim que a pessoa decidir.
    pendente: Option<Pendente>,
    /// A resolução com que esta imagem foi convertida.
    usada: Option<f64>,
    /// Se a resolução proposta vem das linhas de norte.
    calculada: bool,
    sair: bool,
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

/// Minutos e segundos, como num relógio.
fn tempo(d: Duration) -> String {
    let s = d.as_secs();
    if s < 3600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
}

/// Estimativa do que falta, pelo ritmo até agora; só depois de haver com que a fazer. Arredondada, para não parecer exata.
fn falta(passou: Duration, feito: f64) -> Option<Duration> {
    if passou.as_secs() < 5 || feito < 0.05 {
        return None;
    }
    let s = passou.as_secs_f64() * (1.0 - feito) / feito;
    let a = if s < 60.0 { 5.0 } else if s < 600.0 { 15.0 } else { 60.0 };
    Some(Duration::from_secs_f64((s / a).ceil() * a))
}

/// O que faria perder um mapa ou um relatório por gravar.
#[derive(Clone, Debug, PartialEq)]
enum Pendente {
    Sair,
    FecharMapa,
    FecharRelatorio,
    Abrir(PathBuf),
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
            definicoes: Definicoes::novas(Norma::Sprint, 4000, PPP_POR_OMISSAO),
            opcoes: false,
            zona: None,
            a_selecionar: false,
            ancora: None,
            edicao: Edicao::default(),
            ajustes: None,
            conversao: None,
            convertida: None,
            gravada: true,
            pasta: None,
            ver_pasta: false,
            opcoes_da_pasta: None,
            da_pasta: None,
            relatorio: Relatorio::default(),
            a_assinalar: false,
            escolhido: None,
            focar: false,
            procura: String::new(),
            rascunhos: None,
            guardado: Instant::now(),
            revisao: None,
            ir_a_zona: false,
            pendente: None,
            usada: None,
            calculada: false,
            sair: false,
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
        if caminho.is_dir() {
            self.pedir_pasta(caminho);
            return;
        }
        if self.conversao.is_some() {
            self.aviso = "Espere que a conversão acabe, ou cancele-a, para abrir outro ficheiro.".into();
            return;
        }
        self.guardar_rascunho();
        let pedido = Pendente::Abrir(caminho.clone());
        if self.em_risco(&pedido).contains(&true) {
            self.pendente = Some(pedido);
            return;
        }
        if abrir::e_relatorio(&caminho) {
            self.abrir_relatorio(&caminho);
            return;
        }
        self.ver_pasta = false;
        self.da_pasta = None;
        self.aviso = format!("A abrir {}", caminho.file_name().unwrap_or_default().to_string_lossy());
        if abrir::e_mapa(&caminho) {
            self.trabalhar(ctx, move || Chegada::Mapa(sem_panico(|| abrir::mapa(&caminho))));
        } else {
            let ajustes = self.ajustes.clone();
            self.trabalhar(ctx, move || Chegada::Imagem(sem_panico(|| abrir::imagem_ajustada(&caminho, ajustes.as_deref()))));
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

    /// O que se perde ao fazer isto: a conversão em curso, o mapa convertido e o relatório.
    fn em_risco(&self, p: &Pendente) -> [bool; 3] {
        // Com o rascunho em dia, o relatório volta sozinho quando se abrir a imagem.
        let guardado = self.rascunhos.is_some() && !self.relatorio.por_guardar;
        let (mapa, relatorio) = match p {
            Pendente::Sair => (true, !guardado),
            Pendente::FecharMapa => (true, false),
            Pendente::FecharRelatorio => (false, true),
            Pendente::Abrir(c) if abrir::e_relatorio(c) => (false, true),
            Pendente::Abrir(c) if abrir::e_mapa(c) => (true, false),
            // Os pontos ficam se a imagem for a mesma.
            Pendente::Abrir(c) => (true, !guardado && self.imagem.as_ref().is_none_or(|i| i.caminho != *c)),
        };
        [*p == Pendente::Sair && !self.livre(), mapa && !self.gravada, relatorio && self.relatorio.por_exportar]
    }

    fn fechar_mapa(&mut self) {
        self.mapa = None;
        self.convertida = None;
        self.da_pasta = None;
        self.gravada = true;
        self.vez += 1;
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
                    if let Some([x, y]) = i.esticada {
                        self.aviso += &format!(". O ficheiro diz {} ppp de lado e {} de alto: a imagem foi esticada para ficar com as proporções certas.", decimal(x, 1), decimal(y, 1));
                    }
                    self.encaixe = Encaixe::novo(i.ppp.unwrap_or(PPP_POR_OMISSAO));
                    // O mapa convertido era da imagem anterior.
                    if self.convertida.is_some() {
                        self.fechar_mapa();
                    }
                    self.usada = None;
                    if self.relatorio.imagem.as_ref().is_some_and(|r| !r.e_a_mesma(&DaImagem::de(&i))) {
                        self.largar_relatorio();
                    }
                    self.imagem = Some(Arc::new(i));
                    self.zona = None;
                    self.retomar_ajustes();
                    self.recuperar_rascunho();
                    self.a_selecionar = false;
                    self.enquadrar = true;
                    self.acertar(ctx);
                }
                Chegada::Ajustada(i, s) => self.receber_ajustada(ctx, *i, s),
                Chegada::Convertido(Ok(m), encaixe) => {
                    self.vez += 1;
                    self.ocultos = Arc::new(vec![false; m.simbolos.len()]);
                    self.encaixe = encaixe;
                    self.camadas = [true; 2];
                    self.mapa = Some(Arc::new(m));
                    if let Some(z) = self.zona {
                        self.vista = Vista::enquadrar(z, self.painel);
                    }
                }
                Chegada::Convertido(Err(e), _) => self.erro = Some(("O mapa convertido não foi aberto", e)),
                Chegada::Mapa(Ok(m)) => {
                    self.convertida = None;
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
                    self.erro = Some(("Não foi possível abrir o ficheiro", e));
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
        self.seguir_conversao(ctx);
        self.seguir_pasta(ctx);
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
        if let (Some(z), true) = (self.zona, self.edicao.recortar && self.imagem.is_some() && !self.a_selecionar && !self.edicao.a_puxar()) {
            return z;
        }
        if let Some(i) = &self.imagem {
            return Caixa([0.0, 0.0, i.niveis[0].largura as f64, i.niveis[0].altura as f64]);
        }
        self.mapa.as_ref().map_or(Caixa([0.0, 0.0, 1.0, 1.0]), |m| {
            let k = self.encaixe.escala();
            Caixa(m.caixa.0.map(|v| v * k)).alargar(0.02 * k * (m.caixa.0[2] - m.caixa.0[0]))
        })
    }

    fn teclas(&mut self, ctx: &egui::Context) {
        if self.erro.is_some() || self.sobre || self.opcoes || self.opcoes_da_pasta.is_some() || self.pendente.is_some() {
            return;
        }
        let [imagem, mapa, gravar] = ctx.input_mut(|i| [Key::O, Key::M, Key::S].map(|t| i.consume_shortcut(&atalho(t))));
        if imagem || mapa {
            self.escolher = Some(if imagem { Tipo::Imagem } else { Tipo::Mapa });
        } else if gravar && self.convertida.is_some() {
            self.escolher = Some(Tipo::Gravar);
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&atalho(Key::Z))) {
            self.anular(ctx);
        }
        let meio = self.painel.map(|v| v / 2.0);
        let livre = self.imagem.is_some() && self.livre();
        let assinalar = self.pode_assinalar();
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
            } else if k(Key::Z) && livre {
                self.trocar_selecao();
            } else if k(Key::A) && self.imagem.is_some() {
                self.trocar_edicao();
            } else if k(Key::C) && livre {
                self.pedir_opcoes();
            } else if k(Key::E) && assinalar {
                self.trocar_assinalar();
            } else if k(Key::R) && assinalar {
                self.trocar_revisao();
            } else if (k(Key::Space) || k(Key::PageDown)) && self.revisao.is_some() {
                self.zona_seguinte();
            } else if (k(Key::Backspace) || k(Key::PageUp)) && self.revisao.is_some() {
                self.zona_anterior();
            } else if k(Key::Escape) {
                (self.a_selecionar, self.ancora, self.a_assinalar) = (false, None, false);
                self.largar_ferramenta();
            }
        });
    }

    pub fn mostrar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.receber(&ctx);
        self.teclas(&ctx);
        self.a_assinalar &= self.pode_assinalar() && !self.a_selecionar;
        if !self.a_assinalar {
            self.revisao = None;
        }
        if self.a_assinalar || self.imagem.is_none() {
            self.edicao.aberta = false;
        }
        if !self.edicao.aberta || !self.livre() {
            self.largar_ferramenta();
        }
        self.guardar_de_vez_em_quando(&ctx);
        let largados: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        largados.into_iter().for_each(|c| self.abrir(&ctx, c));

        let faixa = |cor: Color32, x: i8, y: i8| egui::Frame::new().fill(cor).inner_margin(egui::Margin::symmetric(x, y));
        Panel::top("menus").frame(faixa(tema::PAINEL, 6, 3)).show(ui, |ui| self.menus(ui));
        Panel::top("barra").frame(faixa(tema::BARRA, 8, 4)).show(ui, |ui| self.barra(ui));
        Panel::bottom("estado").frame(faixa(tema::BARRA, 10, 3)).show(ui, |ui| self.estado(ui));
        if self.conversao.is_some() {
            Panel::bottom("conversao").frame(faixa(tema::PAINEL, 10, 6)).show(ui, |ui| self.progresso(ui));
        } else if self.imagem.is_some() && (self.zona.is_some() || self.a_selecionar) || !self.gravada {
            Panel::bottom("zona").frame(faixa(tema::ATIVO, 10, 5)).show(ui, |ui| self.faixa_da_zona(ui));
        }
        if self.pasta.is_some() {
            Panel::bottom("pasta").frame(faixa(tema::PAINEL, 10, 6)).show(ui, |ui| self.faixa_da_pasta(ui));
        }
        let tabela = self.ver_pasta && self.pasta.is_some();
        if !tabela && self.revisao.is_some() {
            Panel::bottom("revisao").frame(faixa(tema::PAINEL, 10, 6)).show(ui, |ui| self.faixa_da_revisao(ui));
        }
        if !tabela && (self.a_assinalar || !self.relatorio.pontos.is_empty()) && ui.available_width() > 500.0 {
            Panel::right("erros").default_size(290.0).size_range(230.0..=460.0).resizable(true)
                .frame(egui::Frame::new().fill(tema::PAINEL)).show(ui, |ui| self.painel_dos_erros(ui));
        }
        // Numa janela estreita ou a rever, o mapa precisa do espaço todo.
        if !tabela && self.edicao.aberta {
            Panel::left("ajustes").default_size(300.0).size_range(230.0..=460.0).resizable(true)
                .frame(egui::Frame::new().fill(tema::PAINEL)).show(ui, |ui| self.painel_dos_ajustes(ui));
        } else if !tabela && self.revisao.is_none() && self.painel_lateral && ui.available_width() > 700.0 {
            Panel::left("lateral").default_size(300.0).size_range(210.0..=460.0).resizable(true)
                .frame(egui::Frame::new().fill(tema::PAINEL)).show(ui, |ui| self.lateral(ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(tema::RISCO)).show(ui, |ui| {
            if tabela {
                self.tabela_da_pasta(ui);
            } else if self.imagem.is_none() && self.mapa.is_none() {
                self.vazio(ui);
            } else {
                self.paineis(ui);
            }
        });
        self.mensagens(&ctx);
        self.opcoes(&ctx);
        self.mostrar_opcoes_da_pasta(&ctx);
        self.despedida(&ctx);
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
        let livre = self.conversao.is_none();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Ficheiro", |ui| {
                ui.set_min_width(220.0);
                if item(ui, true, "Abrir imagem...", "Ctrl+O") {
                    self.escolher = Some(Tipo::Imagem);
                }
                if item(ui, true, "Abrir mapa...", "Ctrl+M") {
                    self.escolher = Some(Tipo::Mapa);
                }
                if item(ui, self.convertida.is_some(), "Gravar mapa convertido...", "Ctrl+S") {
                    self.escolher = Some(Tipo::Gravar);
                }
                ui.separator();
                if item(ui, self.imagem.is_some() && livre, "Fechar imagem", "") {
                    self.imagem = None;
                    self.zona = None;
                    self.edicao = Edicao::default();
                    self.vez += 1;
                    self.enquadrar = true;
                }
                if item(ui, self.mapa.is_some() && livre, "Fechar mapa", "") {
                    self.pendente = Some(Pendente::FecharMapa);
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
                let pronta = self.imagem.is_some() && self.livre();
                if item(ui, pronta, "Selecionar zona", "Z") {
                    self.a_selecionar = true;
                }
                if item(ui, pronta && self.zona.is_some(), "Alargar zona", "") {
                    self.alargar();
                }
                if item(ui, pronta && self.zona.is_some(), "Largar zona", "") {
                    self.largar_zona();
                }
                if item(ui, self.imagem.is_some(), "Ajustar imagem", "A") {
                    self.trocar_edicao();
                }
                if item(ui, pronta, "Converter...", "C") {
                    self.pedir_opcoes();
                }
                if item(ui, self.livre(), "Converter pasta...", "") {
                    self.escolher = Some(Tipo::Pasta);
                }
                ui.separator();
                if item(ui, ambos, "Acertar com a imagem", "") {
                    self.acertar(ui.ctx());
                }
                if item(ui, self.mapa.is_some(), "Mostrar todos os símbolos", "") {
                    Arc::make_mut(&mut self.ocultos).fill(false);
                }
            });
            ui.menu_button("Relatório", |ui| {
                ui.set_min_width(220.0);
                if item(ui, self.pode_assinalar(), "Rever mapa", "R") {
                    self.trocar_revisao();
                }
                if item(ui, self.pode_assinalar(), "Assinalar erro", "E") {
                    self.trocar_assinalar();
                }
                ui.separator();
                if item(ui, livre, "Abrir relatório...", "") {
                    self.escolher = Some(Tipo::Relatorio);
                }
                let ha = !self.relatorio.pontos.is_empty();
                if item(ui, ha, "Exportar relatório...", "") {
                    self.escolher = Some(Tipo::Exportar);
                }
                if item(ui, ha, "Fechar relatório", "") {
                    self.pendente = Some(Pendente::FecharRelatorio);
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
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if botao(ui, Icone::Imagem, "Abrir imagem", "Abrir a imagem do mapa (Ctrl+O)", false, true) {
                self.escolher = Some(Tipo::Imagem);
            }
            if botao(ui, Icone::Mapa, "Abrir mapa", "Abrir o mapa convertido (Ctrl+M)", false, true) {
                self.escolher = Some(Tipo::Mapa);
            }
            if botao(ui, Icone::Gravar, "Gravar", "Gravar o mapa convertido (Ctrl+S)", false, self.convertida.is_some()) {
                self.escolher = Some(Tipo::Gravar);
            }
            ui.separator();
            let pronta = self.imagem.is_some() && self.livre();
            if botao(ui, Icone::Zona, "Selecionar zona", "Desenhar um retângulo na imagem, para converter só essa parte (Z)", self.a_selecionar, pronta) {
                self.trocar_selecao();
            }
            if botao(ui, Icone::Ajustar, "Ajustar", "Endireitar, corrigir proporções, recortar, medir e alinhar, sem mudar o ficheiro (A)", self.edicao.aberta, self.imagem.is_some()) {
                self.trocar_edicao();
            }
            if botao(ui, Icone::Converter, "Converter", "Converter a zona ou a imagem inteira (C)", false, pronta) {
                self.pedir_opcoes();
            }
            if botao(ui, Icone::Pasta, "Pasta", "Converter todas as imagens de uma pasta", false, self.livre()) {
                self.escolher = Some(Tipo::Pasta);
            }
            if botao(ui, Icone::Rever, "Rever mapa", "Percorrer o mapa zona a zona e assinalar os erros (R)", self.revisao.is_some(), self.pode_assinalar()) {
                self.trocar_revisao();
            }
            if botao(ui, Icone::Erro, "Assinalar erro", "Marcar no mapa os sítios com erro, para o relatório (E)", self.a_assinalar, self.pode_assinalar()) {
                self.trocar_assinalar();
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
                campo(ui, "Resolução", &mut self.encaixe.ppp, RESOLUCOES, " ppp");
                campo(ui, "Desvio na horizontal", &mut self.encaixe.desvio[0], -100000.0..=100000.0, " px");
                campo(ui, "Desvio na vertical", &mut self.encaixe.desvio[1], -100000.0..=100000.0, " px");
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
                ui.label(forte("Abra a imagem do mapa a converter (PNG ou JPEG)").size(15.0));
                ui.label(egui::RichText::new("Também pode arrastar para esta janela o ficheiro, ou uma pasta inteira de imagens, ou abrir um mapa já convertido (.omap).").color(tema::FRACO));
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
        let ambos = self.imagem.is_some() && self.mapa.is_some();
        let (a, b) = if ambos { (format!("Correto: {a}"), format!("Convertido: {b}")) } else { (a, b) };
        // Enquanto se segura a tecla, a imagem e o mapa trocam de lado: as diferenças saltam à vista.
        let trocados = ambos && !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_down(Key::X));
        let [(a, ca), (b, cb)] = if trocados { [(b, 1..2), (a, 0..1)] } else { [(a, 0..1), (b, 1..2)] };
        let area = ui.available_rect_before_wrap();
        let paineis = match self.modo {
            Modo::LadoALado => {
                let l = ((area.width() - 4.0) / 2.0).floor();
                vec![(Rect::from_min_size(area.min, egui::vec2(l, area.height())), a, ca),
                    (Rect::from_min_max(Pos2::new(area.min.x + l + 4.0, area.min.y), area.max), b, cb)]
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
        if self.cursor != sobre_o_mapa {
            ui.ctx().request_repaint(); // a cruz do outro painel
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
            if let (true, Some(r)) = (std::mem::take(&mut self.ir_a_zona), &self.revisao) {
                self.vista = Vista::enquadrar(r.zonas[r.atual], painel);
            }
        }
        let no_painel = |p: Pos2| [(p.x - area.min.x) as f64 * ppp, (p.y - area.min.y) as f64 * ppp];
        let vista = self.vista;
        let para_ecra = move |p: Ponto| {
            let e = vista.para_ecra(p, painel);
            area.min + egui::vec2((e[0] / ppp) as f32, (e[1] / ppp) as f32)
        };
        let para_mapa = move |p: Pos2| vista.para_mapa([(p.x - area.min.x) as f64 * ppp, (p.y - area.min.y) as f64 * ppp], painel);
        if self.rato_da_edicao(ui, &r, &camadas, para_mapa, para_ecra) {
            // A ferramenta ou a pega da zona ficou com o rato.
        } else if self.a_selecionar {
            let onde = |p: Option<Pos2>| p.map(|p| vista.para_mapa(no_painel(p), painel));
            if r.drag_started() {
                self.lembrar();
                self.ancora = onde(ui.input(|i| i.pointer.press_origin()));
            }
            if let (Some(a), Some(b)) = (self.ancora, onde(r.interact_pointer_pos())) {
                self.zona = self.na_imagem(Caixa::de([a, b]));
            }
            if r.drag_stopped() && self.ancora.take().is_some() {
                self.a_selecionar = false;
                self.edicao.recortar &= self.zona.is_some();
                let pequena = |z: &Caixa| z.0[2] - z.0[0] < ZONA_MINIMA || z.0[3] - z.0[1] < ZONA_MINIMA;
                if self.zona.as_ref().is_none_or(pequena) {
                    self.zona = None;
                    self.a_selecionar = true;
                    self.aviso = "A zona é demasiado pequena. Desenhe um retângulo maior.".into();
                }
                self.guardar_ajustes();
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        } else if r.dragged() {
            let d = r.drag_delta();
            self.vista.deslocar([d.x as f64 * ppp, d.y as f64 * ppp]);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if let Some(p) = r.interact_pointer_pos().filter(|_| r.clicked()) {
            self.clicar(self.vista.para_mapa(no_painel(p), painel), ppp / self.vista.ampliacao);
        } else if self.a_assinalar && r.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let cursor = r.hover_pos().map(no_painel);
        if let Some(c) = cursor {
            let (roda, dedos) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            let k = (roda as f64 * 0.0035).exp() * dedos as f64;
            if k != 1.0 {
                self.vista.ampliar(k, c, painel);
            }
            if r.double_clicked() && !self.a_assinalar && self.edicao.ferramenta.is_none() {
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
            for c in camadas.clone().rev().filter(|&c| self.camadas[c] && [self.imagem.is_some(), self.mapa.is_some()][c]) {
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
        if let Some(z) = self.zona.filter(|_| self.imagem.is_some()) {
            // O que fica de fora da zona escurece.
            let z = Rect::from_min_max(ponto([z.0[0], z.0[1]]), ponto([z.0[2], z.0[3]]));
            let f = folha.intersect(area);
            let dentro = z.intersect(f);
            if dentro.is_positive() {
                for r in [
                    Rect::from_min_max(f.min, Pos2::new(f.max.x, dentro.min.y)), Rect::from_min_max(Pos2::new(f.min.x, dentro.max.y), f.max),
                    Rect::from_min_max(Pos2::new(f.min.x, dentro.min.y), Pos2::new(dentro.min.x, dentro.max.y)),
                    Rect::from_min_max(Pos2::new(dentro.max.x, dentro.min.y), Pos2::new(f.max.x, dentro.max.y)),
                ] {
                    pintor.rect_filled(r, 0.0, Color32::from_black_alpha(110));
                }
            } else {
                pintor.rect_filled(f, 0.0, Color32::from_black_alpha(110));
            }
            pintor.rect_stroke(z, 0.0, Stroke::new(2.0, tema::DESTAQUE), egui::StrokeKind::Outside);
        }
        if let Some(r) = &self.revisao {
            let z = r.zonas[r.atual].0;
            pintor.rect_stroke(Rect::from_min_max(ponto([z[0], z[1]]), ponto([z[2], z[3]])), 0.0, Stroke::new(1.5, tema::DESTAQUE), egui::StrokeKind::Outside);
        }
        self.desenhar_edicao(&pintor, &camadas, ponto);
        self.marcadores(&pintor, ponto);
        if let (None, Some(c), false) = (cursor, self.cursor, sobrepostas) {
            // O mesmo sítio, no outro lado.
            let c = ponto(c);
            for (largura, cor) in [(3.0, Color32::BLACK), (1.0, Color32::WHITE)] {
                pintor.line_segment([c - egui::vec2(9.0, 0.0), c + egui::vec2(9.0, 0.0)], Stroke::new(largura, cor));
                pintor.line_segment([c - egui::vec2(0.0, 9.0), c + egui::vec2(0.0, 9.0)], Stroke::new(largura, cor));
            }
        }
        cursor.map(|c| self.vista.para_mapa(c, painel))
    }

    /// A parte da caixa que fica na imagem, em píxeis inteiros.
    fn na_imagem(&self, c: Caixa) -> Option<Caixa> {
        let n = &self.imagem.as_ref()?.niveis[0];
        let limite = [n.largura as f64, n.altura as f64];
        let c = Caixa([0, 1, 2, 3].map(|i| c.0[i].round().clamp(0.0, limite[i % 2])));
        (c.tamanho() > 0.0).then_some(c)
    }

    fn trocar_selecao(&mut self) {
        self.largar_ferramenta();
        self.a_selecionar = !self.a_selecionar;
    }

    /// Volta a usar a imagem inteira.
    fn largar_zona(&mut self) {
        (self.zona, self.edicao.recortar, self.enquadrar) = (None, false, true);
        self.guardar_ajustes();
    }

    /// Acrescenta à zona um terço do tamanho dela para cada lado.
    pub fn alargar(&mut self) {
        let Some(z) = self.zona else { return };
        let d = [(z.0[2] - z.0[0]) / 3.0, (z.0[3] - z.0[1]) / 3.0];
        self.zona = self.na_imagem(Caixa([z.0[0] - d[0], z.0[1] - d[1], z.0[2] + d[0], z.0[3] + d[1]]));
        if let Some(z) = self.zona {
            self.vista = Vista::enquadrar(z, self.painel);
        }
    }

    pub fn pedir_opcoes(&mut self) {
        let Some(i) = &self.imagem else { return };
        self.a_selecionar = false;
        // O que a pessoa já corrigiu vale mais do que o ficheiro diz.
        self.definicoes.ppp = self.usada.or(i.ppp).unwrap_or(PPP_POR_OMISSAO);
        self.calculada = false;
        if let (None, None, Some(passo)) = (i.ppp, self.usada, i.passo) {
            self.definicoes.ppp = pontos_por_polegada(passo, self.definicoes.norma, self.definicoes.escala);
            self.calculada = true;
        }
        self.opcoes = true;
    }

    /// Começa a converter a zona escolhida ou, sem ela, a imagem inteira.
    pub fn converter(&mut self, ctx: &egui::Context) {
        let Some(i) = &self.imagem else { return };
        let zona = self.zona.map(|z| {
            let [x0, y0, x1, y1] = z.0.map(|v| v as i32);
            Retangulo { x0, y0, x1, y1 }
        });
        self.definicoes.zona = zona;
        self.definicoes.ajuste = i.ajuste;
        // Uma resolução só calculada confirma-se antes de converter.
        let confirmar = self.calculada && self.definicoes.norma == Norma::Sprint;
        let pedidas = Definicoes { ppp: if confirmar { 0.0 } else { self.definicoes.ppp }, ..self.definicoes };
        let avisar = ctx.clone();
        match EmCurso::comecar(&i.caminho, pedidas, move || avisar.request_repaint()) {
            Ok(c) => {
                self.aviso = if zona.is_some() { "A converter a zona escolhida".into() } else { format!("A converter {}", i.nome) };
                self.conversao = Some(c);
            }
            Err(e) => self.erro = Some(("A conversão não começou", e)),
        }
    }

    fn seguir_conversao(&mut self, ctx: &egui::Context) {
        let Some(c) = &mut self.conversao else { return };
        // O tempo decorrido anda, mesmo sem novidades.
        ctx.request_repaint_after(Duration::from_millis(500));
        let Some(fim) = c.receber() else { return };
        self.conversao = None;
        match fim {
            Err(e) => {
                self.aviso = "A conversão não acabou.".into();
                self.erro = Some(("Não foi possível converter", e));
            }
            Ok(c) => {
                let m = &c.medida;
                self.usada = Some(c.definicoes.ppp);
                self.aviso = format!("Conversão terminada em {}: {} % de erro, {} objetos, {} ppp. {}", tempo(c.demorou), decimal(m.erro, 2), m.objetos,
                    decimal(c.definicoes.ppp, 1), c.aviso.as_deref().unwrap_or("Falta gravar o mapa."));
                let n = &self.imagem.as_ref().unwrap().niveis[0];
                let encaixe = Encaixe { ppp: c.definicoes.ppp, desvio: conversao::canto(&c.definicoes, n.largura, n.altura) };
                let (caminho, nome) = (conversao::ficheiro(&c.pasta.0, "omap"), format!("{} (convertido)", self.nome_da_imagem()));
                self.convertida = Some(c);
                self.gravada = false;
                self.trabalhar(ctx, move || {
                    Chegada::Convertido(sem_panico(|| abrir::mapa(&caminho)).map(|m| MapaAberto { nome, ..m }), encaixe)
                });
            }
        }
    }

    fn nome_da_imagem(&self) -> String {
        self.imagem.as_ref().and_then(|i| Path::new(&i.nome).file_stem()).map_or("mapa".into(), |n| n.to_string_lossy().into_owned())
    }

    pub fn nome_a_gravar(&self) -> String {
        let (zona, curvas) = self.convertida.as_ref().map_or((false, false), |c| (c.definicoes.zona.is_some(), c.definicoes.so_curvas));
        format!("{}{}{}.ocd", self.nome_da_imagem(), if zona { "-zona" } else { "" }, if curvas { "-curvas" } else { "" })
    }

    /// Grava o mapa convertido; a extensão diz o formato.
    pub fn gravar(&mut self, destino: &Path) {
        let Some(c) = &self.convertida else { return };
        let extensao = destino.extension().map(|e| e.to_string_lossy().to_lowercase()).filter(|e| ["ocd", "omap"].contains(&e.as_str()));
        let destino = if extensao.is_some() { destino.to_path_buf() } else { PathBuf::from(format!("{}.ocd", destino.display())) };
        match std::fs::copy(conversao::ficheiro(&c.pasta.0, extensao.as_deref().unwrap_or("ocd")), &destino) {
            Ok(_) => {
                self.gravada = true;
                self.aviso = format!("Mapa gravado em {}", destino.display());
            }
            Err(e) => {
                self.pendente = None;
                self.erro = Some(("O mapa não foi gravado", format!("{}\n{e}", destino.display())));
            }
        }
    }

    /// A conversão em curso: etapa, barra, tempo decorrido e botão para cancelar.
    fn progresso(&mut self, ui: &mut egui::Ui) {
        let Some(c) = &self.conversao else { return };
        let mut cancelar = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let nome = if c.definicoes.zona.is_some() { "Converter zona" } else { "Converter imagem" };
            ui.label(forte(nome));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                cancelar = ui.button("Cancelar").on_hover_text("Parar a conversão. O que já foi feito perde-se.").clicked();
                let passou = c.inicio.elapsed();
                ui.add_sized([250.0, 20.0], egui::Label::new(match falta(passou, c.feito) {
                    Some(f) => format!("{} decorridos, faltam cerca de {}", tempo(passou), tempo(f)),
                    None => format!("{} decorridos", tempo(passou)),
                }));
                ui.add_sized([40.0, 20.0], egui::Label::new(format!("{} %", (c.feito * 100.0).floor())));
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add_sized([220.0f32.min(ui.available_width() / 2.0), 20.0], egui::Label::new(&c.etapa).truncate().halign(Align::Min));
                    let r = ui.add(egui::ProgressBar::new(c.feito as f32).desired_width(ui.available_width()).desired_height(12.0)
                        .corner_radius(2.0).fill(tema::DESTAQUE));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, "Progresso da conversão"));
                });
            });
        });
        if cancelar {
            self.conversao = None;
            self.aviso = "Conversão cancelada.".into();
        }
    }

    /// O que se pode fazer com a zona escolhida e com o mapa acabado de converter.
    fn faixa_da_zona(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let ja = self.convertida.as_ref().is_some_and(|c| {
                c.definicoes.zona.map(|z| Caixa([z.x0, z.y0, z.x1, z.y1].map(|v| v as f64))) == self.zona && self.imagem.as_ref().is_some_and(|i| i.ajuste == c.definicoes.ajuste)
            });
            let texto = match (self.zona, &self.imagem) {
                _ if self.a_selecionar => "Arraste sobre a imagem para desenhar a zona a converter. Esc para desistir.".to_string(),
                (Some(z), Some(i)) => {
                    let lados = [z.0[2] - z.0[0], z.0[3] - z.0[1]];
                    let parte = 100.0 * lados[0] * lados[1] / (i.niveis[0].largura * i.niveis[0].altura) as f64;
                    let medida = self.usada.or(i.ppp).map_or(String::new(), |ppp| format!(", {}", tamanho(lados, ppp, self.definicoes.escala)));
                    format!("Zona{}: {} x {} px, {} % da imagem{medida}", if ja { " convertida" } else { "" }, lados[0], lados[1], decimal(parte, if parte < 10.0 { 1 } else { 0 }))
                }
                _ => "Mapa convertido, por gravar".into(),
            };
            ui.label(forte(texto));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.a_selecionar {
                    if ui.button("Desistir").clicked() {
                        (self.a_selecionar, self.ancora) = (false, None);
                    }
                    return;
                }
                if self.zona.is_some() {
                    if ui.button("Largar zona").clicked() {
                        self.largar_zona();
                    }
                    if ja && ui.button("Converter imagem inteira").clicked() {
                        self.largar_zona();
                        self.pedir_opcoes();
                    }
                    if ui.button("Alargar").on_hover_text("Aumenta a zona um terço para cada lado").clicked() {
                        self.alargar();
                    }
                    if !ja && ui.button("Converter esta zona").clicked() {
                        self.pedir_opcoes();
                    }
                }
                if !self.gravada && ui.button("Fechar mapa").on_hover_text("Tirar este mapa convertido, para fazer outro").clicked() {
                    self.pendente = Some(Pendente::FecharMapa);
                }
                if !self.gravada && ui.button("Gravar mapa").clicked() {
                    self.escolher = Some(Tipo::Gravar);
                }
            });
        });
    }

    /// As opções da conversão.
    fn opcoes(&mut self, ctx: &egui::Context) {
        let Some(i) = self.imagem.clone().filter(|_| self.opcoes) else { return };
        let (mut comecar, mut fechar) = (false, false);
        let r = egui::Modal::new(egui::Id::unique("opcoes")).show(ctx, |ui| {
            ui.set_width(460.0f32.min(ui.ctx().content_rect().width() - 40.0));
            ui.label(forte("Converter"));
            ui.add_space(8.0);
            let antes = (self.definicoes.norma, self.definicoes.escala);
            egui::Grid::new("opcoes").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                ui.label("Imagem");
                ui.add(egui::Label::new(&i.nome).truncate());
                ui.end_row();
                let d = &mut self.definicoes;
                campos_da_norma(ui, d);
                let r = ui.label("Resolução");
                let mudou = campo_da_resolucao(ui, &mut d.ppp).labelled_by(r.id).changed();
                self.calculada &= !mudou;
                ui.end_row();
                ui.label("Parte");
                ui.label(match self.zona {
                    Some(z) => format!("Zona escolhida ({} x {} px)", z.0[2] - z.0[0], z.0[3] - z.0[1]),
                    None => format!("Imagem inteira ({} x {} px)", i.niveis[0].largura, i.niveis[0].altura),
                });
                ui.end_row();
                let c = self.zona.unwrap_or(Caixa([0.0, 0.0, i.niveis[0].largura as f64, i.niveis[0].altura as f64])).0;
                ui.label("Tamanho").on_hover_text("Se não for o do mapa verdadeiro, a resolução ou a escala estão erradas");
                ui.label(tamanho([c[2] - c[0], c[3] - c[1]], d.ppp, d.escala));
                ui.end_row();
            });
            ui.add_space(8.0);
            let d = &mut self.definicoes;
            if let (true, Some(passo)) = (self.calculada, i.passo) {
                if antes != (d.norma, d.escala) {
                    d.ppp = pontos_por_polegada(passo, d.norma, d.escala);
                }
                ui.label(egui::RichText::new(format!("O ficheiro da imagem não diz a resolução. O valor foi calculado pelas linhas de norte, que neste tipo de \
                    mapa e nesta escala costumam ficar a {} mm umas das outras. Confirme o tipo e a escala.", decimal(entre_linhas(d.norma, d.escala), 0))).color(tema::FRACO));
                if d.norma == Norma::Sprint {
                    ui.label(egui::RichText::new("Antes de converter, o programa confirma-o pelo tamanho dos símbolos e corrige-o se for preciso.").color(tema::FRACO));
                }
                ui.add_space(4.0);
            } else if let Some(ppp) = i.ppp {
                if (ppp - d.ppp).abs() >= 0.05 {
                    ui.colored_label(tema::ATENCAO, format!("O ficheiro da imagem diz {} ppp.", decimal(ppp, usize::from(ppp.fract() != 0.0))));
                    ui.add_space(4.0);
                }
            } else {
                ui.colored_label(tema::ATENCAO, "O ficheiro da imagem não diz a resolução. Confirme o valor: com um valor errado, os símbolos são mal lidos.");
                ui.add_space(4.0);
            }
            if self.zona.is_none() {
                ui.label(egui::RichText::new("Uma imagem inteira pode demorar vários minutos, ou mais de meia hora se for grande. Para ver depressa o resultado, \
                    escolha primeiro uma zona. Os textos e os logótipos fora do mapa também são lidos como símbolos.").color(tema::FRACO));
            }
            ui.add_space(6.0);
            campos_do_repasse(ui, &mut self.definicoes);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                fechar = ui.button("Fechar").clicked();
                comecar = ui.add(egui::Button::new("Converter").fill(tema::ATIVO)).clicked();
            });
        });
        if comecar || fechar || r.should_close() {
            self.opcoes = false;
        }
        if comecar {
            self.converter(ctx);
        }
    }

    /// Antes de fechar com trabalho por gravar, pergunta.
    fn despedida(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            self.guardar_rascunho();
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.sair && self.em_risco(&Pendente::Sair).contains(&true) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pendente = Some(Pendente::Sair);
        }
        let Some(p) = self.pendente.clone() else { return };
        let risco @ [a_meio, mapa, relatorio] = self.em_risco(&p);
        if risco.contains(&true) {
            let r = egui::Modal::new(egui::Id::unique("sair")).show(ctx, |ui| {
                ui.set_width(440.0f32.min(ui.ctx().content_rect().width() - 40.0));
                ui.label(forte(match (mapa, relatorio) {
                    _ if a_meio => "Há uma conversão em curso",
                    (true, true) => "O mapa convertido e o relatório de erros ainda não foram gravados",
                    (true, false) => "O mapa convertido ainda não foi gravado",
                    _ => "O relatório de erros ainda não foi exportado",
                }));
                ui.add_space(6.0);
                let perde = match risco {
                    [true, false, false] if self.pasta_a_andar() => "os mapas a meio perdem-se; os já convertidos ficam gravados",
                    [true, _, false] => "a conversão perde-se",
                    [true, _, true] => "a conversão e o relatório de erros perdem-se",
                    [_, true, true] => "o mapa convertido e o relatório de erros perdem-se",
                    [_, true, false] => "o mapa convertido perde-se",
                    _ => "os pontos assinalados perdem-se",
                };
                ui.label(match p {
                    Pendente::Sair => format!("Se sair agora, {perde}."),
                    Pendente::FecharMapa => format!("Se o fechar agora, {perde}. A imagem continua aberta."),
                    Pendente::FecharRelatorio => format!("Se o fechar agora, {perde}."),
                    Pendente::Abrir(_) => format!("Se abrir outro ficheiro agora, {perde}."),
                });
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Voltar").clicked() {
                        self.pendente = None;
                    }
                    let nome = match p {
                        Pendente::Sair => "Sair sem gravar",
                        Pendente::FecharMapa | Pendente::FecharRelatorio => "Fechar sem gravar",
                        Pendente::Abrir(_) => "Abrir sem gravar",
                    };
                    if ui.button(nome).clicked() {
                        if a_meio {
                            self.conversao = None;
                            self.parar_pasta();
                        }
                        self.gravada |= a_meio || mapa;
                        if relatorio {
                            self.fechar_relatorio();
                        }
                    }
                    if !a_meio && mapa && ui.add(egui::Button::new("Gravar").fill(tema::ATIVO)).clicked() {
                        self.escolher = Some(Tipo::Gravar);
                    }
                    if relatorio && ui.add(egui::Button::new("Exportar relatório").fill(tema::ATIVO)).clicked() {
                        self.escolher = Some(Tipo::Exportar);
                    }
                });
            });
            if r.should_close() {
                self.pendente = None;
            }
        }
        // Já não há nada a perder: gravou-se ou desistiu-se.
        if let Some(p) = self.pendente.clone().filter(|p| !self.em_risco(p).contains(&true)) {
            self.pendente = None;
            match p {
                Pendente::Sair => self.sair = true,
                Pendente::FecharMapa => {
                    self.fechar_mapa();
                    self.aviso = "Mapa fechado.".into();
                }
                Pendente::FecharRelatorio => {
                    self.fechar_relatorio();
                    self.aviso = "Relatório fechado.".into();
                }
                Pendente::Abrir(caminho) => self.abrir(ctx, caminho),
            }
        }
        if self.sair {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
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
        if let Some((titulo, e)) = &self.erro {
            dialogo(titulo, e);
        } else if self.sobre {
            dialogo("Rafaires", &format!("Versão {}.\nConverte a imagem de um mapa de orientação e mostra-a ao lado do mapa convertido. \
                Funciona neste computador, sem Internet.\n\nOs conjuntos de símbolos são do OpenOrienteering Mapper, com a licença GPL 3 ou posterior.", env!("CARGO_PKG_VERSION")));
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
pub(crate) mod testes {
    use super::*;
    use crate::abrir::testes::MAPA;
    use egui_kittest::kittest::{NodeT, Queryable};
    use egui_kittest::Harness;

    pub type H = Harness<'static, Option<Janela>>;

    /// Carrega em a, arrasta até b e larga.
    pub fn arrastar(h: &mut H, a: Pos2, b: Pos2) {
        h.event(egui::Event::PointerMoved(a));
        h.event(egui::Event::PointerButton { pos: a, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.run_steps(1);
        h.event(egui::Event::PointerMoved(b));
        h.run_steps(1);
        h.event(egui::Event::PointerButton { pos: b, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run_steps(3);
    }

    pub fn harness() -> Harness<'static, Option<Janela>> {
        Harness::builder().with_size(egui::vec2(1200.0, 700.0)).build_ui_state(|ui, j: &mut Option<Janela>| {
            j.get_or_insert_with(|| Janela::nova(ui.ctx())).mostrar(ui);
        }, None)
    }

    pub fn esperar(h: &mut Harness<'static, Option<Janela>>) {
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

    pub fn abrir_dados(h: &mut Harness<'static, Option<Janela>>, nome: &str, dados: &[u8]) {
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
        h.get_by_label("Também pode arrastar para esta janela o ficheiro, ou uma pasta inteira de imagens, ou abrir um mapa já convertido (.omap).");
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
        j.enviar.send(Chegada::Imagem(Ok(ImagemAberta { nome: "a.png".into(), caminho: Default::default(), niveis: vec![branca], ppp: Some(300.0), passo: None, ..Default::default() }))).unwrap();
        j.enviar.send(Chegada::Mapa(Ok(crate::abrir::testes::mapa_de_ensaio()))).unwrap();
        j.receber(&ctx);
        esperar(&mut h);
        let vista = h.state().as_ref().unwrap().vista;
        assert!(vista.centro == [2000.0, 1500.0] && vista.ampliacao < 0.2, "{vista:?}");
    }

    fn com_imagem(h: &mut Harness<'static, Option<Janela>>) {
        com_imagem_e(h, None, None);
    }

    pub fn com_imagem_e(h: &mut Harness<'static, Option<Janela>>, ppp: Option<f64>, passo: Option<f64>) {
        h.run_steps(2);
        let (ctx, j) = (h.ctx.clone(), h.state_mut().as_mut().unwrap());
        let branca = mapcomposer_comum::mapa::Imagem { largura: 1000, altura: 800, rgb: vec![[255; 3]; 800_000] };
        j.trabalhos += 1;
        j.enviar.send(Chegada::Imagem(Ok(ImagemAberta { nome: "a.png".into(), caminho: "nada.png".into(), niveis: vec![branca], ppp, passo, ..Default::default() }))).unwrap();
        j.receber(&ctx);
        h.run_steps(3);
    }

    #[test]
    fn uma_zona_desenha_se_com_o_rato_e_alarga_se() {
        let mut h = harness();
        com_imagem(&mut h);
        h.get_by_label("Selecionar zona").click();
        h.run_steps(2);
        let area = h.get_by_label("Imagem").rect();
        let (a, b) = (area.center() - egui::vec2(100.0, 80.0), area.center() + egui::vec2(60.0, 40.0));
        arrastar(&mut h, a, b);
        let j = h.state().as_ref().unwrap();
        let (z, k) = (j.zona.unwrap(), j.vista.ampliacao);
        assert!(!j.a_selecionar && ((z.0[2] - z.0[0]) * k - 160.0).abs() < 2.0 && ((z.0[3] - z.0[1]) * k - 120.0).abs() < 2.0, "{z:?} {k}");
        h.get_by_label("Alargar").click();
        h.run_steps(2);
        let maior = h.state().as_ref().unwrap().zona.unwrap();
        assert!(maior.0[0] < z.0[0] && maior.0[3] > z.0[3] && maior.0[0] >= 0.0 && maior.0[2] <= 1000.0);
        h.get_by_label("Largar zona").click();
        h.run_steps(2);
        assert!(h.state().as_ref().unwrap().zona.is_none());
    }

    #[test]
    fn as_opcoes_avisam_se_a_resolucao_nao_for_conhecida() {
        let mut h = harness();
        com_imagem(&mut h);
        h.key_press(Key::C);
        h.run_steps(3);
        h.get_by_label_contains("não diz a resolução");
        h.get_by_label("Fechar").click();
        h.run_steps(3);
        assert!(h.query_by_label_contains("não diz a resolução").is_none());
    }

    #[test]
    fn a_resolucao_corrigida_pela_pessoa_vale_mais_do_que_a_do_ficheiro() {
        let mut h = harness();
        com_imagem_e(&mut h, Some(300.0), None);
        let j = h.state_mut().as_mut().unwrap();
        j.usada = Some(400.0);
        j.pedir_opcoes();
        assert_eq!(j.definicoes.ppp, 400.0);
        h.run_steps(3);
        h.get_by_label_contains("O ficheiro da imagem diz 300 ppp");
        h.get_by_label("64 x 51 mm no papel, 254 x 203 m no terreno");
    }

    #[test]
    fn pode_pedir_se_so_as_curvas_de_nivel() {
        let mut h = harness();
        com_imagem_e(&mut h, Some(300.0), None);
        h.key_press(Key::C);
        h.run_steps(3);
        h.get_by_label("Só curvas de nível").click();
        h.run_steps(3);
        assert!(h.state().as_ref().unwrap().definicoes.so_curvas);
    }

    #[test]
    fn uma_resolucao_alta_nao_se_corta() {
        let mut h = harness();
        com_imagem_e(&mut h, Some(4000.0), None);
        let j = h.state_mut().as_mut().unwrap();
        j.pedir_opcoes();
        h.run_steps(3);
        assert_eq!(h.state().as_ref().unwrap().definicoes.ppp, 4000.0);
    }

    #[test]
    fn o_que_falta_estima_se_pelo_ritmo() {
        let s = Duration::from_secs;
        assert_eq!(falta(s(3), 0.5), None);
        assert_eq!(falta(s(30), 0.01), None);
        assert_eq!(falta(s(30), 0.25), Some(s(90)));
        assert_eq!(falta(s(100), 0.9), Some(s(15)));
    }

    /// Um programa que faz de conversor: diz as linhas, deixa um mapa e espera.
    #[cfg(unix)]
    fn a_converter(h: &mut Harness<'static, Option<Janela>>, linhas: &str, espera: u32) {
        use std::os::unix::fs::PermissionsExt;
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let programa = std::env::temp_dir().join(format!("rafaires-falso-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let mapa = Path::new(env!("CARGO_MANIFEST_DIR")).join("../issprom/simbolos/issprom-2019-4000.omap");
        std::fs::write(&programa, format!("#!/bin/sh\ncp '{}' \"$3/mapa.omap\"\nprintf ocd > \"$3/mapa.ocd\"\nprintf '{linhas}'\nexec sleep {espera}\n", mapa.display())).unwrap();
        std::fs::set_permissions(&programa, std::fs::Permissions::from_mode(0o700)).unwrap();
        let d = Definicoes::novas(Norma::Sprint, 4000, 254.0);
        // Outro teste pode estar a criar um processo no instante em que o ficheiro se escreve.
        let c = (0..50).find_map(|_| {
            EmCurso::comecar_com(&programa, Path::new("nada.png"), d, || {}).map_err(|_| std::thread::sleep(Duration::from_millis(20))).ok()
        }).unwrap();
        h.state_mut().as_mut().unwrap().conversao = Some(c);
        std::thread::sleep(Duration::from_millis(400));
        let _ = std::fs::remove_file(programa);
        h.run_steps(3);
    }

    #[cfg(unix)]
    #[test]
    fn o_progresso_mostra_a_etapa_e_cancela_se() {
        let mut h = harness();
        com_imagem(&mut h);
        a_converter(&mut h, "P\\t0.4200\\tAfinar as posições\\n", 60);
        h.get_by_label("Afinar as posições");
        h.get_by_label("42 %");
        h.get_by_label("0:00 decorridos");
        h.get_by_label("Cancelar").click();
        h.run_steps(3);
        assert!(h.state().as_ref().unwrap().conversao.is_none() && h.query_by_label("42 %").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn o_mapa_convertido_grava_se() {
        let mut h = harness();
        com_imagem(&mut h);
        a_converter(&mut h, "F\\t\\n", 0);
        let ctx = h.ctx.clone();
        let j = h.state_mut().as_mut().unwrap();
        assert!(j.convertida.is_some() && !j.gravada);
        std::thread::sleep(Duration::from_millis(500));
        j.receber(&ctx);
        assert!(j.mapa.is_some(), "o mapa convertido devia abrir-se");
        let destino = std::env::temp_dir().join(format!("rafaires-gravado-{}", std::process::id()));
        j.gravar(&destino);
        assert!(j.gravada && j.erro.is_none());
        let ocd = destino.with_extension("ocd");
        assert_eq!(std::fs::read(&ocd).unwrap(), b"ocd");
        std::fs::remove_file(ocd).unwrap();
        j.gravada = false;
        j.gravar(Path::new("/pasta/que/nao/existe/a.ocd"));
        assert!(!j.gravada && j.erro.is_some());
    }

    #[test]
    fn a_resolucao_calculada_acompanha_a_escala() {
        let mut h = harness();
        com_imagem_e(&mut h, None, Some(808.0));
        h.key_press(Key::C);
        h.run_steps(3);
        h.get_by_label_contains("linhas de norte");
        assert!((h.state().as_ref().unwrap().definicoes.ppp - 684.1).abs() < 0.05);
        h.get_by_label("Tipo de mapa").click();
        h.run_steps(3);
        h.get_by_label("Floresta (ISOM 2017-2)").click();
        h.run_steps(3);
        let d = h.state().as_ref().unwrap().definicoes;
        assert!(d.escala == 15000 && (d.ppp - 1026.2).abs() < 0.05, "{d:?}");
    }

    #[cfg(unix)]
    #[test]
    fn um_mapa_por_gravar_fecha_se_depois_de_perguntar() {
        let mut h = harness();
        com_imagem(&mut h);
        a_converter(&mut h, "F\\t\\n", 0);
        std::thread::sleep(Duration::from_millis(500));
        h.run_steps(3);
        h.get_by_label("Fechar mapa").click();
        h.run_steps(3);
        assert!(h.state().as_ref().unwrap().mapa.is_some());
        h.get_by_label("Voltar").click();
        h.run_steps(3);
        assert!(h.state().as_ref().unwrap().mapa.is_some());
        h.get_by_label("Fechar mapa").click();
        h.run_steps(3);
        h.get_by_label("Fechar sem gravar").click();
        h.run_steps(3);
        let j = h.state().as_ref().unwrap();
        assert!(j.mapa.is_none() && j.convertida.is_none() && j.gravada && j.imagem.is_some() && !j.sair);
    }

    #[cfg(unix)]
    #[test]
    fn abrir_outra_imagem_tira_o_mapa_da_anterior() {
        let mut h = harness();
        com_imagem(&mut h);
        a_converter(&mut h, "F\\t\\n", 0);
        std::thread::sleep(Duration::from_millis(500));
        h.run_steps(3);
        let ctx = h.ctx.clone();
        h.state_mut().as_mut().unwrap().abrir(&ctx, "outra.png".into());
        h.run_steps(3);
        h.get_by_label("Abrir sem gravar").click();
        h.run_steps(3);
        com_imagem(&mut h);
        let j = h.state().as_ref().unwrap();
        assert!(j.mapa.is_none() && j.convertida.is_none() && j.imagem.is_some());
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

    pub fn clicar_em(h: &mut Harness<'static, Option<Janela>>, painel: &str, desvio: Vec2) {
        let pos = h.get_by_role_and_label(egui::accesskit::Role::Image, painel).rect().center() + desvio;
        h.event(egui::Event::PointerMoved(pos));
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            h.run_steps(1);
        }
        h.run_steps(3);
    }

    #[test]
    fn os_erros_assinalam_se_descrevem_se_e_apagam_se() {
        let mut h = harness();
        com_imagem(&mut h);
        assert!(h.get_by_label("Assinalar erro").accesskit_node().is_disabled());
        abrir_dados(&mut h, "a.omap", MAPA.as_bytes());
        clicar_em(&mut h, "Mapa", egui::vec2(20.0, 20.0));
        assert!(h.state().as_ref().unwrap().relatorio.pontos.is_empty(), "sem a ferramenta, um clique não assinala");
        h.key_press(Key::E);
        h.run_steps(3);
        clicar_em(&mut h, "Mapa", egui::vec2(20.0, 30.0));
        // O campo da descrição já está pronto a escrever, e as letras não são atalhos.
        h.event(egui::Event::Text("Falta aqui uma escada".into()));
        h.key_press(Key::E);
        h.run_steps(3);
        std::thread::sleep(Duration::from_millis(400));
        clicar_em(&mut h, "Imagem", egui::vec2(-60.0, -50.0));
        let j = h.state().as_ref().unwrap();
        let p = &j.relatorio.pontos;
        assert!(j.a_assinalar && p.len() == 2 && p[0].descricao == "Falta aqui uma escada" && j.escolhido == Some(2), "{} {:?}", p.len(), j.escolhido);
        let espera = j.vista.para_mapa([j.painel[0] / 2.0 - 60.0, j.painel[1] / 2.0 - 50.0], j.painel);
        assert!((p[1].posicao_px[0] - espera[0]).abs() < 2.0 && (p[1].posicao_px[1] - espera[1]).abs() < 2.0, "{:?} {espera:?}", p[1].posicao_px);
        h.get_by_label_contains("1  Falta aqui uma escada").click();
        h.run_steps(3);
        assert_eq!(h.state().as_ref().unwrap().escolhido, Some(1));
        h.get_by_label("Apagar ponto").click();
        h.run_steps(3);
        assert_eq!(h.state().as_ref().unwrap().relatorio.pontos.iter().map(|p| p.numero).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn um_relatorio_por_exportar_nao_se_perde_sem_perguntar() {
        let mut h = harness();
        com_imagem(&mut h);
        abrir_dados(&mut h, "a.omap", MAPA.as_bytes());
        h.key_press(Key::E);
        h.run_steps(3);
        clicar_em(&mut h, "Mapa", egui::vec2(20.0, 30.0));
        let ctx = h.ctx.clone();
        h.state_mut().as_mut().unwrap().abrir(&ctx, "outra.png".into());
        h.run_steps(3);
        h.get_by_label("O relatório de erros ainda não foi exportado");
        h.get_by_label("Voltar").click();
        h.run_steps(3);
        assert_eq!(h.state().as_ref().unwrap().relatorio.pontos.len(), 1);
        let c = std::env::temp_dir().join(format!("rafaires-erros-{}", std::process::id()));
        let j = h.state_mut().as_mut().unwrap();
        assert_eq!(j.nome_do_relatorio(), "a-erros.json");
        j.exportar(&c);
        assert!(j.erro.is_none() && !j.relatorio.por_exportar);
        let json = c.with_extension("json");
        // Fecha-se sem perguntar, porque já está num ficheiro, e volta a abrir-se.
        j.pendente = Some(Pendente::FecharRelatorio);
        h.run_steps(3);
        assert!(h.state().as_ref().unwrap().relatorio.pontos.is_empty());
        h.state_mut().as_mut().unwrap().abrir(&ctx, json.clone());
        h.run_steps(3);
        assert_eq!(h.state().as_ref().unwrap().relatorio.pontos.len(), 1);
        // Com outra imagem, os pontos ficariam no sítio errado.
        let texto = std::fs::read_to_string(&json).unwrap().replace("\"nome\": \"a.png\"", "\"nome\": \"b.png\"");
        std::fs::write(&json, texto).unwrap();
        h.state_mut().as_mut().unwrap().abrir(&ctx, json.clone());
        h.run_steps(3);
        h.get_by_label("Não foi possível abrir o relatório");
        std::fs::remove_file(json).unwrap();
    }

    /// Uma imagem com um quadrado escuro em cada canto da esquerda, e o mapa de ensaio por cima, a 1000 ppp.
    fn a_rever(rascunhos: &Path) -> Harness<'static, Option<Janela>> {
        let mut h = harness();
        h.run_steps(2);
        let (ctx, j) = (h.ctx.clone(), h.state_mut().as_mut().unwrap());
        j.rascunhos = Some(rascunhos.into());
        let rgb = (0..400 * 2400).map(|i| if (i / 400) % 2000 < 100 && i % 400 < 200 { [0; 3] } else { [255; 3] }).collect();
        let imagem = mapcomposer_comum::mapa::Imagem { largura: 400, altura: 2400, rgb };
        j.trabalhos += 1;
        j.enviar.send(Chegada::Imagem(Ok(ImagemAberta { nome: "r.png".into(), caminho: "r.png".into(), niveis: vec![imagem], ppp: Some(100.0), passo: None, ..Default::default() }))).unwrap();
        j.receber(&ctx);
        j.mapa = Some(Arc::new(MapaAberto { caixa: Caixa([0.0, 0.0, 2400.0, 14400.0]), ..crate::abrir::testes::mapa_de_ensaio() }));
        j.ocultos = Arc::new(vec![false; 3]);
        j.vez += 1;
        h.run_steps(3);
        h
    }

    #[test]
    fn a_revisao_percorre_as_zonas_desenhadas_e_retoma_se() {
        let pasta = std::env::temp_dir().join(format!("rafaires-rascunhos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        let mut h = a_rever(&pasta);
        h.key_press(Key::R);
        h.run_steps(3);
        let j = h.state().as_ref().unwrap();
        // Zonas de 40 mm a 100 ppp: 3 colunas por 16 linhas, quase todas em branco.
        let total = j.revisao.as_ref().unwrap().zonas.len();
        assert!(total > 2 && total < 10, "{total}");
        assert!(j.a_assinalar && h.query_by_label("Camadas").is_none());
        clicar_em(&mut h, "Mapa", egui::vec2(10.0, 10.0));
        h.event(egui::Event::Text("Falta o muro".into()));
        h.run_steps(1);
        h.key_press(Key::Enter);
        h.run_steps(2);
        h.event(egui::Event::Text("Muro inteiro".into()));
        h.run_steps(1);
        h.key_press(Key::Enter);
        h.run_steps(2);
        h.key_press(Key::Space);
        h.run_steps(3);
        let j = h.state_mut().as_mut().unwrap();
        let p = &j.relatorio.pontos[0];
        assert_eq!((p.descricao.as_str(), p.como_devia_ser.as_str(), j.revisao.as_ref().unwrap().atual), ("Falta o muro", "Muro inteiro", 1));
        // Fecha-se o programa sem perguntas, porque o rascunho está em dia.
        j.guardar_rascunho();
        assert_eq!(j.em_risco(&Pendente::Sair), [false; 3]);
        assert!(j.em_risco(&Pendente::FecharRelatorio)[2]);

        let mut h = a_rever(&pasta);
        h.key_press(Key::R);
        h.run_steps(3);
        let j = h.state().as_ref().unwrap();
        assert_eq!((j.relatorio.pontos.len(), j.revisao.as_ref().unwrap().atual), (1, 1));
        for _ in 1..total {
            h.key_press(Key::Space);
            h.run_steps(3);
        }
        let j = h.state_mut().as_mut().unwrap();
        assert!(j.revisao.is_none() && !j.a_assinalar && j.relatorio.vistas.len() == total);
        j.fechar_relatorio();
        assert_eq!(std::fs::read_dir(&pasta).unwrap().count(), 0);
        std::fs::remove_dir_all(pasta).unwrap();
    }

    #[test]
    fn o_simbolo_certo_procura_se_pelo_nome() {
        let mut h = harness();
        com_imagem(&mut h);
        abrir_dados(&mut h, "a.omap", MAPA.as_bytes());
        h.key_press(Key::E);
        h.run_steps(3);
        clicar_em(&mut h, "Mapa", egui::vec2(20.0, 30.0));
        h.get_by_label("Símbolo errado").click();
        h.run_steps(2);
        h.get_by_value("Por indicar").click();
        h.run_steps(3);
        h.event(egui::Event::Text("ARVORE".into()));
        h.run_steps(3);
        assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "515 Muro intransponível").is_none());
        h.get_by_role_and_label(egui::accesskit::Role::Button, "417 Árvore grande").click();
        h.run_steps(3);
        let p = &h.state().as_ref().unwrap().relatorio.pontos[0];
        assert_eq!((p.tipo, p.simbolo_certo.as_deref()), (TipoDeErro::SimboloErrado, Some("417 Árvore grande")));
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
