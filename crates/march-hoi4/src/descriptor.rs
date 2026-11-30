//! Launcher descriptors: `<mod_id>/descriptor.mod` inside the mod folder and
//! `<mod_id>.mod` next to it (contract 3 §6).

use march_pdx::quote;
use march_project::Manifest;
use march_project::manifest::LoadOrder;
use march_project::paths::descriptor_path_value;
use std::path::{Path, PathBuf};

fn body(manifest: &Manifest) -> String {
    let m = &manifest.r#mod;
    let mut out = format!(
        "version={}\nname={}\nsupported_version={}\n",
        quote(&m.version.to_string()),
        quote(&m.name),
        quote(&m.game_version)
    );
    // The launcher only knows "load after these": `load = "before"` mods
    // cannot be expressed and are left out.
    let deps: Vec<&String> = manifest
        .mods
        .iter()
        .filter(|(_, d)| d.load == LoadOrder::After)
        .map(|(name, _)| name)
        .collect();
    if !deps.is_empty() {
        out.push_str("dependencies={\n");
        for name in deps {
            out.push('\t');
            out.push_str(&quote(name));
            out.push('\n');
        }
        out.push_str("}\n");
    }
    out
}

/// `mod_dir`: the folder the game loads the mod's content from.
pub(crate) fn files(manifest: &Manifest, mod_dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let id = &manifest.r#mod.id;
    let inner = body(manifest);
    let path = descriptor_path_value(&mod_dir.to_string_lossy());
    let outer = format!("{inner}path={}\n", quote(&path));
    vec![
        (PathBuf::from(id).join("descriptor.mod"), inner.into_bytes()),
        (PathBuf::from(format!("{id}.mod")), outer.into_bytes()),
    ]
}
