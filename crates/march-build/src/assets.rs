//! `icons/` and `flags/` (spec §10): images converted with the game pack's
//! [`march_assets::AssetSpec`] into textures, sprite files and flags.
//! Asset files are registered in the project's `SourceDb` when it is loaded
//! (`Origin::Manifest`, empty text), so diagnostics point at them.

use crate::compiler::{BuiltAssets, GeneratedFile};
use crate::error::BuildError;
use crate::project::Project;
use march_assets::flags::build_flags;
use march_assets::fs::read_image_dir;
use march_assets::icons::build_icons;
use march_diagnostics::{Diagnostic, FileId};
use march_gamepack::GamePack;

/// Project folders holding asset images.
pub const ICONS_DIR: &str = "icons";
pub const FLAGS_DIR: &str = "flags";

/// Everything the asset stage produced.
#[derive(Debug, Clone, Default)]
pub struct AssetBuild {
    pub assets: BuiltAssets,
    /// Textures, sprite files and flags, relative to the mod folder.
    pub files: Vec<GeneratedFile>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Converts `icons/` and `flags/`. Nothing when the pack has no asset spec.
pub fn build_assets(project: &Project, pack: &dyn GamePack) -> Result<AssetBuild, BuildError> {
    let mut out = AssetBuild::default();
    let Some(spec) = pack.asset_spec() else {
        return Ok(out);
    };
    let read = |name: &str| {
        let dir = project.root.join(name);
        read_image_dir(&dir, |path| {
            project.sources.find_path(path).unwrap_or(FileId(0))
        })
        .map_err(BuildError::io(&dir))
    };

    let (images, mut diags) = read(ICONS_DIR)?;
    out.diagnostics.append(&mut diags);
    let (icons, mut diags) = build_icons(&spec.icons, &project.manifest.r#mod.id, &images);
    out.diagnostics.append(&mut diags);
    out.files
        .extend(icons.textures.into_iter().map(|f| GeneratedFile {
            path: f.path,
            bytes: f.bytes,
        }));
    out.files
        .extend(icons.gfx.into_iter().map(|f| GeneratedFile {
            path: f.path,
            bytes: march_pdx::write_script(&f.nodes).into_bytes(),
        }));
    out.assets.icons = icons.icons;

    let (images, mut diags) = read(FLAGS_DIR)?;
    out.diagnostics.append(&mut diags);
    let (flags, mut diags) = build_flags(&spec.flags, &images);
    out.diagnostics.append(&mut diags);
    out.files
        .extend(flags.files.into_iter().map(|f| GeneratedFile {
            path: f.path,
            bytes: f.bytes,
        }));
    out.assets.flags = flags.flags;
    Ok(out)
}
