//! A hand-made map: each letter of the grid is a province.
#![allow(dead_code)]

use march_map::*;
use std::sync::Arc;

pub fn color(c: char) -> [u8; 3] {
    let n = c as u8;
    [n, n.wrapping_mul(3), 255 - n]
}

pub fn image(rows: &[&str]) -> RgbImage {
    RgbImage {
        width: rows[0].len() as u32,
        height: rows.len() as u32,
        pixels: rows.iter().flat_map(|r| r.chars().map(color)).collect(),
    }
}

pub fn def(c: char, id: ProvinceId, kind: ProvinceKind) -> ProvinceDef {
    ProvinceDef {
        id,
        color: color(c),
        kind,
        coastal: None,
        terrain: if kind == ProvinceKind::Land {
            "plains"
        } else {
            "ocean"
        }
        .into(),
        continent: 1,
    }
}

pub fn state(id: StateId, provinces: &[ProvinceId], owner: &str) -> State {
    State {
        id,
        key: format!("STATE_{id}"),
        name: format!("State {id}"),
        provinces: provinces.to_vec(),
        owner: Some(owner.into()),
        cores: vec![owner.into()],
        manpower: 1000,
        ..State::default()
    }
}

pub fn country(tag: &str, color: [u8; 3]) -> Country {
    Country {
        tag: tag.into(),
        name: format!("Country {tag}"),
        color,
    }
}

/// ```text
/// A=1 B=2 (state 10, GER)  D=3 (state 11, GER)  C=4 (state 12, FRA)
/// I=5 one-pixel island (state 13, FRA)  S=6 sea
/// E=7 west edge (state 14, POL)  W=8 east edge (state 15, RUS)
/// ```
/// The map wraps east–west.
pub const ROWS: &[&str] = &[
    "SSSSSSSSSSSS",
    "SAABBSSCCSSS",
    "SAABBSSCCSIS",
    "SDDBBSSCCSSS",
    "SSSSSSSSSSSS",
    "ESSSSSSSSSSW",
];

pub fn input() -> MapInput {
    use ProvinceKind::*;
    MapInput {
        image: image(ROWS),
        provinces: vec![
            def('A', 1, Land),
            def('B', 2, Land),
            def('D', 3, Land),
            def('C', 4, Land),
            def('I', 5, Land),
            def('S', 6, Sea),
            def('E', 7, Land),
            def('W', 8, Land),
        ],
        states: vec![
            state(10, &[1, 2], "GER"),
            state(11, &[3], "GER"),
            state(12, &[4], "FRA"),
            state(13, &[5], "FRA"),
            state(14, &[7], "POL"),
            state(15, &[8], "RUS"),
        ],
        countries: vec![
            country("GER", [90, 90, 90]),
            country("FRA", [40, 60, 200]),
            country("POL", [200, 60, 80]),
            country("RUS", [120, 30, 30]),
        ],
        wrap_x: true,
        ..MapInput::default()
    }
}

pub fn map() -> Arc<Map> {
    Arc::new(Map::build(input()))
}
