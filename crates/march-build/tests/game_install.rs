//! The installed game: the pack's generated data layer (`march pack sync`),
//! the game version check (W0902) and `march new`'s default version.

mod common;

use common::*;
use march_build::BuildError;
use march_build::session::{Options, PackRegistration, Session};
use march_build::variant::VariantSpec;
use march_gamepack::data::{CallDef, PackData, PackError};
use march_gamepack::{
    GameData, GamePack, GeneratedLayer, LoweringHook, Os, OutputKind, VariableSyntax,
};
use march_pdx::PdxOp;
use march_project::Manifest;
use std::fs;
use std::path::{Path, PathBuf};

/// A pack with a generated layer: the "game" at an install folder has its
/// version in `version.txt`; the generated file holds one effect name.
#[derive(Default)]
struct LayerPack {
    data: PackData,
}

const VARS: VariableSyntax = VariableSyntax {
    set: "set",
    add: "add",
    sub: "sub",
    mul: "mul",
    div: "div",
    check: "check",
    reference_prefix: "var:",
    temp_set: "set_temp",
    temp_add: "add_temp",
    temp_sub: "sub_temp",
    temp_mul: "mul_temp",
    temp_div: "div_temp",
};

impl GamePack for LayerPack {
    fn id(&self) -> &str {
        "game"
    }
    fn data(&self) -> &PackData {
        &self.data
    }
    fn lib_dir(&self) -> &Path {
        Path::new("")
    }
    fn hook(&self, _: &str) -> Option<&dyn LoweringHook> {
        None
    }
    fn descriptor(&self, _: &Manifest, _: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        Vec::new()
    }
    fn default_mod_dir(&self, _: Os) -> Option<PathBuf> {
        None
    }
    fn detect_install(&self) -> Option<PathBuf> {
        None
    }
    fn load_game(&self, _: Option<&Path>) -> Result<GameData, PackError> {
        Ok(GameData::default())
    }
    fn output_path(&self, _: &OutputKind, mod_id: &str) -> String {
        format!("common/{mod_id}.txt")
    }
    fn variables(&self) -> &VariableSyntax {
        &VARS
    }
    fn compare_ops(&self) -> &[PdxOp] {
        &[]
    }
    fn generated_layer(&self) -> Option<&dyn GeneratedLayer> {
        Some(self)
    }
    fn installed_version(&self, install: &Path) -> Option<String> {
        fs::read_to_string(install.join("version.txt"))
            .ok()
            .map(|v| v.trim().to_owned())
    }
    fn new_game_version(&self, installed: Option<&str>) -> Option<String> {
        Some(format!("{}-new", installed.unwrap_or("default")))
    }
}

impl GeneratedLayer for LayerPack {
    fn cached_path(&self, install: &Path, cache: &Path) -> Result<PathBuf, PackError> {
        let version = self.installed_version(install).unwrap_or_default();
        Ok(cache.join(version).join("generated.txt"))
    }
    fn sync(&self, install: &Path, cache: &Path) -> Result<PathBuf, PackError> {
        let path = self.cached_path(install, cache)?;
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "generated_effect").unwrap();
        Ok(path)
    }
    fn load_with(&self, generated: &Path) -> Result<Box<dyn GamePack>, PackError> {
        let mut data = PackData::default();
        data.effects.push(CallDef {
            game_name: fs::read_to_string(generated).unwrap(),
            march_name: String::new(),
            scopes: Vec::new(),
            params: Vec::new(),
            description: String::new(),
            label: None,
            group: None,
        });
        Ok(Box::new(LayerPack { data }))
    }
}

fn layer_pack() -> Result<Box<dyn GamePack>, String> {
    Ok(Box::new(LayerPack::default()))
}

fn no_hint(_: &[String]) -> Vec<String> {
    Vec::new()
}

const PACKS: &[PackRegistration] = &[PackRegistration {
    id: "game",
    load: layer_pack,
    game_version: "fallback",
    main_template: "",
    reload_hint: no_hint,
}];

fn plain() -> Result<Box<dyn GamePack>, String> {
    Ok(Box::new(FakePack::default()))
}

const PLAIN: &[PackRegistration] = &[PackRegistration {
    id: "game",
    load: plain,
    game_version: "fallback",
    main_template: "",
    reload_hint: no_hint,
}];

struct Setup {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    install: PathBuf,
    cache: PathBuf,
}

/// A project (`game_version = "1.*"`) and an install of game version
/// `version`.
fn setup(version: &str) -> Setup {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("p");
    let install = tmp.path().join("game");
    let cache = tmp.path().join("cache");
    project(&root, &[("src/main.march", "x")]);
    write(&install, "version.txt", version);
    Setup {
        root,
        install,
        cache,
        _tmp: tmp,
    }
}

