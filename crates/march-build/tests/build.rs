mod common;

use common::*;
use march_build::build::{BuildMode, build};
use march_build::compiler::{GeneratedFile, PlaceholderCompiler};
use march_build::variant::{VariantSpec, resolve_variant};
use march_diagnostics::{Diagnostic, FileId, Span};
use march_project::ids::IdRegistry;
use march_project::paths::SourceMap;
use std::fs;

fn default_variant(p: &march_build::project::Project) -> march_build::variant::Variant {
    resolve_variant(&p.manifest, &VariantSpec::Default, false).unwrap()
}

#[test]
fn build_writes_tree_descriptor_and_source_map() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(
        tmp.path(),
        &[("src/main.march", "hello"), ("src/events/a.march", "ev")],
    );
    let v = default_variant(&p);
    let report = build(
        &p,
        &v,
        &FakePack::default(),
        &FakeCompiler::default(),
        BuildMode::Write,
    )
    .unwrap();
    assert!(report.written);
    assert!(report.diagnostics.is_empty());

    let target = tmp.path().join("target/default");
    assert_eq!(report.out_dir, target);
    assert_eq!(report.mod_dir, target.join("widgets"));
    assert_eq!(
        tree(&target),
        [
            "widgets.marchmap.json",
            "widgets.mod",
            "widgets/descriptor.mod",
            "widgets/out/a.txt",
            "widgets/out/main.txt",
        ]
    );
    assert_eq!(
        fs::read_to_string(target.join("widgets/out/main.txt")).unwrap(),
        "default|hello"
    );
    let outer = fs::read_to_string(target.join("widgets.mod")).unwrap();
    let expected_path =
        march_project::paths::descriptor_path_value(&target.join("widgets").to_string_lossy());
    assert!(
        outer.contains(&format!("path=\"{expected_path}\"")),
        "{outer}"
    );
    let map =
        SourceMap::from_json(&fs::read_to_string(target.join("widgets.marchmap.json")).unwrap())
            .unwrap();
    assert_eq!(map.entries.len(), 2);
    assert_eq!(map.entries[0].src_file, "src/events/a.march");
    assert_eq!(report.changed.len(), 3, "{:?}", report.changed);
}

#[test]
fn rebuild_removes_stale_files_and_reports_only_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(
        tmp.path(),
        &[("src/main.march", "1"), ("src/old.march", "x")],
    );
    let v = default_variant(&p);
    build(
        &p,
        &v,
        &FakePack::default(),
        &FakeCompiler::default(),
        BuildMode::Write,
    )
    .unwrap();
    write(tmp.path(), "target/default/unrelated.txt", "keep");

    fs::remove_file(tmp.path().join("src/old.march")).unwrap();
    write(tmp.path(), "src/main.march", "2");
    let p = load(tmp.path());
    let report = build(
        &p,
        &v,
        &FakePack::default(),
        &FakeCompiler::default(),
        BuildMode::Write,
    )
    .unwrap();
    let target = tmp.path().join("target/default");
    assert!(!target.join("widgets/out/old.txt").exists());
    assert_eq!(
        fs::read_to_string(target.join("unrelated.txt")).unwrap(),
        "keep"
    );
    assert_eq!(report.changed, ["out/main.txt"]);
}

#[test]
fn stale_empty_folders_are_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut c = FakeCompiler::default();
    c.extra.push(GeneratedFile {
        path: "deep/er/x.txt".into(),
        bytes: b"x".to_vec(),
    });
    let p = project(tmp.path(), &[]);
    let v = default_variant(&p);
    build(&p, &v, &FakePack::default(), &c, BuildMode::Write).unwrap();
    assert!(
        tmp.path()
            .join("target/default/widgets/deep/er/x.txt")
            .exists()
    );
    build(
        &p,
        &v,
        &FakePack::default(),
        &FakeCompiler::default(),
        BuildMode::Write,
    )
    .unwrap();
    assert!(!tmp.path().join("target/default/widgets/deep").exists());
}

#[test]
fn error_diagnostic_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path(), &[("src/main.march", "x")]);
    let v = default_variant(&p);
    let c = FakeCompiler {
        diagnostics: vec![Diagnostic::error(
            "E0302",
            "bad",
            Span::new(FileId(1), 0, 1),
        )],
        assign_ids: vec!["main::A".into()],
        ..Default::default()
    };
    let report = build(&p, &v, &FakePack::default(), &c, BuildMode::Write).unwrap();
    assert!(!report.written);
    assert_eq!(report.diagnostics.len(), 1);
    assert!(!tmp.path().join("target").exists());
    assert!(!tmp.path().join("march.ids.toml").exists());
}

