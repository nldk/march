//! Temp projects for the document model tests.
#![allow(dead_code)]

use march_edit::{DeclPath, Workspace};
use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const MOD_TOML: &str = "[mod]\nname = \"Widgets\"\nid = \"widgets\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

pub fn pack() -> Arc<dyn GamePack> {
    Arc::new(Hoi4Pack::bundled().unwrap())
}

pub fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

/// A project in a temp dir with `files` (relative paths), opened, checking
/// without game data.
pub fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, Workspace) {
    let tmp = tempfile::tempdir().unwrap();
    write(tmp.path(), "mod.toml", MOD_TOML);
    for (rel, text) in files {
        write(tmp.path(), rel, text);
    }
    let mut ws = Workspace::open(tmp.path(), pack()).unwrap();
    ws.set_game_source(march_driver::GameSource::Install(None));
    (tmp, ws)
}

/// `src/main.march` with `text`.
pub fn single(text: &str) -> (tempfile::TempDir, Workspace) {
    project(&[("src/main.march", text)])
}

pub fn main_file() -> PathBuf {
    PathBuf::from("src/main.march")
}

pub fn path(file: &str, segs: &[(&str, &str)]) -> DeclPath {
    DeclPath {
        file: PathBuf::from(file),
        segments: segs
            .iter()
            .map(|(k, n)| (k.to_string(), n.to_string()))
            .collect(),
    }
}

/// A declaration of `src/main.march`.
pub fn decl(segs: &[(&str, &str)]) -> DeclPath {
    path("src/main.march", segs)
}

pub fn text(ws: &Workspace, file: &str) -> String {
    ws.document(Path::new(file)).unwrap().text.clone()
}

pub fn main_text(ws: &Workspace) -> String {
    text(ws, "src/main.march")
}

/// Calls `f` until it returns `Some` (at most `secs` seconds).
pub fn wait<T>(secs: u64, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(v) = f() {
            return Some(v);
        }
        if Instant::now() > end {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
