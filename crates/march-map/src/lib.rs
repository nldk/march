//! Game-agnostic map data for MARCH Studio: the province raster (one
//! province id per pixel, ready to upload as a GPU texture), provinces,
//! states, countries, lookups between them, border segments, a binary
//! cache and an edit model.
//!
//! The library knows no game file names. A game pack implements
//! [`MapSource`], which reads the game's files into a plain [`MapInput`];
//! [`Map::build`] turns that into a [`Map`], and [`load_cached`] does the
//! same through a cache keyed by game version and input file times.

mod bmp;

pub use bmp::{RgbImage, read_bmp, write_bmp};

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
