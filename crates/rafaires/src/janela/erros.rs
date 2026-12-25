//! Assinalar erros no mapa: a ferramenta, os marcadores e o painel do relatório.

use super::*;

/// Distância do rato a um marcador, em pontos do ecrã, para o escolher.
const ALCANCE: f32 = 9.0;
/// Do sítio do erro ao centro do número, para o número não o tapar.
const NUMERO: Vec2 = Vec2::new(13.0, -13.0);

impl Janela {
    /// O relatório precisa da imagem e do mapa: o erro é a diferença entre os dois.
    pub(super) fn pode_assinalar(&self) -> bool {
        self.imagem.is_some() && self.mapa.is_some()
    }

    pub(super) fn trocar_assinalar(&mut self) {
        self.a_assinalar = !self.a_assinalar;
        if self.a_assinalar {
            (self.a_selecionar, self.ancora) = (false, None);
        }
    }

    pub(super) fn fechar_relatorio(&mut self) {
        self.relatorio = Relatorio::default();
        self.escolhido = None;
    }

    pub(super) fn abrir_relatorio(&mut self, caminho: &Path) {
        let r = Relatorio::abrir(caminho).and_then(|r| {
            let aberta = self.imagem.as_ref().map(|i| DaImagem::de(i));
            match (&r.imagem, aberta) {
                (Some(dele), Some(aberta)) if !dele.e_a_mesma(&aberta) => Err(format!("O relatório é da imagem {} ({} x {} px), e está aberta a {} ({} x {} px).\n\
                    Abra primeiro a imagem do relatório.", dele.nome, dele.largura, dele.altura, aberta.nome, aberta.largura, aberta.altura)),
                _ => Ok(r),
            }
        });
        match r {
            Ok(r) => {
                let imagem = r.imagem.as_ref().map(|i| i.nome.clone()).unwrap_or_default();
                self.aviso = format!("Relatório aberto: {}.{}", pontos(r.pontos.len()),
                    if self.imagem.is_none() { format!(" Abra a imagem {imagem} para os ver no sítio.") } else { String::new() });
                self.escolhido = r.pontos.first().map(|p| p.numero);
                self.relatorio = r;
            }
            Err(e) => {
                self.aviso = "O relatório não foi aberto.".into();
                self.erro = Some(("Não foi possível abrir o relatório", e));
            }
        }
    }

    pub fn nome_do_relatorio(&self) -> String {
        let nome = self.relatorio.imagem.as_ref().and_then(|i| Path::new(&i.nome).file_stem()).map(|n| n.to_string_lossy().into_owned());
        format!("{}-erros.json", nome.unwrap_or("mapa".into()))
    }

    pub fn exportar(&mut self, destino: &Path) {
        let json = destino.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"));
        let destino = if json { destino.to_path_buf() } else { PathBuf::from(format!("{}.json", destino.display())) };
        match self.relatorio.exportar(&destino) {
            Ok(()) => self.aviso = format!("Relatório com {} exportado para {}", pontos(self.relatorio.pontos.len()), destino.display()),
            Err(e) => {
                self.pendente = None;
                self.erro = Some(("O relatório não foi exportado", e));
            }
        }
    }

    /// Um clique no mapa: escolhe o marcador que lá estiver ou, com a ferramenta ligada, assinala um erro.
    pub(super) fn clicar(&mut self, em: Ponto, por_pixel: f64) {
        let perto = self.relatorio.pontos.iter().map(|p| ((p.posicao_px[0] - em[0]).hypot(p.posicao_px[1] - em[1]) / por_pixel, p.numero))
            .filter(|(d, _)| *d <= ALCANCE as f64).min_by(|a, b| a.0.total_cmp(&b.0));
        if let (Some((_, n)), true) = (perto, self.imagem.is_some()) {
            self.escolhido = Some(n);
            return;
        }
        let (Some(i), Some(m), true) = (self.imagem.clone(), self.mapa.clone(), self.a_assinalar) else { return };
        let papel = self.papel().0;
        if em[0] < papel[0] || em[1] < papel[1] || em[0] >= papel[2] || em[1] >= papel[3] {
            self.aviso = "Carregue dentro da imagem para assinalar um erro.".into();
            return;
        }
        let conversao = self.convertida.as_ref().map(|c| &c.definicoes).or(self.da_pasta.as_ref()).map(DaConversao::de);
        match self.relatorio.assinalar(em, &i, &m, self.encaixe, conversao) {
            Ok(n) => {
                self.escolhido = Some(n);
                self.focar = true;
                self.aviso = format!("Erro {n} assinalado. Descreva-o no painel da direita.");
            }
            Err(e) => self.erro = Some(("O erro não foi assinalado", e)),
        }
    }

