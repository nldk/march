//! Map labels: country names when zoomed out (once per country, on its
//! largest connected piece of land, along that piece's main axis and gently
//! curved with it, like the game), state names when zoomed in. Spots are
//! found once per map; [`place`] picks what fits on screen each frame.

use crate::camera::MapCamera;
use egui::{Pos2, Rect, Vec2, pos2, vec2};
use march_map::{Layered, Map, ProvinceId, StateId};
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
    /// Direction of the text (radians, clockwise on screen; 0 = level).
    pub angle: f32,
    /// Length and thickness of the area along `angle`, map pixels.
    pub length: f32,
    pub thickness: f32,
    /// Curvature of the text's midline: offset `bend × t²` (map pixels)
    /// across the text at `t` map pixels along it (positive bends down
    /// on screen when level).
    pub bend: f32,
    /// A country's other land that is not its homeland (a colony): drawn
    /// smaller and lighter, after every full label, where there is room.
    pub secondary: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Labels {
    pub countries: Vec<LabelSpot>,
    pub states: Vec<LabelSpot>,
}

/// Smallest country label, points (thin countries such as Norway get
/// down to this before their name is left out).
pub const MIN_COUNTRY_SIZE: f32 = 8.0;
pub const MAX_COUNTRY_SIZE: f32 = 40.0;
pub const MIN_STATE_SIZE: f32 = 9.0;
pub const MAX_STATE_SIZE: f32 = 15.0;

/// A label that does not fit among its neighbours is tried again this
/// much smaller, down to the kind's smallest size.
pub const SHRINK_STEP: f32 = 0.8;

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
        let moments = Moments::of(map);
        Labels {
            countries: country_spots(Layered::new(map, None), &moments),
            states: state_spots(Layered::new(map, None)),
        }
    }

    pub fn state(&self, id: StateId) -> Option<&LabelSpot> {
        let key = id.to_string();
        self.states.iter().find(|s| s.key == key)
    }

    pub fn country(&self, tag: &str) -> Option<&LabelSpot> {
        self.countries.iter().find(|s| s.key == tag)
    }
}

/// Where state names go (they do not depend on who owns what).
pub fn state_spots(layered: Layered<'_>) -> Vec<LabelSpot> {
    let map = layered.map;
    let mut states = Vec::new();
    for s in layered.states() {
        let Some([x, y]) = layered.state_label(s.id) else {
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
            angle: 0.0,
            length: extent(map, bbox, pixels).x,
            thickness: extent(map, bbox, pixels).y,
            bend: 0.0,
            secondary: false,
        });
    }
    states.sort_by_key(|s| std::cmp::Reverse(s.weight));
    states
}

/// Where country names go, from who owns what in `map` (the game's
/// owners, or a mod's setup over them).
pub fn country_spots(map: Layered<'_>, moments: &Moments) -> Vec<LabelSpot> {
    let mut countries = Vec::new();
    for c in map.map.countries() {
        let Some(blobs) = country_blobs(map, &moments.0, &c.tag) else {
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
                angle: blob.angle,
                length: blob.length,
                thickness: blob.thickness,
                bend: blob.bend,
                secondary: blob.secondary,
            });
        }
    }
    // Full labels first (biggest first), then the lighter ones.
    countries.sort_by_key(|c| (c.secondary, std::cmp::Reverse(c.weight)));
    countries
}

/// Each province's pixel scatter (see `moments`), computed once per map so
/// country labels can be placed again when owners change.
#[derive(Debug, Clone, Default)]
pub struct Moments(Vec<[f64; 3]>);

impl Moments {
    pub fn of(map: &Map) -> Moments {
        Moments(moments(map))
    }
}

struct Blob {
    anchor: Pos2,
    extent: Vec2,
    pixels: u32,
    angle: f32,
    length: f32,
    thickness: f32,
    bend: f32,
    secondary: bool,
}

/// Another piece of a country's land gets a full label only when it holds
/// core states and is at least this share of the homeland (two halves of a
/// split country do; French Africa does not).
pub const SECOND_LABEL_SHARE: f32 = 0.5;
/// Other land at least this share of the homeland (a big colony) gets a
/// smaller, lighter label where there is room.
pub const COLONY_LABEL_SHARE: f32 = 1.0;
/// Lighter labels are at most this share of a full label's size limits
/// and drawn this much fainter.
pub const SECONDARY_SCALE: f32 = 0.5;
pub const SECONDARY_ALPHA: f32 = 0.55;
/// Country labels tilt at most this much (radians) from level.
pub const MAX_ANGLE: f32 = 0.6;

