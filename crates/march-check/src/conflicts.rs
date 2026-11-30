//! Mod conflict checker (spec §9): this mod's generated files against other
//! installed or declared mods and the base game. Third-party files are read
//! tolerantly (lossy UTF-8); files with reader errors are skipped (W1114 for
//! mods, silently for the base game).

use crate::UNLOCATED;
use crate::codes::*;
use crate::fs::{files_in, rel, walk};
use march_diagnostics::{Diagnostic, FileId};
use march_gamepack::checks::{CheckRules, IdRule};
use march_pdx::reader::{read_loc, read_script};
use march_pdx::{PdxNode, PdxValue};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// Another mod: its folder and the base-game folders it replaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherMod {
    pub name: String,
    pub root: PathBuf,
    pub replace_paths: Vec<String>,
}

/// The parts of a Paradox `.mod` descriptor the checker needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Descriptor {
    pub name: Option<String>,
    pub path: Option<String>,
    pub replace_paths: Vec<String>,
}

fn value_text(v: &PdxValue) -> Option<String> {
    match v {
        PdxValue::Ident(s) | PdxValue::Str(s) => Some(s.clone()),
        PdxValue::Int(i) => Some(i.to_string()),
        PdxValue::Fixed(f) => Some(f.to_string()),
        _ => None,
    }
}

fn trim_dir(p: &str) -> String {
    p.replace('\\', "/").trim_matches('/').to_owned()
}

pub fn read_descriptor(text: &str) -> Descriptor {
    let (nodes, _) = read_script(text, FileId(0));
    let mut d = Descriptor::default();
    for n in nodes {
        let value = value_text(&n.value);
        match n.key.as_str() {
            "name" => d.name = d.name.or(value),
            "path" => d.path = d.path.or(value),
            "replace_path" => {
                let Some(v) = value.map(|v| trim_dir(&v)) else {
                    continue;
                };
                if !d.replace_paths.contains(&v) {
                    d.replace_paths.push(v);
                }
            }
            _ => {}
        }
    }
    d
}

fn read_lossy(path: &Path) -> Option<String> {
    std::fs::read(path)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Mods listed by the launcher's `*.mod` files in the user mod folder
/// `mod_dir`, with the descriptor each came from. A relative `path` is
/// relative to the parent of `mod_dir`. Archives and missing folders are
/// skipped. `replace_path`s come from the `.mod` file and the mod's own
/// `descriptor.mod`.
pub fn installed_mods(mod_dir: &Path) -> Vec<(PathBuf, OtherMod)> {
    let base = mod_dir.parent().unwrap_or(mod_dir);
    let mut out = Vec::new();
    for file in files_in(mod_dir, "mod") {
        let Some(text) = read_lossy(&file) else {
            continue;
        };
        let d = read_descriptor(&text);
        let Some(path) = &d.path else { continue };
        let path = PathBuf::from(path);
        let root = if path.is_absolute() {
            path
        } else {
            base.join(path)
        };
        if !root.is_dir() {
            continue;
        }
        let mut replace_paths = d.replace_paths.clone();
        if let Some(inner) = read_lossy(&root.join("descriptor.mod")) {
            for rp in read_descriptor(&inner).replace_paths {
                if !replace_paths.contains(&rp) {
                    replace_paths.push(rp);
                }
            }
        }
        let name = d.name.clone().unwrap_or_else(|| {
            file.file_stem()
                .map_or(String::new(), |s| s.to_string_lossy().into_owned())
        });
        out.push((
            file,
            OtherMod {
                name,
                root,
                replace_paths,
            },
        ));
    }
    out
}

/// Every file below `root`, keyed by forward-slash relative path.
pub fn read_mod_files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut paths = Vec::new();
    walk(root, &mut paths);
    paths
        .into_iter()
        .filter_map(|p| Some((rel(root, &p), std::fs::read(&p).ok()?)))
        .collect()
}

/// What to compare.
pub struct ConflictInput<'a> {
    /// This mod's files (relative path → content), e.g. the build output.
    pub files: &'a BTreeMap<String, Vec<u8>>,
    /// Base-game folders not loaded with this mod (its own `replace_path`s
    /// and those of mods always loaded with it).
    pub replace_paths: &'a [String],
    pub others: &'a [OtherMod],
    /// The game install, for IDs and keys this mod redefines.
    pub base_game: Option<&'a Path>,
}

fn pattern_matches(pattern: &str, key: &str) -> bool {
    pattern == "*" || pattern.split('|').any(|p| p == key)
}

