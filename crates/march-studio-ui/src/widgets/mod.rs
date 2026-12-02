//! Reusable, themed widgets. Every widget reads colours from
//! [`Theme::current`](crate::Theme::current), so call `Theme::apply` first.

pub mod anim;
mod buttons;
mod code;
mod dropdown;
mod inputs;
mod layout;
mod map_marks;

pub use crate::highlight::{CodeDiagnostic, DiagLevel};
pub use buttons::{
    ButtonKind, button, danger_button, ghost_button, icon_button, primary_button, secondary_button,
    segmented, toggle_icon_button,
};
pub use code::{CodeBox, MapPickTarget, diag_line};
pub use dropdown::{DropdownItem, SearchDropdown, filter_items};
pub use inputs::{number_input, number_input_with, search_input, text_input, toggle_switch};
pub use layout::{
    ListRow, Section, Tone, badge, caption, card, empty_state, field_row, field_row_help, heading,
    kbd, section_header, title, tone_color,
};
pub use map_marks::{MAP_GUTTER, MapAction, map_marks};

use crate::Theme;
use egui::{CornerRadius, Rect, Response, Stroke, StrokeKind, Ui};

/// Keyboard focus ring around `rect` while `resp` has focus.
pub fn focus_ring(ui: &Ui, resp: &Response, rect: Rect, radius: CornerRadius) {
    if resp.has_focus() && ui.ctx().input(|i| i.pointer.press_origin().is_none()) {
        let theme = Theme::current(ui.ctx());
        ui.painter().rect_stroke(
            rect.expand(2.0),
            radius + 2,
            Stroke::new(1.5, theme.palette.accent.gamma_multiply(0.8)),
            StrokeKind::Outside,
        );
    }
}
