//! Renders the political map of the installed game to a PNG: provinces
//! coloured by their state's owner, state borders, country borders and
//! coasts drawn from the border segments.
//!
//! ```text
//! cargo run --release -p march-map --example render [-- OUT.png]
//! ```
//!
//! The game is `$MARCH_GAME_DIR` or the detected install; the map cache is
//! the game pack's cache folder (`$MARCH_CACHE_DIR/packs/<pack>` or the
//! user cache). Default output: `target/map-political.png`.

use march_gamepack::GamePack;
use march_map::{BorderKind, ColorMode, Map, Segment};
use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let pack = march_hoi4::Hoi4Pack::bundled().expect("bundled game pack");
    let install = std::env::var_os("MARCH_GAME_DIR")
        .map(PathBuf::from)
        .or_else(|| pack.detect_install())
        .expect("no game install: set MARCH_GAME_DIR");
    let cache = std::env::var_os("MARCH_CACHE_DIR")
        .map(|d| PathBuf::from(d).join("packs").join(pack.id()))
        .or_else(march_hoi4::default_cache_dir)
        .expect("no user cache folder");
    let source = pack.map_source().expect("this game has a map");

    let start = Instant::now();
    let (map, status) = march_map::load_cached(source, &install, &cache).expect("map loads");
    println!(
        "loaded {} provinces, {} states in {:?} ({status:?}, cache {})",
        map.provinces().len(),
        map.states().count(),
        start.elapsed(),
        march_map::cache_path(source, &install, &cache).display()
    );
    for w in map.warnings() {
        println!("warning: {w}");
    }

    let out = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/map-political.png")
        });
    render(&map).save(&out).expect("PNG written");
    println!("wrote {}", out.display());
}

fn render(map: &Map) -> image::RgbaImage {
    let palette = map.palette(ColorMode::Political);
    let (w, h) = (map.width(), map.height());
    let mut img = image::RgbaImage::from_fn(w, h, |x, y| {
        let id = map.province_at(x, y).unwrap_or(0) as usize;
        image::Rgba(palette.get(id).copied().unwrap_or([0, 0, 0, 0]))
    });
    let mut borders = map.borders();
    // Weakest first, so stronger borders are drawn over them.
    borders.sort_by_key(|b| b.kind);
    for b in borders {
        let color = match b.kind {
            BorderKind::Province => continue,
            BorderKind::State => None,
            BorderKind::Country => Some([20, 20, 20, 255]),
            BorderKind::Coast => Some([30, 40, 60, 255]),
        };
        for (x, y) in pixels(b.segment, w, h) {
            let px = img.get_pixel_mut(x, y);
            px.0 = color.unwrap_or_else(|| {
                let [r, g, b, a] = px.0;
                [r / 2 + 20, g / 2 + 20, b / 2 + 20, a]
            });
        }
    }
    img
}

/// The pixels left of a vertical segment (right of it at x = 0) and above a
/// horizontal one: a one-pixel line along the boundary.
fn pixels(s: Segment, w: u32, h: u32) -> Vec<(u32, u32)> {
    if s.x0 == s.x1 {
        let x = s.x0.saturating_sub(1).min(w - 1);
        (s.y0..s.y1).map(|y| (x, y)).collect()
    } else {
        let y = s.y0.saturating_sub(1).min(h - 1);
        (s.x0..s.x1).map(|x| (x, y)).collect()
    }
}
