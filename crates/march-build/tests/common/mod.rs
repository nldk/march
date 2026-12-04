//! Shared test helpers: a neutral fake game pack, fake compilers, temp projects.
#![allow(dead_code)]

use march_build::compiler::{CompileResult, Compiler, GeneratedFile};
use march_build::project::{LoadOptions, Project};
use march_build::variant::Variant;
use march_check::Program;
use march_diagnostics::Diagnostic;
use march_gamepack::checks::CheckRules;
use march_gamepack::data::{PackData, PackError};
use march_gamepack::{GameData, GamePack, LoweringHook, Os, OutputKind, VariableSyntax};
use march_pdx::PdxOp;
use march_project::Manifest;
use march_project::paths::{SourceMap, SourceMapEntry};
use std::fs;
use std::path::{Path, PathBuf};

pub const MOD_TOML: &str = "[mod]\nname = \"Widget Mod\"\nid = \"widgets\"\nversion = \"1.0.0\"\ngame = \"game\"\ngame_version = \"1.*\"\n";

pub struct FakePack {
    pub data: PackData,
    pub lib: PathBuf,
    pub mod_dir: Option<PathBuf>,
    pub install: Option<PathBuf>,
    /// Extra descriptor files (to test path checks).
    pub extra_descriptor: Vec<(PathBuf, Vec<u8>)>,
    /// `GamePack::check_rules`.
    pub checks: Option<CheckRules>,
    /// `asset_spec()`; `None` → icons/ and flags/ are ignored.
    pub assets: Option<march_assets::AssetSpec>,
    /// Lowering hooks by name.
    pub hooks: Vec<(&'static str, Box<dyn LoweringHook>)>,
    /// `descriptor_preserved_keys()`.
    pub preserved_keys: Vec<&'static str>,
}

impl Default for FakePack {
    fn default() -> Self {
        FakePack {
            data: PackData::default(),
            lib: PathBuf::new(),
            mod_dir: None,
            install: None,
            extra_descriptor: Vec::new(),
            checks: None,
            assets: None,
            hooks: Vec::new(),
            preserved_keys: Vec::new(),
        }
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
        "game"
    }
    fn data(&self) -> &PackData {
        &self.data
    }
    fn lib_dir(&self) -> &Path {
        &self.lib
    }
    fn descriptor_preserved_keys(&self) -> &[&str] {
        &self.preserved_keys
    }
    fn hook(&self, name: &str) -> Option<&dyn LoweringHook> {
        self.hooks
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, h)| h.as_ref())
    }
    fn descriptor(&self, manifest: &Manifest, mod_dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let id = &manifest.r#mod.id;
        let deps: Vec<&str> = manifest.mods.keys().map(String::as_str).collect();
        let inner = format!("name=\"{}\"\ndeps={:?}\n", manifest.r#mod.name, deps);
        let outer = format!(
            "{inner}path=\"{}\"\n",
            march_project::paths::descriptor_path_value(&mod_dir.to_string_lossy())
        );
        vec![
            (
                PathBuf::from(format!("{id}/descriptor.mod")),
                inner.into_bytes(),
            ),
            (PathBuf::from(format!("{id}.mod")), outer.into_bytes()),
        ]
        .into_iter()
        .chain(self.extra_descriptor.iter().cloned())
        .collect()
    }
    fn default_mod_dir(&self, _os: Os) -> Option<PathBuf> {
        self.mod_dir.clone()
    }
    fn detect_install(&self) -> Option<PathBuf> {
        self.install.clone()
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
    fn check_rules(&self) -> Option<&CheckRules> {
        self.checks.as_ref()
    }
    fn asset_spec(&self) -> Option<march_assets::AssetSpec> {
        self.assets.clone()
    }
}

/// A small asset spec: icons in `tex/` with one `.gfx` per group; `big/`
/// icons get a second sprite; flags at 4×2 and 2×1.
pub fn asset_spec() -> march_assets::AssetSpec {
    use march_assets::icons::{IconGroup, IconSpec, SpriteTemplate};
    let sprite = |gfx: &str, pattern: &str| SpriteTemplate {
        gfx_file: gfx.into(),
        name_pattern: pattern.into(),
        extra: Vec::new(),
    };
    march_assets::AssetSpec {
        icons: IconSpec {
            format: march_assets::dds::DdsFormat::Bgra8,
            groups: vec![
                IconGroup {
                    source_dir: String::new(),
                    texture_dir: "tex/{mod_id}".into(),
                    sprites: vec![sprite("gfx/{mod_id}.gfx", "S_{name}")],
                },
                IconGroup {
                    source_dir: "big".into(),
                    texture_dir: "tex/big".into(),
                    sprites: vec![
                        sprite("gfx/{mod_id}_big.gfx", "S_{name}"),
                        sprite("gfx/{mod_id}_big.gfx", "S_{name}_alt"),
                    ],
                },
            ],
        },
        flags: march_assets::flags::FlagSpec {
            sizes: vec![
                march_assets::flags::FlagSize {
                    dir: "flags".into(),
                    width: 4,
                    height: 2,
                },
                march_assets::flags::FlagSize {
                    dir: "flags/small".into(),
                    width: 2,
                    height: 1,
                },
            ],
            origin: march_assets::tga::TgaOrigin::BottomLeft,
            aspect_tolerance: 0.02,
        },
    }
}

/// A `width`×`height` PNG.
pub fn png(width: u32, height: u32) -> Vec<u8> {
    let img = image::RgbaImage::new(width, height);
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

pub fn write_bytes(root: &Path, rel: &str, bytes: &[u8]) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, bytes).unwrap();
}

