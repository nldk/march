//! Map files the state layout changes (Studio part 5), written whole:
//! `map/buildings.txt` (building positions, each line naming its state),
//! `map/definition.csv` (a province's terrain) and `map/supplyareas`.
//! Each is written only when its content changed; two mods changing one
//! of these files clash (the later one wins whole).

use crate::states_layout::{MapFacts, StateLayout};
use march_map::{ProvinceId, ProvinceKind, StateId};
use march_pdx::{PdxNode, PdxValue};
use std::collections::{BTreeMap, BTreeSet};

/// How far (in pixels) a building line standing outside its state's
/// provinces (a floating harbour at sea) looks for one of them.
const NEAR: i64 = 12;

/// One line of `buildings.txt`: `state;type;x;y;z;rotation;adjacent_sea`.
#[derive(Debug, Clone)]
struct Line {
    fields: Vec<String>,
    state: StateId,
    x: f64,
    z: f64,
}

impl Line {
    fn parse(text: &str) -> Option<Line> {
        let fields: Vec<String> = text.trim().split(';').map(str::to_owned).collect();
        if fields.len() < 5 {
            return None;
        }
        Some(Line {
            state: fields[0].trim().parse().ok()?,
            x: fields[2].trim().parse().ok()?,
            z: fields[4].trim().parse().ok()?,
            fields,
        })
    }

    fn kind(&self) -> &str {
        &self.fields[1]
    }

    fn text(&self) -> String {
        let mut f = self.fields.clone();
        f[0] = self.state.to_string();
        f.join(";")
    }
}

/// `map/buildings.txt` after the layout: every line's state is the final
/// state of the province it stands on (rows of `z` count from the bottom
/// of the map); a line outside its state's provinces follows the nearest
/// of them. Then every changed or new state gets exactly the number of
/// lines each game state has of a per-state type (`air_base` 1,
/// `arms_factory` 6, …): extra lines that moved in go, missing ones are
/// copied from the state it took most provinces from (for a game state
/// that lost some: its own) and put at the centres of its provinces,
/// largest first and in turn (not on its lakes). `None` when nothing
/// changed.
pub fn buildings(text: &str, map: &MapFacts, layout: &StateLayout) -> Option<String> {
    let raster = map.raster.as_ref()?;
    let game_state = map.state_of();
    let mut lines: Vec<Option<Line>> = text.lines().map(Line::parse).collect();
    let raw: Vec<&str> = text.lines().collect();
    let original: Vec<Option<Line>> = lines.clone();

    // Per-state types: every game state has the same count.
    let mut counts: BTreeMap<&str, BTreeMap<StateId, usize>> = BTreeMap::new();
    for l in original.iter().flatten() {
        *counts
            .entry(l.kind())
            .or_default()
            .entry(l.state)
            .or_default() += 1;
    }
    let per_state: BTreeMap<String, usize> = counts
        .iter()
        .filter_map(|(kind, by_state)| {
            let mut n = map
                .states
                .keys()
                .map(|s| by_state.get(s).copied().unwrap_or(0));
            let first = n.next()?;
            (first > 0 && n.all(|c| c == first)).then(|| (kind.to_string(), first))
        })
        .collect();

    // Lines follow their province.
    let row = |z: f64| raster.height as i64 - 1 - z.floor() as i64;
    let province_near = |l: &Line| -> Option<ProvinceId> {
        let (cx, cy) = (l.x.floor() as i64, row(l.z));
        let at = |x: i64, y: i64| -> Option<ProvinceId> {
            if y < 0 {
                return None;
            }
            let w = raster.width as i64;
            raster.at(x.rem_euclid(w) as u32, y as u32)
        };
        let ours = |p: ProvinceId| game_state.get(&p) == Some(&l.state);
        if let Some(p) = at(cx, cy).filter(|p| ours(*p)) {
            return Some(p);
        }
        for r in 1..=NEAR {
            for d in -r..=r {
                for (x, y) in [
                    (cx + d, cy - r),
                    (cx + d, cy + r),
                    (cx - r, cy + d),
                    (cx + r, cy + d),
                ] {
                    if let Some(p) = at(x, y).filter(|p| ours(*p)) {
                        return Some(p);
                    }
                }
            }
        }
        None
    };
    let touched: BTreeSet<StateId> = layout
        .changed
        .iter()
        .copied()
        .chain(layout.new_states.iter().map(|n| n.id))
        .collect();
    for l in lines.iter_mut().flatten() {
        if !touched.contains(&l.state) {
            continue;
        }
        if let Some(to) = province_near(l).and_then(|p| layout.state_of.get(&p)) {
            l.state = *to;
        }
    }

    // Per-state counts.
    let centres = raster.centres();
    let mut appended: Vec<Line> = Vec::new();
    for s in &touched {
        for (kind, n) in &per_state {
            let mine: Vec<usize> = lines
                .iter()
                .enumerate()
                .filter_map(|(i, l)| {
                    l.as_ref()
                        .filter(|l| l.state == *s && l.kind() == kind)
                        .map(|_| i)
                })
                .collect();
            if mine.len() > *n {
                // Keep the state's own lines first, then those moved in.
                let mut order = mine.clone();
                order.sort_by_key(|i| original[*i].as_ref().map(|o| o.state != *s));
                for i in order.into_iter().skip(*n) {
                    lines[i] = None;
                }
            } else if mine.len() < *n {
                let Some(donor) = layout.main_donor(*s) else {
                    continue;
                };
                // The centres of its provinces, largest first (ties: the
                // lowest id); the missing lines take them in turn.
                let mut spots: Vec<(u32, ProvinceId, [u32; 2])> = layout
                    .provinces_of(map, *s)
                    .into_iter()
                    .filter_map(|p| centres.get(&p).map(|(n, at)| (*n, p, *at)))
                    .collect();
                spots.sort_by_key(|(n, p, _)| (std::cmp::Reverse(*n), *p));
                // Not on its lakes (every state has land: E1392, E1393).
                if spots
                    .iter()
                    .any(|(_, p, _)| map.kinds.get(p) == Some(&ProvinceKind::Land))
                {
                    spots.retain(|(_, p, _)| map.kinds.get(p) != Some(&ProvinceKind::Lake));
                }
                if spots.is_empty() {
                    continue;
                }
                let sources: Vec<&Line> = original
                    .iter()
                    .flatten()
                    .filter(|o| o.state == donor && o.kind() == kind)
                    .collect();
                for k in 0..(*n - mine.len()) {
                    let Some(src) = sources.get(k % sources.len().max(1)) else {
                        break;
                    };
                    let at = spots[k % spots.len()].2;
                    let mut copy = (*src).clone();
                    copy.state = *s;
                    copy.x = at[0] as f64 + 0.5;
                    copy.z = (raster.height - 1 - at[1]) as f64 + 0.5;
                    copy.fields[2] = format!("{:.2}", copy.x);
                    copy.fields[4] = format!("{:.2}", copy.z);
                    appended.push(copy);
                }
            }
        }
    }

    // No header line: the game's own file has no comments, and nothing
    // says its reader skips them.
    let mut out = String::new();
    let mut changed = !appended.is_empty();
    for (i, text) in raw.iter().enumerate() {
        match (&lines[i], &original[i]) {
            (Some(l), Some(o)) => {
                changed |= l.state != o.state;
                out.push_str(&l.text());
                out.push('\n');
            }
            (None, Some(_)) => changed = true,
            _ => {
                out.push_str(text);
                out.push('\n');
            }
        }
    }
    for l in &appended {
        out.push_str(&l.text());
        out.push('\n');
    }
    changed.then_some(out)
}

