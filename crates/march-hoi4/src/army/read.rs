//! Reading the game's armies: the OOB files a country's history file
//! registers (`set_oob` / `oob`, `set_air_oob`) for one player at one date,
//! into [`ArmyStart`]. Everything the army language has no field for is
//! kept as Paradox text on the part it belongs to (`verbatim`), so
//! importing is lossless: reading the game's files and reading the files
//! built from the import give the same `ArmyStart`.
//!
//! Defaults are normalised (a value equal to the game's default reads as
//! `None`): experience 0, equipment and manpower 1, progress 0.

use super::country::DlcCond;
use march_diagnostics::FileId;
use march_gamepack::start::{
    AirWingStart, ArmyStart, Date, DivisionStart, DlcSet, ProductionStart, TemplateStart,
};
use march_pdx::patch::view;
use march_pdx::{PdxNode, PdxValue, write_script};
use std::path::Path;

fn block(v: &PdxValue) -> &[PdxNode] {
    match v {
        PdxValue::Block(nodes) => nodes,
        _ => &[],
    }
}

fn text(v: &PdxValue) -> Option<String> {
    crate::game::scalar(v)
}

fn number(v: &PdxValue) -> Option<f64> {
    match v {
        PdxValue::Int(i) => Some(*i as f64),
        PdxValue::Fixed(f) => Some(f.0 as f64 / 1000.0),
        PdxValue::Ident(s) | PdxValue::Str(s) => s.parse().ok(),
        _ => None,
    }
}

fn uint(v: &PdxValue) -> Option<u32> {
    number(v).filter(|n| *n >= 0.0).map(|n| n as u32)
}

/// A factor, `None` when it is the game's default.
fn factor(v: &PdxValue, default: f64) -> Option<f64> {
    number(v).filter(|n| (n - default).abs() > 1e-9)
}

fn paradox(node: &PdxNode) -> String {
    let mut node = node.clone();
    strip_comments(&mut node);
    write_script(std::slice::from_ref(&node))
        .trim_end()
        .to_string()
}

fn strip_comments(node: &mut PdxNode) {
    node.comment = None;
    if let PdxValue::Block(b) = &mut node.value {
        b.iter_mut().for_each(strip_comments);
    }
}

/// DLC `if`s resolved for one player at every level (the OOB files have
/// them inside `instant_effect`).
pub fn resolve_dlc(nodes: &[PdxNode], cond: &DlcCond) -> Vec<PdxNode> {
    view(nodes, "", cond)
        .into_iter()
        .map(|mut n| {
            if let PdxValue::Block(b) = &n.value {
                n.value = PdxValue::Block(resolve_dlc(b, cond));
            }
            n
        })
        .collect()
}

fn template(body: &[PdxNode]) -> TemplateStart {
    let mut t = TemplateStart::default();
    let mut columns: Vec<Vec<(i64, String)>> = Vec::new();
    for n in body {
        match n.key.as_str() {
            "name" => t.name = text(&n.value).unwrap_or_default(),
            "division_names_group" => t.names_group = text(&n.value),
            "regiments" => {
                for r in block(&n.value) {
                    let pos = block(&r.value);
                    let get =
                        |k: &str| crate::game::child(pos, k).and_then(number).unwrap_or(0.0) as i64;
                    let x = get("x").max(0) as usize;
                    if columns.len() <= x {
                        columns.resize(x + 1, Vec::new());
                    }
                    columns[x].push((get("y"), r.key.clone()));
                }
            }
            "support" => {
                let mut rows: Vec<(i64, String)> = block(&n.value)
                    .iter()
                    .map(|r| {
                        let y = crate::game::child(block(&r.value), "y")
                            .and_then(number)
                            .unwrap_or(0.0) as i64;
                        (y, r.key.clone())
                    })
                    .collect();
                rows.sort_by_key(|(y, _)| *y);
                t.support = rows.into_iter().map(|(_, u)| u).collect();
            }
            _ => t.verbatim.push(paradox(n)),
        }
    }
    t.regiments = columns
        .into_iter()
        .filter(|c| !c.is_empty())
        .map(|mut c| {
            c.sort_by_key(|(y, _)| *y);
            c.into_iter().map(|(_, u)| u).collect()
        })
        .collect();
    t
}

fn template_of(division: &[PdxNode]) -> Option<String> {
    crate::game::child(division, "division_template").and_then(text)
}

