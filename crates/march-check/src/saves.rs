//! Save compatibility (spec §8.3): the IDs save games keep (events,
//! focuses, flags, variables, …) are recorded per build kind in
//! `target/<variant>/<mod_id>.ids.json` (`<mod_id>.debug.ids.json` for
//! `--debug` builds); a later build of the same kind that loses one warns
//! (W1130) — compared with the record of the last *installed* build
//! ([`installed_ids_file_name`], written by `march install`), so nothing
//! warns before a build was installed. Compiler temporaries are never recorded. Each record also lists
//! the `march.ids.toml` keys its build used: an entry is stale (W0702,
//! contract 3 §4) only when no known build kind used it.

use crate::UNLOCATED;
use crate::codes::{SAVE_INCOMPATIBLE, STALE_ID};
use crate::program::{Program, collect_uses};
use march_diagnostics::Diagnostic;
use march_gamepack::checks::CheckRules;
use march_gamepack::data::PackData;
use march_project::ids::IdRegistry;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The IDs of one build, by kind: construct keywords from
/// `CheckRules::saved`, flag kinds in lower case (`flag`) and `variable`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedIds {
    pub ids: BTreeMap<String, BTreeSet<String>>,
    /// `march.ids.toml` keys this build used (`Program::used_id_keys`).
    #[serde(default)]
    pub used_keys: BTreeSet<String>,
    /// Numbered mod objects (contract 2 §5): kind → `[numbered]` key →
    /// the number this build gave it (`"State": { "map::Kempen": 1082 }`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub numbered: BTreeMap<String, BTreeMap<String, u32>>,
}

/// `<mod_id>.ids.json`, next to the source map in `target/<variant>/`.
pub fn ids_file_name(mod_id: &str) -> String {
    format!("{mod_id}.ids.json")
}

/// The record of one build kind: [`ids_file_name`], or
/// `<mod_id>.debug.ids.json` for debug builds (which contain more).
pub fn build_ids_file_name(mod_id: &str, debug: bool) -> String {
    if debug {
        format!("{mod_id}.debug.ids.json")
    } else {
        ids_file_name(mod_id)
    }
}

/// The record of the build `march install` last installed, per build kind:
/// `<mod_id>.installed.ids.json` (`<mod_id>.debug.installed.ids.json`).
/// W1130 compares with it, so IDs that come and go while developing never
/// warn: only IDs a game could have saved do.
pub fn installed_ids_file_name(mod_id: &str, debug: bool) -> String {
    if debug {
        format!("{mod_id}.debug.installed.ids.json")
    } else {
        format!("{mod_id}.installed.ids.json")
    }
}

impl SavedIds {
    /// IDs the program defines or uses that belong to the mod (externals
    /// and compiler temporaries are left out).
    pub fn collect(program: &Program, rules: &CheckRules, pack: &PackData) -> SavedIds {
        let mut ids: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for decl in program.decls() {
            if rules.saved.contains(&decl.construct) && !decl.generated_id.is_empty() {
                ids.entry(decl.construct.clone())
                    .or_default()
                    .insert(decl.generated_id.clone());
            }
        }
        let uses = collect_uses(program, pack, &rules.flag_kinds);
        for (name, sites) in uses.reads.iter().chain(&uses.writes) {
            if !program.externals.contains(name) && !program.temporaries.contains(name) {
                ids.entry(sites.kind.clone())
                    .or_default()
                    .insert(name.clone());
            }
        }
        SavedIds {
            ids,
            used_keys: program.used_id_keys.clone(),
            numbered: BTreeMap::new(),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("ids serialise")
    }

    pub fn from_json(text: &str) -> Result<SavedIds, serde_json::Error> {
        serde_json::from_str(text)
    }
}

/// W1130 for every ID of `previous` that `current` no longer has. When a
/// kind lost exactly one ID and gained exactly one, it is reported as a
/// rename at the new declaration.
pub fn save_compat(previous: &SavedIds, current: &SavedIds, program: &Program) -> Vec<Diagnostic> {
    let empty = BTreeSet::new();
    let mut out = Vec::new();
    for (kind, before) in &previous.ids {
        let now = current.ids.get(kind).unwrap_or(&empty);
        let removed: Vec<&String> = before.difference(now).collect();
        let added: Vec<&String> = now.difference(before).collect();
        let help = |old: &str| {
            format!(
                "save games made with the previous build refer to `{old}`; \
                 use @renamedFrom(<old name>) or @id(\"{old}\") to keep it"
            )
        };
        if let ([old], [new]) = (removed.as_slice(), added.as_slice()) {
            let span = program
                .decls()
                .into_iter()
                .find(|d| &d.generated_id == *new)
                .map_or(UNLOCATED, |d| d.span);
            out.push(
                Diagnostic::warning(
                    SAVE_INCOMPATIBLE,
                    format!("{kind} `{old}` was renamed to `{new}`; existing saves lose it"),
                    span,
                )
                .with_help(help(old)),
            );
            continue;
        }
        for old in removed {
            out.push(
                Diagnostic::warning(
                    SAVE_INCOMPATIBLE,
                    format!("{kind} `{old}` no longer exists; existing saves lose it"),
                    UNLOCATED,
                )
                .with_help(help(old)),
            );
        }
    }
    out
}

/// W0702 for every `march.ids.toml` entry in neither `used` (this build)
/// nor `used_elsewhere` (the records of other build kinds: variants, debug).
pub fn stale_ids(
    registry: &IdRegistry,
    used: &BTreeSet<String>,
    used_elsewhere: &BTreeSet<String>,
) -> Vec<Diagnostic> {
    registry
        .entries()
        .filter(|(key, _)| !used.contains(*key) && !used_elsewhere.contains(*key))
        .map(|(key, id)| {
            Diagnostic::warning(
                STALE_ID,
                format!(
                    "`march.ids.toml` entry `{key}` (id {id}) belongs to no declaration of any \
                     build made so far"
                ),
                UNLOCATED,
            )
            .with_help(
                "keep the entry if a build variant or debug build not made since, or an existing \
                 save game, may still use it: its number stays reserved so no other declaration \
                 takes it over. If the declaration was renamed, add @renamedFrom(<old name>) to \
                 it to keep its number",
            )
        })
        .collect()
}