/// IDs a file defines under `rule`.
fn ids_in(nodes: &[PdxNode], rule: &IdRule) -> Vec<String> {
    fn walk(nodes: &[PdxNode], path: &[String], field: Option<&str>, out: &mut Vec<String>) {
        let Some((first, rest)) = path.split_first() else {
            return;
        };
        for n in nodes {
            let PdxValue::Block(inner) = &n.value else {
                continue;
            };
            if n.key.is_empty() || !pattern_matches(first, &n.key) {
                continue;
            }
            if !rest.is_empty() {
                walk(inner, rest, field, out);
            } else if let Some(field) = field {
                out.extend(
                    inner
                        .iter()
                        .find(|f| f.key == field)
                        .and_then(|f| value_text(&f.value)),
                );
            } else {
                out.push(n.key.clone());
            }
        }
    }
    let mut out = Vec::new();
    walk(nodes, &rule.path, rule.field.as_deref(), &mut out);
    out
}

fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

fn has_ext(path: &str, ext: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, e)| e.eq_ignore_ascii_case(ext))
}

/// Where a clashing definition comes from.
#[derive(Clone, Copy)]
enum Source<'a> {
    Mod(&'a OtherMod),
    Base,
}

impl Source<'_> {
    fn describe(&self) -> String {
        match self {
            Source::Mod(m) => format!("mod `{}`", m.name),
            Source::Base => "the base game".to_owned(),
        }
    }
}

/// One definition of ours: kind (or language) + id (or key) → our file.
type Defs = BTreeMap<(String, String), String>;

struct Checker<'a> {
    input: &'a ConflictInput<'a>,
    rules: &'a CheckRules,
    our_ids: Defs,
    our_loc: Defs,
    languages: BTreeSet<String>,
    out: Vec<Diagnostic>,
}

/// Checks this mod against every other mod and the base game.
pub fn check_conflicts(input: &ConflictInput, rules: &CheckRules) -> Vec<Diagnostic> {
    let mut our_ids = Defs::new();
    for rule in &rules.ids {
        for (path, bytes) in input.files {
            if dir_of(path) == rule.dir && has_ext(path, &rule.extension) {
                let (nodes, _) = read_script(&String::from_utf8_lossy(bytes), FileId(0));
                for id in ids_in(&nodes, rule) {
                    our_ids
                        .entry((rule.kind.clone(), id))
                        .or_insert_with(|| path.clone());
                }
            }
        }
    }
    let mut our_loc = Defs::new();
    if let Some(loc_dir) = &rules.loc_dir {
        let prefix = format!("{}/", trim_dir(loc_dir));
        for (path, bytes) in input.files {
            if path.starts_with(&prefix) && has_ext(path, "yml") {
                let (lang, entries, _) = read_loc(&String::from_utf8_lossy(bytes), FileId(0));
                let Some(lang) = lang else { continue };
                for (key, _) in entries {
                    our_loc
                        .entry((lang.clone(), key))
                        .or_insert_with(|| path.clone());
                }
            }
        }
    }
    let languages = our_loc.keys().map(|(l, _)| l.clone()).collect();
    let mut c = Checker {
        input,
        rules,
        our_ids,
        our_loc,
        languages,
        out: Vec::new(),
    };
    for other in input.others {
        c.replaced_folders(other);
        c.same_files(other);
        c.definitions(&other.root, Source::Mod(other));
    }
    if let Some(game) = input.base_game {
        c.definitions(game, Source::Base);
    }
    c.out
}

