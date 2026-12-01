//! Reading, atomic writing and watching `.march` files.

use notify::{RecursiveMode, Watcher};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// The file's text; `None` if it does not exist. Not UTF-8 is an error.
pub(crate) fn read(path: &Path) -> io::Result<Option<String>> {
    match fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "file is not UTF-8")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Writes `text` to a temp file next to `path`, flushes it to disk and
/// renames it over `path`, so a crash never leaves a half-written file.
pub(crate) fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let tmp = dir.join(format!(".{name}.march-edit.tmp"));
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// `.march` files below `root/src`, relative to `root`, sorted.
pub(crate) fn march_files(root: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = fs::read_dir(dir) else {
            return;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else if path.extension().is_some_and(|e| e == "march")
                && let Ok(rel) = path.strip_prefix(root)
            {
                out.push(rel.to_owned());
            }
        }
    }
    let mut out = Vec::new();
    walk(root, &root.join("src"), &mut out);
    out.sort();
    out
}

/// A file watcher on the project's `src/` folder (or the root while there
/// is no `src/`).
pub(crate) struct Watch {
    _watcher: notify::RecommendedWatcher,
    rx: mpsc::Receiver<PathBuf>,
}

impl Watch {
    /// `None` when watching is not possible (the workspace then relies on
    /// `rescan`).
    pub fn start(root: &Path) -> Option<Watch> {
        let (tx, rx) = mpsc::channel();
        let mut watcher = notify::recommended_watcher(move |ev: notify::Result<notify::Event>| {
            if let Ok(ev) = ev
                && !ev.kind.is_access()
            {
                for p in ev.paths {
                    let _ = tx.send(p);
                }
            }
        })
        .ok()?;
        let src = root.join("src");
        let dir = if src.is_dir() { src } else { root.to_owned() };
        watcher.watch(&dir, RecursiveMode::Recursive).ok()?;
        Some(Watch {
            _watcher: watcher,
            rx,
        })
    }

    /// Paths reported since the last call (absolute).
    pub fn drain(&self) -> Vec<PathBuf> {
        self.rx.try_iter().collect()
    }
}
