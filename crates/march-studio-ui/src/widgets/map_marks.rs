//! Map actions on code (Studio part 2): a 🗺️ in the gutter of every line
//! with a `State(…)`, `Province(…)` or tag literal, the literal's name on
//! hover, Ctrl+click on a literal, and "Insert from map…" in the context
//! menu. Used by [`CodeBox`](super::CodeBox) and the Studio's code tab; the
//! caller turns the returned [`MapAction`] into a picker request
//! ([`maplit::repick_request`] / [`maplit::insert_request`]).

use crate::maplit::{MapLitKind, MapLiteral, Names};
use crate::{PickKind, Theme, icons};
use egui::text::CCursor;
use egui::text_edit::TextEditOutput;
use egui::{Align2, FontId, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

/// Width of the gutter column for the map icons.
pub const MAP_GUTTER: f32 = 16.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapAction {
    /// Re-pick literal `n` of the list given to [`map_marks`].
    Pick(usize),
    /// Insert a value of this kind at a byte offset of the text.
    Insert(PickKind, usize),
}

fn char_index(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].chars().count()
}

fn byte_index(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(b, _)| b)
}

/// The screen rect of a literal's first row.
fn literal_rect(out: &TextEditOutput, text: &str, lit: &MapLiteral) -> Rect {
    let a = out
        .galley
        .pos_from_cursor(CCursor::new(char_index(text, lit.range.start)));
    let b = out
        .galley
        .pos_from_cursor(CCursor::new(char_index(text, lit.range.end)));
    let r = if (b.center().y - a.center().y).abs() < 1.0 {
        Rect::from_min_max(a.min, pos2(b.max.x, a.max.y))
    } else {
        a
    };
    r.translate(out.galley_pos.to_vec2())
}

/// The literal under the pointer, if any.
fn hovered(out: &TextEditOutput, text: &str, lits: &[MapLiteral]) -> Option<usize> {
    let pos = out.response.response.hover_pos()?;
    lits.iter().position(|l| {
        literal_rect(out, text, l)
            .expand2(vec2(1.0, 0.0))
            .contains(pos)
    })
}

/// `State 6`, `Province 1234`, `BEL`.
fn short(l: &MapLiteral) -> String {
    match l.kind {
        MapLitKind::State => format!("State {}", l.id),
        MapLitKind::Province => format!("Province {}", l.id),
        MapLitKind::Country => l.id.clone(),
    }
}

/// The hover card of a literal.
fn card(ui: &mut Ui, theme: &Theme, line: &str, hint: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(icons::MAP_TRIFOLD).color(theme.palette.accent_text));
        ui.label(RichText::new(line).color(theme.palette.text).strong());
    });
    ui.label(
        RichText::new(hint)
            .color(theme.palette.text_weak)
            .size(11.5),
    );
}

