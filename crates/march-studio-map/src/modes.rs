//! Map modes: how provinces are coloured, which borders a mode adds, its
//! legend and the line it adds to the hover card.

use crate::scene::Scene;
use egui::Color32;
use march_map::{ColorMode, ProvinceId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MapMode {
    /// States coloured by their owner's map colour.
    #[default]
    Political,
    /// Each state its own colour.
    States,
}

impl MapMode {
    pub const ALL: [MapMode; 2] = [MapMode::Political, MapMode::States];

    pub fn name(self) -> &'static str {
        match self {
            MapMode::Political => "Political",
            MapMode::States => "States",
        }
    }

    pub fn icon(self) -> &'static str {
        use march_studio_ui::icons;
        match self {
            MapMode::Political => icons::FLAG,
            MapMode::States => icons::SQUARES_FOUR,
        }
    }

    /// How much the mode colour tints the sea (modes about water).
    pub fn sea_tint(self) -> f32 {
        match self {
            MapMode::Political | MapMode::States => 0.0,
        }
    }

    /// How strongly the mode colour covers the game's terrain in the game
    /// look (the flat look always shows it fully).
    pub fn look_blend(self) -> f32 {
        match self {
            MapMode::Political => 0.5,
            MapMode::States => 0.6,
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

fn rgba(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

/// Fill colour per province id (length `id_bound`).
pub fn colors(scene: &Scene, mode: MapMode) -> Vec<[u8; 4]> {
    let map = &*scene.map;
    match mode {
        MapMode::Political => {
            let mut out = map.palette(ColorMode::Political);
            for p in map.provinces() {
                if !p.kind().is_water() && map.owner_of(p.id()).is_none() {
                    // Unowned land: mostly the base shows through.
                    out[p.id() as usize] = [150, 146, 136, 70];
                }
            }
            out
        }
        MapMode::States => map.palette(ColorMode::States),
    }
}

/// The mode's group per province id: a border is drawn where it changes
/// (empty: no extra borders).
pub fn groups(_scene: &Scene, mode: MapMode) -> Vec<u32> {
    match mode {
        MapMode::Political | MapMode::States => Vec::new(),
    }
}

/// The legend card of a mode.
pub fn legend(scene: &Scene, mode: MapMode) -> Legend {
    let map = &*scene.map;
    match mode {
        MapMode::Political => {
            let mut biggest: Vec<(&str, [u8; 3], usize)> = map
                .countries()
                .map(|c| (c.tag.as_str(), c.color, map.country_states(&c.tag).len()))
                .filter(|(_, _, n)| *n > 0)
                .collect();
            biggest.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(b.0)));
            let owners = biggest.len();
            let entries = biggest
                .iter()
                .take(6)
                .map(|(tag, c, n)| LegendEntry {
                    color: rgba([c[0], c[1], c[2], 255]),
                    label: map.country(tag).map_or(tag.to_string(), |c| c.name.clone()),
                    value: Some(format!("{n} states")),
                })
                .collect();
            Legend {
                title: "Political".into(),
                entries,
                gradient: None,
                note: Some(format!(
                    "{owners} countries own land; thick lines are country borders, thin lines state borders."
                )),
            }
        }
        MapMode::States => Legend {
            title: "States".into(),
            entries: Vec::new(),
            gradient: None,
            note: Some(format!(
                "{} states, each its own colour.",
                map.states().count()
            )),
        },
    }
}

/// What the mode adds to the hover card for a province.
pub fn detail(_scene: &Scene, mode: MapMode, _province: ProvinceId) -> Option<String> {
    match mode {
        MapMode::Political | MapMode::States => None,
    }
}
