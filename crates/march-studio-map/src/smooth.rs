//! Smooth province shapes when zoomed in. The raster gives one province per
//! map pixel, so drawn as it is every border is a staircase. Instead, each
//! province's indicator (1 inside, 0 outside) is filtered with the
//! Mitchell–Netravali cubic (B = C = 1/3) over the 4×4 pixels around a
//! point; the province with the largest value wins. Borders then follow
//! smooth curves through the staircase, and the gradient of the difference
//! of two provinces' values gives the distance to their border, so lines
//! are anti-aliased exactly.
//!
//! This is the CPU mirror of `smooth_sample` in `map.wgsl` (keep the two
//! in step): picking uses it so hovering selects what is drawn.
//!
//! The filter keeps every pixel's own province at the pixel's centre
//! (weight 0.79 there), so one-pixel islands and straits never vanish.

/// Smoothing starts at this many physical pixels per map pixel (below,
/// a map pixel is too small for its staircase to show).
pub const SMOOTH_ZOOM: f32 = 4.0;

/// `(W_win − W_j) / |∇(W_win − W_j)|` grows faster than the true distance
/// away from a border (the filtered step flattens out); this table maps it
/// back (measured across a straight edge). Reliable to about one map pixel
/// from the border, which at [`SMOOTH_ZOOM`] is wider than any line.
pub const DISTANCE_TABLE: [(f32, f32); 10] = [
    (0.0, 0.0),
    (0.128, 0.125),
    (0.243, 0.225),
    (0.389, 0.325),
    (0.605, 0.425),
    (0.994, 0.525),
    (1.596, 0.625),
    (2.821, 0.725),
    (6.526, 0.825),
    (30.0, 0.95),
];

/// The true distance (map pixels) for a linear estimate `r` (see
/// [`DISTANCE_TABLE`]).
pub fn true_distance(r: f32) -> f32 {
    let t = &DISTANCE_TABLE;
    if r <= 0.0 {
        return 0.0;
    }
    for k in 1..t.len() {
        if r < t[k].0 {
            let (r0, d0) = t[k - 1];
            let (r1, d1) = t[k];
            return d0 + (d1 - d0) * (r - r0) / (r1 - r0);
        }
    }
    1.0
}

const B: f32 = 1.0 / 3.0;
const C: f32 = 1.0 / 3.0;

/// The Mitchell–Netravali kernel at distance `x` (pixels) and its
/// derivative.
pub fn kernel(x: f32) -> (f32, f32) {
    let a = x.abs();
    let s = x.signum();
    if a < 1.0 {
        let k = ((12.0 - 9.0 * B - 6.0 * C) * a * a * a
            + (-18.0 + 12.0 * B + 6.0 * C) * a * a
            + (6.0 - 2.0 * B))
            / 6.0;
        let d = (3.0 * (12.0 - 9.0 * B - 6.0 * C) * a * a + 2.0 * (-18.0 + 12.0 * B + 6.0 * C) * a)
            / 6.0;
        (k, d * s)
    } else if a < 2.0 {
        let k = ((-B - 6.0 * C) * a * a * a
            + (6.0 * B + 30.0 * C) * a * a
            + (-12.0 * B - 48.0 * C) * a
            + (8.0 * B + 24.0 * C))
            / 6.0;
        let d = (3.0 * (-B - 6.0 * C) * a * a
            + 2.0 * (6.0 * B + 30.0 * C) * a
            + (-12.0 * B - 48.0 * C))
            / 6.0;
        (k, d * s)
    } else {
        (0.0, 0.0)
    }
}

/// One province's filtered value at a point and its gradient.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weight {
    pub id: u32,
    pub value: f32,
    pub grad: [f32; 2],
}

/// The filtered values of the provinces around map point `m` (map pixels,
/// pixel `(x, y)` covers `[x, x+1) × [y, y+1)`), largest first. `id_at`
/// reads the raster (it wraps or clamps coordinates outside it).
pub fn weights(id_at: &dyn Fn(i32, i32) -> u32, m: [f32; 2]) -> Vec<Weight> {
    let px = m[0] - 0.5;
    let py = m[1] - 0.5;
    let (ix, iy) = (px.floor(), py.floor());
    let (fx, fy) = (px - ix, py - iy);
    let mut wx = [(0.0, 0.0); 4];
    let mut wy = [(0.0, 0.0); 4];
    for k in 0..4 {
        let d = k as f32 - 1.0;
        wx[k] = kernel(fx - d);
        wy[k] = kernel(fy - d);
    }
    let mut out: Vec<Weight> = Vec::with_capacity(4);
    for (j, &(ky, dy)) in wy.iter().enumerate() {
        for (i, &(kx, dx)) in wx.iter().enumerate() {
            let id = id_at(ix as i32 + i as i32 - 1, iy as i32 + j as i32 - 1);
            let (v, g) = (kx * ky, [dx * ky, kx * dy]);
            match out.iter_mut().find(|w| w.id == id) {
                Some(w) => {
                    w.value += v;
                    w.grad[0] += g[0];
                    w.grad[1] += g[1];
                }
                None => out.push(Weight {
                    id,
                    value: v,
                    grad: g,
                }),
            }
        }
    }
    out.sort_by(|a, b| b.value.total_cmp(&a.value));
    out
}

