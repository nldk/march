//! The map's colours per theme: what the shader paints (sea, base land,
//! borders, selection) and how labels look.

use egui::Color32;
use march_studio_ui::{Theme, ThemeKind};

#[derive(Debug, Clone, PartialEq)]
pub struct MapStyle {
    /// Above and below the map.
    pub outside: Color32,
    /// Water in the flat look.
    pub sea: Color32,
    /// Land under translucent mode colours in the flat look.
    pub land: Color32,
    pub border_province: Color32,
    pub border_state: Color32,
    pub border_group: Color32,
    pub border_country: Color32,
    pub border_coast: Color32,
    pub selection: Color32,
    /// Filter-preview matches (tint and outline), distinct from the
    /// selection.
    pub highlight: Color32,
    pub label_country: Color32,
    pub label_state: Color32,
    pub label_halo: Color32,
    /// Overlay cards (toolbar, legend, hover card).
    pub card_fill: Color32,
    pub card_border: Color32,
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

impl MapStyle {
    pub fn for_theme(theme: &Theme) -> MapStyle {
        let p = &theme.palette;
        match theme.kind {
            ThemeKind::Wartime => MapStyle {
                outside: Color32::from_rgb(14, 17, 20),
                sea: Color32::from_rgb(52, 70, 82),
                land: Color32::from_rgb(176, 164, 132),
                border_province: rgba(30, 24, 14, 70),
                border_state: rgba(28, 22, 12, 120),
                border_group: rgba(250, 236, 200, 215),
                border_country: rgba(16, 12, 6, 230),
                border_coast: rgba(14, 22, 30, 170),
                selection: p.accent,
                highlight: Color32::from_rgb(86, 214, 204),
                label_country: Color32::from_rgb(246, 236, 210),
                label_state: Color32::from_rgb(238, 228, 204),
                label_halo: rgba(20, 14, 6, 170),
                card_fill: p.bg_panel,
                card_border: p.border_strong,
            },
            ThemeKind::Slate => MapStyle {
                outside: Color32::from_rgb(12, 14, 18),
                sea: Color32::from_rgb(38, 52, 70),
                land: Color32::from_rgb(150, 156, 164),
                border_province: rgba(10, 14, 20, 70),
                border_state: rgba(10, 14, 20, 115),
                border_group: rgba(235, 242, 255, 210),
                border_country: rgba(8, 10, 14, 225),
                border_coast: rgba(8, 14, 24, 165),
                selection: p.accent,
                highlight: Color32::from_rgb(255, 190, 60),
                label_country: Color32::from_rgb(244, 246, 250),
                label_state: Color32::from_rgb(232, 236, 242),
                label_halo: rgba(8, 10, 16, 170),
                card_fill: p.bg_panel,
                card_border: p.border,
            },
        }
    }
}

/// A colour as the shader's linear-free `[r, g, b, a]` in 0..1 (egui's
/// framebuffer is gamma space; the shader works in it directly).
pub fn vec4(c: Color32) -> [f32; 4] {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    [
        r as f32 / 255.0,
        g as f32 / 255.0,
        b as f32 / 255.0,
        a as f32 / 255.0,
    ]
}
