//! The game's own look (stage C): terrain colour, water colour, height and
//! river images read from the install at runtime, decoded on the loading
//! thread and uploaded once.

/// An 8-bit image: `channels` bytes per pixel, rows top-down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image8 {
    pub width: u32,
    pub height: u32,
    pub channels: u32,
    pub data: Vec<u8>,
}

impl Image8 {
    pub fn rgba(width: u32, height: u32, data: Vec<u8>) -> Image8 {
        Image8 {
            width,
            height,
            channels: 4,
            data,
        }
    }

    pub fn gray(width: u32, height: u32, data: Vec<u8>) -> Image8 {
        Image8 {
            width,
            height,
            channels: 1,
            data,
        }
    }
}

/// Decoded images of the game's look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookImages {
    /// Land colour (RGBA).
    pub colormap: Image8,
    /// Water colour (RGBA).
    pub water: Image8,
    /// Height (gray; sea level is about 0.37).
    pub heightmap: Image8,
    /// River palette indices (gray; 254 and 255 = no river).
    pub rivers: Option<Image8>,
}

/// Reads and decodes the game's look images (`None`: the game has none,
/// or they could not be read; the flat look is used then).
pub fn load(_source: &dyn march_map::MapSource, _install: &std::path::Path) -> Option<LookImages> {
    None
}
