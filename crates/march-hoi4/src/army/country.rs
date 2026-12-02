//! An army in the country's history file: the game's land and air OOB
//! registrations (`set_oob`, `oob`, `set_air_oob`) give way to the mod's,
//! in every DLC branch, and later bookmarks don't re-set them
//! (carry-forward, spec §7). The navy (`set_naval_oob`) is kept.

use march_gamepack::start::{Date, DlcSet};
use march_pdx::patch::{CondEval, PatchNote, PatchOp, drop_later_resets};
use march_pdx::{PdxNode, PdxValue};

/// HOI4 conditions for [`march_pdx::patch`]: a limit is a DLC branch when
/// it holds `has_dlc` (also inside `NOT` / `OR` / `AND`); the player with
/// DLC `owned` takes it when it holds for them (other triggers in a DLC
/// limit count as true).
#[derive(Debug, Clone, Default)]
pub struct DlcCond {
    pub owned: DlcSet,
}

fn block(v: &PdxValue) -> &[PdxNode] {
    match v {
        PdxValue::Block(nodes) => nodes,
        _ => &[],
    }
}

fn mentions_dlc(nodes: &[PdxNode]) -> bool {
    nodes
        .iter()
        .any(|n| n.key.eq_ignore_ascii_case("has_dlc") || mentions_dlc(block(&n.value)))
}

impl DlcCond {
    pub fn new(owned: DlcSet) -> Self {
        DlcCond { owned }
    }

    fn holds(&self, n: &PdxNode) -> bool {
        let key = n.key.to_ascii_lowercase();
        match key.as_str() {
            "has_dlc" => match &n.value {
                PdxValue::Ident(s) | PdxValue::Str(s) => self.owned.contains(s),
                _ => false,
            },
            "not" => !self.all(block(&n.value)),
            "or" => block(&n.value).iter().any(|c| self.holds(c)),
            "and" => self.all(block(&n.value)),
            _ => true,
        }
    }

    fn all(&self, nodes: &[PdxNode]) -> bool {
        nodes.iter().all(|n| self.holds(n))
    }
}

impl CondEval for DlcCond {
    fn is_dlc_branch(&self, limit: &[PdxNode]) -> bool {
        mentions_dlc(limit)
    }

    fn takes(&self, limit: &[PdxNode]) -> bool {
        self.all(limit)
    }
}

/// The country-file keys an army's loading `effects` replace: `set_oob`
/// and `oob` when it has a land part, `set_air_oob` when it has air wings.
/// A part the army doesn't have stays as the game has it.
pub fn replaced_keys(effects: &[PdxNode]) -> Vec<&'static str> {
    let has = |k: &str| effects.iter().any(|e| e.key == k);
    let mut out = Vec::new();
    if has("set_oob") {
        out.extend(["set_oob", "oob"]);
    }
    if has("set_air_oob") {
        out.push("set_air_oob");
    }
    out
}

/// The ops replacing the game's army with one whose loading effects are
/// `effects` (`ArmyLowered::effects` of the setup's own army): every
/// registration of the parts it has ([`replaced_keys`]) goes, at top level
/// and in every DLC branch, then `effects` are added for every player.
/// Conditional armies (`withDlc`) come after these, so they replace the
/// land / air part they have.
pub fn army_patch_ops(effects: &[PdxNode]) -> Vec<PatchOp> {
    let mut ops: Vec<PatchOp> = replaced_keys(effects)
        .into_iter()
        .map(|k| PatchOp::Remove {
            path: vec![k.to_string()],
        })
        .collect();
    if !effects.is_empty() {
        ops.push(PatchOp::Raw(effects.to_vec()));
    }
    ops
}

/// Carry-forward: removes the game's re-sets of the parts `effects` load
/// in bookmark blocks later than `from` (the army's date), with a note for
/// each.
pub fn drop_later_oob_resets(
    nodes: &mut Vec<PdxNode>,
    effects: &[PdxNode],
    from: Date,
) -> Vec<PatchNote> {
    let from = from.to_string();
    replaced_keys(effects)
        .iter()
        .flat_map(|k| drop_later_resets(nodes, &[(*k).to_string()], &from))
        .collect()
}
