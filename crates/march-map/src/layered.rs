//! A map seen with some of its states replaced (Studio part 4: the mod's
//! 1936 setup over the game's; part 5: provinces moved between states, new
//! states, province terrain). The map itself is not copied: lookups of a
//! replaced state answer with the replacement, everything else with the map.

use crate::borders::{Border, BorderKind, Segment};
use crate::input::{ProvinceId, State, StateId};
use crate::map::{ColorMode, Map, Province, UNOWNED_COLOR, state_color};
use std::collections::BTreeMap;

/// States that replace the map's own, by id, and the provinces they hold:
/// a mod's setup over the game's (owners, cores…), provinces moved
/// between states, new states, and province terrain changes.
///
/// A replacing state's `provinces` are authoritative: a province listed by
/// one is in that state; a province its game state no longer lists, and no
/// replacing state does, is in no state.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StateOverride {
    states: BTreeMap<StateId, State>,
    /// Province → the replacing state that lists it.
    index: BTreeMap<ProvinceId, StateId>,
    /// Province → terrain, where it differs from the map's.
    terrain: BTreeMap<ProvinceId, String>,
}

impl StateOverride {
    pub fn new() -> Self {
        StateOverride::default()
    }

    /// Replaces (or adds) state `id`; its provinces are indexed again (a
    /// province listed by an earlier state moves to this one).
    pub fn insert(&mut self, id: StateId, state: State) {
        if let Some(old) = self.states.get(&id) {
            for p in &old.provinces {
                if self.index.get(p) == Some(&id) {
                    self.index.remove(p);
                }
            }
        }
        for &p in &state.provinces {
            self.index.insert(p, id);
        }
        self.states.insert(id, state);
    }

    pub fn get(&self, id: StateId) -> Option<&State> {
        self.states.get(&id)
    }

    pub fn contains(&self, id: StateId) -> bool {
        self.states.contains_key(&id)
    }

    /// The replacing states, by id.
    pub fn iter(&self) -> impl Iterator<Item = (&StateId, &State)> {
        self.states.iter()
    }

    /// The replacing states, by id.
    pub fn values(&self) -> impl Iterator<Item = &State> {
        self.states.values()
    }

    /// How many states it replaces or adds.
    pub fn len(&self) -> usize {
        self.states.len()
    }

    /// No state and no terrain is replaced.
    pub fn is_empty(&self) -> bool {
        self.states.is_empty() && self.terrain.is_empty()
    }

    /// The replacing state that lists `p`, if any.
    pub fn state_of(&self, p: ProvinceId) -> Option<StateId> {
        self.index.get(&p).copied()
    }

    /// Sets (`None`: back to the map's) a province's terrain.
    pub fn set_terrain(&mut self, p: ProvinceId, terrain: Option<String>) {
        match terrain {
            Some(t) => {
                self.terrain.insert(p, t);
            }
            None => {
                self.terrain.remove(&p);
            }
        }
    }

    /// A province's replaced terrain, if any.
    pub fn terrain_of(&self, p: ProvinceId) -> Option<&str> {
        self.terrain.get(&p).map(String::as_str)
    }

    /// Provinces whose terrain is replaced, by id.
    pub fn terrains(&self) -> impl Iterator<Item = (&ProvinceId, &String)> {
        self.terrain.iter()
    }
}

impl FromIterator<(StateId, State)> for StateOverride {
    fn from_iter<I: IntoIterator<Item = (StateId, State)>>(iter: I) -> Self {
        let mut over = StateOverride::new();
        for (id, s) in iter {
            over.insert(id, s);
        }
        over
    }
}

/// A map with an optional [`StateOverride`].
#[derive(Clone, Copy)]
pub struct Layered<'a> {
    pub map: &'a Map,
    pub over: Option<&'a StateOverride>,
}

impl<'a> Layered<'a> {
    pub fn new(map: &'a Map, over: Option<&'a StateOverride>) -> Self {
        Layered { map, over }
    }

