//! Property-style test: random field edits on every declaration of every
//! `examples/valid` file keep the file parsing, change only lines of the
//! edited declaration, and undo restores the original exactly.

mod common;

use common::*;
use march_diagnostics::{FileId, Severity};
use march_edit::EditOp;
use march_syntax::ast::BodyEntryKind;
use std::fs;
use std::path::Path;

/// xorshift: deterministic, no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn line_of(text: &str, offset: usize) -> usize {
    text[..offset].matches('\n').count()
}

/// Lines of `before` that changed in `after` (by common prefix/suffix of lines).
fn changed_lines(before: &str, after: &str) -> std::ops::Range<usize> {
    let a: Vec<&str> = before.split('\n').collect();
    let b: Vec<&str> = after.split('\n').collect();
    let p = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let max = a.len().min(b.len()) - p;
    let s = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count()
        .min(max);
    p..a.len() - s
}

#[test]
fn field_edits_on_every_valid_example() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/valid");
    let mut files: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "march"))
        .collect();
    files.sort();
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut edits = 0;
    for file in files {
        let original = fs::read_to_string(&file).unwrap();
        let (_tmp, mut ws) = single(&original);
        let decls: Vec<_> = ws
            .decls()
            .into_iter()
            .filter(|d| !d.read_only && ws.decl(&d.path).is_some())
            .collect();
        for d in decls {
            for _ in 0..3 {
                let g = ws.decl(&d.path).unwrap().clone();
                let fields: Vec<(String, String)> = g
                    .body
                    .iter()
                    .flatten()
                    .filter_map(|e| match &e.kind {
                        BodyEntryKind::Field { key, value } => Some((
                            key.text.clone(),
                            original[value.span.start as usize..value.span.end as usize].to_owned(),
                        )),
                        _ => None,
                    })
                    .collect();
                let op = |field: String, value: Option<String>| EditOp::SetField {
                    decl: d.path.clone(),
                    field,
                    value,
                };
                let choice = rng.below(3);
                let op = match (choice, fields.is_empty()) {
                    (0, _) | (_, true) => op(
                        "marchEditProbe".into(),
                        Some(format!("{}", rng.below(1000))),
                    ),
                    (1, false) => {
                        let (k, v) = fields[rng.below(fields.len())].clone();
                        op(k, Some(v))
                    }
                    _ => {
                        let (k, _) = fields[rng.below(fields.len())].clone();
                        op(k, None)
                    }
                };
                ws.apply(op.clone())
                    .unwrap_or_else(|e| panic!("{}: {op:?}: {e}", file.display()));
                edits += 1;
                let after = main_text(&ws);
                let (_, diags) = march_syntax::parse(FileId(0), &after);
                assert!(
                    !diags.iter().any(|x| x.severity == Severity::Error),
                    "{}: {op:?} broke the file:\n{after}",
                    file.display()
                );
                let changed = changed_lines(&original, &after);
                let decl_lines = line_of(&original, d.span.start as usize)
                    ..=line_of(&original, d.span.end as usize);
                assert!(
                    changed.is_empty()
                        || (decl_lines.contains(&changed.start)
                            && decl_lines.contains(&(changed.end - 1))),
                    "{}: {op:?} changed lines {changed:?} outside {decl_lines:?}:\n{after}",
                    file.display()
                );
                if after != original {
                    assert!(ws.undo(&main_file()));
                }
                assert_eq!(
                    main_text(&ws),
                    original,
                    "{}: undo of {op:?}",
                    file.display()
                );
            }
        }
    }
    assert!(edits > 50, "only {edits} edits");
}
