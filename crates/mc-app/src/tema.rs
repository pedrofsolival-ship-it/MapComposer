//! O tema do MapComposer, no estilo da Claude (Anthropic): fundos quentes, laranja como acento, cantos arredondados,
//! títulos com serifa (Lora) e interface em Poppins.
//!
//! Fontes dos valores:
//! - marca oficial: skill `brand-guidelines` do repositório `anthropics/skills`
//!   (<https://github.com/anthropics/skills/blob/main/skills/brand-guidelines/SKILL.md>): escuro `#141413`, claro
//!   `#faf9f5`, cinzento médio `#b0aea5`, cinzento claro `#e8e6dc`, laranja `#d97757`; tipos de letra Poppins e Lora;
//! - amostrados de capturas da aplicação Claude (dezembro de 2026): os cinzentos neutros do tema escuro (campos e
//!   seleção), o branco da área de trabalho clara e as cores de sucesso e erro;
//! - derivados aqui (não oficiais): o fundo dos botões claros, o texto secundário claro e o fundo das barras escuras,
//!   escolhidos para cumprir o contraste WCAG AA.
//!
//! O laranja `#d97757` só tem 3,1:1 com texto branco; o botão primário usa texto escuro `#141413` (5,9:1).

use egui::epaint::text::{FontTweak, VariationCoords};
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke, TextStyle, Visuals};
use std::sync::Arc;

/// As cores de um tema.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paleta {
    /// Área de trabalho: fundo do visualizador.
    pub superficie: Color32,
    /// Barras laterais e barras superior e de estado.
    pub superficie_elevada: Color32,
    /// Fundo dos botões.
    pub campo: Color32,
    /// Fundo do item selecionado e dos botões ao passar o cursor.
    pub selecao: Color32,
    /// Texto principal.
    pub texto: Color32,
    /// Texto secundário.
    pub texto_secundario: Color32,
    /// Fundo do botão primário.
    pub primaria: Color32,
    /// Texto sobre o botão primário.
    pub sobre_primaria: Color32,
    /// O laranja da marca, nos elementos gráficos.
    pub acento: Color32,
    /// Contornos e separadores.
    pub contorno: Color32,
    /// Estado positivo.
    pub sucesso: Color32,
    /// Aviso.
    pub aviso: Color32,
    /// Erro.
    pub perigo: Color32,
}

const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Escuro da marca (texto principal e fundos escuros).
pub const MARCA_ESCURO: Color32 = hex(0x141413);
/// Claro da marca (fundos claros e texto sobre escuro).
pub const MARCA_CLARO: Color32 = hex(0xFAF9F5);
/// Cinzento médio da marca (elementos secundários).
pub const MARCA_CINZENTO_MEDIO: Color32 = hex(0xB0AEA5);
/// Cinzento claro da marca (fundos subtis).
pub const MARCA_CINZENTO_CLARO: Color32 = hex(0xE8E6DC);
/// Laranja da marca (acento principal).
pub const MARCA_LARANJA: Color32 = hex(0xD97757);

/// O tema claro.
pub const CLARO: Paleta = Paleta {
    superficie: hex(0xFFFFFF),
    superficie_elevada: MARCA_CLARO,
    campo: hex(0xF0EEE6),
    selecao: MARCA_CINZENTO_CLARO,
    texto: MARCA_ESCURO,
    texto_secundario: hex(0x6B6A63),
    primaria: MARCA_LARANJA,
    sobre_primaria: MARCA_ESCURO,
    acento: MARCA_LARANJA,
    contorno: MARCA_CINZENTO_CLARO,
    sucesso: hex(0x266E2F),
    aviso: hex(0x8A5A00),
    perigo: hex(0x863636),
};

/// O tema escuro.
pub const ESCURO: Paleta = Paleta {
    superficie: MARCA_ESCURO,
    superficie_elevada: hex(0x1F1E1D),
    campo: hex(0x303030),
    selecao: hex(0x404040),
    texto: MARCA_CLARO,
    texto_secundario: MARCA_CINZENTO_MEDIO,
    primaria: MARCA_LARANJA,
    sobre_primaria: MARCA_ESCURO,
    acento: MARCA_LARANJA,
    contorno: hex(0x303030),
    sucesso: hex(0x6DB178),
    aviso: hex(0xFBBF24),
    perigo: hex(0xD99D93),
};

impl Paleta {
    /// A paleta de um modo.
    pub fn de(escuro: bool) -> &'static Paleta {
        if escuro { &ESCURO } else { &CLARO }
    }

    /// A paleta do modo de um `Ui`.
    pub fn do_ui(ui: &egui::Ui) -> &'static Paleta {
        Paleta::de(ui.visuals().dark_mode)
    }
}

