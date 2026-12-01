//! Game pack files compiled into MARCH binaries (spec §7.2): `march` and
//! `march-studio` installed with `cargo install` (or copied alone) work
//! without the source tree and without `$MARCH_PACKS_DIR`.
//!
//! `build.rs` embeds `pack.toml`, `checks.toml`, `data/**` and `lib/**` of
//! every folder in `packs/`. Packs are loaded from a folder (their `lib/`
//! must be a real path), so the embedded copy is extracted once into
//! `<march cache>/bundled-packs/<id>-<hash>/`; the hash covers every file,
//! so a newer binary never reuses an older extraction. Packs found by
//! `march_build::session::locate_pack_dir` (`$MARCH_PACKS_DIR`, next to the
//! binary) take precedence.

use std::io;
use std::path::{Path, PathBuf};

include!(concat!(env!("OUT_DIR"), "/embedded_packs.rs"));

/// The embedded files of pack `id`: (path relative to the pack folder with
/// `/` separators, contents), sorted by path. Empty if the pack is unknown.
pub fn files(id: &str) -> Vec<(&'static str, &'static [u8])> {
    EMBEDDED
        .iter()
        .filter(|(pack, _, _)| *pack == id)
        .map(|(_, path, bytes)| (*path, *bytes))
        .collect()
}

/// Extracts pack `id` into `<base>/bundled-packs/<id>-<hash>/` unless that
/// folder already exists, and returns it. The files are written to a
/// temporary folder that is then renamed, so a folder that exists is
/// complete (also when two processes extract at once).
pub fn extract_to(id: &str, base: &Path) -> io::Result<PathBuf> {
    let files = files(id);
    if files.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no game pack `{id}` is embedded in this program"),
        ));
    }
    let parent = base.join("bundled-packs");
    let target = parent.join(format!("{id}-{:016x}", content_hash(&files)));
    if target.is_dir() {
        return Ok(target);
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let tmp = parent.join(format!(".{id}-tmp-{}-{nanos}", std::process::id()));
    let written = (|| {
        for (path, bytes) in &files {
            let dest = tmp.join(path);
            if let Some(dir) = dest.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(dest, bytes)?;
        }
        std::fs::rename(&tmp, &target)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_dir_all(&tmp);
        // Another process finished first: its copy is just as good.
        if !target.is_dir() {
            return Err(e);
        }
    }
    Ok(target)
}

/// [`extract_to`] the user cache folder, else the system temp folder.
/// `None` when the pack is not embedded or nothing could be written.
pub fn extract(id: &str) -> Option<PathBuf> {
    [
        march_build::deps::default_cache_dir(),
        std::env::temp_dir().join("march"),
    ]
    .iter()
    .find_map(|base| extract_to(id, base).ok())
}

/// FNV-1a (64 bit) over every path and its contents.
fn content_hash(files: &[(&str, &[u8])]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for b in bytes {
            hash ^= u64::from(*b);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for (path, bytes) in files {
        // Lengths first, so ("ab", "c") and ("a", "bc") differ.
        feed(&(path.len() as u64).to_le_bytes());
        feed(path.as_bytes());
        feed(&(bytes.len() as u64).to_le_bytes());
        feed(bytes);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source_pack(id: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packs")
            .join(id)
    }

    /// Every pack in `packs/` (this file names none: packs.rs owns them).
    fn pack_ids() -> Vec<&'static str> {
        let mut ids: Vec<&str> = EMBEDDED.iter().map(|(id, _, _)| *id).collect();
        ids.dedup();
        ids
    }

    #[test]
    fn every_pack_is_embedded_byte_for_byte() {
        let ids = pack_ids();
        assert!(!ids.is_empty());
        for id in ids {
            let files = files(id);
            let paths: Vec<&str> = files.iter().map(|(p, _)| *p).collect();
            for expected in ["pack.toml", "checks.toml"] {
                assert!(paths.contains(&expected), "{id}: {expected}: {paths:?}");
            }
            assert!(paths.iter().any(|p| p.starts_with("lib/")), "{paths:?}");
            assert!(paths.iter().any(|p| p.starts_with("data/")), "{paths:?}");
            for (path, bytes) in &files {
                let on_disk = std::fs::read(source_pack(id).join(path)).unwrap();
                assert_eq!(&on_disk[..], *bytes, "{id}/{path}");
            }
            let mut sorted = paths.clone();
            sorted.sort();
            assert_eq!(paths, sorted);
        }
    }

    #[test]
    fn unknown_pack_has_no_files() {
        assert!(files("no_such_game").is_empty());
        let base = tempfile::tempdir().unwrap();
        assert!(extract_to("no_such_game", base.path()).is_err());
    }

    #[test]
    fn extract_writes_every_file() {
        let base = tempfile::tempdir().unwrap();
        let id = pack_ids()[0];
        let dir = extract_to(id, base.path()).unwrap();
        assert!(dir.starts_with(base.path().join("bundled-packs")));
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with(&format!("{id}-")), "{name}");
        for (path, bytes) in files(id) {
            assert_eq!(std::fs::read(dir.join(path)).unwrap(), bytes, "{path}");
        }
        // Nothing left behind besides the pack folder.
        let entries: Vec<_> = std::fs::read_dir(base.path().join("bundled-packs"))
            .unwrap()
            .collect();
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn extract_twice_reuses_folder() {
        let base = tempfile::tempdir().unwrap();
        let id = pack_ids()[0];
        let first = extract_to(id, base.path()).unwrap();
        // A file in an existing extraction is not rewritten.
        std::fs::write(first.join("marker"), "x").unwrap();
        let second = extract_to(id, base.path()).unwrap();
        assert_eq!(first, second);
        assert!(second.join("marker").exists());
    }

    #[test]
    fn folder_name_depends_on_contents() {
        let a = content_hash(&[("pack.toml", b"id = \"a\"")]);
        let b = content_hash(&[("pack.toml", b"id = \"b\"")]);
        let c = content_hash(&[("pack.tom", b"lid = \"a\"")]);
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_eq!(a, content_hash(&[("pack.toml", b"id = \"a\"")]));
    }
}
