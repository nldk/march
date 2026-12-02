//! The game's land sub-units and equipment for the Studio's division
//! template designer (`Visuals::army_catalog`): `common/units/*.txt`
//! (`sub_units`), `common/units/equipment/*.txt` (`equipments`, variants
//! over their archetype), `common/technologies/*.txt`
//! (`enable_equipments`) and the English names. Read once per install.
//!
//! Icons are the ones the game's division designer shows:
//! `GFX_unit_<sub-unit>_icon_medium` (`interface/subuniticons.gfx`).

use crate::game::{english_loc, files, scalar, script};
use march_gamepack::army::{ArmyCatalog, EquipmentDef, SubUnitDef};
use march_pdx::{PdxNode, PdxValue};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// The catalog of `install`, read the first time it is asked for.
pub(crate) fn cached(install: &Path) -> Arc<ArmyCatalog> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Arc<ArmyCatalog>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(c) = cache.lock().expect("catalog cache").get(install) {
        return c.clone();
    }
    let c = Arc::new(read(install));
    cache
        .lock()
        .expect("catalog cache")
        .insert(install.to_owned(), c.clone());
    c
}

fn number(value: &PdxValue) -> Option<f64> {
    match value {
        PdxValue::Int(i) => Some(*i as f64),
        PdxValue::Fixed(f) => Some(f.0 as f64 / 1000.0),
        PdxValue::Ident(s) | PdxValue::Str(s) => s.parse().ok(),
        _ => None,
    }
}

fn block(value: &PdxValue) -> &[PdxNode] {
    match value {
        PdxValue::Block(b) => b,
        _ => &[],
    }
}

fn get<'a>(nodes: &'a [PdxNode], key: &str) -> Option<&'a PdxValue> {
    nodes.iter().find(|n| n.key == key).map(|n| &n.value)
}

fn num(nodes: &[PdxNode], key: &str) -> Option<f64> {
    get(nodes, key).and_then(number)
}

/// Every entry of the top-level blocks named `key` in the `.txt` files of `dir`.
fn entries(dir: &Path, key: &str) -> Vec<(String, Vec<PdxNode>)> {
    let mut out = Vec::new();
    for path in files(dir, "txt") {
        for top in script(&path).into_iter().filter(|n| n.key == key) {
            if let PdxValue::Block(items) = top.value {
                for item in items {
                    if let PdxValue::Block(body) = item.value {
                        out.push((item.key, body));
                    }
                }
            }
        }
    }
    out
}

/// Equipment keys that are not combat numbers.
const NOT_STATS: &[&str] = &["year", "priority", "visual_level", "lend_lease_cost"];

fn stats(body: &[PdxNode]) -> BTreeMap<String, f64> {
    body.iter()
        .filter(|n| !NOT_STATS.contains(&n.key.as_str()))
        .filter_map(|n| Some((n.key.clone(), number(&n.value)?)))
        .collect()
}

pub(crate) fn read(install: &Path) -> ArmyCatalog {
    let loc = english_loc(install);
    let name = |id: &str| loc.get(id).cloned().unwrap_or_else(|| id.to_owned());
    let mut cat = ArmyCatalog::default();
    for (id, body) in entries(&install.join("common/units"), "sub_units") {
        let Some(group) = get(&body, "group").and_then(scalar) else {
            continue;
        };
        let land = get(&body, "map_icon_category")
            .and_then(scalar)
            .is_some_and(|c| c == "infantry" || c == "armored");
        if !land {
            continue;
        }
        let need = get(&body, "need")
            .map(block)
            .unwrap_or_default()
            .iter()
            .filter_map(|n| Some((n.key.clone(), number(&n.value)?)))
            .collect();
        cat.sub_units.push(SubUnitDef {
            name: name(&id),
            abbreviation: get(&body, "abbreviation").and_then(scalar),
            support: group == "support",
            group,
            sprite: Some(format!("GFX_unit_{id}_icon_medium")),
            combat_width: num(&body, "combat_width").unwrap_or(0.0),
            max_organisation: num(&body, "max_organisation").unwrap_or(0.0),
            max_strength: num(&body, "max_strength").unwrap_or(0.0),
            manpower: num(&body, "manpower").unwrap_or(0.0),
            maximum_speed: num(&body, "maximum_speed"),
            need,
            id,
        });
    }
    let raw = entries(&install.join("common/units/equipment"), "equipments");
    let archetypes: HashMap<&str, BTreeMap<String, f64>> = raw
        .iter()
        .filter(|(_, b)| get(b, "is_archetype").and_then(scalar).as_deref() == Some("yes"))
        .map(|(id, b)| (id.as_str(), stats(b)))
        .collect();
    for (id, body) in &raw {
        let is_archetype = archetypes.contains_key(id.as_str());
        let archetype = get(body, "archetype").and_then(scalar);
        let mut s = archetype
            .as_deref()
            .and_then(|a| archetypes.get(a))
            .cloned()
            .unwrap_or_default();
        s.extend(stats(body));
        cat.equipment.push(EquipmentDef {
            id: id.clone(),
            name: name(id),
            archetype,
            is_archetype,
            year: num(body, "year").map(|y| y as u16),
            stats: s,
        });
    }
    for (id, body) in entries(&install.join("common/technologies"), "technologies") {
        let enabled: Vec<String> = get(&body, "enable_equipments")
            .map(block)
            .unwrap_or_default()
            .iter()
            .filter_map(|n| match &n.value {
                PdxValue::Ident(s) if n.key.is_empty() => Some(s.clone()),
                _ if !n.key.is_empty() => Some(n.key.clone()),
                _ => None,
            })
            .collect();
        if !enabled.is_empty() {
            cat.tech_equipment.insert(id, enabled);
        }
    }
    cat.sort();
    cat
}
