//! What the Map tab's States mode writes (Studio part 5): provinces moved
//! between states, new states, merging a new state away, province terrain.
//! Every gesture is one [`Write`] (one edit per file, written at once).
//!
//! The rule for every move: a province whose target is its own game state
//! is left with no mention at all; otherwise it is added to the target's
//! list (`provinces = […]` of a new state, `provinces += […]` of a game
//! state's setup) and taken out of every other list. Studio never writes
//! `provinces -= […]` (it only takes provinces out of one).
//!
//! Spec: docs/superpowers/specs/2026-12-03-march-studio-part5-states-design.md.

use super::state_setup::{Changes, DeclRef, NewStateDecl, SetupWorld, Write};
use march_map::{Layered, Map, ProvinceId, ProvinceKind, StateId};
use std::collections::{BTreeMap, BTreeSet};

/// Where provinces go.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Target {
    /// A game state (`setup State(n) { provinces += […] }`).
    Game(StateId),
    /// A new state, by identifier (`state Kempen { provinces = […] }`).
    New(String),
}

/// A move's edits, and the provinces it left where they were: sea
/// provinces, the last land province of a game state (the game needs every
/// state number), and the lakes of a new state that would have no land.
#[derive(Debug, Clone, Default)]
pub struct Moved {
    pub write: Write,
    pub refused: Vec<ProvinceId>,
}

/// The lists as written, changed by the gesture.
struct Work<'a> {
    world: &'a SetupWorld,
    map: &'a Map,
    game: BTreeMap<StateId, Changes>,
    new: BTreeMap<String, NewStateDecl>,
    touched_game: BTreeSet<StateId>,
    touched_new: BTreeSet<String>,
    /// Land provinces each current state has left during this gesture.
    left: BTreeMap<StateId, usize>,
    /// Provinces moved, and the declaration they belong to now.
    carry: BTreeMap<ProvinceId, DeclRef>,
}

impl<'a> Work<'a> {
    fn new(world: &'a SetupWorld, map: &'a Map) -> Self {
        Work {
            world,
            map,
            game: world
                .setups
                .states
                .iter()
                .map(|(id, s)| (*id, s.changes.clone()))
                .collect(),
            new: world
                .setups
                .new_states
                .iter()
                .map(|s| (s.ident.clone(), s.decl()))
                .collect(),
            touched_game: BTreeSet::new(),
            touched_new: BTreeSet::new(),
            left: BTreeMap::new(),
            carry: BTreeMap::new(),
        }
    }

