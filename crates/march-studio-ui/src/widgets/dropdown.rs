//! A dropdown with a search box, groups, icons and keyboard navigation.

use super::anim::{hover_t, lerp_color};
use super::focus_ring;
use crate::{Theme, icons};
use egui::{
    Align2, FontId, Key, PopupCloseBehavior, Response, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    pos2, vec2,
};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DropdownItem {
    pub label: String,
    pub icon: Option<String>,
    /// Faint text after the label (an ID, a type).
    pub detail: Option<String>,
    /// Items with the same group are listed under one caption.
    pub group: Option<String>,
}

impl DropdownItem {
    pub fn new(label: impl Into<String>) -> Self {
        DropdownItem {
            label: label.into(),
            ..Default::default()
        }
    }

    pub fn icon(mut self, icon: &str) -> Self {
        self.icon = Some(icon.to_owned());
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }
}

fn is_subsequence(needle: &str, hay: &str) -> bool {
    let mut it = hay.chars();
    needle.chars().all(|c| it.any(|h| h == c))
}

fn word_starts(hay: &str) -> impl Iterator<Item = usize> + '_ {
    hay.char_indices().filter_map(move |(i, c)| {
        let prev = hay[..i].chars().next_back();
        let boundary = match prev {
            None => true,
            Some(p) => !p.is_alphanumeric() || (p.is_lowercase() && c.is_uppercase()),
        };
        boundary.then_some(i)
    })
}

/// Indices of `items` matching `query`, best first: label prefix, then a
/// word in the label starting with it, then a substring of label or detail,
/// then the query's letters in order. Ties keep the items' order. Case is
/// ignored; an empty query keeps everything.
pub fn filter_items(items: &[DropdownItem], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..items.len()).collect();
    }
    let mut scored: Vec<(u8, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let label = item.label.to_lowercase();
            let detail = item.detail.as_deref().unwrap_or("").to_lowercase();
            let score = if label.starts_with(&q) {
                0
            } else if word_starts(&item.label)
                .any(|s| item.label[s..].to_lowercase().starts_with(&q))
            {
                1
            } else if label.contains(&q) || detail.contains(&q) {
                2
            } else if is_subsequence(&q, &label) {
                3
            } else {
                return None;
            };
            Some((score, i))
        })
        .collect();
    scored.sort_by_key(|&(s, i)| (s, i));
    scored.into_iter().map(|(_, i)| i).collect()
}

#[derive(Clone, Default)]
struct DropState {
    query: String,
    highlight: usize,
    focus_search: bool,
}

/// A button showing the selected item; opens a searchable list.
pub struct SearchDropdown<'a> {
    id_salt: egui::Id,
    selected: &'a mut Option<usize>,
    items: &'a [DropdownItem],
    placeholder: &'a str,
    width: Option<f32>,
}

impl<'a> SearchDropdown<'a> {
    pub fn new(
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        selected: &'a mut Option<usize>,
        items: &'a [DropdownItem],
    ) -> Self {
        SearchDropdown {
            id_salt: egui::Id::unique(id_salt),
            selected,
            items,
            placeholder: "Choose…",
            width: None,
        }
    }

