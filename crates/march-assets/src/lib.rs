//! Assets and localisation tooling (track F).

pub mod dds;

use march_diagnostics::FileId;
use march_pdx::PdxNode;

/// An image read from a project asset folder (`icons/`, `flags/`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceImage {
    /// Relative to the asset folder, `/`-separated: `focus/industry.png`.
    pub path: String,
    /// Used for diagnostic spans (`Span::new(file, 0, 0)`).
    pub file: FileId,
    pub bytes: Vec<u8>,
}

/// A binary output file, relative to the mod folder, `/`-separated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinaryFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// A Paradox script output file, relative to the mod folder, `/`-separated.
/// Write it with [`march_pdx::write_script`].
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptFile {
    pub path: String,
    pub nodes: Vec<PdxNode>,
}
