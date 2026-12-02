//! Changes on top of the game's own files (`CompileResult::patches`):
//! Studio part 4 starting positions and `extend <construct>` changes to the
//! game's objects. For each [`FilePatch`] the build finds the game file
//! ([`PatchTarget`]: with the pack's [`StartData`], by key in a game folder,
//! or by path), takes it as it stands after the variant's `[mods]`
//! ([`game_file_layers`], [`game_folder_layers`]), applies the steps with
//! `march_pdx::patch` and returns the whole file, to be written under the
//! same path so it replaces the game's. All patches that resolve to one file
//! are applied to one parse of it, in declaration order, and the file is
//! written once.
//!
//! The output starts with a comment naming the game version it was patched
//! from, so a rebuild after a game update is visibly a re-patch.

use crate::build::CheckEnv;
use crate::codes;
use crate::mods::{game_file_layers, game_folder_layers};
use march_diagnostics::Span;
use march_diagnostics::{Diagnostic, FileId};
use march_gamepack::GamePack;
use march_gamepack::start::{Date, DlcSet, NoDlc, StartData};
use march_ir::ir::{FilePatch, PatchTarget};
use march_pdx::patch::{CondEval, PatchNote, PatchOp, apply, drop_later_resets};
use march_pdx::{PdxNode, PdxValue, write_script};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const BOM: &str = "\u{feff}";

/// The patched files (forward-slash paths relative to the mod folder) and
/// the diagnostics: E0909 without an install (or, for a country's or a
/// state's file, without the pack's start data), E0910 when the target
/// file (for a [`PatchTarget::Holder`]: the object) does not exist, W0904
/// for removing something the file does not have, W0905 for a
/// likely-mistaken owner change.
///
/// Every patch that resolves to the same file is applied, in the order of
/// `patches` (declaration order), to one parse of that file, which is
/// written once; files come out in the order of their first patch.
pub fn patched_files(
    patches: &[FilePatch],
    pack: &dyn GamePack,
    env: &CheckEnv,
) -> (Vec<(String, Vec<u8>)>, Vec<Diagnostic>) {
    let mut files = Vec::new();
    let mut diags = Vec::new();
    if patches.is_empty() {
        return (files, diags);
    }
    let Some(install) = &env.game_install else {
        for p in patches {
            diags.push(
                Diagnostic::error(
                    codes::SETUP_WITHOUT_INSTALL,
                    format!(
                        "{} changes the game's own file, so the build needs the game install, and none is configured",
                        what(&p.target)
                    ),
                    p.span,
                )
                .with_help(
                    "pass `--game-dir <folder>` or install the game where MARCH finds it; MARCH reads the file from there and writes it back with the changes",
                ),
            );
        }
        return (files, diags);
    };
    let start = pack.start_data(install);
    let version = pack
        .installed_version(install)
        .unwrap_or_else(|| "unknown".into());
    let mut finder = Finder {
        install,
        variant_mods: &env.variant_mods,
        folders: HashMap::new(),
    };
    // (relative path, file to read, its patches), in first-patch order.
    let mut groups: Vec<(String, PathBuf, Vec<&FilePatch>)> = Vec::new();
    for p in patches {
        let Some((rel, path)) = finder.resolve(p, start.as_deref(), pack, &mut diags) else {
            continue;
        };
        match groups.iter_mut().find(|g| g.0 == rel) {
            Some(g) => g.2.push(p),
            None => groups.push((rel, path, vec![p])),
        }
    }
    let ctx = FileCtx {
        start: start.as_deref(),
        version: &version,
        pack,
    };
    for (rel, path, group) in groups {
        if let Some(bytes) = patch_file(&rel, &path, &group, &ctx, &mut diags) {
            files.push((rel, bytes));
        }
    }
    (files, diags)
}

fn what(target: &PatchTarget) -> String {
    match target {
        PatchTarget::Country(tag) => format!("the setup of `{tag}`"),
        PatchTarget::State(id) => format!("the setup of state {id}"),
        PatchTarget::Holder { dir, path } => format!(
            "the change to `{}` ({dir})",
            path.last().map_or("", String::as_str)
        ),
        PatchTarget::File(file) => format!("the change to `{file}`"),
    }
}

/// Finds the file a [`FilePatch`] changes, as it stands after the
/// variant's mods. A game folder searched for a [`PatchTarget::Holder`] is
/// read once.
struct Finder<'e> {
    install: &'e Path,
    variant_mods: &'e [PathBuf],
    /// Game folder → its files (relative path, file, parsed top level).
    folders: HashMap<String, Vec<(String, PathBuf, Vec<PdxNode>)>>,
}

