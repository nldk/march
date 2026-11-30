//! Known sprite names (for W1106): read from sprite definition files of the
//! game install, other mods and our own output. Sprites built from the
//! project's icons are `march_assets::icons::IconOutput::icons[*].sprites`.

use march_diagnostics::FileId;
use march_gamepack::checks::SpriteRule;
use march_pdx::reader::read_script;
use march_pdx::{PdxNode, PdxValue};
use std::collections::BTreeSet;
use std::path::Path;

/// The `name` of every block inside a top-level `container` block (key
/// compared case-insensitively), in file order.
pub fn sprites_in_gfx(nodes: &[PdxNode], container: &str) -> Vec<String> {
    let mut out = Vec::new();
    for top in nodes {
        let PdxValue::Block(defs) = &top.value else {
            continue;
        };
        if !top.key.eq_ignore_ascii_case(container) {
            continue;
        }
        for def in defs {
            let PdxValue::Block(fields) = &def.value else {
                continue;
            };
            let name = fields.iter().find_map(|f| match &f.value {
                PdxValue::Ident(s) | PdxValue::Str(s) if f.key.eq_ignore_ascii_case("name") => {
                    Some(s.clone())
                }
                _ => None,
            });
            out.extend(name);
        }
    }
    out
}

/// Sprites defined in `files` (path relative to a mod root, content) that
/// lie in one of the rule's folders. Reader errors are ignored: whatever
/// could be read counts.
pub fn sprites_in_files<'a>(
    files: impl IntoIterator<Item = (&'a str, &'a [u8])>,
    rule: &SpriteRule,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (path, bytes) in files {
        let in_dir = rule.dirs.iter().any(|d| {
            path.strip_prefix(d.as_str())
                .is_some_and(|r| r.starts_with('/'))
        });
        let ext = format!(".{}", rule.extension);
        if in_dir && path.to_ascii_lowercase().ends_with(&ext) {
            let (nodes, _) = read_script(&String::from_utf8_lossy(bytes), FileId(0));
            out.extend(sprites_in_gfx(&nodes, &rule.container));
        }
    }
    out
}

/// Sprites defined below `root` (a game install or mod folder) in the
/// rule's folders (recursively). Unreadable files are skipped.
pub fn scan_sprites(root: &Path, rule: &SpriteRule) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for dir in &rule.dirs {
        let mut files = Vec::new();
        crate::fs::walk(&root.join(dir), &mut files);
        for path in files {
            let ext_ok = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(rule.extension.as_str()));
            if let (true, Ok(bytes)) = (ext_ok, std::fs::read(&path)) {
                let (nodes, _) = read_script(&String::from_utf8_lossy(&bytes), FileId(0));
                out.extend(sprites_in_gfx(&nodes, &rule.container));
            }
        }
    }
    out
}
