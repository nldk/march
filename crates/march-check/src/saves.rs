//! Save compatibility (spec §8.3): the IDs save games keep (events,
//! focuses, flags, variables, …) are recorded per build in
//! `target/<variant>/<mod_id>.ids.json`; a later build that loses one warns
//! (W1130). Stale `march.ids.toml` entries are W0702 (contract 3 §4).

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
}

/// `<mod_id>.ids.json`, next to the source map in `target/<variant>/`.
pub fn ids_file_name(mod_id: &str) -> String {
    format!("{mod_id}.ids.json")
}

impl SavedIds {
    /// IDs the program defines or uses that belong to the mod (externals
    /// are left out).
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
            if !program.externals.contains(name) {
                ids.entry(sites.kind.clone())
                    .or_default()
                    .insert(name.clone());
            }
        }
        SavedIds { ids }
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

/// W0702 for every `march.ids.toml` entry this build did not use.
pub fn stale_ids(registry: &IdRegistry, used: &BTreeSet<String>) -> Vec<Diagnostic> {
    registry
        .entries()
        .filter(|(key, _)| !used.contains(*key))
        .map(|(key, id)| {
            Diagnostic::warning(
                STALE_ID,
                format!(
                    "`march.ids.toml` entry `{key}` (id {id}) belongs to no declaration any more"
                ),
                UNLOCATED,
            )
            .with_help(
                "its number stays reserved so saves never mix it up; delete the entry once \
                 no save game needs it, or use @renamedFrom if the declaration was renamed",
            )
        })
        .collect()
}