    pub fn placeholder(mut self, text: &'a str) -> Self {
        self.placeholder = text;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// The response is `changed()` when a new item was picked.
    pub fn show(self, ui: &mut Ui) -> Response {
        let theme = Theme::current(ui.ctx());
        let p = &theme.palette;
        let w = self.width.unwrap_or_else(|| ui.available_width()).max(80.0);
        let h = ui.spacing().interact_size.y.max(26.0);
        let id = ui.make_persistent_id(self.id_salt);
        let (rect, mut resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        let open = egui::Popup::is_id_open(ui.ctx(), id.with("popup"));
        let t = hover_t(ui, resp.id, resp.hovered() || open);
        let painter = ui.painter();
        painter.rect(
            rect,
            theme.radius(),
            p.bg_input,
            Stroke::new(
                theme.metrics.border_width,
                if open {
                    p.accent
                } else {
                    lerp_color(p.border, p.border_strong, t)
                },
            ),
            StrokeKind::Inside,
        );
        let current = self.selected.and_then(|i| self.items.get(i));
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::ComboBox,
                ui.is_enabled(),
                current.map_or(self.placeholder, |c| c.label.as_str()),
            )
        });
        let mut x = rect.left() + 8.0;
        if let Some(icon) = current.and_then(|c| c.icon.as_deref()) {
            let r = painter.text(
                pos2(x, rect.center().y),
                Align2::LEFT_CENTER,
                icon,
                FontId::proportional(14.0),
                p.accent,
            );
            x = r.right() + 6.0;
        }
        let (text, color) = match current {
            Some(c) => (c.label.as_str(), p.text),
            None => (self.placeholder, p.text_faint),
        };
        let mut job = egui::text::LayoutJob::simple_singleline(
            text.to_owned(),
            theme.body_font(theme.metrics.body_size),
            color,
        );
        job.wrap.max_width = rect.right() - 26.0 - x;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let g = painter.layout_job(job);
        painter.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, color);
        painter.text(
            pos2(rect.right() - 9.0, rect.center().y),
            Align2::RIGHT_CENTER,
            icons::CARET_DOWN,
            FontId::proportional(12.0),
            lerp_color(p.text_faint, p.text, t),
        );
        focus_ring(ui, &resp, rect, theme.radius());

        let state_id = id.with("state");
        if resp.clicked() {
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    state_id,
                    DropState {
                        query: String::new(),
                        highlight: 0,
                        focus_search: true,
                    },
                )
            });
        }
        let mut picked = None;
        egui::Popup::from_toggle_button_response(&resp)
            .id(id.with("popup"))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .width(w.max(180.0))
            .show(|ui| {
                let mut st: DropState = ui.ctx().data(|d| d.get_temp(state_id)).unwrap_or_default();
                let search = super::search_input(ui, &mut st.query, "Search…");
                if st.focus_search {
                    search.request_focus();
                    st.focus_search = false;
                }
                if search.changed() {
                    st.highlight = 0;
                }
                let matches = filter_items(self.items, &st.query);
                let (down, up, enter, esc) = ui.input(|i| {
                    (
                        i.key_pressed(Key::ArrowDown),
                        i.key_pressed(Key::ArrowUp),
                        i.key_pressed(Key::Enter),
                        i.key_pressed(Key::Escape),
                    )
                });
                if down {
                    st.highlight = (st.highlight + 1).min(matches.len().saturating_sub(1));
                }
                if up {
                    st.highlight = st.highlight.saturating_sub(1);
                }
                if enter && let Some(&i) = matches.get(st.highlight) {
                    picked = Some(i);
                }
                ui.add_space(4.0);
                ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    if matches.is_empty() {
                        ui.label(egui::RichText::new("No matches").color(p.text_faint));
                    }
                    let grouped = st.query.trim().is_empty();
                    let mut last_group: Option<&str> = None;
                    for (row, &i) in matches.iter().enumerate() {
                        let item = &self.items[i];
                        if grouped && item.group.as_deref() != last_group {
                            if let Some(g) = item.group.as_deref() {
                                ui.add_space(2.0);
                                super::caption(ui, g);
                            }
                            last_group = item.group.as_deref();
                        }
                        let r = item_row(
                            ui,
                            &theme,
                            item,
                            Some(i) == *self.selected,
                            row == st.highlight,
                        );
                        if row == st.highlight && (down || up) {
                            r.scroll_to_me(None);
                        }
                        if r.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                            st.highlight = row;
                        }
                        if r.clicked() {
                            picked = Some(i);
                        }
                    }
                });
                if picked.is_some() || esc {
                    ui.close();
                }
                ui.ctx().data_mut(|d| d.insert_temp(state_id, st));
            });
        if let Some(i) = picked
            && *self.selected != Some(i)
        {
            *self.selected = Some(i);
            resp.mark_changed();
        }
        resp
    }
}

fn item_row(
    ui: &mut Ui,
    theme: &Theme,
    item: &DropdownItem,
    selected: bool,
    highlighted: bool,
) -> Response {
    let p = &theme.palette;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    let painter = ui.painter();
    if highlighted {
        painter.rect_filled(rect, theme.radius_small(), p.bg_raised);
    }
    let mut x = rect.left() + 6.0;
    let icon_color = if selected { p.accent } else { p.text_weak };
    if let Some(icon) = &item.icon {
        painter.text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            icon,
            FontId::proportional(14.0),
            icon_color,
        );
    }
    x += if item.icon.is_some() { 22.0 } else { 0.0 };
    let color = if selected { p.accent } else { p.text };
    let r = painter.text(
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        &item.label,
        theme.body_font(theme.metrics.body_size),
        color,
    );
    if let Some(d) = &item.detail {
        let g = painter.layout_no_wrap(d.clone(), FontId::monospace(11.0), p.text_faint);
        // Only when it fits before the check mark.
        if r.right() + 8.0 + g.size().x < rect.right() - 24.0 {
            painter.galley(
                pos2(r.right() + 8.0, rect.center().y - g.size().y / 2.0),
                g,
                p.text_faint,
            );
        }
    }
    if selected {
        painter.text(
            pos2(rect.right() - 6.0, rect.center().y),
            Align2::RIGHT_CENTER,
            icons::CHECK,
            FontId::proportional(13.0),
            p.accent,
        );
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(labels: &[&str]) -> Vec<DropdownItem> {
        labels.iter().map(|l| DropdownItem::new(*l)).collect()
    }

    #[test]
    fn filter_items_ranks_prefix_then_word_then_substring_then_subsequence() {
        let it = items(&[
            "Add political power",  // subsequence "pp"? no: contains "power"
            "Power balance",        // prefix "pow"
            "Set power",            // word start
            "Superpower",           // substring
            "Pinned option weight", // subsequence p-o-w
            "Stability",
        ]);
        assert_eq!(filter_items(&it, "pow"), vec![1, 0, 2, 3, 4]);
        assert_eq!(filter_items(&it, "STAB"), vec![5]);
        assert!(filter_items(&it, "zzz").is_empty());
    }

    #[test]
    fn filter_items_empty_query_keeps_all() {
        let it = items(&["b", "a"]);
        assert_eq!(filter_items(&it, "  "), vec![0, 1]);
    }

    #[test]
    fn filter_items_matches_detail_and_camel_case_words() {
        let it = vec![
            DropdownItem::new("Belgium").detail("BEL"),
            DropdownItem::new("addPoliticalPower"),
        ];
        assert_eq!(filter_items(&it, "bel"), vec![0]);
        assert_eq!(filter_items(&it, "political"), vec![1]);
    }
}
