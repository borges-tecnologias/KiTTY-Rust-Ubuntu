//! Cores, fontes e estilo da interface; paletas do terminal.

use crate::config::Theme;
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub struct Ui {
    /// Barra de título.
    pub base: Color32,
    pub side: Color32,
    pub page: Color32,
    pub field: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// Âmbar: ação principal e foco.
    pub accent: Color32,
    pub accent_hover: Color32,
    pub on_accent: Color32,
    /// Âmbar legível como texto sobre o fundo.
    pub accent_text: Color32,
    pub ok: Color32,
    pub danger: Color32,
}

const DARK: Ui = Ui {
    base: rgb(0x15131C),
    side: rgb(0x1A1823),
    page: rgb(0x201D2A),
    field: rgb(0x181620),
    raised: rgb(0x2C2839),
    hover: rgb(0x383347),
    line: rgb(0x332F41),
    text: rgb(0xEDE9F6),
    muted: rgb(0xA49DB8),
    accent: rgb(0xF5B83D),
    accent_hover: rgb(0xFFC95C),
    on_accent: rgb(0x231703),
    accent_text: rgb(0xF5B83D),
    ok: rgb(0x5CCB9A),
    danger: rgb(0xF47C81),
};

const LIGHT: Ui = Ui {
    base: rgb(0xE5E2EE),
    side: rgb(0xF0EEF6),
    page: rgb(0xFAF9FD),
    field: rgb(0xFFFFFF),
    raised: rgb(0xE9E6F2),
    hover: rgb(0xDBD6E8),
    line: rgb(0xD6D1E2),
    text: rgb(0x241F30),
    muted: rgb(0x625A75),
    accent: rgb(0xF2B02C),
    accent_hover: rgb(0xE6A21A),
    on_accent: rgb(0x231703),
    accent_text: rgb(0x8A5700),
    ok: rgb(0x14794E),
    danger: rgb(0xBC2F3A),
};

static IS_LIGHT: AtomicBool = AtomicBool::new(false);

pub fn c() -> &'static Ui {
    if IS_LIGHT.load(Ordering::Relaxed) { &LIGHT } else { &DARK }
}

/// Etiquetas de cor das sessões; a posição 0 é "sem cor".
pub const TAGS: [Color32; 8] = [
    Color32::TRANSPARENT,
    rgb(0xE5686E),
    rgb(0xE08A3C),
    rgb(0xC9A227),
    rgb(0x47B07F),
    rgb(0x3FA7C4),
    rgb(0x6C8BE8),
    rgb(0xB57BE0),
];

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}
pub fn mono_bold() -> FontFamily {
    FontFamily::Name("mono-bold".into())
}

pub const BUNDLED_FONT: &str = "JetBrains Mono";
const SYSTEM_FONTS: [(&str, &str, &str); 4] = [
    ("Cascadia Mono", "CascadiaMono.ttf", "CascadiaMono.ttf"),
    ("Consolas", "consola.ttf", "consolab.ttf"),
    ("Courier New", "cour.ttf", "courbd.ttf"),
    ("Lucida Console", "lucon.ttf", "lucon.ttf"),
];

fn font_dir() -> std::path::PathBuf {
    std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts")
}

pub fn terminal_fonts() -> Vec<&'static str> {
    let dir = font_dir();
    let mut v = vec![BUNDLED_FONT];
    v.extend(SYSTEM_FONTS.iter().filter(|f| dir.join(f.1).is_file()).map(|f| f.0));
    v
}