    fn layered(&self) -> Layered<'a> {
        Layered::new(self.map, Some(&self.world.effective))
    }

    fn target_id(&self, to: &Target) -> Option<StateId> {
        match to {
            Target::Game(s) => Some(*s),
            Target::New(i) => self.world.new_state_id(i),
        }
    }

    /// Moves `provinces` into `to`; `refused` gets those left alone.
    fn move_into(&mut self, provinces: &[ProvinceId], to: &Target, refused: &mut Vec<ProvinceId>) {
        // A new state is changed in its declaration, never with a
        // `setup State(n)` (E1398), even when named by its number.
        let to = &match to {
            Target::Game(s) if self.map.state(*s).is_none() => match self.world.new_state_at(*s) {
                Some(n) => Target::New(n.ident.clone()),
                None => {
                    refused.extend_from_slice(provinces);
                    return;
                }
            },
            t => t.clone(),
        };
        let target = self.target_id(to);
        for &p in provinces {
            let Some(prov) = self.map.province(p) else {
                refused.push(p);
                continue;
            };
            if prov.kind() == ProvinceKind::Sea {
                refused.push(p);
                continue;
            }
            let layered = self.layered();
            let current = layered.state_of(p);
            if current.is_some() && current == target {
                continue;
            }
            // A game state keeps at least one land province (only lakes
            // left is as bad as none: E1392).
            if let Some(c) = current
                && self.map.state(c).is_some()
                && prov.kind() == ProvinceKind::Land
            {
                let map = self.map;
                let left = self.left.entry(c).or_insert_with(|| {
                    layered.state(c).map_or(0, |s| {
                        s.provinces
                            .iter()
                            .filter(|q| {
                                map.province(**q)
                                    .is_some_and(|q| q.kind() == ProvinceKind::Land)
                            })
                            .count()
                    })
                });
                if *left <= 1 {
                    refused.push(p);
                    continue;
                }
                *left -= 1;
            }
            // A victory point written for it goes with it (unless it is
            // the game's: then nothing needs writing).
            let vp = self.forget(p).filter(|v| *v != self.game_vp(p));
            let home = self.map.state_of(p);
            self.carry.insert(
                p,
                match to {
                    Target::Game(s) => DeclRef::Setup(*s),
                    Target::New(i) => DeclRef::New(i.clone()),
                },
            );
            match to {
                Target::Game(s) => {
                    let ch = self.game.entry(*s).or_default();
                    if Some(*s) != home && !ch.provinces_add.contains(&p) {
                        ch.provinces_add.push(p);
                    }
                    if let Some(v) = vp {
                        ch.victory_points.insert(p, v);
                    }
                    if Some(*s) != home || vp.is_some() {
                        self.touched_game.insert(*s);
                    }
                }
                Target::New(i) => {
                    let d = self.new.entry(i.clone()).or_default();
                    if !d.provinces.contains(&p) {
                        d.provinces.push(p);
                    }
                    if let Some(v) = vp {
                        d.changes.victory_points.insert(p, v);
                    }
                    self.touched_new.insert(i.clone());
                }
            }
        }
    }

    /// Takes every mention of `p` out of the lists, and out of the victory
    /// points written for it; the value written last, if any.
    fn forget(&mut self, p: ProvinceId) -> Option<f64> {
        let mut vp = None;
        for (id, ch) in &mut self.game {
            let before = ch.provinces_add.len() + ch.provinces_remove.len();
            ch.provinces_add.retain(|q| *q != p);
            ch.provinces_remove.retain(|q| *q != p);
            let had_vp = ch.victory_points.remove(&p);
            if ch.provinces_add.len() + ch.provinces_remove.len() != before || had_vp.is_some() {
                self.touched_game.insert(*id);
            }
            vp = had_vp.or(vp);
        }
        for (ident, d) in &mut self.new {
            let before = d.provinces.len();
            d.provinces.retain(|q| *q != p);
            let had_vp = d.changes.victory_points.remove(&p);
            if d.provinces.len() != before || had_vp.is_some() {
                self.touched_new.insert(ident.clone());
            }
            vp = had_vp.or(vp);
        }
        vp
    }

    /// The game's victory points of province `p` (0 without any).
    fn game_vp(&self, p: ProvinceId) -> f64 {
        self.map
            .state_of(p)
            .and_then(|s| self.map.state(s))
            .and_then(|s| s.victory_points.iter().find(|v| v.0 == p))
            .map_or(0.0, |v| v.1)
    }

    fn write(self) -> Write {
        let mut w = Write {
            carry: self.carry.clone(),
            ..Write::default()
        };
        for id in &self.touched_game {
            if let Some(ch) = self.game.get(id) {
                w.set(*id, ch.clone());
            }
        }
        for ident in &self.touched_new {
            w.new_states
                .insert(ident.clone(), self.new.get(ident).cloned());
        }
        w
    }
}

/// Moves `provinces` into `to` (one gesture).
pub fn move_provinces(
    world: &SetupWorld,
    map: &Map,
    provinces: &[ProvinceId],
    to: &Target,
) -> Moved {
    let mut work = Work::new(world, map);
    let mut refused = Vec::new();
    work.move_into(provinces, to, &mut refused);
    Moved {
        write: work.write(),
        refused,
    }
}