#[test]
fn warnings_do_not_block_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path(), &[("src/main.march", "x")]);
    let v = default_variant(&p);
    let c = FakeCompiler {
        diagnostics: vec![Diagnostic::warning(
            "W0501",
            "old",
            Span::new(FileId(1), 0, 1),
        )],
        ..Default::default()
    };
    let report = build(&p, &v, &FakePack::default(), &c, BuildMode::Write).unwrap();
    assert!(report.written);
}

#[test]
fn check_mode_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path(), &[("src/main.march", "x")]);
    let v = default_variant(&p);
    let c = FakeCompiler {
        assign_ids: vec!["main::A".into()],
        ..Default::default()
    };
    let report = build(&p, &v, &FakePack::default(), &c, BuildMode::Check).unwrap();
    assert!(!report.written);
    assert!(report.diagnostics.is_empty());
    assert!(!tmp.path().join("target").exists());
    assert!(!tmp.path().join("march.ids.toml").exists());
}

#[test]
fn ids_are_written_when_the_compiler_assigns_new_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path(), &[("src/main.march", "x")]);
    let v = default_variant(&p);
    let c = FakeCompiler {
        assign_ids: vec!["main::A".into(), "main::B".into()],
        ..Default::default()
    };
    build(&p, &v, &FakePack::default(), &c, BuildMode::Write).unwrap();
    let ids =
        IdRegistry::load(&fs::read_to_string(tmp.path().join("march.ids.toml")).unwrap()).unwrap();
    assert_eq!(ids.get("main::B"), Some(2));
}

#[test]
fn escaping_or_duplicate_output_paths_are_e0908() {
    for bad in [
        "../evil.txt",
        "/abs.txt",
        "a/../../b.txt",
        "out/main.txt",
        "C:/x.txt",
        "a\\b.txt",
        "",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let p = project(tmp.path(), &[("src/main.march", "x")]);
        let v = default_variant(&p);
        let c = FakeCompiler {
            extra: vec![GeneratedFile {
                path: bad.into(),
                bytes: vec![],
            }],
            ..Default::default()
        };
        let report = build(&p, &v, &FakePack::default(), &c, BuildMode::Write).unwrap();
        assert_eq!(report.diagnostics.len(), 1, "{bad}");
        assert_eq!(report.diagnostics[0].code, "E0908", "{bad}");
        assert!(!tmp.path().join("target").exists(), "{bad}");
        assert!(!tmp.path().parent().unwrap().join("evil.txt").exists());
    }
}

#[test]
fn variants_get_their_own_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path(), &[("src/main.march", "x")]);
    write(
        tmp.path(),
        "mod.toml",
        &format!(
            "{MOD_TOML}\n[mods]\nother = {{ workshop = 1 }}\n[variants]\nbig = {{ with = [\"other\"] }}\n"
        ),
    );
    let p2 = load(tmp.path());
    let big = resolve_variant(&p2.manifest, &VariantSpec::Named("big".into()), false).unwrap();
    let adhoc = resolve_variant(
        &p2.manifest,
        &VariantSpec::With(vec!["other".into()]),
        false,
    )
    .unwrap();
    for v in [default_variant(&p), big, adhoc] {
        build(
            &p2,
            &v,
            &FakePack::default(),
            &FakeCompiler::default(),
            BuildMode::Write,
        )
        .unwrap();
    }
    let target = tmp.path().join("target");
    assert_eq!(
        fs::read_to_string(target.join("big/widgets/out/main.txt")).unwrap(),
        "big|x"
    );
    assert_eq!(
        fs::read_to_string(target.join("other/widgets/out/main.txt")).unwrap(),
        "other|x"
    );
    assert_eq!(
        fs::read_to_string(target.join("default/widgets/out/main.txt")).unwrap(),
        "default|x"
    );
    let big_desc = fs::read_to_string(target.join("big/widgets/descriptor.mod")).unwrap();
    assert!(big_desc.contains("\"other\""), "{big_desc}");
    let def_desc = fs::read_to_string(target.join("default/widgets/descriptor.mod")).unwrap();
    assert!(!def_desc.contains("\"other\""), "{def_desc}");
}

#[test]
fn placeholder_compiler_reports_e0906() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path(), &[("src/main.march", "x")]);
    let v = default_variant(&p);
    let report = build(
        &p,
        &v,
        &FakePack::default(),
        &PlaceholderCompiler,
        BuildMode::Write,
    )
    .unwrap();
    assert_eq!(report.diagnostics[0].code, "E0906");
    assert!(report.diagnostics[0].message.contains("not available yet"));
    assert!(!tmp.path().join("target").exists());
}
