use march_project::manifest::*;

const FULL: &str = r#"
[mod]
name    = "Belgium Rework"
id      = "belgium_rework"
version = "0.3.0"
game    = "hoi4"
game_version = "1.20.*"

[mods]
some-mod = { workshop = 1234567890, name = "Some Mod" }
local-mod = { path = "../other" }

[libraries]
focus-utils = { git = "https://github.com/someone/focus-utils", version = "1.2" }
my-helpers  = { path = "../my-helpers" }

[variants]
kaiserreich = { with = ["some-mod"] }
"#;

#[test]
fn manifest_full() {
    let m = Manifest::parse(FULL).unwrap();
    assert_eq!(m.r#mod.name, "Belgium Rework");
    assert_eq!(m.r#mod.id, "belgium_rework");
    assert_eq!(m.r#mod.version, semver::Version::new(0, 3, 0));
    assert_eq!(m.r#mod.game, "hoi4");
    assert_eq!(m.r#mod.game_version, "1.20.*");
    assert_eq!(m.mods["some-mod"].workshop, Some(1234567890));
    assert_eq!(m.mods["some-mod"].name.as_deref(), Some("Some Mod"));
    assert_eq!(m.mods["local-mod"].name, None);
    let fu = &m.libraries["focus-utils"];
    assert_eq!(
        fu.git.as_deref(),
        Some("https://github.com/someone/focus-utils")
    );
    assert_eq!(fu.version, Some(semver::VersionReq::parse("1.2").unwrap()));
    assert_eq!(m.variants["kaiserreich"].with, vec!["some-mod".to_string()]);
}

#[test]
fn manifest_defaults() {
    let m = Manifest::parse(
        "[mod]\nname = \"X\"\nid = \"x\"\nversion = \"1.0.0\"\ngame = \"g\"\ngame_version = \"1.*\"\n[mods]\na = { workshop = 1 }\n",
    )
    .unwrap();
    assert_eq!(m.mods["a"].name, None);
    assert!(m.libraries.is_empty());
    assert!(m.variants.is_empty());
    assert!(m.localisation.languages.is_empty());
    assert!(m.r#mod.requires_dlc.is_empty());
}

#[test]
fn manifest_localisation_languages() {
    let m = Manifest::parse(
        "[mod]\nname = \"X\"\nid = \"x\"\nversion = \"1.0.0\"\ngame = \"g\"\ngame_version = \"1.*\"\n\n[localisation]\nlanguages = [\"french\", \"german\"]\n",
    )
    .unwrap();
    assert_eq!(m.localisation.languages, ["french", "german"]);
    assert!(
        Manifest::parse(
            "[mod]\nname = \"X\"\nid = \"x\"\nversion = \"1.0.0\"\ngame = \"g\"\ngame_version = \"1.*\"\n\n[localisation]\nlanguage = \"french\"\n",
        )
        .is_err(),
        "unknown keys are errors"
    );
}

#[test]
fn manifest_bad_id() {
    let text = FULL.replace("id      = \"belgium_rework\"", "id = \"Belgium Rework\"");
    assert!(matches!(
        Manifest::parse(&text),
        Err(ManifestError::InvalidId(_))
    ));
}

#[test]
fn manifest_lib_missing_source() {
    let text = FULL.replace(
        "my-helpers  = { path = \"../my-helpers\" }",
        "my-helpers = { version = \"1\" }",
    );
    assert!(
        matches!(Manifest::parse(&text), Err(ManifestError::LibraryWithoutSource(n)) if n == "my-helpers")
    );
}

#[test]
fn manifest_git_lib_needs_version_or_rev() {
    let text = FULL.replace(", version = \"1.2\" }", " }");
    assert!(
        matches!(Manifest::parse(&text), Err(ManifestError::GitWithoutVersion(n)) if n == "focus-utils")
    );
}

#[test]
fn manifest_variant_unknown_mod() {
    let text = FULL.replace("with = [\"some-mod\"]", "with = [\"nope\"]");
    assert!(matches!(
        Manifest::parse(&text),
        Err(ManifestError::UnknownVariantMod { .. })
    ));
}

#[test]
fn manifest_id_cannot_contain_separator() {
    for bad in ["belgium_", "bel__gium"] {
        let text = FULL.replace("\"belgium_rework\"", &format!("\"{bad}\""));
        assert!(
            matches!(Manifest::parse(&text), Err(ManifestError::InvalidId(_))),
            "{bad}"
        );
    }
}

#[test]
fn mods_load_order_is_not_a_key() {
    // Dependencies always load first; there is no way to load before one.
    let e = Manifest::parse(
        "[mod]\nname = \"X\"\nid = \"x\"\nversion = \"1.0.0\"\ngame = \"g\"\ngame_version = \"1.*\"\n[mods]\na = { workshop = 1, load = \"before\" }\n",
    )
    .unwrap_err();
    assert!(e.to_string().contains("load"), "{e}");
}

#[test]
fn requires_dlc_reads() {
    let base = "[mod]\nname = \"X\"\nid = \"x\"\nversion = \"1.0.0\"\ngame = \"g\"\ngame_version = \"1.*\"\n";
    let m = Manifest::parse(base).unwrap();
    assert!(m.r#mod.requires_dlc.is_empty());
    assert!(
        !toml::to_string(&m).unwrap().contains("requires_dlc"),
        "an empty list is not written"
    );
    let m = Manifest::parse(&format!("{base}requires_dlc = [\"Expansion A\"]\n")).unwrap();
    assert_eq!(m.r#mod.requires_dlc, ["Expansion A"]);
}

const SMALL: &str = "# my mod\n[mod]\nname = \"B\"\nid = \"b\"\nversion = \"0.1.0\"\ngame = \"g\"\ngame_version = \"1.20.*\"\n\n[variants]\n";

#[test]
fn required_dlc_line_is_added_to_mod() {
    let out = with_required_dlc(SMALL, &["Expansion, A".into(), "Expansion B".into()]).unwrap();
    assert_eq!(
        out,
        "# my mod\n[mod]\nname = \"B\"\nid = \"b\"\nversion = \"0.1.0\"\ngame = \"g\"\ngame_version = \"1.20.*\"\n\
         requires_dlc = [\"Expansion, A\", \"Expansion B\"]\n\n[variants]\n"
    );
    // At the end of the file, without a final newline.
    let bare =
        "[mod]\nname = \"B\"\nid = \"b\"\nversion = \"0.1.0\"\ngame = \"g\"\ngame_version = \"1\"";
    let out = with_required_dlc(bare, &["X".into()]).unwrap();
    assert!(
        out.ends_with("game_version = \"1\"\nrequires_dlc = [\"X\"]\n"),
        "{out}"
    );
}

#[test]
fn required_dlc_items_are_appended() {
    let text = SMALL.replace(
        "game_version = \"1.20.*\"\n",
        "game_version = \"1.20.*\"\nrequires_dlc = [\"Expansion A\"] # why\n",
    );
    let out = with_required_dlc(&text, &["Expansion A".into(), "Expansion B".into()]).unwrap();
    assert!(
        out.contains("requires_dlc = [\"Expansion A\", \"Expansion B\"] # why\n"),
        "{out}"
    );
    let multi = SMALL.replace(
        "game_version = \"1.20.*\"\n",
        "game_version = \"1.20.*\"\nrequires_dlc = [\n    \"A\",\n]\n",
    );
    let out = with_required_dlc(&multi, &["B".into()]).unwrap();
    assert!(
        out.contains("requires_dlc = [\n    \"A\", \"B\"\n]\n"),
        "{out}"
    );
    let empty = SMALL.replace(
        "game_version = \"1.20.*\"\n",
        "game_version = \"1.20.*\"\nrequires_dlc = []\n",
    );
    let out = with_required_dlc(&empty, &["B".into()]).unwrap();
    assert!(out.contains("requires_dlc = [\"B\"]\n"), "{out}");
    // Nothing new: unchanged.
    assert_eq!(with_required_dlc(&out, &["B".into()]).unwrap(), out);
}
