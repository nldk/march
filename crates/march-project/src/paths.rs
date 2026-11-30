//! Output layout, descriptor path values and source maps.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// `<project>/target/<variant>/<mod_id>/`.
pub fn output_dir(project_root: &Path, variant: &str, mod_id: &str) -> PathBuf {
    project_root.join("target").join(variant).join(mod_id)
}

/// Path string for a descriptor's `path="..."`: forward slashes on every OS.
pub fn descriptor_path_value(mod_dir: &str) -> String {
    mod_dir.replace('\\', "/")
}

/// `target/<variant>/<mod_id>.marchmap.json`: maps output lines to source spans.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceMap {
    pub entries: Vec<SourceMapEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceMapEntry {
    /// Relative to the mod output folder, forward slashes.
    pub out_file: String,
    /// 1-based.
    pub out_line: u32,
    /// Relative to the project root, forward slashes.
    pub src_file: String,
    /// Byte offsets.
    pub src_start: u32,
    pub src_end: u32,
}

impl SourceMap {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("source map serialises")
    }

    pub fn from_json(text: &str) -> Result<SourceMap, serde_json::Error> {
        serde_json::from_str(text)
    }
}
