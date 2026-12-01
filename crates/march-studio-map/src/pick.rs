//! Which province is under the cursor: an exact CPU lookup in the id
//! raster, with a fallback for land too small to hit at the current zoom.

use crate::camera::wrap_x;
use march_map::{Map, ProvinceId};

/// How far (screen points) the cursor may be from a tiny piece of land and
/// still pick it.
pub const PICK_RADIUS: f32 = 6.0;
/// Land whose larger side is shorter than this on screen counts as tiny.
const TINY_ON_SCREEN: f32 = 10.0;

/// The province at map point `at` (x may be outside the map on a wrapping
/// map). If the cursor is on water or between provinces, the nearest tiny
/// land province (smaller than [`TINY_ON_SCREEN`] points at `zoom`) within
/// [`PICK_RADIUS`] points wins: islands stay pickable when zoomed out.
pub fn pick(map: &Map, at: [f32; 2], zoom: f32) -> Option<ProvinceId> {
    let (w, h) = (map.width() as f32, map.height() as f32);
    let x = if map.wraps_x() {
        wrap_x(at[0], w)
    } else {
        at[0]
    };
    let y = at[1];
    if !(0.0..h).contains(&y) || !(0.0..w).contains(&x) {
        return None;
    }
    let exact = map
        .province_at(x as u32, y as u32)
        .filter(|&id| id != 0 && map.province(id).is_some());
    let is_land = |id: ProvinceId| map.province(id).is_some_and(|p| !p.kind().is_water());
    if exact.is_some_and(is_land) {
        return exact;
    }
    let zoom = zoom.max(1e-3);
    let radius = (PICK_RADIUS / zoom).clamp(1.0, 48.0);
    let r = radius.ceil() as i64;
    let tiny = |id: ProvinceId| {
        map.province(id).is_some_and(|p| {
            let side = (p.bbox.x1 - p.bbox.x0).max(p.bbox.y1 - p.bbox.y0) as f32;
            !p.kind().is_water() && side * zoom < TINY_ON_SCREEN
        })
    };
    let mut best: Option<(f32, ProvinceId)> = None;
    let (cx, cy) = (x.floor() as i64, y.floor() as i64);
    for dy in -r..=r {
        let py = cy + dy;
        if py < 0 || py >= map.height() as i64 {
            continue;
        }
        for dx in -r..=r {
            let ux = cx + dx;
            // Distance from the cursor to the pixel's nearest point.
            let ddx = ((ux as f32 + 0.5 - x).abs() - 0.5).max(0.0);
            let px = if map.wraps_x() {
                ux.rem_euclid(map.width() as i64)
            } else if ux < 0 || ux >= map.width() as i64 {
                continue;
            } else {
                ux
            };
            let ddy = ((py as f32 + 0.5 - y).abs() - 0.5).max(0.0);
            let d = (ddx * ddx + ddy * ddy).sqrt();
            if d > radius || best.is_some_and(|(b, _)| b <= d) {
                continue;
            }
            let Some(id) = map.province_at(px as u32, py as u32) else {
                continue;
            };
            if id != 0 && tiny(id) {
                best = Some((d, id));
            }
        }
    }
    best.map(|(_, id)| id).or(exact)
}
