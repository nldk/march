mod common;

use common::*;
use march_build::BuildError;
use march_build::deps::checksum;
use march_build::project::{LoadOptions, Project};
use march_build::source::Origin;
use std::fs;
use std::path::Path;

fn opts(cache: &Path) -> LoadOptions {
    LoadOptions {
        cache_dir: Some(cache.to_owned()),
        offline: false,
    }
}

fn lib(root: &Path, version: &str, deps: &str) {
    write(
        root,
        "march-lib.toml",
        &format!("[library]\nversion = \"{version}\"\n{deps}"),
    );
    write(root, "src/helpers.march", "effect help() {}\n");
}

fn project_with_libs(root: &Path, libs: &str) {
    write(
        root,
        "mod.toml",
        &format!("{MOD_TOML}\n[libraries]\n{libs}"),
    );
    write(root, "src/main.march", "");
}

#[test]
fn path_library_is_resolved_and_locked() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("my mod");
    lib(&tmp.path().join("helpers"), "0.3.2", "");
    project_with_libs(&root, "my-helpers = { path = \"../helpers\" }\n");

    let (p, diags) = Project::load(&root, &opts(&tmp.path().join("cache"))).unwrap();
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(p.libraries.len(), 1);
    let l = &p.libraries[0];
    assert_eq!(l.name, "my-helpers");
    assert_eq!(l.version.to_string(), "0.3.2");
    assert_eq!(l.source, "path+../helpers");
    assert_eq!(p.lock.libraries.len(), 1);
    assert_eq!(p.lock.libraries[0].checksum, l.checksum);
    assert!(p.lock_changed);

    let lib_files: Vec<_> = p
        .sources
        .march_files()
        .filter(|f| matches!(f.origin, Origin::Library { .. }))
        .collect();
    assert_eq!(lib_files.len(), 1);
    assert_eq!(lib_files[0].display, "../helpers/src/helpers.march");
    assert_eq!(
        lib_files[0].origin,
        Origin::Library {
            name: "my-helpers".into(),
            version: "0.3.2".parse().unwrap()
        }
    );
}

#[test]
fn transitive_path_dependencies_are_followed() {
    let tmp = tempfile::tempdir().unwrap();
    lib(&tmp.path().join("b"), "2.0.0", "");
    lib(
        &tmp.path().join("a"),
        "1.0.0",
        "[libraries]\nb = { path = \"../b\" }\n",
    );
    let root = tmp.path().join("m");
    project_with_libs(&root, "a = { path = \"../a\" }\n");
    let (p, _) = Project::load(&root, &opts(&tmp.path().join("cache"))).unwrap();
    let names: Vec<_> = p.libraries.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["a", "b"]);
    assert_eq!(p.libraries[1].source, "path+../b");
}

#[test]
fn checksum_is_stable_and_tracks_source_changes() {
    let tmp = tempfile::tempdir().unwrap();
    lib(tmp.path(), "1.0.0", "");
    let a = checksum(tmp.path()).unwrap();
    assert_eq!(a, checksum(tmp.path()).unwrap());
    assert_eq!(a.len(), 64);
    write(tmp.path(), "src/helpers.march", "effect help() { x }\n");
    assert_ne!(a, checksum(tmp.path()).unwrap());
}

#[test]
fn lock_written_by_build_and_unchanged_on_reload() {
    let tmp = tempfile::tempdir().unwrap();
    lib(&tmp.path().join("helpers"), "1.0.0", "");
    let root = tmp.path().join("m");
    project_with_libs(&root, "h = { path = \"../helpers\" }\n");
    let (p, _) = Project::load(&root, &opts(&tmp.path().join("cache"))).unwrap();
    let v = march_build::variant::resolve_variant(
        &p.manifest,
        &march_build::variant::VariantSpec::Default,
        false,
    )
    .unwrap();
    march_build::build::build(
        &p,
        &v,
        &FakePack::default(),
        &FakeCompiler::default(),
        march_build::build::BuildMode::Write,
    )
    .unwrap();
    let text = fs::read_to_string(root.join("march.lock")).unwrap();
    assert!(text.contains("source = \"path+../helpers\""), "{text}");
    let (p, _) = Project::load(&root, &opts(&tmp.path().join("cache"))).unwrap();
    assert!(!p.lock_changed);
}

#[test]
fn missing_path_library_is_e0904_at_its_key() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("m");
    project_with_libs(&root, "gone = { path = \"../gone\" }\n");
    let Err(BuildError::Diagnostics {
        diagnostics,
        sources,
    }) = Project::load(&root, &opts(&tmp.path().join("cache")))
    else {
        panic!("expected diagnostics")
    };
    assert_eq!(diagnostics[0].code, "E0904");
    let span = diagnostics[0].primary.span;
    let text = &sources.files()[0].text;
    assert_eq!(&text[span.start as usize..span.end as usize], "gone");
}

#[test]
fn path_library_version_requirement_is_checked() {
    let tmp = tempfile::tempdir().unwrap();
    lib(&tmp.path().join("helpers"), "1.0.0", "");
    let root = tmp.path().join("m");
    project_with_libs(&root, "h = { path = \"../helpers\", version = \"2\" }\n");
    let Err(BuildError::Diagnostics { diagnostics, .. }) =
        Project::load(&root, &opts(&tmp.path().join("cache")))
    else {
        panic!("expected diagnostics")
    };
    assert_eq!(diagnostics[0].code, "E0904");
}

#[test]
fn invalid_lockfile_is_e0901() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("m");
    project_with_libs(&root, "");
    write(&root, "march.lock", "[[library]]\nname = 3\n");
    let Err(BuildError::Diagnostics { diagnostics, .. }) =
        Project::load(&root, &opts(&tmp.path().join("cache")))
    else {
        panic!("expected diagnostics")
    };
    assert_eq!(diagnostics[0].code, "E0901");
}
