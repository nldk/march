//! Turning the bitmap and definitions into the province raster, and
//! deriving per-province data and boundary edges from the raster.

use crate::borders::{Edge, Segment};
use crate::input::{Adjacency, AdjacencyKind, ProvinceDef, ProvinceId, ProvinceKind};
use crate::map::{Province, ProvinceRaster, Rect};
use crate::{MapWarning, RgbImage};
use std::collections::HashMap;

/// Valid definitions (first of each id and colour, id 0 skipped) and the
/// colour → id table.
pub(crate) fn definitions(
    defs: Vec<ProvinceDef>,
    warnings: &mut Vec<MapWarning>,
) -> (Vec<ProvinceDef>, HashMap<[u8; 3], ProvinceId>) {
    let mut by_color: HashMap<[u8; 3], ProvinceId> = HashMap::with_capacity(defs.len());
    let mut seen = std::collections::HashSet::with_capacity(defs.len());
    let mut out = Vec::with_capacity(defs.len());
    for def in defs {
        if def.id == 0 {
            continue;
        }
        if !seen.insert(def.id) {
            warnings.push(MapWarning::DuplicateProvince { province: def.id });
            continue;
        }
        match by_color.get(&def.color) {
            Some(&first) => warnings.push(MapWarning::DuplicateColor {
                color: def.color,
                first,
                second: def.id,
            }),
            None => {
                by_color.insert(def.color, def.id);
            }
        }
        out.push(def);
    }
    out.sort_by_key(|d| d.id);
    (out, by_color)
}

/// Colour per pixel → province id per pixel (0 for unknown colours).
pub(crate) fn rasterise(
    image: &RgbImage,
    by_color: &HashMap<[u8; 3], ProvinceId>,
    warnings: &mut Vec<MapWarning>,
) -> ProvinceRaster {
    // Unknown colour → (first pixel index, count), in order of appearance.
    let mut unknown: Vec<([u8; 3], usize, u32)> = Vec::new();
    let mut ids = Vec::with_capacity(image.pixels.len());
    let mut last: Option<([u8; 3], ProvinceId)> = None;
    for (i, &color) in image.pixels.iter().enumerate() {
        let id = match last {
            Some((c, id)) if c == color => id,
            _ => {
                let id = by_color.get(&color).copied().unwrap_or(0);
                last = Some((color, id));
                id
            }
        };
        if id == 0 {
            match unknown.iter_mut().find(|u| u.0 == color) {
                Some(u) => u.2 += 1,
                None => unknown.push((color, i, 1)),
            }
        }
        ids.push(id);
    }
    let width = image.width.max(1);
    warnings.extend(
        unknown
            .into_iter()
            .map(|(color, first, pixels)| MapWarning::UnknownColor {
                color,
                x: first as u32 % width,
                y: first as u32 / width,
                pixels,
            }),
    );
    ProvinceRaster {
        width: image.width,
        height: image.height,
        ids,
    }
}

/// Province data and boundary edges derived from the raster.
pub(crate) struct Derived {
    pub provinces: Vec<Province>,
    /// Province id → position in `provinces` (`u32::MAX`: none).
    pub index: Vec<u32>,
    pub edges: Vec<Edge>,
}

const NONE: (u32, u32) = (u32::MAX, u32::MAX);

fn pair(a: u32, b: u32) -> (u32, u32) {
    if a == b { NONE } else { (a.min(b), a.max(b)) }
}

/// Every boundary between two different ids as merged axis-aligned runs,
/// sorted by (pair, segment). With `wrap_x` the seam between the last and
/// first column is emitted at both `x = 0` and `x = width`.
pub(crate) fn edges(raster: &ProvinceRaster, wrap_x: bool) -> Vec<Edge> {
    let (w, h) = (raster.width as usize, raster.height as usize);
    let ids = &raster.ids;
    let mut out = Vec::new();
    // Open vertical run per column boundary x (between x - 1 and x; 0 = seam).
    let mut open = vec![(NONE, 0u32); w];
    for y in 0..h {
        let row = &ids[y * w..(y + 1) * w];
        for x in 0..w {
            let p = match x {
                0 if wrap_x => pair(row[w - 1], row[0]),
                0 => NONE,
                _ => pair(row[x - 1], row[x]),
            };
            let (current, start) = open[x];
            if p != current {
                if current != NONE {
                    vertical(&mut out, x, w, current, start, y as u32);
                }
                open[x] = (p, y as u32);
            }
        }
        if y > 0 {
            let prev = &ids[(y - 1) * w..y * w];
            let mut run = (NONE, 0u32);
            for x in 0..=w {
                let p = if x < w { pair(prev[x], row[x]) } else { NONE };
                if p != run.0 {
                    if run.0 != NONE {
                        out.push(Edge {
                            a: run.0.0,
                            b: run.0.1,
                            segment: Segment {
                                x0: run.1,
                                y0: y as u32,
                                x1: x as u32,
                                y1: y as u32,
                            },
                        });
                    }
                    run = (p, x as u32);
                }
            }
        }
    }
    for (x, &(p, start)) in open.iter().enumerate() {
        if p != NONE {
            vertical(&mut out, x, w, p, start, h as u32);
        }
    }
    out.sort_unstable_by_key(|e| {
        let s = e.segment;
        (e.a, e.b, s.x0, s.y0, s.x1, s.y1)
    });
    out
}

