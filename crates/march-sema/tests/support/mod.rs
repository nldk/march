//! Test support: a concise AST builder (until the parser lands), a test game
//! pack (HOI4 overlay data plus a few extra entries) and the pack's construct
//! declarations built as AST, exactly as the parser would produce them.
#![allow(dead_code)]

pub mod b;

use march_diagnostics::{Diagnostic, FileId, Severity};
use march_gamepack::data::{PackData, PackError};
use march_gamepack::{
    GameData, GameObject, GamePack, LoweringHook, Os, OutputKind, VariableSyntax,
};
use march_pdx::PdxOp;
use march_project::Manifest;
use march_project::ids::IdRegistry;
use march_project::naming::NameOrigin;
use march_sema::{CheckInput, CheckOutput, SourceInput, Variant};
use march_syntax::ast::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use b::*;

pub const MOD: &str = "m";

/// Extra pack data the HOI4 phase-0 overlay does not have yet.
const EXTRA: &str = r#"
[[effect]]
game_name = "add_ideas"
scopes = ["Country"]
params = [{ name = "value", ty = "ident" }]

[[effect]]
game_name = "set_country_flag"
scopes = ["Country"]
params = [{ name = "value", ty = "ident" }]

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

[[trigger]]
game_name = "tag"
scopes = []
params = [{ name = "value", ty = { scope = "Country" } }]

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

/// The pack's `lib/` code: `event`, `option`, `focusTree`, `focus` and `fire`.
pub fn pack_lib_file() -> SourceFile {
    let event = construct(
        "event",
        Some(ConstructFor::AnyScope),
        vec![
            sname(SchemaName::IdNumeric),
            sdefines("Event"),
            sfield("title", ty("String"), None),
            sfield("desc", ty("String"), None),
            sfield("picture", ty("Ident"), Some(p("news_event_generic"))),
            sclause_trigger("when"),
            schild("option", Some(ChildCount::Many)),
            sbody(BodyContext::Decls),
            shook("event"),
        ],
    );
    let option = construct(
        "option",
        None,
        vec![
            sname(SchemaName::Text),
            sbody(BodyContext::Effect),
            shook("option"),
        ],
    );
    let tree = construct(
        "focusTree",
        Some(ConstructFor::Type(ty("Country"))),
        vec![
            sname(SchemaName::IdPrefixed),
            sdefines("FocusTree"),
            schild("focus", Some(ChildCount::Many)),
            sbody(BodyContext::Decls),
            shook("focusTree"),
        ],
    );
    let focus = construct(
        "focus",
        None,
        vec![
            sname(SchemaName::IdPrefixed),
            sdefines("Focus"),
            slayout(),
            sfield("name", ty("String"), None),
            sfield("icon", ty("Ident"), Some(p("goal_unknown"))),
            sfield("time", ty("Days"), Some(dur(int(70), DurationUnit::Days))),
            sclause_refs("requires", "Focus"),
            sclause_refs("excludes", "Focus"),
            sclause_trigger("available"),
            sclause_trigger("bypass"),
            sblock("reward", Context::Effect, Some(ty("Country"))),
            shook("focus"),
        ],
    );
    let fire = pub_item(fn_item(
        FnKind::Effect,
        "fire",
        vec![
            param("e", ty("Event"), None),
            param("delay", ty("Days"), Some(dur(int(0), DurationUnit::Days))),
        ],
        None,
        vec![stmt_raw(raw_m(
            "country_event = { id = $ days = $ }",
            vec![p("e"), p("delay")],
        ))],
    ));
    file(vec![
        item(ItemKind::Construct(event)),
        item(ItemKind::Construct(option)),
        item(ItemKind::Construct(tree)),
        item(ItemKind::Construct(focus)),
        fire,
    ])
}

pub fn pack_lib() -> Vec<SourceInput> {
    vec![SourceInput {
        path: "lib/constructs.march".into(),
        module: "game".into(),
        file: FileId(90),
        source: String::new(),
        ast: pack_lib_file(),
        origin: NameOrigin::Library {
            name: "game".into(),
            compat: "1".into(),
        },
    }]
}

pub fn source(module: &str, ast: SourceFile) -> SourceInput {
    SourceInput {
        path: format!("src/{}.march", module.replace('.', "/")),
        module: module.into(),
        file: FileId(0),
        source: String::new(),
        ast,
        origin: NameOrigin::Own,
    }
}

pub fn input(files: Vec<SourceInput>) -> CheckInput {
    CheckInput {
        mod_id: MOD.into(),
        files,
        pack_lib: pack_lib(),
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

pub fn check_input(input: &CheckInput) -> CheckOutput {
    let pack = test_pack();
    march_sema::check(input, &pack)
}

/// Checks one module `main` with the given items.
pub fn run(items: Vec<Item>) -> CheckOutput {
    check_input(&input(vec![source("main", file(items))]))
}

pub fn run_game(items: Vec<Item>) -> CheckOutput {
    let mut inp = input(vec![source("main", file(items))]);
    inp.game = game_data();
    check_input(&inp)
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

pub fn error_codes(out: &CheckOutput) -> Vec<&'static str> {
    errors(out).iter().map(|d| d.code).collect()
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

pub fn decls(out: &CheckOutput) -> Vec<&march_ir::ir::IrDecl> {
    out.items
        .iter()
        .filter_map(|i| match i {
            march_codegen::Item::Decl { decl, .. } => Some(decl),
            _ => None,
        })
        .collect()
}

pub fn decl<'o>(out: &'o CheckOutput, id: &str) -> &'o march_ir::ir::IrDecl {
    fn find<'d>(d: &'d march_ir::ir::IrDecl, id: &str) -> Option<&'d march_ir::ir::IrDecl> {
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
