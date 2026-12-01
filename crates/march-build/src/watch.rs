//! `march watch`: wait for changes to sources, assets or `mod.toml`, batch
//! them, and hand them to a callback (which rebuilds and reinstalls).

use crate::error::BuildError;
use notify::{RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

/// Folders below the project root whose changes trigger a rebuild.
pub const WATCHED_DIRS: &[&str] = &["src", "icons", "flags", "loc"];
pub const WATCHED_FILES: &[&str] = &["mod.toml"];

/// Whether a change to `path` should trigger a rebuild. `extra` are further
/// roots (path libraries) where anything but `.git`/`target` counts.
pub fn is_relevant(root: &Path, extra: &[PathBuf], path: &Path) -> bool {
    if let Ok(rel) = path.strip_prefix(root) {
        let mut parts = rel.components();
        let first = parts.next().map(|c| c.as_os_str().to_string_lossy());
        let rest_empty = parts.next().is_none();
        return match first {
            Some(f) if WATCHED_DIRS.contains(&f.as_ref()) => true,
            Some(f) => rest_empty && WATCHED_FILES.contains(&f.as_ref()),
            None => false,
        };
    }
    extra.iter().any(|lib| {
        path.strip_prefix(lib).is_ok_and(|rel| {
            !rel.components()
                .any(|c| c.as_os_str() == ".git" || c.as_os_str() == "target")
        })
    })
}

/// Watches `root` (and `extra` library roots) and calls `on_change` with
/// each batch of relevant changed paths, a batch ending after `quiet` with
/// no further events. Returns when `on_change` returns `false`.
pub fn watch(
    root: &Path,
    extra: &[PathBuf],
    quiet: Duration,
    mut on_change: impl FnMut(&[PathBuf]) -> bool,
) -> Result<(), BuildError> {
    let (tx, rx) = mpsc::channel();
    let to_err = |e: notify::Error| BuildError::Invalid(format!("cannot watch files: {e}"));
    let mut watcher = notify::recommended_watcher(tx).map_err(to_err)?;
    // Canonical paths, because events report them that way on some systems.
    let root = dunce::canonicalize(root).map_err(BuildError::io(root))?;
    let extra: Vec<PathBuf> = extra
        .iter()
        .map(|p| dunce::canonicalize(p).unwrap_or_else(|_| p.clone()))
        .collect();
    watcher
        .watch(&root, RecursiveMode::Recursive)
        .map_err(to_err)?;
    for lib in &extra {
        watcher
            .watch(lib, RecursiveMode::Recursive)
            .map_err(to_err)?;
    }
    let relevant = |event: notify::Result<notify::Event>| -> Vec<PathBuf> {
        match event {
            Ok(e) if !e.kind.is_access() => e
                .paths
                .into_iter()
                .filter(|p| is_relevant(&root, &extra, p))
                .collect(),
            _ => Vec::new(),
        }
    };
    loop {
        let Ok(first) = rx.recv() else {
            return Ok(());
        };
        let mut batch = relevant(first);
        if batch.is_empty() {
            continue;
        }
        while let Ok(more) = rx.recv_timeout(quiet) {
            batch.extend(relevant(more));
        }
        batch.sort();
        batch.dedup();
        if !on_change(&batch) {
            return Ok(());
        }
    }
}
