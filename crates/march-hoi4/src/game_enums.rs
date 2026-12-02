//! Enum values read from the installed game (`[[enum]] objects`, contract 2
//! §4.6): sub-ideologies and leader traits, named as in the game files.

use march_gamepack::GameObject;
use march_pdx::{PdxNode, PdxValue};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

fn object(id: &str) -> GameObject {
    GameObject {
        id: id.to_owned(),
        name: id.to_owned(),
        props: BTreeMap::new(),
    }
}

fn block(value: &PdxValue) -> &[PdxNode] {
    match value {
        PdxValue::Block(nodes) => nodes,
        _ => &[],
    }
}

/// Keys of the blocks inside every top-level `key = { … }` of the `.txt`
/// files in `dir`, in file order, without duplicates.
fn entries_of(dir: &Path, key: &str) -> Vec<GameObject> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in super::game::files(dir, "txt") {
        for node in super::game::script(&path) {
            if node.key != key {
                continue;
            }
            for entry in block(&node.value) {
                if matches!(entry.value, PdxValue::Block(_)) && seen.insert(entry.key.clone()) {
                    out.push(object(&entry.key));
                }
            }
        }
    }
    out
}

/// Keys of the top-level blocks of the `.txt` files in `dir`, in file
/// order, without duplicates (`political_actions = { … }`).
fn top_level_blocks(dir: &Path) -> Vec<GameObject> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in super::game::files(dir, "txt") {
        for node in super::game::script(&path) {
            if matches!(node.value, PdxValue::Block(_)) && seen.insert(node.key.clone()) {
                out.push(object(&node.key));
            }
        }
    }
    out
}

/// `common/ideologies`: the `types` of every ideology (`conservatism`).
fn sub_ideologies(install: &Path) -> Vec<GameObject> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in super::game::files(&install.join("common/ideologies"), "txt") {
        for root in super::game::script(&path)
            .iter()
            .filter(|n| n.key == "ideologies")
        {
            for ideology in block(&root.value) {
                for types in block(&ideology.value).iter().filter(|n| n.key == "types") {
                    for t in block(&types.value) {
                        if seen.insert(t.key.clone()) {
                            out.push(object(&t.key));
                        }
                    }
                }
            }
        }
    }
    out
}

/// Adds `SubIdeology`, `LeaderTrait` (country leaders and advisors),
/// `UnitLeaderTrait` (army and navy leaders) and `GameDecisionCategory`
/// (common/decisions/categories) to `objects`.
pub(crate) fn load(install: &Path, objects: &mut BTreeMap<String, Vec<GameObject>>) {
    objects.insert(
        "GameDecisionCategory".into(),
        top_level_blocks(&install.join("common/decisions/categories")),
    );
    objects.insert("SubIdeology".into(), sub_ideologies(install));
    objects.insert(
        "LeaderTrait".into(),
        entries_of(&install.join("common/country_leader"), "leader_traits"),
    );
    objects.insert(
        "UnitLeaderTrait".into(),
        entries_of(&install.join("common/unit_leader"), "leader_traits"),
    );
}
