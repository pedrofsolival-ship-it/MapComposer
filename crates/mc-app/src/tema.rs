//! O tema do MapComposer: a direção de marca «Baliza» (Direção B, fase 2), com os tokens dos temas claro e escuro,
//! cantos retos, títulos em Archivo, texto em Atkinson Hyperlegible e números em JetBrains Mono.
//!
//! Os valores vêm da página «Direção B: tokens de design» (origuesser-tokens). Substitui o tema Semi do Purple Pen,
//! para que o programa tenha aspeto próprio.

use egui::epaint::text::{FontTweak, VariationCoords};
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke, TextStyle, Visuals};
use std::sync::Arc;

/// As cores de um tema (tokens `color.*`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paleta {
    /// `color.surface`: fundo base.
    pub superficie: Color32,
    /// `color.surfaceRaised`: cartões, campos, barras.
    pub superficie_elevada: Color32,
    /// `color.text`: texto principal.
    pub texto: Color32,
    /// `color.textMuted`: texto secundário, legendas.
    pub texto_secundario: Color32,
    /// `color.primary`: ações principais, ligações, destaque.
    pub primaria: Color32,
    /// `color.onPrimary`: texto e ícones sobre a cor primária.
    pub sobre_primaria: Color32,
    /// `color.accent`: só gráfico (símbolo, barras, marcador).
    pub acento: Color32,
    /// `color.border`: contorno de campos e cartões.
    pub contorno: Color32,
    /// `color.success`.
    pub sucesso: Color32,
    /// `color.warning`.
    pub aviso: Color32,
    /// `color.danger`.
    pub perigo: Color32,
    /// `color.info`.
    pub info: Color32,
    /// `color.focusRing`.
    pub foco: Color32,
}

const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// O tema claro.
pub const CLARO: Paleta = Paleta {
    superficie: hex(0xFFFFFF),
    superficie_elevada: hex(0xF3F2EF),
    texto: hex(0x111111),
    texto_secundario: hex(0x575550),
    primaria: hex(0xC2410C),
    sobre_primaria: hex(0xFFFFFF),
    acento: hex(0xFF6A13),
    contorno: hex(0x8A8780),
    sucesso: hex(0x1A7F37),
    aviso: hex(0x8A5A00),
    perigo: hex(0xB91C1C),
    info: hex(0x1D4ED8),
    foco: hex(0x111111),
};

/// O tema escuro.
pub const ESCURO: Paleta = Paleta {
    superficie: hex(0x0F0F0E),
    superficie_elevada: hex(0x1C1B19),
    texto: hex(0xF5F4F0),
    texto_secundario: hex(0xABA89F),
    primaria: hex(0xFF7A3D),
    sobre_primaria: hex(0x111111),
    acento: hex(0xFF6A13),
    contorno: hex(0x6B6862),
    sucesso: hex(0x4ADE80),
    aviso: hex(0xFBBF24),
    perigo: hex(0xF87171),
    info: hex(0x7AA7FF),
    foco: hex(0xF5F4F0),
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

    /// Uma cor com a transparência dada (0 a 255).
    pub fn com_alfa(c: Color32, alfa: u8) -> Color32 {
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alfa)
    }
}

/// Tamanhos de letra (tokens `font.size.*`, em pontos), na escala de uma aplicação de secretária.
pub mod tamanho {
    /// `font.size.xs`: legendas e barra de estado.
    pub const XS: f32 = 13.0;
    /// `font.size.sm`: texto da interface.
    pub const SM: f32 = 15.0;
    /// `font.size.lg`: títulos das secções.
    pub const LG: f32 = 18.0;
}

/// Família dos títulos (Archivo 800).
const TITULO: &str = "titulo";
/// Família dos botões (Archivo 600).
const BOTAO: &str = "botao";
/// Família do texto em negrito (Atkinson Hyperlegible 700).
const NEGRITO: &str = "negrito";

/// Uma fonte variável num peso (`wght`).
fn variavel(bytes: &'static [u8], peso: f32) -> Arc<FontData> {
    let tweak = FontTweak { coords: VariationCoords::new([(b"wght", peso)]), ..Default::default() };
    Arc::new(FontData::from_static(bytes).tweak(tweak))
}

