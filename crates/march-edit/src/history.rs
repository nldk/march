//! Per-file undo/redo: each entry is one text replacement and its inverse.
//! Entries of one gesture over several files share a group id, so the
//! workspace can undo and redo them together.

use std::time::{Duration, Instant};

/// Typing (`ReplaceText` inserts) within this time of the previous insert,
/// right after it, joins its undo entry.
const COALESCE: Duration = Duration::from_secs(1);

/// `text[start..start + old.len()]` became `new`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Change {
    pub start: usize,
    pub old: String,
    pub new: String,
}

impl Change {
    /// The smallest single replacement turning `before` into `after`.
    pub fn diff(before: &str, after: &str) -> Change {
        let max = before.len().min(after.len());
        let mut p = before
            .bytes()
            .zip(after.bytes())
            .take_while(|(a, b)| a == b)
            .count()
            .min(max);
        while !before.is_char_boundary(p) || !after.is_char_boundary(p) {
            p -= 1;
        }
        let mut s = before
            .bytes()
            .rev()
            .zip(after.bytes().rev())
            .take_while(|(a, b)| a == b)
            .count()
            .min(max - p);
        while !before.is_char_boundary(before.len() - s) || !after.is_char_boundary(after.len() - s)
        {
            s -= 1;
        }
        Change {
            start: p,
            old: before[p..before.len() - s].to_owned(),
            new: after[p..after.len() - s].to_owned(),
        }
    }

    pub fn apply(&self, text: &str) -> String {
        crate::doc::splice(text, self.start, self.start + self.old.len(), &self.new)
    }

    pub fn inverse(&self) -> Change {
        Change {
            start: self.start,
            old: self.new.clone(),
            new: self.old.clone(),
        }
    }
}

#[derive(Debug, Clone)]
struct Entry {
    change: Change,
    at: Instant,
    typing: bool,
    /// The gesture over several files this entry belongs to.
    group: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct History {
    undo: Vec<Entry>,
    redo: Vec<(Change, Option<u64>)>,
}

impl History {
    /// Records an applied change; clears redo. `typing` entries coalesce.
    pub fn record(&mut self, change: Change, typing: bool, group: Option<u64>) {
        self.redo.clear();
        let now = Instant::now();
        if typing
            && group.is_none()
            && change.old.is_empty()
            && let Some(last) = self.undo.last_mut()
            && last.typing
            && now.duration_since(last.at) < COALESCE
            && change.start == last.change.start + last.change.new.len()
        {
            last.change.new.push_str(&change.new);
            last.at = now;
            return;
        }
        self.undo.push(Entry {
            change,
            at: now,
            typing,
            group,
        });
    }

    /// The group of the entry [`History::undo`] would undo.
    pub fn undo_group(&self) -> Option<u64> {
        self.undo.last()?.group
    }

    /// The group of the entry [`History::redo`] would redo.
    pub fn redo_group(&self) -> Option<u64> {
        self.redo.last()?.1
    }

    /// The change to apply to undo the last entry (moved to redo).
    pub fn undo(&mut self) -> Option<Change> {
        let e = self.undo.pop()?;
        self.redo.push((e.change.clone(), e.group));
        Some(e.change.inverse())
    }

    /// The change to apply to redo (moved back to undo).
    pub fn redo(&mut self) -> Option<Change> {
        let (c, group) = self.redo.pop()?;
        self.undo.push(Entry {
            change: c.clone(),
            at: Instant::now(),
            typing: false,
            group,
        });
        Some(c)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_is_minimal_and_round_trips() {
        let c = Change::diff("abcdef", "abXYef");
        assert_eq!(
            c,
            Change {
                start: 2,
                old: "cd".into(),
                new: "XY".into()
            }
        );
        assert_eq!(c.apply("abcdef"), "abXYef");
        assert_eq!(c.inverse().apply("abXYef"), "abcdef");
        let c = Change::diff("aaa", "aaaa");
        assert_eq!(c.apply("aaa"), "aaaa");
        let c = Change::diff("é", "è");
        assert_eq!(c.apply("é"), "è");
        assert_eq!(c.inverse().apply("è"), "é");
    }
}
