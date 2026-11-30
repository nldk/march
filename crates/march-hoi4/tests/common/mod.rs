#![allow(dead_code)]

use std::path::{Path, PathBuf};

/// A fresh, empty temp folder unique to this test process and name.
pub fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("march-hoi4-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes `files` (relative path, content) below `root`, creating folders.
pub fn write_tree(root: &Path, files: &[(&str, &str)]) {
    for (rel, text) in files {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

pub mod ir {
    use march_diagnostics::{FileId, Span};
    use march_ir::ir::*;
    use march_ir::types::{Constness, Type, UnitKind};
    use march_pdx::{Fixed, PdxOp, PdxValue};
    use std::collections::BTreeMap;

    pub fn sp(start: u32) -> Span {
        Span::new(FileId(0), start, start + 1)
    }

    pub fn typed(value: PdxValue, ty: Type) -> Typed<IrArg> {
        Typed {
            node: IrArg::Const(value),
            ty,
            constness: Constness::Const,
            span: sp(0),
        }
    }

    pub fn text(s: &str) -> Typed<IrArg> {
        typed(PdxValue::Str(s.into()), Type::String)
    }

    pub fn ident(s: &str) -> Typed<IrArg> {
        typed(PdxValue::Ident(s.into()), Type::Ident)
    }

    pub fn boolean(b: bool) -> Typed<IrArg> {
        typed(
            PdxValue::Ident(if b { "yes" } else { "no" }.into()),
            Type::Bool,
        )
    }

    pub fn days(n: i64) -> Typed<IrArg> {
        typed(PdxValue::Int(n), Type::Int(UnitKind::Days))
    }

    pub fn int(n: i64) -> Typed<IrArg> {
        typed(PdxValue::Int(n), Type::Int(UnitKind::None))
    }

    pub fn decl(construct: &str, id: &str) -> IrDecl {
        IrDecl {
            construct: construct.into(),
            generated_id: id.into(),
            for_target: None,
            for_scope: None,
            fields: BTreeMap::new(),
            clauses: BTreeMap::new(),
            blocks: BTreeMap::new(),
            children: Vec::new(),
            layout: None,
            span: sp(0),
        }
    }

    pub fn call(name: &str, value: PdxValue) -> IrEffect {
        IrEffect::Call {
            game_name: name.into(),
            args: vec![("value".into(), IrArg::Const(value))],
            span: sp(1),
        }
    }

    pub fn pp(n: i64) -> IrEffect {
        call("add_political_power", PdxValue::Int(n))
    }

    pub fn trig(name: &str, value: &str) -> IrTrigger {
        IrTrigger::Call {
            game_name: name.into(),
            args: vec![("value".into(), IrArg::Const(PdxValue::Ident(value.into())))],
            span: sp(2),
        }
    }

    pub fn stability_below(thousandths: i64) -> IrTrigger {
        IrTrigger::Compare {
            game_name: "has_stability".into(),
            op: PdxOp::Lt,
            value: IrArg::Const(PdxValue::Fixed(Fixed(thousandths))),
            span: sp(3),
        }
    }

    pub fn loc(key: &str, text: &str) -> IrLoc {
        IrLoc {
            key: key.into(),
            text: text.into(),
            span: sp(4),
        }
    }

    pub fn input(decl: IrDecl, loc: Vec<IrLoc>) -> march_ir::LoweringInput {
        march_ir::LoweringInput {
            decl,
            loc,
            mod_id: "m".into(),
        }
    }
}

/// Runs the named hook of the bundled pack.
pub fn lower(
    hook: &str,
    input: &march_ir::LoweringInput,
) -> Result<march_ir::LoweringOutput, Vec<march_diagnostics::Diagnostic>> {
    use march_gamepack::GamePack;
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    pack.hook(hook).expect("hook exists").lower(input)
}

/// The single output file's path and script text.
pub fn script(out: &march_ir::LoweringOutput) -> (String, String) {
    assert_eq!(out.files.len(), 1, "{:?}", out.files);
    (
        out.files[0].path.clone(),
        march_pdx::write_script(&out.files[0].nodes),
    )
}

/// The installed game, if present (for `#[ignore]` tests).
pub fn real_install() -> Option<PathBuf> {
    use march_gamepack::GamePack;
    march_hoi4::Hoi4Pack::bundled().ok()?.detect_install()
}