impl Finder<'_> {
    /// "the game" / "the game and this variant's mods" (`has`/`have`).
    fn who(&self) -> (&'static str, &'static str) {
        if self.variant_mods.is_empty() {
            ("the game", "has")
        } else {
            ("the game and this variant's mods", "have")
        }
    }

    /// (path relative to the game folder with `/`, file to read), or
    /// `None` after reporting E0909 / E0910.
    fn resolve(
        &mut self,
        p: &FilePatch,
        start: Option<&dyn StartData>,
        pack: &dyn GamePack,
        diags: &mut Vec<Diagnostic>,
    ) -> Option<(String, PathBuf)> {
        let (who, has) = self.who();
        let rel = match &p.target {
            PatchTarget::Holder { dir, path } => {
                let found = self
                    .folder(dir)
                    .iter()
                    .find(|(_, _, nodes)| has_path(nodes, path))
                    .map(|(rel, file, _)| (rel.clone(), file.clone()));
                if found.is_none() {
                    let key = path.last().map_or("", String::as_str);
                    diags.push(
                        Diagnostic::error(
                            codes::SETUP_TARGET_MISSING,
                            format!("{who} {has} no `{key}` to change in {dir}"),
                            p.span,
                        )
                        .with_help(
                            "`extend` changes an object the game already has: check the name, or declare a new one without `extend`",
                        ),
                    );
                }
                return found;
            }
            PatchTarget::File(file) => PathBuf::from(file),
            PatchTarget::Country(_) | PatchTarget::State(_) => {
                let Some(start) = start else {
                    diags.push(Diagnostic::error(
                        codes::SETUP_WITHOUT_INSTALL,
                        format!(
                            "the game pack `{}` cannot read the game's starting positions",
                            pack.id()
                        ),
                        p.span,
                    ));
                    return None;
                };
                let rel = match &p.target {
                    PatchTarget::Country(tag) => start.country_file(tag),
                    PatchTarget::State(id) => start.state_file(*id),
                    _ => None,
                };
                match rel {
                    Some(rel) => rel,
                    None => {
                        missing_setup_file(p, who, has, diags);
                        return None;
                    }
                }
            }
        };
        let Some(file) = game_file_layers(self.install, self.variant_mods, &rel) else {
            match &p.target {
                PatchTarget::File(name) => diags.push(
                    Diagnostic::error(
                        codes::SETUP_TARGET_MISSING,
                        format!("{who} {has} no `{name}` to change"),
                        p.span,
                    )
                    .with_help("the game pack names a file this version of the game does not have"),
                ),
                _ => missing_setup_file(p, who, has, diags),
            }
            return None;
        };
        Some((rel.to_string_lossy().replace('\\', "/"), file))
    }

    fn folder(&mut self, dir: &str) -> &[(String, PathBuf, Vec<PdxNode>)] {
        let (install, mods) = (self.install, self.variant_mods);
        self.folders.entry(dir.to_owned()).or_insert_with(|| {
            game_folder_layers(install, mods, dir)
                .into_iter()
                .filter_map(|(rel, file)| {
                    let (text, _) = read_game_text(&file)?;
                    let (nodes, _) = march_pdx::reader::read_script(&text, FileId(0));
                    Some((rel, file, nodes))
                })
                .collect()
        })
    }
}

/// E0910 for a country's or a state's file.
fn missing_setup_file(p: &FilePatch, who: &str, has: &str, diags: &mut Vec<Diagnostic>) {
    diags.push(
        Diagnostic::error(
            codes::SETUP_TARGET_MISSING,
            format!("{} has no file to change: {who} {has} none", what(&p.target)),
            p.span,
        )
        .with_help(
            "a setup changes an existing country or state; new countries and states are not supported yet",
        ),
    );
}

/// Whether `nodes` (a file's top level) holds a block at `path`: its first
/// key at top level, each next one inside a block of the previous (keys
/// compare case-insensitively; a repeated key counts if any of its blocks
/// has the rest).
fn has_path(nodes: &[PdxNode], path: &[String]) -> bool {
    let Some((first, rest)) = path.split_first() else {
        return true;
    };
    nodes.iter().any(|n| {
        n.key.eq_ignore_ascii_case(first)
            && match &n.value {
                PdxValue::Block(inner) => has_path(inner, rest),
                _ => rest.is_empty(),
            }
    })
}

/// Reads a game file as text (UTF-8, else Latin-1), without a BOM; `true`
/// when it had one.
fn read_game_text(path: &Path) -> Option<(String, bool)> {
    let bytes = std::fs::read(path).ok()?;
    let text = match String::from_utf8(bytes) {
        Ok(t) => t,
        Err(e) => e.into_bytes().iter().map(|&b| b as char).collect(),
    };
    Some(match text.strip_prefix(BOM) {
        Some(rest) => (rest.to_owned(), true),
        None => (text, false),
    })
}

