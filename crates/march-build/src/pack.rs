//! `march pack …`: the game pack's data generated from the installed game
//! (contract 2 §3). Game-agnostic: the pack provides the
//! [`march_gamepack::GeneratedLayer`]; this module only picks folders.

use crate::deps::default_cache_dir;
use crate::error::BuildError;
use crate::session::PackRegistration;
use march_gamepack::GamePack;
use std::path::{Path, PathBuf};

/// The pack's cache folder: `<cache>/packs/<id>`, where `<cache>` is
/// `cache` or the user cache folder ([`default_cache_dir`]:
/// `$MARCH_CACHE_DIR`, else e.g. `~/.cache/march`).
pub fn pack_cache_dir(cache: Option<&Path>, id: &str) -> PathBuf {
    cache
        .map(Path::to_owned)
        .unwrap_or_else(default_cache_dir)
        .join("packs")
        .join(id)
}

/// What `march pack sync` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncReport {
    /// The game install the data was generated from.
    pub install: PathBuf,
    /// Its version, if the pack can read it.
    pub version: Option<String>,
    /// The cached generated file.
    pub path: PathBuf,
}

pub(crate) fn load_pack(registration: &PackRegistration) -> Result<Box<dyn GamePack>, BuildError> {
    (registration.load)().map_err(|e| {
        BuildError::Invalid(format!(
            "could not load game pack `{}`: {e}",
            registration.id
        ))
    })
}

/// Generates the pack's data from the game at `game_dir` (or the detected
/// install) into the pack's cache folder; reuses an existing file for the
/// same game version.
pub fn sync(
    registration: &PackRegistration,
    game_dir: Option<&Path>,
    cache: Option<&Path>,
) -> Result<SyncReport, BuildError> {
    let pack = load_pack(registration)?;
    let id = registration.id;
    let Some(layer) = pack.generated_layer() else {
        return Err(BuildError::Invalid(format!(
            "game pack `{id}` has no generated data to sync"
        )));
    };
    let install = game_dir
        .map(Path::to_owned)
        .or_else(|| pack.detect_install())
        .ok_or_else(|| {
            BuildError::Invalid(format!(
                "the game of pack `{id}` was not found; pass --game-dir <folder>"
            ))
        })?;
    let path = layer
        .sync(&install, &pack_cache_dir(cache, id))
        .map_err(|e| BuildError::Invalid(format!("could not generate pack data: {e}")))?;
    Ok(SyncReport {
        version: pack.installed_version(&install),
        install,
        path,
    })
}
