//! Builders for hand-written IR.
#![allow(dead_code)]

use march_check::{Allow, Program};
use march_codegen::{CodegenInput, Item};
use march_diagnostics::{FileId, Span};
use march_gamepack::checks::*;
use march_gamepack::data::{CallDef, PackData, ParamDef, ParamType};
use march_ir::ir::*;
use march_ir::types::{Constness, Type};
use march_pdx::PdxValue;

pub fn sp(start: u32, end: u32) -> Span {
    Span::new(FileId(1), start, end)
}

pub fn decl(construct: &str, id: &str, span: Span) -> IrDecl {
    IrDecl {
        form: Default::default(),
        construct: construct.into(),
        generated_id: id.into(),
        for_target: None,
        for_scope: None,
        fields: Default::default(),
        clauses: Default::default(),
        blocks: Default::default(),
        children: Vec::new(),
        layout: None,
        span,
    }
}

pub fn typed(node: IrArg, span: Span) -> Typed<IrArg> {
    Typed {
        node,
        ty: Type::Ident,
        constness: Constness::Const,
        span,
    }
}

pub fn ident(s: &str) -> IrArg {
    IrArg::Const(PdxValue::Ident(s.into()))
}

pub fn string(s: &str) -> IrArg {
    IrArg::Const(PdxValue::Str(s.into()))
}

pub fn with_field(mut d: IrDecl, name: &str, value: IrArg) -> IrDecl {
    let span = d.span;
    d.fields.insert(name.into(), typed(value, span));
    d
}

pub fn with_effects(mut d: IrDecl, block: &str, effects: Vec<IrEffect>) -> IrDecl {
    d.blocks.insert(block.into(), IrBlock::Effect(effects));
    d
}

pub fn with_refs(mut d: IrDecl, clause: &str, refs: RefExpr) -> IrDecl {
    d.clauses.insert(clause.into(), IrClause::Refs(refs));
    d
}

pub fn with_trigger(mut d: IrDecl, clause: &str, t: IrTrigger) -> IrDecl {
    d.clauses.insert(clause.into(), IrClause::Trigger(t));
    d
}

pub fn call(name: &str, value: &str, span: Span) -> IrEffect {
    IrEffect::Call {
        game_name: name.into(),
        args: vec![("value".into(), ident(value))],
        span,
    }
}

pub fn tcall(name: &str, value: &str, span: Span) -> IrTrigger {
    IrTrigger::Call {
        game_name: name.into(),
        args: vec![("value".into(), ident(value))],
        span,
    }
}

pub fn id(x: &str) -> RefExpr {
    RefExpr::Id(x.into())
}

pub fn program(decls: Vec<IrDecl>) -> Program {
    Program {
        code: CodegenInput {
            mod_id: "m".into(),
            items: decls
                .into_iter()
                .map(|decl| Item::Decl {
                    decl,
                    loc: Vec::new(),
                })
                .collect(),
            ..CodegenInput::default()
        },
        ..Program::default()
    }
}

pub fn allow(span: Span, lints: &[&str]) -> Allow {
    Allow {
        span,
        lints: lints.iter().map(|s| s.to_string()).collect(),
    }
}

fn flag_call(name: &str) -> CallDef {
    CallDef {
        game_name: name.into(),
        march_name: String::new(),
        scopes: Vec::new(),
        params: vec![ParamDef {
            name: "value".into(),
            march_name: None,
            ty: ParamType::Ref("Flag".into()),
            accepts_variable: false,
            unit: None,
            optional: false,
            ref_match: Default::default(),
            label: None,
        }],
        description: String::new(),
        label: None,
        group: None,
    }
}

/// `set_flag`, `clr_flag` effects and `has_flag` trigger, all over `Flag`.
pub fn pack() -> PackData {
    PackData {
        effects: vec![flag_call("set_flag"), flag_call("clr_flag")],
        triggers: vec![flag_call("has_flag")],
        ..PackData::default()
    }
}

fn test(field: &str, is: FieldIs) -> FieldTest {
    FieldTest {
        field: field.into(),
        is,
    }
}

/// Rules shaped like a real game pack's, with neutral names.
pub fn rules() -> CheckRules {
    CheckRules {
        unreferenced: vec![UnreferencedRule {
            construct: "event".into(),
            unless: vec![
                test("triggeredOnly", FieldIs::False),
                test("mtth", FieldIs::NonZero),
            ],
        }],
        prerequisites: vec![PrerequisiteRule {
            construct: "focus".into(),
            requires: "requires".into(),
            excludes: Some("excludes".into()),
        }],
        flag_kinds: vec!["Flag".into()],
        visible_text: vec![TextRule {
            construct: "event".into(),
            field: "title".into(),
            loc_key: "{id}.title".into(),
            unless: vec![test("hidden", FieldIs::True)],
        }],
        icons: vec![IconRule {
            construct: "focus".into(),
            field: "icon".into(),
            default: Some("goal_unknown".into()),
            prefix: "GFX_".into(),
            unless: Vec::new(),
        }],
        sprites: Some(SpriteRule {
            dirs: vec!["interface".into()],
            extension: "gfx".into(),
            container: "spriteTypes".into(),
        }),
        saved: vec!["event".into(), "focus".into()],
        ids: vec![
            IdRule {
                kind: "event".into(),
                dir: "events".into(),
                path: vec!["country_event|news_event".into()],
                field: Some("id".into()),
                extension: "txt".into(),
            },
            IdRule {
                kind: "focus".into(),
                dir: "common/national_focus".into(),
                path: vec!["focus_tree".into(), "focus".into()],
                field: Some("id".into()),
                extension: "txt".into(),
            },
            IdRule {
                kind: "idea".into(),
                dir: "common/ideas".into(),
                path: vec!["ideas".into(), "*".into(), "*".into()],
                field: None,
                extension: "txt".into(),
            },
            IdRule {
                kind: "scripted effect".into(),
                dir: "common/scripted_effects".into(),
                path: vec!["*".into()],
                field: None,
                extension: "txt".into(),
            },
        ],
        loc_dir: Some("localisation".into()),
        ignore_files: vec!["descriptor.mod".into()],
        error_log: Some("logs/error.log".into()),
        tests: None,
    }
}
