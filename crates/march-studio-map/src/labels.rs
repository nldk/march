//! Map labels: country names when zoomed out (on each country's largest
//! connected piece of land), state names when zoomed in. Spots are found
//! once per map; [`place`] picks what fits on screen each frame.

use crate::camera::MapCamera;
use egui::{Pos2, Rect, Vec2, pos2, vec2};
use march_map::{Map, ProvinceId, StateId};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LabelKind {
    Country,
    State,
}

/// Where a label can go, in map pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct LabelSpot {
    pub kind: LabelKind,
    pub text: String,
    /// Centre of the label.
    pub anchor: Pos2,
    /// Size of the area the label names.
    pub extent: Vec2,
    /// Pixels of the area (bigger labels are placed first).
    pub weight: u32,
    /// Country tag or state id.
    pub key: String,
}

#[derive(Debug, Clone, Default)]
pub struct Labels {
    pub countries: Vec<LabelSpot>,
    pub states: Vec<LabelSpot>,
}

/// Smallest country label, points.
pub const MIN_COUNTRY_SIZE: f32 = 9.5;
pub const MAX_COUNTRY_SIZE: f32 = 40.0;
pub const MIN_STATE_SIZE: f32 = 9.0;
pub const MAX_STATE_SIZE: f32 = 15.0;

/// Opacity of country names at a zoom (they give way to state names).
pub fn country_alpha(zoom: f32) -> f32 {
    1.0 - smoothstep(2.2, 3.4, zoom)
}

/// Opacity of state names at a zoom.
pub fn state_alpha(zoom: f32) -> f32 {
    smoothstep(1.6, 2.6, zoom)
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn union_box(a: Option<[u32; 4]>, b: march_map::Rect) -> [u32; 4] {
    match a {
        None => [b.x0, b.y0, b.x1, b.y1],
        Some(r) => [
            r[0].min(b.x0),
            r[1].min(b.y0),
            r[2].max(b.x1),
            r[3].max(b.y1),
        ],
    }
}

/// Size of a box, or (for an area spread across the seam of a wrapping
/// map, wider than half the map) a square of the same pixel count.
fn extent(map: &Map, bbox: [u32; 4], pixels: u32) -> Vec2 {
    let w = (bbox[2] - bbox[0]) as f32;
    let h = (bbox[3] - bbox[1]) as f32;
    if w > map.width() as f32 / 2.0 {
        let s = (pixels as f32).sqrt();
        vec2(s, s)
    } else {
        vec2(w, h)
    }
}

impl Labels {
    pub fn build(map: &Map) -> Labels {
        let mut states = Vec::new();
        for s in map.states() {
            let Some([x, y]) = map.state_label(s.id) else {
                continue;
            };
            let mut bbox = None;
            let mut pixels = 0;
            for p in s.provinces.iter().filter_map(|&p| map.province(p)) {
                if p.pixels > 0 {
                    bbox = Some(union_box(bbox, p.bbox));
                    pixels += p.pixels;
                }
            }
            let Some(bbox) = bbox else { continue };
            states.push(LabelSpot {
                kind: LabelKind::State,
                text: s.name.clone(),
                anchor: pos2(x as f32 + 0.5, y as f32 + 0.5),
                extent: extent(map, bbox, pixels),
                weight: pixels,
                key: s.id.to_string(),
            });
        }
        states.sort_by_key(|s| std::cmp::Reverse(s.weight));

        let mut countries = Vec::new();
        for c in map.countries() {
            let Some(blobs) = country_blobs(map, &c.tag) else {
                continue;
            };
            for blob in blobs {
                countries.push(LabelSpot {
                    kind: LabelKind::Country,
                    text: c.name.to_uppercase(),
                    anchor: blob.anchor,
                    extent: blob.extent,
                    weight: blob.pixels,
                    key: c.tag.clone(),
                });
            }
        }
        countries.sort_by_key(|c| std::cmp::Reverse(c.weight));
        Labels { countries, states }
    }

    pub fn state(&self, id: StateId) -> Option<&LabelSpot> {
        let key = id.to_string();
        self.states.iter().find(|s| s.key == key)
    }

    pub fn country(&self, tag: &str) -> Option<&LabelSpot> {
        self.countries.iter().find(|s| s.key == tag)
    }
}

struct Blob {
    anchor: Pos2,
    extent: Vec2,
    pixels: u32,
}

/// The connected pieces of `tag`'s land (provinces touching in the raster
/// or by a crossing) that get a label, home piece first, each with a label
/// point inside it.
fn country_blobs(map: &Map, tag: &str) -> Option<Vec<Blob>> {
    let provinces: Vec<ProvinceId> = map
        .country_states(tag)
        .into_iter()
        .filter_map(|s| map.state(s))
        .flat_map(|s| s.provinces.iter().copied())
        .filter(|&p| map.province(p).is_some_and(|p| p.pixels > 0))
        .collect();
    if provinces.is_empty() {
        return None;
    }
    let mut component: HashMap<ProvinceId, usize> = HashMap::new();
    let mut groups: Vec<Vec<ProvinceId>> = Vec::new();
    for &start in &provinces {
        if component.contains_key(&start) {
            continue;
        }
        let g = groups.len();
        let mut members = vec![start];
        component.insert(start, g);
        let mut i = 0;
        while i < members.len() {
            let p = members[i];
            i += 1;
            for &n in &map.province(p).expect("known").neighbours {
                if !component.contains_key(&n)
                    && map.owner_of(n) == Some(tag)
                    && map.province(n).is_some_and(|q| q.pixels > 0)
                {
                    component.insert(n, g);
                    members.push(n);
                }
            }
        }
        groups.push(members);
    }
    let size = |g: &Vec<ProvinceId>| -> u32 {
        g.iter()
            .filter_map(|&p| map.province(p))
            .map(|p| p.pixels)
            .sum()
    };
    // The home blob is the most populous one (mainland France, not
    // Algeria); other pieces at least 60 % of its size get a label too.
    let manpower = |g: &Vec<ProvinceId>| -> i64 {
        let mut states: Vec<StateId> = g.iter().filter_map(|&p| map.state_of(p)).collect();
        states.sort_unstable();
        states.dedup();
        states
            .iter()
            .filter_map(|&s| map.state(s))
            .map(|s| s.manpower)
            .sum()
    };
    let home = groups.iter().max_by_key(|g| (manpower(g), size(g)))?;
    let home_size = size(home);
    let mut out = vec![blob(map, home)?];
    for g in &groups {
        if !std::ptr::eq(g, home) && size(g) as f32 >= home_size as f32 * 0.6 {
            out.extend(blob(map, g));
        }
    }
    Some(out)
}

fn blob(map: &Map, best: &[ProvinceId]) -> Option<Blob> {
    let mut bbox = None;
    let (mut n, mut sx, mut sy) = (0f64, 0f64, 0f64);
    for p in best.iter().filter_map(|&p| map.province(p)) {
        bbox = Some(union_box(bbox, p.bbox));
        let w = p.pixels as f64;
        n += w;
        sx += p.centroid[0] as f64 * w;
        sy += p.centroid[1] as f64 * w;
    }
    let pixels = n as u32;
    let bbox = bbox?;
    let ext = extent(map, bbox, pixels);
    let centroid = pos2((sx / n) as f32, (sy / n) as f32);
    let inside = ext.x < map.width() as f32 / 2.0
        && map
            .province_at(centroid.x as u32, centroid.y as u32)
            .is_some_and(|p| best.contains(&p));
    let anchor = if inside {
        centroid
    } else {
        // The centroid of a crescent lies outside: use the province whose
        // centre is closest to it.
        let p = best
            .iter()
            .filter_map(|&p| map.province(p))
            .min_by(|a, b| {
                let da = (pos2(a.centroid[0], a.centroid[1]) - centroid).length_sq();
                let db = (pos2(b.centroid[0], b.centroid[1]) - centroid).length_sq();
                da.total_cmp(&db)
            })?;
        pos2(p.label[0] as f32 + 0.5, p.label[1] as f32 + 0.5)
    };
    Some(Blob {
        anchor,
        extent: ext,
        pixels,
    })
}

/// A label placed on screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub kind: LabelKind,
    pub text: String,
    /// Font size, points.
    pub size: f32,
    /// Screen rectangle of the text.
    pub rect: Rect,
    pub alpha: f32,
}

