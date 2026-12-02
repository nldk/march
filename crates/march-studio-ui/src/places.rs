//! Lists of places in MARCH source shown as named chips: a field such as
//! `targetStates = [State(6) /* Flanders */, State(7)]` reads
//! `Flanders ×  Wallonia ×  + Add`, countries with their flag.
//!
//! - [`list_entries`]: the items of a literal list (`[State(6), State(7)]`,
//!   `[BEL, HOL]`) at a range of a document, each with its byte range.
//!   Anything else (a variable, an expression) is `None`: the caller keeps
//!   its text box.
//! - [`remove_entry`] / [`remove_op`]: the smallest text edit that takes one
//!   item out (with its name comment and its comma); every other byte of
//!   the document stays as it was.
//! - [`PlaceLookup`]: names, owners and colours from the loaded map
//!   ([`crate::shared::map`]) and the game data ([`Names`]). Without either
//!   the chips show the raw values (`State(6)`).
//! - [`place_chips`]: the widget. Each chip is measured before it is
//!   placed, so rows wrap in a narrow panel and never overflow.
//!
//! Adding is the caller's: "+ Add" asks for the map picker (multi-select,
//! the current items preselected), whose pick replaces the list with
//! `Picked::to_march`.

use crate::maplit::Names;
use crate::pick::PickedItem;
use crate::{PickKind, Theme, icons};
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Color32, CornerRadius, FontId, Galley, Rect, Response, Sense, Stroke, StrokeKind,
    TextureHandle, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use march_diagnostics::FileId;
use march_edit::EditOp;
use march_map::Map;
use march_syntax::lexer::{Token, TokenKind, lex_range};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

/// One item of a literal list: what it is and where its value is
/// (`State(6)`, without its name comment).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListEntry {
    pub item: PickedItem,
    pub range: Range<usize>,
}

/// The kind of one item of a list kind (`States` → `State`); `None` for
/// single kinds.
pub fn item_kind(kind: PickKind) -> Option<PickKind> {
    match kind {
        PickKind::States => Some(PickKind::State),
        PickKind::Provinces => Some(PickKind::Province),
        PickKind::Countries => Some(PickKind::Country),
        _ => None,
    }
}

/// One item as parsed, with the extent its removal takes.
#[derive(Debug, Clone)]
struct Slot {
    item: PickedItem,
    start: usize,
    end: usize,
    /// `end` moved over name comments (`/* Flanders */`) on the same line,
    /// before the comma.
    ext_end: usize,
    /// The end of the comma after it, if any.
    comma_end: Option<usize>,
}

impl Slot {
    /// Where the item, its comments and its comma end.
    fn sep_end(&self) -> usize {
        self.comma_end.unwrap_or(self.ext_end)
    }
}

struct Parsed {
    /// Just after `[`.
    open: usize,
    /// At `]`.
    close: usize,
    slots: Vec<Slot>,
}

