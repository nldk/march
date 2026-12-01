//! Locating the installed game through Steam (default library and every
//! library listed in `steamapps/libraryfolders.vdf`).

use march_gamepack::platform::current_steam_roots;
use std::path::{Path, PathBuf};

/// The `"path"` values of a Steam `libraryfolders.vdf` file.
pub fn library_paths(vdf: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in vdf.lines() {
        let Some(rest) = line.trim().strip_prefix("\"path\"") else {
            continue;
        };
        let rest = rest.trim();
        let Some(body) = rest.strip_prefix('"') else {
            continue;
        };
        let mut value = String::new();
        let mut chars = body.chars();
        let mut closed = false;
        while let Some(c) = chars.next() {
            match c {
                '\\' => value.extend(chars.next()),
                '"' => {
                    closed = true;
                    break;
                }
                c => value.push(c),
            }
        }
        if closed && !value.is_empty() {
            out.push(PathBuf::from(value));
        }
    }
    out
}

/// The game folder below any known Steam library, identified by
/// `launcher-settings.json`.
pub(crate) fn find_game(steam_folder: &str) -> Option<PathBuf> {
    let check = |library: &Path| {
        let dir = library.join("steamapps").join("common").join(steam_folder);
        dir.join("launcher-settings.json").is_file().then_some(dir)
    };
    for root in current_steam_roots() {
        if let Some(dir) = check(&root) {
            return Some(dir);
        }
        let vdf = root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(text) = std::fs::read_to_string(&vdf)
            && let Some(dir) = library_paths(&text).iter().find_map(|l| check(l))
        {
            return Some(dir);
        }
    }
    None
}
