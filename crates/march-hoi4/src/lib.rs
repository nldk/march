//! The Hearts of Iron IV game pack. The only crate allowed to name HOI4.

use march_gamepack::data::{PackData, PackError};
use march_gamepack::{GamePack, LoweringHook, Os};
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
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
        Some(PathBuf::from(home).join(rel))
    }
}