/// The labels that fit in `view`: sized to their area, faded by zoom,
/// biggest first, none overlapping. `measure(text, kind)` is the text's
/// size at font size 1.
pub fn place(
    labels: &Labels,
    cam: &MapCamera,
    view: Rect,
    measure: &mut dyn FnMut(&str, LabelKind) -> Vec2,
) -> Vec<Placed> {
    let mut out: Vec<Placed> = Vec::new();
    let zoom = cam.zoom;
    let copies = cam.copies(view);
    let passes = [
        (
            &labels.countries,
            country_alpha(zoom),
            MIN_COUNTRY_SIZE,
            MAX_COUNTRY_SIZE,
            0.62,
        ),
        (
            &labels.states,
            state_alpha(zoom),
            MIN_STATE_SIZE,
            MAX_STATE_SIZE,
            0.8,
        ),
    ];
    for (spots, alpha, min, max, fill) in passes {
        if alpha <= 0.02 {
            continue;
        }
        for spot in spots.iter() {
            let on_screen = spot.extent * zoom;
            if on_screen.x < 12.0 || on_screen.y < min * 0.9 {
                continue;
            }
            let unit = measure(&spot.text, spot.kind);
            if unit.x <= 0.0 {
                continue;
            }
            let size = (on_screen.x * fill / unit.x).clamp(min, max);
            let text_size = unit * size;
            if text_size.x > on_screen.x * 1.15 || text_size.y > on_screen.y * 1.2 {
                continue;
            }
            for &dx in &copies {
                let centre = cam.to_screen(view, spot.anchor + vec2(dx, 0.0));
                let rect = Rect::from_center_size(centre, text_size);
                if !view.intersects(rect) {
                    continue;
                }
                let padded = rect.expand2(vec2(4.0, 1.0));
                if out.iter().any(|p| p.rect.intersects(padded)) {
                    continue;
                }
                out.push(Placed {
                    kind: spot.kind,
                    text: spot.text.clone(),
                    size,
                    rect,
                    alpha,
                });
            }
        }
    }
    out
}
