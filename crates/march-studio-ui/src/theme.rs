//! Themes as data: a colour palette plus a few metrics, turned into an
//! [`egui::Style`]. Widgets read the active theme with [`Theme::current`].

use crate::fonts;
use egui::{
    Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, Style, TextStyle, Vec2,
    style::{HandleShape, WidgetVisuals},
};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum ThemeKind {
    /// HOI4-inspired: dark olive/brown, brass accent, serif headings.
    #[default]
    Wartime,
    /// Modern IDE: calm dark grey, one blue accent.
    Slate,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 2] = [ThemeKind::Wartime, ThemeKind::Slate];

    /// Display and settings name.
    pub fn name(self) -> &'static str {
        match self {
            ThemeKind::Wartime => "Wartime",
            ThemeKind::Slate => "Slate",
        }
    }

    /// Inverse of [`ThemeKind::name`], ignoring case.
    pub fn from_name(name: &str) -> Option<ThemeKind> {
        Self::ALL
            .into_iter()
            .find(|k| k.name().eq_ignore_ascii_case(name.trim()))
    }
}

/// Every colour the Studio uses. Widgets never hard-code colours.
#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    /// Behind everything (canvases, the window background).
    pub bg_app: Color32,
    /// Docked panels.
    pub bg_panel: Color32,
    /// Cards, buttons, popups.
    pub bg_surface: Color32,
    /// Hovered surfaces.
    pub bg_raised: Color32,
    /// Inset fields (text inputs, code boxes).
    pub bg_input: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    /// Bright accent for strokes, icons and highlighted text.
    pub accent: Color32,
    /// Fill of primary buttons.
    pub accent_fill: Color32,
    pub accent_fill_hover: Color32,
    /// Text on `accent_fill`.
    pub accent_text: Color32,
    /// Translucent accent for selected rows.
    pub accent_soft: Color32,
    pub text: Color32,
    pub text_weak: Color32,
    pub text_faint: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub info: Color32,
    pub syn_keyword: Color32,
    pub syn_ident: Color32,
    pub syn_type: Color32,
    pub syn_function: Color32,
    pub syn_string: Color32,
    pub syn_number: Color32,
    pub syn_comment: Color32,
    pub syn_punct: Color32,
    pub syn_attribute: Color32,
}

/// Shape and spacing of a theme.
#[derive(Debug, Clone, PartialEq)]
pub struct Metrics {
    pub radius_small: u8,
    pub radius: u8,
    pub radius_large: u8,
    pub border_width: f32,
    /// Spacing scale: xs, s, m, l.
    pub space: [f32; 4],
    pub button_padding: Vec2,
    /// Width of the label column of field rows.
    pub label_width: f32,
    /// Headings use the serif family.
    pub heading_serif: bool,
    /// Section captions are upper case and letter-spaced.
    pub caps_spacing: f32,
    pub body_size: f32,
    pub heading_size: f32,
    pub code_size: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub kind: ThemeKind,
    pub palette: Palette,
    pub metrics: Metrics,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

const fn hexa(rgb: u32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, a)
}

fn wartime() -> Theme {
    Theme {
        kind: ThemeKind::Wartime,
        palette: Palette {
            bg_app: hex(0x15130e),
            bg_panel: hex(0x1f1c15),
            bg_surface: hex(0x2a261c),
            bg_raised: hex(0x363024),
            bg_input: hex(0x16140f),
            border: hex(0x4a4433),
            border_strong: hex(0x6e5f3c),
            accent: hex(0xc9a75a),
            accent_fill: hex(0x7d6229),
            accent_fill_hover: hex(0x917333),
            accent_text: hex(0xfff3d6),
            accent_soft: hexa(0x8a6d2f, 0x66),
            text: hex(0xe8dec6),
            text_weak: hex(0xb3a888),
            text_faint: hex(0x857b62),
            success: hex(0x8fb366),
            warning: hex(0xe0aa45),
            error: hex(0xd8604a),
            info: hex(0x86a6c0),
            syn_keyword: hex(0xd9ae5c),
            syn_ident: hex(0xe8dec6),
            syn_type: hex(0xb8cc8c),
            syn_function: hex(0xeccf9a),
            syn_string: hex(0xa6c27e),
            syn_number: hex(0xdc915c),
            syn_comment: hex(0x857b62),
            syn_punct: hex(0xa89c80),
            syn_attribute: hex(0xc49ab4),
        },
        metrics: Metrics {
            radius_small: 1,
            radius: 2,
            radius_large: 3,
            border_width: 1.0,
            space: [3.0, 6.0, 10.0, 16.0],
            button_padding: Vec2::new(10.0, 4.0),
            label_width: 112.0,
            heading_serif: true,
            caps_spacing: 1.6,
            body_size: 13.5,
            heading_size: 18.0,
            code_size: 12.5,
        },
    }
}