pub fn install_fonts(ctx: &egui::Context, terminal: &str) {
    let mut d = FontDefinitions::default();
    let mut add = |name: &str, data: FontData| {
        d.font_data.insert(name.into(), Arc::new(data));
    };
    add("plex", FontData::from_static(include_bytes!("../assets/fonts/IBMPlexSans_400Regular.ttf")));
    add("plex-bold", FontData::from_static(include_bytes!("../assets/fonts/IBMPlexSans_600SemiBold.ttf")));
    add("jb", FontData::from_static(include_bytes!("../assets/fonts/JetBrainsMono_400Regular.ttf")));
    add("jb-bold", FontData::from_static(include_bytes!("../assets/fonts/JetBrainsMono_700Bold.ttf")));
    add("icons", FontData::from_static(include_bytes!("../assets/fonts/Phosphor.ttf")));
    let (mut mono, mut mono_b) = (vec!["jb".to_string()], vec!["jb-bold".to_string()]);
    if let Some(f) = SYSTEM_FONTS.iter().find(|f| f.0 == terminal) {
        if let Ok(b) = std::fs::read(font_dir().join(f.1)) {
            add("sys", FontData::from_owned(b));
            mono.insert(0, "sys".into());
        }
        if let Ok(b) = std::fs::read(font_dir().join(f.2)) {
            add("sys-bold", FontData::from_owned(b));
            mono_b.insert(0, "sys-bold".into());
        }
    }
    let rest = d.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let chain = |first: &[String]| {
        let mut v = first.to_vec();
        v.push("icons".into());
        v.push("jb".into());
        v.extend(rest.iter().cloned());
        v
    };
    d.families.insert(FontFamily::Proportional, chain(&["plex".into()]));
    d.families.insert(bold(), chain(&["plex-bold".into()]));
    d.families.insert(FontFamily::Monospace, chain(&mono));
    d.families.insert(mono_bold(), chain(&mono_b));
    ctx.set_fonts(d);
}

pub fn apply(ctx: &egui::Context, theme: Theme) {
    IS_LIGHT.store(theme == Theme::Light, Ordering::Relaxed);
    let c = c();
    ctx.set_theme(if theme == Theme::Light { egui::Theme::Light } else { egui::Theme::Dark });
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, FontId::new(22.0, bold())),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(12.5, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
        ]
        .into();
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.35;
        let sp = &mut s.spacing;
        sp.item_spacing = egui::vec2(8.0, 8.0);
        sp.button_padding = egui::vec2(12.0, 6.0);
        sp.interact_size = egui::vec2(32.0, 32.0);
        sp.menu_margin = Margin::same(6);
        sp.window_margin = Margin::same(0);
        sp.combo_width = 180.0;
        sp.combo_height = 320.0;
        sp.icon_width = 18.0;
        sp.scroll.bar_width = 8.0;
        sp.scroll.floating = true;

        let v = &mut s.visuals;
        v.dark_mode = theme == Theme::Dark;
        v.override_text_color = None;
        v.weak_text_color = Some(c.muted);
        v.hyperlink_color = c.accent_text;
        v.panel_fill = c.page;
        v.window_fill = c.page;
        v.window_stroke = Stroke::new(1.0, c.line);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.extreme_bg_color = c.field;
        v.text_edit_bg_color = Some(c.field);
        v.faint_bg_color = c.raised;
        v.error_fg_color = c.danger;
        v.warn_fg_color = c.accent_text;
        let shadow = Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::from_black_alpha(if v.dark_mode { 110 } else { 40 }) };
        v.window_shadow = shadow;
        v.popup_shadow = shadow;
        v.selection.bg_fill = c.accent.gamma_multiply(if v.dark_mode { 0.30 } else { 0.45 });
        v.selection.stroke = Stroke::new(1.5, c.accent_text);
        v.text_cursor.stroke = Stroke::new(2.0, c.accent_text);
        v.slider_trailing_fill = true;
        v.interact_cursor = Some(egui::CursorIcon::PointingHand);
        let r = CornerRadius::same(7);
        for (w, fill, line) in [
            (&mut v.widgets.noninteractive, c.page, c.line),
            (&mut v.widgets.inactive, c.raised, c.line),
            (&mut v.widgets.hovered, c.hover, c.muted.gamma_multiply(0.6)),
            (&mut v.widgets.active, c.hover, c.accent_text),
            (&mut v.widgets.open, c.hover, c.muted.gamma_multiply(0.6)),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, line);
            w.fg_stroke = Stroke::new(1.0, c.text);
            w.corner_radius = r;
            w.expansion = 0.0;
        }
    });
}

// ---------------------------------------------------------------- terminal

pub struct Palette {
    pub name: &'static str,
    pub bg: Color32,
    pub fg: Color32,
    pub cursor: Color32,
    pub ansi: [Color32; 16],
}

const fn pal(name: &'static str, bg: u32, fg: u32, cursor: u32, a: [u32; 16]) -> Palette {
    let mut ansi = [Color32::BLACK; 16];
    let mut i = 0;
    while i < 16 {
        ansi[i] = rgb(a[i]);
        i += 1;
    }
    Palette { name, bg: rgb(bg), fg: rgb(fg), cursor: rgb(cursor), ansi }
}

