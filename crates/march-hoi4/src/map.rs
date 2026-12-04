//! The HOI4 map for MARCH Studio (`GamePack::map_source`, contract 2 §7):
//! reads `map/` (named by `map/default.map`), `history/states`,
//! `map/strategicregions`, `common/country_tags`, `common/countries` and the
//! English localisation into a `march_map::MapInput`. Files are read
//! tolerantly: bad lines and script errors become warnings.

use crate::game::{child, countries, english_loc, files, read_text, scalar};
use march_diagnostics::FileId;
use march_map::{
    Adjacency, AdjacencyKind, Country, MapError, MapInput, MapLook, MapSource, MapWarning,
    ProvinceDef, ProvinceKind, Railway, Region, State, StateId, read_bmp,
};
use march_pdx::reader::read_script;
use march_pdx::{PdxNode, PdxValue};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The bookmark the setup is read for: history entries dated on or before
/// it are applied (1936.1.1, the first start date).
const START_DATE: Date = (1936, 1, 1);

/// Year, month, day.
type Date = (i64, i64, i64);

pub(crate) struct Hoi4Map;

/// File names from `map/default.map`.
pub(crate) struct MapFiles {
    pub(crate) definitions: String,
    provinces: String,
    adjacencies: String,
    pub(crate) continent: String,
    heightmap: String,
    rivers: String,
}

pub(crate) fn map_files(install: &Path) -> MapFiles {
    let nodes = read_text(&install.join("map/default.map"))
        .map(|t| read_script(&t, FileId(0)).0)
        .unwrap_or_default();
    let get = |key: &str, default: &str| {
        child(&nodes, key)
            .and_then(scalar)
            .unwrap_or_else(|| default.to_string())
    };
    MapFiles {
        definitions: get("definitions", "definition.csv"),
        provinces: get("provinces", "provinces.bmp"),
        adjacencies: get("adjacencies", "adjacencies.csv"),
        continent: get("continent", "continent.txt"),
        heightmap: get("heightmap", "heightmap.bmp"),
        rivers: get("rivers", "rivers.bmp"),
    }
}

impl MapSource for Hoi4Map {
    fn version(&self, install: &Path) -> Option<String> {
        crate::docs::game_version(install).ok().flatten()
    }

    fn inputs(&self, install: &Path) -> Vec<PathBuf> {
        let f = map_files(install);
        let map = install.join("map");
        vec![
            install.join("launcher-settings.json"),
            map.join("default.map"),
            map.join(f.definitions),
            map.join(f.provinces),
            map.join(f.adjacencies),
            map.join(f.continent),
            map.join("strategicregions"),
            map.join("supply_nodes.txt"),
            map.join("railways.txt"),
            install.join("history/states"),
            install.join("common/country_tags"),
            install.join("common/countries"),
            install.join("history/countries"),
            install.join("localisation/english"),
        ]
    }

    fn look(&self, install: &Path) -> MapLook {
        let f = map_files(install);
        let map = install.join("map");
        let found = |p: PathBuf| p.is_file().then_some(p);
        MapLook {
            colormap: found(map.join("terrain/colormap_rgb_cityemissivemask_a.dds")),
            water_colormap: found(map.join("terrain/colormap_water_0.dds")),
            heightmap: found(map.join(f.heightmap)),
            rivers: found(map.join(f.rivers)),
            // The sea surface in heightmap.bmp (grey level 95 of 255).
            sea_level: Some(95.0 / 255.0),
        }
    }

