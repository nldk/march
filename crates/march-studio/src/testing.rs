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

/// A game pack with no game install and no known mod folder.
#[derive(Default)]
pub struct FakePack {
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
}

pub static PACKS: &[PackRegistration] = &[PackRegistration {
    id: GAME,
    load: || Ok(Box::new(FakePack::default())),
    game_version: "1.*",
    main_template: "event Welcome for Country {\n    title = \"Welcome\"\n}\n",
    reload_hint: |_| Vec::new(),
}];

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
