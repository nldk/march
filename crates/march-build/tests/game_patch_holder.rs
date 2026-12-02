//! Changes to game objects found by key (`PatchTarget::Holder`) or by path
//! (`PatchTarget::File`), and patches grouped per file (language gaps 2,
//! Track A): every patch that resolves to one game file is applied to one
//! parse of it, in declaration order, and the file is written once.

mod common;

use common::FakePack;
use march_build::build::CheckEnv;
use march_build::game_patch::patched_files;
use march_diagnostics::{FileId, Span};
use march_ir::ir::{FilePatch, PatchStep, PatchTarget};
use march_pdx::patch::PatchOp;
use march_pdx::{PdxNode, PdxValue};
use std::fs;
use std::path::Path;

fn span(n: u32) -> Span {
    Span::new(FileId(0), n, n + 1)
}

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

/// An install with two technology files: `a.txt` defines `t1`, `b.txt`
/// defines `t2`.
fn install() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "common/technologies/a.txt",
        "technologies = {\n\tt1 = {\n\t\tresearch_cost = 1.5\n\t\tstart_year = 1936\n\t\tpath = { leads_to_tech = t2 research_cost_coeff = 1 }\n\t}\n}\n",
    );
    write(
        dir.path(),
        "common/technologies/b.txt",
        "technologies = {\n\tt2 = {\n\t\tresearch_cost = 2\n\t}\n}\n",
    );
    dir
}

fn holder(key: &str) -> PatchTarget {
    PatchTarget::Holder {
        dir: "common/technologies".into(),
        path: vec!["technologies".into(), key.into()],
    }
}

/// A patch of `key` in `common/technologies` with one op inside it.
fn change(key: &str, op: PatchOp, at: u32) -> FilePatch {
    FilePatch {
        target: holder(key),
        steps: vec![PatchStep {
            within: vec!["technologies".into(), key.into()],
            op,
            carry: Vec::new(),
            carry_from: None,
            span: span(at),
        }],
        span: span(at),
    }
}

fn set(key: &str, value: PdxValue) -> PatchOp {
    PatchOp::Set {
        path: vec![key.into()],
        value,
    }
}

fn env(install: &Path) -> CheckEnv {
    CheckEnv {
        game_install: Some(install.to_path_buf()),
        ..CheckEnv::default()
    }
}

fn parse(bytes: &[u8]) -> Vec<PdxNode> {
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    march_pdx::reader::read_script(&text, FileId(0)).0
}

/// The value of `technologies > key > field` in a patched file.
fn tech_field<'a>(nodes: &'a [PdxNode], key: &str, field: &str) -> Vec<&'a PdxValue> {
    let mut out = Vec::new();
    for n in nodes.iter().filter(|n| n.key == "technologies") {
        let PdxValue::Block(techs) = &n.value else {
            continue;
        };
        for t in techs.iter().filter(|t| t.key == key) {
            let PdxValue::Block(body) = &t.value else {
                continue;
            };
            out.extend(body.iter().filter(|f| f.key == field).map(|f| &f.value));
        }
    }
    out
}

#[test]
fn holder_finds_the_file_defining_the_key() {
    let game = install();
    let patches = vec![change("t2", set("research_cost", PdxValue::Int(3)), 1)];
    let (files, diags) = patched_files(&patches, &FakePack::default(), &env(game.path()));
    assert!(diags.is_empty(), "{diags:#?}");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, "common/technologies/b.txt");
    let nodes = parse(&files[0].1);
    assert_eq!(
        tech_field(&nodes, "t2", "research_cost"),
        vec![&PdxValue::Int(3)]
    );
}

