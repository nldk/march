//! `march install`: copy `target/<variant>/<mod_id>/` into the game's mod
//! folder and write the launcher descriptor next to it.
//!
//! Only these paths in the mod folder are ever written or deleted:
//! `<mod_id>/`, `<mod_id>.mod` and the temporary `<mod_id>.march-new/`,
//! `<mod_id>.march-old/`, `<mod_id>.mod.march-new`. The new copy is
//! assembled next to the old one and swapped in with renames.

use crate::build::safe_relative;
use crate::error::BuildError;
use march_gamepack::GamePack;
use march_project::Manifest;
use std::fs;
use std::path::{Path, PathBuf};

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

/// Installs the built mod folder `built` (`target/<variant>/<mod_id>`) into
/// `mod_dir`. `manifest` is the variant's descriptor manifest
/// (`variant::descriptor_manifest`).
pub fn install(
    built: &Path,
    manifest: &Manifest,
    pack: &dyn GamePack,
    mod_dir: &Path,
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

    fs::create_dir_all(mod_dir).map_err(BuildError::io(mod_dir))?;
    let new = mod_dir.join(format!("{id}.march-new"));
    let old = mod_dir.join(format!("{id}.march-old"));
    remove(&new)?;
    copy_dir(built, &new)?;
    for (rel, bytes) in &inside {
        let path = new.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(BuildError::io(parent))?;
        }
        fs::write(&path, bytes).map_err(BuildError::io(&path))?;
    }
    remove(&old)?;
    if fs::symlink_metadata(&folder).is_ok() {
        fs::rename(&folder, &old).map_err(BuildError::io(&folder))?;
    }
    fs::rename(&new, &folder).map_err(BuildError::io(&new))?;
    remove(&old)?;

    let descriptor = match launcher {
        Some(bytes) => {
            let path = mod_dir.join(&launcher_name);
            let tmp = mod_dir.join(format!("{launcher_name}.march-new"));
            fs::write(&tmp, bytes).map_err(BuildError::io(&tmp))?;
            fs::rename(&tmp, &path).map_err(BuildError::io(&path))?;
            Some(path)
        }
        None => None,
    };
    Ok(InstallReport { folder, descriptor })
}
