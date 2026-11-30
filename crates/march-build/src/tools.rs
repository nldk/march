//! Seams for tools other tracks provide: the formatter (`march fmt`, track A)
//! and the language server (`march lsp`, track H). The CLI holds an
//! `Option<&dyn …>` for each; plugging one in is a one-line change there.

use crate::error::BuildError;
use crate::project::Project;
use crate::source::Origin;
use march_diagnostics::{Diagnostic, FileId};
use std::fs;
use std::path::PathBuf;

/// Formats one `.march` file.
pub trait Formatter {
    /// The formatted text, or diagnostics (e.g. a syntax error) for `file`.
    fn format(&self, file: FileId, source: &str) -> Result<String, Vec<Diagnostic>>;
}

/// Runs the language server on stdin/stdout until the client exits.
pub trait LanguageServer {
    fn run(&self) -> Result<(), String>;
}

#[derive(Debug, Clone, Default)]
pub struct FmtReport {
    /// Files whose formatting changed (written unless `check`).
    pub changed: Vec<PathBuf>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Formats the project's own `.march` files (never library files). With
/// `check`, only reports what would change.
pub fn run_fmt(
    project: &Project,
    formatter: &dyn Formatter,
    check: bool,
) -> Result<FmtReport, BuildError> {
    let mut report = FmtReport::default();
    for file in project
        .sources
        .march_files()
        .filter(|f| f.origin == Origin::Own)
    {
        match formatter.format(file.id, &file.text) {
            Err(diags) => report.diagnostics.extend(diags),
            Ok(text) if text != file.text => {
                if !check {
                    fs::write(&file.path, text).map_err(BuildError::io(&file.path))?;
                }
                report.changed.push(file.path.clone());
            }
            Ok(_) => {}
        }
    }
    Ok(report)
}
