//! Loading a project folder: `mod.toml`, `march.ids.toml`, `src/**/*.march`.

use crate::codes;
use crate::deps::{ResolveOptions, ResolvedLibrary, default_cache_dir, resolve_libraries};
use crate::error::BuildError;
use crate::source::{Origin, SourceDb, toml_key_span};
use march_diagnostics::{Diagnostic, FileId, Span};
use march_project::Manifest;
use march_project::ids::IdRegistry;
use march_project::lock::Lockfile;
use march_project::manifest::ManifestError;
use std::fs;
use std::path::{Path, PathBuf};

pub const MANIFEST_FILE: &str = "mod.toml";
pub const IDS_FILE: &str = "march.ids.toml";
pub const LOCK_FILE: &str = "march.lock";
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
    /// Resolved libraries, sorted by (name, version). Their `.march` files
    /// are in `sources` with `Origin::Library`.
    pub libraries: Vec<ResolvedLibrary>,
    /// `march.lock` matching `libraries`.
    pub lock: Lockfile,
    /// `lock` differs from the `march.lock` on disk (build writes it).
    pub lock_changed: bool,
}

#[derive(Debug, Clone, Default)]
pub struct LoadOptions {
    /// Cache for git libraries; `None` → [`default_cache_dir`].
    pub cache_dir: Option<PathBuf>,
    /// Never clone or fetch: git libraries must already be in the cache
    /// (the language server must not wait for the network).
    pub offline: bool,
}

/// The nearest folder at or above `start` holding a `mod.toml`.
pub fn find_root(start: &Path) -> Result<PathBuf, BuildError> {
    let start = dunce::canonicalize(start).map_err(BuildError::io(start))?;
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
    pub fn load(root: &Path, opts: &LoadOptions) -> Result<(Project, Vec<Diagnostic>), BuildError> {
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

        let ids =
            load_toml_file(root, IDS_FILE, &mut sources, IdRegistry::load)?.unwrap_or_default();
        let old_lock =
            load_toml_file(root, LOCK_FILE, &mut sources, Lockfile::parse)?.unwrap_or_default();

        let src = root.join("src");
        for rel in march_files(&src)? {
            let path = src.join(&rel);
            let text = read_text(&path)?;
            sources.add(format!("src/{}", slash(&rel)), path, text, Origin::Own);
        }

        let (libraries, lock) = if manifest.libraries.is_empty() {
            (Vec::new(), Lockfile::default())
        } else {
            let resolve_opts = ResolveOptions {
                cache_dir: opts.cache_dir.clone().unwrap_or_else(default_cache_dir),
                offline: opts.offline,
            };
            match resolve_libraries(root, &manifest.libraries, &text, &old_lock, &resolve_opts) {
                Ok(r) => (r.libraries, r.lock),
                Err(diagnostics) => {
                    return Err(BuildError::Diagnostics {
                        sources,
                        diagnostics,
                    });
                }
            }
        };
        for lib in &libraries {
            let src = lib.root.join("src");
            for rel in march_files(&src)? {
                let path = src.join(&rel);
                let text = read_text(&path)?;
                let origin = Origin::Library {
                    name: lib.name.clone(),
                    version: lib.version.clone(),
                };
                sources.add(
                    format!("{}/src/{}", lib.display_root, slash(&rel)),
                    path,
                    text,
                    origin,
                );
            }
        }

        register_project_files(root, &mut sources)?;

        Ok((
            Project {
                root: root.to_owned(),
                manifest,
                sources,
                ids,
                libraries,
                lock_changed: lock != old_lock,
                lock,
            },
            Vec::new(),
        ))
    }
}

impl Project {
    /// Registers the game pack's `lib/*.march` files (sorted by name) in
    /// `sources` with [`Origin::PackLib`], so diagnostics in them render
    /// with their path (`<pack>/lib/<file>`). Returns their ids in that
    /// order; files already registered keep their ids. Unreadable files are
    /// skipped (the compiler reports them).
    pub fn register_pack_lib(&mut self, pack: &dyn march_gamepack::GamePack) -> Vec<FileId> {
        let mut paths: Vec<PathBuf> = fs::read_dir(pack.lib_dir())
            .map(|rd| {
                rd.filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.extension().is_some_and(|e| e == SOURCE_EXT))
                    .collect()
            })
            .unwrap_or_default();
        paths.sort();
        let mut ids = Vec::new();
        for path in paths {
            if let Some(id) = self.sources.find_path(&path) {
                ids.push(id);
                continue;
            }
            let Ok(text) = read_text(&path) else {
                continue;
            };
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let display = format!("{}/lib/{name}", pack.id());
            let origin = Origin::PackLib {
                pack: pack.id().to_owned(),
            };
            ids.push(self.sources.add(display, path, text, origin));
        }
        ids
    }
}

/// Registers asset images and the translation table in `sources` so
/// diagnostics can point at them: every file below `icons/` and `flags/`
/// (no text; images are read by the build) and `loc/translations.csv`.
fn register_project_files(root: &Path, sources: &mut SourceDb) -> Result<(), BuildError> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), BuildError> {
        for entry in fs::read_dir(dir).map_err(BuildError::io(dir))? {
            let path = entry.map_err(BuildError::io(dir))?.path();
            if path.is_dir() {
                walk(&path, out)?;
            } else {
                out.push(path);
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    for dir in [crate::assets::ICONS_DIR, crate::assets::FLAGS_DIR] {
        let dir = root.join(dir);
        if dir.is_dir() {
            walk(&dir, &mut files)?;
        }
    }
    files.sort();
    for path in files {
        let display = slash(path.strip_prefix(root).expect("below root"));
        sources.add(display, path, String::new(), Origin::Manifest);
    }
    let csv = root.join(crate::loc::TRANSLATIONS_FILE);
    if csv.is_file() {
        let bytes = fs::read(&csv).map_err(BuildError::io(&csv))?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        sources.add(crate::loc::TRANSLATIONS_FILE, csv, text, Origin::Manifest);
    }
    Ok(())
}

/// Parses `root/name` if it exists. A parse error becomes E0901 pointing
/// into the file (which is added to `sources` for rendering).
fn load_toml_file<T>(
    root: &Path,
    name: &str,
    sources: &mut SourceDb,
    parse: impl FnOnce(&str) -> Result<T, toml::de::Error>,
) -> Result<Option<T>, BuildError> {
    let path = root.join(name);
    if !path.is_file() {
        return Ok(None);
    }
    let text = read_text(&path)?;
    match parse(&text) {
        Ok(v) => Ok(Some(v)),
        Err(e) => {
            let file = sources.add(name, path, text, Origin::Manifest);
            let diagnostics = vec![Diagnostic::error(
                codes::INVALID_PROJECT_FILE,
                format!("invalid {name}: {}", e.message()),
                toml_error_span(file, &e),
            )];
            Err(BuildError::Diagnostics {
                sources: std::mem::take(sources),
                diagnostics,
            })
        }
    }
}
