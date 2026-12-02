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

/// The bare items of every `key = { a b }` block at the top of the `.txt`
/// files in `dir` (`technology_categories = { industry … }`).
fn listed(dir: &Path, key: &str) -> Vec<GameObject> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in super::game::files(dir, "txt") {
        for node in super::game::script(&path) {
            if node.key != key {
                continue;
            }
            for item in block(&node.value) {
                if let (true, PdxValue::Ident(id)) = (item.key.is_empty(), &item.value)
                    && seen.insert(id.clone())
                {
                    out.push(object(id));
                }
            }
        }
    }
    out
}

/// `common/unit_leader` traits by role: (corps commanders, field marshals,
/// admirals). A trait's `type` (`all`, `land`, `corps_commander`,
/// `field_marshal`, `navy`, or a list of them) says which roles take it;
/// `operative` traits are for spies; other land types (`cavalry`, …)
/// count as `land`. Without a `type` the game reads `all`.
fn unit_traits_by_role(dir: &Path) -> [Vec<GameObject>; 3] {
    let mut out: [Vec<GameObject>; 3] = Default::default();
    let mut seen = HashSet::new();
    for path in super::game::files(dir, "txt") {
        for node in super::game::script(&path) {
            if node.key != "leader_traits" {
                continue;
            }
            for t in block(&node.value) {
                if !matches!(t.value, PdxValue::Block(_)) || !seen.insert(t.key.clone()) {
                    continue;
                }
                let types: Vec<String> = match block(&t.value).iter().find(|n| n.key == "type") {
                    None => vec!["all".into()],
                    Some(n) => match &n.value {
                        PdxValue::Block(items) => items
                            .iter()
                            .filter_map(|i| super::game::scalar(&i.value))
                            .collect(),
                        v => super::game::scalar(v).into_iter().collect(),
                    },
                };
                let has = |k: &str| types.iter().any(|t| t == k);
                let other_land = types.iter().any(|t| {
                    !matches!(
                        t.as_str(),
                        "all" | "land" | "corps_commander" | "field_marshal" | "navy" | "operative"
                    )
                });
                let land = has("all") || has("land") || other_land;
                let fits = [
                    land || has("corps_commander"),
                    land || has("field_marshal"),
                    has("all") || has("navy"),
                ];
                for (list, fit) in out.iter_mut().zip(fits) {
                    if fit {
                        list.push(object(&t.key));
                    }
                }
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
/// `UnitLeaderTrait` (army and navy leaders) and the ones each role takes
/// (`CorpsCommanderTrait`, `FieldMarshalTrait`, `NavyLeaderTrait`),
/// `GameDecisionCategory`
/// (common/decisions/categories), `ResearchCategory` (common/
/// technology_tags) and `EquipmentType` (common/units/equipment, common/
/// equipment_groups) to `objects`.
pub(crate) fn load(install: &Path, objects: &mut BTreeMap<String, Vec<GameObject>>) {
    objects.insert(
        "GameDecisionCategory".into(),
        top_level_blocks(&install.join("common/decisions/categories")),
    );
    objects.insert(
        "ResearchCategory".into(),
        listed(
            &install.join("common/technology_tags"),
            "technology_categories",
        ),
    );
    // Equipment types and archetypes, then equipment groups.
    let mut equipment = entries_of(&install.join("common/units/equipment"), "equipments");
    for group in top_level_blocks(&install.join("common/equipment_groups")) {
        if !equipment.iter().any(|e| e.id == group.id) {
            equipment.push(group);
        }
    }
    objects.insert("EquipmentType".into(), equipment);
    objects.insert("SubIdeology".into(), sub_ideologies(install));
    objects.insert(
        "LeaderTrait".into(),
        entries_of(&install.join("common/country_leader"), "leader_traits"),
    );
    objects.insert(
        "UnitLeaderTrait".into(),
        entries_of(&install.join("common/unit_leader"), "leader_traits"),
    );
    let [corps, marshal, navy] = unit_traits_by_role(&install.join("common/unit_leader"));
    objects.insert("CorpsCommanderTrait".into(), corps);
    objects.insert("FieldMarshalTrait".into(), marshal);
    objects.insert("NavyLeaderTrait".into(), navy);
}