fn slate() -> Theme {
    Theme {
        kind: ThemeKind::Slate,
        palette: Palette {
            bg_app: hex(0x121418),
            bg_panel: hex(0x1b1e24),
            bg_surface: hex(0x23272e),
            bg_raised: hex(0x2c313a),
            bg_input: hex(0x15181d),
            border: hex(0x30353f),
            border_strong: hex(0x434a57),
            accent: hex(0x6b9bf2),
            accent_fill: hex(0x2d6cdf),
            accent_fill_hover: hex(0x3b7af0),
            accent_text: hex(0xffffff),
            accent_soft: hexa(0x2d6cdf, 0x40),
            text: hex(0xdadee5),
            text_weak: hex(0x9ea6b4),
            text_faint: hex(0x6f7787),
            success: hex(0x4cb782),
            warning: hex(0xe3ad4f),
            error: hex(0xec6a5e),
            info: hex(0x6b9bf2),
            syn_keyword: hex(0x8fb0ff),
            syn_ident: hex(0xdadee5),
            syn_type: hex(0x7fd4c6),
            syn_function: hex(0xe0d7a0),
            syn_string: hex(0xa9d68b),
            syn_number: hex(0xf2a073),
            syn_comment: hex(0x6f7787),
            syn_punct: hex(0x8b93a1),
            syn_attribute: hex(0xc99ae8),
        },
        metrics: Metrics {
            radius_small: 4,
            radius: 6,
            radius_large: 9,
            border_width: 1.0,
            space: [4.0, 8.0, 12.0, 20.0],
            button_padding: Vec2::new(12.0, 5.0),
            label_width: 116.0,
            heading_serif: false,
            caps_spacing: 0.8,
            body_size: 13.5,
            heading_size: 17.0,
            code_size: 12.5,
        },
    }
}

fn theme_key() -> egui::Id {
    egui::Id::unique("march_studio_ui::theme")
}

impl Theme {
    pub fn get(kind: ThemeKind) -> Theme {
        match kind {
            ThemeKind::Wartime => wartime(),
            ThemeKind::Slate => slate(),
        }
    }

    /// Makes this the active theme: sets the context style (for both the
    /// dark and light system preference, so the OS cannot flip it) and
    /// stores the theme for [`Theme::current`].
    pub fn apply(&self, ctx: &egui::Context) {
        let style = Arc::new(self.style());
        ctx.set_style_of(egui::Theme::Dark, style.clone());
        ctx.set_style_of(egui::Theme::Light, style);
        ctx.set_theme(egui::ThemePreference::Dark);
        ctx.data_mut(|d| d.insert_temp(theme_key(), Arc::new(self.clone())));
    }

    /// The theme last applied to `ctx` (Wartime if none was).
    pub fn current(ctx: &egui::Context) -> Arc<Theme> {
        ctx.data(|d| d.get_temp::<Arc<Theme>>(theme_key()))
            .unwrap_or_else(|| Arc::new(Theme::get(ThemeKind::default())))
    }