/// The province drawn at map point `m` when smoothing is on.
pub fn province_at(id_at: &dyn Fn(i32, i32) -> u32, m: [f32; 2]) -> u32 {
    weights(id_at, m)[0].id
}

/// Distance (map pixels) from `m` to the smoothed border between the
/// winning province and `other`, as the shader estimates it.
pub fn border_distance(ws: &[Weight], other: u32) -> Option<f32> {
    let win = ws.first()?;
    let o = ws.iter().find(|w| w.id == other)?;
    let f = win.value - o.value;
    let g = [win.grad[0] - o.grad[0], win.grad[1] - o.grad[1]];
    let len = (g[0] * g[0] + g[1] * g[1]).sqrt();
    (len > 1e-6).then(|| true_distance(f / len))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(rows: &'static [&'static str]) -> impl Fn(i32, i32) -> u32 {
        move |x, y| {
            let y = y.clamp(0, rows.len() as i32 - 1) as usize;
            let r = rows[y].as_bytes();
            let x = x.clamp(0, r.len() as i32 - 1) as usize;
            r[x] as u32
        }
    }

    #[test]
    fn kernel_is_a_partition_of_unity() {
        for f in [0.0, 0.25, 0.5, 0.9] {
            let s: f32 = (-1..=2).map(|k| kernel(f - k as f32).0).sum();
            assert!((s - 1.0).abs() < 1e-5, "{f}: {s}");
            let d: f32 = (-1..=2).map(|k| kernel(f - k as f32).1).sum();
            assert!(d.abs() < 1e-5, "{f}: {d}");
        }
    }

    #[test]
    fn texel_centres_keep_their_id() {
        let rows: &[&str] = &["aaab", "abbb", "bbab", "babb"];
        let at = grid(rows);
        for y in 0..4 {
            for x in 0..4 {
                let m = [x as f32 + 0.5, y as f32 + 0.5];
                assert_eq!(province_at(&at, m), at(x, y), "({x}, {y})");
            }
        }
    }

    #[test]
    fn single_pixel_survives() {
        let rows: &[&str] = &["sssss", "sssss", "ssiss", "sssss", "sssss"];
        let at = grid(rows);
        assert_eq!(province_at(&at, [2.5, 2.5]), b'i' as u32);
        assert_eq!(province_at(&at, [0.5, 0.5]), b's' as u32);
        // A one-pixel diagonal strait stays connected at the corner.
        let rows: &[&str] = &["lsss", "slss", "ssls", "sssl"];
        let at = grid(rows);
        assert_eq!(province_at(&at, [1.0, 1.0]), b'l' as u32);
    }

    /// Where the border crosses column `x` (sampled every 1/16 px).
    fn crossing(at: &dyn Fn(i32, i32) -> u32, x: f32) -> f32 {
        let mut y = 0.0;
        while y < 8.0 {
            if province_at(at, [x, y]) == b'b' as u32 {
                return y;
            }
            y += 1.0 / 16.0;
        }
        y
    }

    #[test]
    fn staircase_contour_is_smooth() {
        // A 1:3 slope drawn as a staircase: raw, the border jumps by a
        // whole pixel every third column.
        let rows: &[&str] = &[
            "aaaaaaaaaaaa",
            "aaaaaaaaaaaa",
            "bbbaaaaaaaaa",
            "bbbbbbaaaaaa",
            "bbbbbbbbbaaa",
            "bbbbbbbbbbbb",
            "bbbbbbbbbbbb",
            "bbbbbbbbbbbb",
        ];
        let at = grid(rows);
        let mut prev = crossing(&at, 2.0);
        let mut x = 2.0;
        while x < 10.0 {
            x += 0.125;
            let y = crossing(&at, x);
            assert!(
                (y - prev).abs() <= 0.25,
                "jump of {} at x = {x}",
                (y - prev).abs()
            );
            prev = y;
        }
    }

    #[test]
    fn border_distance_is_close_to_true_distance_on_a_straight_edge() {
        let rows: &[&str] = &["aaaabbbb"; 6];
        let at = grid(rows);
        for (x, want) in [(3.5, 0.5), (3.75, 0.25), (3.9, 0.1), (3.2, 0.8)] {
            let ws = weights(&at, [x, 3.0]);
            assert_eq!(ws[0].id, b'a' as u32);
            let d = border_distance(&ws, b'b' as u32).unwrap();
            assert!((d - want).abs() < 0.03, "x = {x}: {d} vs {want}");
        }
    }
}
