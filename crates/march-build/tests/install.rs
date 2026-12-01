mod common;

use common::*;
use march_build::build::{BuildMode, build};
use march_build::install::{InstallOptions, MARKER, foreign_paths, install, install_with};
use march_build::variant::{VariantSpec, descriptor_manifest, resolve_variant};
use std::fs;
use std::path::{Path, PathBuf};

fn entries(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

struct Setup {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    mods: PathBuf,
}

fn setup() -> Setup {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("project");
    let mods = tmp.path().join("Paradox Interactive/Some Game/mod");
    // Other people's things in the mod folder.
    write(&mods, "other/descriptor.mod", "other");
    write(&mods, "other.mod", "other");
    write(&mods, "widgets_extra/keep.txt", "keep");
    write(&mods, "widgets.mod.bak", "keep");
    Setup {
        root,
        mods,
        _tmp: tmp,
    }
}

fn build_and_install(
    s: &Setup,
    pack: &FakePack,
) -> Result<march_build::install::InstallReport, march_build::BuildError> {
    build_and_install_with(s, pack, &InstallOptions::default())
}

fn build_and_install_with(
    s: &Setup,
    pack: &FakePack,
    options: &InstallOptions,
) -> Result<march_build::install::InstallReport, march_build::BuildError> {
    let p = load(&s.root);
    let v = resolve_variant(&p.manifest, &VariantSpec::Default, false).unwrap();
    let report = build(&p, &v, pack, &FakeCompiler::default(), BuildMode::Write).unwrap();
    assert!(report.written);
    let manifest = descriptor_manifest(&p.manifest, &v);
    if *options == InstallOptions::default() {
        install(&report.mod_dir, &manifest, pack, &s.mods)
    } else {
        install_with(&report.mod_dir, &manifest, pack, &s.mods, options)
    }
}

#[test]
fn install_copies_the_mod_and_writes_the_launcher_descriptor() {
    let s = setup();
    project(
        &s.root,
        &[("src/main.march", "v1"), ("src/old.march", "old")],
    );
    let r = build_and_install(&s, &FakePack::default()).unwrap();
    assert_eq!(r.folder, s.mods.join("widgets"));
    assert_eq!(
        r.descriptor.as_deref(),
        Some(s.mods.join("widgets.mod").as_path())
    );
    assert_eq!(
        tree(&s.mods.join("widgets")),
        [MARKER, "descriptor.mod", "out/main.txt", "out/old.txt"]
    );
    let outer = fs::read_to_string(s.mods.join("widgets.mod")).unwrap();
    let expected =
        march_project::paths::descriptor_path_value(&s.mods.join("widgets").to_string_lossy());
    assert!(outer.contains(&format!("path=\"{expected}\"")), "{outer}");
    assert_eq!(
        entries(&s.mods),
        [
            "other",
            "other.mod",
            "widgets",
            "widgets.mod",
            "widgets.mod.bak",
            "widgets_extra"
        ]
    );
}

#[test]
fn reinstall_replaces_the_previous_install_and_nothing_else() {
    let s = setup();
    project(
        &s.root,
        &[("src/main.march", "v1"), ("src/old.march", "old")],
    );
    build_and_install(&s, &FakePack::default()).unwrap();
    // Something the user dropped into the installed folder is replaced too.
    write(&s.mods, "widgets/stray.txt", "x");

    fs::remove_file(s.root.join("src/old.march")).unwrap();
    write(&s.root, "src/main.march", "v2");
    build_and_install(&s, &FakePack::default()).unwrap();

    assert_eq!(
        tree(&s.mods.join("widgets")),
        [MARKER, "descriptor.mod", "out/main.txt"]
    );
    assert_eq!(
        fs::read_to_string(s.mods.join("widgets/out/main.txt")).unwrap(),
        "default|v2"
    );
    assert_eq!(
        entries(&s.mods),
        [
            "other",
            "other.mod",
            "widgets",
            "widgets.mod",
            "widgets.mod.bak",
            "widgets_extra"
        ]
    );
    assert_eq!(
        fs::read_to_string(s.mods.join("other.mod")).unwrap(),
        "other"
    );
    assert_eq!(
        fs::read_to_string(s.mods.join("widgets_extra/keep.txt")).unwrap(),
        "keep"
    );
}

#[test]
fn install_creates_a_missing_mod_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("p");
    project(&root, &[("src/main.march", "x")]);
    let s = Setup {
        root,
        mods: tmp.path().join("fresh/mod"),
        _tmp: tmp,
    };
    build_and_install(&s, &FakePack::default()).unwrap();
    assert_eq!(entries(&s.mods), ["widgets", "widgets.mod"]);
}

