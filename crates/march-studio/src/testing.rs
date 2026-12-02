//! Test helpers shared by unit and integration tests: a neutral game pack,
//! a fake compiler, temp projects and a launcher that records calls.
#![doc(hidden)]

use crate::jobs::{Launcher, Toolchain};
use march_build::compiler::{CompileResult, Compiler, GeneratedFile};
use march_build::project::Project;
use march_build::session::{PackRegistration, Session};
use march_build::variant::Variant;
use march_diagnostics::{Diagnostic, FileId, Span};
use march_gamepack::data::{PackData, PackError};
use march_gamepack::{GameData, GamePack, LoweringHook, Os, OutputKind, VariableSyntax};
use march_pdx::PdxOp;
use march_project::Manifest;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const GAME: &str = "game";
pub const APP_ID: u64 = 4242;

pub const MOD_TOML: &str = "[mod]\nname = \"Widget Mod\"\nid = \"widgets\"\nversion = \"1.0.0\"\ngame = \"game\"\ngame_version = \"1.*\"\n\n[mods]\n\n[variants.extra]\nwith = []\n";

/// A game pack with no game install and no known mod folder; with
/// `map`, it reads a small map ([`map_input`]) for the Map tab.
#[derive(Default)]
pub struct FakePack {
    data: PackData,
    map: Option<FakeMap>,
}

/// The map source of [`FakePack`]: [`map_input`] whatever the install.
pub struct FakeMap;

impl march_map::MapSource for FakeMap {
    fn version(&self, _install: &Path) -> Option<String> {
        Some("1.0".into())
    }
    fn inputs(&self, _install: &Path) -> Vec<PathBuf> {
        Vec::new()
    }
    fn read(&self, _install: &Path) -> Result<march_map::MapInput, march_map::MapError> {
        Ok(map_input())
    }
}

fn color(c: char) -> [u8; 3] {
    let n = c as u8;
    [n, n.wrapping_mul(3), 255 - n]
}

/// A 12×6 map: each letter a province.
///
/// ```text
/// A=1 B=2 (state 10 "Flanders", BEL)  D=3 (state 11 "Wallonia", BEL)
/// C=4 (state 12 "Holland", HOL)  S=5 sea
/// ```
pub const MAP_ROWS: &[&str] = &[
    "SSSSSSSSSSSS",
    "SAABBSSCCSSS",
    "SAABBSSCCSSS",
    "SDDBBSSCCSSS",
    "SSSSSSSSSSSS",
    "SSSSSSSSSSSS",
];

/// Map pixels per letter of [`MAP_ROWS`].
pub const MAP_SCALE: u32 = 40;

pub fn map_input() -> march_map::MapInput {
    use march_map::{Country, MapInput, ProvinceDef, ProvinceKind, RgbImage, State};
    let def = |c: char, id: u32, kind: ProvinceKind| ProvinceDef {
        id,
        color: color(c),
        kind,
        coastal: None,
        terrain: if kind == ProvinceKind::Land {
            "plains"
        } else {
            "ocean"
        }
        .into(),
        continent: 1,
    };
    let state = |id: u32, name: &str, provinces: &[u32], owner: &str| State {
        id,
        key: format!("STATE_{id}"),
        name: name.into(),
        provinces: provinces.to_vec(),
        owner: Some(owner.into()),
        cores: vec![owner.into()],
        manpower: 100_000,
        category: Some("city".into()),
        ..State::default()
    };
    MapInput {
        image: RgbImage {
            width: MAP_ROWS[0].len() as u32 * MAP_SCALE,
            height: MAP_ROWS.len() as u32 * MAP_SCALE,
            pixels: MAP_ROWS
                .iter()
                .flat_map(|r| std::iter::repeat_n(r, MAP_SCALE as usize))
                .flat_map(|r| {
                    r.chars()
                        .flat_map(|c| std::iter::repeat_n(color(c), MAP_SCALE as usize))
                })
                .collect(),
        },
        provinces: vec![
            def('A', 1, ProvinceKind::Land),
            def('B', 2, ProvinceKind::Land),
            def('D', 3, ProvinceKind::Land),
            def('C', 4, ProvinceKind::Land),
            def('S', 5, ProvinceKind::Sea),
        ],
        states: vec![
            state(10, "Flanders", &[1, 2], "BEL"),
            state(11, "Wallonia", &[3], "BEL"),
            state(12, "Holland", &[4], "HOL"),
        ],
        countries: vec![
            Country {
                tag: "BEL".into(),
                name: "Belgium".into(),
                color: [200, 170, 40],
                capital: Some(10),
            },
            Country {
                tag: "HOL".into(),
                name: "Netherlands".into(),
                color: [230, 120, 30],
                capital: Some(12),
            },
        ],
        ..MapInput::default()
    }
}

