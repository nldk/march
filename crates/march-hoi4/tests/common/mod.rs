#![allow(dead_code)]

use std::path::{Path, PathBuf};

/// A fresh, empty temp folder unique to this test process and name.
pub fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("march-hoi4-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes `files` (relative path, content) below `root`, creating folders.
pub fn write_tree(root: &Path, files: &[(&str, &str)]) {
    for (rel, text) in files {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// The installed game, if present (for `#[ignore]` tests).
pub fn real_install() -> Option<PathBuf> {
    use march_gamepack::GamePack;
    march_hoi4::Hoi4Pack::bundled().ok()?.detect_install()
}
