//! Translations (spec §10): the translation table `loc/translations.csv`
//! (format: `march_assets::loc_csv`), turned into one localisation file per
//! language by the build, and maintained by `march loc export / import /
//! report`. The default-language text comes from the compiler
//! (`CompileResult::loc`).

use crate::build::has_errors;
use crate::compiler::GeneratedFile;
use crate::error::BuildError;
use crate::project::Project;
use crate::source::{Origin, SourceDb, manifest_span};
use march_assets::loc::{self as loc_ops, Fallback, TranslationReport, to_loc_files};
use march_assets::loc_csv::{LocTable, read_csv, write_csv};
use march_diagnostics::{Diagnostic, FileId, Span};
use march_gamepack::{GamePack, OutputKind};
use march_pdx::LocFile;
use std::fs;
use std::path::{Path, PathBuf};

/// The project's translation table, relative to the project root.
pub const TRANSLATIONS_FILE: &str = "loc/translations.csv";

/// Result of a `march loc` operation.
#[derive(Debug, Clone)]
pub struct LocOutcome {
    /// The project's sources plus any file read from outside it, for
    /// rendering `diagnostics`.
    pub sources: SourceDb,
    /// Warnings (CSV problems that are not errors; W1003–W1005 for reports).
    pub diagnostics: Vec<Diagnostic>,
    /// The table file written (export, import) or read (report).
    pub path: PathBuf,
    /// The table after the operation.
    pub table: LocTable,
    /// `report` only.
    pub report: Option<TranslationReport>,
}

fn table_path(project: &Project) -> PathBuf {
    project.root.join(TRANSLATIONS_FILE)
}

/// Reads a CSV registered in `sources` (or adds it). `None` if missing.
/// Errors in the file → `BuildError::Diagnostics`.
fn read_table(
    path: &Path,
    display: &str,
    sources: &mut SourceDb,
    warnings: &mut Vec<Diagnostic>,
) -> Result<Option<LocTable>, BuildError> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(BuildError::Io {
                path: path.to_owned(),
                source: e,
            });
        }
    };
    let file = sources.find_path(path).unwrap_or_else(|| {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        sources.add(display, path.to_owned(), text, Origin::Manifest)
    });
    let (table, diags) = read_csv(&bytes, file);
    if has_errors(&diags) {
        return Err(BuildError::Diagnostics {
            sources: std::mem::take(sources),
            diagnostics: diags,
        });
    }
    warnings.extend(diags);
    Ok(Some(table))
}

fn write_table(path: &Path, table: &LocTable) -> Result<(), BuildError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(BuildError::io(parent))?;
    }
    fs::write(path, write_csv(table)).map_err(BuildError::io(path))
}

/// `march loc export`: refreshes the table from `source` (keeping existing
/// translations, adding `[localisation] languages`) and writes it to `out`
/// (default: the project's table).
pub fn export(
    project: &Project,
    source: &LocFile,
    out: Option<&Path>,
) -> Result<LocOutcome, BuildError> {
    let mut sources = project.sources.clone();
    let mut diagnostics = Vec::new();
    let store = read_table(
        &table_path(project),
        TRANSLATIONS_FILE,
        &mut sources,
        &mut diagnostics,
    )?;
    let table = loc_ops::export(
        source,
        store.as_ref(),
        &project.manifest.localisation.languages,
    );
    let path = out.map_or_else(|| table_path(project), Path::to_owned);
    write_table(&path, &table)?;
    Ok(LocOutcome {
        sources,
        diagnostics,
        path,
        table,
        report: None,
    })
}

/// `march loc import <csv>`: merges a table returned by a translator into
/// the project's table.
pub fn import(project: &Project, incoming: &Path) -> Result<LocOutcome, BuildError> {
    let mut sources = project.sources.clone();
    let mut diagnostics = Vec::new();
    let display = incoming.to_string_lossy().replace('\\', "/");
    let Some(incoming_table) = read_table(incoming, &display, &mut sources, &mut diagnostics)?
    else {
        return Err(BuildError::Io {
            path: incoming.to_owned(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "file not found"),
        });
    };
    let path = table_path(project);
    let store = read_table(&path, TRANSLATIONS_FILE, &mut sources, &mut diagnostics)?;
    let table = loc_ops::import(store.as_ref(), &incoming_table);
    write_table(&path, &table)?;
    Ok(LocOutcome {
        sources,
        diagnostics,
        path,
        table,
        report: None,
    })
}

/// `march loc report`: missing, stale and obsolete translations per
/// language (W1003–W1005 in `diagnostics`), against `source`.
pub fn report(project: &Project, source: &LocFile) -> Result<LocOutcome, BuildError> {
    let mut sources = project.sources.clone();
    let mut diagnostics = Vec::new();
    let path = table_path(project);
    let table =
        read_table(&path, TRANSLATIONS_FILE, &mut sources, &mut diagnostics)?.unwrap_or_default();
    let report = loc_ops::report(&table, source, &project.manifest.localisation.languages);
    let span = sources
        .find_path(&path)
        .map_or(manifest_span(), |f| Span::new(f, 0, 0));
    diagnostics.extend(report.to_diagnostics(span));
    Ok(LocOutcome {
        sources,
        diagnostics,
        path,
        table,
        report: Some(report),
    })
}

/// Reads a Paradox localisation file (`l_<language>:` + entries) as the
/// default-language source text, e.g. when the compiler is not available.
/// Malformed lines (E1305) or a missing header are errors.
pub fn read_source(project: &Project, path: &Path) -> Result<LocFile, BuildError> {
    let bytes = fs::read(path).map_err(BuildError::io(path))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let mut sources = project.sources.clone();
    let display = path.to_string_lossy().replace('\\', "/");
    let file = sources.add(display, path.to_owned(), text.clone(), Origin::Manifest);
    let (language, entries, mut diags) = march_pdx::reader::read_loc(&text, file);
    let language = match language {
        Some(language) if !has_errors(&diags) => language,
        language => {
            if language.is_none() {
                diags.push(Diagnostic::error(
                    "E1305",
                    "localisation file has no `l_<language>:` header",
                    Span::new(file, 0, 0),
                ));
            }
            return Err(BuildError::Diagnostics {
                sources,
                diagnostics: diags,
            });
        }
    };
    Ok(LocFile { language, entries })
}

/// For the build: one localisation file per language of the project's
/// table (untranslated texts fall back to the source text), at the pack's
/// [`OutputKind::Localisation`] path. Nothing without a table; CSV errors
/// are returned as diagnostics (pointing into the registered table file).
pub(crate) fn translated_files(
    project: &Project,
    pack: &dyn GamePack,
    source: &LocFile,
) -> Result<(Vec<GeneratedFile>, Vec<Diagnostic>), BuildError> {
    let path = table_path(project);
    let Ok(bytes) = fs::read(&path) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let file = project.sources.find_path(&path).unwrap_or(FileId(0));
    let (table, diags) = read_csv(&bytes, file);
    if has_errors(&diags) {
        return Ok((Vec::new(), diags));
    }
    let mod_id = &project.manifest.r#mod.id;
    let files = to_loc_files(&table, source, Fallback::Source)
        .into_iter()
        .map(|loc| GeneratedFile {
            path: pack.output_path(
                &OutputKind::Localisation {
                    language: loc.language.clone(),
                },
                mod_id,
            ),
            bytes: march_pdx::write_loc(&loc),
        })
        .collect();
    Ok((files, diags))
}
