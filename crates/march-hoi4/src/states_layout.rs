//! The state layout of a build (Studio part 5): which state every
//! province ends up in, from the game's assignment and the mod's `state`
//! declarations, `provinces += / -=` of game state setups and `province`
//! changes, with its checks (E1390–E1396, E1399, E1323, E1324,
//! W1390–W1393).

use march_codegen::lower_arg;
use march_diagnostics::{Diagnostic, FileId, Span};
use march_ir::GameFiles;
use march_ir::ir::{EntryOp, IrArg, IrBlock, IrDecl};
use march_map::{ProvinceId, ProvinceKind, StateId};
use march_pdx::PdxValue;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

/// A province put in two states.
pub const IN_TWO_STATES: &str = "E1390";
/// A land province left in no state.
pub const IN_NO_STATE: &str = "E1391";
/// A game state left with no provinces, or only lakes.
pub const GAME_STATE_EMPTY: &str = "E1392";
/// A new state with no provinces, or only lakes.
pub const NEW_STATE_EMPTY: &str = "E1393";
/// A sea province in a state.
pub const SEA_IN_STATE: &str = "E1394";
/// A new state without `category`.
pub const NO_CATEGORY: &str = "E1395";
/// A province given terrain twice.
pub const TERRAIN_TWICE: &str = "E1396";
/// A state's provinces do not all touch.
pub const NOT_TOUCHING: &str = "W1390";
/// A new state without `owner`.
pub const NO_OWNER: &str = "W1391";
/// `provinces -= [...]` of a province the game state does not hold.
pub const NOT_IN_STATE: &str = "W1392";
/// A new state without `name`.
pub const NO_NAME: &str = "W1393";
/// `provinces -= [...]` in a new state.
pub const NEW_STATE_MINUS: &str = "E1399";
/// Water terrain on a land province, or land terrain on a sea or lake.
pub const TERRAIN_KIND: &str = "E1323";
/// Victory points or province buildings in a state for a province that is
/// not in it (moved out).
pub const NOT_ITS_PROVINCE: &str = "E1324";

/// What the layout needs to know about the game's map.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MapFacts {
    /// Every province of the map with its kind.
    pub kinds: BTreeMap<ProvinceId, ProvinceKind>,
    /// The game's states (after the variant's mods) and their provinces,
    /// in file order.
    pub states: BTreeMap<StateId, Vec<ProvinceId>>,
    /// Provinces each province touches (sorted).
    pub neighbours: BTreeMap<ProvinceId, Vec<ProvinceId>>,
    /// The file each game state is in (as the build sees the game files).
    pub state_files: BTreeMap<StateId, (String, PathBuf)>,
    /// The province map (`map/provinces.bmp`), when read.
    pub raster: Option<Raster>,
    /// The definitions file's name in `map/` (`definition.csv`).
    pub definitions: String,
    /// Terrain categories for water provinces: `is_water = yes` in
    /// `common/terrain`, and those the definitions give sea and lake
    /// provinces (`ocean`, `lakes`).
    pub water_terrain: BTreeSet<String>,
}

/// Province ids by pixel, rows from the top.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub ids: Vec<ProvinceId>,
}

impl Raster {
    /// The province at a pixel (rows from the top); `None` outside.
    pub fn at(&self, x: u32, y: u32) -> Option<ProvinceId> {
        (x < self.width && y < self.height)
            .then(|| self.ids[(y * self.width + x) as usize])
            .filter(|&p| p != 0)
    }

