//! Edits to a loaded map (Studio parts 4 and 5): the 1936 setup (owners,
//! cores, buildings, countries) and the map itself (provinces between
//! states, new states, province definitions, painted pixels).
//!
//! Every edit is a value; [`Map::apply`] returns its inverse, so undo is
//! applying the inverse and redo applying the edit again. A mod's own setup
//! is layered over the game's the same way: as edits applied after loading.
//! [`Map::edited`] tracks what changed for a later save.

use crate::MapError;
use crate::build;
use crate::input::{Country, ProvinceDef, ProvinceId, ProvinceKind, State, StateId};
use crate::map::{Map, Province, Rect};
use std::collections::BTreeSet;

/// What was changed since loading (or the last [`Map::clear_edited`]):
/// what a later save has to write.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Edited {
    /// States changed, added or removed.
    pub states: BTreeSet<StateId>,
    /// Provinces whose definition or pixels changed, added or removed.
    pub provinces: BTreeSet<ProvinceId>,
    /// Countries changed, added or removed.
    pub countries: BTreeSet<String>,
    /// The province raster changed.
    pub raster: bool,
}

/// One change to a map. See [`Map::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum MapEdit {
    SetOwner {
        state: StateId,
        owner: Option<String>,
    },
    SetController {
        state: StateId,
        controller: Option<String>,
    },
    SetCores {
        state: StateId,
        cores: Vec<String>,
    },
    /// Replaces every field of a state except its provinces, which must be
    /// unchanged (use [`MapEdit::MoveProvince`]).
    ReplaceState(Box<State>),
    /// Moves a province to a state (`None`: into no state).
    MoveProvince {
        province: ProvinceId,
        to: Option<StateId>,
    },
    /// A new state; its id must be unused and its provinces in no state.
    AddState(Box<State>),
    /// Removes a state that has no provinces left.
    RemoveState(StateId),
    /// Adds a country or replaces the one with its tag.
    SetCountry(Country),
    RemoveCountry(String),
    /// Replaces a province's definition (same id).
    SetProvinceDef(ProvinceDef),
    /// A new province without pixels (paint it with [`MapEdit::SetPixels`]);
    /// its id and colour must be unused.
    AddProvince(ProvinceDef),
    /// Removes a province that has no pixels and no state.
    RemoveProvince(ProvinceId),
    /// Sets pixels `(x, y)` to a province (0: no province).
    SetPixels(Vec<(u32, u32, ProvinceId)>),
    /// Several edits as one: all are applied or none.
    Batch(Vec<MapEdit>),
}

fn err(msg: impl Into<String>) -> MapError {
    MapError::Edit(msg.into())
}

impl Map {
    /// What changed since loading or the last [`Map::clear_edited`].
    pub fn edited(&self) -> &Edited {
        &self.edited
    }

    /// Forgets the changes (after saving them).
    pub fn clear_edited(&mut self) {
        self.edited = Edited::default();
    }