    fn read(&self, install: &Path) -> Result<MapInput, MapError> {
        let f = map_files(install);
        let map = install.join("map");
        // The parts are independent; reading them in parallel roughly halves
        // a cold load.
        std::thread::scope(|s| {
            let loc = s.spawn(|| english_loc(install));
            let states = s.spawn(|| read_states(install));
            let regions = s.spawn(|| read_regions(install));
            let countries = s.spawn(|| read_countries(install));
            let bitmap_path = map.join(&f.provinces);
            let bytes = std::fs::read(&bitmap_path).map_err(|source| MapError::Io {
                path: bitmap_path,
                source,
            })?;
            let image = read_bmp(&bytes)?;
            let mut warnings = Vec::new();
            let provinces = read_definitions(&map.join(&f.definitions), &mut warnings);
            let adjacencies = read_adjacencies(&map.join(&f.adjacencies), &mut warnings);
            let continents = read_continents(&map.join(&f.continent));
            let supply_nodes = read_supply_nodes(&map.join("supply_nodes.txt"));
            let railways = read_railways(&map.join("railways.txt"));

            let loc = loc.join().expect("localisation thread");
            let (mut states, state_warnings) = states.join().expect("states thread");
            let mut regions = regions.join().expect("regions thread");
            let mut countries = countries.join().expect("countries thread");
            warnings.extend(state_warnings);
            for state in &mut states {
                state.name = loc.get(&state.key).cloned().unwrap_or(state.key.clone());
            }
            for region in &mut regions {
                region.name = loc.get(&region.key).cloned().unwrap_or(region.key.clone());
            }
            for country in &mut countries {
                country.name = loc
                    .get(&country.tag)
                    .or_else(|| loc.get(&format!("{}_DEF", country.tag)))
                    .cloned()
                    .unwrap_or(country.tag.clone());
            }
            Ok(MapInput {
                image,
                provinces,
                adjacencies,
                states,
                countries,
                regions,
                continents,
                wrap_x: true,
                supply_nodes,
                railways,
                warnings,
            })
        })
    }
}

fn source_warning(path: &Path, message: impl Into<String>) -> MapWarning {
    let file = path
        .components()
        .rev()
        .take(2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    MapWarning::Source {
        file,
        message: message.into(),
    }
}

/// `definition.csv`: `id;r;g;b;type;coastal;terrain;continent`.
pub(crate) fn read_definitions(path: &Path, warnings: &mut Vec<MapWarning>) -> Vec<ProvinceDef> {
    let Some(text) = read_text(path) else {
        warnings.push(source_warning(path, "cannot be read"));
        return Vec::new();
    };
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split(';').map(str::trim).collect();
        let num = |i: usize| f.get(i).and_then(|s| s.parse::<u32>().ok());
        let rgb = |i: usize| f.get(i).and_then(|s| s.parse::<u8>().ok());
        let (Some(id), Some(r), Some(g), Some(b), Some(kind)) =
            (num(0), rgb(1), rgb(2), rgb(3), f.get(4))
        else {
            warnings.push(source_warning(
                path,
                format!("line {}: not a province", n + 1),
            ));
            continue;
        };
        let kind = match kind.to_ascii_lowercase().as_str() {
            "sea" => ProvinceKind::Sea,
            "lake" => ProvinceKind::Lake,
            _ => ProvinceKind::Land,
        };
        out.push(ProvinceDef {
            id,
            color: [r, g, b],
            kind,
            coastal: f
                .get(5)
                .and_then(|s| match s.to_ascii_lowercase().as_str() {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                }),
            terrain: f.get(6).map(|s| s.to_string()).unwrap_or_default(),
            continent: num(7).unwrap_or(0),
        });
    }
    out
}

/// `adjacencies.csv`: `From;To;Type;Through;…`, ended by a `-1` line.
pub(crate) fn read_adjacencies(path: &Path, warnings: &mut Vec<MapWarning>) -> Vec<Adjacency> {
    let Some(text) = read_text(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let f: Vec<&str> = line.split(';').map(str::trim).collect();
        if f[0].is_empty() || f[0].starts_with('#') || f[0].parse::<i64>().is_err() {
            continue; // header, comment or blank
        }
        let id = |i: usize| f.get(i).and_then(|s| s.parse::<i64>().ok());
        let (Some(from), Some(to)) = (id(0), id(1)) else {
            warnings.push(source_warning(
                path,
                format!("line {}: not an adjacency", n + 1),
            ));
            continue;
        };
        if from < 0 {
            break;
        }
        let kind = match f.get(2).map(|s| s.to_ascii_lowercase()) {
            Some(k) if k == "impassable" => AdjacencyKind::Impassable,
            _ => AdjacencyKind::Crossing,
        };
        out.push(Adjacency {
            from: from as u32,
            to: to.max(0) as u32,
            kind,
            through: id(3).filter(|&t| t > 0).map(|t| t as u32),
        });
    }
    out
}

/// `supply_nodes.txt`: one hub per line, `<level> <province>`.
fn read_supply_nodes(path: &Path) -> Vec<u32> {
    let text = read_text(path).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let _level = it.next()?;
            it.next()?.parse().ok()
        })
        .collect()
}