    /// The state as replaced, else the map's.
    pub fn state(&self, id: StateId) -> Option<&'a State> {
        self.over
            .and_then(|o| o.get(id))
            .or_else(|| self.map.state(id))
    }

    /// Every state (replaced ones as replaced), by id: the map's, then the
    /// new states the override adds.
    pub fn states(&self) -> impl Iterator<Item = &'a State> + 'a {
        let over = self.over;
        let map = self.map;
        let game = map
            .states()
            .map(move |s| over.and_then(|o| o.get(s.id)).unwrap_or(s));
        let new = over
            .into_iter()
            .flat_map(|o| o.values())
            .filter(move |s| map.state(s.id).is_none());
        game.chain(new)
    }

    /// The state a province is in: the replacing state that lists it, else
    /// the map's (unless that state is replaced and no longer lists it).
    pub fn state_of(&self, province: ProvinceId) -> Option<StateId> {
        let Some(over) = self.over else {
            return self.map.state_of(province);
        };
        if let Some(s) = over.state_of(province) {
            return Some(s);
        }
        let s = self.map.state_of(province)?;
        // A replaced state lists all of its provinces: not there, moved out.
        (!over.contains(s)).then_some(s)
    }

    pub fn owner_of(&self, province: ProvinceId) -> Option<&'a str> {
        self.state(self.state_of(province)?)?.owner.as_deref()
    }

    /// The controller (the owner unless set).
    pub fn controller_of(&self, province: ProvinceId) -> Option<&'a str> {
        let s = self.state(self.state_of(province)?)?;
        s.controller.as_deref().or(s.owner.as_deref())
    }

    /// A province's terrain (replaced, else the map's).
    pub fn terrain(&self, province: ProvinceId) -> Option<&'a str> {
        self.over
            .and_then(|o| o.terrain_of(province))
            .or_else(|| Some(self.map.province(province)?.def.terrain.as_str()))
    }

    /// States owned by `tag`, by id.
    pub fn country_states(&self, tag: &str) -> Vec<StateId> {
        self.states()
            .filter(|s| s.owner.as_deref() == Some(tag))
            .map(|s| s.id)
            .collect()
    }

    /// Whether `id` is replaced (or added).
    pub fn is_replaced(&self, id: StateId) -> bool {
        self.over.is_some_and(|o| o.contains(id))
    }

    /// Whether `id` is a state the map does not have (added by the override).
    pub fn is_new(&self, id: StateId) -> bool {
        self.map.state(id).is_none() && self.is_replaced(id)
    }

    /// A pixel inside the state near its centre, for its label.
    pub fn state_label(&self, id: StateId) -> Option<[u32; 2]> {
        let state = self.state(id)?;
        let (mut n, mut sx, mut sy) = (0f64, 0f64, 0f64);
        let mut biggest: Option<&Province> = None;
        for p in state.provinces.iter().filter_map(|&p| self.map.province(p)) {
            let w = p.pixels as f64;
            n += w;
            sx += p.centroid[0] as f64 * w;
            sy += p.centroid[1] as f64 * w;
            if biggest.is_none_or(|b| p.pixels > b.pixels) {
                biggest = Some(p);
            }
        }
        let biggest = biggest.filter(|b| b.pixels > 0)?;
        let (x, y) = ((sx / n) as u32, (sy / n) as u32);
        let inside = self
            .map
            .province_at(x, y)
            .is_some_and(|p| self.state_of(p) == Some(id));
        Some(if inside { [x, y] } else { biggest.label })
    }

    fn is_water(&self, p: ProvinceId) -> bool {
        self.map.province(p).is_none_or(|p| p.kind().is_water())
    }

    /// What the boundary between two provinces separates.
    pub fn border_kind(&self, a: ProvinceId, b: ProvinceId) -> BorderKind {
        if self.is_water(a) != self.is_water(b) {
            BorderKind::Coast
        } else if self.owner_of(a) != self.owner_of(b) {
            BorderKind::Country
        } else if self.state_of(a) != self.state_of(b) {
            BorderKind::State
        } else {
            BorderKind::Province
        }
    }

    /// Every boundary between two provinces, sorted by province pair.
    pub fn borders(&self) -> Vec<Border> {
        let mut out = Vec::with_capacity(self.map.edges.len());
        let mut last: Option<(ProvinceId, ProvinceId, BorderKind)> = None;
        for e in &self.map.edges {
            let kind = match last {
                Some((a, b, k)) if (a, b) == (e.a, e.b) => k,
                _ => {
                    let k = self.border_kind(e.a, e.b);
                    last = Some((e.a, e.b, k));
                    k
                }
            };
            out.push(Border {
                a: e.a,
                b: e.b,
                segment: e.segment,
                kind,
            });
        }
        out
    }

    /// The outline of a state (boundaries with any other province; the edge
    /// of the map is not included).
    pub fn state_outline(&self, id: StateId) -> Vec<Segment> {
        if self.state(id).is_none() {
            return Vec::new();
        }
        self.map.outline(|p| self.state_of(p) == Some(id))
    }

    /// The outline of every state `tag` owns.
    pub fn country_outline(&self, tag: &str) -> Vec<Segment> {
        self.map.outline(|p| self.owner_of(p) == Some(tag))
    }

    /// RGBA colour per province id, as [`Map::palette`], with the states
    /// and owners as replaced.
    pub fn palette(&self, mode: ColorMode) -> Vec<[u8; 4]> {
        let mut out = self.map.palette(mode);
        if self.over.is_none() || mode == ColorMode::Provinces {
            return out;
        }
        for p in self.map.provinces().iter().filter(|p| !p.kind().is_water()) {
            out[p.id() as usize] = match mode {
                ColorMode::States => self.state_of(p.id()).map_or(UNOWNED_COLOR, state_color),
                _ => self
                    .owner_of(p.id())
                    .and_then(|t| self.map.country(t))
                    .map(|c| [c.color[0], c.color[1], c.color[2], 255])
                    .unwrap_or(UNOWNED_COLOR),
            };
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RgbImage;
    use crate::input::{MapInput, ProvinceDef, ProvinceKind};

    fn map() -> Map {
        let def = |id: u32, c: [u8; 3]| ProvinceDef {
            id,
            color: c,
            kind: ProvinceKind::Land,
            coastal: None,
            terrain: "plains".into(),
            continent: 1,
        };
        let state = |id: u32, p: u32, owner: &str| State {
            id,
            key: format!("STATE_{id}"),
            name: format!("S{id}"),
            provinces: vec![p],
            owner: Some(owner.into()),
            ..State::default()
        };
        Map::build(MapInput {
            image: RgbImage {
                width: 2,
                height: 1,
                pixels: vec![[1, 0, 0], [2, 0, 0]],
            },
            provinces: vec![def(1, [1, 0, 0]), def(2, [2, 0, 0])],
            states: vec![state(10, 1, "AAA"), state(11, 2, "AAA")],
            ..MapInput::default()
        })
    }

    #[test]
    fn replaced_states_answer_first() {
        let m = map();
        let plain = Layered::new(&m, None);
        assert_eq!(plain.owner_of(2), Some("AAA"));
        assert_eq!(plain.country_states("AAA"), vec![10, 11]);
        let mut over = StateOverride::new();
        let mut s = m.state(11).unwrap().clone();
        s.owner = Some("BBB".into());
        s.controller = Some("CCC".into());
        over.insert(11, s);
        let l = Layered::new(&m, Some(&over));
        assert_eq!(l.owner_of(1), Some("AAA"));
        assert_eq!(l.owner_of(2), Some("BBB"));
        assert_eq!(l.controller_of(2), Some("CCC"));
        assert_eq!(l.controller_of(1), Some("AAA"));
        assert_eq!(l.country_states("AAA"), vec![10]);
        assert_eq!(l.country_states("BBB"), vec![11]);
        assert_eq!(l.states().count(), 2);
        assert!(l.is_replaced(11) && !l.is_replaced(10));
        assert_eq!(l.state(11).unwrap().owner.as_deref(), Some("BBB"));
    }
}