    /// Per province: its pixel count and the pixel nearest the mean of its
    /// pixels (a pixel of the province, rows from the top).
    pub fn centres(&self) -> BTreeMap<ProvinceId, (u32, [u32; 2])> {
        let mut sums: BTreeMap<ProvinceId, (u64, u64, u64)> = BTreeMap::new();
        for (i, &p) in self.ids.iter().enumerate() {
            if p == 0 {
                continue;
            }
            let (x, y) = (i as u64 % self.width as u64, i as u64 / self.width as u64);
            let s = sums.entry(p).or_default();
            s.0 += 1;
            s.1 += x;
            s.2 += y;
        }
        let mut best: BTreeMap<ProvinceId, (u64, [u32; 2])> = BTreeMap::new();
        for (i, &p) in self.ids.iter().enumerate() {
            let Some(&(n, sx, sy)) = sums.get(&p) else {
                continue;
            };
            let (x, y) = (i as u64 % self.width as u64, i as u64 / self.width as u64);
            let (mx, my) = (sx as f64 / n as f64, sy as f64 / n as f64);
            let d = ((x as f64 - mx).powi(2) + (y as f64 - my).powi(2)) as u64;
            let e = best.entry(p).or_insert((u64::MAX, [0, 0]));
            if d < e.0 {
                *e = (d, [x as u32, y as u32]);
            }
        }
        best.into_iter()
            .map(|(p, (_, at))| (p, (sums[&p].0 as u32, at)))
            .collect()
    }
}

/// The ids of the states in `history/states` as the build sees the game
/// files (after the variant's mods).
pub fn state_ids(files: &GameFiles) -> Vec<StateId> {
    let mut out = Vec::new();
    for (_, path) in files.folder("history/states") {
        let Some(text) = crate::game::read_text(&path) else {
            continue;
        };
        for node in march_pdx::reader::read_script(&text, FileId(0)).0 {
            if let PdxValue::Block(body) = &node.value
                && node.key.eq_ignore_ascii_case("state")
                && let Some(id) = crate::game::child(body, "id")
                    .and_then(crate::game::scalar)
                    .and_then(|s| s.parse::<StateId>().ok())
            {
                out.push(id);
            }
        }
    }
    out
}

