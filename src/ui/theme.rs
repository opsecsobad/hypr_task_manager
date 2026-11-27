//! Windows 11 (Fluent) look: colors, fonts, egui style.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, Vec2};

#[derive(Clone, Copy)]
pub struct GraphColors {
    pub line: Color32,
    pub fill: Color32,
    pub grid: Color32,
}

#[derive(Clone, Copy)]
pub enum Res {
    Cpu,
    Mem,
    Disk,
    Net,
    Gpu,
}

#[derive(Clone)]
pub struct Palette {
    pub dark: bool,
    pub base: Color32,
    pub layer: Color32,
    pub layer_stroke: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub disabled: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub on_accent: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub selected: Color32,
    pub divider: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub control_stroke: Color32,
    pub control_bottom: Color32,
    pub input_bg: Color32,
    pub row_hover: Color32,
    pub row_selected: Color32,
    pub heat_stops: [Color32; 5],
    pub graph_bg: Color32,
    pub close_hover: Color32,
    pub menu_bg: Color32,
    pub menu_stroke: Color32,
    pub danger: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub smoke: Color32,
}

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn black(a: u8) -> Color32 {
    Color32::from_black_alpha(a)
}

fn white(a: u8) -> Color32 {
    Color32::from_white_alpha(a)
}

impl Palette {
    pub fn light() -> Self {
        Self {
            dark: false,
            base: rgb(0xF3F3F3),
            layer: rgb(0xFFFFFF),
            layer_stroke: rgb(0xE5E5E5),
            text: rgb(0x1A1A1A),
            text2: rgb(0x5F5F5F),
            text3: rgb(0x8A8A8A),
            disabled: rgb(0xA6A6A6),
            accent: rgb(0x005FB8),
            accent_hover: rgb(0x1A6FC0),
            on_accent: rgb(0xFFFFFF),
            hover: black(10),
            pressed: black(6),
            selected: black(10),
            divider: rgb(0xE5E5E5),
            control: rgb(0xFBFBFB),
            control_hover: rgb(0xF6F6F6),
            control_stroke: rgb(0xE5E5E5),
            control_bottom: rgb(0xCCCCCC),
            input_bg: rgb(0xFFFFFF),
            row_hover: black(9),
            row_selected: black(16),
            heat_stops: [rgb(0xDEF3FF), rgb(0xB5E3FF), rgb(0x8DD3FB), rgb(0x55B6F0), rgb(0x2B95DC)],
            graph_bg: rgb(0xFFFFFF),
            close_hover: rgb(0xC42B1C),
            menu_bg: rgb(0xF9F9F9),
            menu_stroke: black(24),
            danger: rgb(0xC42B1C),
            success: rgb(0x0F7B0F),
            warning: rgb(0x9D5D00),
            smoke: black(77),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            base: rgb(0x202020),
            layer: rgb(0x272727),
            layer_stroke: rgb(0x1D1D1D),
            text: rgb(0xFFFFFF),
            text2: rgb(0xC8C8C8),
            text3: rgb(0x9D9D9D),
            disabled: rgb(0x6E6E6E),
            accent: rgb(0x4CC2FF),
            accent_hover: rgb(0x47B1E8),
            on_accent: rgb(0x000000),
            hover: white(15),
            pressed: white(10),
            selected: white(15),
            divider: rgb(0x3A3A3A),
            control: rgb(0x2D2D2D),
            control_hover: rgb(0x323232),
            control_stroke: rgb(0x3A3A3A),
            control_bottom: rgb(0x474747),
            input_bg: rgb(0x1F1F1F),
            row_hover: white(12),
            row_selected: white(20),
            heat_stops: [rgb(0x1E3446), rgb(0x1E4766), rgb(0x1D5A85), rgb(0x1A6FA6), rgb(0x1886CC)],
            graph_bg: rgb(0x1C1C1C),
            close_hover: rgb(0xC42B1C),
            menu_bg: rgb(0x2C2C2C),
            menu_stroke: black(90),
            danger: rgb(0xFF99A4),
            success: rgb(0x6CCB5F),
            warning: rgb(0xFCE100),
            smoke: black(110),
        }
    }

    /// Heat-map cell color for an intensity 0..1.
    pub fn heat(&self, t: f32) -> Color32 {
        let t = t.clamp(0.0, 1.0) * 4.0;
        let i = (t.floor() as usize).min(3);
        let f = t - i as f32;
        lerp(self.heat_stops[i], self.heat_stops[i + 1], f)
    }

