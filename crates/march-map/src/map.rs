//! The loaded map: raster, provinces, states, countries and lookups.

use crate::MapWarning;
use crate::borders::Edge;
use crate::build;
use crate::edit::Edited;
use crate::input::{
    Adjacency, Country, MapInput, ProvinceDef, ProvinceId, ProvinceKind, Railway, Region, State,
    StateId,
};
use std::collections::BTreeMap;

/// One province id per pixel, rows top-down (`ids[y * width + x]`); 0 = no
/// province. Upload as an `R32Uint` texture and colour it in a shader with a
/// palette from [`Map::palette`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProvinceRaster {
    pub width: u32,
    pub height: u32,
    pub ids: Vec<u32>,
}

impl ProvinceRaster {
    pub fn get(&self, x: u32, y: u32) -> Option<ProvinceId> {
        (x < self.width && y < self.height).then(|| self.ids[(y * self.width + x) as usize])
    }
}

/// Pixel rectangle, `x1`/`y1` exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

/// A province: its definition plus data derived from the raster.
#[derive(Debug, Clone, PartialEq)]
pub struct Province {
    pub def: ProvinceDef,
    /// [`ProvinceDef::coastal`], or computed: land touching a sea province.
    pub coastal: bool,
    /// Bounding box of its pixels (empty when it has none).
    pub bbox: Rect,
    /// Number of pixels.
    pub pixels: u32,
    /// Mean of its pixel centres (may lie outside a concave province).
    pub centroid: [f32; 2],
    /// A pixel of the province near the centroid: where to put a label or
    /// marker.
    pub label: [u32; 2],
    /// Provinces it touches in the raster or is connected to by a crossing,
    /// sorted.
    pub neighbours: Vec<ProvinceId>,
}

impl Province {
    pub fn id(&self) -> ProvinceId {
        self.def.id
    }

    pub fn kind(&self) -> ProvinceKind {
        self.def.kind
    }
}

/// How [`Map::palette`] colours provinces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    /// The province bitmap colours.
    Provinces,
    /// One stable colour per state.
    States,
    /// The owner's map colour.
    Political,
}

/// Colour of water provinces in [`Map::palette`].
pub const WATER_COLOR: [u8; 4] = [62, 92, 128, 255];
/// Colour of land without an owner (or with an unknown one).
pub const UNOWNED_COLOR: [u8; 4] = [128, 128, 128, 255];

/// A [`MapInput`] with the bitmap rasterised and definitions checked:
/// what the cache stores. Everything else is derived from it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Parts {
    pub raster: ProvinceRaster,
    pub defs: Vec<ProvinceDef>,
    pub adjacencies: Vec<Adjacency>,
    pub states: Vec<State>,
    pub countries: Vec<Country>,
    pub regions: Vec<Region>,
    pub continents: Vec<String>,
    pub wrap_x: bool,
    pub supply_nodes: Vec<ProvinceId>,
    pub railways: Vec<Railway>,
    pub warnings: Vec<MapWarning>,
}

impl Parts {
    pub fn from_input(input: MapInput) -> Parts {
        let mut warnings = input.warnings;
        let (defs, by_color) = build::definitions(input.provinces, &mut warnings);
        let raster = build::rasterise(&input.image, &by_color, &mut warnings);
        Parts {
            raster,
            defs,
            adjacencies: input.adjacencies,
            states: input.states,
            countries: input.countries,
            regions: input.regions,
            continents: input.continents,
            wrap_x: input.wrap_x,
            supply_nodes: input.supply_nodes,
            railways: input.railways,
            warnings,
        }
    }
}

/// The map of a game: build it with [`Map::build`] or
/// [`crate::load_cached`].
#[derive(Debug, Clone, PartialEq)]
pub struct Map {
    pub(crate) raster: ProvinceRaster,
    pub(crate) provinces: Vec<Province>,
    /// Province id → position in `provinces` (`u32::MAX`: none).
    pub(crate) index: Vec<u32>,
    pub(crate) adjacencies: Vec<Adjacency>,
    pub(crate) states: BTreeMap<StateId, State>,
    /// Province id → state id (0: none).
    pub(crate) province_state: Vec<StateId>,
    pub(crate) countries: BTreeMap<String, Country>,
    pub(crate) regions: Vec<Region>,
    pub(crate) continents: Vec<String>,
    pub(crate) edges: Vec<Edge>,
    pub(crate) wrap_x: bool,
    pub(crate) supply_nodes: Vec<ProvinceId>,
    pub(crate) railways: Vec<Railway>,
    pub(crate) warnings: Vec<MapWarning>,
    pub(crate) edited: Edited,
}

