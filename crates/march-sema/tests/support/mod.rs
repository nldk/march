//! Test support: a test game pack (HOI4 overlay data plus a few extra
//! entries), the pack's `lib/` construct declarations as MARCH source, and
//! helpers that parse MARCH text and run the checker.
#![allow(dead_code)]

use march_diagnostics::{Diagnostic, FileId, Severity};
use march_gamepack::{GameData, GameObject};
use march_ir::ir::{IrBlock, IrDecl, IrEffect, IrTrigger};
use march_project::ids::IdRegistry;
use march_project::naming::NameOrigin;
use march_sema::{CheckInput, CheckOutput, SourceInput, Variant};
use march_syntax::ast::SourceFile;
use std::collections::BTreeMap;

pub const MOD: &str = "m";

/// Extra constructs for tests that need shapes the HOI4 pack does not have.
pub const TEST_LIB: &str = r#"
construct widget {
    name id prefixed
    defines Widget
    field size: Int = 1
    field label: String = ""
    clause check: trigger
    block onUse: effect
    child part many
    child cap one
    body: decls
    lower with hook "widget"
}

construct part {
    name none
    field weight: Int = 1
    body: trigger
    lower with hook "part"
}

construct cap {
    name none
    body: effect
    lower with hook "cap"
}

construct buff for Country {
    name id prefixed
    field leader: LeaderTrait = brave
    field traits: List<LeaderTrait> = []
    block mods: modifier
    lower with hook "buff"
}

construct statePlan for State {
    name id prefixed
    block plan: effect
    lower with hook "statePlan"
}
"#;

pub fn pack() -> march_hoi4::Hoi4Pack {
    march_hoi4::Hoi4Pack::bundled().unwrap()
}

/// Parses `text`; panics on syntax errors (tests here are about checking).
pub fn parse(file: FileId, text: &str) -> SourceFile {
    let (ast, diags) = march_syntax::parse(file, text);
    let errs: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errs.is_empty(), "parse errors: {errs:#?}");
    ast
}

pub fn pack_source(text: &str) -> SourceInput {
    SourceInput {
        path: "lib/test.march".into(),
        module: "test".into(),
        file: FileId(99),
        source: text.into(),
        ast: parse(FileId(99), text),
        origin: NameOrigin::Library {
            name: "test".into(),
            compat: "1".into(),
        },
    }
}

/// The real pack's `lib/` plus [`TEST_LIB`].
pub fn pack_lib() -> Vec<SourceInput> {
    let (mut lib, diags) = march_sema::load_pack_lib(&pack(), FileId(80));
    assert!(diags.is_empty(), "{diags:#?}");
    lib.push(pack_source(TEST_LIB));
    lib
}

pub fn source_file(index: u32, module: &str, text: &str) -> SourceInput {
    SourceInput {
        path: format!("src/{}.march", module.replace('.', "/")),
        module: module.into(),
        file: FileId(index),
        source: text.into(),
        ast: parse(FileId(index), text),
        origin: NameOrigin::Own,
    }
}

/// Input with the given `(module, text)` files, the test pack lib and empty
/// game data (degraded mode).
pub fn input(files: &[(&str, &str)]) -> CheckInput {
    CheckInput {
        mod_id: MOD.into(),
        files: files
            .iter()
            .enumerate()
            .map(|(i, (m, t))| source_file(i as u32, m, t))
            .collect(),
        pack_lib: pack_lib(),
        libraries: Vec::new(),
        variant: Variant::default(),
        game: GameData::default(),
        ids: IdRegistry::default(),
        icons: Vec::new(),
    }
}

/// Game data with two countries and three states.
pub fn game_data() -> GameData {
    let obj = |id: &str, name: &str, props: &[(&str, &str)]| GameObject {
        id: id.into(),
        name: name.into(),
        props: props
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<BTreeMap<_, _>>(),
    };
    let mut objects = BTreeMap::new();
    objects.insert(
        "Country".to_string(),
        vec![obj("BEL", "Belgium", &[]), obj("HOL", "Netherlands", &[])],
    );
    objects.insert(
        "State".to_string(),
        vec![
            obj("6", "Brabant", &[("owner", "BEL")]),
            obj("7", "Flanders", &[("owner", "BEL")]),
            obj("8", "Holland", &[("owner", "HOL")]),
        ],
    );
    GameData {
        version: Some("1.0".into()),
        objects,
    }
}

