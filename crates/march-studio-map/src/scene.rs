//! The CPU side of a loaded map: lookup tables per province (colour and
//! info) that the shader reads, rebuilt when the mode or selection changes.

use crate::labels::{self, Labels, Moments};
use crate::modes::{self, MapMode};
use march_map::{Layered, Map, ProvinceId, StateId, StateOverride};
use std::collections::HashMap;
use std::sync::Arc;

/// Width of the lookup textures: province id `i` is texel
/// `(i % TABLE_WIDTH, i / TABLE_WIDTH)`.
pub const TABLE_WIDTH: u32 = 256;

/// [`Tables::info`] flag: a water province.
pub const FLAG_WATER: u32 = 1;
/// [`Tables::info`] flag: part of the selection.
pub const FLAG_SELECTED: u32 = 2;
/// [`Tables::info`] flag: no province (id without a definition).
pub const FLAG_NONE: u32 = 4;
/// [`Tables::info`] flag: part of the highlight (filter preview).
pub const FLAG_HIGHLIGHT: u32 = 8;

/// Size of the lookup textures for ids `0..id_bound`.
pub fn table_dims(id_bound: usize) -> (u32, u32) {
    let rows = (id_bound as u32).div_ceil(TABLE_WIDTH).max(1);
    (TABLE_WIDTH, rows)
}

/// Per-province lookup tables, `width * rows` long, indexed by province id.
#[derive(Debug, Clone, PartialEq)]
pub struct Tables {
    pub width: u32,
    pub rows: u32,
    /// Fill colour (RGBA, not premultiplied); alpha is how much it covers
    /// the base (the neutral land colour or the game's terrain).
    pub colors: Vec<[u8; 4]>,
    /// `[state, owner index, group, flags]`: borders are drawn where the
    /// state, owner or (mode-defined) group changes.
    pub info: Vec<[u32; 4]>,
}

impl Tables {
    pub fn new(id_bound: usize) -> Tables {
        let (width, rows) = table_dims(id_bound);
        let n = (width * rows) as usize;
        Tables {
            width,
            rows,
            colors: vec![[0, 0, 0, 0]; n],
            info: vec![[0, 0, 0, FLAG_NONE]; n],
        }
    }
}

/// What is selected on the map: a province and, when it has one, its state
/// (the state is what gets highlighted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapSelection {
    pub province: ProvinceId,
    pub state: Option<StateId>,
    pub owner: Option<String>,
}

/// A loaded map and everything derived from it once.
pub struct Scene {
    pub map: Arc<Map>,
    /// Owner index (1-based; 0 = none) → tag.
    pub owners: Vec<String>,
    owner_index: HashMap<String, u32>,
    pub labels: Labels,
    /// Province id → strategic region position + 1 (0: none).
    pub region_index: Vec<u32>,
    /// Building names in the data, the most widespread first.
    pub buildings: Vec<String>,
    /// The state-wide building that is a state's infrastructure (the
    /// Supply mode shows it), as the game's pack info names it; `None`: the
    /// game has none, or the Studio was not told.
    pub infrastructure: Option<String>,
    /// States replaced by a mod's setup (Studio part 4).
    over: Option<Arc<StateOverride>>,
    /// For placing country labels again when owners change.
    moments: Moments,
}

impl Scene {
    pub fn new(map: Arc<Map>) -> Scene {
        let mut owners = vec![String::new()];
        let mut owner_index = HashMap::new();
        for c in map.countries() {
            owner_index.insert(c.tag.clone(), owners.len() as u32);
            owners.push(c.tag.clone());
        }
        // Owners that are not known countries still separate borders.
        for s in map.states() {
            if let Some(tag) = &s.owner
                && !owner_index.contains_key(tag)
            {
                owner_index.insert(tag.clone(), owners.len() as u32);
                owners.push(tag.clone());
            }
        }
        let moments = Moments::of(&map);
        let labels = Labels {
            countries: labels::country_spots(Layered::new(&map, None), &moments),
            states: labels::state_spots(Layered::new(&map, None)),
        };
        let mut region_index = vec![0; map.id_bound()];
        for (i, r) in map.regions().iter().enumerate() {
            for &p in &r.provinces {
                if let Some(slot) = region_index.get_mut(p as usize) {
                    *slot = i as u32 + 1;
                }
            }
        }
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for s in map.states() {
            for k in s.buildings.keys() {
                *counts.entry(k).or_default() += 1;
            }
            for b in s.province_buildings.values() {
                for k in b.keys() {
                    *counts.entry(k).or_default() += 1;
                }
            }
        }
        let mut buildings: Vec<(&str, usize)> = counts.into_iter().collect();
        buildings.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let buildings = buildings.into_iter().map(|(k, _)| k.to_owned()).collect();
        Scene {
            map,
            owners,
            owner_index,
            labels,
            region_index,
            buildings,
            infrastructure: None,
            over: None,
            moments,
        }
    }

