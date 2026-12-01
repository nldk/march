//! Hand-made fixture maps: an ASCII grid where each letter is a province.
#![allow(dead_code)]

use march_map::*;

/// Colour of the province drawn with `c`.
pub fn color(c: char) -> [u8; 3] {
    let n = c as u8;
    [n, n.wrapping_mul(3), 255 - n]
}

/// An image from rows of letters.
pub fn image(rows: &[&str]) -> RgbImage {
    let width = rows[0].len() as u32;
    let pixels = rows.iter().flat_map(|r| r.chars().map(color)).collect();
    RgbImage {
        width,
        height: rows.len() as u32,
        pixels,
    }
}

pub fn def(c: char, id: ProvinceId, kind: ProvinceKind) -> ProvinceDef {
    ProvinceDef {
        id,
        color: color(c),
        kind,
        coastal: None,
        terrain: if kind == ProvinceKind::Land {
            "plains".into()
        } else {
            "ocean".into()
        },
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
        capital: None,
    }
}

/// ```text
/// AABBSS     A=1 B=2 C=3 D=4 land, S=5 sea, L=6 lake
/// AABBSS     state 10 = {1, 2} GER
/// CCDDSS     state 11 = {3} FRA, state 12 = {4} FRA
/// CCDDLL
/// ```
pub const ROWS: &[&str] = &["AABBSS", "AABBSS", "CCDDSS", "CCDDLL"];

pub fn input() -> MapInput {
    use ProvinceKind::*;
    MapInput {
        image: image(ROWS),
        provinces: vec![
            def('A', 1, Land),
            def('B', 2, Land),
            def('C', 3, Land),
            def('D', 4, Land),
            def('S', 5, Sea),
            def('L', 6, Lake),
        ],
        states: vec![
            state(10, &[1, 2], "GER"),
            state(11, &[3], "FRA"),
            state(12, &[4], "FRA"),
        ],
        countries: vec![country("GER", [10, 10, 10]), country("FRA", [0, 0, 200])],
        ..MapInput::default()
    }
}

pub fn map() -> Map {
    Map::build(input())
}

/// Total length of axis-aligned segments.
pub fn length(segments: &[Segment]) -> u32 {
    segments
        .iter()
        .map(|s| s.x1.abs_diff(s.x0) + s.y1.abs_diff(s.y0))
        .sum()
}
