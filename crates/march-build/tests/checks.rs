//! Track G's checks inside the build: lints and save checks when the
//! compiler returns the checked program; conflicts and error.log
//! translation per session.
mod common;

use common::*;
use march_build::build::{BuildMode, build};
use march_build::checks::error_log_path;
use march_build::session::{Options, PackRegistration, Session};
use march_build::variant::{VariantSpec, resolve_variant};
use march_check::{Program, UNLOCATED};
use march_codegen::{CodegenInput, Item};
use march_diagnostics::{Diagnostic, FileId, Span};
use march_gamepack::GamePack;
use march_gamepack::checks::CheckRules;
use march_ir::ir::{IrArg, IrBlock, IrDecl, IrEffect};
use march_pdx::PdxValue;
use std::fs;
use std::path::Path;

fn sp(start: u32, end: u32) -> Span {
    Span::new(FileId(1), start, end)
}

fn event(id: &str, start: u32, effects: Vec<IrEffect>) -> IrDecl {
    IrDecl {
        form: Default::default(),
        construct: "event".into(),
        generated_id: id.into(),
        for_target: None,
        for_scope: None,
        fields: Default::default(),
        clauses: Default::default(),
        blocks: [("immediate".to_owned(), IrBlock::Effect(effects))].into(),
        children: Vec::new(),
        layout: None,
        span: sp(start, start + 1),
    }
}