#[test]
fn descriptor_files_outside_the_mods_paths_are_refused() {
    let s = setup();
    project(&s.root, &[("src/main.march", "x")]);
    let before = tree(&s.mods);
    let pack = FakePack {
        extra_descriptor: vec![(PathBuf::from("other.mod"), b"hijack".to_vec())],
        ..FakePack::default()
    };
    // Build accepts it (inside target/<variant>/), install must not.
    assert!(build_and_install(&s, &pack).is_err());
    assert_eq!(tree(&s.mods), before);
}

/// A hand-made mod that happens to have the same folder name.
fn foreign_mod(s: &Setup) {
    write(&s.mods, "widgets/events/precious.txt", "precious");
    write(
        &s.mods,
        "widgets.mod",
        "name=\"Hand made\"\nremote_file_id=\"123456\"\npath=\"mod/widgets\"\n",
    );
}

#[test]
fn a_folder_march_did_not_install_is_never_replaced() {
    let s = setup();
    project(&s.root, &[("src/main.march", "x")]);
    foreign_mod(&s);
    let before = tree(&s.mods);
    let err = build_and_install(&s, &FakePack::default()).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("--force") && msg.contains("widgets"), "{msg}");
    assert_eq!(tree(&s.mods), before);
    assert_eq!(
        fs::read_to_string(s.mods.join("widgets/events/precious.txt")).unwrap(),
        "precious"
    );
    assert!(
        fs::read_to_string(s.mods.join("widgets.mod"))
            .unwrap()
            .contains("Hand made")
    );

    // A lone hand-written descriptor is not ours either.
    fs::remove_dir_all(s.mods.join("widgets")).unwrap();
    assert!(build_and_install(&s, &FakePack::default()).is_err());
    assert!(
        fs::read_to_string(s.mods.join("widgets.mod"))
            .unwrap()
            .contains("Hand made")
    );
}

#[test]
fn force_replaces_and_keeps_the_workshop_id() {
    let s = setup();
    project(&s.root, &[("src/main.march", "x")]);
    foreign_mod(&s);
    let pack = FakePack {
        preserved_keys: vec!["remote_file_id"],
        ..FakePack::default()
    };
    build_and_install_with(&s, &pack, &InstallOptions { force: true }).unwrap();
    assert!(!s.mods.join("widgets/events/precious.txt").exists());
    assert!(s.mods.join("widgets").join(MARKER).is_file());
    let outer = fs::read_to_string(s.mods.join("widgets.mod")).unwrap();
    assert!(outer.contains("Widget Mod"), "{outer}");
    assert_eq!(
        outer.matches("remote_file_id=\"123456\"").count(),
        1,
        "{outer}"
    );
    // From now on the folder is ours: no --force needed.
    build_and_install(&s, &pack).unwrap();
    let outer = fs::read_to_string(s.mods.join("widgets.mod")).unwrap();
    assert_eq!(outer.matches("remote_file_id").count(), 1, "{outer}");
}

#[test]
fn reinstall_keeps_the_id_the_launcher_added_after_upload() {
    let s = setup();
    project(&s.root, &[("src/main.march", "x")]);
    let pack = FakePack {
        preserved_keys: vec!["remote_file_id"],
        ..FakePack::default()
    };
    build_and_install(&s, &pack).unwrap();
    for rel in ["widgets.mod", "widgets/descriptor.mod"] {
        let path = s.mods.join(rel);
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("{text}remote_file_id=\"42\"\n")).unwrap();
    }
    build_and_install(&s, &pack).unwrap();
    for rel in ["widgets.mod", "widgets/descriptor.mod"] {
        let text = fs::read_to_string(s.mods.join(rel)).unwrap();
        assert!(text.contains("remote_file_id=\"42\""), "{rel}: {text}");
    }
}

#[test]
fn foreign_paths_lists_what_only_force_replaces() {
    let s = setup();
    assert!(
        foreign_paths(&s.mods, "widgets").is_empty(),
        "nothing there"
    );
    foreign_mod(&s);
    assert_eq!(
        foreign_paths(&s.mods, "widgets"),
        [s.mods.join("widgets"), s.mods.join("widgets.mod")]
    );
    write(&s.mods, &format!("widgets/{MARKER}"), "");
    assert!(foreign_paths(&s.mods, "widgets").is_empty(), "ours");
}
