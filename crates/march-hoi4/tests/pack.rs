use march_gamepack::{GamePack, Os, OutputKind};
use march_hoi4::{Hoi4Pack, library_paths};
use march_pdx::PdxOp;
use std::path::PathBuf;

mod common;

#[test]
fn hoi4_pack_basics() {
    let pack = Hoi4Pack::bundled().unwrap();
    assert_eq!(pack.id(), "hoi4");
    assert!(pack.data().effect("add_political_power").is_some());
    assert!(pack.hook("nope").is_none());
    assert!(pack.lib_dir().ends_with("lib"));
}

#[test]
fn manifest_drives_mod_dir() {
    let pack = Hoi4Pack::bundled().unwrap();
    let m = pack.manifest();
    assert_eq!(m.id, "hoi4");
    assert_eq!(m.steam_folder, "Hearts of Iron IV");
    assert_eq!(m.steam_app_id, Some(394360));
    assert_eq!(m.effects_doc, "documentation/effects_documentation.md");
    for os in [Os::Linux, Os::Windows, Os::MacOs] {
        let dir = pack.default_mod_dir(os).unwrap();
        let rel = match os {
            Os::Linux => &m.mod_dir.linux,
            Os::Windows => &m.mod_dir.windows,
            Os::MacOs => &m.mod_dir.macos,
        };
        assert!(dir.ends_with(rel), "{dir:?}");
    }
    assert!(
        pack.default_mod_dir(Os::Linux)
            .unwrap()
            .ends_with("Paradox Interactive/Hearts of Iron IV/mod")
    );
    assert_eq!(
        pack.comptime_lists(),
        vec![
            ("countries".to_string(), "Country".to_string()),
            ("states".to_string(), "State".to_string())
        ]
    );
}

#[test]
fn manifest_unknown_keys_rejected() {
    let dir = common::temp_dir("manifest-bad");
    std::fs::create_dir_all(dir.join("data/overlay")).unwrap();
    std::fs::write(dir.join("pack.toml"), "id = \"hoi4\"\ntypo = 1\n").unwrap();
    assert!(Hoi4Pack::from_dir(&dir).is_err());
}

#[test]
fn library_folders_parsed() {
    let vdf = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"/home/u/.local/share/Steam"
		"label"		""
		"apps"
		{
			"394360"		"123"
		}
	}
	"1"
	{
		"path"		"D:\\Games\\Steam Library"
	}
}
"#;
    assert_eq!(
        library_paths(vdf),
        vec![
            PathBuf::from("/home/u/.local/share/Steam"),
            PathBuf::from(r"D:\Games\Steam Library"),
        ]
    );
    assert!(library_paths("garbage {").is_empty());
}

#[test]
fn hoi4_surfaces() {
    let pack = Hoi4Pack::bundled().unwrap();
    assert_eq!(pack.compare_ops(), &[PdxOp::Lt, PdxOp::Gt, PdxOp::Eq]);
    assert_eq!(pack.variables().set, "set_variable");
    assert_eq!(pack.variables().check, "check_variable");
    assert_eq!(
        pack.output_path(
            &OutputKind::Localisation {
                language: "english".into()
            },
            "m"
        ),
        "localisation/english/m_l_english.yml"
    );
    assert_eq!(
        pack.output_path(&OutputKind::ScriptedEffects, "m"),
        "common/scripted_effects/m_effects.txt"
    );
    let degraded = pack.load_game(None).unwrap();
    assert_eq!(degraded.version, None);
    assert!(degraded.objects.is_empty());
}
