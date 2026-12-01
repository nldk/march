use march_build::new::{NewOptions, derive_mod_id, new_project};
use march_build::project::{LoadOptions, Project};
use march_project::Manifest;
use std::fs;

fn opts(path: std::path::PathBuf) -> NewOptions {
    NewOptions {
        path,
        id: None,
        game: "game".into(),
        game_version: "1.2.*".into(),
        main_template: "// hello\n".into(),
    }
}

#[test]
fn derives_ids_from_folder_names() {
    assert_eq!(derive_mod_id("My Mod-2"), "my_mod_2");
    assert_eq!(derive_mod_id("Liège__Rework_"), "liege_rework");
    assert_eq!(derive_mod_id("2cool"), "mod_2cool");
    assert_eq!(derive_mod_id("日本"), "my_mod");
}

#[test]
fn new_creates_a_valid_project() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Belgium Rework");
    new_project(&opts(dir.clone())).unwrap();

    let manifest = Manifest::parse(&fs::read_to_string(dir.join("mod.toml")).unwrap()).unwrap();
    assert_eq!(manifest.r#mod.id, "belgium_rework");
    assert_eq!(manifest.r#mod.name, "Belgium Rework");
    assert_eq!(manifest.r#mod.game, "game");
    assert_eq!(manifest.r#mod.game_version, "1.2.*");
    assert_eq!(manifest.r#mod.version.to_string(), "0.1.0");
    assert_eq!(
        fs::read_to_string(dir.join("src/main.march")).unwrap(),
        "// hello\n"
    );
    assert!(dir.join("icons").is_dir());
    let ignored = fs::read_to_string(dir.join(".gitignore")).unwrap();
    assert!(ignored.lines().any(|l| l == "target/"), "{ignored}");
    assert!(
        ignored.lines().any(|l| l == ".march-studio/"),
        "Studio UI state is not committed: {ignored}"
    );

    let (project, diags) = Project::load(&dir, &LoadOptions::default()).unwrap();
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(project.sources.march_files().count(), 1);
}

#[test]
fn new_accepts_an_existing_empty_folder() {
    let tmp = tempfile::tempdir().unwrap();
    new_project(&opts(tmp.path().to_owned())).unwrap();
    assert!(tmp.path().join("mod.toml").is_file());
}

#[test]
fn new_refuses_a_non_empty_folder() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("keep.txt"), "mine").unwrap();
    let err = new_project(&opts(tmp.path().to_owned())).unwrap_err();
    assert!(err.to_string().contains("not empty"), "{err}");
    assert!(!tmp.path().join("mod.toml").exists());
    assert_eq!(
        fs::read_to_string(tmp.path().join("keep.txt")).unwrap(),
        "mine"
    );
}

#[test]
fn new_rejects_an_invalid_explicit_id() {
    let tmp = tempfile::tempdir().unwrap();
    let mut o = opts(tmp.path().join("x"));
    o.id = Some("Bad__Id".into());
    assert!(new_project(&o).is_err());
    assert!(!tmp.path().join("x").exists());
}

// `"` cannot appear in a Windows file name.
#[cfg(not(windows))]
#[test]
fn display_name_with_quotes_is_escaped() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("The \"Best\" Mod");
    new_project(&opts(dir.clone())).unwrap();
    let manifest = Manifest::parse(&fs::read_to_string(dir.join("mod.toml")).unwrap()).unwrap();
    assert_eq!(manifest.r#mod.name, "The \"Best\" Mod");
    assert_eq!(manifest.r#mod.id, "the_best_mod");
}
