//! What a game's map is made of, as read from its files by a [`MapSource`]
//! (`crate::MapSource`). Plain data: no file names, no derived values.

use crate::RgbImage;
use std::collections::BTreeMap;

/// A province's game id (the number in the game's definitions).
pub type ProvinceId = u32;
/// A state's game id.
pub type StateId = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ProvinceKind {
    #[default]
    Land,
    Sea,
    Lake,
}

impl ProvinceKind {
    pub fn is_water(self) -> bool {
        !matches!(self, ProvinceKind::Land)
    }
}

/// One line of the game's province definitions.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProvinceDef {
    pub id: ProvinceId,
    /// Colour of the province in the province bitmap.
    pub color: [u8; 3],
    pub kind: ProvinceKind,
    /// `None`: computed (a land province touching a sea province).
    pub coastal: Option<bool>,
    /// The game's terrain name (`plains`, `ocean`, …).
    pub terrain: String,
    /// Index into [`MapInput::continents`] + 1; 0 = none.
    pub continent: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AdjacencyKind {
    /// Extra connection between provinces that do not touch (a strait).
    Crossing,
    /// Provinces that touch but cannot be crossed between.
    Impassable,
}

/// An entry of the game's adjacency list (connections the bitmap does not
/// show, or blocks).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adjacency {
    pub from: ProvinceId,
    pub to: ProvinceId,
    pub kind: AdjacencyKind,
    /// The (sea) province a crossing goes through.
    pub through: Option<ProvinceId>,
}

/// A state as set up at the start date. Countries are game tags.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct State {
    pub id: StateId,
    /// Localisation key of the name (`STATE_1`).
    pub key: String,
    /// Display name (localised, else the key).
    pub name: String,
    /// Provinces in this state, sorted.
    pub provinces: Vec<ProvinceId>,
    pub owner: Option<String>,
    /// `None`: the owner controls it.
    pub controller: Option<String>,
    pub cores: Vec<String>,
    pub claims: Vec<String>,
    pub manpower: i64,
    /// State category (`town`, `city`, …).
    pub category: Option<String>,
    /// State-wide buildings: name → level.
    pub buildings: BTreeMap<String, i64>,
    /// Buildings placed in one province (naval bases, bunkers): province →
    /// name → level.
    pub province_buildings: BTreeMap<ProvinceId, BTreeMap<String, i64>>,
    /// Victory points: province and value.
    pub victory_points: Vec<(ProvinceId, f64)>,
    pub impassable: bool,
    /// Resources the state produces (`oil`, `steel`, …): name → amount.
    pub resources: BTreeMap<String, f64>,
}

/// A country that can own states.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Country {
    pub tag: String,
    pub name: String,
    /// Map colour.
    pub color: [u8; 3],
    /// The state holding its capital at the start, if known.
    pub capital: Option<StateId>,
}

/// A named group of provinces (weather / strategic regions).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Region {
    pub id: u32,
    pub key: String,
    pub name: String,
    pub provinces: Vec<ProvinceId>,
}

/// A railway: a line through provinces, with a level (1 = lowest).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Railway {
    pub level: u32,
    /// The provinces it runs through, in order.
    pub provinces: Vec<ProvinceId>,
}

/// Everything a [`crate::MapSource`] reads from the game, before anything
/// is derived. [`crate::Map::build`] turns it into a [`crate::Map`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MapInput {
    /// The province bitmap.
    pub image: RgbImage,
    pub provinces: Vec<ProvinceDef>,
    pub adjacencies: Vec<Adjacency>,
    pub states: Vec<State>,
    pub countries: Vec<Country>,
    pub regions: Vec<Region>,
    /// Continent names; [`ProvinceDef::continent`] `n` is `continents[n - 1]`.
    pub continents: Vec<String>,
    /// The map wraps around horizontally (the left and right edge touch).
    pub wrap_x: bool,
    /// Provinces with a supply hub (a node of the supply network).
    pub supply_nodes: Vec<ProvinceId>,
    /// Railways between supply hubs.
    pub railways: Vec<Railway>,
    /// Problems the source found while reading (bad lines, unreadable files).
    pub warnings: Vec<crate::MapWarning>,
}