#[test]
fn patches_to_one_file_are_applied_together() {
    let game = install();
    let path = PdxValue::Block(vec![
        PdxNode::new("leads_to_tech", PdxValue::Ident("m__new".into())),
        PdxNode::new("research_cost_coeff", PdxValue::Int(1)),
    ]);
    let patches = vec![
        change("t1", set("research_cost", PdxValue::Int(1)), 1),
        change("t1", set("start_year", PdxValue::Int(1937)), 2),
        // A new `path = { … }` next to the game's (a repeated key: `Raw`).
        change("t1", PatchOp::Raw(vec![PdxNode::new("path", path)]), 3),
    ];
    let (files, diags) = patched_files(&patches, &FakePack::default(), &env(game.path()));
    assert!(diags.is_empty(), "{diags:#?}");
    assert_eq!(
        files.len(),
        1,
        "one output file: {:?}",
        files.iter().map(|f| &f.0).collect::<Vec<_>>()
    );
    assert_eq!(files[0].0, "common/technologies/a.txt");
    let nodes = parse(&files[0].1);
    assert_eq!(
        tech_field(&nodes, "t1", "research_cost"),
        vec![&PdxValue::Int(1)]
    );
    assert_eq!(
        tech_field(&nodes, "t1", "start_year"),
        vec![&PdxValue::Int(1937)]
    );
    let paths = tech_field(&nodes, "t1", "path");
    assert_eq!(
        paths.len(),
        2,
        "the game's path is kept and the new one added: {paths:?}"
    );
}

#[test]
fn patches_of_different_files_are_written_separately_in_order() {
    let game = install();
    let patches = vec![
        change("t2", set("research_cost", PdxValue::Int(3)), 1),
        change("t1", set("research_cost", PdxValue::Int(1)), 2),
        change("t2", set("start_year", PdxValue::Int(1940)), 3),
    ];
    let (files, diags) = patched_files(&patches, &FakePack::default(), &env(game.path()));
    assert!(diags.is_empty(), "{diags:#?}");
    let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(
        names,
        ["common/technologies/b.txt", "common/technologies/a.txt"]
    );
    let b = parse(&files[0].1);
    assert_eq!(
        tech_field(&b, "t2", "start_year"),
        vec![&PdxValue::Int(1940)]
    );
}

#[test]
fn extend_patches_the_variants_mod_file() {
    let game = install();
    let mod_dir = tempfile::tempdir().unwrap();
    write(
        mod_dir.path(),
        "common/technologies/a.txt",
        "technologies = {\n\tt1 = {\n\t\tresearch_cost = 9\n\t\tmod_only = yes\n\t}\n}\n",
    );
    let patches = vec![change("t1", set("start_year", PdxValue::Int(1939)), 1)];
    let env = CheckEnv {
        game_install: Some(game.path().to_path_buf()),
        variant_mods: vec![mod_dir.path().to_path_buf()],
        ..CheckEnv::default()
    };
    let (files, diags) = patched_files(&patches, &FakePack::default(), &env);
    assert!(diags.is_empty(), "{diags:#?}");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, "common/technologies/a.txt");
    let nodes = parse(&files[0].1);
    assert_eq!(
        tech_field(&nodes, "t1", "research_cost"),
        vec![&PdxValue::Int(9)]
    );
    assert_eq!(
        tech_field(&nodes, "t1", "mod_only"),
        vec![&PdxValue::Ident("yes".into())]
    );
    assert_eq!(
        tech_field(&nodes, "t1", "start_year"),
        vec![&PdxValue::Int(1939)]
    );
}

#[test]
fn a_variant_mod_file_with_a_new_name_is_searched_too() {
    let game = install();
    let mod_dir = tempfile::tempdir().unwrap();
    write(
        mod_dir.path(),
        "common/technologies/zz_mod.txt",
        "technologies = {\n\tt9 = {\n\t\tresearch_cost = 4\n\t}\n}\n",
    );
    let patches = vec![change("t9", set("research_cost", PdxValue::Int(5)), 1)];
    let env = CheckEnv {
        game_install: Some(game.path().to_path_buf()),
        variant_mods: vec![mod_dir.path().to_path_buf()],
        ..CheckEnv::default()
    };
    let (files, diags) = patched_files(&patches, &FakePack::default(), &env);
    assert!(diags.is_empty(), "{diags:#?}");
    assert_eq!(files[0].0, "common/technologies/zz_mod.txt");
}

#[test]
fn missing_holder_is_e0910() {
    let game = install();
    let patches = vec![change("t99", set("research_cost", PdxValue::Int(1)), 7)];
    let (files, diags) = patched_files(&patches, &FakePack::default(), &env(game.path()));
    assert!(files.is_empty());
    assert_eq!(diags.len(), 1, "{diags:#?}");
    assert_eq!(diags[0].code, "E0910");
    assert_eq!(
        diags[0].message,
        "the game has no `t99` to change in common/technologies"
    );
    assert_eq!(diags[0].primary.span, span(7));
}

