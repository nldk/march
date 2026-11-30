//! Thin file-system helpers around the pure functions, for the build tool.

use crate::loc_csv::{LocTable, read_csv, write_csv};
use crate::{BinaryFile, ScriptFile, SourceImage, codes, file_span};
use march_diagnostics::{Diagnostic, FileId};
use std::io;
use std::path::{Path, PathBuf};

/// Reads every `.png` (any case) below `dir`, recursively, sorted by path.
/// Other files get W1002 and are skipped. `file_id` assigns the
/// [`FileId`] for each file (images and ignored files alike). A missing
/// `dir` yields nothing.
pub fn read_image_dir(
    dir: &Path,
    mut file_id: impl FnMut(&Path) -> FileId,
) -> io::Result<(Vec<SourceImage>, Vec<Diagnostic>)> {
    let mut paths = Vec::new();
    if dir.is_dir() {
        collect_files(dir, &mut paths)?;
    }
    paths.sort();
    let mut images = Vec::new();
    let mut diags = Vec::new();
    for path in paths {
        let rel = relative_slash_path(dir, &path);
        let file = file_id(&path);
        let is_png = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"));
        if is_png {
            images.push(SourceImage {
                path: rel,
                file,
                bytes: std::fs::read(&path)?,
            });
        } else {
            diags.push(Diagnostic::warning(
                codes::IGNORED_ASSET,
                format!("`{rel}` is not a PNG image; ignored"),
                file_span(file),
            ));
        }
    }
    Ok((images, diags))
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

fn relative_slash_path(base: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(base).unwrap_or(path);
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Writes files below `mod_dir`, creating folders as needed.
pub fn write_binary_files(mod_dir: &Path, files: &[BinaryFile]) -> io::Result<()> {
    for file in files {
        write(&mod_dir.join(&file.path), &file.bytes)?;
    }
    Ok(())
}

/// Writes script files (via [`march_pdx::write_script`]) below `mod_dir`.
pub fn write_script_files(mod_dir: &Path, files: &[ScriptFile]) -> io::Result<()> {
    for file in files {
        let text = march_pdx::write_script(&file.nodes);
        write(&mod_dir.join(&file.path), text.as_bytes())?;
    }
    Ok(())
}

/// Reads a translation CSV; a missing file is `Ok(None)`.
pub fn read_csv_file(path: &Path, file: FileId) -> io::Result<Option<(LocTable, Vec<Diagnostic>)>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(read_csv(&bytes, file))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Writes a translation CSV, creating its folder as needed.
pub fn write_csv_file(path: &Path, table: &LocTable) -> io::Result<()> {
    write(path, &write_csv(table))
}

fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loc_csv::LocRow;
    use crate::test_util::png;
    use march_pdx::{PdxNode, PdxValue};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("march-assets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_pngs_recursively_and_warns_on_others() {
        let dir = temp_dir("read");
        std::fs::create_dir_all(dir.join("focus")).unwrap();
        std::fs::write(dir.join("focus/b.PNG"), png(2, 2)).unwrap();
        std::fs::write(dir.join("a.png"), png(2, 2)).unwrap();
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        let mut next = 0;
        let (images, diags) = read_image_dir(&dir, |_| {
            next += 1;
            FileId(next)
        })
        .unwrap();
        let paths: Vec<_> = images.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(paths, ["a.png", "focus/b.PNG"]);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "W1002");
        assert!(diags[0].message.contains("notes.txt"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_dir_is_empty() {
        let dir = temp_dir("missing").join("nope");
        let (images, diags) = read_image_dir(&dir, |_| FileId(0)).unwrap();
        assert!(images.is_empty() && diags.is_empty());
    }

    #[test]
    fn writes_files_and_csv() {
        let dir = temp_dir("write");
        write_binary_files(
            &dir,
            &[BinaryFile {
                path: "gfx/flags/small/BEL.tga".into(),
                bytes: vec![1, 2],
            }],
        )
        .unwrap();
        assert_eq!(
            std::fs::read(dir.join("gfx/flags/small/BEL.tga")).unwrap(),
            [1, 2]
        );
        write_script_files(
            &dir,
            &[ScriptFile {
                path: "interface/x.gfx".into(),
                nodes: vec![PdxNode::new("spriteTypes", PdxValue::Block(vec![]))],
            }],
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("interface/x.gfx")).unwrap(),
            "spriteTypes = { }\n"
        );

        let csv = dir.join("loc/translations.csv");
        assert!(read_csv_file(&csv, FileId(0)).unwrap().is_none());
        let table = LocTable {
            default_language: "english".into(),
            languages: vec!["french".into()],
            rows: vec![LocRow {
                key: "k".into(),
                source: "Liège".into(),
                translations: Default::default(),
            }],
        };
        write_csv_file(&csv, &table).unwrap();
        let (read, diags) = read_csv_file(&csv, FileId(0)).unwrap().unwrap();
        assert!(diags.is_empty());
        assert_eq!(read, table);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