/// A country tag as written in MARCH: `BEL`, `D01`.
fn is_tag(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 3
        && b[0].is_ascii_uppercase()
        && b[1..]
            .iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

fn parse(text: &str, range: Range<usize>, kind: PickKind) -> Option<Parsed> {
    let item_kind = item_kind(kind)?;
    if range.start > range.end
        || range.end > text.len()
        || !text.is_char_boundary(range.start)
        || !text.is_char_boundary(range.end)
    {
        return None;
    }
    let (tokens, diags) = lex_range(FileId(0), text, range.start, range.end);
    if !diags.is_empty() {
        return None;
    }
    let toks: Vec<&Token> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    let sig: Vec<usize> = (0..toks.len())
        .filter(|&i| !toks[i].kind.is_trivia())
        .collect();
    let (&first, &last) = (sig.first()?, sig.last()?);
    if toks[first].kind != TokenKind::LBracket || toks[last].kind != TokenKind::RBracket {
        return None;
    }
    let span = |i: usize| (toks[i].span.start as usize, toks[i].span.end as usize);
    let mut slots = Vec::new();
    // Positions in `sig` of the tokens between the brackets.
    let mut k = 1;
    let inner_end = sig.len() - 1;
    while k < inner_end {
        let at = |n: usize| {
            sig.get(k + n)
                .filter(|&&i| i != last)
                .map(|&i| &toks[i].kind)
        };
        let (item, len) = match (item_kind, at(0)?) {
            (PickKind::Country, TokenKind::Ident(t)) if is_tag(t) => {
                (PickedItem::Country(t.clone()), 1)
            }
            (PickKind::State | PickKind::Province, TokenKind::Ident(c)) => {
                let want = if item_kind == PickKind::State {
                    "State"
                } else {
                    "Province"
                };
                match (at(1)?, at(2)?, at(3)?) {
                    (TokenKind::LParen, TokenKind::Int(n), TokenKind::RParen)
                        if c == want && *n >= 0 && *n <= u32::MAX as i64 =>
                    {
                        let n = *n as u32;
                        let item = if item_kind == PickKind::State {
                            PickedItem::State(n)
                        } else {
                            PickedItem::Province(n)
                        };
                        (item, 4)
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
        let (start, _) = span(sig[k]);
        let last_tok = sig[k + len - 1];
        let (_, end) = span(last_tok);
        // Name comments right after the value, on its line.
        let mut ext_end = end;
        let next_sig = sig[k + len];
        for t in &toks[last_tok + 1..next_sig] {
            let (s, e) = (t.span.start as usize, t.span.end as usize);
            if t.kind == TokenKind::BlockComment
                && !text[ext_end..e].contains('\n')
                && text[ext_end..s].trim().is_empty()
            {
                ext_end = e;
            } else {
                break;
            }
        }
        k += len;
        let comma_end = match &toks[sig[k]].kind {
            TokenKind::Comma if sig[k] != last => {
                let (_, e) = span(sig[k]);
                k += 1;
                Some(e)
            }
            // Items are separated by commas.
            _ if sig[k] != last => return None,
            _ => None,
        };
        slots.push(Slot {
            item,
            start,
            end,
            ext_end,
            comma_end,
        });
    }
    Some(Parsed {
        open: span(first).1,
        close: span(last).0,
        slots,
    })
}

/// The items of the literal list in `text[range]` (a field's value:
/// `[State(6) /* Flanders */, State(7)]`), for a list `kind`. `None` when
/// the value is not such a list (`coreStates`, `[capital]`, a single
/// value) or `kind` is not a list kind.
pub fn list_entries(text: &str, range: Range<usize>, kind: PickKind) -> Option<Vec<ListEntry>> {
    Some(
        parse(text, range, kind)?
            .slots
            .into_iter()
            .map(|s| ListEntry {
                item: s.item,
                range: s.start..s.end,
            })
            .collect(),
    )
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

/// The end of the line `at` is on, past its line break.
fn line_end_incl(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |i| at + i + 1)
}

/// Only blanks and comments in `text[range]`.
fn only_comments(text: &str, range: Range<usize>) -> bool {
    let (toks, diags) = lex_range(FileId(0), text, range.start, range.end);
    diags.is_empty()
        && toks
            .iter()
            .all(|t| t.kind.is_trivia() || t.kind == TokenKind::Eof)
}

/// The bytes to delete to take item `index` out of the literal list in
/// `text[range]`: the item, its name comments and its comma.
///
/// - An item on its own line (`State(6), // Flanders`) goes with its line.
/// - Inside a line, the item and what follows up to the next item go
///   (`[A /* a */, B]` → `[B]`); the last item takes the comma before it
///   (`[A, B /* b */]` → `[A]`).
/// - Without items left, the brackets are emptied (`[]`).
pub fn remove_entry(
    text: &str,
    range: Range<usize>,
    kind: PickKind,
    index: usize,
) -> Option<Range<usize>> {
    let p = parse(text, range, kind)?;
    let slot = p.slots.get(index)?;
    let sep_end = slot.sep_end();
    let ls = line_start(text, slot.start);
    let own_line = ls >= p.open
        && text[ls..slot.start].trim().is_empty()
        && only_comments(text, sep_end..line_end_incl(text, sep_end).min(p.close));
    let cut = if own_line && line_end_incl(text, sep_end) <= p.close {
        ls..line_end_incl(text, sep_end)
    } else if let Some(next) = p.slots.get(index + 1) {
        slot.start..next.start
    } else if let Some(prev) = index.checked_sub(1).and_then(|i| p.slots.get(i)) {
        prev.ext_end..sep_end
    } else {
        slot.start..sep_end
    };
    if p.slots.len() == 1 {
        let left = format!("{}{}", &text[p.open..cut.start], &text[cut.end..p.close]);
        if left.trim().is_empty() {
            return Some(p.open..p.close);
        }
    }
    Some(cut)
}

/// [`remove_entry`] as the edit on `file`.
pub fn remove_op(
    file: &Path,
    text: &str,
    range: Range<usize>,
    kind: PickKind,
    index: usize,
) -> Option<EditOp> {
    let cut = remove_entry(text, range, kind, index)?;
    Some(EditOp::ReplaceText {
        file: file.to_owned(),
        start: cut.start as u32,
        end: cut.end as u32,
        text: String::new(),
    })
}

// ---- names -------------------------------------------------------------------

/// Names, owners and colours of states, provinces and countries: from the
/// loaded map, else from the game data. Empty without either (the chips
/// show the raw values then).
#[derive(Clone, Default)]
pub struct PlaceLookup {
    map: Option<Arc<Map>>,
    names: Option<Arc<Names>>,
}

impl PlaceLookup {
    pub fn new(map: Option<Arc<Map>>, names: Option<Arc<Names>>) -> Self {
        PlaceLookup { map, names }
    }

    /// The map the shell shares ([`crate::shared::map`]) and the names of
    /// `game` (cached per game data).
    pub fn from_ctx(ctx: &egui::Context, game: Option<&Arc<march_gamepack::GameData>>) -> Self {
        PlaceLookup {
            map: crate::shared::map(ctx),
            names: game.map(|g| Names::cached(Some(g))),
        }
    }

    pub fn state_name(&self, id: u32) -> Option<String> {
        let from_map = self
            .map
            .as_ref()
            .and_then(|m| m.state(id))
            .filter(|s| !s.name.trim().is_empty() && s.name != s.key)
            .map(|s| s.name.clone());
        from_map.or_else(|| {
            self.names
                .as_ref()?
                .state(id)
                .filter(|n| !n.trim().is_empty() && !n.starts_with("STATE_"))
                .map(str::to_owned)
        })
    }

    /// The owner's tag at the start.
    pub fn state_owner(&self, id: u32) -> Option<String> {
        let from_map = self
            .map
            .as_ref()
            .and_then(|m| m.state(id))
            .and_then(|s| s.owner.clone());
        from_map.or_else(|| self.names.as_ref()?.owner(id).map(str::to_owned))
    }

    pub fn province_state(&self, id: u32) -> Option<u32> {
        let from_map = self.map.as_ref().and_then(|m| m.state_of(id));
        from_map.or_else(|| self.names.as_ref()?.state_of(id))
    }

    pub fn country_name(&self, tag: &str) -> Option<String> {
        let from_map = self
            .map
            .as_ref()
            .and_then(|m| m.country(tag))
            .filter(|c| !c.name.trim().is_empty() && c.name != c.tag)
            .map(|c| c.name.clone());
        from_map.or_else(|| {
            self.names
                .as_ref()?
                .country(tag)
                .filter(|n| !n.trim().is_empty() && *n != tag)
                .map(str::to_owned)
        })
    }

    /// The country's map colour.
    pub fn country_color(&self, tag: &str) -> Option<Color32> {
        let c = self.map.as_ref()?.country(tag)?;
        Some(Color32::from_rgb(c.color[0], c.color[1], c.color[2]))
    }

    /// The name shown on a chip, if known (`Flanders`, `Belgium`; a
    /// province: its state's name).
    pub fn name(&self, item: &PickedItem) -> Option<String> {
        match item {
            PickedItem::State(id) => self.state_name(*id),
            PickedItem::Province(id) => self.state_name(self.province_state(*id)?),
            PickedItem::Country(tag) => self.country_name(tag),
        }
    }

    /// What a chip says: the name, else the value as written (`State(6)`).
    pub fn label(&self, item: &PickedItem) -> String {
        self.name(item).unwrap_or_else(|| item.value())
    }

    /// The hover text: `State 6 · Flanders, owned by Belgium`,
    /// `Province 1234 · in Flanders (state 6)`, `BEL · Belgium`.
    pub fn tooltip(&self, item: &PickedItem) -> String {
        match item {
            PickedItem::State(id) => {
                let Some(name) = self.state_name(*id) else {
                    return format!("State {id}");
                };
                match self.state_owner(*id) {
                    Some(tag) => {
                        let owner = self.country_name(&tag).unwrap_or(tag);
                        format!("State {id} \u{b7} {name}, owned by {owner}")
                    }
                    None => format!("State {id} \u{b7} {name}"),
                }
            }
            PickedItem::Province(id) => match self
                .province_state(*id)
                .and_then(|s| Some((s, self.state_name(s)?)))
            {
                Some((s, name)) => format!("Province {id} \u{b7} in {name} (state {s})"),
                None => format!("Province {id}"),
            },
            PickedItem::Country(tag) => match self.country_name(tag) {
                Some(name) => format!("{tag} \u{b7} {name}"),
                None => tag.clone(),
            },
        }
    }
}

// ---- the widget ----------------------------------------------------------------

/// What the user did with the chips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipAction {
    /// × on item `n`.
    Remove(usize),
    /// "+ Add": open the map picker.
    Add,
}

const CHIP_H: f32 = 24.0;
const FLAG: Vec2 = vec2(18.0, 12.0);

/// `text` in one line, cut with "…" to `max_width`.
fn one_line(ui: &Ui, text: &str, font: FontId, color: Color32, max_width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width(max_width.max(8.0));
    ui.painter().layout_job(job)
}

/// The chips of `items`, a "+ Add" chip (accessible name `add_label`)
/// after them, wrapped over as many rows as the width needs. `flag` gives
/// a country's flag (else its map colour is shown as a swatch). The text
/// of each chip is its accessible label; × is a button named "Remove …".
pub fn place_chips(
    ui: &mut Ui,
    items: &[PickedItem],
    lookup: &PlaceLookup,
    flag: &dyn Fn(&str) -> Option<TextureHandle>,
    add_label: &str,
) -> Option<ChipAction> {
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        let row_width = ui.max_rect().width().max(40.0);
        for (i, item) in items.iter().enumerate() {
            if chip(ui, item, lookup, flag, row_width) {
                action = Some(ChipAction::Remove(i));
            }
        }
        if add_chip(ui, add_label).clicked() {
            action = Some(ChipAction::Add);
        }
    });
    action
}

/// One chip; `true` when its × was clicked.
fn chip(
    ui: &mut Ui,
    item: &PickedItem,
    lookup: &PlaceLookup,
    flag: &dyn Fn(&str) -> Option<TextureHandle>,
    row_width: f32,
) -> bool {
    let theme = Theme::current(ui.ctx());
    let p = &theme.palette;
    let label = lookup.label(item);
    let (pad, gap, x_w) = (8.0, 5.0, 16.0);
    let (tex, swatch) = match item {
        PickedItem::Country(tag) => match flag(tag) {
            Some(t) => (Some(t), None),
            None => (None, lookup.country_color(tag)),
        },
        _ => (None, None),
    };
    let lead = if tex.is_some() {
        FLAG.x + gap
    } else if swatch.is_some() {
        10.0 + gap
    } else {
        0.0
    };
    // Measured before it is placed: at most one row wide, the name cut.
    let fixed = pad * 2.0 + lead + gap + x_w;
    let font = theme.body_font(12.5);
    let galley = one_line(ui, &label, font, p.text, row_width - fixed);
    let width = (fixed + galley.size().x).min(row_width).ceil();
    let (rect, body) = ui.allocate_exact_size(vec2(width, CHIP_H), Sense::hover());
    let shown = label.clone();
    body.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, &shown));
    let x_rect = Rect::from_center_size(
        pos2(rect.right() - pad / 2.0 - x_w / 2.0, rect.center().y),
        Vec2::splat(x_w + 2.0),
    );
    let x = ui.interact(x_rect, body.id.with("remove"), Sense::click());
    let remove = format!("Remove {label}");
    let remove_name = remove.clone();
    x.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &remove_name));
    if ui.is_rect_visible(rect) {
        let hover = ui
            .ctx()
            .animate_bool_responsive(body.id, body.hovered() || x.hovered());
        let radius = CornerRadius::same((CHIP_H / 2.0) as u8);
        let stroke = crate::widgets::anim::lerp_color(p.border, p.accent, hover);
        ui.painter().rect(
            rect,
            radius,
            p.bg_input,
            Stroke::new(1.0, stroke),
            StrokeKind::Inside,
        );
        let mut at = rect.left() + pad;
        let cy = rect.center().y;
        if let Some(t) = &tex {
            let r = Rect::from_min_size(pos2(at, cy - FLAG.y / 2.0), FLAG);
            egui::Image::new(t)
                .corner_radius(CornerRadius::same(2))
                .paint_at(ui, r);
            ui.painter().rect_stroke(
                r,
                CornerRadius::same(2),
                Stroke::new(1.0, p.border),
                StrokeKind::Outside,
            );
            at += FLAG.x + gap;
        } else if let Some(c) = swatch {
            let r = Rect::from_center_size(pos2(at + 5.0, cy), Vec2::splat(10.0));
            ui.painter().rect(
                r,
                CornerRadius::same(2),
                c,
                Stroke::new(1.0, p.border),
                StrokeKind::Inside,
            );
            at += 10.0 + gap;
        }
        let gh = galley.size().y;
        ui.painter().galley(pos2(at, cy - gh / 2.0), galley, p.text);
        let xt = ui.ctx().animate_bool_responsive(x.id, x.hovered());
        if xt > 0.0 {
            ui.painter().circle_filled(
                x_rect.center(),
                x_w / 2.0,
                p.error.gamma_multiply(0.85 * xt),
            );
        }
        // White on the red disc when hovered.
        ui.painter().text(
            x_rect.center(),
            egui::Align2::CENTER_CENTER,
            icons::X,
            FontId::proportional(11.0),
            crate::widgets::anim::lerp_color(p.text_weak, Color32::WHITE, xt),
        );
    }
    let clicked = x.clicked();
    if x.hovered() {
        x.on_hover_text(remove);
    } else {
        body.on_hover_text(lookup.tooltip(item));
    }
    clicked
}

