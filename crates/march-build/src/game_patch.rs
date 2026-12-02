//! Changes on top of the game's own files (`CompileResult::patches`, Studio
//! part 4 starting positions): for each [`FilePatch`] the build finds the
//! game file with the pack's [`StartData`], takes it as it stands after the
//! variant's `[mods]` ([`game_file_layers`]), applies the steps with
//! `march_pdx::patch` and returns the whole file, to be written under the
//! same path so it replaces the game's.
//!
//! The output starts with a comment naming the game version it was patched
//! from, so a rebuild after a game update is visibly a re-patch.

use crate::build::CheckEnv;
use crate::codes;
use crate::mods::game_file_layers;
use march_diagnostics::Span;
use march_diagnostics::{Diagnostic, FileId};
use march_gamepack::GamePack;
use march_gamepack::start::{Date, DlcSet, StartData};
use march_ir::ir::{FilePatch, PatchTarget};
use march_pdx::patch::{CondEval, PatchNote, PatchOp, apply, drop_later_resets};
use march_pdx::{PdxNode, PdxValue, write_script};
use std::path::{Path, PathBuf};

const BOM: &str = "\u{feff}";

/// The patched files (forward-slash paths relative to the mod folder) and
/// the diagnostics: E0909 without an install or without the pack's start
/// data, E0910 when the target file does not exist, W0904 for removing
/// something the file does not have, W0905 for a likely-mistaken owner
/// change.
pub(crate) fn patched_files(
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
    let Some(start) = pack.start_data(install) else {
        for p in patches {
            diags.push(Diagnostic::error(
                codes::SETUP_WITHOUT_INSTALL,
                format!(
                    "the game pack `{}` cannot read the game's starting positions",
                    pack.id()
                ),
                p.span,
            ));
        }
        return (files, diags);
    };
    let version = pack
        .installed_version(install)
        .unwrap_or_else(|| "unknown".into());
    for p in patches {
        if let Some((rel, bytes)) = patch_one(
            p,
            &*start,
            install,
            &env.variant_mods,
            &version,
            pack,
            &mut diags,
        ) {
            files.push((rel, bytes));
        }
    }
    (files, diags)
}

fn what(target: &PatchTarget) -> String {
    match target {
        PatchTarget::Country(tag) => format!("the setup of `{tag}`"),
        PatchTarget::State(id) => format!("the setup of state {id}"),
    }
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
/// missing.
fn subtree<'a>(nodes: &'a mut Vec<PdxNode>, within: &[String]) -> &'a mut Vec<PdxNode> {
    let Some((first, rest)) = within.split_first() else {
        return nodes;
    };
    let at = nodes
        .iter()
        .position(|n| n.key.eq_ignore_ascii_case(first) && matches!(n.value, PdxValue::Block(_)));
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

fn patch_one(
    p: &FilePatch,
    start: &dyn StartData,
    install: &Path,
    variant_mods: &[PathBuf],
    version: &str,
    pack: &dyn GamePack,
    diags: &mut Vec<Diagnostic>,
) -> Option<(String, Vec<u8>)> {
    let rel = match &p.target {
        PatchTarget::Country(tag) => start.country_file(tag),
        PatchTarget::State(id) => start.state_file(*id),
    };
    let found = rel
        .as_ref()
        .and_then(|rel| Some((rel.clone(), game_file_layers(install, variant_mods, rel)?)));
    let Some((rel, path)) = found else {
        let wher = if variant_mods.is_empty() {
            "the game"
        } else {
            "the game or this variant's mods"
        };
        diags.push(
            Diagnostic::error(
                codes::SETUP_TARGET_MISSING,
                format!("{} has no file to change: {wher} has none", what(&p.target)),
                p.span,
            )
            .with_help("a setup changes an existing country or state; new countries and states are not supported yet"),
        );
        return None;
    };
    let shown = rel.to_string_lossy().replace('\\', "/");
    let Some((text, bom)) = read_game_text(&path) else {
        diags.push(Diagnostic::error(
            codes::SETUP_TARGET_MISSING,
            format!("cannot read `{}`", path.display()),
            p.span,
        ));
        return None;
    };
    let (mut nodes, _) = march_pdx::reader::read_script_verbatim(&text, FileId(0));
    let before = nodes.clone();
    let cond = start.conditions(None);
    for (span, n) in apply_file_patch(&mut nodes, p, &*cond) {
        diags.push(Diagnostic::warning(
            codes::SETUP_REMOVES_NOTHING,
            format!("{} (`{shown}`), so `-=` changes nothing", n.message),
            span,
        ));
    }
    if let PatchTarget::State(id) = &p.target {
        owner_core_warning(*id, start, &before, &nodes, p, diags);
    }
    let mut out = String::new();
    if bom {
        out.push_str(BOM);
    }
    out.push_str(&format!(
        "# Patched by MARCH from the {} game file `{shown}`, game version {version}.\n# Rebuild after a game update to patch the new version.\n",
        pack.id()
    ));
    out.push_str(&write_script(&nodes));
    Some((shown, out.into_bytes()))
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