    /// Applies an edit and returns the edit that undoes it. An edit that
    /// cannot be applied changes nothing.
    pub fn apply(&mut self, edit: MapEdit) -> Result<MapEdit, MapError> {
        match edit {
            MapEdit::SetOwner { state, owner } => {
                let s = self.state_mut(state)?;
                let old = std::mem::replace(&mut s.owner, owner);
                Ok(MapEdit::SetOwner { state, owner: old })
            }
            MapEdit::SetController { state, controller } => {
                let s = self.state_mut(state)?;
                let old = std::mem::replace(&mut s.controller, controller);
                Ok(MapEdit::SetController {
                    state,
                    controller: old,
                })
            }
            MapEdit::SetCores { state, cores } => {
                let s = self.state_mut(state)?;
                let old = std::mem::replace(&mut s.cores, cores);
                Ok(MapEdit::SetCores { state, cores: old })
            }
            MapEdit::ReplaceState(new) => {
                let current = self
                    .state(new.id)
                    .ok_or_else(|| err(format!("no state {}", new.id)))?;
                if current.provinces != new.provinces {
                    return Err(err(
                        "replacing a state cannot change its provinces; move them instead",
                    ));
                }
                let s = self.state_mut(new.id)?;
                let old = std::mem::replace(s, *new);
                Ok(MapEdit::ReplaceState(Box::new(old)))
            }
            MapEdit::MoveProvince { province, to } => self.move_province(province, to),
            MapEdit::AddState(state) => self.add_state(*state),
            MapEdit::RemoveState(id) => {
                let state = self
                    .state(id)
                    .ok_or_else(|| err(format!("no state {id}")))?;
                if !state.provinces.is_empty() {
                    return Err(err(format!("state {id} still has provinces")));
                }
                let old = self.states.remove(&id).expect("checked");
                self.edited.states.insert(id);
                Ok(MapEdit::AddState(Box::new(old)))
            }
            MapEdit::SetCountry(country) => {
                let tag = country.tag.clone();
                self.edited.countries.insert(tag.clone());
                Ok(match self.countries.insert(tag.clone(), country) {
                    Some(old) => MapEdit::SetCountry(old),
                    None => MapEdit::RemoveCountry(tag),
                })
            }
            MapEdit::RemoveCountry(tag) => {
                let old = self
                    .countries
                    .remove(&tag)
                    .ok_or_else(|| err(format!("no country {tag}")))?;
                self.edited.countries.insert(tag);
                Ok(MapEdit::SetCountry(old))
            }
            MapEdit::SetProvinceDef(def) => self.set_province_def(def),
            MapEdit::AddProvince(def) => self.add_province(def),
            MapEdit::RemoveProvince(id) => self.remove_province(id),
            MapEdit::SetPixels(pixels) => self.set_pixels(pixels),
            MapEdit::Batch(edits) => {
                let mut undo = Vec::with_capacity(edits.len());
                for edit in edits {
                    match self.apply(edit) {
                        Ok(inverse) => undo.push(inverse),
                        Err(e) => {
                            for inverse in undo.into_iter().rev() {
                                self.apply(inverse).expect("an inverse applies");
                            }
                            return Err(e);
                        }
                    }
                }
                undo.reverse();
                Ok(MapEdit::Batch(undo))
            }
        }
    }

    fn state_mut(&mut self, id: StateId) -> Result<&mut State, MapError> {
        let state = self
            .states
            .get_mut(&id)
            .ok_or_else(|| err(format!("no state {id}")))?;
        self.edited.states.insert(id);
        Ok(state)
    }

    fn move_province(
        &mut self,
        province: ProvinceId,
        to: Option<StateId>,
    ) -> Result<MapEdit, MapError> {
        if self.province(province).is_none() {
            return Err(err(format!("no province {province}")));
        }
        if let Some(to) = to
            && self.state(to).is_none()
        {
            return Err(err(format!("no state {to}")));
        }
        let from = self.state_of(province);
        if from == to {
            return Ok(MapEdit::MoveProvince { province, to });
        }
        if let Some(from) = from {
            let s = self.state_mut(from)?;
            s.provinces.retain(|&p| p != province);
        }
        if let Some(to) = to {
            let s = self.state_mut(to)?;
            let at = s.provinces.partition_point(|&p| p < province);
            s.provinces.insert(at, province);
        }
        self.province_state[province as usize] = to.unwrap_or(0);
        Ok(MapEdit::MoveProvince { province, to: from })
    }

    fn add_state(&mut self, mut state: State) -> Result<MapEdit, MapError> {
        let id = state.id;
        if id == 0 || self.states.contains_key(&id) {
            return Err(err(format!("state id {id} is in use")));
        }
        for &p in &state.provinces {
            if self.province(p).is_none() {
                return Err(err(format!("no province {p}")));
            }
            if let Some(other) = self.state_of(p) {
                return Err(err(format!("province {p} is in state {other}")));
            }
        }
        state.provinces.sort_unstable();
        state.provinces.dedup();
        for &p in &state.provinces {
            self.province_state[p as usize] = id;
        }
        self.states.insert(id, state);
        self.edited.states.insert(id);
        Ok(MapEdit::RemoveState(id))
    }

    fn position(&self, id: ProvinceId) -> Result<usize, MapError> {
        match self.index.get(id as usize) {
            Some(&i) if i != u32::MAX => Ok(i as usize),
            _ => Err(err(format!("no province {id}"))),
        }
    }

    fn color_in_use(&self, color: [u8; 3], except: ProvinceId) -> Option<ProvinceId> {
        self.provinces
            .iter()
            .find(|p| p.def.color == color && p.id() != except)
            .map(Province::id)
    }

