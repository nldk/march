//! Half-typed code (as the language server sees it) must never panic or hang.

use std::path::PathBuf;

use march_diagnostics::FileId;

fn corpus() -> Vec<String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut out = Vec::new();
    for dir in ["valid", "invalid"] {
        for e in std::fs::read_dir(root.join(dir)).unwrap() {
            out.push(std::fs::read_to_string(e.unwrap().path()).unwrap());
        }
    }
    out
}

#[test]
fn every_prefix_parses_and_formats_without_panicking() {
    for src in corpus() {
        for (i, _) in src.char_indices() {
            let prefix = &src[..i];
            let (file, _) = march_syntax::parse(FileId(0), prefix);
            assert_eq!(file.span.end as usize, prefix.len());
            if let Ok(out) = march_syntax::format(prefix) {
                assert_eq!(
                    march_syntax::format(&out).as_deref(),
                    Ok(out.as_str()),
                    "not idempotent for prefix {prefix:?}"
                );
            }
        }
    }
}

#[test]
fn every_suffix_parses_without_panicking() {
    for src in corpus() {
        for (i, _) in src.char_indices() {
            let _ = march_syntax::parse(FileId(0), &src[i..]);
            let _ = march_syntax::format(&src[i..]);
        }
    }
}