fn division(body: &[PdxNode]) -> DivisionStart {
    let mut d = DivisionStart::default();
    for n in body {
        match n.key.as_str() {
            "name" => d.name = text(&n.value),
            "division_name" => {
                let inner = block(&n.value);
                let ordered = crate::game::child(inner, "is_name_ordered")
                    .and_then(text)
                    .is_some_and(|s| s == "yes");
                let order = crate::game::child(inner, "name_order").and_then(uint);
                match (ordered, order, inner.len()) {
                    (true, Some(o), 2) if o > 0 => d.name_order = Some(o),
                    _ => d.verbatim.push(paradox(n)),
                }
            }
            "location" => d.province = uint(&n.value).unwrap_or(0),
            "division_template" => d.template = text(&n.value).unwrap_or_default(),
            "start_experience_factor" => d.experience = factor(&n.value, 0.0),
            "start_equipment_factor" => d.equipment = factor(&n.value, 1.0),
            "start_manpower_factor" => d.manpower = factor(&n.value, 1.0),
            _ => d.verbatim.push(paradox(n)),
        }
    }
    d
}

fn production(body: &[PdxNode], tag: &str) -> ProductionStart {
    let mut p = ProductionStart::default();
    for n in body {
        match n.key.as_str() {
            "equipment" => {
                for e in block(&n.value) {
                    match e.key.as_str() {
                        "type" => p.equipment = text(&e.value).unwrap_or_default(),
                        "creator" => p.creator = text(&e.value).filter(|c| c != tag),
                        "version_name" => p.variant = text(&e.value),
                        // Not in the language; rare (once in 1.20).
                        _ => {}
                    }
                }
            }
            "requested_factories" => p.factories = uint(&n.value).unwrap_or(0),
            "progress" => p.progress = factor(&n.value, 0.0),
            "efficiency" => p.efficiency = uint(&n.value).filter(|e| *e != 0),
            "industrial_manufacturer" => {
                p.manufacturer =
                    text(&n.value).map(|m| m.strip_prefix("mio:").map(str::to_string).unwrap_or(m))
            }
            "amount" => p.amount = uint(&n.value).filter(|a| *a != 0),
            "name" => p.name = text(&n.value),
            _ => p.verbatim.push(paradox(n)),
        }
    }
    p
}

fn air_wings(body: &[PdxNode], tag: &str, army: &mut ArmyStart) {
    for state in body {
        let Ok(id) = state.key.parse::<u32>() else {
            army.verbatim.push(paradox(&PdxNode::new(
                "air_wings",
                PdxValue::Block(vec![state.clone()]),
            )));
            continue;
        };
        for n in block(&state.value) {
            match (n.key.as_str(), &n.value) {
                ("name", v) if !army.air_wings.is_empty() => {
                    army.air_wings.last_mut().expect("checked").name = text(v)
                }
                ("ace", PdxValue::Block(b)) if !army.air_wings.is_empty() => {
                    let inner: Vec<String> = b.iter().map(paradox).collect();
                    army.air_wings.last_mut().expect("checked").ace = Some(inner.join("\n"))
                }
                (equipment, PdxValue::Block(b)) => {
                    let mut w = AirWingStart {
                        state: id,
                        equipment: equipment.to_string(),
                        ..AirWingStart::default()
                    };
                    for e in b {
                        match e.key.as_str() {
                            "owner" => w.owner = text(&e.value).filter(|o| o != tag),
                            "amount" => w.amount = uint(&e.value).unwrap_or(0),
                            "creator" => w.creator = text(&e.value),
                            "version_name" => w.design = text(&e.value),
                            _ => w.verbatim.push(paradox(e)),
                        }
                    }
                    army.air_wings.push(w);
                }
                _ => army.verbatim.push(paradox(&PdxNode::new(
                    "air_wings",
                    PdxValue::Block(vec![PdxNode::new(
                        state.key.clone(),
                        PdxValue::Block(vec![n.clone()]),
                    )]),
                ))),
            }
        }
    }
}

