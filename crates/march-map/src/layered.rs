//! A map seen with some of its states replaced (Studio part 4: the mod's
//! 1936 setup over the game's). The map itself is not copied: lookups of a
//! replaced state answer with the replacement, everything else with the map.

use crate::input::{ProvinceId, State, StateId};
use crate::map::Map;
use std::collections::BTreeMap;

/// States that replace the map's own, by id. A replacement keeps its
/// state's provinces (moving provinces is not a setup change).
pub type StateOverride = BTreeMap<StateId, State>;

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
            .and_then(|o| o.get(&id))
            .or_else(|| self.map.state(id))
    }

    /// Every state of the map (replaced ones as replaced), by id.
    pub fn states(&self) -> impl Iterator<Item = &'a State> + 'a {
        let over = self.over;
        self.map
            .states()
            .map(move |s| over.and_then(|o| o.get(&s.id)).unwrap_or(s))
    }

    pub fn state_of(&self, province: ProvinceId) -> Option<StateId> {
        self.map.state_of(province)
    }

    pub fn owner_of(&self, province: ProvinceId) -> Option<&'a str> {
        self.state(self.state_of(province)?)?.owner.as_deref()
    }

    /// The controller (the owner unless set).
    pub fn controller_of(&self, province: ProvinceId) -> Option<&'a str> {
        let s = self.state(self.state_of(province)?)?;
        s.controller.as_deref().or(s.owner.as_deref())
    }

    /// States owned by `tag`, by id.
    pub fn country_states(&self, tag: &str) -> Vec<StateId> {
        self.states()
            .filter(|s| s.owner.as_deref() == Some(tag))
            .map(|s| s.id)
            .collect()
    }

    /// Whether `id` is replaced.
    pub fn is_replaced(&self, id: StateId) -> bool {
        self.over.is_some_and(|o| o.contains_key(&id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{MapInput, ProvinceDef, ProvinceKind};
    use crate::RgbImage;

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
