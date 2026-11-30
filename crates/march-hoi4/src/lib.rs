//! The Hearts of Iron IV game pack. The only crate allowed to name HOI4.

use march_gamepack::data::{PackData, PackError};
use march_gamepack::{GameData, GamePack, LoweringHook, Os, OutputKind, VariableSyntax};
use march_pdx::PdxOp;
use march_project::Manifest;
use std::path::{Path, PathBuf};

pub struct Hoi4Pack {
    root: PathBuf,
    lib_dir: PathBuf,
    data: PackData,
}

impl Hoi4Pack {
    /// Loads the pack from a folder laid out like `packs/hoi4/`.
    pub fn from_dir(root: &Path) -> Result<Hoi4Pack, PackError> {
        let data = PackData::load_dir(&root.join("data/overlay"))?;
        Ok(Hoi4Pack {
            root: root.to_owned(),
            lib_dir: root.join("lib"),
            data,
        })
    }

    /// The pack folder in this source tree. Locating an installed pack next to
    /// the `march` binary is track E's job.
    pub fn bundled() -> Result<Hoi4Pack, PackError> {
        Self::from_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/hoi4"))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
}

const VARIABLES: VariableSyntax = VariableSyntax {
    set: "set_variable",
    add: "add_to_variable",
    sub: "subtract_from_variable",
    mul: "multiply_variable",
    div: "divide_variable",
    check: "check_variable",
    reference_prefix: "var:",
};

/// HOI4 script only uses `<`, `>` and `=` (checked against the 1.20 game files).
const COMPARE_OPS: [PdxOp; 3] = [PdxOp::Lt, PdxOp::Gt, PdxOp::Eq];

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

impl GamePack for Hoi4Pack {
    fn id(&self) -> &str {
        "hoi4"
    }

    fn data(&self) -> &PackData {
        &self.data
    }

    fn lib_dir(&self) -> &Path {
        &self.lib_dir
    }

    fn hook(&self, _name: &str) -> Option<&dyn LoweringHook> {
        None
    }

    fn descriptor(&self, _manifest: &Manifest, _mod_dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        Vec::new()
    }

    fn default_mod_dir(&self, os: Os) -> Option<PathBuf> {
        let rel = match os {
            Os::Linux => ".local/share/Paradox Interactive/Hearts of Iron IV/mod",
            Os::Windows | Os::MacOs => "Documents/Paradox Interactive/Hearts of Iron IV/mod",
        };
        Some(home()?.join(rel))
    }

    fn detect_install(&self) -> Option<PathBuf> {
        // Default Steam library only; other libraries and overrides are track D/E.
        let steam = match Os::current() {
            Os::Linux => home()?.join(".local/share/Steam/steamapps/common"),
            Os::MacOs => home()?.join("Library/Application Support/Steam/steamapps/common"),
            Os::Windows => PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\common"),
        };
        let dir = steam.join("Hearts of Iron IV");
        dir.join("launcher-settings.json").is_file().then_some(dir)
    }

    fn load_game(&self, install: Option<&Path>) -> Result<GameData, PackError> {
        let Some(dir) = install else {
            return Ok(GameData::default());
        };
        let path = dir.join("launcher-settings.json");
        let text = std::fs::read_to_string(&path).map_err(|source| PackError::Io {
            path: path.clone(),
            source,
        })?;
        let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| PackError::Io {
            path,
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, e),
        })?;
        Ok(GameData {
            version: json["rawVersion"].as_str().map(str::to_owned),
            // Tags, states, … : track D.
            objects: Default::default(),
        })
    }

    fn output_path(&self, kind: &OutputKind, mod_id: &str) -> String {
        match kind {
            OutputKind::ScriptedEffects => format!("common/scripted_effects/{mod_id}_effects.txt"),
            OutputKind::ScriptedTriggers => {
                format!("common/scripted_triggers/{mod_id}_triggers.txt")
            }
            OutputKind::Localisation { language } => {
                format!("localisation/{language}/{mod_id}_l_{language}.yml")
            }
        }
    }

    fn variables(&self) -> &VariableSyntax {
        &VARIABLES
    }

    fn compare_ops(&self) -> &[PdxOp] {
        &COMPARE_OPS
    }
}