/// `map/definition.csv` with each changed province's terrain (field 7).
/// `None` when no terrain differs from the game's.
pub fn definition(text: &str, terrain: &BTreeMap<ProvinceId, String>) -> Option<String> {
    if terrain.is_empty() {
        return None;
    }
    let mut changed = false;
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let mut f: Vec<&str> = line.split(';').collect();
        let id = f.first().and_then(|s| s.trim().parse::<ProvinceId>().ok());
        if let Some(t) = id.and_then(|id| terrain.get(&id))
            && f.len() > 6
            && f[6] != t
        {
            f[6] = t;
            changed = true;
            out.push_str(&f.join(";"));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    changed.then_some(out)
}

/// The supply area files (path, text) after the layout: each new state
/// joins the supply area of the state it took most provinces from.
/// Returns only the files that changed, whole.
pub fn supply_areas(files: &[(String, String)], layout: &StateLayout) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (rel, text) in files {
        let (mut nodes, _) =
            march_pdx::reader::read_script_verbatim(text, march_diagnostics::FileId(0));
        let mut changed = false;
        for n in &layout.new_states {
            let Some(donor) = layout.main_donor(n.id) else {
                continue;
            };
            for area in nodes.iter_mut() {
                let PdxValue::Block(body) = &mut area.value else {
                    continue;
                };
                let Some(PdxValue::Block(states)) = body
                    .iter_mut()
                    .find(|c| c.key.eq_ignore_ascii_case("states"))
                    .map(|c| &mut c.value)
                else {
                    continue;
                };
                let has = |v: &PdxValue, id: u32| matches!(v, PdxValue::Int(i) if *i == id as i64);
                if states.iter().any(|s| has(&s.value, donor))
                    && !states.iter().any(|s| has(&s.value, n.id))
                {
                    states.push(PdxNode::bare(PdxValue::Int(n.id as i64)));
                    changed = true;
                }
            }
        }
        if changed {
            out.push((rel.clone(), march_pdx::write_script(&nodes)));
        }
    }
    out
}

/// The map files the layout changes, read from the build's game files
/// (the definitions file named by `map/default.map`).
pub(crate) fn files(
    build: &march_ir::ir::BuildContext,
    map: &MapFacts,
    layout: &StateLayout,
) -> Vec<march_ir::ir::OutputFile> {
    let game = &build.game_files;
    let read = |rel: &str| {
        game.file(rel)
            .and_then(|p| crate::game::read_text(&p))
            .map(|t| t.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(t))
    };
    let whole = |path: String, text: String| march_ir::ir::OutputFile {
        path,
        nodes: vec![PdxNode::raw(text)],
    };
    let mut out = Vec::new();
    let moved = !layout.changed.is_empty() || !layout.new_states.is_empty();
    if moved
        && let Some(text) = read("map/buildings.txt")
        && let Some(t) = buildings(&text, map, layout)
    {
        out.push(whole("map/buildings.txt".into(), t));
    }
    if !layout.terrain.is_empty() {
        let name = if map.definitions.is_empty() {
            "definition.csv"
        } else {
            map.definitions.as_str()
        };
        let rel = format!("map/{name}");
        if let Some(t) = read(&rel).and_then(|text| definition(&text, &layout.terrain)) {
            out.push(whole(rel, t));
        }
    }
    if !layout.new_states.is_empty() {
        let areas: Vec<(String, String)> = game
            .folder("map/supplyareas")
            .into_iter()
            .filter_map(|(rel, path)| Some((rel, crate::game::read_text(&path)?)))
            .collect();
        for (rel, text) in supply_areas(&areas, layout) {
            out.push(whole(rel, text));
        }
    }
    out
}