    pub fn graph(&self, r: Res) -> GraphColors {
        let line = match (r, self.dark) {
            (Res::Cpu, false) | (Res::Gpu, false) => rgb(0x117DBB),
            (Res::Mem, false) => rgb(0x8B12AE),
            (Res::Disk, false) => rgb(0x4DA60C),
            (Res::Net, false) => rgb(0xA74F01),
            (Res::Cpu, true) | (Res::Gpu, true) => rgb(0x3B9FE0),
            (Res::Mem, true) => rgb(0xB55BD9),
            (Res::Disk, true) => rgb(0x7ACC3C),
            (Res::Net, true) => rgb(0xE08A3C),
        };
        let (fa, ga) = if self.dark { (0.20, 0.22) } else { (0.10, 0.16) };
        GraphColors { line, fill: with_alpha(line, fa), grid: with_alpha(line, ga) }
    }
}

pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0) as u8)
}

pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Composite `top` over an opaque `bottom`.
pub fn over(bottom: Color32, top: Color32) -> Color32 {
    let a = top.a() as f32 / 255.0;
    if a <= 0.0 {
        return bottom;
    }
    // top is premultiplied in egui's Color32
    let l = |b: u8, t: u8| (t as f32 + b as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(l(bottom.r(), top.r()), l(bottom.g(), top.g()), l(bottom.b(), top.b()))
}

pub const SEMIBOLD: &str = "semibold";

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Load a Segoe-like UI font from the system (Segoe UI / Selawik / Inter-based
/// Adwaita Sans / Noto Sans) and register a semibold variant.
pub fn install_fonts(ctx: &egui::Context) {
    use egui::epaint::text::{FontData, FontDefinitions, FontTweak, VariationCoords};
    use std::sync::Arc;

    let mut defs = FontDefinitions::default();
    let candidates: &[(&str, Option<&str>, bool)] = &[
        // (regular, semibold file, variable?)
        ("/usr/share/fonts/TTF/SegUIVar.ttf", None, true),
        ("/usr/share/fonts/TTF/segoeui.ttf", Some("/usr/share/fonts/TTF/seguisb.ttf"), false),
        ("/usr/share/fonts/segoe-ui/segoeui.ttf", Some("/usr/share/fonts/segoe-ui/seguisb.ttf"), false),
        ("/usr/share/fonts/TTF/selawk.ttf", Some("/usr/share/fonts/TTF/selawksb.ttf"), false),
        ("/usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf", None, true),
        ("/usr/share/fonts/inter/InterVariable.ttf", None, true),
        ("/usr/share/fonts/noto/NotoSans-Regular.ttf", Some("/usr/share/fonts/noto/NotoSans-SemiBold.ttf"), false),
        ("/usr/share/fonts/noto/NotoSans-Regular.ttf", Some("/usr/share/fonts/noto/NotoSans-Medium.ttf"), false),
    ];
    let mut chosen = None;
    for (reg, sb, var) in candidates {
        if let Ok(bytes) = std::fs::read(reg) {
            let sb_bytes = sb.and_then(|p| std::fs::read(p).ok());
            if sb.is_some() && sb_bytes.is_none() && !var {
                // still usable with regular only
            }
            chosen = Some((bytes, sb_bytes, *var));
            break;
        }
    }
    if let Some((reg, sb, var)) = chosen {
        let reg: Arc<Vec<u8>> = Arc::new(reg);
        let mut regular = FontData::from_blob(reg.clone(), 0);
        let mut tweak = FontTweak::default();
        if var {
            tweak.coords = VariationCoords::new([(b"wght", 400.0)]);
        }
        regular.tweak = tweak;
        defs.font_data.insert("ui-regular".into(), Arc::new(regular));
        let semi = match (sb, var) {
            (Some(b), _) => FontData::from_owned(b),
            (None, true) => {
                let mut f = FontData::from_blob(reg, 0);
                let mut t = FontTweak::default();
                t.coords = VariationCoords::new([(b"wght", 600.0)]);
                f.tweak = t;
                f
            }
            (None, false) => FontData::from_blob(reg, 0),
        };
        defs.font_data.insert("ui-semibold".into(), Arc::new(semi));
        let prop = defs.families.entry(FontFamily::Proportional).or_default();
        prop.insert(0, "ui-regular".into());
        let mut sb_family = vec!["ui-semibold".to_string()];
        sb_family.extend(defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default().into_iter().skip(1));
        defs.families.insert(FontFamily::Name(SEMIBOLD.into()), sb_family);
    } else {
        let prop = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
        defs.families.insert(FontFamily::Name(SEMIBOLD.into()), prop);
    }
    // Emoji / symbol fallback from the system for process names.
    if let Ok(b) = std::fs::read("/usr/share/fonts/noto/NotoSans-Regular.ttf") {
        defs.font_data.insert("noto-fallback".into(), Arc::new(FontData::from_owned(b)));
        for fam in [FontFamily::Proportional, FontFamily::Name(SEMIBOLD.into())] {
            defs.families.entry(fam).or_default().push("noto-fallback".into());
        }
    }
    ctx.set_fonts(defs);
}

pub fn apply_style(ctx: &egui::Context, p: &Palette) {
    let mut style = (*ctx.global_style()).clone();
    use egui::TextStyle;
    style.text_styles = [
        (TextStyle::Small, font(11.0)),
        (TextStyle::Body, font(13.0)),
        (TextStyle::Button, font(13.0)),
        (TextStyle::Heading, semibold(20.0)),
        (TextStyle::Monospace, FontId::monospace(12.0)),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(8.0, 4.0);
    style.spacing.button_padding = Vec2::new(11.0, 5.0);
    style.spacing.menu_margin = Margin::same(4);
    style.spacing.interact_size = Vec2::new(32.0, 28.0);
    style.spacing.icon_width = 18.0;
    style.spacing.icon_width_inner = 10.0;
    style.spacing.icon_spacing = 8.0;
    style.spacing.menu_width = 220.0;
    style.spacing.combo_height = 300.0;
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating = true;
    style.spacing.scroll.foreground_color = false;
    style.animation_time = 0.12;
    style.compact_menu_style = false;
    style.url_in_tooltip = false;

    let mut v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.override_text_color = Some(p.text);
    v.panel_fill = p.base;
    v.window_fill = p.menu_bg;
    v.window_stroke = Stroke::new(1.0, p.menu_stroke);
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(if p.dark { 110 } else { 45 }) };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 16, spread: 0, color: Color32::from_black_alpha(if p.dark { 100 } else { 40 }) };
    v.extreme_bg_color = p.input_bg;
    v.text_edit_bg_color = Some(p.input_bg);
    v.faint_bg_color = p.hover;
    v.selection.bg_fill = with_alpha(p.accent, 0.35);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.hyperlink_color = p.accent;
    v.striped = false;
    v.button_frame = true;
    v.indent_has_left_vline = false;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.slider_trailing_fill = true;
    v.weak_text_color = Some(p.text2);

    let cr = CornerRadius::same(4);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.layer;
    w.noninteractive.weak_bg_fill = p.layer;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.divider);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = cr;
    w.inactive.bg_fill = p.control;
    w.inactive.weak_bg_fill = p.control;
    w.inactive.bg_stroke = Stroke::new(1.0, p.control_stroke);
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.corner_radius = cr;
    w.hovered.bg_fill = p.control_hover;
    w.hovered.weak_bg_fill = over(p.menu_bg, p.hover);
    w.hovered.bg_stroke = Stroke::new(1.0, p.control_stroke);
    w.hovered.fg_stroke = Stroke::new(1.0, p.text);
    w.hovered.corner_radius = cr;
    w.hovered.expansion = 0.0;
    w.active.bg_fill = p.control;
    w.active.weak_bg_fill = over(p.menu_bg, p.pressed);
    w.active.bg_stroke = Stroke::new(1.0, p.control_stroke);
    w.active.fg_stroke = Stroke::new(1.0, p.text2);
    w.active.corner_radius = cr;
    w.active.expansion = 0.0;
    w.open.bg_fill = p.control_hover;
    w.open.weak_bg_fill = over(p.menu_bg, p.hover);
    w.open.bg_stroke = Stroke::new(1.0, p.control_stroke);
    w.open.fg_stroke = Stroke::new(1.0, p.text);
    w.open.corner_radius = cr;
    style.visuals = v;
    ctx.set_global_style(style);
}
