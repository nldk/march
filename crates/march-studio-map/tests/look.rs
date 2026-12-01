//! The game's look (stage C): pictures named by the map source are decoded
//! at runtime; without them the view stays flat.

mod common;

use march_map::{
    IndexedImage, MapError, MapInput, MapLook, MapSource, RgbImage, write_bmp, write_bmp8,
};
use march_studio_map::MapView;
use march_studio_map::look;
use std::path::{Path, PathBuf};

/// A source whose look pictures are whatever files exist in the folder.
struct Pictures;

impl MapSource for Pictures {
    fn version(&self, _install: &Path) -> Option<String> {
        None
    }
    fn inputs(&self, _install: &Path) -> Vec<PathBuf> {
        Vec::new()
    }
    fn read(&self, _install: &Path) -> Result<MapInput, MapError> {
        Ok(common::input())
    }
    fn look(&self, install: &Path) -> MapLook {
        let found = |n: &str| Some(install.join(n)).filter(|p| p.is_file());
        MapLook {
            colormap: found("color.bmp"),
            water_colormap: found("water.bmp"),
            heightmap: found("height.bmp"),
            rivers: found("rivers.bmp"),
            sea_level: Some(0.4),
        }
    }
}

fn rgb(w: u32, h: u32, c: [u8; 3]) -> Vec<u8> {
    write_bmp(&RgbImage {
        width: w,
        height: h,
        pixels: vec![c; (w * h) as usize],
    })
}

fn indexed(w: u32, h: u32, f: impl Fn(u32) -> u8, gray_palette: bool) -> Vec<u8> {
    write_bmp8(&IndexedImage {
        width: w,
        height: h,
        // A reversed grey palette: levels come through the palette.
        palette: (0..=255u8)
            .map(|i| {
                let v = if gray_palette { 255 - i } else { i };
                [v, v, v]
            })
            .collect(),
        pixels: (0..w * h).map(f).collect(),
    })
}

#[test]
fn look_images_from_bitmaps() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    // No pictures: no look.
    assert!(look::load(&Pictures, d).is_none());
    std::fs::write(d.join("color.bmp"), rgb(6, 3, [10, 200, 30])).unwrap();
    std::fs::write(d.join("water.bmp"), rgb(6, 3, [0, 0, 90])).unwrap();
    // Colour maps alone are not enough: the height map is needed too.
    assert!(look::load(&Pictures, d).is_none());
    std::fs::write(d.join("height.bmp"), indexed(12, 6, |i| i as u8, true)).unwrap();
    let l = look::load(&Pictures, d).expect("look");
    assert_eq!((l.colormap.width, l.colormap.height), (6, 3));
    assert_eq!(&l.colormap.data[..4], &[10, 200, 30, 255]);
    assert_eq!(l.heightmap.channels, 1);
    assert_eq!(l.heightmap.data[0], 255, "grey level through the palette");
    assert_eq!(l.heightmap.data[3], 252);
    assert!(l.rivers.is_none(), "rivers are optional");
    assert_eq!(l.sea_level, 0.4);
    std::fs::write(
        d.join("rivers.bmp"),
        indexed(12, 6, |i| if i == 7 { 3 } else { 255 }, false),
    )
    .unwrap();
    let l = look::load(&Pictures, d).expect("look");
    let r = l.rivers.unwrap();
    assert_eq!(r.data[7], 255, "a river pixel");
    assert_eq!(r.data[8], 0, "index 255: no river");
}

#[test]
fn look_off_without_images() {
    let view = MapView::with_map(common::map());
    assert!(!view.has_game_look());
}
