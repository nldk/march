//! Embeds the game packs (`packs/<id>/`) into binaries that depend on this
//! crate; see `src/lib.rs`. Only `pack.toml`, `checks.toml`, `data/**` and
//! `lib/**` are embedded. Writes `$OUT_DIR/embedded_packs.rs`:
//! `static EMBEDDED: &[(&str, &str, &[u8])]` = (pack id, path, contents).

use std::path::{Path, PathBuf};

fn main() {
    let manifest_dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let packs = manifest_dir.join("../../packs");
    println!("cargo:rerun-if-changed={}", packs.display());
    println!("cargo:rerun-if-changed=build.rs");

    let mut entries: Vec<(String, String, PathBuf)> = Vec::new();
    if let Ok(dir) = std::fs::read_dir(&packs) {
        let mut ids: Vec<PathBuf> = dir
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        ids.sort();
        for pack in ids {
            let id = pack.file_name().unwrap().to_string_lossy().into_owned();
            let mut files = Vec::new();
            for top in ["pack.toml", "checks.toml"] {
                if pack.join(top).is_file() {
                    files.push(pack.join(top));
                }
            }
            for sub in ["data", "lib"] {
                collect(&pack.join(sub), &mut files);
            }
            for file in files {
                println!("cargo:rerun-if-changed={}", file.display());
                let rel = file
                    .strip_prefix(&pack)
                    .unwrap()
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                let abs = file.canonicalize().unwrap();
                entries.push((id.clone(), rel, abs));
            }
        }
    }
    entries.sort();

    let mut out = String::from("static EMBEDDED: &[(&str, &str, &[u8])] = &[\n");
    for (id, rel, abs) in &entries {
        out.push_str(&format!(
            "    ({id:?}, {rel:?}, include_bytes!({:?})),\n",
            abs.to_string_lossy()
        ));
    }
    out.push_str("];\n");
    let dest = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("embedded_packs.rs");
    std::fs::write(dest, out).unwrap();
}

/// Every file below `dir`, recursively.
/// Cargo only notices a new file in a folder it watches directly, so
/// every folder (and file) is watched: an added overlay file rebuilds.
fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}