    pub fn name(&self) -> &'static str {
        self.kind.name()
    }

    pub fn radius(&self) -> CornerRadius {
        CornerRadius::same(self.metrics.radius)
    }

    pub fn radius_small(&self) -> CornerRadius {
        CornerRadius::same(self.metrics.radius_small)
    }

    pub fn radius_large(&self) -> CornerRadius {
        CornerRadius::same(self.metrics.radius_large)
    }

    /// Font for headings of the given size (serif in Wartime).
    pub fn heading_font(&self, size: f32) -> FontId {
        let family = if self.metrics.heading_serif {
            FontFamily::Name(fonts::SERIF.into())
        } else {
            FontFamily::Name(fonts::UI_STRONG.into())
        };
        FontId::new(size, family)
    }

    /// Regular UI font.
    pub fn body_font(&self, size: f32) -> FontId {
        FontId::new(size, FontFamily::Proportional)
    }

    /// Semi-bold UI font.
    pub fn strong_font(&self, size: f32) -> FontId {
        FontId::new(size, FontFamily::Name(fonts::UI_STRONG.into()))
    }

    pub fn code_font(&self) -> FontId {
        FontId::new(self.metrics.code_size, FontFamily::Monospace)
    }

    /// The full egui style for this theme.
    pub fn style(&self) -> Style {
        let p = &self.palette;
        let m = &self.metrics;
        let mut style = Style::default();

        style.text_styles = [
            (TextStyle::Small, self.body_font(11.0)),
            (TextStyle::Body, self.body_font(m.body_size)),
            (TextStyle::Button, self.body_font(m.body_size)),
            (TextStyle::Heading, self.heading_font(m.heading_size)),
            (TextStyle::Monospace, self.code_font()),
        ]
        .into();
        style.animation_time = 0.12;

        let s = &mut style.spacing;
        s.item_spacing = Vec2::new(m.space[1], m.space[1]);
        s.button_padding = m.button_padding;
        s.window_margin = Margin::same(m.space[2] as i8);
        s.menu_margin = Margin::same(m.space[1] as i8);
        s.indent = 16.0;
        s.interact_size = Vec2::new(40.0, 24.0);
        s.combo_height = 280.0;
        s.icon_width = 15.0;
        s.icon_width_inner = 9.0;
        s.icon_spacing = 6.0;
        s.text_edit_width = 220.0;
        s.scroll = egui::style::ScrollStyle::floating();
        s.scroll.bar_width = 8.0;

        let v = &mut style.visuals;
        v.dark_mode = true;
        v.override_text_color = None;
        v.panel_fill = p.bg_panel;
        v.window_fill = p.bg_surface;
        v.faint_bg_color = p.bg_surface;
        v.extreme_bg_color = p.bg_input;
        v.text_edit_bg_color = Some(p.bg_input);
        v.code_bg_color = p.bg_input;
        v.hyperlink_color = p.accent;
        v.warn_fg_color = p.warning;
        v.error_fg_color = p.error;
        v.weak_text_color = Some(p.text_weak);
        v.window_corner_radius = self.radius_large();
        v.menu_corner_radius = self.radius();
        v.window_stroke = Stroke::new(m.border_width, p.border_strong);
        v.window_shadow = Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(150),
        };
        v.popup_shadow = Shadow {
            offset: [0, 4],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(130),
        };
        v.window_highlight_topmost = false;
        v.selection.bg_fill = p.accent_soft;
        v.selection.stroke = Stroke::new(1.0, p.accent);
        v.text_cursor.stroke = Stroke::new(2.0, p.accent);
        v.indent_has_left_vline = true;
        v.striped = false;
        v.slider_trailing_fill = true;
        v.handle_shape = if self.kind == ThemeKind::Wartime {
            HandleShape::Rect { aspect_ratio: 0.6 }
        } else {
            HandleShape::Circle
        };
        v.interact_cursor = Some(egui::CursorIcon::PointingHand);
        v.collapsing_header_frame = false;
        v.button_frame = true;

        let r = self.radius();
        let widget = |bg: Color32, weak: Color32, stroke: Color32, fg: Color32| WidgetVisuals {
            bg_fill: bg,
            weak_bg_fill: weak,
            bg_stroke: Stroke::new(m.border_width, stroke),
            corner_radius: r,
            fg_stroke: Stroke::new(1.0, fg),
            expansion: 0.0,
        };
        let w = &mut v.widgets;
        w.noninteractive = widget(p.bg_panel, p.bg_panel, p.border, p.text);
        w.inactive = widget(p.bg_raised, p.bg_surface, p.border, p.text);
        w.hovered = widget(p.bg_raised, p.bg_raised, p.border_strong, p.text);
        w.active = widget(p.bg_raised, p.accent_soft, p.accent, p.text);
        w.open = widget(p.bg_surface, p.bg_raised, p.border_strong, p.text);
        if self.kind == ThemeKind::Slate {
            // Slate's resting buttons have no outline; space and fill separate them.
            w.inactive.bg_stroke = Stroke::NONE;
        }
        style
    }
}

