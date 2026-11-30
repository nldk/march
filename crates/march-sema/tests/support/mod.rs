//! Test support: a test game pack (HOI4 overlay data plus a few extra
//! entries), the pack's `lib/` construct declarations as MARCH source, and
//! helpers that parse MARCH text and run the checker.
#![allow(dead_code)]

use march_diagnostics::{Diagnostic, FileId, Severity};
use march_gamepack::data::{PackData, PackError};
use march_gamepack::{
    GameData, GameObject, GamePack, LoweringHook, Os, OutputKind, VariableSyntax,
};
use march_ir::ir::{IrBlock, IrDecl, IrEffect, IrTrigger};
use march_pdx::PdxOp;
use march_project::Manifest;
use march_project::ids::IdRegistry;
use march_project::naming::NameOrigin;
use march_sema::{CheckInput, CheckOutput, SourceInput, Variant};
use march_syntax::ast::SourceFile;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const MOD: &str = "m";

/// Extra pack data the HOI4 phase-0 overlay does not have.
const EXTRA: &str = r#"
[[effect]]
game_name = "add_ideas"
scopes = ["Country"]
params = [{ name = "value", ty = "ident" }]

[[effect]]
game_name = "set_country_flag"
scopes = ["Country"]
params = [{ name = "value", ty = "ident" }]

[[effect]]
game_name = "create_wargoal"
scopes = ["Country"]
params = [
    { name = "type", ty = "ident" },
    { name = "target", ty = { scope = "Country" } },
]

[[trigger]]
game_name = "has_country_flag"
march_name = "hasFlag"
scopes = ["Country"]
params = [{ name = "value", ty = "ident" }]

[[trigger]]
game_name = "num_of_factories"
scopes = ["Country"]
params = [{ name = "value", ty = "int" }]

[[trigger]]
game_name = "is_coastal"
scopes = ["State"]
params = [{ name = "value", ty = "bool" }]

[[property]]
name = "factories"
scope = "Country"
trigger = "num_of_factories"
kinds = ["compare"]

[[property]]
name = "isCoastal"
scope = "State"
trigger = "is_coastal"
kinds = ["bool_property"]

[[property]]
name = "infrastructure"
scope = "State"
effect = "add_building_construction"
kinds = ["add_assign"]
value_param = "level"
fixed = { type = "infrastructure", instant_build = "yes" }

[[property]]
name = "dockyards"
scope = "State"
effect = "add_building_construction"
kinds = ["add_assign"]
value_param = "level"
fixed = { type = "dockyard", instant_build = "yes" }
"#;

/// The pack's `lib/` code, as track D might write it.
pub const PACK_LIB: &str = r#"
construct event for scope {
    name id numeric
    defines Event
    field title: String
    field desc: String
    field picture: Ident = news_event_generic
    clause when: trigger
    child option many
    body: decls
    lower with hook "event"
}

construct option {
    name text
    body: effect
    lower with hook "option"
}

construct focusTree for Country {
    name id prefixed
    defines FocusTree
    child focus many
    body: decls
    lower with hook "focusTree"
}

construct focus {
    name id prefixed
    defines Focus
    layout
    field name: String
    field icon: Ident = goal_unknown
    field time: Days = 70 days
    clause requires: refs Focus
    clause excludes: refs Focus
    clause available: trigger
    clause bypass: trigger
    block reward: effect in Country
    lower with hook "focus"
}

pub effect fire(e: Event, delay: Days = 0 days) {
    paradox { country_event = { id = ${e} days = ${delay} } }
}
"#;

pub struct TestPack {
    data: PackData,
    lib: PathBuf,
}

pub fn test_pack() -> TestPack {
    let base = march_hoi4::Hoi4Pack::bundled().unwrap().data().clone();
    TestPack {
        data: base.overlay(PackData::from_toml(EXTRA).unwrap()),
        lib: PathBuf::from("lib"),
    }
}

const VARS: VariableSyntax = VariableSyntax {
    set: "set_variable",
    add: "add_to_variable",
    sub: "subtract_from_variable",
    mul: "multiply_variable",
    div: "divide_variable",
    check: "check_variable",
    reference_prefix: "var:",
};

impl GamePack for TestPack {
    fn id(&self) -> &str {
        "game"
    }
    fn data(&self) -> &PackData {
        &self.data
    }
    fn lib_dir(&self) -> &Path {
        &self.lib
    }
    fn hook(&self, _name: &str) -> Option<&dyn LoweringHook> {
        None
    }
    fn descriptor(&self, _: &Manifest, _: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        Vec::new()
    }
    fn default_mod_dir(&self, _: Os) -> Option<PathBuf> {
        None
    }
    fn detect_install(&self) -> Option<PathBuf> {
        None
    }
    fn load_game(&self, _: Option<&Path>) -> Result<GameData, PackError> {
        Ok(GameData::default())
    }
    fn output_path(&self, _: &OutputKind, _: &str) -> String {
        String::new()
    }
    fn variables(&self) -> &VariableSyntax {
        &VARS
    }
    fn compare_ops(&self) -> &[PdxOp] {
        &[PdxOp::Lt, PdxOp::Gt, PdxOp::Eq]
    }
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
        path: "lib/constructs.march".into(),
        module: "game".into(),
        file: FileId(90),
        source: text.into(),
        ast: parse(FileId(90), text),
        origin: NameOrigin::Library {
            name: "game".into(),
            compat: "1".into(),
        },
    }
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
        pack_lib: vec![pack_source(PACK_LIB)],
        libraries: Vec::new(),
        variant: Variant::default(),
        game: GameData::default(),
        ids: IdRegistry::default(),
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
    march_sema::check(input, &test_pack())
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