/// Adds the content of one OOB file (DLC `if`s already resolved) to `army`.
pub fn read_oob(nodes: &[PdxNode], tag: &str, army: &mut ArmyStart) {
    for n in nodes {
        match (n.key.as_str(), &n.value) {
            ("division_template", PdxValue::Block(b)) => army.templates.push(template(b)),
            ("units", PdxValue::Block(b)) => {
                for u in b {
                    match (u.key.as_str(), &u.value) {
                        // A division of a template the file doesn't define
                        // stays Paradox text (1.20 SWI_1939_BBA.txt uses
                        // "Swiss Citizen Militia", whose definition is
                        // commented out): the language checks templates.
                        ("division", PdxValue::Block(d))
                            if army
                                .templates
                                .iter()
                                .any(|t| Some(t.name.as_str()) == template_of(d).as_deref()) =>
                        {
                            army.divisions.push(division(d))
                        }
                        _ => army.verbatim.push(paradox(&PdxNode::new(
                            "units",
                            PdxValue::Block(vec![u.clone()]),
                        ))),
                    }
                }
            }
            ("instant_effect", PdxValue::Block(b)) => {
                for e in b {
                    match (e.key.as_str(), &e.value) {
                        ("add_equipment_production", PdxValue::Block(p)) => {
                            army.production.push(production(p, tag))
                        }
                        _ => army.verbatim.push(paradox(&PdxNode::new(
                            "instant_effect",
                            PdxValue::Block(vec![e.clone()]),
                        ))),
                    }
                }
            }
            ("air_wings", PdxValue::Block(b)) => air_wings(b, tag, army),
            _ => army.verbatim.push(paradox(n)),
        }
    }
}

/// The OOBs a country's history registers for a player with `dlc` at
/// `at`: (land, air), the last registration of each winning (`set_oob`
/// replaces an earlier one).
pub fn registered_oobs(
    country: &[PdxNode],
    at: Date,
    dlc: &DlcSet,
) -> (Option<String>, Option<String>) {
    let cond = DlcCond::new(dlc.clone());
    let seen = view(country, &at.to_string(), &cond);
    let mut land = None;
    let mut air = None;
    fn walk(nodes: &[PdxNode], land: &mut Option<String>, air: &mut Option<String>) {
        for n in nodes {
            match n.key.as_str() {
                "set_oob" | "oob" => *land = text(&n.value),
                "set_air_oob" => *air = text(&n.value),
                _ => {}
            }
        }
    }
    walk(&seen, &mut land, &mut air);
    (land, air)
}

/// Reads an OOB file of the install (`history/units/<name>.txt`), with
/// DLC `if`s resolved for `dlc`.
pub fn read_oob_file(install: &Path, name: &str, dlc: &DlcSet) -> Option<Vec<PdxNode>> {
    let text = crate::game::read_text(&install.join(format!("history/units/{name}.txt")))?;
    let nodes = march_pdx::reader::read_script(&text, FileId(0)).0;
    Some(resolve_dlc(&nodes, &DlcCond::new(dlc.clone())))
}

/// The army of a country at `at` for a player with `dlc`: the land and air
/// OOB files its history registers (`country` is the parsed history file),
/// read from `install`. `None` when it registers none.
pub fn read_army_start(
    install: &Path,
    tag: &str,
    country: &[PdxNode],
    at: Date,
    dlc: &DlcSet,
) -> Option<ArmyStart> {
    let (land, air) = registered_oobs(country, at, dlc);
    if land.is_none() && air.is_none() {
        return None;
    }
    let mut army = ArmyStart::default();
    for name in [land, air].into_iter().flatten() {
        if let Some(nodes) = read_oob_file(install, &name, dlc) {
            read_oob(&nodes, tag, &mut army);
        }
    }
    Some(army)
}

/// The history file of country `tag` (`history/countries/<TAG> - *.txt`).
pub fn country_file(install: &Path, tag: &str) -> Option<std::path::PathBuf> {
    crate::game::files(&install.join("history/countries"), "txt")
        .into_iter()
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&format!("{tag} ")) || n == format!("{tag}.txt"))
        })
}

/// The DLC the install knows (`dlc_metadata/dlc_info/*.txt`, `name`).
pub fn known_dlcs(install: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for path in crate::game::files(&install.join("dlc_metadata/dlc_info"), "txt") {
        for node in crate::game::script(&path) {
            for dlc in block(&node.value) {
                if let Some(name) = crate::game::child(block(&dlc.value), "name").and_then(text)
                    && !out.contains(&name)
                {
                    out.push(name);
                }
            }
        }
    }
    out
}