impl MapFacts {
    /// Reads the map as the build sees the game files: `map/default.map`
    /// names the definitions, province map and adjacencies;
    /// `history/states` gives the states. `None` without an install.
    pub fn load(files: &GameFiles) -> Option<MapFacts> {
        files.install.as_ref()?;
        let default_map = files
            .file("map/default.map")
            .and_then(|p| crate::game::read_text(&p))
            .map(|t| march_pdx::reader::read_script(&t, FileId(0)).0)
            .unwrap_or_default();
        let name = |key: &str, default: &str| {
            crate::game::child(&default_map, key)
                .and_then(crate::game::scalar)
                .unwrap_or_else(|| default.to_string())
        };
        let mut warnings = Vec::new();
        let defs = files
            .file(&format!("map/{}", name("definitions", "definition.csv")))
            .map(|p| crate::map::read_definitions(&p, &mut warnings))
            .unwrap_or_default();
        let mut facts = MapFacts {
            definitions: name("definitions", "definition.csv"),
            ..MapFacts::default()
        };
        let mut by_colour: HashMap<[u8; 3], ProvinceId> = HashMap::new();
        for d in &defs {
            if d.id == 0 {
                continue;
            }
            facts.kinds.insert(d.id, d.kind);
            by_colour.entry(d.color).or_insert(d.id);
            if d.kind != ProvinceKind::Land && !d.terrain.is_empty() {
                facts.water_terrain.insert(d.terrain.clone());
            }
        }
        for (_, path) in files.folder("common/terrain") {
            let Some(text) = crate::game::read_text(&path) else {
                continue;
            };
            let nodes = march_pdx::reader::read_script(&text, FileId(0)).0;
            let Some(PdxValue::Block(categories)) = crate::game::child(&nodes, "categories") else {
                continue;
            };
            for c in categories {
                if let PdxValue::Block(body) = &c.value
                    && crate::game::child(body, "is_water")
                        .and_then(crate::game::scalar)
                        .is_some_and(|v| v == "yes")
                {
                    facts.water_terrain.insert(c.key.clone());
                }
            }
        }
        let mut neighbours: BTreeMap<ProvinceId, BTreeSet<ProvinceId>> = BTreeMap::new();
        let mut touch = |a: ProvinceId, b: ProvinceId| {
            if a != b && a != 0 && b != 0 {
                neighbours.entry(a).or_default().insert(b);
                neighbours.entry(b).or_default().insert(a);
            }
        };
        if let Some(image) = files
            .file(&format!("map/{}", name("provinces", "provinces.bmp")))
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| march_map::read_bmp(&b).ok())
        {
            let ids: Vec<ProvinceId> = image
                .pixels
                .iter()
                .map(|c| by_colour.get(c).copied().unwrap_or(0))
                .collect();
            let (w, h) = (image.width as usize, image.height as usize);
            for y in 0..h {
                for x in 0..w {
                    let p = ids[y * w + x];
                    // Right (wrapping round the map) and down.
                    touch(p, ids[y * w + (x + 1) % w]);
                    if y + 1 < h {
                        touch(p, ids[(y + 1) * w + x]);
                    }
                }
            }
            facts.raster = Some(Raster {
                width: image.width,
                height: image.height,
                ids,
            });
        }
        if let Some(p) = files.file(&format!("map/{}", name("adjacencies", "adjacencies.csv"))) {
            for a in crate::map::read_adjacencies(&p, &mut warnings) {
                touch(a.from, a.to);
            }
        }
        facts.neighbours = neighbours
            .into_iter()
            .map(|(p, ns)| (p, ns.into_iter().collect()))
            .collect();
        for (rel, path) in files.folder("history/states") {
            let Some(text) = crate::game::read_text(&path) else {
                continue;
            };
            for node in march_pdx::reader::read_script(&text, FileId(0)).0 {
                let PdxValue::Block(body) = &node.value else {
                    continue;
                };
                if !node.key.eq_ignore_ascii_case("state") {
                    continue;
                }
                let Some(id) = crate::game::child(body, "id")
                    .and_then(crate::game::scalar)
                    .and_then(|s| s.parse::<StateId>().ok())
                else {
                    continue;
                };
                let provinces = match crate::game::child(body, "provinces") {
                    Some(PdxValue::Block(items)) => items
                        .iter()
                        .filter_map(|n| crate::game::scalar(&n.value)?.parse().ok())
                        .collect(),
                    _ => Vec::new(),
                };
                facts.states.entry(id).or_insert(provinces);
                facts
                    .state_files
                    .entry(id)
                    .or_insert((rel.clone(), path.clone()));
            }
        }
        Some(facts)
    }

    /// [`MapFacts::load`], kept for the process: a build reads the map
    /// once for checking and once for lowering.
    pub fn cached(files: &GameFiles) -> Option<Arc<MapFacts>> {
        type Cache = Mutex<Option<(GameFiles, Arc<MapFacts>)>>;
        static CACHE: OnceLock<Cache> = OnceLock::new();
        let cache = CACHE.get_or_init(|| Mutex::new(None));
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((key, facts)) = guard.as_ref()
            && key == files
        {
            return Some(facts.clone());
        }
        let facts = Arc::new(MapFacts::load(files)?);
        *guard = Some((files.clone(), facts.clone()));
        Some(facts)
    }

    /// The game's state of each province.
    pub fn state_of(&self) -> BTreeMap<ProvinceId, StateId> {
        let mut out = BTreeMap::new();
        for (s, ps) in &self.states {
            for p in ps {
                out.entry(*p).or_insert(*s);
            }
        }
        out
    }
}

/// A new state of the mod.
#[derive(Debug, Clone, PartialEq)]
pub struct NewState {
    pub id: StateId,
    /// Its provinces, in the order listed.
    pub provinces: Vec<ProvinceId>,
    pub span: Span,
}

/// Where every province ends up.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StateLayout {
    /// The final state of every province in a state.
    pub state_of: BTreeMap<ProvinceId, StateId>,
    /// Game states whose province list changed.
    pub changed: BTreeSet<StateId>,
    pub new_states: Vec<NewState>,
    /// Moved provinces: (province, the game's state, its final state).
    pub moved: Vec<(ProvinceId, StateId, StateId)>,
    /// `province Province(n) { terrain = … }`.
    pub terrain: BTreeMap<ProvinceId, String>,
}

