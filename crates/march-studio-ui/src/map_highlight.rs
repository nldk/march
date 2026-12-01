//! Objects to highlight on the Map tab (Studio part 2, "filter preview").
//!
//! A generic request any view can make through
//! [`StudioCtx::highlight`](crate::StudioCtx::highlight): the code tab sets
//! it from the `for (s in states where (…))` under the cursor, the
//! Inspector from a selected loop row. The map view draws it (tinted fill,
//! outline and a count badge) and [`MapHighlight::show_on_map`] asks the
//! shell to open/focus the Map tab and the view to fit the camera to it.
//!
//! [`filter_preview`] turns the check's recorded `where` results
//! (`CheckOutput::symbols.filters`, exactly what the build kept) into a
//! highlight.

use crate::{PickKind, Picked};
use march_diagnostics::FileId;
use march_edit::Workspace;
use std::ops::Range;
use std::path::Path;

/// What to highlight and how to describe it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Highlight {
    /// The objects: `Picked::States`, `Provinces` or `Countries`.
    pub objects: Picked,
    /// The count badge: `12 states match`.
    pub label: String,
    /// A caveat shown under the badge (`some states could not be
    /// evaluated`), if any.
    pub note: Option<String>,
}

impl Highlight {
    /// A highlight of `objects` with the usual badge (`12 states match`).
    pub fn new(objects: Picked) -> Highlight {
        let label = match_label(&objects);
        Highlight {
            objects,
            label,
            note: None,
        }
    }

    /// How many objects are highlighted.
    pub fn len(&self) -> usize {
        match &self.objects {
            Picked::States(v) | Picked::Provinces(v) => v.len(),
            Picked::Countries(v) => v.len(),
            Picked::State(_) | Picked::Province(_) | Picked::Country(_) => 1,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The single-object kind of what is highlighted.
    pub fn kind(&self) -> PickKind {
        match &self.objects {
            Picked::State(_) | Picked::States(_) => PickKind::State,
            Picked::Province(_) | Picked::Provinces(_) => PickKind::Province,
            Picked::Country(_) | Picked::Countries(_) => PickKind::Country,
        }
    }
}

/// `12 states match`, `1 province matches`, `No countries match`.
pub fn match_label(objects: &Picked) -> String {
    let (n, one, many) = match objects {
        Picked::States(v) => (v.len(), "state", "states"),
        Picked::Provinces(v) => (v.len(), "province", "provinces"),
        Picked::Countries(v) => (v.len(), "country", "countries"),
        Picked::State(_) => (1, "state", "states"),
        Picked::Province(_) => (1, "province", "provinces"),
        Picked::Country(_) => (1, "country", "countries"),
    };
    match n {
        0 => format!("No {many} match"),
        1 => format!("1 {one} matches"),
        n => format!("{n} {many} match"),
    }
}

/// The current highlight request (the shell owns one; views get it in
/// `StudioCtx`).
#[derive(Debug, Default)]
pub struct MapHighlight {
    current: Option<Highlight>,
    generation: u64,
    show: bool,
    fit: bool,
}

impl MapHighlight {
    /// Replaces the highlight (`None` clears it). Setting the same value
    /// again changes nothing (no rebuild in the map view).
    pub fn set(&mut self, highlight: Option<Highlight>) {
        if self.current != highlight {
            self.current = highlight;
            self.generation += 1;
        }
    }

    pub fn clear(&mut self) {
        self.set(None);
    }

    pub fn get(&self) -> Option<&Highlight> {
        self.current.as_ref()
    }

    /// Bumped on every change: views compare it to rebuild what they draw.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// "Show on map": the shell opens/focuses the Map tab
    /// ([`MapHighlight::take_show`]) and the map view fits its camera to
    /// the highlight ([`MapHighlight::take_fit`]).
    pub fn show_on_map(&mut self) {
        self.show = true;
        self.fit = true;
    }

    /// For the shell: whether the Map tab should be opened/focused.
    pub fn take_show(&mut self) -> bool {
        std::mem::take(&mut self.show)
    }

    /// For the map view: whether to fit the camera to the highlight.
    pub fn take_fit(&mut self) -> bool {
        std::mem::take(&mut self.fit)
    }
}

/// A `where` filter under the cursor, as the last check evaluated it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterPreview {
    pub highlight: Highlight,
    /// Byte range of the `for` statement in the file.
    pub span: Range<u32>,
    /// The loop variable and the filter as written (`s`, `s.owner == BEL`).
    pub var: String,
    pub filter: String,
}

/// What [`filter_preview`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Preview {
    /// The text changed since the last check (or no check yet): keep what
    /// is shown until the check catches up.
    Stale,
    /// No `for … where` over game objects that the build evaluates here
    /// (loops the game runs, like `ownedStates`, are not previewed).
    Nothing,
    Filter(FilterPreview),
}

