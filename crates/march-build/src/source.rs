//! All files diagnostics can point into: `mod.toml` (always `FileId(0)` once
//! a project is loaded), the project's `.march` files and library sources.

use march_diagnostics::{FileId, LineIndex, Span};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// `mod.toml` or another project file (asset images, translation CSVs).
    Manifest,
    /// A `.march` file of the project itself.
    Own,
    /// A `.march` file of a library; names get the library prefix.
    Library {
        name: String,
        version: semver::Version,
    },
    /// A `.march` file of the game pack's `lib/` (construct declarations),
    /// registered so diagnostics in it render with its path.
    PackLib { pack: String },
}

#[derive(Debug, Clone)]
pub struct SourceFile {
    pub id: FileId,
    /// Shown in diagnostics: relative to the project root (libraries:
    /// `<lib>@<version>/src/…`), forward slashes.
    pub display: String,
    /// Absolute path on disk.
    pub path: PathBuf,
    pub text: String,
    pub origin: Origin,
    pub lines: LineIndex,
}

#[derive(Debug, Clone, Default)]
pub struct SourceDb {
    files: Vec<SourceFile>,
}

impl SourceDb {
    pub fn add(
        &mut self,
        display: impl Into<String>,
        path: PathBuf,
        text: String,
        origin: Origin,
    ) -> FileId {
        let id = FileId(self.files.len() as u32);
        let lines = LineIndex::new(&text);
        self.files.push(SourceFile {
            id,
            display: display.into(),
            path,
            text,
            origin,
            lines,
        });
        id
    }

    pub fn get(&self, id: FileId) -> Option<&SourceFile> {
        self.files.get(id.0 as usize)
    }

    /// The file at `path` on disk, if registered.
    pub fn find_path(&self, path: &std::path::Path) -> Option<FileId> {
        self.files.iter().find(|f| f.path == path).map(|f| f.id)
    }

    pub fn files(&self) -> &[SourceFile] {
        &self.files
    }

    /// `.march` files (own and library), in `FileId` order.
    pub fn march_files(&self) -> impl Iterator<Item = &SourceFile> {
        self.files
            .iter()
            .filter(|f| matches!(f.origin, Origin::Own | Origin::Library { .. }))
    }
}

/// Span for project-level diagnostics that have no better location: the
/// start of `mod.toml` (`FileId(0)`).
pub fn manifest_span() -> Span {
    Span::new(FileId(0), 0, 0)
}

/// Span of `key` inside `[table]` of a TOML text (first match), or `None`.
/// Good enough to point diagnostics at a `mod.toml` entry.
pub fn toml_key_span(text: &str, table: &str, key: &str) -> Option<(u32, u32)> {
    let mut in_table = table.is_empty();
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if trimmed.starts_with('[') {
            let header = trimmed
                .trim_end()
                .trim_start_matches('[')
                .trim_end_matches(']');
            in_table = header.trim() == table;
        } else if in_table {
            for candidate in [key.to_owned(), format!("\"{key}\"")] {
                if let Some(rest) = trimmed.strip_prefix(candidate.as_str())
                    && rest.trim_start().starts_with('=')
                {
                    let start = offset + indent;
                    return Some((start as u32, (start + candidate.len()) as u32));
                }
            }
        }
        offset += line.len();
    }
    None
}