impl StateLayout {
    /// The final provinces of a state: a game state's kept provinces in
    /// the game's order, then the ones it gained (moved in, or a lake that
    /// was in no state; by province id); a new state's in its listed order.
    pub fn provinces_of(&self, map: &MapFacts, id: StateId) -> Vec<ProvinceId> {
        if let Some(n) = self.new_states.iter().find(|n| n.id == id) {
            return n.provinces.clone();
        }
        let mut out: Vec<ProvinceId> = map
            .states
            .get(&id)
            .into_iter()
            .flatten()
            .copied()
            .filter(|p| self.state_of.get(p) == Some(&id))
            .collect();
        for (p, s) in &self.state_of {
            if *s == id && !out.contains(p) {
                out.push(*p);
            }
        }
        out
    }

    /// Whether anything about provinces or terrain changed.
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.new_states.is_empty() && self.terrain.is_empty()
    }

    /// The state that gave a changed or new state most of its provinces
    /// (a game state that lost some: itself). Ties: the lowest id.
    pub fn main_donor(&self, id: StateId) -> Option<StateId> {
        let mut counts: BTreeMap<StateId, usize> = BTreeMap::new();
        for (_, from, to) in &self.moved {
            if *to == id {
                *counts.entry(*from).or_default() += 1;
            }
        }
        let best = counts.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)));
        match best {
            Some((s, _)) if self.new_states.iter().any(|n| n.id == id) => Some(*s),
            _ if self.changed.contains(&id) => Some(id),
            Some((s, _)) => Some(*s),
            None => None,
        }
    }
}

/// The province ids of a list value (`[Province(6446), …]`).
pub(crate) fn province_ids(arg: &IrArg) -> Vec<ProvinceId> {
    let v = lower_arg(arg, &crate::util::ctx());
    let items = match v {
        PdxValue::Block(nodes) => nodes.into_iter().map(|n| n.value).collect(),
        v => vec![v],
    };
    items
        .iter()
        .filter_map(|v| match v {
            PdxValue::Int(i) => u32::try_from(*i).ok(),
            other => march_codegen::key_text(other).parse().ok(),
        })
        .collect()
}

/// `(op, provinces, span)` of a declaration's `provinces` entries (a
/// plain `provinces = [...]` is a `Set`).
fn provinces_entries(d: &IrDecl) -> Vec<(EntryOp, Vec<ProvinceId>, Span)> {
    let mut out = Vec::new();
    if let Some(f) = d.fields.get("provinces") {
        out.push((EntryOp::Set, province_ids(&f.node), f.span));
    }
    if let Some(IrBlock::Entries(entries)) = d.blocks.get("provinces") {
        for e in entries {
            let ids = province_ids(e.value.as_ref().unwrap_or(&e.key));
            out.push((e.op, ids, e.span));
        }
    }
    out
}

/// A state's id from a declaration's generated id (a number).
fn state_id(d: &IrDecl) -> Option<StateId> {
    d.generated_id.parse().ok()
}

