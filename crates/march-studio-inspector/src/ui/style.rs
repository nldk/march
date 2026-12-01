//! Colours and spacing of the Inspector, read from the current egui
//! visuals (the Studio theme sets them), plus a preview theme for hosts
//! without the Studio's (tests, screenshots).

use egui::{Color32, CornerRadius, Stroke, Visuals};
use march_studio_ui::ThemeKind;

/// The Inspector's palette, derived from `ui.visuals()`.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub panel: Color32,
    /// Cards and rows.
    pub surface: Color32,
    /// Inputs.
    pub field: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub error: Color32,
    pub warn: Color32,
    pub radius: CornerRadius,
    pub code_keyword: Color32,
    pub code_string: Color32,
    pub code_number: Color32,
    pub code_comment: Color32,
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

impl Palette {
    pub fn of(v: &Visuals) -> Palette {
        let accent = v.selection.stroke.color;
        let text = v.text_color();
        Palette {
            panel: v.panel_fill,
            surface: v.faint_bg_color,
            field: v.extreme_bg_color,
            border: v.widgets.noninteractive.bg_stroke.color,
            accent,
            accent_text: if v.dark_mode {
                accent
            } else {
                mix(accent, Color32::BLACK, 0.2)
            },
            text,
            weak: v.weak_text_color(),
            error: v.error_fg_color,
            warn: v.warn_fg_color,
            radius: v.widgets.inactive.corner_radius,
            code_keyword: mix(accent, text, 0.15),
            code_string: if v.dark_mode {
                Color32::from_rgb(0xa7, 0xc0, 0x80)
            } else {
                Color32::from_rgb(0x3d, 0x7a, 0x2a)
            },
            code_number: if v.dark_mode {
                Color32::from_rgb(0xd9, 0x9a, 0x6c)
            } else {
                Color32::from_rgb(0xa0, 0x52, 0x1c)
            },
            code_comment: v.weak_text_color(),
        }
    }

    pub fn hover(&self) -> Color32 {
        mix(self.surface, self.accent, 0.08)
    }

    pub fn accent_soft(&self) -> Color32 {
        mix(self.surface, self.accent, 0.22)
    }

    pub fn border_stroke(&self) -> Stroke {
        Stroke::new(1.0, self.border)
    }
}

/// Approximations of the Studio's Wartime and Slate themes (spec §8a;
/// colours from the theme mockups), for hosts that do not apply the
/// Studio theme (tests, screenshots, the widget gallery).
pub fn preview_visuals(kind: ThemeKind) -> Visuals {
    let mut v = Visuals::dark();
    let (bg, panel, surface, field, border, accent, text, radius) = match kind {
        ThemeKind::Wartime => (
            Color32::from_rgb(0x1f, 0x1d, 0x17),
            Color32::from_rgb(0x26, 0x23, 0x1b),
            Color32::from_rgb(0x2f, 0x2b, 0x20),
            Color32::from_rgb(0x17, 0x15, 0x10),
            Color32::from_rgb(0x4a, 0x44, 0x33),
            Color32::from_rgb(0xc9, 0xa7, 0x5a),
            Color32::from_rgb(0xe6, 0xdc, 0xc3),
            3,
        ),
        ThemeKind::Slate => (
            Color32::from_rgb(0x1b, 0x1e, 0x24),
            Color32::from_rgb(0x22, 0x26, 0x2d),
            Color32::from_rgb(0x2a, 0x2f, 0x38),
            Color32::from_rgb(0x15, 0x18, 0x1d),
            Color32::from_rgb(0x34, 0x3a, 0x45),
            Color32::from_rgb(0x4c, 0x8d, 0xff),
            Color32::from_rgb(0xd7, 0xdb, 0xe2),
            6,
        ),
    };
    let r = CornerRadius::same(radius);
    v.window_fill = bg;
    v.panel_fill = panel;
    v.faint_bg_color = surface;
    v.extreme_bg_color = field;
    v.code_bg_color = field;
    v.override_text_color = Some(text);
    v.selection.bg_fill = mix(panel, accent, 0.35);
    v.selection.stroke = Stroke::new(1.0, accent);
    v.hyperlink_color = accent;
    v.window_stroke = Stroke::new(1.0, border);
    v.window_corner_radius = r;
    v.menu_corner_radius = r;
    for (w, fill) in [
        (&mut v.widgets.noninteractive, panel),
        (&mut v.widgets.inactive, surface),
        (&mut v.widgets.hovered, mix(surface, accent, 0.15)),
        (&mut v.widgets.active, mix(surface, accent, 0.3)),
        (&mut v.widgets.open, mix(surface, accent, 0.2)),
    ] {
        w.corner_radius = r;
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, border);
        w.fg_stroke = Stroke::new(1.0, text);
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, mix(border, accent, 0.6));
    v.widgets.active.bg_stroke = Stroke::new(1.0, accent);
    v
}

/// Installs the Phosphor icon font (the Studio's `install_fonts` does this
/// for the real app).
pub fn install_icon_font(ctx: &egui::Context) {
    // egui-phosphor 0.14 is built against an older egui: only its glyph
    // constants and font bytes are used here.
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "phosphor".into(),
        egui::FontData::from_static(egui_phosphor::Variant::Regular.font_bytes()).into(),
    );
    if let Some(keys) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        let at = keys.len().min(1);
        keys.insert(at, "phosphor".into());
    }
    ctx.set_fonts(fonts);
}