/// WCAG relative luminance of an opaque colour.
pub fn luminance(c: Color32) -> f32 {
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// WCAG contrast ratio between two opaque colours (1..=21).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wartime_is_brass_and_sharp() {
        let t = Theme::get(ThemeKind::Wartime);
        let a = t.palette.accent;
        assert!(a.r() > a.g() && a.g() > a.b(), "brass accent: {a:?}");
        assert!(t.metrics.radius <= 3);
        assert!(t.metrics.heading_serif);
    }

    #[test]
    fn slate_is_blue_and_rounder() {
        let s = Theme::get(ThemeKind::Slate);
        let w = Theme::get(ThemeKind::Wartime);
        let a = s.palette.accent_fill;
        assert!(a.b() > a.r() && a.b() > a.g(), "blue accent: {a:?}");
        assert!(s.metrics.radius > w.metrics.radius);
        assert!(s.metrics.radius_large > w.metrics.radius_large);
        assert!(s.metrics.space[2] > w.metrics.space[2], "more space");
        assert!(!s.metrics.heading_serif);
    }

    #[test]
    fn text_contrast_is_readable() {
        for kind in ThemeKind::ALL {
            let p = Theme::get(kind).palette;
            for bg in [p.bg_panel, p.bg_surface, p.bg_input, p.bg_app] {
                assert!(contrast(p.text, bg) >= 7.0, "{kind:?} text on {bg:?}");
                assert!(contrast(p.text_weak, bg) >= 4.5, "{kind:?} weak on {bg:?}");
            }
            assert!(
                contrast(p.accent_text, p.accent_fill) >= 4.5,
                "{kind:?} button text"
            );
            assert!(contrast(p.accent, p.bg_panel) >= 4.5, "{kind:?} accent");
            for c in [p.error, p.warning, p.success, p.info] {
                assert!(contrast(c, p.bg_panel) >= 4.5, "{kind:?} status {c:?}");
            }
        }
    }

    #[test]
    fn theme_names_round_trip() {
        for kind in ThemeKind::ALL {
            assert_eq!(ThemeKind::from_name(kind.name()), Some(kind));
        }
        assert_eq!(ThemeKind::from_name(" slate "), Some(ThemeKind::Slate));
        assert_eq!(ThemeKind::from_name("neon"), None);
    }

    #[test]
    fn apply_stores_theme_for_widgets() {
        let ctx = egui::Context::default();
        assert_eq!(Theme::current(&ctx).kind, ThemeKind::Wartime);
        let slate = Theme::get(ThemeKind::Slate);
        slate.apply(&ctx);
        assert_eq!(Theme::current(&ctx).kind, ThemeKind::Slate);
        assert_eq!(
            ctx.global_style().visuals.panel_fill,
            slate.palette.bg_panel
        );
        Theme::get(ThemeKind::Wartime).apply(&ctx);
        assert_eq!(
            ctx.global_style().visuals.panel_fill,
            Theme::get(ThemeKind::Wartime).palette.bg_panel
        );
    }
}