/// Resolves the layout: start from the game's assignment; a province
/// named in a new state's `provinces` or a game state's `+=` goes there;
/// `-=` takes it out (it must then be named elsewhere). `decls` are the
/// top-level `state`, `setup State(n)` and `province` declarations.
pub fn resolve(map: &MapFacts, decls: &[&IrDecl]) -> (StateLayout, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    let game = map.state_of();
    let mut layout = StateLayout {
        state_of: game.clone(),
        ..StateLayout::default()
    };
    // Province → (target state, span) of its first claim.
    let mut claims: BTreeMap<ProvinceId, (StateId, Span)> = BTreeMap::new();
    let mut removals: Vec<(ProvinceId, StateId, Span)> = Vec::new();
    let mut terrain_spans: BTreeMap<ProvinceId, Span> = BTreeMap::new();
    let claim = |p: ProvinceId,
                 to: StateId,
                 span: Span,
                 claims: &mut BTreeMap<ProvinceId, (StateId, Span)>,
                 diags: &mut Vec<Diagnostic>| {
        match map.kinds.get(&p) {
            Some(ProvinceKind::Sea) => {
                diags.push(Diagnostic::error(
                    SEA_IN_STATE,
                    format!("province {p} is a sea province: only land and lake provinces can be in a state"),
                    span,
                ));
                return;
            }
            None if !map.kinds.is_empty() => {
                diags.push(Diagnostic::error(
                    SEA_IN_STATE,
                    format!("the map has no province {p}"),
                    span,
                ));
                return;
            }
            _ => {}
        }
        match claims.get(&p) {
            Some((other, _)) if *other == to => {}
            Some((_, first)) => diags.push(
                Diagnostic::error(
                    IN_TWO_STATES,
                    format!("province {p} is put in two states; a province is in exactly one"),
                    span,
                )
                .with_label(*first, "also put in a state here"),
            ),
            None => {
                claims.insert(p, (to, span));
            }
        }
    };
    for d in decls {
        match d.construct.as_str() {
            "state" => {
                let Some(id) = state_id(d) else { continue };
                let mut provinces = Vec::new();
                for (op, ids, span) in provinces_entries(d) {
                    if op == EntryOp::Sub {
                        diags.push(
                            Diagnostic::error(
                                NEW_STATE_MINUS,
                                "a new state's provinces are listed whole: `provinces -= [...]` takes nothing out of it",
                                span,
                            )
                            .with_help("write the list it has: `provinces = [Province(…), …]`; a province leaves the state it was in by being listed in another"),
                        );
                        continue;
                    }
                    for p in ids {
                        claim(p, id, span, &mut claims, &mut diags);
                        if !provinces.contains(&p) {
                            provinces.push(p);
                        }
                    }
                }
                if !d.fields.contains_key("category") {
                    diags.push(Diagnostic::error(
                        NO_CATEGORY,
                        "a new state needs its category: `category = rural` (common/state_category)",
                        d.span,
                    ));
                }
                if !d.fields.contains_key("name") {
                    diags.push(
                        Diagnostic::warning(
                            NO_NAME,
                            "this new state has no name: the game shows its MARCH name",
                            d.span,
                        )
                        .with_help("add `name = \"…\"` (its localisation `STATE_<id>`)"),
                    );
                }
                if !d.fields.contains_key("owner") {
                    diags.push(
                        Diagnostic::warning(
                            NO_OWNER,
                            "this new state has no owner: nobody owns it when the game starts",
                            d.span,
                        )
                        .with_help("add `owner = <tag>` (and `cores += [<tag>]`)"),
                    );
                }
                layout.new_states.push(NewState {
                    id,
                    provinces,
                    span: d.span,
                });
            }
            "setup" => {
                let Some(id) = state_id(d) else { continue };
                for (op, ids, span) in provinces_entries(d) {
                    for p in ids {
                        match op {
                            EntryOp::Sub => removals.push((p, id, span)),
                            // `=` is E1397 (lowering); treated as `+=`.
                            _ => claim(p, id, span, &mut claims, &mut diags),
                        }
                    }
                }
            }
            "province" => {
                let Ok(p) = d.generated_id.parse::<ProvinceId>() else {
                    continue;
                };
                let Some(t) = d.fields.get("terrain") else {
                    continue;
                };
                if let Some(first) = terrain_spans.get(&p) {
                    diags.push(
                        Diagnostic::error(
                            TERRAIN_TWICE,
                            format!("province {p} is given its terrain twice"),
                            t.span,
                        )
                        .with_label(*first, "first given here"),
                    );
                    continue;
                }
                terrain_spans.insert(p, t.span);
                let v = lower_arg(&t.node, &crate::util::ctx());
                let terrain = march_codegen::key_text(&v);
                if !map.water_terrain.is_empty() {
                    let water = map.water_terrain.contains(&terrain);
                    let wrong = match map.kinds.get(&p) {
                        Some(ProvinceKind::Land) if water => {
                            Some("a land province: its terrain is a land category")
                        }
                        Some(ProvinceKind::Sea | ProvinceKind::Lake) if !water => Some(
                            "a water province: its terrain is a water category (`ocean`, `lakes`)",
                        ),
                        _ => None,
                    };
                    if let Some(why) = wrong {
                        diags.push(Diagnostic::error(
                            TERRAIN_KIND,
                            format!("terrain `{terrain}` does not fit province {p}: it is {why}"),
                            t.span,
                        ));
                    }
                }
                layout.terrain.insert(p, terrain);
            }
            _ => {}
        }
    }
    for (p, from, span) in removals {
        if game.get(&p) != Some(&from) {
            let where_ = match game.get(&p) {
                Some(s) => format!("state {s}"),
                None => "no state".to_owned(),
            };
            diags.push(
                Diagnostic::warning(
                    NOT_IN_STATE,
                    format!("province {p} is not in state {from} but in {where_}: `-=` takes nothing out"),
                    span,
                )
                .with_help("name the state the province is in, or drop it from the list"),
            );
            continue;
        }
        if claims.contains_key(&p) {
            continue;
        }
        if game.get(&p) == Some(&from) {
            layout.state_of.remove(&p);
            if map.kinds.get(&p) != Some(&ProvinceKind::Lake) {
                diags.push(
                    Diagnostic::error(
                        IN_NO_STATE,
                        format!("province {p} leaves state {from} for no other state"),
                        span,
                    )
                    .with_help("a land province is in exactly one state: name it in the state it goes to (`provinces += [...]` or a new state's `provinces`)"),
                );
            }
        }
    }
    for (p, (to, _)) in &claims {
        layout.state_of.insert(*p, *to);
    }
    // Moves, and which game states changed.
    for (p, to) in &layout.state_of {
        let from = game.get(p).copied();
        if from != Some(*to) {
            if let Some(from) = from {
                layout.moved.push((*p, from, *to));
                layout.changed.insert(from);
            }
            if map.states.contains_key(to) {
                layout.changed.insert(*to);
            }
        }
    }
    for (p, from) in &game {
        if !layout.state_of.contains_key(p) {
            layout.changed.insert(*from);
        }
    }
    // Every state has land: one of only lakes is of no use to the game
    // (nothing to build on or move into; the game has none). Without the
    // map, any province counts.
    let land = |ps: &[ProvinceId]| {
        map.kinds.is_empty()
            || ps
                .iter()
                .any(|p| map.kinds.get(p) == Some(&ProvinceKind::Land))
    };
    // Every game state keeps a land province.
    for id in &layout.changed {
        let ps = layout.provinces_of(map, *id);
        if ps.is_empty() || !land(&ps) {
            let span = layout
                .moved
                .iter()
                .find(|(_, from, _)| from == id)
                .and_then(|(p, _, _)| claims.get(p).map(|c| c.1))
                .or_else(|| decls.first().map(|d| d.span))
                .unwrap_or(march_diagnostics::Span::new(
                    march_diagnostics::FileId(0),
                    0,
                    0,
                ));
            diags.push(
                Diagnostic::error(
                    GAME_STATE_EMPTY,
                    if ps.is_empty() {
                        format!("state {id} of the game is left without provinces")
                    } else {
                        format!("state {id} of the game is left with only lakes")
                    },
                    span,
                )
                .with_help("the game needs every state number: move a province back, or merge the other way (move the other state's provinces into this one)"),
            );
        }
    }
    for n in &layout.new_states {
        if n.provinces.is_empty() {
            diags.push(Diagnostic::error(
                NEW_STATE_EMPTY,
                "a new state needs at least one province: `provinces = [Province(…)]`",
                n.span,
            ));
        } else if !land(&n.provinces) {
            diags.push(
                Diagnostic::error(
                    NEW_STATE_EMPTY,
                    "a new state needs a land province: a state of only lakes has nothing to build on or move into",
                    n.span,
                )
                .with_help("add a land province; lakes can join the state beside it"),
            );
        }
    }
    for d in decls {
        if matches!(d.construct.as_str(), "state" | "setup")
            && let Some(id) = state_id(d)
        {
            foreign_provinces(d, id, &layout, &mut diags);
        }
    }
    // Provinces of a changed or new state should touch.
    if !map.neighbours.is_empty() {
        let states: Vec<(StateId, Span)> = layout
            .new_states
            .iter()
            .map(|n| (n.id, n.span))
            .chain(layout.changed.iter().map(|id| {
                let span = decls
                    .iter()
                    .find(|d| d.construct == "setup" && state_id(d) == Some(*id))
                    .map(|d| d.span)
                    .or_else(|| {
                        layout
                            .moved
                            .iter()
                            .find(|(_, from, to)| from == id || to == id)
                            .and_then(|(p, _, _)| claims.get(p).map(|c| c.1))
                    })
                    .unwrap_or(march_diagnostics::Span::new(
                        march_diagnostics::FileId(0),
                        0,
                        0,
                    ));
                (*id, span)
            }))
            .collect();
        for (id, span) in states {
            let ps = layout.provinces_of(map, id);
            // A game state the game itself splits (islands) warns only
            // when the mod splits it further.
            let before = map.states.get(&id).map_or(1, |g| groups(map, g).max(1));
            if groups(map, &ps) > before {
                diags.push(
                    Diagnostic::warning(
                        NOT_TOUCHING,
                        format!("the provinces of state {id} do not all touch"),
                        span,
                    )
                    .with_help("the game allows it, but it is usually a mistake"),
                );
            }
        }
    }
    (layout, diags)
}

