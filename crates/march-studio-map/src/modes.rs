//! Map modes: how provinces are coloured, which borders a mode adds, its
//! legend, the markers and lines it draws on top, and the line it adds to
//! the hover card. Everything comes from `march-map` data; nothing here
//! knows a particular game (terrain and resource names are only matched to
//! nicer colours when they are common words).

use crate::card::readable;
use crate::scene::Scene;
use egui::{Color32, Pos2, pos2};
use march_map::{ColorMode, ProvinceId};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MapMode {
    /// States coloured by their owner's map colour.
    #[default]
    Political,
    /// Each state its own colour.
    States,
    /// Each province by its terrain.
    Terrain,
    /// Strategic regions (land and sea), with their borders.
    StrategicRegions,
    /// The supply network: infrastructure, supply hubs and railways.
    Supply,
    /// Each state by its largest resource.
    Resources,
    /// One building's level per state (index into `Scene::buildings`).
    Buildings(usize),
    /// Victory points.
    VictoryPoints,
    /// Continents, with their borders.
    Continents,
}

impl MapMode {
    pub const ALL: [MapMode; 9] = [
        MapMode::Political,
        MapMode::States,
        MapMode::Terrain,
        MapMode::StrategicRegions,
        MapMode::Supply,
        MapMode::Resources,
        MapMode::Buildings(0),
        MapMode::VictoryPoints,
        MapMode::Continents,
    ];

    pub fn name(self) -> &'static str {
        match self {
            MapMode::Political => "Political",
            MapMode::States => "States",
            MapMode::Terrain => "Terrain",
            MapMode::StrategicRegions => "Strategic regions",
            MapMode::Supply => "Supply",
            MapMode::Resources => "Resources",
            MapMode::Buildings(_) => "Buildings",
            MapMode::VictoryPoints => "Victory points",
            MapMode::Continents => "Continents",
        }
    }

    pub fn icon(self) -> &'static str {
        use march_studio_ui::icons;
        match self {
            MapMode::Political => icons::FLAG,
            MapMode::States => icons::SQUARES_FOUR,
            MapMode::Terrain => icons::MOUNTAINS,
            MapMode::StrategicRegions => icons::COMPASS,
            MapMode::Supply => icons::TRAIN,
            MapMode::Resources => icons::DROP,
            MapMode::Buildings(_) => icons::FACTORY,
            MapMode::VictoryPoints => icons::STAR,
            MapMode::Continents => icons::GLOBE_HEMISPHERE_EAST,
        }
    }

    /// Same mode, ignoring the building chosen.
    pub fn same_kind(self, other: MapMode) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    /// How much the mode colour tints the sea (modes about water).
    pub fn sea_tint(self) -> f32 {
        match self {
            MapMode::StrategicRegions => 0.38,
            _ => 0.0,
        }
    }

    /// How strongly the mode colour covers the game's terrain in the game
    /// look (the flat look always shows it fully).
    pub fn look_blend(self) -> f32 {
        match self {
            MapMode::Political => 0.5,
            MapMode::States => 0.6,
            MapMode::Terrain => 0.0,
            MapMode::Continents | MapMode::StrategicRegions => 0.6,
            _ => 0.82,
        }
    }
}

/// One line of a legend.
#[derive(Debug, Clone, PartialEq)]
pub struct LegendEntry {
    pub color: Color32,
    pub label: String,
    /// Shown right-aligned (a count or amount).
    pub value: Option<String>,
}

/// A colour ramp: low colour, high colour, low label, high label.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    pub low: Color32,
    pub high: Color32,
    pub low_label: String,
    pub high_label: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Legend {
    pub title: String,
    pub entries: Vec<LegendEntry>,
    pub gradient: Option<Gradient>,
    /// A sentence under the entries.
    pub note: Option<String>,
}

/// Something a mode draws on top of the map at a province.
#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub at: Pos2,
    pub kind: MarkerKind,
    /// Relative size (0–1).
    pub size: f32,
    pub text: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerKind {
    SupplyHub,
    VictoryPoint,
}

/// A line a mode draws on top of the map (railways).
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub points: Vec<Pos2>,
    pub level: u32,
}

/// Overlays of a mode, in map pixels.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Overlay {
    pub markers: Vec<Marker>,
    pub lines: Vec<Line>,
}

const NO_DATA: [u8; 4] = [120, 118, 112, 60];

