//! Game-agnostic map data for MARCH Studio: the province raster (one
//! province id per pixel, ready to upload as a GPU texture), provinces,
//! states, countries, lookups between them, border segments, a binary
//! cache and an edit model.
//!
//! The library knows no game file names. A game pack implements
//! [`MapSource`], which reads the game's files into a plain [`MapInput`];
//! [`Map::build`] turns that into a [`Map`], and [`load_cached`] does the
//! same through a cache keyed by game version and input file times.

mod bin;
mod bmp;
mod borders;
mod build;
mod cache;
mod edit;
mod input;
mod layered;
mod map;

pub use bmp::{IndexedImage, RgbImage, read_bmp, read_bmp8, write_bmp, write_bmp8};
pub use borders::{Border, BorderKind, Segment};
pub use cache::{CacheStatus, MapLook, MapSource, cache_path, load, load_cached};
pub use edit::{Edited, MapEdit};
pub use input::{
    Adjacency, AdjacencyKind, Country, MapInput, ProvinceDef, ProvinceId, ProvinceKind, Railway,
    Region, State, StateId,
};
pub use layered::{Layered, StateOverride};
pub use map::{
    ColorMode, Map, Province, ProvinceRaster, Rect, UNOWNED_COLOR, WATER_COLOR, state_color,
};

use std::fmt;
use std::path::PathBuf;

/// Errors of the map library. Problems inside game data that do not stop
/// loading are [`MapWarning`]s instead.
#[derive(Debug, thiserror::Error)]
pub enum MapError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("province bitmap: {0}")]
    Bitmap(String),
    #[error("map cache: {0}")]
    Cache(String),
    #[error("map edit: {0}")]
    Edit(String),
    #[error("map data: {0}")]
    Data(String),
}

/// A problem in the map data that loading worked around.
#[derive(Debug, Clone, PartialEq)]
pub enum MapWarning {
    /// Bitmap colour no province is defined with; its pixels get id 0.
    /// `x`, `y`: first pixel (top-down), `pixels`: how many.
    UnknownColor {
        color: [u8; 3],
        x: u32,
        y: u32,
        pixels: u32,
    },
    /// Two definitions with one colour; the first is used.
    DuplicateColor {
        color: [u8; 3],
        first: ProvinceId,
        second: ProvinceId,
    },
    /// A province id defined twice; the first definition is used.
    DuplicateProvince { province: ProvinceId },
    /// A defined province no pixel of the bitmap has.
    ProvinceWithoutPixels { province: ProvinceId },
    /// A province listed by two states; it stays in the first.
    ProvinceInTwoStates {
        province: ProvinceId,
        first: StateId,
        second: StateId,
    },
    /// A state lists a province that is not defined; it is dropped.
    UnknownProvince {
        state: StateId,
        province: ProvinceId,
    },
    /// A state id used twice; the first is used.
    DuplicateState { state: StateId },
    /// A state's owner is not a known country.
    UnknownCountry { state: StateId, tag: String },
    /// A problem the [`MapSource`] reported while reading a file.
    Source { file: String, message: String },
}

impl fmt::Display for MapWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use MapWarning::*;
        match self {
            UnknownColor {
                color: [r, g, b],
                x,
                y,
                pixels,
            } => write!(
                f,
                "{pixels} pixels have colour ({r}, {g}, {b}) that no province is defined with (first at {x}, {y})"
            ),
            DuplicateColor {
                color: [r, g, b],
                first,
                second,
            } => write!(
                f,
                "provinces {first} and {second} have the same colour ({r}, {g}, {b}); {second} is ignored"
            ),
            DuplicateProvince { province } => {
                write!(f, "province {province} is defined twice")
            }
            ProvinceWithoutPixels { province } => {
                write!(
                    f,
                    "province {province} has no pixels in the province bitmap"
                )
            }
            ProvinceInTwoStates {
                province,
                first,
                second,
            } => write!(
                f,
                "province {province} is in states {first} and {second}; it stays in {first}"
            ),
            UnknownProvince { state, province } => {
                write!(
                    f,
                    "state {state} lists province {province}, which is not defined"
                )
            }
            DuplicateState { state } => write!(f, "state {state} is defined twice"),
            UnknownCountry { state, tag } => {
                write!(f, "state {state} is owned by unknown country {tag}")
            }
            Source { file, message } => write!(f, "{file}: {message}"),
        }
    }
}
