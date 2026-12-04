//! States replaced by a mod (Studio part 5): an override knows which
//! provinces its states hold, so provinces move between states and new
//! states appear, and lookups, borders and colours follow.

mod common;

use common::*;
use march_map::*;

/// State 10 = {1, 2}, 11 = {3}, 12 = {4} (see `common`).
fn moved(map: &Map) -> StateOverride {
    // Province 2 goes from state 10 to state 11.
    let mut over = StateOverride::new();
    let mut s10 = map.state(10).unwrap().clone();
    s10.provinces = vec![1];
    let mut s11 = map.state(11).unwrap().clone();
    s11.provinces = vec![2, 3];
    over.insert(10, s10);
    over.insert(11, s11);
    over
}

#[test]
fn override_moves_province_between_states() {
    let map = map();
    let over = moved(&map);
    assert_eq!(over.state_of(2), Some(11));
    assert_eq!(over.state_of(1), Some(10));
    assert_eq!(over.state_of(4), None, "not in an overriding state");
    assert_eq!(over.len(), 2);
    let l = Layered::new(&map, Some(&over));
    assert_eq!(l.state_of(2), Some(11));
    assert_eq!(l.state_of(1), Some(10));
    assert_eq!(l.state_of(4), Some(12), "the map's");
    assert_eq!(l.state_of(5), None, "sea");
    assert_eq!(l.owner_of(2), Some("FRA"), "the owner of its new state");
    assert_eq!(l.state(11).unwrap().provinces, vec![2, 3]);
    // A province taken out of its game state and put nowhere is in no state.
    let mut over = StateOverride::new();
    let mut s10 = map.state(10).unwrap().clone();
    s10.provinces = vec![1];
    over.insert(10, s10);
    let l = Layered::new(&map, Some(&over));
    assert_eq!(l.state_of(2), None);
    // Re-inserting a state re-indexes it: province 2 leaves state 11.
    let mut over = moved(&map);
    let mut s11 = map.state(11).unwrap().clone();
    s11.provinces = vec![3];
    over.insert(11, s11);
    assert_eq!(over.state_of(2), None);
    assert_eq!(over.state_of(3), Some(11));
}

#[test]
fn override_adds_new_state() {
    let map = map();
    let mut over = moved(&map);
    // A new state 13 takes province 4 from state 12 (left empty).
    let mut s12 = map.state(12).unwrap().clone();
    s12.provinces = vec![];
    over.insert(12, s12);
    over.insert(13, state(13, &[4], "GER"));
    let l = Layered::new(&map, Some(&over));
    assert_eq!(l.state_of(4), Some(13));
    assert_eq!(l.owner_of(4), Some("GER"));
    let ids: Vec<StateId> = l.states().map(|s| s.id).collect();
    assert_eq!(ids, vec![10, 11, 12, 13], "the new state is listed");
    assert!(l.is_new(13) && !l.is_new(12));
    assert_eq!(l.country_states("GER"), vec![10, 13]);
    // Its label is inside it.
    let [x, y] = l.state_label(13).unwrap();
    assert_eq!(map.province_at(x, y), Some(4));
    // State colours follow membership.
    let colors = l.palette(ColorMode::States);
    assert_eq!(colors[2], colors[3], "2 is now in state 11 with 3");
    assert_ne!(colors[1], colors[2]);
    assert_ne!(colors[4], map.palette(ColorMode::States)[4]);
    // Iterating the override gives every state it holds.
    let held: Vec<StateId> = over.iter().map(|(id, _)| *id).collect();
    assert_eq!(held, vec![10, 11, 12, 13]);
    assert_eq!(over.get(13).unwrap().owner.as_deref(), Some("GER"));
}

#[test]
fn border_between_moved_province_and_old_state_is_state_border() {
    let mut input = input();
    // Everything GER, so the borders between 1, 2 and 3 are state borders
    // or province borders, not country borders.
    for s in &mut input.states {
        s.owner = Some("GER".into());
    }
    let map = Map::build(input);
    assert_eq!(map.border_kind(1, 2), BorderKind::Province);
    let mut over = StateOverride::new();
    let mut s10 = map.state(10).unwrap().clone();
    s10.provinces = vec![1];
    let mut s11 = map.state(11).unwrap().clone();
    s11.provinces = vec![2, 3];
    over.insert(10, s10);
    over.insert(11, s11);
    let l = Layered::new(&map, Some(&over));
    assert_eq!(l.border_kind(1, 2), BorderKind::State);
    assert_eq!(l.border_kind(2, 3), BorderKind::Province);
    assert_eq!(l.border_kind(2, 5), BorderKind::Coast);
    let kinds: Vec<BorderKind> = l
        .borders()
        .iter()
        .filter(|b| (b.a, b.b) == (1, 2))
        .map(|b| b.kind)
        .collect();
    assert!(!kinds.is_empty());
    assert!(kinds.iter().all(|k| *k == BorderKind::State));
    // The outline of state 11 now goes around provinces 2 and 3.
    let outline = l.state_outline(11);
    assert!(!outline.is_empty());
    assert_ne!(length(&outline), length(&map.state_outline(11)));
}

#[test]
fn terrain_override() {
    let map = map();
    let mut over = StateOverride::new();
    over.set_terrain(3, Some("forest".into()));
    let l = Layered::new(&map, Some(&over));
    assert_eq!(l.terrain(3), Some("forest"));
    assert_eq!(l.terrain(1), Some("plains"));
    over.set_terrain(3, None);
    assert_eq!(Layered::new(&map, Some(&over)).terrain(3), Some("plains"));
    assert!(over.is_empty());
}
