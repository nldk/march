//! What the editable state card does (Studio part 4, the Map tab's Setup
//! mode): one [`CardEdit`] for one or several states becomes a
//! [`Write`] of their setups (the text model is `state_setup`).

use super::state_setup::{Changes, Field, SetupWorld, Write, apply, start_of};
use march_gamepack::start::StateStart;
use march_map::{Map, StateId};

/// One gesture on the state card, applied to every selected state.
#[derive(Debug, Clone, PartialEq)]
pub enum CardEdit {
    Owner(Option<String>),
    /// `None`: the owner controls it.
    Controller(Option<String>),
    AddCore(String),
    RemoveCore(String),
    AddClaim(String),
    RemoveClaim(String),
    Category(String),
    Manpower(u64),
    /// A building's level.
    Building(String, u32),
    /// A building's level up or down by this much (steppers; with
    /// several states each moves from its own level).
    BuildingBy(String, i32),
    Resource(String, f64),
    VictoryPoints(u32, f64),
    /// One field back to the game's value.
    Reset(Field),
    /// The whole setup goes.
    ResetState,
}

impl CardEdit {
    /// `ch` (a state's changes over `game`) with this edit.
    pub fn apply_to(&self, game: &StateStart, ch: &mut Changes) {
        let now = || apply(game, ch);
        match self {
            CardEdit::Owner(t) => ch.set_owner(game, t.as_deref()),
            CardEdit::Controller(t) => ch.set_controller(game, t.as_deref()),
            CardEdit::AddCore(t) => ch.add_core(game, t),
            CardEdit::RemoveCore(t) => ch.remove_core(game, t),
            CardEdit::AddClaim(t) => ch.add_claim(game, t),
            CardEdit::RemoveClaim(t) => ch.remove_claim(game, t),
            CardEdit::Category(c) => ch.set_category(game, c),
            CardEdit::Manpower(m) => ch.set_manpower(game, *m),
            CardEdit::Building(b, n) => ch.set_building(game, b, *n),
            CardEdit::BuildingBy(b, d) => {
                let level = now().buildings.get(b).copied().unwrap_or(0) as i64;
                ch.set_building(game, b, (level + *d as i64).max(0) as u32);
            }
            // Whole amounts (the language's `resources` map is `Int`).
            CardEdit::Resource(r, v) => ch.set_resource(game, r, v.max(0.0).round()),
            CardEdit::VictoryPoints(p, v) => ch.set_victory_points(game, *p, v.max(0.0)),
            CardEdit::Reset(f) => ch.reset(f),
            CardEdit::ResetState => *ch = Changes::default(),
        }
    }
}

/// The setups `edit` writes for `states` (states the map does not have
/// are skipped; states it leaves as they are are not written).
pub fn card_write(world: &SetupWorld, map: &Map, states: &[StateId], edit: &CardEdit) -> Write {
    let mut w = Write::default();
    for &s in states {
        let Some(base) = map.state(s) else { continue };
        if *edit == CardEdit::ResetState {
            if world.setups.get(s).is_some() {
                w.reset(s);
            }
            continue;
        }
        let game = start_of(base);
        let mut ch = world.changes(s);
        let before = ch.clone();
        edit.apply_to(&game, &mut ch);
        if ch != before {
            w.set(s, ch);
        }
    }
    w
}

/// The value several states share (`Mixed` when they differ).
#[derive(Debug, Clone, PartialEq)]
pub enum Shared<T> {
    Same(T),
    Mixed,
}

impl<T: PartialEq + Clone> Shared<T> {
    pub fn of(mut values: impl Iterator<Item = T>) -> Option<Shared<T>> {
        let first = values.next()?;
        Some(if values.all(|v| v == first) {
            Shared::Same(first)
        } else {
            Shared::Mixed
        })
    }

    pub fn same(&self) -> Option<&T> {
        match self {
            Shared::Same(v) => Some(v),
            Shared::Mixed => None,
        }
    }
}

/// A selected state: the game's setup, the changes written and the
/// result.
#[derive(Debug, Clone)]
pub struct CardState {
    pub id: StateId,
    pub name: String,
    pub game: StateStart,
    pub changes: Changes,
    pub start: StateStart,
}

impl CardState {
    pub fn of(world: &SetupWorld, map: &Map, id: StateId) -> Option<CardState> {
        let base = map.state(id)?;
        let game = start_of(base);
        let changes = world.changes(id);
        let start = apply(&game, &changes);
        Some(CardState {
            id,
            name: base.name.clone(),
            game,
            changes,
            start,
        })
    }

    /// The controller shown: `None` when the owner controls it.
    pub fn controller(&self) -> Option<&str> {
        self.start
            .controller
            .as_deref()
            .filter(|c| Some(*c) != self.start.owner.as_deref())
    }
}

/// Countries in every state's list (`cores` or `claims`), in the first
/// state's order.
pub fn common(states: &[CardState], list: impl Fn(&StateStart) -> &Vec<String>) -> Vec<String> {
    let Some(first) = states.first() else {
        return Vec::new();
    };
    list(&first.start)
        .iter()
        .filter(|t| states.iter().all(|s| list(&s.start).contains(t)))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> StateStart {
        StateStart {
            owner: Some("BEL".into()),
            cores: vec!["BEL".into()],
            manpower: Some(100),
            buildings: [("infrastructure".to_string(), 3)].into(),
            ..StateStart::default()
        }
    }

    #[test]
    fn owner_change_keeps_the_owner_in_control() {
        let mut ch = Changes::default();
        CardEdit::Owner(Some("HOL".into())).apply_to(&game(), &mut ch);
        assert_eq!(ch.owner.as_deref(), Some("HOL"));
        assert_eq!(ch.controller, None);
        assert_eq!(apply(&game(), &ch).controller, None);
        CardEdit::Owner(Some("BEL".into())).apply_to(&game(), &mut ch);
        assert!(ch.is_empty());
    }

    #[test]
    fn building_steps_from_each_level() {
        let mut ch = Changes::default();
        CardEdit::BuildingBy("infrastructure".into(), 1).apply_to(&game(), &mut ch);
        assert_eq!(ch.buildings.get("infrastructure"), Some(&4));
        CardEdit::BuildingBy("infrastructure".into(), -1).apply_to(&game(), &mut ch);
        assert!(ch.is_empty(), "back to the game's level: {ch:?}");
        CardEdit::BuildingBy("arms_factory".into(), -1).apply_to(&game(), &mut ch);
        assert!(ch.is_empty(), "no level below 0");
    }

    #[test]
    fn shared_values() {
        assert_eq!(Shared::of([1, 1].into_iter()), Some(Shared::Same(1)));
        assert_eq!(Shared::of([1, 2].into_iter()), Some(Shared::Mixed));
        assert_eq!(Shared::<i32>::of([].into_iter()), None);
    }
}
