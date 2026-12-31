//! Converter uma pasta inteira: as opções, a fila, a tabela dos mapas e o que se faz com eles.

use egui_extras::{Column, TableBuilder};
use mapcomposer_comum::lote::{Linha, Lote};

use super::*;
use crate::guardados;

/// Uma conversão só ocupa uma parte do processador: duas ao mesmo tempo acabam mais cedo do que uma a seguir à outra.
const JUNTOS: usize = 2;

/// O que se escolhe antes de começar.
pub(super) struct OpcoesDaPasta {
    caminho: PathBuf,
    /// A resolução descobre-se em cada imagem.
    descobrir: bool,
    /// Converte também os mapas que já lá estão.
    repetir: bool,
}

enum Estado {
    JaFeito,
    Espera,
    EmCurso(EmCurso),
    Feito(Linha, Definicoes),
    Falhou(String),
}

pub(super) struct Pasta {
    nome: String,
    lote: Lote,
    definicoes: Definicoes,
    estados: Vec<Estado>,
    parada: bool,
}

impl Pasta {
    fn em_curso(&self) -> bool {
        self.estados.iter().any(|e| matches!(e, Estado::EmCurso(_)))
    }

    fn a_andar(&self) -> bool {
        self.em_curso() || !self.parada && self.estados.iter().any(|e| matches!(e, Estado::Espera))
    }

    /// Mapas prontos, mapas que falharam e parte de tudo que já se fez.
    fn contas(&self) -> (usize, usize, f64) {
        let prontos = self.estados.iter().filter(|e| matches!(e, Estado::JaFeito | Estado::Feito(..))).count();
        let falhas = self.estados.iter().filter(|e| matches!(e, Estado::Falhou(_))).count();
        let a_meio: f64 = self.estados.iter().map(|e| if let Estado::EmCurso(c) = e { c.feito } else { 0.0 }).sum();
        (prontos, falhas, ((prontos + falhas) as f64 + a_meio) / self.estados.len() as f64)
    }
}

/// Como o resumo distingue conversões que não se substituem umas às outras.
fn modo(d: &Definicoes) -> String {
    let modo = format!("{}{}", if d.rapido { "rapido" } else { "final" }, if d.so_curvas { ", so curvas de nivel" } else { "" });
    if d.norma == Norma::Sprint { modo } else { format!("{modo}, floresta 1:{}", d.escala) }
}

/// Cada imagem converte-se com o que a pessoa já lhe tinha ajustado: rotação, proporção, recorte e resolução.
fn com_os_ajustes(d: Definicoes, imagem: &Path, ajustes: Option<&Path>) -> Definicoes {
    let Some(g) = ajustes.and_then(|p| guardados::ler(p, imagem)) else { return d };
    let zona = g.recorte_px.map(|r| r.map(|v| v as i32)).map(|[x0, y0, x1, y1]| Retangulo { x0, y0, x1, y1 });
    Definicoes { ajuste: g.ajuste(), zona, ppp: g.ppp.unwrap_or(d.ppp), ..d }
}

fn mapas(n: usize) -> String {
    if n == 1 { "1 mapa".into() } else { format!("{n} mapas") }
}

impl Janela {
    /// Não há nenhuma conversão a correr, nem de uma imagem nem de uma pasta.
    pub(super) fn livre(&self) -> bool {
        self.conversao.is_none() && !self.pasta_a_andar()
    }

    pub(super) fn pasta_a_andar(&self) -> bool {
        self.pasta.as_ref().is_some_and(Pasta::a_andar)
    }

    pub fn pedir_pasta(&mut self, caminho: PathBuf) {
        if !self.livre() {
            self.aviso = "Espere que a conversão acabe, ou cancele-a, para converter uma pasta.".into();
            return;
        }
        self.a_selecionar = false;
        self.definicoes.zona = None;
        self.opcoes_da_pasta = Some(OpcoesDaPasta { caminho, descobrir: true, repetir: false });
    }