fn opaque(c: [u8; 4]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// A sequential ramp (perceptually even, colour-blind safe): `t` in 0–1.
pub fn ramp(t: f32) -> [u8; 4] {
    const STOPS: [[f32; 3]; 5] = [
        [68.0, 1.0, 84.0],
        [59.0, 82.0, 139.0],
        [33.0, 145.0, 140.0],
        [94.0, 201.0, 98.0],
        [253.0, 231.0, 37.0],
    ];
    let t = t.clamp(0.0, 1.0) * 4.0;
    let i = (t.floor() as usize).min(3);
    let f = t - i as f32;
    let (a, b) = (STOPS[i], STOPS[i + 1]);
    let c = |k: usize| (a[k] + (b[k] - a[k]) * f).round() as u8;
    [c(0), c(1), c(2), 255]
}

/// Red (poor) → amber → green (good): `t` in 0–1.
fn quality(t: f32) -> [u8; 4] {
    const STOPS: [[f32; 3]; 3] = [
        [178.0, 64.0, 52.0],
        [222.0, 184.0, 72.0],
        [82.0, 166.0, 92.0],
    ];
    let t = t.clamp(0.0, 1.0) * 2.0;
    let i = (t.floor() as usize).min(1);
    let f = t - i as f32;
    let (a, b) = (STOPS[i], STOPS[i + 1]);
    let c = |k: usize| (a[k] + (b[k] - a[k]) * f).round() as u8;
    [c(0), c(1), c(2), 255]
}

/// A stable colour for a key: hashed hue, even saturation and lightness.
pub fn hashed(key: u32, s: f32, l: f32) -> [u8; 4] {
    let h = key.wrapping_mul(2_654_435_761).rotate_left(7) as f32 / u32::MAX as f32;
    let [r, g, b] = hsl(h, s, l);
    [r, g, b, 255]
}

fn hsl(h: f32, s: f32, l: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(1.0) * 6.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let byte = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    [byte(r), byte(g), byte(b)]
}

/// Qualitative colours for a handful of categories.
const CATEGORICAL: [[u8; 4]; 10] = [
    [86, 140, 196, 255],
    [222, 142, 60, 255],
    [98, 170, 98, 255],
    [204, 84, 84, 255],
    [150, 116, 190, 255],
    [164, 112, 86, 255],
    [214, 128, 182, 255],
    [140, 140, 140, 255],
    [190, 190, 70, 255],
    [70, 182, 196, 255],
];

/// Colours for terrain names that are common words; others are hashed.
fn terrain_color(name: &str) -> [u8; 4] {
    let known = [
        ("plains", [196, 186, 116]),
        ("farmland", [210, 196, 110]),
        ("forest", [74, 128, 70]),
        ("hills", [160, 136, 92]),
        ("mountain", [128, 110, 104]),
        ("desert", [226, 200, 140]),
        ("marsh", [96, 130, 112]),
        ("jungle", [46, 110, 60]),
        ("urban", [150, 150, 158]),
        ("tundra", [176, 190, 186]),
        ("ocean", [44, 76, 120]),
        ("lakes", [70, 120, 170]),
    ];
    known
        .iter()
        .find(|(k, _)| name == *k || name.contains(k))
        .map(|(_, c)| [c[0], c[1], c[2], 255])
        .unwrap_or_else(|| hashed(name.bytes().map(u32::from).sum(), 0.35, 0.55))
}

/// Colours for resource names that are common words; others are hashed.
fn resource_color(name: &str) -> [u8; 4] {
    let known = [
        ("oil", [36, 32, 40]),
        ("steel", [70, 118, 188]),
        ("aluminium", [232, 232, 240]),
        ("aluminum", [232, 232, 240]),
        ("rubber", [78, 172, 72]),
        ("tungsten", [168, 96, 204]),
        ("chromium", [36, 182, 186]),
        ("coal", [132, 86, 52]),
    ];
    known
        .iter()
        .find(|(k, _)| name == *k)
        .map(|(_, c)| [c[0], c[1], c[2], 255])
        .unwrap_or_else(|| hashed(name.bytes().map(u32::from).sum(), 0.5, 0.55))
}

/// A building's level in a province: its state's level plus what is built
/// in the province itself.
fn building_level(scene: &Scene, building: &str, province: ProvinceId) -> f64 {
    let Some(state) = scene
        .layered()
        .state_of(province)
        .and_then(|s| scene.layered().state(s))
    else {
        return 0.0;
    };
    let own = state
        .province_buildings
        .get(&province)
        .and_then(|b| b.get(building))
        .copied()
        .unwrap_or(0);
    (state.buildings.get(building).copied().unwrap_or(0) + own) as f64
}

/// The highest level of a building anywhere.
fn building_max(scene: &Scene, building: &str) -> f64 {
    scene
        .map
        .provinces()
        .iter()
        .map(|p| building_level(scene, building, p.id()))
        .fold(0.0, f64::max)
}

fn building_name(scene: &Scene, i: usize) -> Option<&str> {
    scene.buildings.get(i).map(String::as_str)
}

/// Largest resource of a state, and its amount.
fn main_resource(state: &march_map::State) -> Option<(&str, f64)> {
    state
        .resources
        .iter()
        .filter(|(_, v)| **v > 0.0)
        .max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(a.0)))
        .map(|(k, v)| (k.as_str(), *v))
}

