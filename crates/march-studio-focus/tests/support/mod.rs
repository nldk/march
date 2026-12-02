//! Test support: check MARCH text with the HOI4 pack, list declarations the
//! way the workspace does (a stand-in for `Workspace::decls` until track 1
//! lands), and read the positions the `focusTree` hook writes.
#![allow(dead_code)]

pub mod fake;

use march_codegen::Item;
use march_diagnostics::{FileId, Severity};
use march_edit::{DeclInfo, DeclPath, EditOp};
use march_gamepack::GamePack;
use march_ir::LoweringInput;
use march_ir::ir::{IrDecl, LayoutHint};
use march_pdx::{PdxNode, PdxValue};
use march_project::ids::IdRegistry;
use march_project::naming::NameOrigin;
use march_sema::{CheckInput, CheckOutput, SourceInput, Variant};
use march_studio_focus::model::TreeModel;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const FILE: &str = "src/main.march";

pub fn pack() -> march_hoi4::Hoi4Pack {
    march_hoi4::Hoi4Pack::bundled().unwrap()
}

pub fn example(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/valid")
        .join(name);
    std::fs::read_to_string(p).unwrap()
}

/// Checks `text` as module `main` of mod `m` (no game data).
pub fn check(pack: &dyn GamePack, text: &str) -> CheckOutput {
    let (ast, diags) = march_syntax::parse(FileId(0), text);
    assert!(
        diags.iter().all(|d| d.severity != Severity::Error),
        "{diags:?}"
    );
    let (pack_lib, _) = march_sema::load_pack_lib(pack, FileId(1));
    let input = CheckInput {
        mod_id: "m".into(),
        files: vec![SourceInput {
            path: FILE.into(),
            module: "main".into(),
            file: FileId(0),
            source: text.into(),
            ast,
            origin: NameOrigin::Own,
        }],
        pack_lib,
        libraries: Vec::new(),
        variant: Variant::default(),
        game: Default::default(),
        ids: IdRegistry::default(),
        icons: Vec::new(),
    };
    let out = march_sema::check(&input, pack);
    let errs: Vec<_> = out
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errs.is_empty(), "{errs:#?}");
    out
}

pub fn trees(out: &CheckOutput) -> Vec<&IrDecl> {
    out.items
        .iter()
        .filter_map(|i| match i {
            Item::Decl { decl, .. } if decl.construct == "focusTree" => Some(decl),
            _ => None,
        })
        .collect()
}

/// Top-level declarations and the focuses written directly in a tree's
/// body (`focus Name` in the source): editable. Anything else (class or
/// comptime output) has no entry.
pub fn decls(out: &CheckOutput, text: &str) -> Vec<DeclInfo> {
    let mut v = Vec::new();
    for item in &out.items {
        let Item::Decl { decl, .. } = item else {
            continue;
        };
        let name = decl.generated_id.trim_start_matches("m__").to_string();
        let path = DeclPath {
            file: FILE.into(),
            segments: vec![(decl.construct.clone(), name.clone())],
        };
        v.push(DeclInfo {
            path: path.clone(),
            keyword: decl.construct.clone(),
            name,
            span: decl.span,
            generated_id: Some(decl.generated_id.clone()),
            read_only: false,
        });
        for c in &decl.children {
            let Some(name) = c.generated_id.strip_prefix("m__") else {
                continue;
            };
            let inside = c.span.start >= decl.span.start && c.span.end <= decl.span.end;
            let src = &text[c.span.start as usize..c.span.end as usize];
            let literal = format!("{} {name}", c.construct);
            let written = src.match_indices(&literal).any(|(at, _)| {
                !src[at + literal.len()..]
                    .starts_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_')
            });
            if !(inside && written) {
                continue;
            }
            let mut p = path.clone();
            p.segments.push((c.construct.clone(), name.to_string()));
            v.push(DeclInfo {
                path: p,
                keyword: c.construct.clone(),
                name: name.to_string(),
                span: c.span,
                generated_id: Some(c.generated_id.clone()),
                read_only: false,
            });
        }
    }
    v
}

pub fn tree_path(name: &str) -> DeclPath {
    DeclPath {
        file: PathBuf::from(FILE),
        segments: vec![("focusTree".into(), name.into())],
    }
}

/// The checked model of tree `name` in `text`.
pub fn model(pack: &dyn GamePack, text: &str, name: &str) -> TreeModel {
    let out = check(pack, text);
    TreeModel::build(&tree_path(name), &out, &decls(&out, text), pack).unwrap()
}

/// `x`/`y` per focus ID as the `focusTree` hook writes them.
pub fn hook_positions(
    pack: &dyn GamePack,
    out: &CheckOutput,
    tree: &IrDecl,
) -> HashMap<String, (i32, i32)> {
    let loc = out
        .items
        .iter()
        .find_map(|i| match i {
            Item::Decl { decl, loc } if decl.generated_id == tree.generated_id => Some(loc.clone()),
            _ => None,
        })
        .unwrap();
    let lowered = pack
        .hook("focusTree")
        .unwrap()
        .lower(&LoweringInput {
            decl: tree.clone(),
            loc,
            mod_id: "m".into(),
            build: Default::default(),
        })
        .unwrap();
    let mut pos = HashMap::new();
    let body = |n: &PdxNode| match &n.value {
        PdxValue::Block(b) => b.clone(),
        _ => Vec::new(),
    };
    for file in lowered.files {
        for tree in file.nodes {
            for f in body(&tree).iter().filter(|n| n.key == "focus") {
                let fields = body(f);
                let get = |k: &str| fields.iter().find(|n| n.key == k).unwrap().value.clone();
                let PdxValue::Ident(id) = get("id") else {
                    panic!()
                };
                let (PdxValue::Int(x), PdxValue::Int(y)) = (get("x"), get("y")) else {
                    panic!()
                };
                pos.insert(id, (x as i32, y as i32));
            }
        }
    }
    pos
}

/// Applies the `@layout` an op writes to `ir` (what the next check sees).
pub fn hint_of(op: &EditOp) -> (String, Option<String>) {
    match op {
        EditOp::SetAttribute { decl, name, args } => {
            assert_eq!(name, "layout");
            (decl.segments.last().unwrap().1.clone(), args.clone())
        }
        other => panic!("not a layout op: {other:?}"),
    }
}

pub fn offset(dx: i32, dy: i32) -> Option<LayoutHint> {
    Some(LayoutHint::Offset { dx, dy })
}
