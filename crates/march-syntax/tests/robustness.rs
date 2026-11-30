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

/// Pathologically deep code is an error, not a stack overflow (which would
/// abort the language server).
#[test]
fn deep_nesting_is_an_error_not_a_crash() {
    let n = 5000;
    let sources = [
        format!(
            "effect f() {{\n    politicalPower += {}1{}\n}}\n",
            "(".repeat(n),
            ")".repeat(n)
        ),
        format!(
            "effect f() {{\n{}politicalPower += 1\n{}}}\n",
            "if (true) {\n".repeat(n),
            "}\n".repeat(n)
        ),
        format!(
            "trigger t() -> Bool {{\n    return {}true\n}}\n",
            "!".repeat(n)
        ),
        format!("const X = {}1\n", "-".repeat(n)),
        format!("const X = {}1{}\n", "[".repeat(n), "]".repeat(n)),
        format!(
            "event E for Country BEL {{\n{}{}}}\n",
            "option \"o\" {\n".repeat(n),
            "}\n".repeat(n)
        ),
    ];
    for src in &sources {
        // Test threads have small stacks: this also proves the limit is low
        // enough for the later stages' recursion.
        let (file, diags) = march_syntax::parse(FileId(0), src);
        assert_eq!(file.span.end as usize, src.len());
        let codes: Vec<&str> = diags.iter().map(|d| d.code).collect();
        assert_eq!(codes, ["E0109"], "{}", &src[..60]);
        assert!(march_syntax::format(src).is_err());
    }
    // Ordinary depth is fine.
    let ok = format!("const X = {}1{}\n", "(".repeat(50), ")".repeat(50));
    assert!(march_syntax::parse(FileId(0), &ok).1.is_empty());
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