/// The infrastructure building, when the scene was told one and the data
/// has it.
fn infrastructure_key(scene: &Scene) -> Option<&str> {
    scene
        .infrastructure
        .as_deref()
        .filter(|b| scene.buildings.iter().any(|x| x == b))
}

fn vp_max(scene: &Scene) -> f64 {
    scene
        .layered()
        .states()
        .flat_map(|s| s.victory_points.iter().map(|v| v.1))
        .fold(1.0, f64::max)
}

/// Fill colour per province id (length `id_bound`).
pub fn colors(scene: &Scene, mode: MapMode) -> Vec<[u8; 4]> {
    let map = &*scene.map;
    let mut out = vec![[0, 0, 0, 0]; map.id_bound()];
    match mode {
        MapMode::Political => {
            // The owners as set up (a mod's setup over the game's).
            let layered = scene.layered();
            out = map.palette(ColorMode::Political);
            for p in map.provinces().iter().filter(|p| !p.kind().is_water()) {
                let owner = layered.owner_of(p.id());
                out[p.id() as usize] = match owner.and_then(|t| map.country(t)) {
                    Some(c) => [c.color[0], c.color[1], c.color[2], 255],
                    // Unowned land: mostly the base shows through.
                    None if owner.is_none() => [150, 146, 136, 70],
                    None => march_map::UNOWNED_COLOR,
                };
            }
        }
        MapMode::States => out = scene.layered().palette(ColorMode::States),
        MapMode::Terrain => {
            for p in map.provinces() {
                out[p.id() as usize] =
                    terrain_color(scene.layered().terrain(p.id()).unwrap_or(&p.def.terrain));
            }
        }
        MapMode::StrategicRegions => {
            for p in map.provinces() {
                let r = scene.region_index[p.id() as usize];
                out[p.id() as usize] = if r == 0 {
                    NO_DATA
                } else if p.kind().is_water() {
                    hashed(r * 7 + 3, 0.35, 0.5)
                } else {
                    hashed(r * 7 + 3, 0.3, 0.6)
                };
            }
        }
        MapMode::Supply => {
            let key = infrastructure_key(scene);
            let max = key.map_or(1.0, |k| building_max(scene, k)).max(1.0);
            for p in map.provinces().iter().filter(|p| !p.kind().is_water()) {
                out[p.id() as usize] = match key {
                    Some(k) if scene.layered().state_of(p.id()).is_some() => {
                        quality((building_level(scene, k, p.id()) / max) as f32)
                    }
                    _ => NO_DATA,
                };
            }
        }
        MapMode::Resources => {
            let max = scene
                .layered()
                .states()
                .filter_map(main_resource)
                .map(|r| r.1)
                .fold(1.0, f64::max);
            for p in map.provinces().iter().filter(|p| !p.kind().is_water()) {
                let state = scene
                    .layered()
                    .state_of(p.id())
                    .and_then(|s| scene.layered().state(s));
                out[p.id() as usize] = match state.and_then(main_resource) {
                    Some((name, amount)) => {
                        let mut c = resource_color(name);
                        // More resource, more colour.
                        c[3] = (110.0 + 145.0 * ((amount.ln_1p() / max.ln_1p()) as f32)) as u8;
                        c
                    }
                    None => NO_DATA,
                };
            }
        }
        MapMode::Buildings(i) => {
            if let Some(b) = building_name(scene, i) {
                let max = building_max(scene, b).max(1.0);
                for p in map.provinces().iter().filter(|p| !p.kind().is_water()) {
                    let level = building_level(scene, b, p.id());
                    out[p.id() as usize] = if scene.layered().state_of(p.id()).is_none() {
                        NO_DATA
                    } else if level <= 0.0 {
                        [70, 66, 62, 200]
                    } else {
                        ramp((level / max) as f32)
                    };
                }
            }
        }
        MapMode::VictoryPoints => {
            let max = vp_max(scene);
            for p in map.provinces().iter().filter(|p| !p.kind().is_water()) {
                out[p.id() as usize] = [96, 92, 86, 170];
            }
            for s in scene.layered().states() {
                for &(p, v) in &s.victory_points {
                    if let Some(slot) = out.get_mut(p as usize) {
                        *slot = ramp(0.35 + 0.65 * (v.ln_1p() / max.ln_1p()) as f32);
                    }
                }
            }
        }
        MapMode::Continents => {
            for p in map.provinces() {
                let c = p.def.continent as usize;
                out[p.id() as usize] = if c == 0 || p.kind().is_water() {
                    NO_DATA
                } else {
                    CATEGORICAL[(c - 1) % CATEGORICAL.len()]
                };
            }
        }
    }
    out
}

