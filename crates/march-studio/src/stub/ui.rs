//! Stand-ins for march-studio-ui (Studio track 2): the two themes as plain
//! palettes, the icon font, and toasts. Track 2's crate replaces all of it.

use egui::{Color32, CornerRadius, Margin, Shadow, Stroke, Vec2};
use march_studio_ui::ThemeKind;
use std::time::{Duration, Instant};

struct Palette {
    bg: Color32,
    panel: Color32,
    extreme: Color32,
    widget: Color32,
    hover: Color32,
    active: Color32,
    border: Color32,
    accent: Color32,
    accent_text: Color32,
    /// Text on an accent background.
    on_accent: Color32,
    text: Color32,
    weak: Color32,
    radius: u8,
}

fn palette(kind: ThemeKind) -> Palette {
    let hex = |s: u32| Color32::from_rgb((s >> 16) as u8, (s >> 8) as u8, s as u8);
    match kind {
        // Inspired by the game's own interface: olive/brown, brass accent, sharp-ish corners.
        ThemeKind::Wartime => Palette {
            bg: hex(0x1f1d17),
            panel: hex(0x26231b),
            extreme: hex(0x171510),
            widget: hex(0x2f2b20),
            hover: hex(0x3a3527),
            active: hex(0x463f2c),
            border: hex(0x4a4433),
            accent: hex(0x8a6d2f),
            accent_text: hex(0xd9b96a),
            on_accent: hex(0xfff3d6),
            text: hex(0xe6dcc3),
            weak: hex(0xa39a83),
            radius: 3,
        },
        // Modern IDE: calm grey, one blue accent, more rounding.
        ThemeKind::Slate => Palette {
            bg: hex(0x1b1e24),
            panel: hex(0x22262d),
            extreme: hex(0x15181d),
            widget: hex(0x2a2f38),
            hover: hex(0x323844),
            active: hex(0x3a4150),
            border: hex(0x343a46),
            accent: hex(0x2d6cdf),
            accent_text: hex(0x8fb4ff),
            on_accent: hex(0xffffff),
            text: hex(0xd7dbe2),
            weak: hex(0x8d95a3),
            radius: 6,
        },
    }
}

pub fn apply_theme(ctx: &egui::Context, kind: ThemeKind) {
    let p = palette(kind);
    let r = CornerRadius::same(p.radius);
    let mut style = (*ctx.global_style()).clone();
    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = p.panel;
    v.window_fill = p.panel;
    v.faint_bg_color = p.bg;
    v.extreme_bg_color = p.extreme;
    v.code_bg_color = p.extreme;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(p.radius + 2);
    v.menu_corner_radius = CornerRadius::same(p.radius + 1);
    v.window_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    v.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0, p.on_accent);
    v.hyperlink_color = p.accent_text;
    v.override_text_color = None;
    v.warn_fg_color = Color32::from_rgb(0xe0, 0xa8, 0x40);
    v.error_fg_color = Color32::from_rgb(0xe0, 0x5a, 0x4f);
    v.weak_text_color = Some(p.weak);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.panel;
    w.noninteractive.weak_bg_fill = p.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = r;
    for (state, fill) in [
        (&mut w.inactive, p.widget),
        (&mut w.hovered, p.hover),
        (&mut w.active, p.active),
        (&mut w.open, p.active),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.corner_radius = r;
        state.fg_stroke = Stroke::new(1.0, p.text);
        state.bg_stroke = Stroke::NONE;
        state.expansion = 0.0;
    }
    w.hovered.bg_stroke = Stroke::new(1.0, p.border);
    w.active.bg_stroke = Stroke::new(1.0, p.accent_text);
    w.open.bg_stroke = Stroke::new(1.0, p.border);
    let s = &mut style.spacing;
    s.item_spacing = Vec2::new(8.0, 6.0);
    s.button_padding = Vec2::new(10.0, 4.0);
    s.menu_margin = Margin::same(6);
    s.window_margin = Margin::same(12);
    s.interact_size.y = 24.0;
    s.indent = 14.0;
    ctx.set_theme(egui::Theme::Dark);
    // Both themes are dark: the OS switching to light must not undo it.
    ctx.set_style_of(egui::Theme::Light, style.clone());
    ctx.set_style_of(egui::Theme::Dark, style);
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "phosphor".into(),
        egui::FontData::from_static(egui_phosphor::Variant::Regular.font_bytes()).into(),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        let keys = fonts.families.entry(family).or_default();
        let at = keys.len().min(1);
        keys.insert(at, "phosphor".into());
    }
    ctx.set_fonts(fonts);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Level {
    Info,
    Error,
}

/// Short notices in the bottom-right corner that fade out.
#[derive(Default)]
pub struct Toasts {
    items: Vec<(Level, String, Option<Instant>)>,
}

const TOAST_LIFE: Duration = Duration::from_secs(5);

impl Toasts {
    pub fn info(&mut self, msg: impl Into<String>) {
        self.items.push((Level::Info, msg.into(), None));
    }
    pub fn error(&mut self, msg: impl Into<String>) {
        self.items.push((Level::Error, msg.into(), None));
    }
    /// Messages currently shown (tests).
    pub fn messages(&self) -> Vec<String> {
        self.items.iter().map(|(_, m, _)| m.clone()).collect()
    }
    pub fn ui(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        for item in &mut self.items {
            item.2.get_or_insert(now);
        }
        self.items
            .retain(|(_, _, t)| t.is_none_or(|t| now.duration_since(t) < TOAST_LIFE));
        if self.items.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        let visuals = ctx.global_style().visuals.clone();
        egui::Area::new(egui::Id::unique("march-studio-toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -40.0])
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                for (level, msg, shown) in self.items.iter().rev().take(4) {
                    let age = shown.map_or(0.0, |t| now.duration_since(t).as_secs_f32());
                    let fade = ((TOAST_LIFE.as_secs_f32() - age) / 0.4).clamp(0.0, 1.0);
                    let accent = match level {
                        Level::Info => visuals.hyperlink_color,
                        Level::Error => visuals.error_fg_color,
                    };
                    let icon = match level {
                        Level::Info => crate::icons::CHECK_CIRCLE,
                        Level::Error => crate::icons::WARNING_CIRCLE,
                    };
                    ui.scope(|ui| {
                        ui.set_opacity(fade);
                        egui::Frame::popup(ui.style())
                            .stroke(Stroke::new(1.0, accent.gamma_multiply(0.6)))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_max_width(360.0);
                                ui.horizontal(|ui| {
                                    ui.colored_label(accent, icon);
                                    ui.label(msg);
                                });
                            });
                    });
                    ui.add_space(6.0);
                }
            });
    }
}
