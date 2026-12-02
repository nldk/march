//! A tiny neutral game pack for code generation tests.
#![allow(dead_code)]

use march_codegen::{LowerCtx, lower_effects};
use march_diagnostics::{Diagnostic, FileId, Span};
use march_gamepack::data::{PackData, PackError};
use march_gamepack::{
    GameData, GamePack, LoweringHook, Os, OutputKind, StartupEffects, VariableSyntax,
};
use march_ir::ir::{IrBlock, IrLoc, OutputFile};
use march_ir::{LoweringInput, LoweringOutput};
use march_pdx::{Fixed, PdxNode, PdxOp, PdxValue, write_script};
use march_project::Manifest;
use std::path::{Path, PathBuf};

pub const VARS: VariableSyntax = VariableSyntax {
    set: "set_var",
    add: "add_var",
    sub: "sub_var",
    mul: "mul_var",
    div: "div_var",
    check: "check_var",
    reference_prefix: "v:",
    temp_set: "set_temp",
    temp_add: "add_temp",
    temp_sub: "sub_temp",
    temp_mul: "mul_temp",
    temp_div: "div_temp",
};

pub const OPS: [PdxOp; 3] = [PdxOp::Lt, PdxOp::Gt, PdxOp::Eq];

pub fn ctx() -> LowerCtx<'static> {
    LowerCtx {
        variables: &VARS,
        compare_ops: &OPS,
    }
}

pub fn sp(start: u32, end: u32) -> Span {
    Span::new(FileId(0), start, end)
}

pub fn fixed(s: &str) -> PdxValue {
    PdxValue::Fixed(Fixed::parse(s).unwrap())
}

pub fn ident(s: &str) -> PdxValue {
    PdxValue::Ident(s.into())
}

pub fn script(nodes: &[PdxNode]) -> String {
    write_script(nodes)
}

/// Hook `widget`: writes `widget = { id = <generated_id> <effect block "on_use"> }`
/// to `widgets/<mod_id>.txt`, plus a loc entry `<id>.extra`.
pub struct WidgetHook;

impl LoweringHook for WidgetHook {
    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let decl = &input.decl;
        if decl.generated_id == "fail" {
            return Err(vec![Diagnostic::error("E9999", "hook failed", decl.span)]);
        }
        let mut body = vec![PdxNode::new("id", ident(&decl.generated_id))];
        if let Some(IrBlock::Effect(effects)) = decl.blocks.get("on_use") {
            body.push(PdxNode::new(
                "on_use",
                PdxValue::Block(lower_effects(effects, &ctx())),
            ));
        }
        let path = if decl.generated_id == "escape" {
            "../outside.txt".to_string()
        } else {
            format!("widgets/{}.txt", input.mod_id)
        };
        Ok(LoweringOutput {
            files: vec![OutputFile {
                path,
                nodes: vec![PdxNode::new("widget", PdxValue::Block(body))],
            }],
            loc: vec![IrLoc {
                key: format!("{}.extra", decl.generated_id),
                text: "Extra".into(),
                span: decl.span,
            }],
            ..Default::default()
        })
    }
}

pub struct TestPack {
    data: PackData,
    hook: WidgetHook,
    startup: bool,
}

impl TestPack {
    pub fn new() -> Self {
        TestPack {
            data: PackData::default(),
            hook: WidgetHook,
            startup: false,
        }
    }

    /// Runs effects when a game starts (`start/<mod_id>_start.txt`,
    /// `hooks = { on_start = { run = { … } } }`); scopes `Thing`
    /// (`every_thing`) and `Place` (`every_place`).
    pub fn with_startup() -> Self {
        let data = PackData::from_toml(
            "[[scope]]\nname = \"Thing\"\ngame_name = \"THING\"\nevery_effect = \"every_thing\"\n\
             [[scope]]\nname = \"Place\"\ngame_name = \"PLACE\"\nevery_effect = \"every_place\"\n",
        )
        .unwrap();
        TestPack {
            data,
            hook: WidgetHook,
            startup: true,
        }
    }
}

impl GamePack for TestPack {
    fn id(&self) -> &str {
        "testgame"
    }
    fn data(&self) -> &PackData {
        &self.data
    }
    fn lib_dir(&self) -> &Path {
        Path::new("lib")
    }
    fn hook(&self, name: &str) -> Option<&dyn LoweringHook> {
        (name == "widget").then_some(&self.hook as &dyn LoweringHook)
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
    fn output_path(&self, kind: &OutputKind, mod_id: &str) -> String {
        match kind {
            OutputKind::ScriptedEffects => format!("fx/{mod_id}_fx.txt"),
            OutputKind::ScriptedTriggers => format!("tr/{mod_id}_tr.txt"),
            OutputKind::Localisation { language } => format!("loc/{language}/{mod_id}.yml"),
        }
    }
    fn variables(&self) -> &VariableSyntax {
        &VARS
    }
    fn compare_ops(&self) -> &[PdxOp] {
        &OPS
    }
    /// `db/` files wrap their entries two levels deep (`ideas = { country = { … } }`);
    /// `start/` files three (`hooks = { on_start = { run = { … } } }`).
    fn merge_depth(&self, path: &str) -> usize {
        if path.starts_with("db/") {
            2
        } else if path.starts_with("start/") {
            3
        } else {
            0
        }
    }
    fn startup_effects(&self, mod_id: &str) -> Option<StartupEffects> {
        self.startup.then(|| StartupEffects {
            path: format!("start/{mod_id}_start.txt"),
            blocks: vec!["hooks".into(), "on_start".into(), "run".into()],
        })
    }
}