fn program(decls: Vec<IrDecl>) -> Program {
    Program {
        code: CodegenInput {
            mod_id: "widgets".into(),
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

fn set_var(name: &str) -> IrEffect {
    IrEffect::SetVar {
        name: name.into(),
        value: IrArg::Const(PdxValue::Int(1)),
        span: sp(0, 1),
    }
}

fn rules() -> CheckRules {
    CheckRules::from_toml(
        "saved = [\"event\"]\nignore_files = [\"descriptor.mod\"]\nerror_log = \"logs/error.log\"\n",
    )
    .unwrap()
}

fn pack() -> FakePack {
    FakePack {
        checks: Some(rules()),
        ..FakePack::default()
    }
}

fn codes(d: &[Diagnostic]) -> Vec<&str> {
    d.iter().map(|d| d.code).collect()
}

fn compiler(p: Program) -> FakeCompiler {
    FakeCompiler {
        program: Some(p),
        ..FakeCompiler::default()
    }
}

#[test]
fn lints_and_stale_ids_run_when_the_compiler_returns_the_program() {
    let tmp = tempfile::tempdir().unwrap();
    write(tmp.path(), "march.ids.toml", "[ids]\n\"ev::Gone\" = 1\n");
    let p = project(tmp.path(), &[("src/main.march", "x")]);
    let v = resolve_variant(&p.manifest, &VariantSpec::Default, false).unwrap();
    let c = compiler(program(vec![event(
        "widgets.1",
        0,
        vec![set_var("widgets__v")],
    )]));
    let report = build(&p, &v, &pack(), &c, BuildMode::Check).unwrap();
    assert_eq!(
        codes(&report.diagnostics),
        ["W1104", "W0702"],
        "{:?}",
        report.diagnostics
    );
    assert!(!report.has_errors());
    assert!(!tmp.path().join("target").exists(), "check writes nothing");

    let plain = build(&p, &v, &pack(), &FakeCompiler::default(), BuildMode::Check).unwrap();
    assert!(plain.diagnostics.is_empty(), "no program, no checks");
}

#[test]
fn ids_json_written_and_removed_id_warns_next_build() {
    // Without an installed build, nothing warns (development).
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path(), &[("src/main.march", "x")]);
    let v = resolve_variant(&p.manifest, &VariantSpec::Default, false).unwrap();
    let both = compiler(program(vec![
        event("widgets.1", 0, vec![]),
        event("widgets.2", 5, vec![]),
    ]));
    let first = build(&p, &v, &pack(), &both, BuildMode::Write).unwrap();
    assert!(
        first.written && first.diagnostics.is_empty(),
        "{:?}",
        first.diagnostics
    );
    let ids_file = tmp.path().join("target/default/widgets.ids.json");
    let saved = fs::read_to_string(&ids_file).unwrap();
    assert!(saved.contains("widgets.2"), "{saved}");

    let one = compiler(program(vec![event("widgets.1", 0, vec![])]));
    let dev = build(&p, &v, &pack(), &one, BuildMode::Check).unwrap();
    assert!(dev.diagnostics.is_empty(), "{:?}", dev.diagnostics);
    // `march install` keeps the installed build's record: from then on,
    // IDs it had that are gone warn.
    fs::copy(
        &ids_file,
        tmp.path().join("target/default/widgets.installed.ids.json"),
    )
    .unwrap();
    let check = build(&p, &v, &pack(), &one, BuildMode::Check).unwrap();
    assert_eq!(codes(&check.diagnostics), ["W1130"]);
    assert_eq!(check.diagnostics[0].primary.span, UNLOCATED);
    assert_eq!(
        fs::read_to_string(&ids_file).unwrap(),
        saved,
        "check keeps the file"
    );

    let second = build(&p, &v, &pack(), &one, BuildMode::Write).unwrap();
    assert_eq!(codes(&second.diagnostics), ["W1130"]);
    assert!(!fs::read_to_string(&ids_file).unwrap().contains("widgets.2"));
}

fn load_checked() -> Result<Box<dyn GamePack>, String> {
    Ok(Box::new(FakePack {
        checks: Some(rules()),
        ..FakePack::default()
    }))
}

fn no_hint(_: &[String]) -> Vec<String> {
    Vec::new()
}

const PACKS: &[PackRegistration] = &[PackRegistration {
    id: "game",
    load: load_checked,
    game_version: "1.*",
    main_template: "",
    reload_hint: no_hint,
}];

fn session(root: &Path, game: &Path) -> Session<'static> {
    let opts = Options {
        project_dir: root.to_owned(),
        variant: VariantSpec::Default,
        debug: false,
        cache_dir: None,
        game_dir: Some(game.to_owned()),
    };
    Session::open(&opts, PACKS).unwrap_or_else(|e| panic!("{e:?}"))
}

#[test]
fn conflicts_need_a_build_and_skip_our_own_install() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("proj");
    let game = tmp.path().join("game");
    fs::create_dir_all(&game).unwrap();
    project(&root, &[("src/main.march", "x")]);
    let s = session(&root, &game);
    let mods = tmp.path().join("mods");
    let err = s.conflicts(Some(&mods)).unwrap_err().to_string();
    assert!(err.contains("march build"), "{err}");

    let built = root.join("target/default/widgets");
    write(&built, "descriptor.mod", "name=\"Widget Mod\"\n");
    write(
        &built,
        "events/w.txt",
        "country_event = { id = widgets.1 }\n",
    );
    // our own installed copy
    write(
        &mods,
        "widgets.mod",
        "name=\"Widget Mod\"\npath=\"mods/widgets\"\n",
    );
    write(&mods, "widgets/descriptor.mod", "name=\"Widget Mod\"\n");
    write(
        &mods,
        "widgets/events/w.txt",
        "country_event = { id = widgets.1 }\n",
    );
    // another mod writing the same file
    let other = tmp
        .path()
        .join("other")
        .to_string_lossy()
        .replace('\\', "/");
    write(
        &mods,
        "other.mod",
        &format!("name=\"Other\"\npath=\"{other}\"\n"),
    );
    write(
        &tmp.path().join("other"),
        "descriptor.mod",
        "name=\"Other\"\n",
    );
    write(&tmp.path().join("other"), "events/w.txt", "x = 1\n");

    let diags = s.conflicts(Some(&mods)).unwrap();
    assert_eq!(codes(&diags), ["W1110"], "{diags:?}");
    assert!(diags[0].message.contains("events/w.txt") && diags[0].message.contains("Other"));
}

