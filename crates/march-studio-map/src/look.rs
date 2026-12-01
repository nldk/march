//! The game's own look (stage C): terrain colour, water colour, height and
//! river images read from the install at runtime, decoded on the loading
//! thread and uploaded once.

use march_map::{MapSource, read_bmp, read_bmp8};
use std::path::Path;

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
#[derive(Debug, Clone, PartialEq)]
pub struct LookImages {
    /// Land colour (RGBA).
    pub colormap: Image8,
    /// Water colour (RGBA).
    pub water: Image8,
    /// Height (gray; sea level is about 0.37).
    pub heightmap: Image8,
    /// River mask (gray; 255 = river).
    pub rivers: Option<Image8>,
    /// Height (0–1) of the sea surface in `heightmap`.
    pub sea_level: f32,
}

/// Decodes a colour picture (DDS or 24-bit BMP) as opaque RGBA.
fn color_image(path: &Path) -> Option<Image8> {
    let bytes = std::fs::read(path).ok()?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut img = match ext.as_str() {
        "dds" => {
            let d = march_studio_ui::sprites::decode_dds(&bytes).ok()?;
            Image8::rgba(d.width, d.height, d.rgba)
        }
        _ => {
            let b = read_bmp(&bytes).ok()?;
            let data = b
                .pixels
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect();
            Image8::rgba(b.width, b.height, data)
        }
    };
    // Alpha may hold something else (a city light mask): ignore it.
    for px in img.data.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    Some(img)
}

/// Grey levels of an 8-bit indexed BMP (through its palette).
fn gray_image(path: &Path) -> Option<Image8> {
    let img = read_bmp8(&std::fs::read(path).ok()?).ok()?;
    let levels: Vec<u8> = (0..256)
        .map(|i| img.palette.get(i).map_or(i as u8, |c| c[0]))
        .collect();
    let data = img.pixels.iter().map(|&i| levels[i as usize]).collect();
    Some(Image8::gray(img.width, img.height, data))
}

/// A river mask from the river map: 255 where an index below 254 (a
/// river pixel) is, else 0. Sampled with filtering, it draws smooth lines.
fn river_mask(path: &Path) -> Option<Image8> {
    let img = read_bmp8(&std::fs::read(path).ok()?).ok()?;
    let data = img
        .pixels
        .iter()
        .map(|&i| if i < 254 { 255 } else { 0 })
        .collect();
    Some(Image8::gray(img.width, img.height, data))
}

/// Reads and decodes the game's look images (`None`: the game has no
/// colour, water and height maps, or they could not be read; the flat look
/// is used then). Rivers are optional.
pub fn load(source: &dyn MapSource, install: &Path) -> Option<LookImages> {
    let look = source.look(install);
    let (colormap, water, heightmap, rivers) = std::thread::scope(|s| {
        let c = s.spawn(|| look.colormap.as_deref().and_then(color_image));
        let w = s.spawn(|| look.water_colormap.as_deref().and_then(color_image));
        let h = s.spawn(|| look.heightmap.as_deref().and_then(gray_image));
        let r = look.rivers.as_deref().and_then(river_mask);
        (
            c.join().ok().flatten(),
            w.join().ok().flatten(),
            h.join().ok().flatten(),
            r,
        )
    });
    Some(LookImages {
        colormap: colormap?,
        water: water?,
        heightmap: heightmap?,
        rivers,
        sea_level: look.sea_level.unwrap_or(0.37),
    })
}