pub const PALETTES: [Palette; 8] = [
    pal("KiTTY Noite", 0x110F17, 0xE2DDEE, 0xF5B83D, [
        0x2A2636, 0xF47C81, 0x5CCB9A, 0xF5B83D, 0x7FA6F8, 0xC792EA, 0x5CC8D7, 0xCFC9DE,
        0x7B7390, 0xFF9DA1, 0x86E0B8, 0xFFD27A, 0xA6C1FF, 0xDDB3F7, 0x8ADDE8, 0xFFFFFF,
    ]),
    pal("KiTTY Dia", 0xFDFCFF, 0x2A2636, 0x8A5700, [
        0x2A2636, 0xB92B37, 0x14794E, 0x875900, 0x2F5BC4, 0x8A3FB5, 0x0B7285, 0x6F6883,
        0x7C748F, 0xD0404C, 0x1F9463, 0xA06B05, 0x4470DB, 0xA157CB, 0x178CA1, 0x4A435C,
    ]),
    pal("PuTTY", 0x000000, 0xBBBBBB, 0x00FF00, [
        0x000000, 0xBB0000, 0x00BB00, 0xBBBB00, 0x3B4BFF, 0xBB00BB, 0x00BBBB, 0xBBBBBB,
        0x555555, 0xFF5555, 0x55FF55, 0xFFFF55, 0x7A8BFF, 0xFF55FF, 0x55FFFF, 0xFFFFFF,
    ]),
    pal("Dracula", 0x282A36, 0xF8F8F2, 0xF8F8F2, [
        0x21222C, 0xFF5555, 0x50FA7B, 0xF1FA8C, 0xBD93F9, 0xFF79C6, 0x8BE9FD, 0xF8F8F2,
        0x6272A4, 0xFF6E6E, 0x69FF94, 0xFFFFA5, 0xD6ACFF, 0xFF92DF, 0xA4FFFF, 0xFFFFFF,
    ]),
    pal("Nord", 0x2E3440, 0xD8DEE9, 0xD8DEE9, [
        0x3B4252, 0xBF616A, 0xA3BE8C, 0xEBCB8B, 0x81A1C1, 0xB48EAD, 0x88C0D0, 0xE5E9F0,
        0x616E88, 0xBF616A, 0xA3BE8C, 0xEBCB8B, 0x81A1C1, 0xB48EAD, 0x8FBCBB, 0xECEFF4,
    ]),
    pal("Gruvbox", 0x282828, 0xEBDBB2, 0xEBDBB2, [
        0x282828, 0xFB4934, 0xB8BB26, 0xFABD2F, 0x83A598, 0xD3869B, 0x8EC07C, 0xA89984,
        0x928374, 0xFB4934, 0xB8BB26, 0xFABD2F, 0x83A598, 0xD3869B, 0x8EC07C, 0xEBDBB2,
    ]),
    pal("Solarized Dark", 0x002B36, 0x93A1A1, 0x93A1A1, [
        0x073642, 0xDC322F, 0x859900, 0xB58900, 0x268BD2, 0xD33682, 0x2AA198, 0xEEE8D5,
        0x586E75, 0xCB4B16, 0x859900, 0xB58900, 0x268BD2, 0x6C71C4, 0x2AA198, 0xFDF6E3,
    ]),
    pal("Solarized Light", 0xFDF6E3, 0x586E75, 0x586E75, [
        0x073642, 0xDC322F, 0x859900, 0xB58900, 0x268BD2, 0xD33682, 0x2AA198, 0x93A1A1,
        0x657B83, 0xCB4B16, 0x859900, 0xB58900, 0x268BD2, 0x6C71C4, 0x2AA198, 0x002B36,
    ]),
];

/// Nome vazio = acompanha o tema escuro/claro da interface.
pub fn palette(name: &str) -> &'static Palette {
    static_find(name).unwrap_or(if IS_LIGHT.load(Ordering::Relaxed) { &PAL[1] } else { &PAL[0] })
}
static PAL: [Palette; 8] = PALETTES;
fn static_find(name: &str) -> Option<&'static Palette> {
    PAL.iter().find(|p| p.name == name)
}
pub fn palettes() -> &'static [Palette] {
    &PAL
}

impl Palette {
    pub fn indexed(&self, i: u8) -> Color32 {
        match i {
            0..=15 => self.ansi[i as usize],
            16..=231 => {
                let i = i - 16;
                let f = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                Color32::from_rgb(f(i / 36), f(i / 6 % 6), f(i % 6))
            }
            _ => Color32::from_gray(8 + (i - 232) * 10),
        }
    }
}