    pub(super) fn mostrar_opcoes_da_pasta(&mut self, ctx: &egui::Context) {
        let Some(mut o) = self.opcoes_da_pasta.take() else { return };
        let (mut comecar, mut fechar) = (false, false);
        let r = egui::Modal::new(egui::Id::unique("opcoes-da-pasta")).show(ctx, |ui| {
            ui.set_width(460.0f32.min(ui.ctx().content_rect().width() - 40.0));
            ui.label(forte("Converter pasta"));
            ui.add_space(8.0);
            let d = &mut self.definicoes;
            egui::Grid::new("opcoes-da-pasta").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                ui.label("Pasta");
                ui.add(egui::Label::new(o.caminho.display().to_string()).truncate());
                ui.end_row();
                campos_da_norma(ui, d);
                ui.label("Resolução");
                ui.checkbox(&mut o.descobrir, "Descobrir em cada imagem");
                ui.end_row();
                if !o.descobrir {
                    let r = ui.label("Igual em todas");
                    campo_da_resolucao(ui, &mut d.ppp).labelled_by(r.id);
                    ui.end_row();
                }
                ui.label("Já convertidos");
                ui.checkbox(&mut o.repetir, "Converter de novo");
                ui.end_row();
            });
            ui.add_space(8.0);
            campos_do_repasse(ui, d);
            ui.label(egui::RichText::new("Os mapas ficam na subpasta \"convertidos\", com um resumo que abre no Excel. Todas as imagens têm de ser do mesmo tipo \
                e da mesma escala. Pode parar e continuar noutro dia: os mapas já convertidos não se repetem.").color(tema::FRACO));
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                fechar = ui.button("Fechar").clicked();
                comecar = ui.add(egui::Button::new("Converter").fill(tema::ATIVO)).clicked();
            });
        });
        if comecar {
            self.converter_pasta(&o);
        } else if !fechar && !r.should_close() {
            self.opcoes_da_pasta = Some(o);
        }
    }

    fn converter_pasta(&mut self, o: &OpcoesDaPasta) {
        let ppp = if o.descobrir { 0.0 } else { self.definicoes.ppp };
        let definicoes = Definicoes { ppp, zona: None, ajuste: Default::default(), ..self.definicoes };
        match Lote::abrir(&o.caminho, None, &modo(&definicoes), o.repetir) {
            Ok(lote) => {
                let estados = lote.mapas.iter().map(|m| if m.ja_feito { Estado::JaFeito } else { Estado::Espera }).collect();
                let nome = o.caminho.file_name().unwrap_or(o.caminho.as_os_str()).to_string_lossy().into_owned();
                self.aviso = format!("A converter a pasta {nome}");
                self.pasta = Some(Pasta { nome, lote, definicoes, estados, parada: false });
                self.ver_pasta = true;
            }
            Err(e) => self.erro = Some(("A pasta não foi aberta", e)),
        }
    }

    /// Recebe o que acabou e começa o que falta.
    pub(super) fn seguir_pasta(&mut self, ctx: &egui::Context) {
        let Some(p) = &mut self.pasta else { return };
        if !p.a_andar() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        let ajustes = self.ajustes.as_deref();
        for n in 0..p.estados.len() {
            let Estado::EmCurso(c) = &mut p.estados[n] else { continue };
            let Some(fim) = c.receber() else { continue };
            let resultado = fim.and_then(|c| {
                p.lote.guardar(n, &conversao::ficheiro(&c.pasta.0, "ocd"))?;
                let omap = p.lote.detalhe(n, "omap");
                std::fs::copy(conversao::ficheiro(&c.pasta.0, "omap"), &omap).map_err(|e| format!("{}: {e}", omap.display()))?;
                let m = &c.medida;
                let linha = Linha {
                    ppp: format!("{:.1} ({})", m.ppp, m.origem), minutos: c.demorou.as_secs_f64() / 60.0,
                    feito: Some((format!("{:.3}", m.erro), m.objetos.to_string())), nota: c.aviso.clone().unwrap_or_default(),
                };
                Ok((linha, c.definicoes))
            });
            let linha = match resultado {
                Ok((linha, d)) => {
                    p.estados[n] = Estado::Feito(linha.clone(), d);
                    linha
                }
                Err(e) => {
                    p.estados[n] = Estado::Falhou(e.clone());
                    Linha { nota: e, ..Linha::default() }
                }
            };
            if let Err(e) = p.lote.acabar(n, &linha) {
                self.aviso = format!("O resumo não foi gravado: {e}");
            }
        }
        let juntos = if std::thread::available_parallelism().map_or(1, |n| n.get()) < 4 { 1 } else { JUNTOS };
        while !p.parada && p.estados.iter().filter(|e| matches!(e, Estado::EmCurso(_))).count() < juntos {
            let Some(n) = p.estados.iter().position(|e| matches!(e, Estado::Espera)) else { break };
            let avisar = ctx.clone();
            let imagem = &p.lote.mapas[n].imagem;
            p.estados[n] = match EmCurso::comecar(imagem, com_os_ajustes(p.definicoes, imagem, ajustes), move || avisar.request_repaint()) {
                Ok(c) => Estado::EmCurso(c),
                Err(e) => Estado::Falhou(e),
            };
        }
        if !p.a_andar() {
            let (prontos, falhas, _) = p.contas();
            self.aviso = format!("Pasta terminada: {} em {}{}.", mapas(prontos), p.lote.saida.display(), if falhas > 0 { format!(", {falhas} por converter") } else { String::new() });
            if let Err(e) = p.lote.gravar_resumo() {
                self.erro = Some(("O resumo não foi gravado", e));
            }
        }
    }

    /// Para as conversões em curso. O que estava a meio volta à fila.
    pub(super) fn parar_pasta(&mut self) {
        let Some(p) = &mut self.pasta else { return };
        p.parada = true;
        p.estados.iter_mut().filter(|e| matches!(e, Estado::EmCurso(_))).for_each(|e| *e = Estado::Espera);
    }

    /// A faixa com o andamento da pasta.
    pub(super) fn faixa_da_pasta(&mut self, ui: &mut egui::Ui) {
        let Some(p) = &self.pasta else { return };
        let (prontos, falhas, feito) = p.contas();
        let (a_andar, faltam) = (p.a_andar(), p.estados.iter().any(|e| matches!(e, Estado::Espera)));
        let saida = p.lote.saida.clone();
        let mut texto = format!("Pasta {}: {prontos} de {}", p.nome, mapas(p.estados.len()));
        if falhas > 0 {
            texto += &format!(", {falhas} por converter");
        }
        let (mut parar, mut continuar, mut fechar) = (false, false, false);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(forte(texto));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if a_andar {
                    parar = ui.button("Parar").on_hover_text("Os mapas a meio perdem-se; os já convertidos ficam gravados").clicked();
                } else {
                    fechar = ui.button("Fechar pasta").clicked();
                    continuar = faltam && ui.button("Continuar").clicked();
                }
                if ui.button("Abrir resultados").on_hover_text("Mostrar a pasta com os mapas convertidos").clicked() {
                    let programa = if cfg!(windows) { "explorer" } else { "xdg-open" };
                    if let Err(e) = std::process::Command::new(programa).arg(&saida).spawn() {
                        self.aviso = format!("A pasta não se abriu: {e}. Está em {}", saida.display());
                    }
                }
                if ui.button(if self.ver_pasta { "Ver o mapa aberto" } else { "Ver a pasta" }).clicked() {
                    self.ver_pasta = !self.ver_pasta;
                }
                let r = ui.add(egui::ProgressBar::new(feito as f32).desired_width(ui.available_width()).desired_height(12.0).corner_radius(2.0).fill(tema::DESTAQUE));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, "Progresso da pasta"));
            });
        });
        if parar {
            self.parar_pasta();
            self.aviso = "Pasta parada. Os mapas já convertidos ficaram gravados.".into();
        } else if continuar {
            self.pasta.as_mut().unwrap().parada = false;
        } else if fechar {
            self.pasta = None;
            self.ver_pasta = false;
        }
    }

    /// Todos os mapas da pasta, com o estado de cada um.
    pub(super) fn tabela_da_pasta(&mut self, ui: &mut egui::Ui) {
        let Some(p) = &self.pasta else { return };
        ui.painter().rect_filled(ui.max_rect(), 0.0, tema::PAINEL);
        let mut ver = None;
        let titulo = |ui: &mut egui::Ui, t: &str| {
            ui.label(forte(t));
        };
        egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            TableBuilder::new(ui).striped(true).auto_shrink(false).cell_layout(Layout::left_to_right(Align::Center))
                .column(Column::initial(200.0).at_least(100.0).resizable(true).clip(true)).column(Column::remainder().at_least(180.0).clip(true))
                .column(Column::exact(80.0)).column(Column::exact(70.0)).column(Column::exact(65.0)).column(Column::exact(65.0)).column(Column::exact(60.0))
                .header(24.0, |mut l| {
                    for t in ["Mapa", "Estado", "Resolução", "Erro", "Objetos", "Tempo", ""] {
                        l.col(|ui| titulo(ui, t));
                    }
                }).body(|corpo| corpo.rows(28.0, p.estados.len(), |mut l| {
                    let n = l.index();
                    let (mapa, estado) = (&p.lote.mapas[n], &p.estados[n]);
                    l.col(|ui| {
                        ui.add(egui::Label::new(&mapa.nome).truncate()).on_hover_text(&mapa.nome);
                    });
                    l.col(|ui| match estado {
                        Estado::JaFeito => {
                            ui.label("Já estava convertido");
                        }
                        Estado::Espera => {
                            ui.label(egui::RichText::new("À espera").color(tema::FRACO));
                        }
                        Estado::EmCurso(c) => {
                            ui.add_sized([110.0, 14.0], egui::ProgressBar::new(c.feito as f32).desired_height(12.0).corner_radius(2.0).fill(tema::DESTAQUE));
                            ui.add(egui::Label::new(format!("{} %, {}", (c.feito * 100.0).floor(), c.etapa)).truncate());
                        }
                        Estado::Feito(linha, _) if linha.nota.is_empty() => {
                            ui.label("Convertido");
                        }
                        Estado::Feito(linha, _) => {
                            ui.add(egui::Label::new(egui::RichText::new(format!("Convertido. {}", linha.nota)).color(tema::ATENCAO)).truncate()).on_hover_text(&linha.nota);
                        }
                        Estado::Falhou(e) => {
                            ui.add(egui::Label::new(egui::RichText::new(format!("Não convertido. {e}")).color(tema::ATENCAO)).truncate()).on_hover_text(e);
                        }
                    });
                    let campos = match (estado, &mapa.anterior) {
                        (Estado::Feito(l, d), _) => {
                            let (erro, objetos) = l.feito.clone().unwrap_or_default();
                            [format!("{} ppp", decimal(d.ppp, 1)), format!("{} %", erro.replace('.', ",")), objetos, format!("{} min", decimal(l.minutos, 1))]
                        }
                        (Estado::JaFeito, Some(a)) => [String::new(), format!("{} %", a.erro), a.objetos.clone(), String::new()],
                        (Estado::EmCurso(c), _) => [String::new(), String::new(), String::new(), tempo(c.inicio.elapsed())],
                        _ => Default::default(),
                    };
                    for c in campos {
                        l.col(|ui| {
                            ui.label(c);
                        });
                    }
                    l.col(|ui| {
                        if matches!(estado, Estado::Feito(..) | Estado::JaFeito) && p.lote.detalhe(n, "omap").exists()
                            && ui.button("Ver").on_hover_text("Abrir a imagem e o mapa lado a lado, para comparar e assinalar erros").clicked() {
                            ver = Some(n);
                        }
                    });
                }));
        });
        if let Some(n) = ver {
            self.ver_mapa_da_pasta(ui.ctx(), n);
        }
    }

    pub(super) fn ver_mapa_da_pasta(&mut self, ctx: &egui::Context, n: usize) {
        let Some(p) = &self.pasta else { return };
        let (imagem, omap) = (p.lote.mapas[n].imagem.clone(), p.lote.detalhe(n, "omap"));
        let definicoes = if let Estado::Feito(_, d) = &p.estados[n] { Some(*d) } else { None };
        self.guardar_rascunho();
        if self.em_risco(&Pendente::Abrir(imagem.clone())).contains(&true) {
            self.aviso = "Grave ou feche primeiro o mapa ou o relatório que está aberto.".into();
            return;
        }
        self.abrir(ctx, imagem);
        self.abrir(ctx, omap);
        self.da_pasta = definicoes;
        self.ver_pasta = false;
    }
}

