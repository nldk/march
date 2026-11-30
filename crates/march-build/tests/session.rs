mod common;

use common::*;
use march_build::BuildError;
use march_build::build::BuildMode;
use march_build::session::{Options, PackRegistration, Session};
use march_build::variant::VariantSpec;
use march_gamepack::GamePack;
use std::fs;

fn fake() -> Result<Box<dyn GamePack>, String> {
    Ok(Box::new(FakePack::default()))
}

fn no_hint(_: &[String]) -> Vec<String> {
    Vec::new()
}

const PACKS: &[PackRegistration] = &[PackRegistration {
    id: "game",
    load: fake,
    game_version: "1.*",
    main_template: "",
    reload_hint: no_hint,
}];

fn opts(dir: &std::path::Path) -> Options {
    Options {
        project_dir: dir.to_owned(),
        variant: VariantSpec::Default,
        debug: false,
        cache_dir: None,
        game_dir: None,
    }
}

#[test]
fn pack_lib_files_are_registered_after_the_project() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = project(tmp.path(), &[("src/main.march", "x")]);
    let lib = tmp.path().join("packlib");
    write(&lib, "b.march", "construct b {}");
    write(&lib, "a.march", "construct a {}");
    write(&lib, "notes.txt", "ignored");
    let before = p.sources.files().len() as u32;
    let pack = FakePack {
        lib: lib.clone(),
        ..FakePack::default()
    };
    let ids = p.register_pack_lib(&pack);
    assert_eq!(
        ids,
        vec![
            march_diagnostics::FileId(before),
            march_diagnostics::FileId(before + 1)
        ]
    );
    let a = p.sources.get(ids[0]).unwrap();
    assert_eq!(a.display, "game/lib/a.march");
    assert_eq!(a.text, "construct a {}");
    assert!(matches!(
        a.origin,
        march_build::source::Origin::PackLib { .. }
    ));
    // Not project sources (fmt, the compiler's own files).
    assert_eq!(p.sources.march_files().count(), 1);
    // Idempotent.
    assert_eq!(p.register_pack_lib(&pack), ids);
}

#[test]
fn opens_from_a_subfolder_and_builds() {
    let tmp = tempfile::tempdir().unwrap();
    project(tmp.path(), &[("src/main.march", "x")]);
    let mut o = opts(tmp.path());
    o.project_dir = tmp.path().join("src");
    let s = Session::open(&o, PACKS).unwrap();
    assert_eq!(s.variant.name, "default");
    assert_eq!(s.registration.id, "game");
    let report = s.build(&FakeCompiler::default(), BuildMode::Write).unwrap();
    assert!(report.written);
}

#[test]
fn unknown_game_is_e0902_at_the_game_key() {
    let tmp = tempfile::tempdir().unwrap();
    write(
        tmp.path(),
        "mod.toml",
        &MOD_TOML.replace("\"game\"", "\"other\""),
    );
    let Err(BuildError::Diagnostics {
        diagnostics,
        sources,
    }) = Session::open(&opts(tmp.path()), PACKS)
    else {
        panic!("expected E0902")
    };
    assert_eq!(diagnostics[0].code, "E0902");
    let span = diagnostics[0].primary.span;
    assert_eq!(
        &sources.files()[0].text[span.start as usize..span.end as usize],
        "game"
    );
    assert!(diagnostics[0].help.as_ref().unwrap().contains("game"));
}

#[test]
fn unknown_variant_is_reported_with_sources() {
    let tmp = tempfile::tempdir().unwrap();
    project(tmp.path(), &[]);
    let mut o = opts(tmp.path());
    o.variant = VariantSpec::Named("nope".into());
    let Err(BuildError::Diagnostics { diagnostics, .. }) = Session::open(&o, PACKS) else {
        panic!("expected E0903")
    };
    assert_eq!(diagnostics[0].code, "E0903");
}

#[test]
fn missing_mods_are_warnings_carried_into_the_build_report() {
    let tmp = tempfile::tempdir().unwrap();
    write(
        tmp.path(),
        "mod.toml",
        &format!("{MOD_TOML}\n[mods]\ngone = {{ workshop = 5 }}\n"),
    );
    let s = Session::open(&opts(tmp.path()), PACKS).unwrap();
    assert_eq!(s.warnings.len(), 1);
    let report = s.build(&FakeCompiler::default(), BuildMode::Check).unwrap();
    assert_eq!(report.diagnostics[0].code, "W0901");
}

#[test]
fn install_without_a_known_mod_folder_asks_for_one() {
    let tmp = tempfile::tempdir().unwrap();
    project(tmp.path(), &[("src/main.march", "x")]);
    let s = Session::open(&opts(tmp.path()), PACKS).unwrap();
    let report = s.build(&FakeCompiler::default(), BuildMode::Write).unwrap();
    let err = s.install(&report, None, &Default::default()).unwrap_err();
    assert!(err.to_string().contains("--mod-dir"), "{err}");
    let dir = tmp.path().join("mods");
    let r = s.install(&report, Some(&dir), &Default::default()).unwrap();
    assert!(r.folder.join("out/main.txt").is_file());
    assert!(fs::read_dir(&dir).unwrap().count() == 2);
}