/// Emits one file per `.march` source (`out/<stem>.txt` with its text) and
/// whatever extra files/diagnostics the test sets.
#[derive(Default)]
pub struct FakeCompiler {
    pub extra: Vec<GeneratedFile>,
    pub diagnostics: Vec<Diagnostic>,
    pub assign_ids: Vec<String>,
    /// Returned as `CompileResult::program` (the checked program).
    pub program: Option<Program>,
    /// `CompileResult::loc`.
    pub loc: Option<march_pdx::LocFile>,
    /// `CompileResult::numbered`.
    pub numbered: Vec<march_project::ids::NumberedObject>,
}

impl Compiler for FakeCompiler {
    fn compile(&self, project: &Project, variant: &Variant, _pack: &dyn GamePack) -> CompileResult {
        let mut result = CompileResult::default();
        for f in project.sources.march_files() {
            let stem = Path::new(&f.display)
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .to_string();
            let path = format!("out/{stem}.txt");
            result.source_map.entries.push(SourceMapEntry {
                out_file: path.clone(),
                out_line: 1,
                src_file: f.display.clone(),
                src_start: 0,
                src_end: f.text.len() as u32,
            });
            result.files.push(GeneratedFile {
                path,
                bytes: format!("{}|{}", variant.name, f.text).into_bytes(),
            });
        }
        result.files.extend(self.extra.iter().cloned());
        result.diagnostics = self.diagnostics.clone();
        result.loc = self.loc.clone();
        if !self.assign_ids.is_empty() {
            let mut ids = project.ids.clone();
            for k in &self.assign_ids {
                ids.assign(k);
            }
            result.ids = Some(ids);
        }
        result.program = self.program.clone();
        result.numbered = self.numbered.clone();
        let _ = SourceMap::default();
        result
    }
}

pub fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

/// A project with `mod.toml` and the given sources.
pub fn project(root: &Path, files: &[(&str, &str)]) -> Project {
    write(root, "mod.toml", MOD_TOML);
    for (rel, text) in files {
        write(root, rel, text);
    }
    load(root)
}

pub fn load(root: &Path) -> Project {
    Project::load(root, &LoadOptions::default())
        .unwrap_or_else(|e| panic!("{e:?}"))
        .0
}

/// All files below `dir`, relative, forward slashes, sorted.
pub fn tree(dir: &Path) -> Vec<String> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                out.push(
                    p.strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    let mut out = Vec::new();
    if dir.exists() {
        walk(dir, dir, &mut out);
    }
    out.sort();
    out
}