/// The dashed "+ Add" chip.
fn add_chip(ui: &mut Ui, label: &str) -> Response {
    let theme = Theme::current(ui.ctx());
    let p = &theme.palette;
    let text = format!("{}  Add", icons::PLUS);
    let galley = ui
        .painter()
        .layout_no_wrap(text, theme.body_font(12.5), p.accent);
    let size = vec2((galley.size().x + 18.0).ceil(), CHIP_H);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
        let radius = CornerRadius::same((CHIP_H / 2.0) as u8);
        let fill = crate::widgets::anim::lerp_color(Color32::TRANSPARENT, p.accent_soft, t);
        ui.painter().rect_filled(rect, radius, fill);
        dashed_pill(ui, rect.shrink(0.5), p.accent.gamma_multiply(0.7));
        let gs = galley.size();
        ui.painter()
            .galley(rect.center() - gs / 2.0, galley, p.accent);
    }
    resp.on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A dashed outline around a pill.
fn dashed_pill(ui: &Ui, r: Rect, color: Color32) {
    let rad = r.height() / 2.0;
    let stroke = Stroke::new(1.0, color);
    let painter = ui.painter();
    let (l, rr) = (r.left() + rad, r.right() - rad);
    for y in [r.top(), r.bottom()] {
        let mut x = l;
        while x < rr {
            let e = (x + 4.0).min(rr);
            painter.line_segment([pos2(x, y), pos2(e, y)], stroke);
            x += 7.0;
        }
    }
    // The round ends, in short arcs.
    for (cx, from) in [(l, 0.5), (rr, -0.5)] {
        let c = pos2(cx, r.center().y);
        for k in 0..4 {
            let a0 = std::f32::consts::PI * (from + k as f32 * 0.25);
            let a1 = a0 + std::f32::consts::PI * 0.15;
            let pt = |a: f32| c + vec2(a.cos(), a.sin()) * rad;
            painter.line_segment([pt(a0), pt(a1)], stroke);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(text: &str, kind: PickKind) -> Option<Vec<PickedItem>> {
        list_entries(text, 0..text.len(), kind).map(|v| v.into_iter().map(|e| e.item).collect())
    }

    fn remove(text: &str, kind: PickKind, index: usize) -> String {
        let cut = remove_entry(text, 0..text.len(), kind, index).unwrap();
        let after = format!("{}{}", &text[..cut.start], &text[cut.end..]);
        // What is left still reads as a list.
        assert!(
            list_entries(&after, 0..after.len(), kind).is_some(),
            "{after}"
        );
        after
    }

    #[test]
    fn reads_literal_lists() {
        use PickedItem::*;
        assert_eq!(
            entries("[State(6) /* Flanders */, State(7)]", PickKind::States),
            Some(vec![State(6), State(7)])
        );
        assert_eq!(
            entries("[BEL, HOL, LUX,]", PickKind::Countries),
            Some(vec![
                Country("BEL".into()),
                Country("HOL".into()),
                Country("LUX".into())
            ])
        );
        assert_eq!(
            entries(
                "[\n  Province(12), // a\n  Province(13)\n]",
                PickKind::Provinces
            ),
            Some(vec![Province(12), Province(13)])
        );
        assert_eq!(entries("[]", PickKind::States), Some(vec![]));
        // Not plain literals: the caller keeps its text box.
        for (t, k) in [
            ("coreStates", PickKind::States),
            ("[capital]", PickKind::States),
            ("[State(6) + 1]", PickKind::States),
            ("[State(6) State(7)]", PickKind::States),
            ("[Province(6)]", PickKind::States),
            ("[root, BEL]", PickKind::Countries),
            ("State(6)", PickKind::States),
            ("[State(6)]", PickKind::State),
            ("[State(6)", PickKind::States),
        ] {
            assert_eq!(entries(t, k), None, "{t}");
        }
    }

    #[test]
    fn entry_ranges_are_document_ranges() {
        let doc = "x = [State(6) /* Flanders */, State(77)]\n";
        let s = doc.find('[').unwrap();
        let e = doc.rfind(']').unwrap() + 1;
        let got = list_entries(doc, s..e, PickKind::States).unwrap();
        assert_eq!(&doc[got[0].range.clone()], "State(6)");
        assert_eq!(&doc[got[1].range.clone()], "State(77)");
    }

    #[test]
    fn removing_inline_items() {
        let k = PickKind::States;
        let t = "[State(6) /* Flanders */, State(7) /* Wallonia */, State(8)]";
        assert_eq!(remove(t, k, 0), "[State(7) /* Wallonia */, State(8)]");
        assert_eq!(remove(t, k, 1), "[State(6) /* Flanders */, State(8)]");
        assert_eq!(
            remove(t, k, 2),
            "[State(6) /* Flanders */, State(7) /* Wallonia */]"
        );
        assert_eq!(remove("[State(6) /* Flanders */]", k, 0), "[]");
        assert_eq!(remove("[State(6),]", k, 0), "[]");
        assert_eq!(remove("[BEL, HOL,]", PickKind::Countries, 1), "[BEL]");
        assert!(remove_entry(t, 0..t.len(), k, 3).is_none());
    }

    #[test]
    fn removing_items_on_their_own_lines() {
        let k = PickKind::States;
        let t =
            "[\n    State(6), // Flanders\n    State(7), // Wallonia\n    State(8) // Antwerp\n]";
        assert_eq!(
            remove(t, k, 0),
            "[\n    State(7), // Wallonia\n    State(8) // Antwerp\n]"
        );
        assert_eq!(
            remove(t, k, 1),
            "[\n    State(6), // Flanders\n    State(8) // Antwerp\n]"
        );
        assert_eq!(
            remove(t, k, 2),
            "[\n    State(6), // Flanders\n    State(7), // Wallonia\n]"
        );
        assert_eq!(remove("[\n    State(6) // Flanders\n]", k, 0), "[]");
        // A comment of the list's own stays.
        assert_eq!(
            remove("[\n    // Coast\n    State(6), // Flanders\n]", k, 0),
            "[\n    // Coast\n]"
        );
        // Mixed: the first item shares the bracket's line.
        assert_eq!(
            remove("[State(6), // Flanders\n    State(7)]", k, 0),
            "[State(7)]"
        );
        assert_eq!(
            remove("[State(6), // Flanders\n    State(7)]", k, 1),
            "[State(6)]"
        );
    }

    #[test]
    fn labels_and_tooltips_fall_back_to_raw_values() {
        let none = PlaceLookup::default();
        assert_eq!(none.label(&PickedItem::State(6)), "State(6)");
        assert_eq!(none.label(&PickedItem::Country("BEL".into())), "BEL");
        assert_eq!(none.tooltip(&PickedItem::State(6)), "State 6");
        assert_eq!(none.tooltip(&PickedItem::Province(12)), "Province 12");
    }

    #[test]
    fn labels_and_tooltips_from_the_map() {
        let map = Map::build(march_map::MapInput {
            image: march_map::RgbImage {
                width: 1,
                height: 1,
                pixels: vec![[1, 2, 3]],
            },
            provinces: vec![march_map::ProvinceDef {
                id: 12,
                color: [1, 2, 3],
                kind: march_map::ProvinceKind::Land,
                coastal: None,
                terrain: "plains".into(),
                continent: 1,
            }],
            states: vec![
                march_map::State {
                    id: 6,
                    key: "STATE_6".into(),
                    name: "Flanders".into(),
                    provinces: vec![12],
                    owner: Some("BEL".into()),
                    ..Default::default()
                },
                march_map::State {
                    id: 9,
                    key: "STATE_9".into(),
                    name: "STATE_9".into(),
                    ..Default::default()
                },
            ],
            countries: vec![march_map::Country {
                tag: "BEL".into(),
                name: "Belgium".into(),
                color: [200, 160, 40],
                capital: Some(6),
            }],
            ..Default::default()
        });
        let l = PlaceLookup::new(Some(Arc::new(map)), None);
        assert_eq!(l.label(&PickedItem::State(6)), "Flanders");
        assert_eq!(
            l.tooltip(&PickedItem::State(6)),
            "State 6 \u{b7} Flanders, owned by Belgium"
        );
        // Unlocalised and unknown ids show the value.
        assert_eq!(l.label(&PickedItem::State(9)), "State(9)");
        assert_eq!(l.label(&PickedItem::State(99)), "State(99)");
        assert_eq!(l.label(&PickedItem::Province(12)), "Flanders");
        assert_eq!(
            l.tooltip(&PickedItem::Province(12)),
            "Province 12 \u{b7} in Flanders (state 6)"
        );
        assert_eq!(l.label(&PickedItem::Country("BEL".into())), "Belgium");
        assert_eq!(
            l.tooltip(&PickedItem::Country("BEL".into())),
            "BEL \u{b7} Belgium"
        );
        assert!(l.country_color("BEL").is_some());
        assert_eq!(l.label(&PickedItem::Country("XXX".into())), "XXX");
    }
}