pub fn check(input: &CheckInput) -> CheckOutput {
    march_sema::check(input, &pack())
}

/// Checks one module `main` (degraded mode).
pub fn run(text: &str) -> CheckOutput {
    check(&input(&[("main", text)]))
}

/// Checks one module `main` with [`game_data`].
pub fn run_game(text: &str) -> CheckOutput {
    let mut inp = input(&[("main", text)]);
    inp.game = game_data();
    check(&inp)
}

pub fn run_debug(text: &str) -> CheckOutput {
    let mut inp = input(&[("main", text)]);
    inp.variant.debug = true;
    check(&inp)
}

pub fn errors(out: &CheckOutput) -> Vec<&Diagnostic> {
    out.diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect()
}

pub fn codes(out: &CheckOutput) -> Vec<&'static str> {
    out.diagnostics.iter().map(|d| d.code).collect()
}

#[track_caller]
pub fn assert_clean(out: &CheckOutput) {
    let errs = errors(out);
    assert!(errs.is_empty(), "unexpected errors: {errs:#?}");
}

#[track_caller]
pub fn assert_code(out: &CheckOutput, code: &str) {
    assert!(
        out.diagnostics.iter().any(|d| d.code == code),
        "expected {code}, got {:#?}",
        out.diagnostics
    );
}

/// The diagnostic with `code`; panics if absent.
#[track_caller]
pub fn diag<'o>(out: &'o CheckOutput, code: &str) -> &'o Diagnostic {
    out.diagnostics
        .iter()
        .find(|d| d.code == code)
        .unwrap_or_else(|| panic!("expected {code}, got {:#?}", out.diagnostics))
}

pub fn decls(out: &CheckOutput) -> Vec<&IrDecl> {
    out.items
        .iter()
        .filter_map(|i| match i {
            march_codegen::Item::Decl { decl, .. } => Some(decl),
            _ => None,
        })
        .collect()
}

pub fn decl<'o>(out: &'o CheckOutput, id: &str) -> &'o IrDecl {
    fn find<'d>(d: &'d IrDecl, id: &str) -> Option<&'d IrDecl> {
        if d.generated_id == id {
            return Some(d);
        }
        d.children.iter().find_map(|c| find(c, id))
    }
    decls(out)
        .into_iter()
        .find_map(|d| find(d, id))
        .unwrap_or_else(|| {
            panic!(
                "no decl {id}; have {:?}",
                decls(out)
                    .iter()
                    .map(|d| d.generated_id.clone())
                    .collect::<Vec<_>>()
            )
        })
}

/// Effects of block `name` of the declaration `id`.
pub fn effects<'o>(out: &'o CheckOutput, id: &str, name: &str) -> &'o Vec<IrEffect> {
    match decl(out, id).blocks.get(name) {
        Some(IrBlock::Effect(e)) => e,
        other => panic!("no effect block {name} in {id}: {other:?}"),
    }
}

/// Effects of the first option of event `id`.
pub fn option_effects<'o>(out: &'o CheckOutput, id: &str) -> &'o Vec<IrEffect> {
    effects(out, &format!("{id}.option1"), "body")
}

pub fn function<'o>(out: &'o CheckOutput, name: &str) -> &'o march_codegen::FnDef {
    out.functions
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| {
            panic!(
                "no fn {name}; have {:?}",
                out.functions.iter().map(|f| &f.name).collect::<Vec<_>>()
            )
        })
}

pub fn fn_effects<'o>(out: &'o CheckOutput, name: &str) -> &'o Vec<IrEffect> {
    match &function(out, name).body {
        march_codegen::FnBody::Effect(e) => e,
        other => panic!("{name} is not an effect: {other:?}"),
    }
}

pub fn fn_trigger<'o>(out: &'o CheckOutput, name: &str) -> &'o IrTrigger {
    match &function(out, name).body {
        march_codegen::FnBody::Trigger(t) => t,
        other => panic!("{name} is not a trigger: {other:?}"),
    }
}

/// Wraps statements in an event option: `event E for Country BEL { … option "O" { stmts } }`.
pub fn in_option(stmts: &str) -> String {
    format!(
        "event E for Country BEL {{\n    title = \"T\"\n    desc = \"D\"\n    option \"O\" {{\n{stmts}\n    }}\n}}\n"
    )
}