/// O tipo de mapa, a escala e o modo, cada um numa linha da grelha.
/// O tipo e a escala do mapa.
pub(super) fn campos_do_tipo(ui: &mut egui::Ui, d: &mut Definicoes) {
    let r = ui.label("Tipo de mapa");
    egui::ComboBox::from_id_salt("norma").selected_text(d.norma.nome()).width(230.0).show_ui(ui, |ui| {
        for n in Norma::TODAS {
            if ui.selectable_value(&mut d.norma, n, n.nome()).changed() {
                d.escala = n.escalas()[0];
                d.repasse = Repasse::da_norma(n);
            }
        }
    }).response.labelled_by(r.id);
    ui.end_row();
    let r = ui.label("Escala");
    egui::ComboBox::from_id_salt("escala").selected_text(format!("1:{}", d.escala)).width(230.0).show_ui(ui, |ui| {
        for &e in d.norma.escalas() {
            ui.selectable_value(&mut d.escala, e, format!("1:{e}"));
        }
    }).response.labelled_by(r.id);
    ui.end_row();
}

pub(super) fn campos_da_norma(ui: &mut egui::Ui, d: &mut Definicoes) {
    campos_do_tipo(ui, d);
    ui.label("Modo");
    ui.horizontal(|ui| {
        ui.radio_value(&mut d.rapido, false, "Final").on_hover_text("O melhor resultado");
        ui.radio_value(&mut d.rapido, true, "Rápido").on_hover_text("Um rascunho, em menos tempo e com um pouco mais de erro");
    });
    ui.end_row();
    ui.label("Conteúdo");
    ui.checkbox(&mut d.so_curvas, "Só curvas de nível").on_hover_text("Lê o mapa todo na mesma, mas grava só as curvas de nível (símbolos 101, 102 e 103)");
    ui.end_row();
}