/// `railways.txt`: one railway per line, `<level> <count> <province>…`.
fn read_railways(path: &Path) -> Vec<Railway> {
    let text = read_text(path).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let nums: Vec<u32> = l.split_whitespace().map_while(|w| w.parse().ok()).collect();
            let (&level, rest) = nums.split_first()?;
            let (&count, provinces) = rest.split_first()?;
            let provinces: Vec<u32> = provinces.iter().copied().take(count as usize).collect();
            (provinces.len() >= 2).then_some(Railway { level, provinces })
        })
        .collect()
}

/// `continent.txt`: `continents = { europe … }`.
pub(crate) fn read_continents(path: &Path) -> Vec<String> {
    let nodes = read_text(path)
        .map(|t| read_script(&t, FileId(0)).0)
        .unwrap_or_default();
    match child(&nodes, "continents") {
        Some(PdxValue::Block(items)) => items.iter().filter_map(|n| scalar(&n.value)).collect(),
        _ => Vec::new(),
    }
}

/// Script nodes of a file, with one warning per file that has errors.
fn script_of(path: &Path, warnings: &mut Vec<MapWarning>) -> Vec<PdxNode> {
    let Some(text) = read_text(path) else {
        warnings.push(source_warning(path, "cannot be read"));
        return Vec::new();
    };
    let (nodes, diags) = read_script(&text, FileId(0));
    if let Some(d) = diags.first() {
        warnings.push(source_warning(path, d.message.clone()));
    }
    nodes
}

fn number(value: &PdxValue) -> Option<f64> {
    match value {
        PdxValue::Int(i) => Some(*i as f64),
        PdxValue::Fixed(f) => Some(f.0 as f64 / 1000.0),
        _ => None,
    }
}

fn int(value: &PdxValue) -> Option<i64> {
    match value {
        PdxValue::Int(i) => Some(*i),
        PdxValue::Fixed(f) => Some(f.0 / 1000),
        _ => None,
    }
}

fn date(key: &str) -> Option<Date> {
    let mut parts = key.split('.').map(|p| p.parse::<i64>().ok());
    let d = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(d)
}

fn read_states(install: &Path) -> (Vec<State>, Vec<MapWarning>) {
    let mut warnings = Vec::new();
    let mut out = Vec::new();
    for path in files(&install.join("history/states"), "txt") {
        for node in script_of(&path, &mut warnings) {
            if let ("state", PdxValue::Block(body)) = (node.key.as_str(), &node.value) {
                match state(body) {
                    Some(s) => out.push(s),
                    None => warnings.push(source_warning(&path, "state without id")),
                }
            }
        }
    }
    (out, warnings)
}

fn state(body: &[PdxNode]) -> Option<State> {
    let id = child(body, "id").and_then(int).filter(|&i| i > 0)? as u32;
    let mut state = State {
        id,
        key: child(body, "name").and_then(scalar).unwrap_or_default(),
        manpower: child(body, "manpower").and_then(int).unwrap_or(0),
        category: child(body, "state_category").and_then(scalar),
        impassable: matches!(child(body, "impassable"), Some(PdxValue::Ident(y)) if y == "yes"),
        ..State::default()
    };
    if state.key.is_empty() {
        state.key = format!("STATE_{id}");
    }
    if let Some(PdxValue::Block(items)) = child(body, "provinces") {
        state.provinces = items
            .iter()
            .filter_map(|n| int(&n.value))
            .filter(|&p| p > 0)
            .map(|p| p as u32)
            .collect();
    }
    if let Some(PdxValue::Block(items)) = child(body, "resources") {
        for r in items {
            if let Some(n) = number(&r.value) {
                state.resources.insert(r.key.clone(), n);
            }
        }
    }
    if let Some(PdxValue::Block(history)) = child(body, "history") {
        apply_history(&mut state, history);
        let mut dated: Vec<(Date, &[PdxNode])> = history
            .iter()
            .filter_map(|n| match &n.value {
                PdxValue::Block(b) => Some((date(&n.key)?, b.as_slice())),
                _ => None,
            })
            .filter(|(d, _)| *d <= START_DATE)
            .collect();
        dated.sort_by_key(|(d, _)| *d);
        for (_, entries) in dated {
            apply_history(&mut state, entries);
        }
    }
    Some(state)
}

