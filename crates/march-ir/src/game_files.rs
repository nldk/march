//! The game's own files as a build sees them: the install, then the
//! `[mods]` a build variant includes, in order (a later mod's file of the
//! same path wins; a mod's `replace_path` hides that folder's files of the
//! game and the mods before it). Lowering hooks read game files through
//! [`GameFiles`] (`BuildContext::game_files`); the build tool patches game
//! files with the same lookup.

use march_diagnostics::FileId;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Where the game's files are read from. Empty (no install): hooks that
/// need game files report it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GameFiles {
    pub install: Option<PathBuf>,
    /// Folders of the variant's `[mods]`, in `mod.toml` order.
    pub mods: Vec<PathBuf>,
}

impl GameFiles {
    pub fn new(install: Option<PathBuf>, mods: Vec<PathBuf>) -> GameFiles {
        GameFiles { install, mods }
    }

    /// The game file `rel` (`map/buildings.txt`) as it stands after the
    /// mods: the last mod that has it, else the install's. `None`: nobody
    /// has it, or there is no install.
    pub fn file(&self, rel: &str) -> Option<PathBuf> {
        let install = self.install.as_deref()?;
        file_layers(install, &self.mods, Path::new(rel))
    }

    /// The script files (`.txt`) of game folder `dir` (`history/states`)
    /// as the game loads them after the mods: (path relative to the game
    /// folder with `/`, file to read), by file name. Subfolders are not
    /// included. Empty without an install.
    pub fn folder(&self, dir: &str) -> Vec<(String, PathBuf)> {
        match self.install.as_deref() {
            Some(install) => folder_layers(install, &self.mods, dir),
            None => Vec::new(),
        }
    }
}

/// [`GameFiles::file`] with explicit folders.
pub fn file_layers(install: &Path, mods: &[PathBuf], rel: &Path) -> Option<PathBuf> {
    let folder = slashed(rel.parent().unwrap_or(Path::new("")));
    for dir in mods.iter().rev() {
        let path = dir.join(rel);
        if path.is_file() {
            return Some(path);
        }
        if replace_paths(dir).contains(&folder) {
            return None;
        }
    }
    let path = install.join(rel);
    path.is_file().then_some(path)
}

/// [`GameFiles::folder`] with explicit folders.
pub fn folder_layers(install: &Path, mods: &[PathBuf], dir: &str) -> Vec<(String, PathBuf)> {
    let dir = slashed(Path::new(dir));
    let mut files: BTreeMap<String, PathBuf> = BTreeMap::new();
    let add = |root: &Path, files: &mut BTreeMap<String, PathBuf>| {
        let Ok(entries) = fs::read_dir(root.join(&dir)) else {
            return;
        };
        for e in entries.flatten() {
            let path = e.path();
            let script = path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("txt"));
            if script && path.is_file() {
                files.insert(e.file_name().to_string_lossy().into_owned(), path);
            }
        }
    };
    add(install, &mut files);
    for m in mods {
        if replace_paths(m).contains(&dir) {
            files.clear();
        }
        add(m, &mut files);
    }
    files
        .into_iter()
        .map(|(name, path)| (format!("{dir}/{name}"), path))
        .collect()
}

/// A relative path with `/` separators and no trailing `/`.
fn slashed(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    text.trim_matches('/').to_owned()
}

/// `replace_path = "…"` entries of a mod folder's `descriptor.mod`.
fn replace_paths(dir: &Path) -> Vec<String> {
    let Ok(text) = fs::read_to_string(dir.join("descriptor.mod")) else {
        return Vec::new();
    };
    let (nodes, _) = march_pdx::reader::read_script(&text, FileId(0));
    nodes
        .into_iter()
        .filter(|n| n.key == "replace_path")
        .filter_map(|n| match n.value {
            march_pdx::PdxValue::Str(s) | march_pdx::PdxValue::Ident(s) => {
                Some(slashed(Path::new(&s)))
            }
            _ => None,
        })
        .collect()
}