/// Draws the map actions over a shown text edit. `gutter`: a column left of
/// the text for the icons (none: hover and Ctrl+click only). `insert`:
/// offer "Insert from map…" (editable text).
pub fn map_marks(
    ui: &mut Ui,
    out: &TextEditOutput,
    gutter: Option<Rect>,
    text: &str,
    lits: &[MapLiteral],
    names: &Names,
    insert: bool,
) -> Option<MapAction> {
    let theme = Theme::current(ui.ctx());
    let p = &theme.palette;
    let mut action = None;
    let id = out.response.response.id.with("map-marks");
    let clip = out.text_clip_rect;

    // Lines with literals: one icon per line.
    let mut lines: Vec<(f32, Vec<usize>)> = Vec::new();
    for (i, l) in lits.iter().enumerate() {
        let r = literal_rect(out, text, l);
        match lines.last_mut() {
            Some((y, list)) if (r.center().y - *y).abs() < 1.0 => list.push(i),
            _ => lines.push((r.center().y, vec![i])),
        }
    }
    let mut hot_line: Option<usize> = None;
    if let Some(g) = gutter {
        let row_h = out.galley.rows.first().map_or(16.0, |r| r.height());
        for (n, (y, list)) in lines.iter().enumerate() {
            let rect = Rect::from_center_size(pos2(g.center().x, *y), vec2(MAP_GUTTER, row_h));
            if !ui.clip_rect().intersects(rect) {
                continue;
            }
            let resp = ui.interact(rect, id.with(n), Sense::click());
            let lines_text: Vec<String> =
                list.iter().map(|&i| names.hover_text(&lits[i])).collect();
            // Named for screen readers (and tests): "Pick State 6 on the map".
            let label = match list.as_slice() {
                [i] => format!("Pick {} on the map", short(&lits[*i])),
                _ => format!(
                    "Pick on the map: {}",
                    list.iter()
                        .map(|&i| short(&lits[i]))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.clone()));
            let color = if resp.hovered() {
                hot_line = Some(n);
                p.accent_text
            } else {
                p.text_faint
            };
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                icons::MAP_TRIFOLD,
                FontId::proportional((row_h - 3.0).clamp(10.0, 14.0)),
                color,
            );
            let resp = resp.on_hover_ui(|ui| {
                card(
                    ui,
                    &theme,
                    &lines_text.join("\n"),
                    if list.len() == 1 {
                        "Click to pick on the map"
                    } else {
                        "Click to choose which one to pick on the map"
                    },
                )
            });
            if list.len() == 1 {
                if resp.clicked() {
                    action = Some(MapAction::Pick(list[0]));
                }
            } else {
                egui::Popup::menu(&resp).show(|ui| {
                    for (&i, line) in list.iter().zip(&lines_text) {
                        if ui
                            .button(format!("{}  {line}", icons::MAP_TRIFOLD))
                            .clicked()
                        {
                            action = Some(MapAction::Pick(i));
                        }
                    }
                });
            }
        }
    }

    // The literal under the pointer (or the gutter icon's line): marked.
    let hover = hovered(out, text, lits);
    let marked: Vec<usize> = match (hot_line, hover) {
        (Some(n), _) => lines[n].1.clone(),
        (None, Some(i)) => vec![i],
        _ => Vec::new(),
    };
    for &i in &marked {
        let r = literal_rect(out, text, &lits[i]).expand2(vec2(1.5, 0.0));
        ui.painter()
            .with_clip_rect(clip)
            .rect_filled(r, 2.0, p.accent_soft.gamma_multiply(0.6));
        ui.painter().with_clip_rect(clip).line_segment(
            [r.left_bottom(), r.right_bottom()],
            Stroke::new(1.0, p.accent.gamma_multiply(0.8)),
        );
    }
    if let Some(i) = hover {
        let resp = &out.response.response;
        let command = ui.input(|inp| inp.modifiers.command);
        if command {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() && command {
            action = Some(MapAction::Pick(i));
        }
        let line = names.hover_text(&lits[i]);
        let hint = if gutter.is_some() {
            "Ctrl+click or the map icon in the gutter to pick on the map"
        } else {
            "Ctrl+click to pick on the map"
        };
        resp.clone()
            .on_hover_ui_at_pointer(|ui| card(ui, &theme, &line, hint));
    }

    // "Insert from map…" at the cursor.
    if insert {
        let at = out
            .cursor_range
            .map(|c| byte_index(text, c.primary.index.0))
            .unwrap_or(text.len());
        out.response.response.context_menu(|ui| {
            ui.menu_button(format!("{}  Insert from map…", icons::MAP_TRIFOLD), |ui| {
                for (label, kind) in [
                    ("State", PickKind::State),
                    ("Province", PickKind::Province),
                    ("Country", PickKind::Country),
                ] {
                    if ui.button(label).clicked() {
                        action = Some(MapAction::Insert(kind, at));
                        ui.close();
                    }
                }
            });
        });
        // Ctrl+Shift+M: insert a state.
        if out.response.response.has_focus()
            && ui.input_mut(|i| {
                i.consume_key(
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::M,
                )
            })
        {
            action = Some(MapAction::Insert(PickKind::State, at));
        }
    }
    action
}