impl Map {
    /// Rasterises the bitmap and derives everything else.
    pub fn build(input: MapInput) -> Map {
        Map::from_parts(Parts::from_input(input))
    }

    /// Builds from an already rasterised bitmap (the cache's form).
    pub(crate) fn from_parts(parts: Parts) -> Map {
        let Parts {
            raster,
            defs,
            adjacencies,
            states,
            countries,
            regions,
            continents,
            wrap_x,
            supply_nodes,
            railways,
            mut warnings,
        } = parts;
        let derived = build::derive(&raster, &defs, &adjacencies, wrap_x, &mut warnings);
        let mut country_map = BTreeMap::new();
        for c in countries {
            country_map.entry(c.tag.clone()).or_insert(c);
        }
        let mut province_state = vec![0; derived.index.len()];
        let mut state_map = BTreeMap::new();
        for mut state in states {
            if state_map.contains_key(&state.id) {
                warnings.push(MapWarning::DuplicateState { state: state.id });
                continue;
            }
            let mut kept = Vec::with_capacity(state.provinces.len());
            for p in std::mem::take(&mut state.provinces) {
                let known = derived
                    .index
                    .get(p as usize)
                    .is_some_and(|&i| i != u32::MAX);
                if !known {
                    warnings.push(MapWarning::UnknownProvince {
                        state: state.id,
                        province: p,
                    });
                } else if province_state[p as usize] != 0 {
                    if province_state[p as usize] != state.id {
                        warnings.push(MapWarning::ProvinceInTwoStates {
                            province: p,
                            first: province_state[p as usize],
                            second: state.id,
                        });
                    }
                } else {
                    province_state[p as usize] = state.id;
                    kept.push(p);
                }
            }
            kept.sort_unstable();
            state.provinces = kept;
            if let Some(tag) = &state.owner
                && !country_map.contains_key(tag)
            {
                warnings.push(MapWarning::UnknownCountry {
                    state: state.id,
                    tag: tag.clone(),
                });
            }
            state_map.insert(state.id, state);
        }
        Map {
            raster,
            provinces: derived.provinces,
            index: derived.index,
            adjacencies,
            states: state_map,
            province_state,
            countries: country_map,
            regions,
            continents,
            edges: derived.edges,
            wrap_x,
            supply_nodes,
            railways,
            warnings,
            edited: Edited::default(),
        }
    }

    pub fn raster(&self) -> &ProvinceRaster {
        &self.raster
    }

    pub fn width(&self) -> u32 {
        self.raster.width
    }

    pub fn height(&self) -> u32 {
        self.raster.height
    }

    /// The map wraps around horizontally.
    pub fn wraps_x(&self) -> bool {
        self.wrap_x
    }

    /// Problems found while loading.
    pub fn warnings(&self) -> &[MapWarning] {
        &self.warnings
    }

    /// Every province, sorted by id.
    pub fn provinces(&self) -> &[Province] {
        &self.provinces
    }

    pub fn province(&self, id: ProvinceId) -> Option<&Province> {
        let i = *self.index.get(id as usize)?;
        self.provinces.get(i as usize)
    }

    /// Largest province id + 1: the length of [`Map::palette`].
    pub fn id_bound(&self) -> usize {
        self.index.len()
    }

    /// The province id at a pixel (0 = no province); `None` outside the map.
    pub fn province_at(&self, x: u32, y: u32) -> Option<ProvinceId> {
        self.raster.get(x, y)
    }

    pub fn adjacencies(&self) -> &[Adjacency] {
        &self.adjacencies
    }