    /// Um anel no sítio de cada erro, com o número ao lado.
    pub(super) fn marcadores(&self, pintor: &egui::Painter, ponto: impl Fn(Ponto) -> Pos2) {
        if self.imagem.is_none() {
            return;
        }
        // O escolhido fica por cima dos outros.
        let mut ordem: Vec<_> = self.relatorio.pontos.iter().collect();
        ordem.sort_by_key(|p| self.escolhido == Some(p.numero));
        for p in ordem {
            let (c, escolhido) = (ponto(p.posicao_px), self.escolhido == Some(p.numero));
            let cor = if escolhido { tema::DESTAQUE } else { tema::ATENCAO };
            pintor.circle_stroke(c, 6.0, Stroke::new(4.5, Color32::BLACK));
            pintor.circle_stroke(c, 6.0, Stroke::new(2.5, cor));
            let letra = egui::FontId::new(12.0, egui::FontFamily::Name("forte".into()));
            let texto = pintor.layout_no_wrap(p.numero.to_string(), letra, Color32::BLACK);
            let r = Rect::from_center_size(c + NUMERO + egui::vec2(texto.size().x / 2.0 - 4.0, 0.0), texto.size() + egui::vec2(8.0, 1.0));
            pintor.rect(r, 3.0, cor, Stroke::new(1.0, Color32::BLACK), egui::StrokeKind::Outside);
            pintor.galley(r.min + egui::vec2(4.0, 0.5), texto, Color32::BLACK);
        }
    }

    pub(super) fn painel_dos_erros(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let dentro = egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 7));
        Self::titulo(ui, "Relatório de erros", &pontos(self.relatorio.pontos.len()));
        if self.relatorio.pontos.is_empty() {
            dentro.show(ui, |ui| ui.label(egui::RichText::new("Carregue no sítio do erro, na imagem ou no mapa, e descreva-o aqui. \
                Pode continuar a arrastar e a ampliar.").color(tema::FRACO)));
            return;
        }
        Panel::bottom("exportar").frame(dentro).show(ui, |ui| {
            let largo = egui::vec2(ui.available_width(), 28.0);
            let b = egui::Button::new("Exportar relatório").fill(tema::ATIVO).min_size(largo);
            if ui.add(b).on_hover_text("Gravar todos os pontos num ficheiro .json").clicked() {
                self.escolher = Some(Tipo::Exportar);
            }
        });
        if let Some(n) = self.escolhido {
            Panel::bottom("ponto").frame(egui::Frame::new()).show(ui, |ui| self.ponto_escolhido(ui, n));
        }
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| dentro.show(ui, |ui| {
            let mut ir = None;
            for p in &self.relatorio.pontos {
                let descricao = p.descricao.split_whitespace().collect::<Vec<_>>().join(" ");
                let texto = match (p.tipo, descricao.as_str()) {
                    (t, "") => t.nome().to_string(),
                    (TipoDeErro::PorIndicar, d) => d.to_string(),
                    (t, d) => format!("{}: {d}", t.nome()),
                };
                let b = egui::Button::selectable(self.escolhido == Some(p.numero), format!("{}  {texto}", p.numero)).truncate().right_text("").min_size(egui::vec2(ui.available_width(), 26.0));
                if ui.add(b).clicked() {
                    ir = Some((p.numero, p.posicao_px));
                }
            }
            if let Some((n, em)) = ir {
                self.escolhido = Some(n);
                self.ir_para(em);
            }
        }));
    }

    /// Põe o ponto a meio do painel, com ampliação que chegue para se ver o erro.
    fn ir_para(&mut self, em: Ponto) {
        self.vista = Vista { centro: em, ampliacao: self.vista.ampliacao.max(1.0) };
    }

    fn ponto_escolhido(&mut self, ui: &mut egui::Ui, numero: u32) {
        let Some(p) = self.relatorio.pontos.iter_mut().find(|p| p.numero == numero) else { return };
        let (mut mudou, mut ir, mut apagar) = (false, false, false);
        Self::titulo(ui, &format!("Ponto {numero}"), "");
        egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                let r = ui.label("Tipo de erro");
                egui::ComboBox::from_id_salt("tipo-de-erro").selected_text(p.tipo.nome()).width(ui.available_width()).show_ui(ui, |ui| {
                    for t in TipoDeErro::TODOS {
                        mudou |= ui.selectable_value(&mut p.tipo, t, t.nome()).changed();
                    }
                }).response.labelled_by(r.id);
            });
            let nome = ui.label("Descrição");
            let r = ui.add(egui::TextEdit::multiline(&mut p.descricao).id_salt(numero).desired_rows(4).desired_width(f32::INFINITY)
                .hint_text("O que está mal e como devia ficar")).labelled_by(nome.id);
            mudou |= r.changed();
            if std::mem::take(&mut self.focar) {
                r.request_focus();
            }
            ui.label("Símbolos neste sítio");
            for s in p.simbolos_no_local.iter().take(4) {
                let texto = if s.distancia_mm == 0.0 { format!("{} {}", s.codigo, s.nome) } else { format!("{} {}, a {} mm", s.codigo, s.nome, decimal(s.distancia_mm, 1)) };
                ui.add(egui::Label::new(egui::RichText::new(texto).color(tema::FRACO)).truncate());
            }
            if p.simbolos_no_local.is_empty() {
                ui.label(egui::RichText::new("Nenhum").color(tema::FRACO));
            }
            ui.horizontal(|ui| {
                ir = ui.button("Ir para o ponto").clicked();
                apagar = ui.button("Apagar ponto").clicked();
            });
        });
        let em = p.posicao_px;
        self.relatorio.por_exportar |= mudou;
        if ir {
            self.ir_para(em);
        }
        if apagar {
            self.relatorio.apagar(numero);
            self.escolhido = None;
            self.aviso = format!("Ponto {numero} apagado.");
        }
    }
}

fn pontos(n: usize) -> String {
    if n == 1 { "1 ponto".into() } else { format!("{n} pontos") }
}