pub(super) fn campo_da_resolucao(ui: &mut egui::Ui, ppp: &mut f64) -> egui::Response {
    ui.add(egui::DragValue::new(ppp).range(RESOLUCOES).speed(0.5).suffix(" ppp").max_decimals(1)
        .custom_formatter(|v, _| decimal(v, 1)).custom_parser(|t| t.trim().trim_end_matches("ppp").trim().replace(',', ".").parse().ok()))
}

/// Os ajustes do ciclo que volta a ler as zonas com mais erro, fechados até se pedirem.
pub(super) fn campos_do_repasse(ui: &mut egui::Ui, d: &mut Definicoes) {
    let normal = Repasse::da_norma(d.norma);
    let titulo = if d.repasse == normal { "Repasse das zonas com mais erro" } else { "Repasse das zonas com mais erro (alterado)" };
    egui::CollapsingHeader::new(titulo).id_salt("repasse").show(ui, |ui| {
        ui.label(egui::RichText::new("Depois da primeira conversão, o programa volta a ler as zonas em que o mapa mais difere da imagem e fica com a melhor solução. \
            Mais voltas ou mais hipóteses demoram mais.").color(tema::FRACO));
        if d.rapido && d.norma == Norma::Floresta {
            ui.colored_label(tema::ATENCAO, "Na floresta, o modo rápido não faz este repasse.");
        }
        ui.add_space(4.0);
        egui::Grid::new("repasse").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
            let r = &mut d.repasse;
            let mut inteiro = |nome: &str, ajuda: &str, valor: &mut u32, limite: u32| {
                let e = ui.label(nome).on_hover_text(ajuda);
                ui.add(egui::DragValue::new(valor).range(0..=limite).speed(0.1)).on_hover_text(ajuda).labelled_by(e.id);
                ui.end_row();
            };
            inteiro("Voltas", "Quantas vezes, no máximo, se procuram e releem as zonas; para antes, se nada melhorar", &mut r.voltas, 20);
            inteiro("Zonas por volta", "Quantas zonas se releem em cada volta, a começar pelas piores", &mut r.zonas, 5000);
            inteiro("Hipóteses por objeto", "Quantas soluções diferentes se experimentam para cada objeto", &mut r.hipoteses, 12);
            inteiro("Divisões do píxel", "Até quantas partes de lado se divide cada píxel; com 0, a imagem não se volta a ler", &mut r.divisoes, 4);
            let e = ui.label("Parar com erro de");
            ui.add(egui::DragValue::new(&mut r.meta).range(0.0..=5.0).speed(0.01).suffix(" %").max_decimals(2)
                .custom_formatter(|v, _| decimal(v, 2)).custom_parser(|t| t.trim().trim_end_matches('%').trim().replace(',', ".").parse().ok())).labelled_by(e.id);
            ui.end_row();
        });
        if ui.add_enabled(d.repasse != normal, egui::Button::new("Repor os valores normais")).clicked() {
            d.repasse = normal;
        }
    });
    ui.add_space(6.0);
}

