mod common;

use common::*;
use march_build::build::{BuildMode, build};
use march_build::install::install;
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
    let p = load(&s.root);
    let v = resolve_variant(&p.manifest, &VariantSpec::Default, false).unwrap();
    let report = build(&p, &v, pack, &FakeCompiler::default(), BuildMode::Write).unwrap();
    assert!(report.written);
    install(
        &report.mod_dir,
        &descriptor_manifest(&p.manifest, &v),
        pack,
        &s.mods,
    )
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
        ["descriptor.mod", "out/main.txt", "out/old.txt"]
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
        ["descriptor.mod", "out/main.txt"]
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
