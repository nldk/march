//! How the canvas looks in each Studio theme (spec §8a; palettes from the
//! "Wartime" and "Slate" mockups). Data only, like the themes themselves.

use egui::{Color32, Shadow};
use march_studio_ui::ThemeKind;

#[derive(Debug, Clone, PartialEq)]
pub struct CanvasStyle {
    pub background: Color32,
    pub grid_minor: Color32,
    pub grid_major: Color32,
    pub box_fill: Color32,
    pub box_fill_hover: Color32,
    pub box_fill_read_only: Color32,
    pub box_border: Color32,
    pub box_border_hover: Color32,
    pub accent: Color32,
    /// Behind the selected box (a soft glow).
    pub selection_glow: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub line: Color32,
    pub line_highlight: Color32,
    pub exclusive: Color32,
    pub error: Color32,
    pub warning: Color32,
    pub chip_fill: Color32,
    pub box_select_fill: Color32,
    pub corner_radius: u8,
    pub shadow: Shadow,
    /// Heading-like weight for focus names (Wartime uses a serif look).
    pub name_size: f32,
    pub days_size: f32,
}

const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(
        (r as u16 * a as u16 / 255) as u8,
        (g as u16 * a as u16 / 255) as u8,
        (b as u16 * a as u16 / 255) as u8,
        a,
    )
}

impl CanvasStyle {
    pub fn for_theme(kind: ThemeKind) -> CanvasStyle {
        match kind {
            ThemeKind::Wartime => CanvasStyle {
                background: Color32::from_rgb(0x17, 0x15, 0x10),
                grid_minor: rgba(0xc9, 0xa7, 0x5a, 10),
                grid_major: rgba(0xc9, 0xa7, 0x5a, 24),
                box_fill: Color32::from_rgb(0x2f, 0x2b, 0x20),
                box_fill_hover: Color32::from_rgb(0x38, 0x33, 0x26),
                box_fill_read_only: Color32::from_rgb(0x25, 0x22, 0x1a),
                box_border: Color32::from_rgb(0x4a, 0x44, 0x33),
                box_border_hover: Color32::from_rgb(0x8a, 0x6d, 0x2f),
                accent: Color32::from_rgb(0xc9, 0xa7, 0x5a),
                selection_glow: rgba(0xc9, 0xa7, 0x5a, 46),
                text: Color32::from_rgb(0xe6, 0xdc, 0xc3),
                text_muted: Color32::from_rgb(0x9c, 0x93, 0x7c),
                line: Color32::from_rgb(0x8c, 0x80, 0x62),
                line_highlight: Color32::from_rgb(0xc9, 0xa7, 0x5a),
                exclusive: Color32::from_rgb(0xd0, 0x45, 0x3a),
                error: Color32::from_rgb(0xe0, 0x52, 0x45),
                warning: Color32::from_rgb(0xd9, 0xa4, 0x41),
                chip_fill: Color32::from_rgb(0x8a, 0x6d, 0x2f),
                box_select_fill: rgba(0xc9, 0xa7, 0x5a, 28),
                corner_radius: 3,
                shadow: Shadow {
                    offset: [0, 4],
                    blur: 14,
                    spread: 0,
                    color: rgba(0, 0, 0, 170),
                },
                name_size: 13.5,
                days_size: 11.0,
            },
            ThemeKind::Slate => CanvasStyle {
                background: Color32::from_rgb(0x15, 0x18, 0x1d),
                grid_minor: rgba(0xff, 0xff, 0xff, 7),
                grid_major: rgba(0xff, 0xff, 0xff, 15),
                box_fill: Color32::from_rgb(0x26, 0x2a, 0x32),
                box_fill_hover: Color32::from_rgb(0x2d, 0x32, 0x3c),
                box_fill_read_only: Color32::from_rgb(0x1f, 0x23, 0x2a),
                box_border: Color32::from_rgb(0x36, 0x3c, 0x48),
                box_border_hover: Color32::from_rgb(0x4f, 0x5a, 0x6e),
                accent: Color32::from_rgb(0x2d, 0x6c, 0xdf),
                selection_glow: rgba(0x2d, 0x6c, 0xdf, 50),
                text: Color32::from_rgb(0xd7, 0xdb, 0xe2),
                text_muted: Color32::from_rgb(0x8a, 0x92, 0xa0),
                line: Color32::from_rgb(0x5d, 0x66, 0x78),
                line_highlight: Color32::from_rgb(0x8f, 0xb4, 0xff),
                exclusive: Color32::from_rgb(0xe5, 0x48, 0x4d),
                error: Color32::from_rgb(0xe5, 0x48, 0x4d),
                warning: Color32::from_rgb(0xe2, 0xa8, 0x3c),
                chip_fill: Color32::from_rgb(0x2d, 0x6c, 0xdf),
                box_select_fill: rgba(0x2d, 0x6c, 0xdf, 30),
                corner_radius: 8,
                shadow: Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 0,
                    color: rgba(0, 0, 0, 130),
                },
                name_size: 13.0,
                days_size: 11.0,
            },
        }
    }
}
