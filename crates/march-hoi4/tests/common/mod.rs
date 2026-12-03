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
            form: Default::default(),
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
            build: Default::default(),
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

/// Output of [`compile`]: files by path (text) and diagnostics.
pub struct Compiled {
    pub files: std::collections::BTreeMap<String, String>,
    pub diagnostics: Vec<march_diagnostics::Diagnostic>,
    /// Changes to the game's files (a setup's), in declaration order.
    pub patches: Vec<march_ir::ir::FilePatch>,
}

impl Compiled {
    pub fn file(&self, path: &str) -> &str {
        self.files
            .get(path)
            .unwrap_or_else(|| panic!("no {path}; have {:?}", self.files.keys()))
    }

    pub fn codes(&self) -> Vec<&'static str> {
        self.diagnostics.iter().map(|d| d.code).collect()
    }

    #[track_caller]
    pub fn assert_clean(&self) {
        let errs: Vec<_> = self
            .diagnostics
            .iter()
            .filter(|d| d.severity == march_diagnostics::Severity::Error)
            .collect();
        assert!(errs.is_empty(), "{errs:#?}");
    }
}

/// Checks `src` (module `main`, mod id `m`, no game data) with the bundled
/// pack and generates its files, as `march build` would.
pub fn compile(src: &str) -> Compiled {
    compile_with(src, march_gamepack::GameData::default(), Vec::new())
}

pub fn compile_with(src: &str, game: march_gamepack::GameData, icons: Vec<String>) -> Compiled {
    compile_files_with(&[("main", src)], game, icons)
}

/// [`compile`] of several modules `(module, source)` (files
/// `src/<module>.march`, in this order).
pub fn compile_files(files: &[(&str, &str)]) -> Compiled {
    compile_files_with(files, march_gamepack::GameData::default(), Vec::new())
}

pub fn compile_files_with(
    files: &[(&str, &str)],
    game: march_gamepack::GameData,
    icons: Vec<String>,
) -> Compiled {
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    compile_files_with_pack(&pack, files, game, icons)
}

/// [`compile_files_with`] with another HOI4 pack (one loaded from a
/// changed copy of `packs/hoi4`). Hooks get the game objects the pack
/// asks for (`BuildContext::objects`), as `march build` gives them.
pub fn compile_files_with_pack(
    pack: &march_hoi4::Hoi4Pack,
    files: &[(&str, &str)],
    game: march_gamepack::GameData,
    icons: Vec<String>,
) -> Compiled {
    use march_diagnostics::{FileId, Severity};
    use march_gamepack::GamePack;
    let objects = std::sync::Arc::new(game.facts(pack.hook_objects()));
    let (pack_lib, lib_diags) = march_sema::load_pack_lib(pack, FileId(80));
    assert!(lib_diags.is_empty(), "{lib_diags:#?}");
    let files = files
        .iter()
        .enumerate()
        .map(|(i, (module, src))| {
            let file = FileId(i as u32);
            let (ast, syntax) = march_syntax::parse(file, src);
            assert!(syntax.is_empty(), "{syntax:#?}");
            march_sema::SourceInput {
                path: format!("src/{module}.march"),
                module: (*module).into(),
                file,
                source: (*src).into(),
                ast,
                origin: march_project::naming::NameOrigin::Own,
            }
        })
        .collect();
    let input = march_sema::CheckInput {
        mod_id: "m".into(),
        files,
        pack_lib,
        libraries: Vec::new(),
        variant: march_sema::Variant::default(),
        game,
        ids: march_project::ids::IdRegistry::default(),
        icons,
    };
    let checked = march_sema::check(&input, pack);
    let mut diagnostics = checked.diagnostics.clone();
    let mut files = std::collections::BTreeMap::new();
    let mut patches = Vec::new();
    if !diagnostics.iter().any(|d| d.severity == Severity::Error) {
        let mut cg = checked.codegen_input("m");
        cg.build.objects = objects;
        let output = march_codegen::generate(&cg, &checked.construct_registry(), pack);
        diagnostics.extend(output.diagnostics);
        for f in output.files {
            files.insert(f.path, String::from_utf8(f.bytes).unwrap());
        }
        patches = output.patches;
    }
    Compiled {
        files,
        diagnostics,
        patches,
    }
}
