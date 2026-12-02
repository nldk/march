//! Game data for armies: the land sub-units of `common/units` (GameData
//! kind `SubUnit`) and which sub-units and equipment need which DLC
//! (object prop `dlc`; several DLC are joined with [`DLC_SEPARATOR`]).
//!
//! What needs a DLC is read from the game where the game says it:
//! technologies whose `allow` / `allow_branch` holds `has_dlc = "X"` (own or
//! inherited from every prerequisite, `path = { leads_to_tech = … }`) and
//! the sub-units (`enable_subunits`) and equipment (`enable_equipments`)
//! only such technologies enable. The designers are gated by the engine,
//! with no condition in the files: [`DESIGNERS`] is written by hand.

use march_gamepack::GameObject;
use march_pdx::{PdxNode, PdxValue};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

/// Joins several DLC in a `dlc` prop (DLC names may contain commas:
/// "No Compromise, No Surrender").
pub const DLC_SEPARATOR: &str = "; ";

/// Equipment the game's designers make, by id pattern → the DLC with the
/// designer. No technology or equipment file states this; sources:
/// - By Blood Alone (plane designer): every `*_airframe*` id. 1.16+ files
///   `common/units/equipment/plane_airframes.txt`; the game loads OOBs with
///   airframes only under `has_dlc = "By Blood Alone"` (`history/countries/
///   BEL - Belgium.txt`: `set_air_oob = "BEL_1936_air_bba"`, else the
///   `_air_legacy` file with `fighter_equipment_0`).
/// - No Step Back (tank designer): every `*_chassis*` id
///   (`common/units/equipment/tank_chassis.txt`); OOBs with chassis are the
///   `*_nsb.txt` files loaded under `has_dlc = "No Step Back"`.
/// - Man the Guns (ship designer): every `ship_hull_*` id; the
///   `*_naval_mtg.txt` OOBs under `has_dlc = "Man the Guns"`.
///
/// Checked against the install by the ignored test
/// `real_install_dlc_needs` (crates/march-hoi4/tests/army_data.rs).
pub const DESIGNERS: [(&str, &str); 3] = [
    ("_airframe", "By Blood Alone"),
    ("_chassis", "No Step Back"),
    ("ship_hull_", "Man the Guns"),
];

fn block(value: &PdxValue) -> &[PdxNode] {
    match value {
        PdxValue::Block(nodes) => nodes,
        _ => &[],
    }
}

fn eq_key(node: &PdxNode, key: &str) -> bool {
    node.key.eq_ignore_ascii_case(key)
}

/// `has_dlc = "X"` that must hold for `nodes` (a trigger block read as
/// AND): direct, or inside `AND`. `OR` / `NOT` are no requirement.
fn required_dlc(nodes: &[PdxNode], out: &mut BTreeSet<String>) {
    for n in nodes {
        if eq_key(n, "has_dlc") {
            if let Some(d) = crate::game::scalar(&n.value) {
                out.insert(d);
            }
        } else if eq_key(n, "AND") {
            required_dlc(block(&n.value), out);
        }
    }
}

struct Tech {
    gate: BTreeSet<String>,
    subunits: Vec<String>,
    equipment: Vec<String>,
    leads_to: Vec<String>,
}

fn items(value: &PdxValue) -> Vec<String> {
    block(value)
        .iter()
        .filter_map(|n| {
            if n.key.is_empty() {
                crate::game::scalar(&n.value)
            } else {
                Some(n.key.clone())
            }
        })
        .collect()
}