/// The connected pieces of `tag`'s land (provinces touching in the raster
/// or by a crossing) that get a label, the homeland first, each with a
/// label point inside it.
fn country_blobs(layered: Layered<'_>, moments: &[[f64; 3]], tag: &str) -> Option<Vec<Blob>> {
    let map = layered.map;
    let provinces: Vec<ProvinceId> = layered
        .country_states(tag)
        .into_iter()
        .filter_map(|s| layered.state(s))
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
                    && layered.owner_of(n) == Some(tag)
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
    // Core states of `tag` in a piece.
    let cores = |g: &Vec<ProvinceId>| -> usize {
        let mut states: Vec<StateId> = g.iter().filter_map(|&p| layered.state_of(p)).collect();
        states.sort_unstable();
        states.dedup();
        states
            .iter()
            .filter_map(|&s| layered.state(s))
            .filter(|s| s.cores.iter().any(|c| c == tag))
            .count()
    };
    // The homeland: the piece with the capital, else the one with the most
    // core states, else the largest.
    let capital = map
        .country(tag)
        .and_then(|c| c.capital)
        .and_then(|s| layered.state(s))
        .and_then(|s| s.provinces.iter().find(|p| component.contains_key(p)))
        .map(|p| component[p]);
    let home = capital.unwrap_or_else(|| {
        (0..groups.len())
            .max_by_key(|&i| (cores(&groups[i]), size(&groups[i])))
            .expect("a piece")
    });
    let home_size = size(&groups[home]) as f32;
    let mut out = Vec::new();
    out.extend(blob(map, moments, &groups[home], false));
    for (i, g) in groups.iter().enumerate() {
        if i == home {
            continue;
        }
        let share = size(g) as f32 / home_size.max(1.0);
        if cores(g) > 0 && share >= SECOND_LABEL_SHARE {
            // Another part of the homeland (a split country).
            out.extend(blob(map, moments, g, false));
        } else if share >= COLONY_LABEL_SHARE {
            out.extend(blob(map, moments, g, true));
        }
    }
    Some(out)
}

/// `x - reference` on a map that may wrap, in `[-width/2, width/2)`.
fn unwrap_dx(map: &Map, x: f32, reference: f32) -> f32 {
    let w = map.width() as f32;
    let d = x - reference;
    if map.wraps_x() {
        d - (d / w + 0.5).floor() * w
    } else {
        d
    }
}

/// Each province's pixel scatter about its centre: Σdx², Σdy², Σdx·dy
/// (indexed by id), so a piece's main axis comes from its actual shape.
fn moments(map: &Map) -> Vec<[f64; 3]> {
    let r = map.raster();
    let max = r.ids.iter().copied().max().unwrap_or(0) as usize;
    let mut m = vec![[0f64; 3]; max + 1];
    let centres: Vec<[f32; 2]> = (0..=max as u32)
        .map(|id| map.province(id).map_or([0.0; 2], |p| p.centroid))
        .collect();
    for (y, row) in r.ids.chunks(r.width as usize).enumerate() {
        let fy = y as f32 + 0.5;
        for (x, &id) in row.iter().enumerate() {
            let c = centres[id as usize];
            let dx = (x as f32 + 0.5 - c[0]) as f64;
            let dy = (fy - c[1]) as f64;
            let e = &mut m[id as usize];
            e[0] += dx * dx;
            e[1] += dy * dy;
            e[2] += dx * dy;
        }
    }
    m
}