/// Whether a player with every DLC takes a branch with this `limit`:
/// `Some` when the limit is only DLC checks (`has_dlc`, and `NOT` / `OR` /
/// `AND` of them), `None` for any other condition (the branch is not
/// evaluated). The Studio shows the all-DLC game by default (spec part 4 §2).
fn all_dlc_limit(limit: &[PdxNode]) -> Option<bool> {
    let mut all = true;
    for n in limit {
        let v = match (n.key.to_ascii_lowercase().as_str(), &n.value) {
            ("has_dlc", _) => true,
            ("not", PdxValue::Block(b)) => {
                let inner: Option<Vec<bool>> = b
                    .iter()
                    .map(|x| all_dlc_limit(std::slice::from_ref(x)))
                    .collect();
                !inner?.into_iter().any(|x| x)
            }
            ("or", PdxValue::Block(b)) => {
                let inner: Option<Vec<bool>> = b
                    .iter()
                    .map(|x| all_dlc_limit(std::slice::from_ref(x)))
                    .collect();
                inner?.into_iter().any(|x| x)
            }
            ("and", PdxValue::Block(b)) => all_dlc_limit(b)?,
            _ => return None,
        };
        all &= v;
    }
    (!limit.is_empty()).then_some(all)
}

/// The branch of an `if` / `else_if` / `else` chain a player with every DLC
/// takes, starting at `entries[i]` (an `if`): its entries, and how many
/// nodes the chain spans. `None` entries: no branch is taken, or a
/// condition is not a DLC check.
fn dlc_branch(entries: &[PdxNode], i: usize) -> (Option<&[PdxNode]>, usize) {
    let mut taken: Option<&[PdxNode]> = None;
    let mut decided = false;
    let mut j = i;
    while let Some(n) = entries.get(j) {
        let key = n.key.to_ascii_lowercase();
        if (j == i && key != "if") || (j > i && key != "else_if" && key != "else") {
            break;
        }
        if let PdxValue::Block(b) = &n.value
            && !decided
        {
            let limit = b.iter().find(|x| x.key.eq_ignore_ascii_case("limit"));
            let take = match (key.as_str(), limit.map(|l| &l.value)) {
                ("else", _) => Some(true),
                (_, Some(PdxValue::Block(l))) => all_dlc_limit(l),
                _ => None,
            };
            match take {
                Some(true) => {
                    taken = Some(b.as_slice());
                    decided = true;
                }
                Some(false) => {}
                None => decided = true,
            }
        }
        j += 1;
    }
    (taken, j - i)
}

fn apply_history(state: &mut State, entries: &[PdxNode]) {
    let add = |list: &mut Vec<String>, tag: String| {
        if !list.contains(&tag) {
            list.push(tag);
        }
    };
    let mut i = 0;
    while let Some(node) = entries.get(i) {
        i += 1;
        if node.key.eq_ignore_ascii_case("if") {
            let (branch, len) = dlc_branch(entries, i - 1);
            i += len - 1;
            if let Some(b) = branch {
                let body: Vec<PdxNode> = b
                    .iter()
                    .filter(|x| !x.key.eq_ignore_ascii_case("limit"))
                    .cloned()
                    .collect();
                apply_history(state, &body);
            }
            continue;
        }
        let value = scalar(&node.value);
        match (node.key.as_str(), &node.value) {
            ("transfer_state_to", _) => {
                state.owner = value;
                state.controller = None;
            }
            ("owner", _) => state.owner = value,
            ("controller", _) => state.controller = value,
            ("add_core_of", _) => add(&mut state.cores, value.unwrap_or_default()),
            ("remove_core_of", _) => state.cores.retain(|c| Some(c) != value.as_ref()),
            ("add_claim_by", _) => add(&mut state.claims, value.unwrap_or_default()),
            ("remove_claim_by", _) => state.claims.retain(|c| Some(c) != value.as_ref()),
            ("buildings", PdxValue::Block(items)) => {
                for b in items {
                    match (&b.value, b.key.parse::<u32>()) {
                        (PdxValue::Block(inner), Ok(province)) => {
                            let slot = state.province_buildings.entry(province).or_default();
                            for x in inner {
                                if let Some(level) = int(&x.value) {
                                    slot.insert(x.key.clone(), level);
                                }
                            }
                        }
                        (v, _) => {
                            if let Some(level) = int(v) {
                                state.buildings.insert(b.key.clone(), level);
                            }
                        }
                    }
                }
            }
            ("victory_points", PdxValue::Block(items)) => {
                let nums: Vec<f64> = items.iter().filter_map(|n| number(&n.value)).collect();
                for pair in nums.as_chunks::<2>().0 {
                    state.victory_points.push((pair[0] as u32, pair[1]));
                }
            }
            _ => {}
        }
    }
}