/// Tamanhos de letra, em pontos.
pub mod tamanho {
    /// Legendas e barra de estado.
    pub const XS: f32 = 12.0;
    /// Texto da interface.
    pub const SM: f32 = 14.0;
    /// Títulos das secções.
    pub const LG: f32 = 19.0;
}

/// Raios dos cantos.
pub mod raio {
    /// Botões, campos e itens das listas.
    pub const CONTROLO: u8 = 8;
    /// Janelas e menus.
    pub const JANELA: u8 = 12;
}

/// Família dos títulos (Lora 600).
const TITULO: &str = "titulo";
/// Família dos botões (Poppins Medium).
const BOTAO: &str = "botao";
/// Família do texto em negrito (Poppins SemiBold).
const NEGRITO: &str = "negrito";

/// Uma fonte variável num peso (`wght`).
fn variavel(bytes: &'static [u8], peso: f32) -> Arc<FontData> {
    let tweak = FontTweak { coords: VariationCoords::new([(b"wght", peso)]), ..Default::default() };
    Arc::new(FontData::from_static(bytes).tweak(tweak))
}

/// Os tipos de letra da marca (licença SIL OFL 1.1, ver `assets/fonts`).
pub fn fontes() -> FontDefinitions {
    let lora: &'static [u8] = include_bytes!("../../../assets/fonts/Lora-Variable.ttf");
    let mono: &'static [u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Variable.ttf");
    let estatica = |b: &'static [u8]| Arc::new(FontData::from_static(b));
    let mut f = FontDefinitions::default();
    let dados = [
        ("Poppins-Regular", estatica(include_bytes!("../../../assets/fonts/Poppins-Regular.ttf"))),
        ("Poppins-Medium", estatica(include_bytes!("../../../assets/fonts/Poppins-Medium.ttf"))),
        ("Poppins-SemiBold", estatica(include_bytes!("../../../assets/fonts/Poppins-SemiBold.ttf"))),
        ("Lora-600", variavel(lora, 600.0)),
        ("JetBrainsMono-500", variavel(mono, 500.0)),
    ];
    for (nome, d) in dados {
        f.font_data.insert(nome.to_string(), d);
    }
    // As fontes de origem do egui ficam como recurso para os símbolos que estas não têm.
    let recurso: Vec<String> = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let com_recurso = |primeira: &str| -> Vec<String> {
        std::iter::once(primeira.to_string()).chain(recurso.iter().cloned()).collect()
    };
    f.families.insert(FontFamily::Proportional, com_recurso("Poppins-Regular"));
    f.families.insert(FontFamily::Name(NEGRITO.into()), com_recurso("Poppins-SemiBold"));
    f.families.insert(FontFamily::Name(BOTAO.into()), com_recurso("Poppins-Medium"));
    f.families.insert(FontFamily::Name(TITULO.into()), com_recurso("Lora-600"));
    let mono_recurso: Vec<String> = f.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    f.families
        .insert(FontFamily::Monospace, std::iter::once("JetBrainsMono-500".to_string()).chain(mono_recurso).collect());
    f
}

/// Texto dos títulos.
pub fn fonte_titulo(t: f32) -> FontId {
    FontId::new(t, FontFamily::Name(TITULO.into()))
}

/// Texto dos botões.
pub fn fonte_botao(t: f32) -> FontId {
    FontId::new(t, FontFamily::Name(BOTAO.into()))
}

/// Texto em negrito.
pub fn fonte_negrito(t: f32) -> FontId {
    FontId::new(t, FontFamily::Name(NEGRITO.into()))
}