/// The mode's group per province id: a border is drawn where it changes
/// (empty: no extra borders).
pub fn groups(scene: &Scene, mode: MapMode) -> Vec<u32> {
    let map = &*scene.map;
    match mode {
        MapMode::StrategicRegions => scene.region_index.clone(),
        MapMode::Continents => {
            let mut out = vec![0; map.id_bound()];
            for p in map.provinces().iter().filter(|p| !p.kind().is_water()) {
                out[p.id() as usize] = p.def.continent;
            }
            out
        }
        _ => Vec::new(),
    }
}

/// Markers and lines a mode draws on top of the map.
pub fn overlay(scene: &Scene, mode: MapMode) -> Overlay {
    let map = &*scene.map;
    let at = |p: ProvinceId| {
        map.province(p)
            .map(|q| pos2(q.label[0] as f32 + 0.5, q.label[1] as f32 + 0.5))
    };
    match mode {
        MapMode::Supply => Overlay {
            markers: map
                .supply_nodes()
                .iter()
                .filter_map(|&p| {
                    Some(Marker {
                        at: at(p)?,
                        kind: MarkerKind::SupplyHub,
                        size: 0.6,
                        text: None,
                    })
                })
                .collect(),
            lines: map
                .railways()
                .iter()
                .map(|r| Line {
                    points: r.provinces.iter().filter_map(|&p| at(p)).collect(),
                    level: r.level,
                })
                .collect(),
        },
        MapMode::VictoryPoints => {
            let max = vp_max(scene);
            let mut markers: Vec<Marker> = scene
                .layered()
                .states()
                .flat_map(|s| s.victory_points.iter())
                .filter_map(|&(p, v)| {
                    Some(Marker {
                        at: at(p)?,
                        kind: MarkerKind::VictoryPoint,
                        size: (v.ln_1p() / max.ln_1p()) as f32,
                        text: Some(format_amount(v)),
                    })
                })
                .collect();
            markers.sort_by(|a, b| b.size.total_cmp(&a.size));
            Overlay {
                markers,
                lines: Vec::new(),
            }
        }
        _ => Overlay::default(),
    }
}

fn format_amount(v: f64) -> String {
    if v.fract().abs() < 1e-6 {
        format!("{}", v as i64)
    } else {
        format!("{v:.1}")
    }
}

