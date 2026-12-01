//! `march install`: copy `target/<variant>/<mod_id>/` into the game's mod
//! folder and write the launcher descriptor next to it.
//!
//! Only these paths in the mod folder are ever written or deleted:
//! `<mod_id>/`, `<mod_id>.mod` and the temporary `<mod_id>.march-new/`,
//! `<mod_id>.march-old/`, `<mod_id>.mod.march-new`. The new copy is
//! assembled next to the old one and swapped in with renames.
//!
//! Every install writes the marker `<mod_id>/.march-install`. An existing
//! `<mod_id>/` or `<mod_id>.mod` is only replaced when that marker is there
//! (MARCH installed it), or with `--force` ([`InstallOptions::force`]):
//! a hand-made mod with the same ID is never silently deleted. Descriptor
//! entries the game's launcher adds (`GamePack::descriptor_preserved_keys`,
//! e.g. a workshop ID) are kept when the new descriptor lacks them.

use crate::build::safe_relative;
use crate::error::BuildError;
use march_gamepack::GamePack;
use march_project::Manifest;
use std::fs;
use std::path::{Path, PathBuf};

/// Marker file inside an installed mod folder: MARCH put it there.
pub const MARKER: &str = ".march-install";

const MARKER_TEXT: &str = "Installed by MARCH (`march install`). This folder and the .mod file \
next to it are replaced on every install.\n";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallOptions {
    /// Replace `<mod_id>/` and `<mod_id>.mod` even without the marker.
    pub force: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReport {
    /// `<mod_dir>/<mod_id>`.
    pub folder: PathBuf,
    /// `<mod_dir>/<mod_id>.mod`, if the game pack writes one.
    pub descriptor: Option<PathBuf>,
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), BuildError> {
    fs::create_dir_all(to).map_err(BuildError::io(to))?;
    for entry in fs::read_dir(from).map_err(BuildError::io(from))? {
        let entry = entry.map_err(BuildError::io(from))?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if src.is_dir() {
            copy_dir(&src, &dst)?;
        } else {
            fs::copy(&src, &dst).map_err(BuildError::io(&src))?;
        }
    }
    Ok(())
}

/// Removes a file, symlink or folder we own (never follows symlinks).
fn remove(path: &Path) -> Result<(), BuildError> {
    match fs::symlink_metadata(path) {
        Err(_) => Ok(()),
        Ok(m) if m.is_dir() => fs::remove_dir_all(path).map_err(BuildError::io(path)),
        Ok(_) => fs::remove_file(path).map_err(BuildError::io(path)),
    }
}

/// `bytes` plus the `keys` entries of `old` (a descriptor being replaced)
/// that `bytes` does not have.
fn keep_entries(bytes: Vec<u8>, old: &Path, keys: &[&str]) -> Vec<u8> {
    let Ok(old) = fs::read_to_string(old) else {
        return bytes;
    };
    let key_of = |line: &str| line.split_once('=').map(|(k, _)| k.trim().to_owned());
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let present: Vec<String> = text.lines().filter_map(key_of).collect();
    let mut out = text;
    for line in old.lines() {
        if let Some(key) = key_of(line)
            && keys.contains(&key.as_str())
            && !present.contains(&key)
        {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(line.trim());
            out.push('\n');
        }
    }
    out.into_bytes()
}

/// What installing mod `id` into `mod_dir` would replace although MARCH did
/// not install it (no marker): the existing `<id>/` and `<id>.mod`, which
/// only `--force` replaces. Empty when installing is safe.
pub fn foreign_paths(mod_dir: &Path, id: &str) -> Vec<PathBuf> {
    let folder = mod_dir.join(id);
    if folder.join(MARKER).is_file() {
        return Vec::new();
    }
    [folder, mod_dir.join(format!("{id}.mod"))]
        .into_iter()
        .filter(|p| fs::symlink_metadata(p).is_ok())
        .collect()
}

/// [`install_with`] without `--force`.
pub fn install(
    built: &Path,
    manifest: &Manifest,
    pack: &dyn GamePack,
    mod_dir: &Path,
) -> Result<InstallReport, BuildError> {
    install_with(built, manifest, pack, mod_dir, &InstallOptions::default())
}

/// Installs the built mod folder `built` (`target/<variant>/<mod_id>`) into
/// `mod_dir`. `manifest` is the variant's descriptor manifest
/// (`variant::descriptor_manifest`).
pub fn install_with(
    built: &Path,
    manifest: &Manifest,
    pack: &dyn GamePack,
    mod_dir: &Path,
    options: &InstallOptions,
) -> Result<InstallReport, BuildError> {
    let id = &manifest.r#mod.id;
    let folder = mod_dir.join(id);
    let launcher_name = format!("{id}.mod");
    let prefix = format!("{id}/");

    // Descriptor paths are relative to the mod folder's parent; only the
    // mod's own two paths are acceptable here.
    let mut inside = Vec::new();
    let mut launcher = None;
    for (path, bytes) in pack.descriptor(manifest, &folder) {
        let shown = path.to_string_lossy().replace('\\', "/");
        match safe_relative(&shown) {
            Some(p) if p == launcher_name => launcher = Some(bytes),
            Some(p) if p.starts_with(&prefix) => inside.push((p[prefix.len()..].to_owned(), bytes)),
            _ => {
                return Err(BuildError::Invalid(format!(
                    "the game pack wants to write `{shown}`, outside `{id}/` and `{launcher_name}`; not installing"
                )));
            }
        }
    }
    if !built.is_dir() {
        return Err(BuildError::Invalid(format!(
            "nothing to install: {} does not exist (build first)",
            built.display()
        )));
    }

    let launcher_path = mod_dir.join(&launcher_name);
    if !options.force {
        let foreign: Vec<String> = foreign_paths(mod_dir, id)
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        if !foreign.is_empty() {
            return Err(BuildError::Invalid(format!(
                "{} already exist(s) and was not installed by MARCH (no `{id}/{MARKER}`); \
                 not replacing it. Rename the mod (`id` in mod.toml), move it away, or pass \
                 --force to delete and replace it",
                foreign.join(" and ")
            )));
        }
    }
    let keys = pack.descriptor_preserved_keys();

    fs::create_dir_all(mod_dir).map_err(BuildError::io(mod_dir))?;
    let new = mod_dir.join(format!("{id}.march-new"));
    let old = mod_dir.join(format!("{id}.march-old"));
    remove(&new)?;
    copy_dir(built, &new)?;
    for (rel, bytes) in inside {
        let path = new.join(&rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(BuildError::io(parent))?;
        }
        let bytes = keep_entries(bytes, &folder.join(&rel), keys);
        fs::write(&path, bytes).map_err(BuildError::io(&path))?;
    }
    let marker = new.join(MARKER);
    fs::write(&marker, MARKER_TEXT).map_err(BuildError::io(&marker))?;
    remove(&old)?;
    if fs::symlink_metadata(&folder).is_ok() {
        fs::rename(&folder, &old).map_err(BuildError::io(&folder))?;
    }
    fs::rename(&new, &folder).map_err(BuildError::io(&new))?;
    remove(&old)?;

    let descriptor = match launcher {
        Some(bytes) => {
            let path = launcher_path;
            let bytes = keep_entries(bytes, &path, keys);
            let tmp = mod_dir.join(format!("{launcher_name}.march-new"));
            fs::write(&tmp, bytes).map_err(BuildError::io(&tmp))?;
            fs::rename(&tmp, &path).map_err(BuildError::io(&path))?;
            Some(path)
        }
        None => None,
    };
    Ok(InstallReport { folder, descriptor })
}