/// [`map_input`] loaded, as the Map tab gets it.
pub fn loaded_map() -> march_studio_map::Loaded {
    march_studio_map::Loaded {
        map: Arc::new(march_map::Map::build(map_input())),
        look: None,
        status: march_map::CacheStatus::Built,
        took: std::time::Duration::ZERO,
    }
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

impl GamePack for FakePack {
    fn id(&self) -> &str {
        GAME
    }
    fn data(&self) -> &PackData {
        &self.data
    }
    fn lib_dir(&self) -> &Path {
        Path::new("")
    }
    fn hook(&self, _name: &str) -> Option<&dyn LoweringHook> {
        None
    }
    fn descriptor(&self, manifest: &Manifest, mod_dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let id = &manifest.r#mod.id;
        let inner = format!("name=\"{}\"\n", manifest.r#mod.name);
        let outer = format!("{inner}path=\"{}\"\n", mod_dir.display());
        vec![
            (
                PathBuf::from(format!("{id}/descriptor.mod")),
                inner.into_bytes(),
            ),
            (PathBuf::from(format!("{id}.mod")), outer.into_bytes()),
        ]
    }
    fn default_mod_dir(&self, _os: Os) -> Option<PathBuf> {
        None
    }
    fn detect_install(&self) -> Option<PathBuf> {
        None
    }
    fn load_game(&self, _install: Option<&Path>) -> Result<GameData, PackError> {
        Ok(GameData::default())
    }
    fn output_path(&self, kind: &OutputKind, mod_id: &str) -> String {
        match kind {
            OutputKind::Localisation { language } => format!("loc/{language}/{mod_id}.yml"),
            _ => format!("common/{mod_id}.txt"),
        }
    }
    fn variables(&self) -> &VariableSyntax {
        &VARS
    }
    fn compare_ops(&self) -> &[PdxOp] {
        &[]
    }
    fn steam_app_id(&self) -> Option<u64> {
        Some(APP_ID)
    }
    fn map_source(&self) -> Option<&dyn march_map::MapSource> {
        self.map.as_ref().map(|m| m as &dyn march_map::MapSource)
    }
}

/// The game of [`FakePack`] with a map.
pub const MAP_GAME: &str = "mapgame";

pub static PACKS: &[PackRegistration] = &[
    PackRegistration {
        id: GAME,
        load: || Ok(Box::new(FakePack::default())),
        game_version: "1.*",
        main_template: "event Welcome for Country {\n    title = \"Welcome\"\n}\n",
        reload_hint: |_| Vec::new(),
    },
    PackRegistration {
        id: MAP_GAME,
        load: || {
            Ok(Box::new(FakePack {
                map: Some(FakeMap),
                ..FakePack::default()
            }))
        },
        game_version: "1.*",
        main_template: "event Welcome for Country {\n    title = \"Welcome\"\n}\n",
        reload_hint: |_| Vec::new(),
    },
];

/// Copies each `.march` file to `out/<stem>.txt`; a file containing
/// `ERROR` gets an error diagnostic at that word.
pub struct FakeCompiler;

impl Compiler for FakeCompiler {
    fn compile(
        &self,
        project: &Project,
        _variant: &Variant,
        _pack: &dyn GamePack,
    ) -> CompileResult {
        let mut result = CompileResult::default();
        for f in project.sources.march_files() {
            let stem = Path::new(&f.display).file_stem().unwrap().to_string_lossy();
            result.files.push(GeneratedFile {
                path: format!("out/{stem}.txt"),
                bytes: f.text.clone().into_bytes(),
            });
            if let Some(at) = f.text.find("ERROR") {
                let span = Span::new(f.id, at as u32, at as u32 + 5);
                result
                    .diagnostics
                    .push(Diagnostic::error("E9999", "found ERROR", span));
            }
        }
        result
    }
}

fn fake_compiler(_: &Session) -> Box<dyn Compiler> {
    Box::new(FakeCompiler)
}

/// Records what would have been launched or opened.
#[derive(Default)]
pub struct RecordingLauncher {
    pub launched: Mutex<Vec<Option<u64>>>,
    pub opened: Mutex<Vec<PathBuf>>,
}

impl Launcher for RecordingLauncher {
    fn launch(&self, app_id: Option<u64>) -> Result<(), String> {
        self.launched.lock().unwrap().push(app_id);
        Ok(())
    }
    fn open(&self, path: &Path) -> Result<(), String> {
        self.opened.lock().unwrap().push(path.to_owned());
        Ok(())
    }
}

/// A toolchain with the fake pack and compiler; returns the launcher too.
pub fn toolchain() -> (Toolchain, Arc<RecordingLauncher>) {
    let launcher = Arc::new(RecordingLauncher::default());
    let tc = Toolchain {
        packs: PACKS,
        compiler: fake_compiler,
        launcher: launcher.clone(),
    };
    (tc, launcher)
}

/// A temp project: `mod.toml` (unless given) plus `files`.
pub fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    if !files.iter().any(|(p, _)| *p == "mod.toml") {
        std::fs::write(dir.path().join("mod.toml"), MOD_TOML).unwrap();
    }
    for (rel, text) in files {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

/// A span in file 0 (for building diagnostics).
pub fn span(start: u32, end: u32) -> Span {
    Span::new(FileId(0), start, end)
}
