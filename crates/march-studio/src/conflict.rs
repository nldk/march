//! A file changed on disk while it has unsaved Studio changes (spec §8b):
//! the queue of such files and the line diff the dialog can show.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct ConflictQueue {
    files: VecDeque<PathBuf>,
    /// The dialog shows the diff for the front file.
    pub show_diff: bool,
}

impl ConflictQueue {
    pub fn push(&mut self, file: PathBuf) {
        if !self.files.contains(&file) {
            self.files.push_back(file);
        }
    }
    pub fn front(&self) -> Option<&Path> {
        self.files.front().map(PathBuf::as_path)
    }
    /// The front file was resolved.
    pub fn pop(&mut self) {
        self.files.pop_front();
        self.show_diff = false;
    }
    pub fn len(&self) -> usize {
        self.files.len()
    }
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffTag {
    Same,
    /// Only in the Studio's version.
    Mine,
    /// Only in the file on disk.
    Disk,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub tag: DiffTag,
    pub text: String,
}

/// Line diff from the file on disk to the Studio's text.
pub fn line_diff(mine: &str, disk: &str) -> Vec<DiffLine> {
    use similar::{ChangeTag, TextDiff};
    TextDiff::from_lines(disk, mine)
        .iter_all_changes()
        .map(|c| DiffLine {
            tag: match c.tag() {
                ChangeTag::Equal => DiffTag::Same,
                ChangeTag::Insert => DiffTag::Mine,
                ChangeTag::Delete => DiffTag::Disk,
            },
            text: c.value().trim_end_matches(['\n', '\r']).to_owned(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflict_diff_marks_changed_lines() {
        let d = line_diff("a\nmine\nc\n", "a\ndisk\nc\n");
        let tags: Vec<(DiffTag, &str)> = d.iter().map(|l| (l.tag, l.text.as_str())).collect();
        assert_eq!(
            tags,
            [
                (DiffTag::Same, "a"),
                (DiffTag::Disk, "disk"),
                (DiffTag::Mine, "mine"),
                (DiffTag::Same, "c"),
            ]
        );
    }

    #[test]
    fn queue_dedupes_and_pops_in_order() {
        let mut q = ConflictQueue::default();
        q.push("a".into());
        q.push("b".into());
        q.push("a".into());
        assert_eq!(q.len(), 2);
        q.show_diff = true;
        q.pop();
        assert_eq!(q.front(), Some(Path::new("b")));
        assert!(!q.show_diff);
    }
}
