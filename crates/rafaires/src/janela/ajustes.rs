//! Ajustar a imagem sem mexer no ficheiro: pô-la direita, corrigir as proporções, escolher a área a usar, medir a
//! resolução e juntá-la ao mapa por pares de pontos.

use mapcomposer_comum::ajuste::Ajuste;

use super::*;
use crate::alinhar::{por_pares, PorPares};
use crate::guardados::{self, Guardado, PROPORCOES};
use crate::relatorio::no_mapa;

/// Distância do rato a uma pega, em pontos do ecrã, para a agarrar.
const PEGA: f32 = 8.0;
/// Menor linha com que se mede ou endireita, em píxeis da imagem.
const LINHA_MINIMA: f64 = 20.0;
/// Abaixo disto, em graus, não vale a pena voltar a calcular os píxeis da imagem.
const DIREITA: f64 = 0.02;
const ANTERIORES: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Ferramenta {
    Endireitar,
    Medir,
    Pares,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Estado {
    ajuste: Ajuste,
    zona: Option<Caixa>,
    recortar: bool,
}

#[derive(Default)]
pub(super) struct Edicao {
    pub aberta: bool,
    /// O que fica de fora da zona não se mostra.
    pub recortar: bool,
    pub ferramenta: Option<Ferramenta>,
    /// A linha que se está a desenhar ou que se mediu, em píxeis da imagem.
    linha: Option<[Ponto; 2]>,
    /// O comprimento verdadeiro da linha medida.
    comprimento: f64,
    no_terreno: bool,
    /// Pontos já marcados na imagem (píxeis dela) e no mapa (unidades BASE); o par faz-se quando há um de cada lado.
    meio_par: [Option<Ponto>; 2],
    pares: Vec<[Ponto; 2]>,
    /// O lado ou o canto da zona que se está a arrastar.
    pega: Option<[i8; 2]>,
    anteriores: Vec<Estado>,
    /// Durante quantos desenhos se põe à vista a parte do painel da ferramenta ligada.
    a_vista: u8,
    /// O ajuste que se está a calcular.
    alvo: Option<Ajuste>,
    /// O que se está a escrever no painel, antes de o aplicar.
    escrito: Option<Ajuste>,
}

impl Edicao {
    /// Enquanto se puxa um lado da zona, vê-se a imagem toda.
    pub fn a_puxar(&self) -> bool {
        self.pega.is_some()
    }
}

/// O que um ajuste novo leva atrás.
#[derive(Default)]
pub(super) struct Seguinte {
    /// Sem ela, a zona acompanha a imagem.
    zona: Option<Option<Caixa>>,
    /// Sem ele, procura-se outra vez.
    encaixe: Option<Encaixe>,
}

/// Os oito sítios por onde se pode puxar uma zona.
fn pegas(z: Rect) -> impl Iterator<Item = ([i8; 2], Pos2)> {
    (0..9).filter(|i| *i != 4).map(move |i| {
        let l = [i % 3 - 1, i / 3 - 1];
        (l.map(|v| v as i8), z.center() + egui::vec2(l[0] as f32 * z.width() / 2.0, l[1] as f32 * z.height() / 2.0))
    })
}

/// A zona com um lado ou um canto levado até este ponto, sem a virar ao contrário.
fn puxar(z: Caixa, [x, y]: [i8; 2], ate: Ponto) -> Caixa {
    let mut c = z.0;
    for (e, lado) in [x, y].into_iter().enumerate() {
        match lado {
            -1 => c[e] = ate[e].round().min(c[e + 2] - ZONA_MINIMA),
            1 => c[e + 2] = ate[e].round().max(c[e] + ZONA_MINIMA),
            _ => {}
        }
    }
    Caixa(c)
}

fn campo<'a>(valor: &'a mut f64, limites: std::ops::RangeInclusive<f64>, unidade: &'static str, casas: usize) -> egui::DragValue<'a> {
    egui::DragValue::new(valor).range(limites).suffix(unidade).max_decimals(casas).custom_formatter(move |v, _| decimal(v, casas))
        .custom_parser(move |t| t.trim().trim_end_matches(unidade.trim()).trim().replace(',', ".").parse().ok())
}

fn nota(ui: &mut egui::Ui, texto: &str) {
    ui.label(egui::RichText::new(texto).color(tema::FRACO));
}

impl Janela {
    /// A imagem pode ajustar-se: está aberta, nada a está a usar e não há erros assinalados, que ficariam no sítio errado.
    fn pode_ajustar(&self) -> bool {
        self.imagem.is_some() && self.livre() && self.relatorio.pontos.is_empty()
    }

    pub(super) fn trocar_edicao(&mut self) {
        let abrir = !self.edicao.aberta;
        self.largar_ferramenta();
        self.edicao.aberta = abrir;
        if abrir {
            (self.a_assinalar, self.revisao) = (false, None);
        }
    }

    pub(super) fn largar_ferramenta(&mut self) {
        let e = &mut self.edicao;
        (e.ferramenta, e.linha, e.meio_par, e.pega) = (None, None, [None; 2], None);
    }

    fn escolher_ferramenta(&mut self, f: Ferramenta) {
        let ligar = self.edicao.ferramenta != Some(f);
        self.largar_ferramenta();
        if ligar {
            (self.edicao.ferramenta, self.edicao.a_vista) = (Some(f), 3);
            (self.a_selecionar, self.ancora) = (false, None);
            if f == Ferramenta::Pares {
                (self.modo, self.camadas) = (Modo::LadoALado, [true; 2]);
            }
        }
    }

    /// O ajuste da imagem, ou o que se está a calcular para ela.
    fn ajuste(&self) -> Ajuste {
        self.edicao.alvo.or(self.imagem.as_ref().map(|i| i.ajuste)).unwrap_or_default()
    }

    fn estado_da_edicao(&self) -> Estado {
        Estado { ajuste: self.ajuste(), zona: self.zona_com(self.ajuste()), recortar: self.edicao.recortar }
    }

    /// Antes de mudar alguma coisa, guarda como estava, para se poder anular.
    pub(super) fn lembrar(&mut self) {
        let e = self.estado_da_edicao();
        if self.edicao.anteriores.last() != Some(&e) {
            self.edicao.anteriores.push(e);
            if self.edicao.anteriores.len() > ANTERIORES {
                self.edicao.anteriores.remove(0);
            }
        }
    }

    /// Onde fica a zona na imagem com outro ajuste.
    fn zona_com(&self, a: Ajuste) -> Option<Caixa> {
        let (i, z) = (self.imagem.as_ref()?, self.zona?);
        if a == i.ajuste {
            return Some(z);
        }
        let original = i.lados_da_original();
        let [l, h] = a.tamanho(original).map(|v| v as f64);
        let c = i.ajuste.levar_caixa(&a, z, original).0;
        let c = [c[0].clamp(0.0, l), c[1].clamp(0.0, h), c[2].clamp(0.0, l), c[3].clamp(0.0, h)].map(f64::round);
        (c[2] - c[0] >= ZONA_MINIMA && c[3] - c[1] >= ZONA_MINIMA).then_some(Caixa(c))
    }

    /// Calcula a imagem com outro ajuste, noutro fio.
    fn ajustar(&mut self, ctx: &egui::Context, a: Ajuste, seguinte: Seguinte) {
        let Some(i) = self.imagem.clone().filter(|_| self.pode_ajustar() && a != self.ajuste()) else { return };
        self.edicao.alvo = Some(a);
        self.aviso = "A ajustar a imagem".into();
        self.trabalhar(ctx, move || Chegada::Ajustada(Box::new(i.com_ajuste(a)), seguinte));
    }

    /// Aplica um ajuste que a pessoa pediu.
    fn mudar_ajuste(&mut self, ctx: &egui::Context, a: Ajuste) {
        if a != self.ajuste() {
            self.lembrar();
            self.ajustar(ctx, a, Seguinte::default());
        }
    }

    pub(super) fn receber_ajustada(&mut self, ctx: &egui::Context, nova: ImagemAberta, s: Seguinte) {
        // Pode já haver outra imagem, ou outro ajuste a caminho.
        if self.edicao.alvo != Some(nova.ajuste) || self.imagem.as_ref().is_none_or(|i| i.caminho != nova.caminho) {
            return;
        }
        self.edicao.alvo = None;
        let antiga = self.imagem.clone().unwrap();
        let zona = s.zona.unwrap_or_else(|| self.zona_com(nova.ajuste));
        self.edicao.recortar &= zona.is_some();
        // O mapa fica no mesmo sítio da imagem enquanto não se procura outra vez.
        let no_meio = |e: &Encaixe, m: &MapaAberto| [0, 1].map(|i| m.caixa.centro()[i] * e.escala() + e.desvio[i]);
        if let (Some(m), None) = (&self.mapa, s.encaixe) {
            let (antes, original) = (no_meio(&self.encaixe, m), antiga.lados_da_original());
            let depois = nova.ajuste.para_ajustada(antiga.ajuste.para_original(antes, original), original);
            self.encaixe.desvio = [0, 1].map(|e| self.encaixe.desvio[e] + depois[e] - antes[e]);
        }
        let n = &nova.niveis[0];
        self.aviso = format!("Imagem ajustada: {} x {} px. O ficheiro original não mudou.", n.largura, n.altura);
        self.zona = zona;
        self.edicao.linha = None;
        self.edicao.meio_par = [None; 2];
        self.edicao.pares.clear();
        self.largar_relatorio();
        self.imagem = Some(Arc::new(nova));
        self.recuperar_rascunho();
        self.vez += 1;
        self.enquadrar = true;
        match s.encaixe {
            Some(e) => self.encaixe = e,
            None => self.acertar(ctx),
        }
        self.guardar_ajustes();
    }

    /// Começa uma imagem acabada de abrir, com o que estava guardado dela.
    pub(super) fn retomar_ajustes(&mut self) {
        self.edicao = Edicao { aberta: self.edicao.aberta, ..Edicao::default() };
        let Some(g) = self.imagem.as_ref().and_then(|i| i.guardado) else { return };
        self.usada = g.ppp;
        self.zona = g.recorte_px.and_then(|r| self.na_imagem(Caixa(r))).filter(|z| z.0[2] - z.0[0] >= ZONA_MINIMA && z.0[3] - z.0[1] >= ZONA_MINIMA);
        self.edicao.recortar = self.zona.is_some();
        if let Some(ppp) = g.ppp {
            self.encaixe.ppp = ppp;
        }
        self.aviso += ". Retomou-se o que tinha ajustado nesta imagem; para o desfazer, use o botão \"Ajustar\".";
    }

    pub(super) fn guardar_ajustes(&mut self) {
        let (Some(pasta), Some(i)) = (&self.ajustes, &self.imagem) else { return };
        let g = Guardado::novo(i.ajuste, self.zona.filter(|_| self.edicao.recortar).map(|z| z.0), self.usada.filter(|p| Some(*p) != i.ppp));
        if let Err(e) = guardados::guardar(pasta, &i.caminho, &g) {
            self.aviso = format!("Os ajustes não ficaram guardados: {e}");
        }
    }

    pub(super) fn anular(&mut self, ctx: &egui::Context) {
        let Some(e) = self.edicao.anteriores.last().copied().filter(|_| self.pode_ajustar()) else { return };
        self.edicao.anteriores.pop();
        self.repor(ctx, e);
    }

    fn repor(&mut self, ctx: &egui::Context, e: Estado) {
        self.edicao.recortar = e.recortar;
        if e.ajuste == self.ajuste() {
            (self.zona, self.enquadrar) = (e.zona, true);
            self.aviso = "Alteração anulada.".into();
            self.guardar_ajustes();
        } else {
            self.ajustar(ctx, e.ajuste, Seguinte { zona: Some(e.zona), encaixe: None });
        }
    }

    /// As pegas da zona estão à vista e podem puxar-se.
    pub(super) fn com_pegas(&self) -> bool {
        self.zona.is_some() && !self.a_selecionar && !self.a_assinalar && self.edicao.ferramenta.is_none() && self.imagem.is_some() && self.livre()
    }

    /// O rato na tela, antes de servir para arrastar o mapa. Devolve se ficou tratado.
    pub(super) fn rato_da_edicao(&mut self, ui: &egui::Ui, r: &egui::Response, camadas: &std::ops::Range<usize>, para_mapa: impl Fn(Pos2) -> Ponto, para_ecra: impl Fn(Ponto) -> Pos2) -> bool {
        let onde = r.interact_pointer_pos();
        match self.edicao.ferramenta {
            Some(Ferramenta::Pares) => {
                if let Some(p) = onde.filter(|_| r.clicked()) {
                    self.marcar_par(para_mapa(p), camadas.start);
                } else if r.hovered() && !r.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                }
                return !r.dragged(); // a arrastar, o mapa anda
            }
            Some(f) => {
                if r.drag_started() {
                    self.edicao.linha = ui.input(|i| i.pointer.press_origin()).map(|p| [para_mapa(p); 2]);
                }
                if let (Some(l), Some(p), true) = (&mut self.edicao.linha, onde, r.dragged()) {
                    l[1] = para_mapa(p);
                }
                if r.drag_stopped() {
                    self.acabar_linha(ui.ctx(), f);
                }
                if r.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                }
                return true;
            }
            None => {}
        }
        if !self.com_pegas() {
            self.edicao.pega = None;
            return false;
        }
        let z = self.zona.unwrap().0;
        let no_ecra = Rect::from_min_max(para_ecra([z[0], z[1]]), para_ecra([z[2], z[3]]));
        let perto = |p: Pos2| pegas(no_ecra).map(|(l, c)| (c.distance(p), l)).filter(|(d, _)| *d <= PEGA).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, l)| l);
        if r.drag_started() {
            self.edicao.pega = ui.input(|i| i.pointer.press_origin()).and_then(perto);
            if self.edicao.pega.is_some() {
                self.lembrar();
            }
        }
        if let Some(l) = self.edicao.pega.or(r.hover_pos().and_then(perto)) {
            ui.ctx().set_cursor_icon(match l {
                [0, _] => egui::CursorIcon::ResizeVertical,
                [_, 0] => egui::CursorIcon::ResizeHorizontal,
                [x, y] if x == y => egui::CursorIcon::ResizeNwSe,
                _ => egui::CursorIcon::ResizeNeSw,
            });
        }
        let Some(l) = self.edicao.pega else { return false };
        if let Some(p) = onde {
            self.zona = self.na_imagem(puxar(Caixa(z), l, para_mapa(p)));
        }
        if r.drag_stopped() {
            self.edicao.pega = None;
            self.guardar_ajustes();
        }
        true
    }

    fn acabar_linha(&mut self, ctx: &egui::Context, f: Ferramenta) {
        let Some([a, b]) = self.edicao.linha else { return };
        if (b[0] - a[0]).hypot(b[1] - a[1]) < LINHA_MINIMA {
            self.edicao.linha = None;
            self.aviso = "A linha é demasiado curta. Quanto mais comprida, mais certo fica.".into();
        } else if f == Ferramenta::Medir {
            self.edicao.a_vista = 3; // a parte cresce, com o campo da distância
        } else if f == Ferramenta::Endireitar {
            self.largar_ferramenta();
            let a = self.ajuste().endireitar(a, b);
            self.mudar_ajuste(ctx, a);
        }
    }

    /// Um clique na imagem (camada 0) ou no mapa (camada 1).
    fn marcar_par(&mut self, em: Ponto, camada: usize) {
        let e = &mut self.edicao;
        e.meio_par[camada] = Some(if camada == 0 { em } else { no_mapa(em, self.encaixe) });
        if let [Some(i), Some(m)] = e.meio_par {
            e.pares.push([i, m]);
            e.a_vista = 3;
            e.meio_par = [None; 2];
        }
    }

    /// Junta a imagem ao mapa pelos pares de pontos: põe-na direita, se for preciso, e acerta a resolução e o desvio.
    fn alinhar_pelos_pares(&mut self, ctx: &egui::Context, r: PorPares) {
        let Some(i) = self.imagem.clone() else { return };
        let (atual, original) = (self.ajuste(), i.lados_da_original());
        self.usada = Some((r.ppp * 10.0).round() / 10.0);
        self.vez += 1;
        self.largar_ferramenta();
        if r.angulo.abs() < DIREITA {
            self.encaixe = r.encaixe(r.centro_na_imagem());
            self.edicao.pares.clear();
            self.guardar_ajustes();
        } else {
            self.lembrar();
            let novo = Ajuste { angulo: atual.angulo - r.angulo, ..atual }.normal();
            let centro = novo.para_ajustada(atual.para_original(r.centro_na_imagem(), original), original);
            self.ajustar(ctx, novo, Seguinte { zona: None, encaixe: Some(r.encaixe(centro)) });
        }
        self.aviso = format!("Imagem alinhada com o mapa: {} ppp, rodada {}°.", decimal(r.ppp, 1), decimal(-r.angulo, 2));
    }

    /// Pontos por polegada, se a linha medida tiver o comprimento que se escreveu.
    fn ppp_da_linha(&self) -> Option<f64> {
        let [a, b] = self.edicao.linha?;
        let mm = if self.edicao.no_terreno { self.edicao.comprimento * 1000.0 / self.definicoes.escala as f64 } else { self.edicao.comprimento };
        Some((b[0] - a[0]).hypot(b[1] - a[1]) / mm * 25.4).filter(|p| p.is_finite() && RESOLUCOES.contains(p))
    }

    /// A linha, os pares de pontos e as pegas da zona, por cima da tela.
    pub(super) fn desenhar_edicao(&self, pintor: &egui::Painter, camadas: &std::ops::Range<usize>, ponto: impl Fn(Ponto) -> Pos2) {
        let e = &self.edicao;
        if let Some(l) = e.linha.filter(|_| camadas.contains(&0)) {
            let l = l.map(&ponto);
            pintor.line_segment(l, Stroke::new(4.0, Color32::BLACK));
            pintor.line_segment(l, Stroke::new(2.0, tema::DESTAQUE));
            l.iter().for_each(|p| { pintor.circle(*p, 3.5, tema::DESTAQUE, Stroke::new(1.0, Color32::BLACK)); });
        }
        if e.ferramenta == Some(Ferramenta::Pares) {
            let k = self.encaixe.escala();
            let do_lado = |i: Ponto, m: Ponto| ponto(if camadas.start == 0 { i } else { [0, 1].map(|e| m[e] * k + self.encaixe.desvio[e] + 0.5) });
            let marca = |c: Pos2, texto: String| {
                pintor.circle_stroke(c, 5.0, Stroke::new(4.0, Color32::BLACK));
                pintor.circle_stroke(c, 5.0, Stroke::new(2.0, tema::DESTAQUE));
                let letra = egui::FontId::new(13.0, egui::FontFamily::Name("forte".into()));
                let t = pintor.layout_no_wrap(texto, letra, Color32::BLACK);
                let r = Rect::from_min_size(c + egui::vec2(8.0, -20.0), t.size() + egui::vec2(6.0, 1.0));
                pintor.rect_filled(r, 2.0, tema::DESTAQUE);
                pintor.galley(r.min + egui::vec2(3.0, 0.5), t, Color32::BLACK);
            };
            e.pares.iter().enumerate().for_each(|(n, [i, m])| marca(do_lado(*i, *m), (n + 1).to_string()));
            if let Some(p) = e.meio_par[camadas.start] {
                marca(do_lado(p, p), (e.pares.len() + 1).to_string());
            }
        }
        if let Some(z) = self.zona.filter(|_| self.com_pegas()) {
            let z = Rect::from_min_max(ponto([z.0[0], z.0[1]]), ponto([z.0[2], z.0[3]]));
            pegas(z).for_each(|(_, c)| {
                pintor.rect(Rect::from_center_size(c, Vec2::splat(8.0)), 0.0, Color32::WHITE, Stroke::new(1.5, Color32::BLACK), egui::StrokeKind::Middle);
            });
        }
    }

    pub(super) fn painel_dos_ajustes(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let dentro = egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 7));
        let pode = self.pode_ajustar();
        Self::titulo(ui, "Ajustar imagem", "");
        Panel::bottom("acabar-ajustes").frame(dentro).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                if ui.add_enabled(pode && !self.edicao.anteriores.is_empty(), egui::Button::new("Anular")).on_hover_text("Desfazer a última alteração (Ctrl+Z)").clicked() {
                    self.anular(ui.ctx());
                }
                let original = Estado { ajuste: Ajuste::default(), zona: None, recortar: false };
                if ui.add_enabled(pode && self.estado_da_edicao() != original, egui::Button::new("Repor a original")).on_hover_text("Tirar todos os ajustes e a área escolhida").clicked() {
                    self.lembrar();
                    self.largar_ferramenta();
                    self.repor(ui.ctx(), original);
                }
            });
            if ui.add(egui::Button::new("Acabar").fill(tema::ATIVO).min_size(egui::vec2(ui.available_width(), 28.0))).clicked() {
                self.trocar_edicao();
            }
        });
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let parte = |ui: &mut egui::Ui, titulo: &str, ativa: bool, conteudo: &mut dyn FnMut(&mut egui::Ui)| {
                Self::titulo(ui, titulo, "");
                dentro.show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.add_enabled_ui(ativa, |ui| conteudo(ui));
                }).response
            };
            dentro.show(ui, |ui| {
                nota(ui, "O ficheiro da imagem nunca muda. Os ajustes ficam guardados neste computador e voltam quando a abrir outra vez.");
                if !self.relatorio.pontos.is_empty() {
                    ui.colored_label(tema::ATENCAO, "Há erros assinalados nesta imagem, que ficariam fora do sítio. Exporte e feche o relatório antes de a ajustar.");
                }
            });
            parte(ui, "Rodar e corrigir proporções", pode, &mut |ui| self.parte_da_rotacao(ui));
            parte(ui, "Área a usar", self.livre(), &mut |ui| self.parte_da_area(ui));
            let medida = parte(ui, "Medir a resolução", self.livre(), &mut |ui| self.parte_da_medida(ui));
            let pares = parte(ui, "Alinhar com o mapa", pode && self.mapa.is_some(), &mut |ui| self.parte_dos_pares(ui));
            if self.edicao.a_vista > 0 {
                self.edicao.a_vista -= 1;
                match self.edicao.ferramenta {
                    Some(Ferramenta::Medir) => medida.scroll_to_me(None),
                    Some(Ferramenta::Pares) => pares.scroll_to_me(None),
                    _ => {}
                }
                ui.ctx().request_repaint();
            }
        });
    }

    fn ferramenta(&mut self, ui: &mut egui::Ui, f: Ferramenta, nome: &str, ajuda: &str) -> bool {
        let ligada = self.edicao.ferramenta == Some(f);
        if ui.add(egui::Button::new(nome).selected(ligada)).clicked() {
            self.escolher_ferramenta(f);
        }
        if ligada {
            ui.colored_label(tema::DESTAQUE, ajuda);
        }
        ligada
    }

    fn parte_da_rotacao(&mut self, ui: &mut egui::Ui) {
        let atual = self.ajuste();
        ui.horizontal_wrapped(|ui| {
            for (nome, quartos) in [("Rodar à esquerda", 3), ("Rodar à direita", 1)] {
                if ui.button(nome).clicked() {
                    // O quarto de volta faz-se antes de esticar, por isso a proporção inverte-se.
                    self.mudar_ajuste(ui.ctx(), Ajuste { quartos: (atual.quartos + quartos) % 4, proporcao: 1.0 / atual.proporcao, ..atual });
                }
            }
        });
        self.ferramenta(ui, Ferramenta::Endireitar, "Endireitar por uma linha",
            "Arraste ao longo de uma linha que devia estar ao alto ou ao baixo, como uma linha de norte ou a moldura.");
        let mut a = self.edicao.escrito.unwrap_or(atual);
        let (mut mudou, mut a_mexer) = (false, false);
        egui::Grid::new("rotacao").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            let mut linha = |nome: &str, ajuda: &str, campo: egui::DragValue| {
                let e = ui.label(nome).on_hover_text(ajuda);
                let r = ui.add(campo).on_hover_text(ajuda).labelled_by(e.id);
                mudou |= r.changed();
                a_mexer |= r.dragged() || r.has_focus();
                ui.end_row();
            };
            linha("Ângulo", "Positivo roda no sentido dos ponteiros do relógio", campo(&mut a.angulo, -45.0..=45.0, "°", 2).speed(0.02));
            let mut p = a.proporcao * 100.0;
            linha("Largura / altura", "100 % é a proporção do ficheiro; 102 % alarga a imagem 2 %",
                campo(&mut p, PROPORCOES.start() * 100.0..=PROPORCOES.end() * 100.0, " %", 1).speed(0.05));
            if (p - a.proporcao * 100.0).abs() > 1e-9 {
                a.proporcao = p / 100.0;
            }
        });
        if mudou {
            self.edicao.escrito = Some(a);
        }
        // Só se calcula quando a pessoa acaba de escrever ou de arrastar.
        if let (false, Some(a)) = (a_mexer, self.edicao.escrito) {
            self.edicao.escrito = None;
            self.mudar_ajuste(ui.ctx(), a);
        }
        if !atual.exato() {
            nota(ui, "Rodar em ângulo ou esticar volta a calcular os píxeis: as linhas ficam um pouco menos nítidas.");
        }
    }

    fn parte_da_area(&mut self, ui: &mut egui::Ui) {
        let Some(i) = self.imagem.clone() else { return };
        let Some(z) = self.zona else {
            nota(ui, "Usa-se a imagem inteira.");
            if ui.add(egui::Button::new("Desenhar a área").selected(self.a_selecionar)).clicked() {
                self.largar_ferramenta();
                self.a_selecionar = !self.a_selecionar;
            }
            return;
        };
        let limite = [i.niveis[0].largura as f64, i.niveis[0].altura as f64];
        let mut c = z.0;
        let mut comecou = false;
        egui::Grid::new("area").num_columns(4).spacing([8.0, 6.0]).show(ui, |ui| {
            let mut linha = |ui: &mut egui::Ui, nome: &str, valor: &mut f64, limites: std::ops::RangeInclusive<f64>| {
                let e = ui.label(nome);
                let r = ui.add(campo(valor, limites, " px", 0)).labelled_by(e.id);
                comecou |= r.drag_started() || r.gained_focus();
            };
            let [mut l, mut a] = [c[2] - c[0], c[3] - c[1]];
            linha(ui, "Esquerda", &mut c[0], 0.0..=limite[0] - ZONA_MINIMA);
            linha(ui, "Cima", &mut c[1], 0.0..=limite[1] - ZONA_MINIMA);
            ui.end_row();
            linha(ui, "Largura", &mut l, ZONA_MINIMA..=limite[0]);
            linha(ui, "Altura", &mut a, ZONA_MINIMA..=limite[1]);
            // Junto à margem, a área encurta em vez de sair da imagem.
            (c[2], c[3]) = ((c[0].round() + l.round()).min(limite[0]), (c[1].round() + a.round()).min(limite[1]));
        });
        if comecou {
            self.lembrar();
        }
        let c = Caixa(c.map(f64::round));
        if c != z && c.0[2] - c.0[0] >= ZONA_MINIMA && c.0[3] - c.0[1] >= ZONA_MINIMA {
            self.zona = Some(c);
            self.guardar_ajustes();
        }
        if let Some(ppp) = self.usada.or(i.ppp) {
            nota(ui, &tamanho([c.0[2] - c.0[0], c.0[3] - c.0[1]], ppp, self.definicoes.escala));
        }
        nota(ui, "Também pode puxar os lados e os cantos da área na imagem.");
        let mut esconder = self.edicao.recortar;
        if ui.checkbox(&mut esconder, "Esconder o que fica de fora").on_hover_text("Mostra só esta parte. Nada se apaga: tire o visto para voltar a ver tudo.").changed() {
            self.lembrar();
            self.edicao.recortar = esconder;
            self.enquadrar = true;
            self.guardar_ajustes();
        }
        if ui.button("Usar a imagem inteira").clicked() {
            self.lembrar();
            self.largar_zona();
        }
    }

    fn parte_da_medida(&mut self, ui: &mut egui::Ui) {
        nota(ui, "Para quando a imagem não diz a resolução, ou diz uma errada.");
        let ligada = self.ferramenta(ui, Ferramenta::Medir, "Medir uma distância",
            "Arraste entre dois pontos de que saiba a distância, como as pontas da escala gráfica ou duas linhas de norte.");
        let (Some([a, b]), true) = (self.edicao.linha, ligada) else { return };
        let px = (b[0] - a[0]).hypot(b[1] - a[1]);
        if let Some(ppp) = self.usada.or(self.imagem.as_ref().and_then(|i| i.ppp)) {
            let mm = px / ppp * 25.4;
            nota(ui, &format!("Com {} ppp, a linha tem {} mm no papel e {} m no terreno (1:{}).", decimal(ppp, 1), decimal(mm, 1),
                decimal(mm * self.definicoes.escala as f64 / 1000.0, 0), self.definicoes.escala));
        }
        egui::Grid::new("medida").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Medida em");
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.edicao.no_terreno, false, "mm no papel");
                ui.radio_value(&mut self.edicao.no_terreno, true, "m no terreno");
            });
            ui.end_row();
            if self.edicao.no_terreno {
                pasta::campos_do_tipo(ui, &mut self.definicoes);
            }
            let e = ui.label("Distância certa");
            ui.add(campo(&mut self.edicao.comprimento, 0.0..=100_000.0, if self.edicao.no_terreno { " m" } else { " mm" }, 1).speed(0.1)).labelled_by(e.id);
            ui.end_row();
        });
        let ppp = self.ppp_da_linha();
        let texto = ppp.map_or("Usar esta medida".into(), |p| format!("Usar {} ppp", decimal(p, 1)));
        if ui.add_enabled(ppp.is_some(), egui::Button::new(texto)).clicked() {
            let ppp = (ppp.unwrap() * 10.0).round() / 10.0;
            self.usada = Some(ppp);
            if self.mapa.is_none() {
                self.encaixe.ppp = ppp;
            }
            self.largar_ferramenta();
            self.guardar_ajustes();
            let c = self.papel().0;
            self.aviso = format!("Resolução: {} ppp. A imagem tem {}.", decimal(ppp, 1), tamanho([c[2] - c[0], c[3] - c[1]], ppp, self.definicoes.escala));
        } else if ppp.is_none() && self.edicao.comprimento > 0.0 {
            ui.colored_label(tema::ATENCAO, format!("Com esta distância, a resolução ficava fora do possível ({} a {} ppp).", RESOLUCOES.start(), RESOLUCOES.end()));
        }
    }

    fn parte_dos_pares(&mut self, ui: &mut egui::Ui) {
        if self.mapa.is_none() {
            nota(ui, "Abra um mapa para o juntar à imagem.");
            return;
        }
        let ligada = self.ferramenta(ui, Ferramenta::Pares, "Alinhar por pontos",
            "Carregue no mesmo sítio na imagem e no mapa. Repita noutro sítio, longe do primeiro; com três ou mais, vê-se se há algum mal posto.");
        if !ligada {
            return;
        }
        let n = self.edicao.pares.len();
        ui.label(match self.edicao.meio_par {
            [Some(_), _] => format!("Ponto {}: falta marcá-lo no mapa.", n + 1),
            [_, Some(_)] => format!("Ponto {}: falta marcá-lo na imagem.", n + 1),
            _ => format!("{n} de 2 pontos, no mínimo."),
        });
        let r = por_pares(&self.edicao.pares);
        if let Some(r) = r.filter(|_| n > 2) {
            ui.label(format!("O ponto pior fica a {} mm do sítio, no papel.", decimal(r.erro / r.ppp * 25.4, 1)));
        } else if n >= 2 && r.is_none() {
            ui.colored_label(tema::ATENCAO, "Estes pontos não dão uma resolução possível. Limpe-os e marque-os outra vez.");
        }
        ui.horizontal(|ui| {
            if let (true, Some(r)) = (ui.add_enabled(r.is_some(), egui::Button::new("Alinhar").fill(tema::ATIVO)).clicked(), r) {
                self.alinhar_pelos_pares(ui.ctx(), r);
            }
            if ui.add_enabled(n > 0 || self.edicao.meio_par != [None; 2], egui::Button::new("Limpar pontos")).clicked() {
                self.edicao.pares.clear();
                self.edicao.meio_par = [None; 2];
            }
        });
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn puxar_um_lado_nao_mexe_nos_outros_nem_vira_a_zona() {
        let z = Caixa([100.0, 100.0, 400.0, 300.0]);
        assert_eq!(puxar(z, [1, 0], [500.4, 7.0]).0, [100.0, 100.0, 500.0, 300.0]);
        assert_eq!(puxar(z, [-1, -1], [50.0, 60.0]).0, [50.0, 60.0, 400.0, 300.0]);
        assert_eq!(puxar(z, [-1, 0], [900.0, 0.0]).0, [400.0 - ZONA_MINIMA, 100.0, 400.0, 300.0]);
        assert_eq!(puxar(z, [0, 1], [0.0, 0.0]).0, [100.0, 100.0, 400.0, 100.0 + ZONA_MINIMA]);
    }

    use egui_kittest::kittest::{NodeT, Queryable};

    use super::super::testes::{abrir_dados, arrastar, clicar_em, com_imagem_e, esperar, harness, H};

    fn j(h: &H) -> &Janela {
        h.state().as_ref().unwrap()
    }

    fn com_edicao() -> H {
        let mut h = harness();
        com_imagem_e(&mut h, Some(254.0), None);
        h.key_press(Key::A);
        h.run_steps(3);
        assert!(j(&h).edicao.aberta && h.query_by_label("Camadas").is_none());
        h
    }

    /// Um sítio da imagem, no ecrã.
    fn no_ecra(h: &H, p: Ponto) -> Pos2 {
        let j = j(h);
        let e = j.vista.para_ecra(p, j.painel);
        h.get_by_role_and_label(egui::accesskit::Role::Image, "Imagem").rect().min + egui::vec2(e[0] as f32, e[1] as f32)
    }

    fn lados(h: &H) -> [usize; 2] {
        let n = &j(h).imagem.as_ref().unwrap().niveis[0];
        [n.largura, n.altura]
    }

    #[test]
    fn a_imagem_roda_leva_a_zona_e_volta_atras() {
        let mut h = com_edicao();
        h.state_mut().as_mut().unwrap().zona = Some(Caixa([100.0, 200.0, 400.0, 300.0]));
        h.run_steps(2);
        h.get_by_label("Rodar à direita").click();
        esperar(&mut h);
        assert_eq!((lados(&h), j(&h).zona), ([800, 1000], Some(Caixa([500.0, 100.0, 600.0, 400.0]))));
        // Dois cliques seguidos, sem esperar pelo primeiro, contam os dois.
        h.get_by_label("Rodar à direita").click();
        h.step();
        h.get_by_label("Rodar à direita").click();
        esperar(&mut h);
        assert_eq!((lados(&h), j(&h).imagem.as_ref().unwrap().ajuste.quartos), ([800, 1000], 3));
        for _ in 0..3 {
            h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
            esperar(&mut h);
        }
        assert_eq!((lados(&h), j(&h).zona), ([1000, 800], Some(Caixa([100.0, 200.0, 400.0, 300.0]))));
        assert!(j(&h).imagem.as_ref().unwrap().original.is_none() && h.get_by_label("Anular").accesskit_node().is_disabled());
    }

    #[test]
    fn endireita_se_por_uma_linha() {
        let mut h = com_edicao();
        h.get_by_label("Endireitar por uma linha").click();
        h.run_steps(2);
        let (a, b) = (no_ecra(&h, [100.0, 100.0]), no_ecra(&h, [900.0, 142.0]));
        arrastar(&mut h, a, b);
        esperar(&mut h);
        let angulo = j(&h).imagem.as_ref().unwrap().ajuste.angulo;
        assert!((angulo + 3.0).abs() < 0.3 && lados(&h)[0] > 1000, "{angulo}");
        // O que se converte leva o mesmo ajuste.
        assert!(j(&h).edicao.ferramenta.is_none());
        h.get_by_label("Repor a original").click();
        esperar(&mut h);
        assert_eq!(lados(&h), [1000, 800]);
    }

    #[test]
    fn a_area_puxa_se_pelos_cantos_e_esconde_o_resto() {
        let mut h = com_edicao();
        h.state_mut().as_mut().unwrap().zona = Some(Caixa([200.0, 200.0, 600.0, 500.0]));
        h.run_steps(2);
        let (a, b) = (no_ecra(&h, [600.0, 500.0]), no_ecra(&h, [800.0, 700.0]));
        arrastar(&mut h, a, b);
        let z = j(&h).zona.unwrap().0;
        assert!(z[..2] == [200.0, 200.0] && (z[2] - 800.0).abs() < 4.0 && (z[3] - 700.0).abs() < 4.0, "{z:?}");
        h.get_by_label("60 x 50 mm no papel, 240 x 200 m no terreno");
        h.get_by_label("Esconder o que fica de fora").click();
        h.run_steps(3);
        assert_eq!(j(&h).papel().0, z);
        assert_eq!(lados(&h), [1000, 800], "nada se apaga");
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        assert_eq!(j(&h).papel().0, [0.0, 0.0, 1000.0, 800.0]);
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        assert_eq!(j(&h).zona.unwrap().0, [200.0, 200.0, 600.0, 500.0]);
    }

    #[test]
    fn uma_distancia_conhecida_da_a_resolucao() {
        let mut h = com_edicao();
        h.get_by_label("Medir uma distância").click();
        h.run_steps(2);
        let (a, b) = (no_ecra(&h, [100.0, 400.0]), no_ecra(&h, [900.0, 400.0]));
        arrastar(&mut h, a, b);
        h.get_by_label_contains("a linha tem 80,");
        // 800 píxeis que deviam ter 40 mm são 508 ppp; a 1:4000, 40 mm são 160 m.
        for (no_terreno, comprimento) in [(false, 40.0), (true, 160.0)] {
            let e = &mut h.state_mut().as_mut().unwrap().edicao;
            (e.no_terreno, e.comprimento) = (no_terreno, comprimento);
            let ppp = j(&h).ppp_da_linha().unwrap();
            assert!((ppp - 508.0).abs() < 3.0, "{ppp}");
        }
        h.state_mut().as_mut().unwrap().edicao.a_vista = 3;
        h.run_steps(20);
        h.get_by_label_contains("Usar 50").click();
        h.run_steps(3);
        let ppp = j(&h).usada.unwrap();
        h.state_mut().as_mut().unwrap().pedir_opcoes();
        assert!((ppp - 508.0).abs() < 3.0 && j(&h).definicoes.ppp == ppp);
        h.state_mut().as_mut().unwrap().edicao.comprimento = 0.0;
        assert!(j(&h).ppp_da_linha().is_none());
    }

    #[test]
    fn a_imagem_junta_se_ao_mapa_por_pares_de_pontos() {
        let mut h = com_edicao();
        h.set_size(egui::vec2(1200.0, 900.0));
        abrir_dados(&mut h, "p.omap", crate::abrir::testes::MAPA.as_bytes());
        h.get_by_label("Alinhar por pontos").click();
        h.run_steps(2);
        clicar_em(&mut h, "Imagem", egui::vec2(-60.0, -50.0));
        h.get_by_label("Ponto 1: falta marcá-lo no mapa.");
        clicar_em(&mut h, "Mapa", egui::vec2(-60.0, -50.0));
        assert_eq!((j(&h).edicao.pares.len(), j(&h).edicao.meio_par), (1, [None; 2]));
        // A imagem tem os mesmos sítios rodados 2 graus e com o dobro da resolução do mapa a 300 ppp.
        let (s, c) = 2f64.to_radians().sin_cos();
        let par = |m: Ponto| [[300.0 + m[0] * c - m[1] * s, 200.0 + m[0] * s + m[1] * c], m];
        let pares = [[0.0, 0.0], [200.0, 0.0], [50.0, 180.0]].map(par);
        let e = &mut h.state_mut().as_mut().unwrap().edicao;
        (e.pares, e.a_vista) = (pares.to_vec(), 3);
        h.run_steps(20);
        h.get_by_label("Alinhar").click();
        esperar(&mut h);
        let j = j(&h);
        let i = j.imagem.as_ref().unwrap();
        assert!((i.ajuste.angulo + 2.0).abs() < 1e-6 && (j.encaixe.ppp - 600.0).abs() < 1e-6 && j.usada == Some(600.0), "{:?} {:?}", i.ajuste, j.encaixe);
        // Cada ponto do mapa cai no sítio que se marcou na imagem, já direita.
        for [na_imagem, m] in pares {
            let certo = i.ajuste.para_ajustada(na_imagem, i.lados_da_original());
            let aqui = no_mapa(certo, j.encaixe);
            assert!((aqui[0] - m[0]).hypot(aqui[1] - m[1]) < 1e-6, "{aqui:?} {m:?}");
        }
    }

    #[test]
    fn os_ajustes_voltam_ao_abrir_a_mesma_imagem() {
        let pasta = std::env::temp_dir().join(format!("rafaires-ajustes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(&pasta).unwrap();
        let caminho = pasta.join("i.png");
        image::RgbImage::from_pixel(300, 200, image::Rgb([255; 3])).save(&caminho).unwrap();
        let antes = std::fs::read(&caminho).unwrap();
        let abrir = || {
            let mut h = harness();
            h.run_steps(2);
            let ctx = h.ctx.clone();
            let j = h.state_mut().as_mut().unwrap();
            j.ajustes = Some(pasta.join("ajustes"));
            j.abrir(&ctx, caminho.clone());
            esperar(&mut h);
            h
        };
        let mut h = abrir();
        h.key_press(Key::A);
        h.run_steps(2);
        h.get_by_label("Rodar à esquerda").click();
        esperar(&mut h);
        let j = h.state_mut().as_mut().unwrap();
        (j.zona, j.edicao.recortar, j.usada) = (Some(Caixa([10.0, 20.0, 150.0, 250.0])), true, Some(200.0));
        j.guardar_ajustes();
        let mut h = abrir();
        assert_eq!(lados(&h), [200, 300]);
        let j = h.state_mut().as_mut().unwrap();
        assert!(j.papel().0 == [10.0, 20.0, 150.0, 250.0] && j.usada == Some(200.0) && j.aviso.contains("Retomou-se"), "{}", j.aviso);
        j.pedir_opcoes();
        assert_eq!(j.definicoes.ppp, 200.0);
        // A imagem do ficheiro continua igual.
        assert_eq!(std::fs::read(&caminho).unwrap(), antes);
        std::fs::remove_dir_all(pasta).unwrap();
    }

    #[test]
    fn com_erros_assinalados_a_imagem_nao_se_ajusta() {
        let mut h = com_edicao();
        abrir_dados(&mut h, "e.omap", crate::abrir::testes::MAPA.as_bytes());
        h.key_press(Key::E);
        h.run_steps(3);
        assert!(!j(&h).edicao.aberta);
        clicar_em(&mut h, "Mapa", egui::vec2(20.0, 30.0));
        assert_eq!(j(&h).relatorio.pontos.len(), 1);
        h.state_mut().as_mut().unwrap().trocar_edicao();
        h.run_steps(3);
        h.get_by_label_contains("Exporte e feche o relatório");
        assert!(h.get_by_label("Rodar à direita").accesskit_node().is_disabled());
    }
}
