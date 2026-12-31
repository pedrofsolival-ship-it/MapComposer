//! Cores, medidas e ícones do programa.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};

pub const FUNDO: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x1e);
pub const PAINEL: Color32 = Color32::from_rgb(0x25, 0x25, 0x25);
pub const BARRA: Color32 = Color32::from_rgb(0x2b, 0x2b, 0x2b);
pub const TITULO: Color32 = Color32::from_rgb(0x33, 0x33, 0x33);
pub const RISCO: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
pub const BORDA: Color32 = Color32::from_rgb(0x5e, 0x5e, 0x5e);
pub const TEXTO: Color32 = Color32::from_rgb(0xe6, 0xe6, 0xe6);
pub const FRACO: Color32 = Color32::from_rgb(0xb8, 0xb8, 0xb8);
pub const ATENCAO: Color32 = Color32::from_rgb(0xf0, 0xb4, 0x5a);
pub const DESTAQUE: Color32 = Color32::from_rgb(0x4e, 0xa1, 0xe8);
pub const ATIVO: Color32 = Color32::from_rgb(0x24, 0x47, 0x6a);
pub const MESA: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);

pub fn aplicar(ctx: &egui::Context) {
    // A letra do Windows, se existir; noutros sistemas fica a que vem com a biblioteca.
    let mut letras = FontDefinitions::default();
    let pasta = std::env::var("WINDIR").unwrap_or_default();
    for (nome, ficheiro, familia) in [
        ("normal", "segoeui.ttf", FontFamily::Proportional),
        ("forte", "seguisb.ttf", FontFamily::Name("forte".into())),
    ] {
        let mut lista = letras.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
        if let Some(dados) = (!pasta.is_empty()).then(|| std::fs::read(format!("{pasta}\\Fonts\\{ficheiro}")).ok()).flatten() {
            letras.font_data.insert(nome.into(), FontData::from_owned(dados).into());
            lista.insert(0, nome.into());
        }
        letras.families.insert(familia, lista);
    }
    ctx.set_fonts(letras);
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        for (tipo, tamanho) in [(TextStyle::Body, 13.0), (TextStyle::Button, 13.0), (TextStyle::Small, 12.0), (TextStyle::Heading, 16.0)] {
            s.text_styles.insert(tipo, FontId::proportional(tamanho));
        }
        s.spacing.item_spacing = egui::vec2(6.0, 4.0);
        s.spacing.button_padding = egui::vec2(8.0, 4.0);
        s.spacing.interact_size.y = 24.0;
        let v = &mut s.visuals;
        v.panel_fill = PAINEL;
        v.window_fill = BARRA;
        v.window_stroke = Stroke::new(1.0, BORDA);
        v.window_corner_radius = CornerRadius::same(4);
        v.menu_corner_radius = CornerRadius::same(3);
        v.extreme_bg_color = FUNDO;
        v.hyperlink_color = DESTAQUE;
        v.selection.bg_fill = ATIVO;
        v.selection.stroke = Stroke::new(1.0, DESTAQUE);
        v.slider_trailing_fill = true;
        let w = &mut v.widgets;
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXTO);
        w.noninteractive.bg_stroke = Stroke::new(1.0, RISCO);
        for (e, fundo, borda) in [(&mut w.inactive, BARRA, BORDA), (&mut w.hovered, TITULO, DESTAQUE), (&mut w.active, ATIVO, DESTAQUE), (&mut w.open, ATIVO, DESTAQUE)] {
            e.bg_fill = fundo;
            e.weak_bg_fill = fundo;
            e.bg_stroke = Stroke::new(1.0, borda);
            e.fg_stroke = Stroke::new(1.0, TEXTO);
            e.corner_radius = CornerRadius::same(3);
            e.expansion = 0.0;
        }
        // A caixa das opções e a calha das barras precisam de se ver sobre o painel.
        w.inactive.bg_fill = Color32::from_rgb(0x45, 0x45, 0x45);
    });
}

pub fn forte(texto: impl Into<String>) -> egui::RichText {
    egui::RichText::new(texto).font(FontId::new(13.0, FontFamily::Name("forte".into())))
}

#[derive(Clone, Copy)]
pub enum Icone {
    Imagem,
    Mapa,
    LadoALado,
    Sobrepor,
    Aumentar,
    Diminuir,
    Inteiro,
    Zona,
    Ajustar,
    Converter,
    Pasta,
    Gravar,
    Erro,
    Rever,
}

impl Icone {
    pub fn desenho(self) -> egui::Image<'static> {
        let (nome, d) = match self {
            Icone::Imagem => ("imagem", "M2 3h14v12H2zM2 12l4-4 4 4 2-2 4 4M11.500 6.500h.01"),
            Icone::Mapa => ("mapa", "M2 4l5-2 4 2 5-2v12l-5 2-4-2-5 2zM7 2v12M11 4v12"),
            Icone::LadoALado => ("lado", "M2 3h14v12H2zM9 3v12"),
            Icone::Sobrepor => ("sobrepor", "M2 2h10v10H2zM6 6h10v10H6z"),
            Icone::Aumentar => ("aumentar", "M7.500 3a4.500 4.500 0 1 0 0 9a4.500 4.500 0 1 0 0-9M11 11l4 4M5.500 7.500h4M7.500 5.500v4"),
            Icone::Diminuir => ("diminuir", "M7.500 3a4.500 4.500 0 1 0 0 9a4.500 4.500 0 1 0 0-9M11 11l4 4M5.500 7.500h4"),
            Icone::Zona => ("zona", "M3 5V3h2M8 3h2M13 3h2v2M15 8v2M15 13v2h-2M10 15H8M5 15H3v-2M3 10V8"),
            Icone::Ajustar => ("ajustar", "M3 5h7M14 5h1M3 13h1M8 13h7M12 3v4M6 11v4"),
            Icone::Converter => ("converter", "M3 6h10l-3-3M15 12H5l3 3"),
            Icone::Pasta => ("pasta", "M2 14V4h5l1.500 2H16v8zM5 10h6l-2-2M11 10l-2 2"),
            Icone::Gravar => ("gravar", "M3 3h9l3 3v9H3zM6 3v4h5V3M6 15v-5h6v5"),
            Icone::Erro => ("erro", "M4 16V2.500h10l-2.500 3.500 2.500 3.500H4"),
            Icone::Rever => ("rever", "M3 3h5v5H3zM10 3h5v5h-5zM3 10h5v5H3zM10.500 12.500l2 2 3-4"),
            Icone::Inteiro => ("inteiro", "M3 7V3h4M11 3h4v4M15 11v4h-4M7 15H3v-4"),
        };
        let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' width='18' height='18' viewBox='0 0 18 18' fill='none' stroke='#dcdcdc' \
            stroke-width='1.5' stroke-linejoin='round' stroke-linecap='round'><path d='{d}'/></svg>");
        egui::Image::from_bytes(format!("bytes://{nome}.svg"), svg.into_bytes()).fit_to_exact_size(egui::vec2(18.0, 18.0))
    }
}
