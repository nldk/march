//! `[mods]`: finding the other mods this one depends on, warning (W0901)
//! when one is not installed.

use crate::codes;
use crate::project::Project;
use crate::source::{manifest_span, toml_key_span};
use march_diagnostics::{Diagnostic, FileId, Span};
use std::fs;
use std::path::{Path, PathBuf};

/// Where to look for workshop mods.
#[derive(Debug, Clone, Default)]
pub struct ModSearch {
    /// Steam `…/steamapps/workshop/content` folders; a workshop mod is any
    /// `<content>/<app id>/<workshop id>` folder.
    pub workshop_dirs: Vec<PathBuf>,
    /// The game's user mod folder; `ugc_<workshop id>.mod` there (written by
    /// the launcher) points to the downloaded mod.
    pub mod_dir: Option<PathBuf>,
    /// The game's Steam app id: only `<content>/<app id>/<workshop id>` is
    /// searched. `None` → any app's folder.
    pub app_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModStatus {
    /// Key in `[mods]`.
    pub key: String,
    /// The mod's folder, if found.
    pub location: Option<PathBuf>,
}

/// `<steamapps>/workshop/content` for a game installed at
/// `<steamapps>/common/<game>`, if that folder exists.
pub fn workshop_dirs_for_install(install: &Path) -> Vec<PathBuf> {
    install
        .parent()
        .and_then(Path::parent)
        .map(|steamapps| steamapps.join("workshop").join("content"))
        .filter(|d| d.is_dir())
        .into_iter()
        .collect()
}

/// `path="…"` from a launcher `.mod` file.
fn descriptor_path(text: &str) -> Option<PathBuf> {
    text.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("path")?.trim_start();
        let value = rest.strip_prefix('=')?.trim();
        Some(PathBuf::from(value.trim_matches('"')))
    })
}

fn find_workshop(id: u64, search: &ModSearch) -> Option<PathBuf> {
    for content in &search.workshop_dirs {
        let Ok(apps) = fs::read_dir(content) else {
            continue;
        };
        for app in apps.flatten() {
            if search
                .app_id
                .is_some_and(|want| app.file_name() != want.to_string().as_str())
            {
                continue;
            }
            let dir = app.path().join(id.to_string());
            if dir.is_dir() {
                return Some(dir);
            }
        }
    }
    let descriptor = search.mod_dir.as_ref()?.join(format!("ugc_{id}.mod"));
    let path = descriptor_path(&fs::read_to_string(descriptor).ok()?)?;
    path.is_dir().then_some(path)
}

/// Locates every `[mods]` entry; one W0901 per entry that is not found.
pub fn check_mods(project: &Project, search: &ModSearch) -> (Vec<ModStatus>, Vec<Diagnostic>) {
    let text = project
        .sources
        .get(FileId(0))
        .map_or("", |f| f.text.as_str());
    let mut status = Vec::new();
    let mut diags = Vec::new();
    for (key, dep) in &project.manifest.mods {
        let location = match (&dep.path, dep.workshop) {
            (Some(path), _) => {
                let dir = project.root.join(path);
                dir.is_dir()
                    .then(|| dunce::canonicalize(&dir).unwrap_or(dir))
            }
            (None, Some(id)) => find_workshop(id, search),
            (None, None) => None,
        };
        if location.is_none() {
            let span = toml_key_span(text, "mods", key)
                .map_or(manifest_span(), |(s, e)| Span::new(FileId(0), s, e));
            let what = match (&dep.path, dep.workshop) {
                (Some(path), _) => format!("no folder at {}", path.display()),
                (None, Some(id)) => format!("workshop item {id} is not downloaded"),
                (None, None) => "no location given".to_owned(),
            };
            diags.push(
                Diagnostic::warning(
                    codes::MOD_NOT_INSTALLED,
                    format!("mod `{key}` is not installed ({what})"),
                    span,
                )
                .with_help(
                    "subscribe to it / fix the path; until then its content cannot be checked",
                ),
            );
        }
        status.push(ModStatus {
            key: key.clone(),
            location,
        });
    }
    (status, diags)
}

/// The game file `rel` (e.g. `history/countries/BEL - Belgium.txt`) as it
/// stands after the included mods: the last of `variant_mods` (in order)
/// that has it, else the game's own (Studio part 4: a variant built with
/// another mod patches that mod's file). `None`: nobody has it.
///
/// A mod whose `descriptor.mod` has `replace_path` equal to `rel`'s folder
/// hides the files of that folder from the game and the mods before it
/// (only that folder, not its subfolders).
pub fn game_file_layers(install: &Path, variant_mods: &[PathBuf], rel: &Path) -> Option<PathBuf> {
    let folder = slashed(rel.parent().unwrap_or(Path::new("")));
    for dir in variant_mods.iter().rev() {
        let path = dir.join(rel);
        if path.is_file() {
            return Some(path);
        }
        if replace_paths(dir).iter().any(|p| *p == folder) {
            return None;
        }
    }
    let path = install.join(rel);
    path.is_file().then_some(path)
}

/// A relative path with `/` separators and no trailing `/`.
fn slashed(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    text.trim_matches('/').to_owned()
}

/// `replace_path = "…"` entries of a mod folder's `descriptor.mod`.
fn replace_paths(dir: &Path) -> Vec<String> {
    let Ok(text) = fs::read_to_string(dir.join("descriptor.mod")) else {
        return Vec::new();
    };
    let (nodes, _) = march_pdx::reader::read_script(&text, FileId(0));
    nodes
        .into_iter()
        .filter(|n| n.key == "replace_path")
        .filter_map(|n| match n.value {
            march_pdx::PdxValue::Str(s) | march_pdx::PdxValue::Ident(s) => {
                Some(slashed(Path::new(&s)))
            }
            _ => None,
        })
        .collect()
}