    fn set_province_def(&mut self, def: ProvinceDef) -> Result<MapEdit, MapError> {
        let i = self.position(def.id)?;
        if let Some(other) = self.color_in_use(def.color, def.id) {
            return Err(err(format!("province {other} has that colour")));
        }
        let old = std::mem::replace(&mut self.provinces[i].def, def);
        let id = old.id;
        let mut affected = self.provinces[i].neighbours.clone();
        affected.push(id);
        for p in affected {
            self.update_coastal(p);
        }
        self.edited.provinces.insert(id);
        Ok(MapEdit::SetProvinceDef(old))
    }

    fn update_coastal(&mut self, id: ProvinceId) {
        let Ok(i) = self.position(id) else { return };
        let p = &self.provinces[i];
        let coastal = p.def.coastal.unwrap_or_else(|| {
            p.def.kind == ProvinceKind::Land
                && p.neighbours.iter().any(|&n| {
                    self.province(n)
                        .is_some_and(|n| n.kind() == ProvinceKind::Sea)
                })
        });
        self.provinces[i].coastal = coastal;
    }

    fn add_province(&mut self, def: ProvinceDef) -> Result<MapEdit, MapError> {
        let id = def.id;
        if id == 0 || self.position(id).is_ok() {
            return Err(err(format!("province id {id} is in use")));
        }
        if let Some(other) = self.color_in_use(def.color, id) {
            return Err(err(format!("province {other} has that colour")));
        }
        let at = self.provinces.partition_point(|p| p.id() < id);
        self.provinces.insert(
            at,
            Province {
                coastal: def.coastal.unwrap_or(false),
                def,
                bbox: Rect::default(),
                pixels: 0,
                centroid: [0.0, 0.0],
                label: [0, 0],
                neighbours: Vec::new(),
            },
        );
        if self.index.len() <= id as usize {
            self.index.resize(id as usize + 1, u32::MAX);
            self.province_state.resize(id as usize + 1, 0);
        }
        self.reindex();
        self.edited.provinces.insert(id);
        Ok(MapEdit::RemoveProvince(id))
    }

    fn remove_province(&mut self, id: ProvinceId) -> Result<MapEdit, MapError> {
        let i = self.position(id)?;
        if self.provinces[i].pixels > 0 {
            return Err(err(format!("province {id} still has pixels")));
        }
        if let Some(state) = self.state_of(id) {
            return Err(err(format!("province {id} is in state {state}")));
        }
        let old = self.provinces.remove(i);
        self.index[id as usize] = u32::MAX;
        // Keep the id bound tight so removing undoes adding exactly.
        while self.index.len() > 1 && self.index.last() == Some(&u32::MAX) {
            self.index.pop();
            self.province_state.pop();
        }
        self.reindex();
        self.edited.provinces.insert(id);
        Ok(MapEdit::AddProvince(old.def))
    }

    fn reindex(&mut self) {
        self.index.fill(u32::MAX);
        for (i, p) in self.provinces.iter().enumerate() {
            self.index[p.id() as usize] = i as u32;
        }
    }

    fn set_pixels(&mut self, pixels: Vec<(u32, u32, ProvinceId)>) -> Result<MapEdit, MapError> {
        let (w, h) = (self.raster.width, self.raster.height);
        for &(x, y, id) in &pixels {
            if x >= w || y >= h {
                return Err(err(format!("pixel ({x}, {y}) is outside the map")));
            }
            if id != 0 {
                self.position(id)?;
            }
        }
        let mut undo = Vec::with_capacity(pixels.len());
        for &(x, y, id) in &pixels {
            let slot = &mut self.raster.ids[(y * w + x) as usize];
            undo.push((x, y, *slot));
            for p in [*slot, id] {
                if p != 0 {
                    self.edited.provinces.insert(p);
                }
            }
            *slot = id;
        }
        undo.reverse();
        self.edited.raster = true;
        self.rederive();
        Ok(MapEdit::SetPixels(undo))
    }

    /// Recomputes province statistics, neighbours and edges from the raster.
    fn rederive(&mut self) {
        let defs: Vec<ProvinceDef> = self.provinces.iter().map(|p| p.def.clone()).collect();
        let mut ignored = Vec::new();
        let derived = build::derive(
            &self.raster,
            &defs,
            &self.adjacencies,
            self.wrap_x,
            &mut ignored,
        );
        self.provinces = derived.provinces;
        self.edges = derived.edges;
    }
}