/// Os visuais do egui de um modo.
pub fn visuais(escuro: bool) -> Visuals {
    let p = Paleta::de(escuro);
    let controlo = CornerRadius::same(raio::CONTROLO);
    let mut v = if escuro { Visuals::dark() } else { Visuals::light() };
    v.weak_text_color = Some(p.texto_secundario);
    v.panel_fill = p.superficie_elevada;
    v.window_fill = p.superficie;
    v.window_stroke = Stroke::new(1.0, p.contorno);
    v.window_corner_radius = CornerRadius::same(raio::JANELA);
    v.menu_corner_radius = CornerRadius::same(raio::JANELA);
    let sombra = Color32::from_black_alpha(if escuro { 120 } else { 30 });
    v.window_shadow = Shadow { offset: [0, 4], blur: 16, spread: 0, color: sombra };
    v.popup_shadow = v.window_shadow;
    v.extreme_bg_color = p.superficie;
    v.text_edit_bg_color = Some(p.superficie);
    v.faint_bg_color = p.campo;
    v.code_bg_color = p.campo;
    v.hyperlink_color = p.texto;
    v.warn_fg_color = p.aviso;
    v.error_fg_color = p.perigo;
    // Seleção como na aplicação Claude: fundo neutro, texto normal.
    v.selection.bg_fill = p.selecao;
    v.selection.stroke = Stroke::new(1.0, p.texto);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.superficie_elevada;
    w.noninteractive.weak_bg_fill = p.superficie_elevada;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.contorno);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.texto);
    // Botões sem contorno: fundo `campo`; ao passar, `selecao`.
    w.inactive.weak_bg_fill = p.campo;
    w.inactive.bg_fill = p.selecao;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, p.texto);
    w.hovered.weak_bg_fill = p.selecao;
    w.hovered.bg_fill = p.texto_secundario;
    w.hovered.bg_stroke = Stroke::NONE;
    w.hovered.fg_stroke = Stroke::new(1.0, p.texto);
    w.hovered.expansion = 0.0;
    w.active.weak_bg_fill = p.selecao;
    w.active.bg_fill = p.texto_secundario;
    w.active.bg_stroke = Stroke::new(1.0, p.texto_secundario);
    w.active.fg_stroke = Stroke::new(1.0, p.texto);
    w.active.expansion = 0.0;
    w.open.weak_bg_fill = p.selecao;
    w.open.bg_fill = p.selecao;
    w.open.bg_stroke = Stroke::NONE;
    w.open.fg_stroke = Stroke::new(1.0, p.texto);
    for e in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        e.corner_radius = controlo;
    }
    v
}

/// Aplica o tema ao contexto: fontes, escala tipográfica, espaçamento e os visuais dos dois modos.
pub fn aplicar(ctx: &egui::Context, escuro: bool) {
    ctx.set_fonts(fontes());
    ctx.set_visuals_of(egui::Theme::Light, visuais(false));
    ctx.set_visuals_of(egui::Theme::Dark, visuais(true));
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(tamanho::XS)),
            (TextStyle::Body, FontId::proportional(tamanho::SM)),
            (TextStyle::Button, fonte_botao(tamanho::SM)),
            (TextStyle::Heading, fonte_titulo(tamanho::LG)),
            (TextStyle::Monospace, FontId::monospace(tamanho::XS)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 4.0);
        s.spacing.button_padding = egui::vec2(12.0, 5.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.window_margin = egui::Margin::same(16);
    });
    ctx.set_theme(if escuro { egui::Theme::Dark } else { egui::Theme::Light });
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Luminância relativa (WCAG 2.1).
    fn luminancia(c: Color32) -> f64 {
        let canal = |v: u8| {
            let s = f64::from(v) / 255.0;
            if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * canal(c.r()) + 0.7152 * canal(c.g()) + 0.0722 * canal(c.b())
    }

    fn contraste(a: Color32, b: Color32) -> f64 {
        let (x, y) = (luminancia(a), luminancia(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn texto_cumpre_wcag_aa_em_todos_os_fundos() {
        for p in [CLARO, ESCURO] {
            for fundo in [p.superficie, p.superficie_elevada, p.campo, p.selecao] {
                assert!(contraste(p.texto, fundo) >= 7.0, "texto {:?} sobre {fundo:?}", p.texto);
            }
            for fundo in [p.superficie, p.superficie_elevada] {
                assert!(contraste(p.texto_secundario, fundo) >= 4.5, "secundário sobre {fundo:?}");
                for estado in [p.sucesso, p.aviso, p.perigo] {
                    assert!(contraste(estado, fundo) >= 4.5, "{estado:?} sobre {fundo:?}");
                }
            }
            assert!(contraste(p.sobre_primaria, p.primaria) >= 4.5);
        }
    }

    #[test]
    fn laranja_da_marca_pede_texto_escuro() {
        // A razão do texto escuro no botão primário.
        assert!(contraste(Color32::WHITE, MARCA_LARANJA) < 4.5);
        assert!(contraste(MARCA_ESCURO, MARCA_LARANJA) >= 4.5);
    }

    #[test]
    fn visuais_arredondados_e_selecao_neutra() {
        for escuro in [false, true] {
            let v = visuais(escuro);
            assert_eq!(v.dark_mode, escuro);
            assert_eq!(v.widgets.inactive.corner_radius, CornerRadius::same(raio::CONTROLO));
            assert_eq!(v.selection.bg_fill, Paleta::de(escuro).selecao);
        }
    }

    #[test]
    fn fontes_registadas() {
        let f = fontes();
        for nome in ["Poppins-Regular", "Poppins-Medium", "Poppins-SemiBold", "Lora-600", "JetBrainsMono-500"] {
            assert!(f.font_data.contains_key(nome), "{nome}");
        }
        assert_eq!(f.families[&FontFamily::Proportional][0], "Poppins-Regular");
        assert_eq!(f.families[&FontFamily::Monospace][0], "JetBrainsMono-500");
    }
}