/// How many groups of touching provinces `ps` form (empty: none).
fn groups(map: &MapFacts, ps: &[ProvinceId]) -> usize {
    let set: BTreeSet<ProvinceId> = ps.iter().copied().collect();
    let mut seen = BTreeSet::new();
    let mut count = 0;
    for first in &set {
        if !seen.insert(*first) {
            continue;
        }
        count += 1;
        let mut stack = vec![*first];
        while let Some(p) = stack.pop() {
            for n in map.neighbours.get(&p).into_iter().flatten() {
                if set.contains(n) && seen.insert(*n) {
                    stack.push(*n);
                }
            }
        }
    }
    count
}

/// E1324: the victory points and province buildings a state's
/// declaration (and its `at` / `withDlc` sections) gives provinces that
/// end in another state.
fn foreign_provinces(d: &IrDecl, id: StateId, layout: &StateLayout, diags: &mut Vec<Diagnostic>) {
    let check = |p: ProvinceId, what: &str, span: Span, diags: &mut Vec<Diagnostic>| {
        if let Some(now) = layout.state_of.get(&p).filter(|s| **s != id) {
            diags.push(
                Diagnostic::error(
                    NOT_ITS_PROVINCE,
                    format!(
                        "province {p} is in state {now}, not in state {id}: its {what} belong there"
                    ),
                    span,
                )
                .with_help(format!("give them in the declaration of state {now}")),
            );
        }
    };
    if let Some(IrBlock::Entries(entries)) = d.blocks.get("victoryPoints") {
        for e in entries.iter().filter(|e| e.op == EntryOp::Set) {
            for p in province_ids(&e.key) {
                check(p, "victory points", e.span, diags);
            }
        }
    }
    for c in &d.children {
        match c.construct.as_str() {
            "provinceBuildings" => {
                if let Ok(p) = c.generated_id.parse() {
                    check(p, "province buildings", c.span, diags);
                }
            }
            "at" | "withDlc" | "withoutDlc" => foreign_provinces(c, id, layout, diags),
            _ => {}
        }
    }
}
