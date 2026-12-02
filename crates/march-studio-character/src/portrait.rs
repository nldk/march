//! Portraits: which image the card shows for a portrait value, the mod's
//! own portraits, and importing a PNG into the project.
//!
//! The pack names a folder below `icons/` for the mod's portraits
//! (`CharacterCardTemplate::portrait_icons`): `icons/<dir>/<key>.png` is
//! referenced as `portrait = <key>`, and the build turns it into a sprite.
//! Before a build the editor shows the PNG itself.

use march_gamepack::visuals::Visuals;
use march_project::naming::{NameOrigin, try_generated_name};
use std::path::{Path, PathBuf};

/// Project-relative folder of the mod's portraits: `icons/<dir>`.
pub fn portrait_folder(dir: &str) -> PathBuf {
    Path::new("icons").join(dir)
}

/// Keys of the PNG portraits in `icons/<dir>/` (file stems), sorted.
pub fn mod_portraits(root: &Path, dir: &str) -> Vec<String> {
    let mut keys: Vec<String> = std::fs::read_dir(root.join(portrait_folder(dir)))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_png_name(p))
        .filter_map(|p| p.file_stem()?.to_str().map(str::to_owned))
        .collect();
    keys.sort();
    keys
}

fn is_png_name(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
}

/// What to load for portrait `value` (as written): the mod's PNG
/// (`icons/<dir>/<value>.png`, project-relative) when the project has it,
/// else the pack's sprite name for the field (`GFX_<value>`).
pub fn portrait_sprite(
    value: &str,
    root: &Path,
    dir: Option<&str>,
    visuals: Option<&dyn Visuals>,
    construct: &str,
    field: &str,
) -> String {
    if let Some(dir) = dir {
        let rel = portrait_folder(dir).join(format!("{value}.png"));
        if root.join(&rel).is_file() {
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    visuals.map_or_else(
        || value.to_owned(),
        |v| v.sprite_name(construct, field, value),
    )
}

/// A portrait key for a file stem: the asset build's naming (ASCII
/// letters, digits and `_`), starting with a letter so it is an
/// identifier. `Léopold III` → `Leopold_III`.
pub fn key_for(stem: &str) -> String {
    let body = try_generated_name("m", &NameOrigin::Own, &[stem])
        .ok()
        .and_then(|n| n.strip_prefix("m__").map(str::to_owned))
        .unwrap_or_default();
    match body.chars().next() {
        None => "portrait".to_owned(),
        Some(c) if c.is_ascii_digit() => format!("portrait_{body}"),
        Some(_) => body,
    }
}

/// Copies PNG `source` into `icons/<dir>/` of the project at `root` and
/// returns its key. A file of the same name with other content keeps its
/// place (`key_2`, …); the same file again is reused.
pub fn import_png(root: &Path, dir: &str, source: &Path) -> Result<String, String> {
    let bytes = std::fs::read(source).map_err(|e| format!("{}: {e}", source.display()))?;
    let stem = source
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("portrait");
    import_png_bytes(root, dir, stem, &bytes).map_err(|e| format!("{}: {e}", source.display()))
}

/// [`import_png`] for image bytes named `stem` (a dropped file without a
/// path).
pub fn import_png_bytes(
    root: &Path,
    dir: &str,
    stem: &str,
    bytes: &[u8],
) -> Result<String, String> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("not a PNG image".to_owned());
    }
    let base = key_for(stem);
    let folder = root.join(portrait_folder(dir));
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut key = base.clone();
    for n in 2.. {
        let dest = folder.join(format!("{key}.png"));
        match std::fs::read(&dest) {
            Ok(existing) if existing == bytes => return Ok(key),
            Ok(_) => key = format!("{base}_{n}"),
            Err(_) => {
                std::fs::write(&dest, bytes).map_err(|e| format!("{}: {e}", dest.display()))?;
                return Ok(key);
            }
        }
    }
    unreachable!("an unused name is always found")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{EXAMPLE, read};
    use crate::ops;
    use march_edit::EditOp;
    use march_gamepack::GamePack;

    /// A 1 × 1 PNG.
    fn png() -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbaImage::from_pixel(1, 1, image::Rgba([200, 10, 10, 255]))
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn portrait_drop_copies_the_file_and_writes_the_reference() {
        let project = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let src = elsewhere.path().join("Léopold III.png");
        std::fs::write(&src, png()).unwrap();

        let key = import_png(project.path(), "portraits", &src).unwrap();
        assert_eq!(key, "Leopold_III");
        let copied = project.path().join("icons/portraits/Leopold_III.png");
        assert_eq!(std::fs::read(&copied).unwrap(), png());
        assert_eq!(mod_portraits(project.path(), "portraits"), ["Leopold_III"]);

        let m = read(EXAMPLE, "LeopoldIII");
        let op = ops::set_portrait(&m, "portrait", &key, Some("portrait_unknown"));
        assert_eq!(
            op,
            EditOp::SetField {
                decl: m.path.clone(),
                field: "portrait".into(),
                value: Some("Leopold_III".into()),
            }
        );
        // The card shows the copied PNG until a build makes the sprite.
        let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
        assert_eq!(
            portrait_sprite(
                &key,
                project.path(),
                Some("portraits"),
                pack.visuals(),
                "character",
                "portrait"
            ),
            "icons/portraits/Leopold_III.png"
        );
        assert_eq!(
            portrait_sprite(
                "portrait_BEL_x",
                project.path(),
                Some("portraits"),
                pack.visuals(),
                "character",
                "portrait"
            ),
            "GFX_portrait_BEL_x"
        );

        // The same file again: reused; another file of that name: numbered.
        assert_eq!(import_png(project.path(), "portraits", &src).unwrap(), key);
        let other = elsewhere.path().join("Leopold_III.png");
        let mut bytes = png();
        bytes.extend_from_slice(b"trailing");
        std::fs::write(&other, &bytes).unwrap();
        assert_eq!(
            import_png(project.path(), "portraits", &other).unwrap(),
            "Leopold_III_2"
        );
    }

    #[test]
    fn non_png_files_are_refused() {
        let project = tempfile::tempdir().unwrap();
        let src = project.path().join("notes.png");
        std::fs::write(&src, b"hello").unwrap();
        assert!(import_png(project.path(), "portraits", &src).is_err());
        assert!(
            import_png(
                project.path(),
                "portraits",
                &project.path().join("missing.png")
            )
            .is_err()
        );
        assert!(!project.path().join("icons").exists());
    }

    #[test]
    fn keys_are_identifiers() {
        assert_eq!(key_for("King Albert"), "King_Albert");
        assert_eq!(key_for("1936 photo"), "portrait_1936_photo");
        assert_eq!(key_for("日本"), "portrait");
    }
}