/// As fontes da marca (licença SIL OFL 1.1, ver `assets/fonts`).
pub fn fontes() -> FontDefinitions {
    let archivo: &'static [u8] = include_bytes!("../../../assets/fonts/Archivo-Variable.ttf");
    let mono: &'static [u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Variable.ttf");
    let mut f = FontDefinitions::default();
    let dados = [
        (
            "Atkinson",
            Arc::new(FontData::from_static(include_bytes!("../../../assets/fonts/AtkinsonHyperlegible-Regular.ttf"))),
        ),
        (
            "Atkinson-Bold",
            Arc::new(FontData::from_static(include_bytes!("../../../assets/fonts/AtkinsonHyperlegible-Bold.ttf"))),
        ),
        ("Archivo-600", variavel(archivo, 600.0)),
        ("Archivo-800", variavel(archivo, 800.0)),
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
    f.families.insert(FontFamily::Proportional, com_recurso("Atkinson"));
    f.families.insert(FontFamily::Name(NEGRITO.into()), com_recurso("Atkinson-Bold"));
    f.families.insert(FontFamily::Name(TITULO.into()), com_recurso("Archivo-800"));
    f.families.insert(FontFamily::Name(BOTAO.into()), com_recurso("Archivo-600"));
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
    let reto = CornerRadius::ZERO;
    let mut v = if escuro { Visuals::dark() } else { Visuals::light() };
    // Sem `override_text_color`: sobrepor-se-ia ao texto sobre a seleção (`color.onPrimary`).
    v.weak_text_color = Some(p.texto_secundario);
    v.panel_fill = p.superficie_elevada;
    v.window_fill = p.superficie;
    v.window_stroke = Stroke::new(1.0, p.contorno);
    v.window_corner_radius = reto;
    v.menu_corner_radius = reto;
    // `shadow.md`: folhas e menus.
    let sombra = Color32::from_black_alpha(if escuro { 153 } else { 41 });
    v.window_shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: sombra };
    v.popup_shadow = v.window_shadow;
    v.extreme_bg_color = p.superficie;
    v.text_edit_bg_color = Some(p.superficie);
    v.faint_bg_color = p.superficie;
    v.code_bg_color = p.superficie;
    v.hyperlink_color = p.primaria;
    v.warn_fg_color = p.aviso;
    v.error_fg_color = p.perigo;
    // Seleção: fundo primário e texto sobre primário.
    v.selection.bg_fill = p.primaria;
    v.selection.stroke = Stroke::new(1.0, p.sobre_primaria);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.superficie_elevada;
    w.noninteractive.weak_bg_fill = p.superficie_elevada;
    w.noninteractive.bg_stroke = Stroke::new(1.0, Paleta::com_alfa(p.contorno, 110));
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.texto);
    // Botão secundário: superfície, contorno `color.border`; ao passar, contorno do texto; premido, superfície elevada.
    w.inactive.weak_bg_fill = p.superficie;
    w.inactive.bg_fill = Paleta::com_alfa(p.contorno, 140);
    w.inactive.bg_stroke = Stroke::new(1.0, p.contorno);
    w.inactive.fg_stroke = Stroke::new(1.0, p.texto);
    w.hovered.weak_bg_fill = p.superficie;
    w.hovered.bg_fill = p.contorno;
    w.hovered.bg_stroke = Stroke::new(1.5, p.texto);
    w.hovered.fg_stroke = Stroke::new(1.0, p.texto);
    w.hovered.expansion = 0.0;
    w.active.weak_bg_fill = p.superficie_elevada;
    w.active.bg_fill = p.texto_secundario;
    w.active.bg_stroke = Stroke::new(2.0, p.texto);
    w.active.fg_stroke = Stroke::new(1.0, p.texto);
    w.active.expansion = 0.0;
    w.open.weak_bg_fill = p.superficie_elevada;
    w.open.bg_fill = p.superficie_elevada;
    w.open.bg_stroke = Stroke::new(1.0, p.texto);
    w.open.fg_stroke = Stroke::new(1.0, p.texto);
    for e in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        e.corner_radius = reto;
    }
    v
}

/// Aplica o tema ao contexto: fontes, escala tipográfica, espaçamento (múltiplos de 4 px) e os visuais dos dois modos.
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
        s.spacing.button_padding = egui::vec2(12.0, 4.0);
        s.spacing.interact_size.y = 28.0;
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
    fn contrastes_dos_tokens() {
        // Os valores da página de tokens, arredondados a uma casa decimal.
        let casos = [
            (CLARO.texto, CLARO.superficie, 18.9),
            (CLARO.texto_secundario, CLARO.superficie, 7.4),
            (CLARO.primaria, CLARO.superficie, 5.2),
            (CLARO.sobre_primaria, CLARO.primaria, 5.2),
            (ESCURO.texto, ESCURO.superficie, 17.4),
            (ESCURO.texto_secundario, ESCURO.superficie, 8.1),
            (ESCURO.primaria, ESCURO.superficie, 7.4),
            (ESCURO.sobre_primaria, ESCURO.primaria, 7.3),
        ];
        for (a, b, esperado) in casos {
            let c = contraste(a, b);
            assert!((c - esperado).abs() < 0.06, "{a:?} sobre {b:?}: {c:.2} (esperado {esperado})");
        }
    }

    #[test]
    fn texto_secundario_legivel_na_superficie_elevada() {
        // As barras usam a superfície elevada: o texto secundário mantém pelo menos 4,5:1.
        for p in [CLARO, ESCURO] {
            assert!(contraste(p.texto_secundario, p.superficie_elevada) >= 4.5);
            assert!(contraste(p.primaria, p.superficie_elevada) >= 4.5);
        }
    }

    #[test]
    fn visuais_sem_cantos_e_com_selecao_primaria() {
        for escuro in [false, true] {
            let v = visuais(escuro);
            assert_eq!(v.dark_mode, escuro);
            assert_eq!(v.widgets.inactive.corner_radius, CornerRadius::ZERO);
            assert_eq!(v.selection.bg_fill, Paleta::de(escuro).primaria);
        }
    }

    #[test]
    fn fontes_registadas() {
        let f = fontes();
        for nome in ["Atkinson", "Atkinson-Bold", "Archivo-600", "Archivo-800", "JetBrainsMono-500"] {
            assert!(f.font_data.contains_key(nome), "{nome}");
        }
        assert_eq!(f.families[&FontFamily::Proportional][0], "Atkinson");
        assert_eq!(f.families[&FontFamily::Monospace][0], "JetBrainsMono-500");
    }
}