fn techs(install: &Path) -> BTreeMap<String, Tech> {
    let mut out = BTreeMap::new();
    for path in crate::game::files(&install.join("common/technologies"), "txt") {
        for node in crate::game::script(&path) {
            if node.key != "technologies" {
                continue;
            }
            for t in block(&node.value) {
                let PdxValue::Block(body) = &t.value else {
                    continue;
                };
                let mut tech = Tech {
                    gate: BTreeSet::new(),
                    subunits: Vec::new(),
                    equipment: Vec::new(),
                    leads_to: Vec::new(),
                };
                for n in body {
                    match n.key.as_str() {
                        "allow" | "allow_branch" => required_dlc(block(&n.value), &mut tech.gate),
                        "enable_subunits" => tech.subunits.extend(items(&n.value)),
                        "enable_equipments" => tech.equipment.extend(items(&n.value)),
                        "path" => tech.leads_to.extend(
                            block(&n.value)
                                .iter()
                                .filter(|p| p.key == "leads_to_tech")
                                .filter_map(|p| crate::game::scalar(&p.value)),
                        ),
                        _ => {}
                    }
                }
                out.insert(t.key.clone(), tech);
            }
        }
    }
    out
}

/// Each technology's DLC: its own gate plus what every prerequisite needs.
fn effective_gates(techs: &BTreeMap<String, Tech>) -> HashMap<&str, BTreeSet<String>> {
    let mut prereqs: HashMap<&str, Vec<&str>> = HashMap::new();
    for (name, t) in techs {
        for next in &t.leads_to {
            if techs.contains_key(next) {
                prereqs.entry(next.as_str()).or_default().push(name);
            }
        }
    }
    let mut gates: HashMap<&str, BTreeSet<String>> = techs
        .iter()
        .map(|(n, t)| (n.as_str(), t.gate.clone()))
        .collect();
    // Gates only grow; a fixpoint is reached in at most |techs| rounds.
    for _ in 0..techs.len() {
        let mut changed = false;
        for (name, t) in techs {
            let Some(ps) = prereqs.get(name.as_str()) else {
                continue;
            };
            let inherited = ps
                .iter()
                .map(|p| gates[p].clone())
                .reduce(|a, b| a.intersection(&b).cloned().collect())
                .unwrap_or_default();
            let mut new = t.gate.clone();
            new.extend(inherited);
            if new != gates[name.as_str()] {
                gates.insert(name, new);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    gates
}

/// What enabling each item needs: the DLC every technology enabling it needs.
fn needs(
    techs: &BTreeMap<String, Tech>,
    gates: &HashMap<&str, BTreeSet<String>>,
    list: impl Fn(&Tech) -> &Vec<String>,
) -> HashMap<String, BTreeSet<String>> {
    let mut out: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut seen: HashMap<String, bool> = HashMap::new();
    for (name, t) in techs {
        for item in list(t) {
            let gate = &gates[name.as_str()];
            match seen.insert(item.clone(), true) {
                None => {
                    out.insert(item.clone(), gate.clone());
                }
                Some(_) => {
                    let cur = out.entry(item.clone()).or_default();
                    *cur = cur.intersection(gate).cloned().collect();
                }
            }
        }
    }
    out.retain(|_, g| !g.is_empty());
    out
}

/// The designer DLC of an equipment id ([`DESIGNERS`]).
pub fn designer_dlc(equipment: &str) -> Option<&'static str> {
    DESIGNERS
        .iter()
        .find(|(pat, _)| {
            if pat.ends_with('_') {
                equipment.starts_with(pat)
            } else {
                equipment.contains(pat)
            }
        })
        .map(|(_, dlc)| *dlc)
}

fn set_dlc(obj: &mut GameObject, dlcs: &BTreeSet<String>) {
    if !dlcs.is_empty() {
        let joined: Vec<&str> = dlcs.iter().map(String::as_str).collect();
        obj.props.insert("dlc".into(), joined.join(DLC_SEPARATOR));
    }
}

/// Land sub-units of `common/units/*.txt` (`sub_units = { x = { group = … } }`;
/// planes and ships have no `group`), with prop `group`.
fn sub_units(install: &Path) -> Vec<GameObject> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for path in crate::game::files(&install.join("common/units"), "txt") {
        for node in crate::game::script(&path) {
            if node.key != "sub_units" {
                continue;
            }
            for unit in block(&node.value) {
                let PdxValue::Block(body) = &unit.value else {
                    continue;
                };
                let Some(group) = crate::game::child(body, "group").and_then(crate::game::scalar)
                else {
                    continue;
                };
                if seen.insert(unit.key.clone()) {
                    let mut props = BTreeMap::new();
                    props.insert("group".to_string(), group);
                    out.push(GameObject {
                        id: unit.key.clone(),
                        name: unit.key.clone(),
                        props,
                    });
                }
            }
        }
    }
    out
}

/// Equipment made by `duplicate_archetypes` (common/units/equipment, 1.20
/// `x_plane_airframes.txt`): `X = { archetype = A }` copies archetype `A`
/// as `X` and every equipment `A_<n>` of that archetype as `X_<n>`
/// (`small_plane_cas_airframe_0` from `small_plane_airframe_0`).
fn duplicated_equipment(install: &Path) -> Vec<String> {
    let mut archetype_of: Vec<(String, String)> = Vec::new();
    let mut duplicates: Vec<(String, String)> = Vec::new();
    for path in crate::game::files(&install.join("common/units/equipment"), "txt") {
        for node in crate::game::script(&path) {
            let into = match node.key.as_str() {
                "equipments" => &mut archetype_of,
                "duplicate_archetypes" => &mut duplicates,
                _ => continue,
            };
            for e in block(&node.value) {
                if let Some(a) =
                    crate::game::child(block(&e.value), "archetype").and_then(crate::game::scalar)
                {
                    into.push((e.key.clone(), a));
                }
            }
        }
    }
    let mut out = Vec::new();
    for (copy, archetype) in &duplicates {
        out.push(copy.clone());
        for (id, a) in &archetype_of {
            if a == archetype
                && let Some(suffix) = id.strip_prefix(archetype.as_str())
                && suffix.starts_with('_')
            {
                out.push(format!("{copy}{suffix}"));
            }
        }
    }
    out
}

/// Adds `SubUnit` objects, duplicated-archetype equipment and the `dlc`
/// prop of sub-units and equipment.
pub(crate) fn load(install: &Path, objects: &mut BTreeMap<String, Vec<GameObject>>) {
    let techs = techs(install);
    let gates = effective_gates(&techs);
    let unit_needs = needs(&techs, &gates, |t| &t.subunits);
    let equipment_needs = needs(&techs, &gates, |t| &t.equipment);
    let mut units = sub_units(install);
    for u in &mut units {
        if let Some(d) = unit_needs.get(&u.id) {
            set_dlc(u, d);
        }
    }
    objects.insert("SubUnit".into(), units);
    if let Some(equipment) = objects.get_mut("EquipmentType") {
        for id in duplicated_equipment(install) {
            if !equipment.iter().any(|e| e.id == id) {
                equipment.push(GameObject {
                    id: id.clone(),
                    name: id,
                    props: BTreeMap::new(),
                });
            }
        }
        for e in equipment {
            let mut d = equipment_needs.get(&e.id).cloned().unwrap_or_default();
            if let Some(designer) = designer_dlc(&e.id) {
                d.insert(designer.to_string());
            }
            set_dlc(e, &d);
        }
    }
}

/// The DLC `army` needs as `game` knows them (prop `dlc` of its sub-units,
/// air-wing and production equipment), sorted, each once — what the
/// army's E1342 checks would name outside `withDlc`.
pub fn army_dlc(
    game: &march_gamepack::GameData,
    army: &march_gamepack::start::ArmyStart,
) -> Vec<String> {
    let dlc_of = |kind: &str, id: &str| -> Option<String> {
        game.objects
            .get(kind)?
            .iter()
            .find(|o| o.id == id)?
            .props
            .get("dlc")
            .cloned()
    };
    let mut out = BTreeSet::new();
    let mut add = |kind: &str, id: &str| {
        if let Some(d) = dlc_of(kind, id) {
            out.extend(
                d.split(DLC_SEPARATOR)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
            );
        }
    };
    for t in &army.templates {
        for id in t.regiments.iter().flatten().chain(&t.support) {
            add("SubUnit", id);
        }
    }
    for w in &army.air_wings {
        add("EquipmentType", &w.equipment);
    }
    for p in &army.production {
        add("EquipmentType", &p.equipment);
    }
    out.into_iter().collect()
}