#[test]
fn file_target_patches_that_exact_file() {
    let game = install();
    let patches = vec![FilePatch {
        target: PatchTarget::File("common/technologies/b.txt".into()),
        steps: vec![PatchStep {
            within: vec!["technologies".into()],
            op: PatchOp::Raw(vec![PdxNode::new(
                "t3",
                PdxValue::Block(vec![PdxNode::new("research_cost", PdxValue::Int(1))]),
            )]),
            carry: Vec::new(),
            carry_from: None,
            span: span(1),
        }],
        span: span(1),
    }];
    let (files, diags) = patched_files(&patches, &FakePack::default(), &env(game.path()));
    assert!(diags.is_empty(), "{diags:#?}");
    assert_eq!(files[0].0, "common/technologies/b.txt");
    let nodes = parse(&files[0].1);
    assert_eq!(
        tech_field(&nodes, "t3", "research_cost"),
        vec![&PdxValue::Int(1)]
    );
    assert_eq!(
        tech_field(&nodes, "t2", "research_cost"),
        vec![&PdxValue::Int(2)]
    );
}

#[test]
fn missing_file_target_is_e0910() {
    let game = install();
    let patches = vec![FilePatch {
        target: PatchTarget::File("common/ideologies/00_ideologies.txt".into()),
        steps: Vec::new(),
        span: span(2),
    }];
    let (files, diags) = patched_files(&patches, &FakePack::default(), &env(game.path()));
    assert!(files.is_empty());
    assert_eq!(diags[0].code, "E0910");
    assert!(
        diags[0]
            .message
            .contains("common/ideologies/00_ideologies.txt"),
        "{}",
        diags[0].message
    );
}

#[test]
fn the_change_lands_in_the_block_that_holds_the_key() {
    let game = install();
    write(
        game.path(),
        "common/technologies/c.txt",
        "technologies = {\n\tt4 = { research_cost = 1 }\n}\ntechnologies = {\n\tt5 = { research_cost = 1 }\n}\n",
    );
    let patches = vec![change("t5", set("research_cost", PdxValue::Int(6)), 1)];
    let (files, diags) = patched_files(&patches, &FakePack::default(), &env(game.path()));
    assert!(diags.is_empty(), "{diags:#?}");
    assert_eq!(files[0].0, "common/technologies/c.txt");
    let nodes = parse(&files[0].1);
    assert_eq!(
        tech_field(&nodes, "t5", "research_cost"),
        vec![&PdxValue::Int(6)]
    );
    let PdxValue::Block(first) = &nodes[0].value else {
        panic!("{nodes:?}")
    };
    assert_eq!(
        first.len(),
        1,
        "nothing added to the first block: {first:?}"
    );
}

#[test]
fn a_mod_replacing_the_folder_hides_the_games_files() {
    let game = install();
    let mod_dir = tempfile::tempdir().unwrap();
    write(
        mod_dir.path(),
        "descriptor.mod",
        "name = \"Total\"\nreplace_path = \"common/technologies\"\n",
    );
    write(
        mod_dir.path(),
        "common/technologies/new.txt",
        "technologies = {\n\tt7 = { research_cost = 1 }\n}\n",
    );
    let env = CheckEnv {
        game_install: Some(game.path().to_path_buf()),
        variant_mods: vec![mod_dir.path().to_path_buf()],
        ..CheckEnv::default()
    };
    let patches = vec![change("t1", set("research_cost", PdxValue::Int(1)), 1)];
    let (files, diags) = patched_files(&patches, &FakePack::default(), &env);
    assert!(files.is_empty());
    assert_eq!(
        diags[0].message,
        "the game and this variant's mods have no `t1` to change in common/technologies"
    );
}

#[test]
fn holder_without_an_install_is_e0909() {
    let patches = vec![change("t1", set("research_cost", PdxValue::Int(1)), 1)];
    let (files, diags) = patched_files(&patches, &FakePack::default(), &CheckEnv::default());
    assert!(files.is_empty());
    assert_eq!(diags[0].code, "E0909");
    assert!(diags[0].message.contains("`t1`"), "{}", diags[0].message);
}
