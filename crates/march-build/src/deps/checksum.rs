//! `march.lock` checksums: SHA-256 over a library's `march-lib.toml` and
//! every file below `src/`, in path order, each as
//! `path \0 len(u64 LE) bytes` (path relative to the library, `/`-separated).

use super::library::LIBRARY_FILE;
use crate::error::BuildError;
use crate::project::slash;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

fn walk(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), BuildError> {
    for entry in fs::read_dir(dir).map_err(BuildError::io(dir))? {
        let path = entry.map_err(BuildError::io(dir))?.path();
        if path.is_dir() {
            walk(base, &path, out)?;
        } else {
            out.push(path.strip_prefix(base).expect("below base").to_owned());
        }
    }
    Ok(())
}

/// Hex SHA-256 of the library at `root`.
pub fn checksum(root: &Path) -> Result<String, BuildError> {
    let mut files = Vec::new();
    if root.join(LIBRARY_FILE).is_file() {
        files.push(PathBuf::from(LIBRARY_FILE));
    }
    let src = root.join("src");
    if src.is_dir() {
        walk(root, &src, &mut files)?;
    }
    let mut named: Vec<(String, PathBuf)> = files.into_iter().map(|p| (slash(&p), p)).collect();
    named.sort();
    let mut hash = Sha256::new();
    for (name, rel) in named {
        let path = root.join(rel);
        let bytes = fs::read(&path).map_err(BuildError::io(&path))?;
        hash.update(name.as_bytes());
        hash.update([0]);
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(&bytes);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