fn read_regions(install: &Path) -> Vec<Region> {
    let mut out = Vec::new();
    let mut ignored = Vec::new();
    for path in files(&install.join("map/strategicregions"), "txt") {
        for node in script_of(&path, &mut ignored) {
            let ("strategic_region", PdxValue::Block(body)) = (node.key.as_str(), &node.value)
            else {
                continue;
            };
            let Some(id) = child(body, "id").and_then(int) else {
                continue;
            };
            let provinces = match child(body, "provinces") {
                Some(PdxValue::Block(items)) => items
                    .iter()
                    .filter_map(|n| int(&n.value))
                    .map(|p| p as u32)
                    .collect(),
                _ => Vec::new(),
            };
            out.push(Region {
                id: id as u32,
                key: child(body, "name").and_then(scalar).unwrap_or_default(),
                name: String::new(),
                provinces,
            });
        }
    }
    out.sort_by_key(|r| r.id);
    out
}

/// The colour in `nodes`: `color = { r g b }`, `color = rgb { … }` or
/// `color = hsv { h s v }` (0–1).
fn color(nodes: &[PdxNode]) -> Option<[u8; 3]> {
    let i = nodes.iter().position(|n| n.key == "color")?;
    let (model, items) = match &nodes[i].value {
        PdxValue::Block(items) => ("rgb".to_string(), items),
        PdxValue::Ident(model) => match nodes.get(i + 1) {
            Some(PdxNode {
                key,
                value: PdxValue::Block(items),
                ..
            }) if key.is_empty() => (model.to_ascii_lowercase(), items),
            _ => return None,
        },
        _ => return None,
    };
    let v: Vec<f64> = items.iter().filter_map(|n| number(&n.value)).collect();
    let [a, b, c] = v.get(..3)?.try_into().ok()?;
    let byte = |x: f64| (x.clamp(0.0, 255.0)).round() as u8;
    Some(match model.as_str() {
        "hsv" => {
            let [r, g, b] = hsv_to_rgb(a, b, c);
            [byte(r * 255.0), byte(g * 255.0), byte(b * 255.0)]
        }
        _ => [byte(a), byte(b), byte(c)],
    })
}

fn hsv_to_rgb(h: f64, s: f64, v: f64) -> [f64; 3] {
    let h = (h.rem_euclid(1.0)) * 6.0;
    let i = h.floor();
    let f = h - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    match i as u32 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

/// Countries from `common/country_tags` (no dynamic tags), coloured by
/// their country file, overridden by `common/countries/colors.txt`. Names
/// are filled in later from localisation.
fn read_countries(install: &Path) -> Vec<Country> {
    let common = install.join("common");
    let mut ignored = Vec::new();
    let overrides: HashMap<String, [u8; 3]> =
        script_of(&common.join("countries/colors.txt"), &mut ignored)
            .iter()
            .filter_map(|n| match &n.value {
                PdxValue::Block(body) => Some((n.key.clone(), color(body)?)),
                _ => None,
            })
            .collect();
    let capitals = capitals(install);
    countries(install, &HashMap::new())
        .into_iter()
        .map(|c| {
            let own = || {
                let file = c.props.get("file")?;
                color(&script_of(&common.join(file), &mut Vec::new()))
            };
            let color = overrides
                .get(&c.id)
                .copied()
                .or_else(own)
                .unwrap_or([128, 128, 128]);
            Country {
                capital: capitals.get(&c.id).copied(),
                tag: c.id,
                name: String::new(),
                color,
            }
        })
        .collect()
}

/// `capital = <state>` of each `history/countries/<TAG> - <name>.txt`.
fn capitals(install: &Path) -> HashMap<String, StateId> {
    let mut out = HashMap::new();
    let Ok(dir) = std::fs::read_dir(install.join("history/countries")) else {
        return out;
    };
    let mut files: Vec<PathBuf> = dir.flatten().map(|e| e.path()).collect();
    files.sort();
    for path in files {
        let Some(tag) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.split(['-', '.']).next())
            .map(str::trim)
            .filter(|t| t.len() == 3)
        else {
            continue;
        };
        let capital = script_of(&path, &mut Vec::new())
            .iter()
            .find(|n| n.key == "capital")
            .and_then(|n| number(&n.value))
            .filter(|v| *v > 0.0);
        if let Some(c) = capital {
            out.entry(tag.to_owned()).or_insert(c as StateId);
        }
    }
    out
}
