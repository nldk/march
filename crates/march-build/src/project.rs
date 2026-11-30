//! Loading a project folder: `mod.toml`, `march.ids.toml`, `src/**/*.march`.

use crate::codes;
use crate::error::BuildError;
use crate::source::{Origin, SourceDb, toml_key_span};
use march_diagnostics::{Diagnostic, FileId, Span};
use march_project::Manifest;
use march_project::ids::IdRegistry;
use march_project::manifest::ManifestError;
use std::fs;
use std::path::{Path, PathBuf};

pub const MANIFEST_FILE: &str = "mod.toml";
pub const IDS_FILE: &str = "march.ids.toml";
pub const SOURCE_EXT: &str = "march";

/// Everything the compile stage gets about the project.
#[derive(Debug, Clone)]
pub struct Project {
    pub root: PathBuf,
    pub manifest: Manifest,
    /// `FileId(0)` is `mod.toml`; then own `.march` files sorted by path.
    pub sources: SourceDb,
    /// `march.ids.toml` as loaded (empty if the file does not exist).
    pub ids: IdRegistry,
}

#[derive(Debug, Clone, Default)]
pub struct LoadOptions {}

/// The nearest folder at or above `start` holding a `mod.toml`.
pub fn find_root(start: &Path) -> Result<PathBuf, BuildError> {
    let start = fs::canonicalize(start).map_err(BuildError::io(start))?;
    start
        .ancestors()
        .find(|dir| dir.join(MANIFEST_FILE).is_file())
        .map(Path::to_owned)
        .ok_or(BuildError::NoManifest(start))
}

pub(crate) fn read_text(path: &Path) -> Result<String, BuildError> {
    let bytes = fs::read(path).map_err(BuildError::io(path))?;
    String::from_utf8(bytes).map_err(|_| BuildError::Io {
        path: path.to_owned(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, "file is not UTF-8"),
    })
}

/// Span for a `toml` parse error in `file`.
pub(crate) fn toml_error_span(file: FileId, e: &toml::de::Error) -> Span {
    let r = e.span().unwrap_or(0..0);
    Span::new(file, r.start as u32, r.end as u32)
}

fn manifest_diagnostic(text: &str, e: &ManifestError) -> Diagnostic {
    let file = FileId(0);
    let span = match e {
        ManifestError::Toml(t) => {
            return Diagnostic::error(
                codes::INVALID_PROJECT_FILE,
                format!("invalid mod.toml: {}", t.message()),
                toml_error_span(file, t),
            );
        }
        ManifestError::InvalidId(_) => toml_key_span(text, "mod", "id"),
        ManifestError::ModWithoutSource(n) => toml_key_span(text, "mods", n),
        ManifestError::LibraryWithoutSource(n) | ManifestError::GitWithoutVersion(n) => {
            toml_key_span(text, "libraries", n)
        }
        ManifestError::UnknownVariantMod { variant, .. } => {
            toml_key_span(text, "variants", variant)
        }
    };
    let (start, end) = span.unwrap_or((0, 0));
    Diagnostic::error(
        codes::INVALID_PROJECT_FILE,
        e.to_string(),
        Span::new(file, start, end),
    )
}

/// `.march` files below `dir`, as paths relative to `dir`, sorted.
pub(crate) fn march_files(dir: &Path) -> Result<Vec<PathBuf>, BuildError> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), BuildError> {
        for entry in fs::read_dir(dir).map_err(BuildError::io(dir))? {
            let path = entry.map_err(BuildError::io(dir))?.path();
            if path.is_dir() {
                walk(base, &path, out)?;
            } else if path.extension().is_some_and(|e| e == SOURCE_EXT) {
                out.push(path.strip_prefix(base).expect("below base").to_owned());
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    if dir.is_dir() {
        walk(dir, dir, &mut out)?;
    }
    out.sort();
    Ok(out)
}

/// Forward-slash form of a relative path.
pub(crate) fn slash(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

impl Project {
    /// Loads the project at `root` (the folder holding `mod.toml`).
    /// Returns warnings with the project; errors as `BuildError::Diagnostics`.
    pub fn load(
        root: &Path,
        _opts: &LoadOptions,
    ) -> Result<(Project, Vec<Diagnostic>), BuildError> {
        let manifest_path = root.join(MANIFEST_FILE);
        if !manifest_path.is_file() {
            return Err(BuildError::NoManifest(root.to_owned()));
        }
        let mut sources = SourceDb::default();
        let text = read_text(&manifest_path)?;
        sources.add(MANIFEST_FILE, manifest_path, text.clone(), Origin::Manifest);
        let manifest = match Manifest::parse(&text) {
            Ok(m) => m,
            Err(e) => {
                let diagnostics = vec![manifest_diagnostic(&text, &e)];
                return Err(BuildError::Diagnostics {
                    sources,
                    diagnostics,
                });
            }
        };

        let ids_path = root.join(IDS_FILE);
        let ids = if ids_path.is_file() {
            let text = read_text(&ids_path)?;
            match IdRegistry::load(&text) {
                Ok(ids) => ids,
                Err(e) => {
                    let file = sources.add(IDS_FILE, ids_path, text, Origin::Manifest);
                    let diagnostics = vec![Diagnostic::error(
                        codes::INVALID_PROJECT_FILE,
                        format!("invalid {IDS_FILE}: {}", e.message()),
                        toml_error_span(file, &e),
                    )];
                    return Err(BuildError::Diagnostics {
                        sources,
                        diagnostics,
                    });
                }
            }
        } else {
            IdRegistry::default()
        };

        let src = root.join("src");
        for rel in march_files(&src)? {
            let path = src.join(&rel);
            let text = read_text(&path)?;
            sources.add(format!("src/{}", slash(&rel)), path, text, Origin::Own);
        }

        Ok((
            Project {
                root: root.to_owned(),
                manifest,
                sources,
                ids,
            },
            Vec::new(),
        ))
    }
}
