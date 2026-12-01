//! Finding the project a file belongs to and the files it consists of.

use march_build::project::{LoadOptions, MANIFEST_FILE, Project, SOURCE_EXT, find_root};
use march_project::Manifest;
use std::path::{Path, PathBuf};

pub struct ProjectFiles {
    /// `mod.game`, if `mod.toml` parses.
    pub game: Option<String>,
    /// `mod.id`, if `mod.toml` parses.
    pub mod_id: Option<String>,
    /// Own and library `.march` files: (path, text).
    pub files: Vec<(PathBuf, String)>,
}

/// The canonical folder of the nearest `mod.toml` at or above `file`'s folder.
pub fn root_of(file: &Path) -> Option<PathBuf> {
    find_root(file.parent()?).ok()
}

/// The project at `root`, loaded the way `march build` loads it but offline
/// (git libraries come from the cache, never the network); if that
/// fails (invalid `mod.toml`, a library that cannot be resolved), the
/// `src/` folder is read directly.
pub fn load(root: &Path) -> ProjectFiles {
    if let Ok((project, _)) = Project::load(
        root,
        &LoadOptions {
            offline: true,
            ..Default::default()
        },
    ) {
        let files = project
            .sources
            .march_files()
            .map(|f| (f.path.clone(), f.text.clone()))
            .collect();
        return ProjectFiles {
            game: Some(project.manifest.r#mod.game.clone()),
            mod_id: Some(project.manifest.r#mod.id.clone()),
            files,
        };
    }
    let manifest = std::fs::read_to_string(root.join(MANIFEST_FILE))
        .ok()
        .and_then(|t| Manifest::parse(&t).ok());
    let game = manifest.as_ref().map(|m| m.r#mod.game.clone());
    let mod_id = manifest.map(|m| m.r#mod.id);
    let mut paths = Vec::new();
    walk(&root.join("src"), &mut paths);
    paths.sort();
    let files = paths
        .into_iter()
        .filter_map(|p| std::fs::read_to_string(&p).ok().map(|t| (p, t)))
        .collect();
    ProjectFiles {
        game,
        mod_id,
        files,
    }
}

/// `.march` files below `dir` (unsorted).
pub fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else if path.extension().is_some_and(|e| e == SOURCE_EXT) {
            out.push(path);
        }
    }
}