fn opts(s: &Setup) -> Options {
    Options {
        project_dir: s.root.clone(),
        variant: VariantSpec::Default,
        debug: false,
        cache_dir: Some(s.cache.clone()),
        game_dir: Some(s.install.clone()),
    }
}

fn has_generated_effect(session: &Session) -> bool {
    session
        .pack
        .data()
        .effects
        .iter()
        .any(|e| e.game_name == "generated_effect")
}

#[test]
fn without_a_synced_layer_the_pack_is_overlay_only_with_a_note() {
    let s = setup("1.5");
    let session = Session::open(&opts(&s), PACKS).unwrap();
    assert!(!has_generated_effect(&session));
    assert_eq!(session.notes.len(), 1, "{:?}", session.notes);
    assert!(session.notes[0].contains("march pack sync"));
    assert!(session.notes[0].contains("1.5"));
}

#[test]
fn sync_writes_into_the_pack_cache_and_sessions_use_it() {
    let s = setup("1.5");
    let report = march_build::pack::sync(&PACKS[0], Some(&s.install), Some(&s.cache)).unwrap();
    assert_eq!(report.path, s.cache.join("packs/game/1.5/generated.txt"));
    assert_eq!(report.version.as_deref(), Some("1.5"));
    assert_eq!(report.install, s.install);
    assert!(report.path.is_file());

    let session = Session::open(&opts(&s), PACKS).unwrap();
    assert!(has_generated_effect(&session));
    assert!(session.notes.is_empty(), "{:?}", session.notes);
}

#[test]
fn no_install_means_no_note_and_no_layer() {
    let s = setup("1.5");
    let mut o = opts(&s);
    o.game_dir = None;
    let session = Session::open(&o, PACKS).unwrap();
    assert!(session.game_install.is_none());
    assert!(!has_generated_effect(&session));
    assert!(session.notes.is_empty());
}

#[test]
fn packs_without_a_layer_get_no_note_and_cannot_sync() {
    let s = setup("1.5");
    let session = Session::open(&opts(&s), PLAIN).unwrap();
    assert!(session.notes.is_empty());
    let err = march_build::pack::sync(&PLAIN[0], Some(&s.install), Some(&s.cache)).unwrap_err();
    assert!(err.to_string().contains("no generated data"), "{err}");
}

#[test]
fn sync_without_an_install_names_game_dir() {
    let s = setup("1.5");
    let err = march_build::pack::sync(&PACKS[0], None, Some(&s.cache)).unwrap_err();
    assert!(matches!(err, BuildError::Invalid(_)));
    assert!(err.to_string().contains("--game-dir"), "{err}");
}

#[test]
fn installed_version_outside_game_version_is_w0902() {
    let s = setup("2.0.1");
    let session = Session::open(&opts(&s), PACKS).unwrap();
    let w: Vec<_> = session
        .warnings
        .iter()
        .filter(|d| d.code == "W0902")
        .collect();
    assert_eq!(w.len(), 1);
    assert!(w[0].message.contains("2.0.1") && w[0].message.contains("1.*"));
    let text = &session.project.sources.files()[0].text;
    let span = w[0].primary.span;
    assert_eq!(
        &text[span.start as usize..span.end as usize],
        "game_version"
    );
    let report = session
        .build(
            &FakeCompiler::default(),
            march_build::build::BuildMode::Check,
        )
        .unwrap();
    assert!(report.diagnostics.iter().any(|d| d.code == "W0902"));
}

#[test]
fn matching_installed_version_has_no_warning() {
    let s = setup("1.20.0.0");
    let session = Session::open(&opts(&s), PACKS).unwrap();
    assert!(session.warnings.iter().all(|d| d.code != "W0902"));
}

#[test]
fn version_patterns() {
    use march_build::version::matches;
    for (pattern, installed, ok) in [
        ("1.20.*", "1.20.0.0", true),
        ("1.20.*", "v1.20.4", true),
        ("1.*", "1.16.4", true),
        ("*", "3.0", true),
        ("1.16.*", "1.20.0.0", false),
        ("1.2.*", "1.20.0", false),
        ("1.20", "1.20.0.0", true),
        ("1.20.0.0", "1.20.0.0", true),
        ("1.20.0.1", "1.20.0.0", false),
        ("1.20.0.0.1", "1.20.0.0", false),
        (" 1.20.* ", "1.20.1", true),
    ] {
        assert_eq!(matches(pattern, installed), ok, "{pattern} vs {installed}");
    }
}

#[test]
fn new_game_version_prefers_the_installed_game() {
    use march_build::new::default_game_version;
    let s = setup("1.5");
    assert_eq!(default_game_version(&PACKS[0], Some(&s.install)), "1.5-new");
    assert_eq!(
        default_game_version(&PACKS[0], Some(&s.root)),
        "default-new",
        "a folder without a readable version"
    );
    assert_eq!(
        default_game_version(&PLAIN[0], Some(&s.install)),
        "fallback"
    );
}