/// The filter of the innermost `for (x in <states|provinces|countries>
/// where (…))` containing byte `offset` of `file` (project-relative), from
/// the workspace's latest check.
pub fn filter_preview(ws: &Workspace, file: &Path, offset: u32) -> Preview {
    let (Some(doc), Some(snap)) = (ws.document(file), ws.latest_check()) else {
        return Preview::Stale;
    };
    if doc.version > snap.version {
        return Preview::Stale;
    }
    let Some(out) = &snap.output else {
        return Preview::Nothing;
    };
    let Some(id) = file_id(&out.files, file) else {
        return Preview::Nothing;
    };
    let Some(f) = out.symbols.filter_at(id, offset) else {
        return Preview::Nothing;
    };
    let nums = || f.ids.iter().filter_map(|s| s.parse().ok()).collect();
    let (objects, many) = match f.kind.as_deref() {
        Some("State") => (Picked::States(nums()), "states"),
        Some("Province") => (Picked::Provinces(nums()), "provinces"),
        Some("Country") => (Picked::Countries(f.ids.clone()), "countries"),
        _ => return Preview::Nothing,
    };
    let mut highlight = Highlight::new(objects);
    let mut notes = Vec::new();
    if f.total == 0 {
        notes.push(format!(
            "no {many} in the game data (is the game installed?)"
        ));
    }
    if f.runs > 1 {
        notes.push(format!("all {} evaluations of this loop", f.runs));
    }
    if f.unknown {
        notes.push(format!("some {many} could not be evaluated"));
    }
    if !notes.is_empty() {
        let mut note = notes.join("; ");
        if let Some(c) = note.get_mut(0..1) {
            c.make_ascii_uppercase();
        }
        highlight.note = Some(note);
    }
    let text = |r: Range<usize>| doc.text.get(r).unwrap_or_default().to_owned();
    Preview::Filter(FilterPreview {
        highlight,
        span: f.span.start..f.span.end,
        var: f.var.clone(),
        filter: text(f.filter.start as usize..f.filter.end as usize),
    })
}

fn file_id(files: &std::collections::BTreeMap<FileId, String>, file: &Path) -> Option<FileId> {
    files
        .iter()
        .find(|(_, p)| Path::new(p.as_str()) == file)
        .or_else(|| {
            files
                .iter()
                .find(|(_, p)| Path::new(p.as_str()).ends_with(file))
        })
        .map(|(id, _)| *id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_count_and_agree() {
        assert_eq!(
            match_label(&Picked::States(vec![1, 2, 3])),
            "3 states match"
        );
        assert_eq!(
            match_label(&Picked::Provinces(vec![9])),
            "1 province matches"
        );
        assert_eq!(
            match_label(&Picked::Countries(vec![])),
            "No countries match"
        );
        let h = Highlight::new(Picked::Countries(vec!["BEL".into(), "HOL".into()]));
        assert_eq!(h.label, "2 countries match");
        assert_eq!(h.len(), 2);
        assert_eq!(h.kind(), PickKind::Country);
    }

    #[test]
    fn highlight_state_changes_only_on_new_values() {
        let mut m = MapHighlight::default();
        assert!(m.get().is_none());
        let g0 = m.generation();
        let h = Highlight::new(Picked::States(vec![6, 7]));
        m.set(Some(h.clone()));
        assert_eq!(m.get(), Some(&h));
        let g1 = m.generation();
        assert!(g1 > g0);
        m.set(Some(h.clone()));
        assert_eq!(m.generation(), g1, "same value: no change");
        m.clear();
        assert!(m.get().is_none());
        assert!(m.generation() > g1);
    }

    #[test]
    fn show_on_map_is_taken_once_by_each_side() {
        let mut m = MapHighlight::default();
        assert!(!m.take_show() && !m.take_fit());
        m.show_on_map();
        assert!(m.take_show());
        assert!(!m.take_show());
        assert!(m.take_fit());
        assert!(!m.take_fit());
    }
}