#[cfg(test)]
mod testes {
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    use super::*;

    fn com_pasta(nome: &str) -> (Harness<'static, Option<Janela>>, PathBuf) {
        let pasta = std::env::temp_dir().join(format!("rafaires-p{}-{nome}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        ["a.png", "b.png", "c.png"].iter().for_each(|f| std::fs::write(pasta.join(f), "x").unwrap());
        let mut h = Harness::builder().with_size(egui::vec2(1200.0, 700.0)).build_ui_state(|ui, j: &mut Option<Janela>| {
            j.get_or_insert_with(|| Janela::nova(ui.ctx())).mostrar(ui);
        }, None);
        h.run_steps(2);
        h.state_mut().as_mut().unwrap().pedir_pasta(pasta.clone());
        h.run_steps(3);
        (h, pasta)
    }

    #[test]
    fn as_opcoes_da_pasta_ajustam_o_modo_e_o_repasse() {
        let (mut h, pasta) = com_pasta("opcoes");
        // Um a um: cada clique muda o sítio do que está em baixo.
        for nome in ["Rápido", "Descobrir em cada imagem", "Repasse das zonas com mais erro"] {
            h.get_by_label(nome).click();
            h.run_steps(20);
        }
        h.get_by_label("Igual em todas");
        h.get_by_label("Voltas");
        assert!(h.state().as_ref().unwrap().definicoes.rapido);
        h.state_mut().as_mut().unwrap().definicoes.repasse.voltas = 9;
        h.run_steps(20);
        h.get_by_label("Repasse das zonas com mais erro (alterado)");
        h.get_by_label("Repor os valores normais").click();
        h.run_steps(3);
        assert_eq!(h.state().as_ref().unwrap().definicoes.repasse, Repasse::da_norma(Norma::Sprint));
        h.get_by_label("Fechar").click();
        h.run_steps(3);
        assert!(h.state().as_ref().unwrap().opcoes_da_pasta.is_none());
        std::fs::remove_dir_all(pasta).unwrap();
    }

    #[test]
    fn a_tabela_mostra_o_que_se_fez_e_o_que_falta() {
        let (mut h, pasta) = com_pasta("tabela");
        let j = h.state_mut().as_mut().unwrap();
        j.opcoes_da_pasta = None;
        j.converter_pasta(&OpcoesDaPasta { caminho: pasta.clone(), descobrir: true, repetir: false });
        let p = j.pasta.as_mut().unwrap();
        // Parada, para não começar conversões.
        p.parada = true;
        let linha = Linha { minutos: 1.6, feito: Some(("0.363".into(), "973".into())), ..Linha::default() };
        p.estados[0] = Estado::Feito(linha, Definicoes::novas(Norma::Sprint, 4000, 300.0));
        p.estados[1] = Estado::Falhou("Imagem estragada.".into());
        h.run_steps(3);
        h.get_by_label_contains(": 1 de 3 mapas, 1 por converter");
        h.get_by_label("0,363 %");
        h.get_by_label("300,0 ppp");
        h.get_by_label("Não convertido. Imagem estragada.");
        h.get_by_label("À espera");
        h.get_by_label("Continuar");
        assert!(h.state().as_ref().unwrap().livre());
        h.get_by_label("Fechar pasta").click();
        h.run_steps(3);
        assert!(h.state().as_ref().unwrap().pasta.is_none() && h.query_by_label("0,363 %").is_none());
        std::fs::remove_dir_all(pasta).unwrap();
    }
}