/// An identifier for a state named `name`: CamelCase, not one of `taken`.
pub fn ident_for(name: &str, taken: &[&str]) -> String {
    let mut base: String = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut cs = w.chars();
            let first = cs.next().map(|c| c.to_uppercase().collect::<String>());
            first.unwrap_or_default() + cs.as_str()
        })
        .collect::<String>()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if base.is_empty() {
        base = "NewState".into();
    } else if base.starts_with(|c: char| c.is_ascii_digit()) {
        base = format!("State{base}");
    }
    if !taken.contains(&base.as_str()) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}{n}"))
        .find(|c| !taken.contains(&c.as_str()))
        .expect("a free name")
}

/// A new state named `name` made of `provinces` (one gesture): it copies
/// owner, controller, cores, category and the `infrastructure` building
/// (the game's pack info names it; `None`: none is copied) from the state
/// that gave most of its provinces. Returns its identifier.
pub fn new_state(
    world: &SetupWorld,
    map: &Map,
    name: &str,
    provinces: &[ProvinceId],
    infrastructure: Option<&str>,
) -> (String, Moved) {
    let taken: Vec<&str> = world
        .setups
        .new_states
        .iter()
        .map(|s| s.ident.as_str())
        .collect();
    let ident = ident_for(name, &taken);
    let layered = Layered::new(map, Some(&world.effective));
    let mut count: BTreeMap<StateId, usize> = BTreeMap::new();
    for &p in provinces {
        if let Some(s) = layered.state_of(p) {
            *count.entry(s).or_default() += 1;
        }
    }
    let donor = count
        .iter()
        .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
        .and_then(|(s, _)| layered.state(*s));
    let mut changes = Changes::default();
    if let Some(d) = donor {
        changes.owner = d.owner.clone();
        changes.controller = d.controller.clone().filter(|c| Some(c) != d.owner.as_ref());
        changes.cores_add = d.cores.clone();
        changes.category = d.category.clone();
        if let Some((k, v)) = infrastructure.and_then(|b| d.buildings.get_key_value(b)) {
            changes.buildings.insert(k.clone(), (*v).max(0) as u32);
        }
    }
    let mut work = Work::new(world, map);
    work.new.insert(
        ident.clone(),
        NewStateDecl {
            name: Some(name.trim().to_owned()),
            provinces: Vec::new(),
            changes,
        },
    );
    work.touched_new.insert(ident.clone());
    let mut refused = Vec::new();
    work.move_into(provinces, &Target::New(ident.clone()), &mut refused);
    // A new state needs a land province (E1393): lakes alone stay.
    let land = provinces.iter().any(|p| {
        !refused.contains(p)
            && map
                .province(*p)
                .is_some_and(|q| q.kind() == ProvinceKind::Land)
    });
    let write = if land || provinces.is_empty() {
        work.write()
    } else {
        for p in provinces {
            if !refused.contains(p) {
                refused.push(*p);
            }
        }
        Write::default()
    };
    (ident, Moved { write, refused })
}

/// Moves every province of new state `from` into `to` and removes its
/// declaration (only new states can be merged away).
pub fn merge_into(world: &SetupWorld, map: &Map, from: &str, to: &Target) -> Write {
    let Some(state) = world.setups.new_state(from) else {
        return Write::default();
    };
    let mut work = Work::new(world, map);
    let mut refused = Vec::new();
    work.move_into(&state.provinces, to, &mut refused);
    let mut w = work.write();
    w.new_states.insert(from.to_owned(), None);
    w
}

/// Sets a province's terrain (`None`, or the game's: back to the game).
pub fn set_terrain(world: &SetupWorld, map: &Map, p: ProvinceId, terrain: Option<&str>) -> Write {
    let game = map.province(p).map(|q| q.def.terrain.as_str());
    let t = terrain.filter(|t| Some(*t) != game).map(str::to_owned);
    let mut w = Write::default();
    if t.as_deref() != world.setups.terrain(p) {
        w.terrain.insert(p, t);
    }
    w
}
