//! Spec §7: the core never mentions a specific game. Only game pack crates may.
use std::fs;
use std::path::{Path, PathBuf};

const GAME_PACK_CRATES: &[&str] = &["march-hoi4"];
const FORBIDDEN: &str = "hoi4";
/// The CLI's game pack registry: the one place that links pack crates into
/// the binary (paths relative to `crates/`).
const REGISTRY_FILES: &[&str] = &["march-cli/src/packs.rs", "march-studio/src/packs.rs"];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn core_crate_sources_do_not_mention_a_game() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut hits = Vec::new();
    for entry in fs::read_dir(crates).unwrap() {
        let krate = entry.unwrap().path();
        let name = krate.file_name().unwrap().to_string_lossy().to_string();
        if GAME_PACK_CRATES.contains(&name.as_str()) || !krate.join("src").is_dir() {
            continue;
        }
        let mut files = Vec::new();
        rust_files(&krate.join("src"), &mut files);
        for file in files {
            let rel = file.strip_prefix(crates).unwrap().to_string_lossy();
            if REGISTRY_FILES.contains(&rel.replace('\\', "/").as_str()) {
                continue;
            }
            let text = fs::read_to_string(&file).unwrap();
            for (i, line) in text.lines().enumerate() {
                if line.to_lowercase().contains(FORBIDDEN) {
                    hits.push(format!("{}:{}", file.display(), i + 1));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "core crates mention a game:\n{}",
        hits.join("\n")
    );
}
