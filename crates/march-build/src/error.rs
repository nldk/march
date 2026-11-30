//! Failures that stop a command. Problems in the user's project are
//! diagnostics (`BuildError::Diagnostics`); the rest are I/O and tool errors.

use crate::source::SourceDb;
use march_diagnostics::Diagnostic;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("no mod.toml in {} or any parent folder", .0.display())]
    NoManifest(PathBuf),
    #[error("{} exists and is not empty; refusing to overwrite it", .0.display())]
    NotEmpty(PathBuf),
    #[error("{0}")]
    Invalid(String),
    /// The project has errors; render them with `render::render_all`.
    #[error("the project has errors")]
    Diagnostics {
        sources: SourceDb,
        diagnostics: Vec<Diagnostic>,
    },
}

impl BuildError {
    pub fn io(path: &Path) -> impl FnOnce(std::io::Error) -> BuildError + '_ {
        move |source| BuildError::Io {
            path: path.to_owned(),
            source,
        }
    }
}