fn blob(map: &Map, moments: &[[f64; 3]], best: &[ProvinceId], secondary: bool) -> Option<Blob> {
    let provs: Vec<&march_map::Province> = best.iter().filter_map(|&p| map.province(p)).collect();
    let mut bbox = None;
    for p in &provs {
        bbox = Some(union_box(bbox, p.bbox));
    }
    let bbox = bbox?;
    // Centre: on a wrapping map the circular mean of x, so a piece across
    // the seam has its centre in it.
    let w = map.width() as f64;
    let (mut n, mut sx, mut sin, mut cos, mut sy) = (0f64, 0f64, 0f64, 0f64, 0f64);
    for p in &provs {
        let k = p.pixels as f64;
        let a = p.centroid[0] as f64 / w * std::f64::consts::TAU;
        n += k;
        sx += p.centroid[0] as f64 * k;
        sin += a.sin() * k;
        cos += a.cos() * k;
        sy += p.centroid[1] as f64 * k;
    }
    let pixels = n as u32;
    let cx = if map.wraps_x() {
        (sin.atan2(cos) / std::f64::consts::TAU * w).rem_euclid(w) as f32
    } else {
        (sx / n) as f32
    };
    let cy = (sy / n) as f32;
    // Covariance of the land's pixels, for the main axis.
    let (mut cxx, mut cyy, mut cxy) = (0f64, 0f64, 0f64);
    for (&id, p) in best.iter().zip(&provs) {
        let k = p.pixels as f64;
        let dx = unwrap_dx(map, p.centroid[0], cx) as f64;
        let dy = (p.centroid[1] - cy) as f64;
        let own = moments.get(id as usize).copied().unwrap_or_default();
        cxx += k * dx * dx + own[0];
        cyy += k * dy * dy + own[1];
        cxy += k * dx * dy + own[2];
    }
    cxx /= n;
    cyy /= n;
    cxy /= n;
    let tr = cxx + cyy;
    let det = cxx * cyy - cxy * cxy;
    let disc = (tr * tr / 4.0 - det).max(0.0).sqrt();
    let (l1, l2) = (tr / 2.0 + disc, (tr / 2.0 - disc).max(0.0));
    let mut angle = (0.5 * (2.0 * cxy).atan2(cxx - cyy)) as f32;
    // Text never runs upside down or steeper than MAX_ANGLE; nearly round
    // pieces stay level.
    if angle > std::f32::consts::FRAC_PI_2 {
        angle -= std::f32::consts::PI;
    } else if angle < -std::f32::consts::FRAC_PI_2 {
        angle += std::f32::consts::PI;
    }
    let elongation = if l1 > 0.0 { 1.0 - l2 / l1 } else { 0.0 } as f32;
    angle *= ((elongation - 0.2) / 0.3).clamp(0.0, 1.0);
    angle = angle.clamp(-MAX_ANGLE, MAX_ANGLE);
    let (c, s) = (angle.cos(), angle.sin());
    let (cd, sd) = (c as f64, s as f64);
    let along = cd * cd * cxx + 2.0 * cd * sd * cxy + sd * sd * cyy;
    let across = sd * sd * cxx - 2.0 * cd * sd * cxy + cd * cd * cyy;
    let length = (12.0 * along).sqrt() as f32;
    let thickness = (12.0 * across).sqrt() as f32;
    // Bend: least squares of `across = bend × along² + d` over the land.
    let (mut s4, mut s2, mut s0, mut sv2, mut sv0) = (0f64, 0f64, 0f64, 0f64, 0f64);
    for p in &provs {
        let k = p.pixels as f64;
        let dx = unwrap_dx(map, p.centroid[0], cx);
        let dy = p.centroid[1] - cy;
        let t = (dx * c + dy * s) as f64;
        let v = (-dx * s + dy * c) as f64;
        s4 += k * t.powi(4);
        s2 += k * t * t;
        s0 += k;
        sv2 += k * v * t * t;
        sv0 += k * v;
    }
    let den = s4 * s0 - s2 * s2;
    let mut bend = if den.abs() > 1e-9 {
        ((sv2 * s0 - sv0 * s2) / den) as f32
    } else {
        0.0
    };
    // Gentle: the ends of the text at most 12 % of its half length off
    // the middle's tangent.
    let half = length * 0.5;
    bend = if half > 1.0 {
        let max = 0.12 / half;
        bend.clamp(-max, max)
    } else {
        0.0
    };
    let ext = extent(map, bbox, pixels);
    let inside = map
        .province_at(cx as u32, cy as u32)
        .is_some_and(|p| best.contains(&p));
    let anchor = if inside {
        pos2(cx, cy)
    } else {
        // The centre of a crescent lies outside: use the province whose
        // centre is closest to it.
        let d = |q: &march_map::Province| {
            let dx = unwrap_dx(map, q.centroid[0], cx);
            let dy = q.centroid[1] - cy;
            dx * dx + dy * dy
        };
        let p = provs.iter().min_by(|a, b| d(a).total_cmp(&d(b)))?;
        pos2(p.label[0] as f32 + 0.5, p.label[1] as f32 + 0.5)
    };
    Some(Blob {
        anchor,
        extent: ext,
        pixels,
        angle,
        length,
        thickness,
        bend,
        secondary,
    })
}

/// A label placed on screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub kind: LabelKind,
    pub text: String,
    /// Font size, points.
    pub size: f32,
    /// Screen rectangle around the text (turned and bent).
    pub rect: Rect,
    pub alpha: f32,
    /// Centre of the text on screen.
    pub center: Pos2,
    /// Direction of the text, radians clockwise.
    pub angle: f32,
    /// Midline offset `bend × t²` (points) at `t` points along the text.
    pub bend: f32,
    /// The turned box the text covers (for overlap tests).
    pub shape: LabelBox,
}