#[test]
fn translate_log_maps_through_the_source_map() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("proj");
    let game = tmp.path().join("game");
    fs::create_dir_all(&game).unwrap();
    project(&root, &[("src/main.march", "event x\n")]);
    let s = session(&root, &game);
    let log = tmp.path().join("error.log");
    write(
        tmp.path(),
        "error.log",
        "[a][b]: events/w.txt:3: bad thing\n[a][b]: events/vanilla.txt:1: no\n",
    );
    assert!(s.translate_log(&log).is_err(), "nothing built yet");

    let target = root.join("target/default");
    write(&target, "widgets/events/w.txt", "a\nb\nc\n");
    write(
        &target,
        "widgets.marchmap.json",
        r#"{ "entries": [ { "out_file": "events/w.txt", "out_line": 1, "src_file": "src/main.march", "src_start": 0, "src_end": 5 } ] }"#,
    );
    let diags = s.translate_log(&log).unwrap();
    assert_eq!(codes(&diags), ["W1120"]);
    assert_eq!(diags[0].message, "bad thing");
    let main = s
        .project
        .sources
        .files()
        .iter()
        .find(|f| f.display == "src/main.march")
        .unwrap()
        .id;
    assert_eq!(diags[0].primary.span, Span::new(main, 0, 5));
}

#[test]
fn error_log_path_comes_from_the_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = FakePack {
        checks: Some(rules()),
        mod_dir: Some(tmp.path().join("user/mod")),
        ..FakePack::default()
    };
    assert_eq!(
        error_log_path(&pack),
        Some(tmp.path().join("user/logs/error.log"))
    );
    assert_eq!(error_log_path(&FakePack::default()), None, "no rules");
}

#[test]
fn missing_icon_lint_knows_the_built_icon_sprites() {
    use march_build::build::{CheckEnv, build_checked};
    use march_ir::ir::Typed;
    use march_ir::types::{Constness, Type};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("proj");
    let game = tmp.path().join("game");
    fs::create_dir_all(&game).unwrap();
    write(&root, "mod.toml", MOD_TOML);
    write(&root, "src/main.march", "x");
    write_bytes(&root, "icons/a.png", &png(2, 2));
    let p = load(&root);
    let v = resolve_variant(&p.manifest, &VariantSpec::Default, false).unwrap();
    let pack = FakePack {
        assets: Some(asset_spec()),
        checks: Some(
            CheckRules::from_toml(
                "sprites = { dirs = [\"interface\"], extension = \"gfx\", container = \"spriteTypes\" }\n\
                 [[icons]]\nconstruct = \"focus\"\nfield = \"icon\"\n",
            )
            .unwrap(),
        ),
        ..FakePack::default()
    };
    let plain = build(&p, &v, &pack, &FakeCompiler::default(), BuildMode::Check).unwrap();
    let sprite = plain.assets.icons[0].sprites[0].clone();

    let focus = |id: &str, icon: &str, start: u32| {
        let mut d = event(id, start, vec![]);
        d.construct = "focus".into();
        d.fields.insert(
            "icon".into(),
            Typed {
                node: IrArg::Const(PdxValue::Ident(icon.into())),
                ty: Type::Ident,
                constness: Constness::Const,
                span: d.span,
            },
        );
        d
    };
    let c = compiler(program(vec![
        focus("widgets__A", &sprite, 0),
        focus("widgets__B", "S_missing", 5),
    ]));
    // A folder without any sprite file is not a game install: W1106 would
    // report every sprite of the game, so the lint is skipped.
    let env = CheckEnv {
        sprite_roots: vec![game.clone()],
        ..CheckEnv::default()
    };
    let report = build_checked(&p, &v, &pack, &c, BuildMode::Check, &env).unwrap();
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);

    write(
        &game,
        "interface/game.gfx",
        "spriteTypes = { spriteType = { name = \"GFX_game\" texturefile = \"x.dds\" } }\n",
    );
    let report = build_checked(&p, &v, &pack, &c, BuildMode::Check, &env).unwrap();
    assert_eq!(
        codes(&report.diagnostics),
        ["W1106"],
        "{:?}",
        report.diagnostics
    );
    assert!(report.diagnostics[0].message.contains("S_missing"));
}
