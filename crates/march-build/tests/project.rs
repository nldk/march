use march_build::BuildError;
use march_build::project::{LoadOptions, Project, find_root};
use march_build::source::Origin;
use std::fs;
use std::path::Path;

const MOD_TOML: &str = "[mod]\nname = \"M\"\nid = \"m\"\nversion = \"1.0.0\"\ngame = \"game\"\ngame_version = \"1.*\"\n";

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

#[test]
fn loads_sources_sorted_with_manifest_as_file_zero() {
    let tmp = tempfile::tempdir().unwrap();
    write(tmp.path(), "mod.toml", MOD_TOML);
    write(tmp.path(), "src/main.march", "a");
    write(tmp.path(), "src/events/belgium.march", "b");
    write(tmp.path(), "src/notes.txt", "ignored");
    let (p, diags) = Project::load(tmp.path(), &LoadOptions::default()).unwrap();
    assert!(diags.is_empty());
    let files = p.sources.files();
    assert_eq!(files[0].display, "mod.toml");
    assert_eq!(files[0].origin, Origin::Manifest);
    let march: Vec<_> = p
        .sources
        .march_files()
        .map(|f| f.display.as_str())
        .collect();
    assert_eq!(march, ["src/events/belgium.march", "src/main.march"]);
    assert_eq!(p.manifest.r#mod.id, "m");
}

#[test]
fn invalid_manifest_is_e0901_with_a_span() {
    let tmp = tempfile::tempdir().unwrap();
    write(tmp.path(), "mod.toml", "[mod]\nname = 3\n");
    let Err(BuildError::Diagnostics {
        diagnostics,
        sources,
    }) = Project::load(tmp.path(), &LoadOptions::default())
    else {
        panic!("expected diagnostics");
    };
    assert_eq!(diagnostics[0].code, "E0901");
    assert_eq!(sources.files()[0].display, "mod.toml");
    assert!(diagnostics[0].primary.span.end > 0);
}

#[test]
fn invalid_mod_id_is_e0901() {
    let tmp = tempfile::tempdir().unwrap();
    write(
        tmp.path(),
        "mod.toml",
        &MOD_TOML.replace("\"m\"", "\"Bad\""),
    );
    let Err(BuildError::Diagnostics { diagnostics, .. }) =
        Project::load(tmp.path(), &LoadOptions::default())
    else {
        panic!("expected diagnostics");
    };
    assert_eq!(diagnostics[0].code, "E0901");
    assert!(diagnostics[0].message.contains("Bad"));
}

#[test]
fn reads_the_id_registry() {
    let tmp = tempfile::tempdir().unwrap();
    write(tmp.path(), "mod.toml", MOD_TOML);
    write(
        tmp.path(),
        "march.ids.toml",
        "next = 5\n[ids]\n\"a::B\" = 4\n",
    );
    let (p, _) = Project::load(tmp.path(), &LoadOptions::default()).unwrap();
    assert_eq!(p.ids.get("a::B"), Some(4));
}

#[test]
fn missing_manifest_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(matches!(
        Project::load(tmp.path(), &LoadOptions::default()),
        Err(BuildError::NoManifest(_))
    ));
}

#[test]
fn finds_the_root_from_a_subfolder() {
    let tmp = tempfile::tempdir().unwrap();
    write(tmp.path(), "mod.toml", MOD_TOML);
    write(tmp.path(), "src/deep/x.march", "");
    assert_eq!(find_root(&tmp.path().join("src/deep")).unwrap(), tmp.path());
}