/// A box turned by `angle` (radians, clockwise) about its centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LabelBox {
    pub center: Pos2,
    /// Half its size along and across `angle`.
    pub half: Vec2,
    pub angle: f32,
}

impl LabelBox {
    /// The box around text of `size` centred at `center`, turned by
    /// `angle` and bent by `bend` (see [`Placed`]).
    pub fn around(center: Pos2, size: Vec2, angle: f32, bend: f32) -> LabelBox {
        let half_w = size.x * 0.5;
        LabelBox {
            center,
            half: vec2(half_w, size.y * 0.5 + (bend * half_w * half_w).abs()),
            angle,
        }
    }

    fn axes(&self) -> [Vec2; 2] {
        let (c, s) = (self.angle.cos(), self.angle.sin());
        [vec2(c, s), vec2(-s, c)]
    }

    /// The screen rectangle around the box.
    pub fn bounds(&self) -> Rect {
        let (c, s) = (self.angle.cos().abs(), self.angle.sin().abs());
        let h = self.half;
        Rect::from_center_size(
            self.center,
            vec2(c * h.x + s * h.y, s * h.x + c * h.y) * 2.0,
        )
    }

    /// The box grown by `margin` along and across itself.
    pub fn expand(self, margin: Vec2) -> LabelBox {
        LabelBox {
            half: self.half + margin,
            ..self
        }
    }

    /// Whether two turned boxes overlap (separating axes).
    pub fn overlaps(&self, other: &LabelBox) -> bool {
        let d = other.center - self.center;
        let radius = |b: &LabelBox, axis: Vec2| {
            let [u, v] = b.axes();
            b.half.x * u.dot(axis).abs() + b.half.y * v.dot(axis).abs()
        };
        self.axes()
            .into_iter()
            .chain(other.axes())
            .all(|axis| d.dot(axis).abs() <= radius(self, axis) + radius(other, axis))
    }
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
            0.72,
        ),
        (
            &labels.states,
            state_alpha(zoom),
            MIN_STATE_SIZE,
            MAX_STATE_SIZE,
            0.8,
        ),
    ];
    for (spots, pass_alpha, min, pass_max, fill) in passes {
        if pass_alpha <= 0.02 {
            continue;
        }
        for spot in spots.iter() {
            let (alpha, max) = if spot.secondary {
                (
                    pass_alpha * SECONDARY_ALPHA,
                    (pass_max * SECONDARY_SCALE).max(min),
                )
            } else {
                (pass_alpha, pass_max)
            };
            let on_screen = vec2(spot.length, spot.thickness) * zoom;
            if on_screen.x < 12.0 || on_screen.y < min * 0.9 {
                continue;
            }
            let unit = measure(&spot.text, spot.kind);
            if unit.x <= 0.0 || unit.y <= 0.0 {
                continue;
            }
            // As big as the land's length allows, but no taller than the
            // land is thick: thin countries get smaller text.
            let along = on_screen.x * fill / unit.x;
            let across = on_screen.y * 1.1 / unit.y;
            let size = along.min(across).min(max).max(min);
            let text_size = unit * size;
            if text_size.x > on_screen.x * 1.15 || text_size.y > on_screen.y * 1.25 {
                continue;
            }
            for &dx in &copies {
                let centre = cam.to_screen(view, spot.anchor + vec2(dx, 0.0));
                let bend = spot.bend / zoom;
                if !view.intersects(LabelBox::around(centre, text_size, spot.angle, bend).bounds())
                {
                    continue;
                }
                // Crowded (a thin country next to a big one): smaller sizes,
                // down to the smallest, before leaving the name out.
                let mut try_size = size;
                loop {
                    let text_size = unit * try_size;
                    let shape = LabelBox::around(centre, text_size, spot.angle, bend);
                    let padded = shape.expand(vec2(4.0, 1.0));
                    let free = !out
                        .iter()
                        .any(|p| p.rect.intersects(padded.bounds()) && p.shape.overlaps(&padded));
                    if free {
                        out.push(Placed {
                            kind: spot.kind,
                            text: spot.text.clone(),
                            size: try_size,
                            rect: shape.bounds(),
                            alpha,
                            center: centre,
                            angle: spot.angle,
                            bend,
                            shape,
                        });
                        break;
                    }
                    if try_size <= min {
                        break;
                    }
                    try_size = (try_size * SHRINK_STEP).max(min);
                }
            }
        }
    }
    out
}