    /// The adjacency entry between two provinces, in either direction.
    pub fn adjacency(&self, a: ProvinceId, b: ProvinceId) -> Option<&Adjacency> {
        self.adjacencies
            .iter()
            .find(|x| (x.from, x.to) == (a, b) || (x.from, x.to) == (b, a))
    }

    pub fn state(&self, id: StateId) -> Option<&State> {
        self.states.get(&id)
    }

    /// Every state, by id.
    pub fn states(&self) -> impl Iterator<Item = &State> {
        self.states.values()
    }

    pub fn state_of(&self, province: ProvinceId) -> Option<StateId> {
        self.province_state
            .get(province as usize)
            .copied()
            .filter(|&s| s != 0)
    }

    pub fn owner_of(&self, province: ProvinceId) -> Option<&str> {
        self.state(self.state_of(province)?)?.owner.as_deref()
    }

    /// The controller (the owner unless set).
    pub fn controller_of(&self, province: ProvinceId) -> Option<&str> {
        let state = self.state(self.state_of(province)?)?;
        state.controller.as_deref().or(state.owner.as_deref())
    }

    pub fn state_at(&self, x: u32, y: u32) -> Option<StateId> {
        self.state_of(self.province_at(x, y)?)
    }

    pub fn owner_at(&self, x: u32, y: u32) -> Option<&str> {
        self.owner_of(self.province_at(x, y)?)
    }

    pub fn country(&self, tag: &str) -> Option<&Country> {
        self.countries.get(tag)
    }

    /// Every country, by tag.
    pub fn countries(&self) -> impl Iterator<Item = &Country> {
        self.countries.values()
    }

    /// States owned by `tag`, by id.
    pub fn country_states(&self, tag: &str) -> Vec<StateId> {
        self.states
            .values()
            .filter(|s| s.owner.as_deref() == Some(tag))
            .map(|s| s.id)
            .collect()
    }

    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    /// The region containing a province.
    pub fn region_of(&self, province: ProvinceId) -> Option<&Region> {
        self.regions
            .iter()
            .find(|r| r.provinces.contains(&province))
    }

    pub fn continents(&self) -> &[String] {
        &self.continents
    }

    /// Provinces with a supply hub.
    pub fn supply_nodes(&self) -> &[ProvinceId] {
        &self.supply_nodes
    }

    /// Railways between supply hubs.
    pub fn railways(&self) -> &[Railway] {
        &self.railways
    }

    /// A pixel inside the state near its centre, for its label.
    pub fn state_label(&self, id: StateId) -> Option<[u32; 2]> {
        let state = self.state(id)?;
        let (mut n, mut sx, mut sy) = (0f64, 0f64, 0f64);
        let mut biggest: Option<&Province> = None;
        for p in state.provinces.iter().filter_map(|&p| self.province(p)) {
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
        if self.state_at(x, y) == Some(id) {
            Some([x, y])
        } else {
            Some(biggest.label)
        }
    }

    /// RGBA colour per province id (index = id, length [`Map::id_bound`]):
    /// the lookup table a shader colours the raster with. Id 0 and ids
    /// without a province are transparent.
    pub fn palette(&self, mode: ColorMode) -> Vec<[u8; 4]> {
        let mut out = vec![[0, 0, 0, 0]; self.index.len()];
        for p in &self.provinces {
            let [r, g, b] = p.def.color;
            out[p.id() as usize] = match mode {
                ColorMode::Provinces => [r, g, b, 255],
                _ if p.kind().is_water() => WATER_COLOR,
                ColorMode::States => match self.state_of(p.id()) {
                    Some(s) => state_color(s),
                    None => UNOWNED_COLOR,
                },
                ColorMode::Political => self
                    .owner_of(p.id())
                    .and_then(|t| self.country(t))
                    .map(|c| [c.color[0], c.color[1], c.color[2], 255])
                    .unwrap_or(UNOWNED_COLOR),
            };
        }
        out
    }
}

/// A stable, mid-bright colour for a state id.
fn state_color(id: StateId) -> [u8; 4] {
    let h = id.wrapping_mul(2_654_435_761).rotate_left(13) ^ 0x9e37_79b9;
    let c = |s: u32| 60 + ((h >> s) & 0xff) as u8 % 160;
    [c(0), c(8), c(16), 255]
}