    /// The map with the replaced states (see [`Scene::set_state_override`]).
    pub fn layered(&self) -> Layered<'_> {
        Layered::new(&self.map, self.over.as_deref())
    }

    /// The states that replace the map's own (a mod's 1936 setup over the
    /// game's): political colours, owner borders, country labels, the hover
    /// card and the legend follow them. `None`: the map as loaded.
    pub fn set_state_override(&mut self, over: Option<Arc<StateOverride>>) {
        let same = match (&self.over, &over) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            _ => false,
        };
        if same {
            return;
        }
        for s in over.iter().flat_map(|o| o.values()) {
            for tag in s.owner.iter().chain(&s.controller) {
                if !self.owner_index.contains_key(tag) {
                    self.owner_index
                        .insert(tag.clone(), self.owners.len() as u32);
                    self.owners.push(tag.clone());
                }
            }
        }
        self.over = over;
        self.labels.countries = labels::country_spots(self.layered(), &self.moments);
        self.labels.states = labels::state_spots(self.layered());
    }

    pub fn state_override(&self) -> Option<&Arc<StateOverride>> {
        self.over.as_ref()
    }

    /// The strategic region of a province.
    pub fn region(&self, province: ProvinceId) -> Option<&march_map::Region> {
        let i = *self.region_index.get(province as usize)?;
        (i > 0).then(|| &self.map.regions()[i as usize - 1])
    }

    pub fn owner_index(&self, tag: &str) -> u32 {
        self.owner_index.get(tag).copied().unwrap_or(0)
    }

    /// The provinces a selection highlights: its state's, or the province.
    pub fn highlighted(&self, sel: &MapSelection) -> Vec<ProvinceId> {
        match sel.state.and_then(|s| self.layered().state(s)) {
            Some(state) => state.provinces.clone(),
            None => vec![sel.province],
        }
    }

    /// The lookup tables for a mode and selection.
    pub fn tables(&self, mode: MapMode, selection: Option<&MapSelection>) -> Tables {
        let map = &*self.map;
        let layered = self.layered();
        let mut t = Tables::new(map.id_bound());
        let colors = modes::colors(self, mode);
        let groups = modes::groups(self, mode);
        for p in map.provinces() {
            let id = p.id() as usize;
            let state = layered.state_of(p.id()).unwrap_or(0);
            let owner = layered.owner_of(p.id()).map_or(0, |o| self.owner_index(o));
            let mut flags = 0;
            if p.kind().is_water() {
                flags |= FLAG_WATER;
            }
            t.colors[id] = colors[id];
            t.info[id] = [state, owner, groups.get(id).copied().unwrap_or(0), flags];
        }
        if let Some(sel) = selection {
            self.mark_selected(&mut t, sel);
        }
        t
    }

    /// Sets [`FLAG_SELECTED`] on what `sel` highlights (after clearing it
    /// everywhere): selection changes need no colour rebuild.
    pub fn mark_selected(&self, t: &mut Tables, sel: &MapSelection) {
        for info in &mut t.info {
            info[3] &= !FLAG_SELECTED;
        }
        for p in self.highlighted(sel) {
            if let Some(info) = t.info.get_mut(p as usize) {
                info[3] |= FLAG_SELECTED;
            }
        }
    }

    /// The provinces a highlight covers, sorted: the provinces of its
    /// states, the provinces themselves, or the provinces of the states
    /// its countries own. Unknown ids are skipped.
    pub fn highlight_provinces(&self, objects: &march_studio_ui::Picked) -> Vec<ProvinceId> {
        use march_studio_ui::Picked;
        let map = &*self.map;
        let states = |ids: &[u32]| -> Vec<ProvinceId> {
            ids.iter()
                .filter_map(|&s| self.layered().state(s))
                .flat_map(|s| s.provinces.iter().copied())
                .collect()
        };
        let provinces = |ids: &[u32]| -> Vec<ProvinceId> {
            ids.iter()
                .copied()
                .filter(|&p| map.province(p).is_some())
                .collect()
        };
        let countries = |tags: &[String]| -> Vec<ProvinceId> {
            self.layered()
                .states()
                .filter(|s| s.owner.as_ref().is_some_and(|o| tags.contains(o)))
                .flat_map(|s| s.provinces.iter().copied())
                .collect()
        };
        let mut out = match objects {
            Picked::State(s) => states(&[*s]),
            Picked::States(v) => states(v),
            Picked::Province(p) => provinces(&[*p]),
            Picked::Provinces(v) => provinces(v),
            Picked::Country(c) => countries(std::slice::from_ref(c)),
            Picked::Countries(v) => countries(v),
        };
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Sets [`FLAG_HIGHLIGHT`] on exactly `provinces` (clearing it
    /// elsewhere); colours and the selection are left alone.
    pub fn mark_highlight(&self, t: &mut Tables, provinces: &[ProvinceId]) {
        for info in &mut t.info {
            info[3] &= !FLAG_HIGHLIGHT;
        }
        for &p in provinces {
            if let Some(info) = t.info.get_mut(p as usize) {
                info[3] |= FLAG_HIGHLIGHT;
            }
        }
    }

    pub fn clear_selected(t: &mut Tables) {
        for info in &mut t.info {
            info[3] &= !FLAG_SELECTED;
        }
    }

    /// A selection for a province: its state and owner.
    pub fn select(&self, province: ProvinceId) -> MapSelection {
        MapSelection {
            province,
            state: self.layered().state_of(province),
            owner: self.layered().owner_of(province).map(str::to_owned),
        }
    }
}