/// The block at `within` (keys from the top), created at the end when
/// missing. Where a key repeats (two top-level `technologies = { … }`),
/// the block that holds the rest of the path is taken, else the first.
fn subtree<'a>(nodes: &'a mut Vec<PdxNode>, within: &[String]) -> &'a mut Vec<PdxNode> {
    let Some((first, rest)) = within.split_first() else {
        return nodes;
    };
    let is_block =
        |n: &PdxNode| n.key.eq_ignore_ascii_case(first) && matches!(n.value, PdxValue::Block(_));
    let holds_rest = |n: &PdxNode| match &n.value {
        PdxValue::Block(inner) => has_path(inner, rest),
        _ => false,
    };
    let at = nodes
        .iter()
        .position(|n| is_block(n) && holds_rest(n))
        .or_else(|| nodes.iter().position(is_block));
    let i = match at {
        Some(i) => i,
        None => {
            nodes.push(PdxNode::new(first.clone(), PdxValue::Block(Vec::new())));
            nodes.len() - 1
        }
    };
    match &mut nodes[i].value {
        PdxValue::Block(inner) => subtree(inner, rest),
        _ => unreachable!("checked above"),
    }
}

/// Applies `patch`'s steps to a parsed game file, as the build does: each
/// step's op on the block at its `within` (created when missing), then
/// `drop_later_resets` of its `carry` paths from its `carry_from` (the
/// start when `None`). Returns the notes of `RemoveItem` ops that removed
/// nothing, with the step's span.
pub fn apply_file_patch(
    nodes: &mut Vec<PdxNode>,
    patch: &FilePatch,
    cond: &dyn CondEval,
) -> Vec<(Span, PatchNote)> {
    let mut out = Vec::new();
    for step in &patch.steps {
        let scope = subtree(nodes, &step.within);
        let notes = apply(scope, std::slice::from_ref(&step.op), cond);
        if matches!(step.op, PatchOp::RemoveItem { .. }) {
            out.extend(notes.into_iter().map(|n| (step.span, n)));
        }
        let from = step.carry_from.as_deref().unwrap_or("1.1.1");
        for c in &step.carry {
            drop_later_resets(scope, c, from);
        }
    }
    out
}

/// What patching a file needs besides the file and its patches.
struct FileCtx<'a> {
    start: Option<&'a dyn StartData>,
    version: &'a str,
    pack: &'a dyn GamePack,
}

/// Reads the game file `path` (`rel` in the game folder), applies every
/// patch of `group` in order and writes the result.
fn patch_file(
    rel: &str,
    path: &Path,
    group: &[&FilePatch],
    ctx: &FileCtx<'_>,
    diags: &mut Vec<Diagnostic>,
) -> Option<Vec<u8>> {
    let Some((text, bom)) = read_game_text(path) else {
        for p in group {
            diags.push(Diagnostic::error(
                codes::SETUP_TARGET_MISSING,
                format!("cannot read `{}`", path.display()),
                p.span,
            ));
        }
        return None;
    };
    let (mut nodes, _) = march_pdx::reader::read_script_verbatim(&text, FileId(0));
    let cond: Box<dyn CondEval + '_> = match ctx.start {
        Some(start) => start.conditions(None),
        None => Box::new(NoDlc),
    };
    for p in group {
        let before = nodes.clone();
        for (span, n) in apply_file_patch(&mut nodes, p, &*cond) {
            diags.push(Diagnostic::warning(
                codes::SETUP_REMOVES_NOTHING,
                format!("{} (`{rel}`), so `-=` changes nothing", n.message),
                span,
            ));
        }
        if let (PatchTarget::State(id), Some(start)) = (&p.target, ctx.start) {
            owner_core_warning(*id, start, &before, &nodes, p, diags);
        }
    }
    let mut out = String::new();
    if bom {
        out.push_str(BOM);
    }
    out.push_str(&format!(
        "# Patched by MARCH from the {} game file `{rel}`, game version {}.\n# Rebuild after a game update to patch the new version.\n",
        ctx.pack.id(),
        ctx.version
    ));
    out.push_str(&write_script(&nodes));
    Some(out.into_bytes())
}

/// W0905: the owner changed, the new owner has no core on the state, and
/// the state was a core of the previous owner (likely a mistake; never an
/// error).
fn owner_core_warning(
    id: u32,
    start: &dyn StartData,
    before: &[PdxNode],
    after: &[PdxNode],
    p: &FilePatch,
    diags: &mut Vec<Diagnostic>,
) {
    let at = start
        .bookmarks()
        .first()
        .map(|b| b.date)
        .unwrap_or(Date(1, 1, 1));
    let dlc = DlcSet::all(&start.dlcs());
    let old = start.read_state(before, at, &dlc);
    let new = start.read_state(after, at, &dlc);
    let (Some(old_owner), Some(new_owner)) = (&old.owner, &new.owner) else {
        return;
    };
    if old_owner != new_owner && old.cores.contains(old_owner) && !new.cores.contains(new_owner) {
        diags.push(
            Diagnostic::warning(
                codes::SETUP_OWNER_WITHOUT_CORE,
                format!(
                    "state {id} goes to `{new_owner}`, which has no core on it, while it was a core of `{old_owner}`"
                ),
                p.span,
            )
            .with_help(format!("add `cores += [{new_owner}]` if `{new_owner}` should own it as a core state")),
        );
    }
}
