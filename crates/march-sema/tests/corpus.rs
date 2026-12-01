//! Parses and checks every file of `examples/` against the HOI4 pack:
//! `valid/` must have no errors, `invalid/` must report the code on its
//! first line (`// expect: E####`). Parser-only errors (E01xx) are checked
//! against the parser's diagnostics.

mod support;

use march_diagnostics::{FileId, Severity};
use march_project::naming::NameOrigin;
use march_sema::SourceInput;
use std::path::{Path, PathBuf};
use support::*;

fn corpus(dir: &str) -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(dir);
    let mut files: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "march"))
        .collect();
    files.sort();
    files
}

/// Parse diagnostics and check output of one file.
fn check_file(
    path: &Path,
    debug: bool,
    mods: &[&str],
) -> (Vec<march_diagnostics::Diagnostic>, march_sema::CheckOutput) {
    let text = std::fs::read_to_string(path).unwrap();
    let (ast, parse_diags) = march_syntax::parse(FileId(0), &text);
    let module = path.file_stem().unwrap().to_string_lossy().to_string();
    let mut inp = input(&[]);
    inp.files.push(SourceInput {
        path: format!("src/{module}.march"),
        module,
        file: FileId(0),
        source: text,
        ast,
        origin: NameOrigin::Own,
    });
    inp.variant.debug = debug;
    inp.variant.mods = mods.iter().map(|s| s.to_string()).collect();
    (parse_diags, check(&inp))
}

#[test]
fn valid_examples_check_without_errors() {
    let mut failures = Vec::new();
    for path in corpus("valid") {
        for (debug, mods) in [(false, vec![]), (true, vec!["kaiserreich"])] {
            let (pd, out) = check_file(&path, debug, &mods);
            let errs: Vec<_> = pd
                .iter()
                .chain(&out.diagnostics)
                .filter(|d| d.severity == Severity::Error)
                .map(|d| format!("{} {} @{}", d.code, d.message, d.primary.span.start))
                .collect();
            if !errs.is_empty() {
                failures.push(format!("{} (debug={debug}): {errs:#?}", path.display()));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn invalid_examples_report_their_code() {
    let mut failures = Vec::new();
    for path in corpus("invalid") {
        let text = std::fs::read_to_string(&path).unwrap();
        let expected = text
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("// expect: "))
            .and_then(|l| l.split_whitespace().next())
            .unwrap_or_else(|| panic!("{} has no expect line", path.display()))
            .to_string();
        let (pd, out) = check_file(&path, false, &[]);
        let mut all: Vec<_> = pd.iter().chain(&out.diagnostics).map(|d| d.code).collect();
        // Errors only the pack's hooks find (E13xx) come from code generation.
        if !out.has_errors() {
            let cg = march_codegen::generate(
                &out.codegen_input(MOD),
                &out.construct_registry(),
                &pack(),
            );
            all.extend(cg.diagnostics.iter().map(|d| d.code));
        }
        if !all.contains(&expected.as_str()) {
            failures.push(format!(
                "{}: expected {expected}, got {all:?}",
                path.display()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn never_panics_on_damaged_files() {
    // The language server checks half-written code: drop each line of every
    // example in turn; checking must still return.
    for path in corpus("valid").into_iter().chain(corpus("invalid")) {
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for skip in 0..lines.len() {
            let damaged: String = lines
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != skip)
                .map(|(_, l)| format!("{l}\n"))
                .collect();
            let (ast, _) = march_syntax::parse(FileId(0), &damaged);
            let mut inp = input(&[]);
            inp.files.push(SourceInput {
                path: "src/main.march".into(),
                module: "main".into(),
                file: FileId(0),
                source: damaged,
                ast,
                origin: NameOrigin::Own,
            });
            let _ = check(&inp);
        }
    }
}

#[test]
fn valid_examples_lower_through_codegen() {
    // The checker's output must be accepted by code generation with the
    // real HOI4 hooks (no E12xx, no hook errors).
    let pack = pack();
    let mut failures = Vec::new();
    for path in corpus("valid") {
        let (_, out) = check_file(&path, false, &[]);
        if out.has_errors() {
            continue; // reported by the test above
        }
        let reg = out.construct_registry();
        let cg = march_codegen::generate(&out.codegen_input(MOD), &reg, &pack);
        let errs: Vec<_> = cg
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| format!("{} {}", d.code, d.message))
            .collect();
        if !errs.is_empty() {
            failures.push(format!("{}: {errs:#?}", path.display()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