/// The legend card of a mode.
pub fn legend(scene: &Scene, mode: MapMode) -> Legend {
    let map = &*scene.map;
    let title = mode.name().to_owned();
    match mode {
        MapMode::Political => {
            let mut owned: std::collections::HashMap<&str, usize> = Default::default();
            for s in scene.layered().states() {
                if let Some(o) = &s.owner {
                    *owned.entry(o.as_str()).or_default() += 1;
                }
            }
            let mut biggest: Vec<(&str, [u8; 3], usize)> = map
                .countries()
                .map(|c| {
                    let n = owned.get(c.tag.as_str()).copied().unwrap_or(0);
                    (c.tag.as_str(), c.color, n)
                })
                .filter(|(_, _, n)| *n > 0)
                .collect();
            biggest.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(b.0)));
            let owners = biggest.len();
            let entries = biggest
                .iter()
                .take(6)
                .map(|(tag, c, n)| LegendEntry {
                    color: opaque([c[0], c[1], c[2], 255]),
                    label: map.country(tag).map_or(tag.to_string(), |c| c.name.clone()),
                    value: Some(format!("{n} states")),
                })
                .collect();
            Legend {
                title,
                entries,
                gradient: None,
                note: Some(format!(
                    "{owners} countries own land; thick lines are country borders, thin lines state borders."
                )),
            }
        }
        MapMode::States => Legend {
            title,
            entries: Vec::new(),
            gradient: None,
            note: Some(format!(
                "{} states, each its own colour.",
                scene.layered().states().count()
            )),
        },
        MapMode::Terrain => {
            let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
            for p in map.provinces().iter().filter(|p| !p.kind().is_water()) {
                *counts
                    .entry(scene.layered().terrain(p.id()).unwrap_or(&p.def.terrain))
                    .or_default() += 1;
            }
            let mut counts: Vec<_> = counts.into_iter().collect();
            counts.sort_by_key(|c| std::cmp::Reverse(c.1));
            Legend {
                title,
                entries: counts
                    .iter()
                    .take(10)
                    .map(|(t, n)| LegendEntry {
                        color: opaque(terrain_color(t)),
                        label: capitalise(&readable(t)),
                        value: Some(format!("{n}")),
                    })
                    .collect(),
                gradient: None,
                note: Some("Land provinces by terrain.".into()),
            }
        }
        MapMode::StrategicRegions => {
            let sea = map
                .regions()
                .iter()
                .filter(|r| {
                    r.provinces
                        .first()
                        .and_then(|&p| map.province(p))
                        .is_some_and(|p| p.kind().is_water())
                })
                .count();
            Legend {
                title,
                entries: Vec::new(),
                gradient: None,
                note: Some(format!(
                    "{} strategic regions ({} land, {sea} sea); light lines are region borders. \
                     Weather and air and naval zones follow them.",
                    map.regions().len(),
                    map.regions().len() - sea
                )),
            }
        }
        MapMode::Supply => {
            let key = infrastructure_key(scene);
            let max = key.map_or(0.0, |k| building_max(scene, k));
            Legend {
                title,
                entries: vec![
                    LegendEntry {
                        color: Color32::from_rgb(236, 226, 200),
                        label: "Supply hub".into(),
                        value: Some(format!("{}", map.supply_nodes().len())),
                    },
                    LegendEntry {
                        color: Color32::from_rgb(40, 34, 30),
                        label: "Railway (thicker: higher level)".into(),
                        value: Some(format!("{}", map.railways().len())),
                    },
                ],
                gradient: key.map(|k| Gradient {
                    low: opaque(quality(0.0)),
                    high: opaque(quality(1.0)),
                    low_label: format!("{} 0", capitalise(&readable(k))),
                    high_label: format_amount(max),
                }),
                note: Some(
                    "Supply flows from hubs along railways; land is coloured by infrastructure."
                        .into(),
                ),
            }
        }
        MapMode::Resources => {
            let mut totals: BTreeMap<&str, f64> = BTreeMap::new();
            for s in scene.layered().states() {
                for (k, v) in &s.resources {
                    *totals.entry(k.as_str()).or_default() += v;
                }
            }
            let mut totals: Vec<_> = totals.into_iter().collect();
            totals.sort_by(|a, b| b.1.total_cmp(&a.1));
            Legend {
                title,
                entries: totals
                    .iter()
                    .map(|(k, v)| LegendEntry {
                        color: opaque(resource_color(k)),
                        label: capitalise(&readable(k)),
                        value: Some(format_amount(v.round())),
                    })
                    .collect(),
                gradient: None,
                note: Some(
                    "States by their largest resource; stronger colour, more of it. \
                     Totals at the start date."
                        .into(),
                ),
            }
        }
        MapMode::Buildings(i) => {
            let Some(b) = building_name(scene, i) else {
                return Legend {
                    title,
                    note: Some("No buildings in the map data.".into()),
                    ..Legend::default()
                };
            };
            let max = building_max(scene, b);
            Legend {
                title,
                entries: Vec::new(),
                gradient: Some(Gradient {
                    low: opaque(ramp(0.0)),
                    high: opaque(ramp(1.0)),
                    low_label: "1".into(),
                    high_label: format_amount(max),
                }),
                note: Some(format!(
                    "{} level per province (state level plus what is built in the province).",
                    capitalise(&readable(b))
                )),
            }
        }
        MapMode::VictoryPoints => {
            let n: usize = scene
                .layered()
                .states()
                .map(|s| s.victory_points.len())
                .sum();
            Legend {
                title,
                entries: Vec::new(),
                gradient: Some(Gradient {
                    low: opaque(ramp(0.35)),
                    high: opaque(ramp(1.0)),
                    low_label: "1".into(),
                    high_label: format_amount(vp_max(scene)),
                }),
                note: Some(format!("{n} provinces with victory points.")),
            }
        }
        MapMode::Continents => {
            let mut counts = vec![0usize; map.continents().len()];
            for p in map.provinces().iter().filter(|p| !p.kind().is_water()) {
                if let Some(c) = (p.def.continent as usize).checked_sub(1)
                    && let Some(n) = counts.get_mut(c)
                {
                    *n += 1;
                }
            }
            Legend {
                title,
                entries: map
                    .continents()
                    .iter()
                    .enumerate()
                    .map(|(i, name)| LegendEntry {
                        color: opaque(CATEGORICAL[i % CATEGORICAL.len()]),
                        label: capitalise(&readable(name)),
                        value: Some(format!("{}", counts[i])),
                    })
                    .collect(),
                gradient: None,
                note: None,
            }
        }
    }
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// What the mode adds to the hover card for a province.
pub fn detail(scene: &Scene, mode: MapMode, province: ProvinceId) -> Option<String> {
    let map = &*scene.map;
    let state = scene
        .layered()
        .state_of(province)
        .and_then(|s| scene.layered().state(s));
    match mode {
        MapMode::Political | MapMode::States => None,
        MapMode::Terrain => scene
            .layered()
            .terrain(province)
            .map(|t| capitalise(&readable(t))),
        MapMode::StrategicRegions => scene
            .region(province)
            .map(|r| format!("Strategic region {} · {}", r.id, r.name)),
        MapMode::Supply => {
            let mut parts = Vec::new();
            if let Some(k) = infrastructure_key(scene)
                && state.is_some()
            {
                parts.push(format!(
                    "{} {}",
                    capitalise(&readable(k)),
                    format_amount(building_level(scene, k, province))
                ));
            }
            if map.supply_nodes().contains(&province) {
                parts.push("supply hub".into());
            }
            let rails = map
                .railways()
                .iter()
                .filter(|r| r.provinces.contains(&province))
                .map(|r| r.level)
                .max();
            if let Some(l) = rails {
                parts.push(format!("railway level {l}"));
            }
            (!parts.is_empty()).then(|| parts.join(" · "))
        }
        MapMode::Resources => {
            let s = state?;
            if s.resources.is_empty() {
                return Some("No resources".into());
            }
            Some(
                s.resources
                    .iter()
                    .map(|(k, v)| format!("{} {}", readable(k), format_amount(*v)))
                    .collect::<Vec<_>>()
                    .join(" · "),
            )
        }
        MapMode::Buildings(i) => {
            let b = building_name(scene, i)?;
            state?;
            Some(format!(
                "{} {}",
                capitalise(&readable(b)),
                format_amount(building_level(scene, b, province))
            ))
        }
        MapMode::VictoryPoints => {
            let s = state?;
            let here = s.victory_points.iter().find(|(p, _)| *p == province);
            let total: f64 = s.victory_points.iter().map(|v| v.1).sum();
            Some(match here {
                Some((_, v)) => format!(
                    "{} victory points here · {} in the state",
                    format_amount(*v),
                    format_amount(total)
                ),
                None => format!("{} victory points in the state", format_amount(total)),
            })
        }
        MapMode::Continents => {
            let p = map.province(province)?;
            let c = (p.def.continent as usize).checked_sub(1)?;
            map.continents().get(c).map(|n| capitalise(&readable(n)))
        }
    }
}

/// The colour of a marker: supply hubs are light, victory points on the
/// mode's ramp by size.
pub fn marker_color(m: &Marker) -> Color32 {
    match m.kind {
        MarkerKind::SupplyHub => Color32::from_rgb(236, 226, 200),
        MarkerKind::VictoryPoint => opaque(ramp(0.35 + 0.65 * m.size)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramp_ends() {
        assert_eq!(ramp(0.0), [68, 1, 84, 255]);
        assert_eq!(ramp(1.0), [253, 231, 37, 255]);
        assert_eq!(ramp(2.0), ramp(1.0));
    }

    #[test]
    fn hashed_is_stable_and_spread() {
        assert_eq!(hashed(5, 0.4, 0.6), hashed(5, 0.4, 0.6));
        assert_ne!(hashed(5, 0.4, 0.6), hashed(6, 0.4, 0.6));
    }
}