impl Checker<'_> {
    /// W1113.
    fn replaced_folders(&mut self, other: &OtherMod) {
        let our_dirs: BTreeSet<&str> = self.input.files.keys().map(|p| dir_of(p)).collect();
        for rp in &other.replace_paths {
            if our_dirs.contains(rp.as_str()) {
                self.out.push(
                    Diagnostic::warning(
                        REPLACED_FOLDER,
                        format!(
                            "mod `{}` replaces the folder `{rp}` (replace_path), where this mod has files",
                            other.name
                        ),
                        UNLOCATED,
                    )
                    .with_help("if it loads after this mod, this mod's files in that folder are ignored"),
                );
            }
        }
    }

    /// W1110.
    fn same_files(&mut self, other: &OtherMod) {
        for path in self.input.files.keys() {
            if self.rules.ignore_files.contains(path) || !other.root.join(path).is_file() {
                continue;
            }
            self.out.push(
                Diagnostic::warning(
                    SAME_FILE,
                    format!("`{path}` is also written by mod `{}`", other.name),
                    UNLOCATED,
                )
                .with_help(
                    "the game uses only the copy of the mod loaded last; rename the file \
                     unless replacing it is intended",
                ),
            );
        }
    }

    /// Whether a file of `source` takes part: not one we override by path,
    /// and for the base game not in a replaced folder.
    fn loaded(&self, rel_path: &str, source: Source) -> bool {
        if self.input.files.contains_key(rel_path) {
            return false;
        }
        match source {
            Source::Mod(_) => true,
            Source::Base => !self
                .input
                .replace_paths
                .iter()
                .any(|rp| trim_dir(rp) == dir_of(rel_path)),
        }
    }

    /// Reads a third-party file; `None` (and W1114 for mods) when it has
    /// reader errors.
    fn read(&mut self, path: &Path, rel_path: &str, source: Source, loc: bool) -> Option<ReadFile> {
        let text = read_lossy(path)?;
        let (file, diags) = if loc {
            let (lang, entries, diags) = read_loc(&text, FileId(0));
            (ReadFile::Loc(lang, entries), diags)
        } else {
            let (nodes, diags) = read_script(&text, FileId(0));
            (ReadFile::Script(nodes), diags)
        };
        if let Some(first) = diags.first() {
            if let Source::Mod(m) = source {
                self.out.push(
                    Diagnostic::warning(
                        UNREADABLE_FILE,
                        format!(
                            "mod `{}`: `{rel_path}` could not be read ({}); skipped",
                            m.name, first.message
                        ),
                        UNLOCATED,
                    )
                    .with_help("conflicts with this file are not checked"),
                );
            }
            return None;
        }
        Some(file)
    }

    /// W1111 and W1112 for one mod or the base game.
    fn definitions(&mut self, root: &Path, source: Source) {
        let mut parsed: HashMap<PathBuf, Option<Vec<PdxNode>>> = HashMap::new();
        let rules = self.rules;
        for rule in &rules.ids {
            if !self.our_ids.keys().any(|(k, _)| *k == rule.kind) {
                continue;
            }
            for file in files_in(&root.join(&rule.dir), &rule.extension) {
                let rel_path = rel(root, &file);
                if !self.loaded(&rel_path, source) {
                    continue;
                }
                if !parsed.contains_key(&file) {
                    let nodes = match self.read(&file, &rel_path, source, false) {
                        Some(ReadFile::Script(nodes)) => Some(nodes),
                        _ => None,
                    };
                    parsed.insert(file.clone(), nodes);
                }
                let Some(nodes) = &parsed[&file] else {
                    continue;
                };
                for id in ids_in(nodes, rule) {
                    if let Some(ours) = self.our_ids.get(&(rule.kind.clone(), id.clone())) {
                        self.out.push(
                            Diagnostic::warning(
                                SAME_ID,
                                format!(
                                    "{} `{id}` is defined by this mod (`{ours}`) and by {} (`{rel_path}`)",
                                    rule.kind,
                                    source.describe()
                                ),
                                UNLOCATED,
                            )
                            .with_help(
                                "the game loads both definitions; rename one (or pin a different \
                                 name with @id)",
                            ),
                        );
                    }
                }
            }
        }
        self.loc_keys(root, source);
    }

    fn loc_keys(&mut self, root: &Path, source: Source) {
        let Some(loc_dir) = &self.rules.loc_dir else {
            return;
        };
        if self.languages.is_empty() {
            return;
        }
        let mut files = Vec::new();
        walk(&root.join(loc_dir), &mut files);
        for file in files {
            let name = file
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().to_lowercase());
            let ours = self
                .languages
                .iter()
                .any(|l| name.ends_with(&format!("l_{l}.yml")));
            let rel_path = rel(root, &file);
            if !ours || !self.loaded(&rel_path, source) {
                continue;
            }
            let Some(ReadFile::Loc(Some(lang), entries)) =
                self.read(&file, &rel_path, source, true)
            else {
                continue;
            };
            for (key, _) in entries {
                if let Some(ours) = self.our_loc.get(&(lang.clone(), key.clone())) {
                    self.out.push(
                        Diagnostic::warning(
                            SAME_LOC_KEY,
                            format!(
                                "localisation key `{key}` ({lang}) is defined by this mod (`{ours}`) and by {} (`{rel_path}`)",
                                source.describe()
                            ),
                            UNLOCATED,
                        )
                        .with_help("only one of the texts is shown; rename the key"),
                    );
                }
            }
        }
    }
}

enum ReadFile {
    Script(Vec<PdxNode>),
    Loc(Option<String>, Vec<(String, String)>),
}