/// A vertical run at column boundary `x`; the seam (`x == 0`) is emitted
/// at both map edges.
fn vertical(out: &mut Vec<Edge>, x: usize, w: usize, p: (u32, u32), y0: u32, y1: u32) {
    let xs: &[u32] = if x == 0 { &[0, w as u32] } else { &[x as u32] };
    for &x in xs {
        out.push(Edge {
            a: p.0,
            b: p.1,
            segment: Segment {
                x0: x,
                y0,
                x1: x,
                y1,
            },
        });
    }
}

/// Per-province statistics, labels, neighbours and coastal flags.
pub(crate) fn derive(
    raster: &ProvinceRaster,
    defs: &[ProvinceDef],
    adjacencies: &[Adjacency],
    wrap_x: bool,
    warnings: &mut Vec<MapWarning>,
) -> Derived {
    let max_id = defs.iter().map(|d| d.id).max().unwrap_or(0) as usize;
    let mut index = vec![u32::MAX; max_id + 1];
    for (i, d) in defs.iter().enumerate() {
        index[d.id as usize] = i as u32;
    }
    let n = defs.len();
    let mut count = vec![0u32; n];
    let mut sum = vec![(0u64, 0u64); n];
    let mut bbox = vec![
        Rect {
            x0: u32::MAX,
            y0: u32::MAX,
            x1: 0,
            y1: 0
        };
        n
    ];
    let w = raster.width as usize;
    for (i, &id) in raster.ids.iter().enumerate() {
        let Some(&k) = index.get(id as usize) else {
            continue;
        };
        if k == u32::MAX {
            continue;
        }
        let k = k as usize;
        let (x, y) = ((i % w) as u32, (i / w) as u32);
        count[k] += 1;
        sum[k].0 += x as u64;
        sum[k].1 += y as u64;
        let b = &mut bbox[k];
        b.x0 = b.x0.min(x);
        b.y0 = b.y0.min(y);
        b.x1 = b.x1.max(x + 1);
        b.y1 = b.y1.max(y + 1);
    }

    let edges = edges(raster, wrap_x);
    let mut neighbours: Vec<Vec<ProvinceId>> = vec![Vec::new(); n];
    let mut add = |a: ProvinceId, b: ProvinceId| {
        if let (Some(&ka), Some(&kb)) = (index.get(a as usize), index.get(b as usize))
            && ka != u32::MAX
            && kb != u32::MAX
            && a != b
        {
            neighbours[ka as usize].push(b);
            neighbours[kb as usize].push(a);
        }
    };
    let mut last = NONE;
    for e in &edges {
        if (e.a, e.b) != last {
            last = (e.a, e.b);
            add(e.a, e.b);
        }
    }
    for adj in adjacencies {
        if adj.kind == AdjacencyKind::Crossing {
            add(adj.from, adj.to);
        }
    }
    for list in &mut neighbours {
        list.sort_unstable();
        list.dedup();
    }

    let mut provinces = Vec::with_capacity(n);
    for (k, def) in defs.iter().enumerate() {
        let pixels = count[k];
        if pixels == 0 {
            warnings.push(MapWarning::ProvinceWithoutPixels { province: def.id });
        }
        let (centroid, label, bbox) = if pixels == 0 {
            ([0.0, 0.0], [0, 0], Rect::default())
        } else {
            let c = [
                (sum[k].0 as f64 / pixels as f64 + 0.5) as f32,
                (sum[k].1 as f64 / pixels as f64 + 0.5) as f32,
            ];
            (c, label(raster, def.id, c, &bbox[k]), bbox[k])
        };
        let coastal = def.coastal.unwrap_or_else(|| {
            def.kind == ProvinceKind::Land
                && neighbours[k].iter().any(|&nb| {
                    let i = index[nb as usize];
                    defs[i as usize].kind == ProvinceKind::Sea
                })
        });
        provinces.push(Province {
            def: def.clone(),
            coastal,
            bbox,
            pixels,
            centroid,
            label,
            neighbours: std::mem::take(&mut neighbours[k]),
        });
    }
    Derived {
        provinces,
        index,
        edges,
    }
}

/// The province pixel nearest to the centroid (the centroid's own pixel
/// when it belongs to the province).
fn label(raster: &ProvinceRaster, id: ProvinceId, c: [f32; 2], bbox: &Rect) -> [u32; 2] {
    let w = raster.width;
    let (cx, cy) = (c[0] as u32, c[1] as u32);
    if cx < w && cy < raster.height && raster.ids[(cy * w + cx) as usize] == id {
        return [cx, cy];
    }
    let mut best = (f32::MAX, [bbox.x0, bbox.y0]);
    for y in bbox.y0..bbox.y1 {
        let row = &raster.ids[(y * w) as usize..((y + 1) * w) as usize];
        for x in bbox.x0..bbox.x1 {
            if row[x as usize] == id {
                let (dx, dy) = (x as f32 + 0.5 - c[0], y as f32 + 0.5 - c[1]);
                let d = dx * dx + dy * dy;
                if d < best.0 {
                    best = (d, [x, y]);
                }
            }
        }
    }
    best.1
}
