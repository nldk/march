//! Colours and spacing of the Inspector, read from the current egui
//! visuals (which `march_studio_ui::Theme::apply` sets).

use egui::{Color32, CornerRadius, Stroke, Visuals};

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
