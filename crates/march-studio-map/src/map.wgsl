// The map: one province id per raster texel, coloured through per-province
// lookup tables; borders found by sampling neighbours; the map wraps
// east-west; optionally blended over the game's own terrain textures.

struct Uniforms {
    // center.x, center.y (map px), zoom (physical px per map px), time (s)
    center_zoom: vec4<f32>,
    // view width, view height (physical px), map width, map height
    view_map: vec4<f32>,
    // hovered state, hovered province, flags, lookup table width
    params: vec4<u32>,
    // mode colour coverage in the game look, state border fade,
    // province border fade, pixels per point
    look: vec4<f32>,
    bg: vec4<f32>,
    sea: vec4<f32>,
    land: vec4<f32>,
    border_province: vec4<f32>,
    border_state: vec4<f32>,
    border_group: vec4<f32>,
    border_country: vec4<f32>,
    border_coast: vec4<f32>,
    selection: vec4<f32>,
    // widths in physical px: state, group, country, coast
    widths: vec4<f32>,
    // terrain shading strength, river visibility, water depth strength, sea tint
    shading: vec4<f32>,
    // sea level in the height map, highlight colour (rgb)
    extra: vec4<f32>,
    // smoothing zoom (physical px per map px; 0 = never), unused x3
    smoothing: vec4<f32>,
};

const FLAG_WRAPS: u32 = 1u;
const FLAG_LOOK: u32 = 2u;
const FLAG_HAS_RIVERS: u32 = 4u;
const FLAG_HIGHLIGHT_ON: u32 = 8u;

const INFO_WATER: u32 = 1u;
const INFO_SELECTED: u32 = 2u;
const INFO_NONE: u32 = 4u;
const INFO_HIGHLIGHT: u32 = 8u;

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var raster: texture_2d<u32>;
@group(0) @binding(2) var colors: texture_2d<f32>;
@group(0) @binding(3) var infos: texture_2d<u32>;
@group(0) @binding(4) var colormap: texture_2d<f32>;
@group(0) @binding(5) var watermap: texture_2d<f32>;
@group(0) @binding(6) var heightmap: texture_2d<f32>;
@group(0) @binding(7) var rivers: texture_2d<f32>;
@group(0) @binding(8) var smp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    // One triangle covering the viewport (the callback's rectangle).
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var out: VsOut;
    out.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

fn wraps() -> bool {
    return (u.params.z & FLAG_WRAPS) != 0u;
}

fn wrap_x(x: f32) -> f32 {
    let w = u.view_map.z;
    return x - floor(x / w) * w;
}

fn texel(m: vec2<f32>) -> vec2<i32> {
    var x = m.x;
    if (wraps()) {
        x = wrap_x(x);
    }
    let size = vec2<i32>(i32(u.view_map.z), i32(u.view_map.w));
    return clamp(vec2<i32>(floor(vec2<f32>(x, m.y))), vec2<i32>(0, 0), size - vec2<i32>(1, 1));
}

fn province(m: vec2<f32>) -> u32 {
    return textureLoad(raster, texel(m), 0).r;
}

fn table_pos(id: u32) -> vec2<i32> {
    let w = u.params.w;
    return vec2<i32>(i32(id % w), i32(id / w));
}

fn info(id: u32) -> vec4<u32> {
    return textureLoad(infos, table_pos(id), 0);
}

fn is_water(i: vec4<u32>) -> bool {
    return (i.w & (INFO_WATER | INFO_NONE)) != 0u;
}

// 0 province, 1 state, 2 group, 3 country, 4 coast
fn border_kind(a: vec4<u32>, b: vec4<u32>) -> i32 {
    let wa = is_water(a);
    let wb = is_water(b);
    if (wa != wb) {
        return 4;
    }
    if (wa && wb) {
        if (a.z != b.z) {
            return 2;
        }
        return 0;
    }
    if (a.y != b.y) {
        return 3;
    }
    if (a.z != b.z) {
        return 2;
    }
    if (a.x != b.x) {
        return 1;
    }
    return 0;
}

// ---- smooth shapes (CPU mirror: smooth.rs) --------------------------------

// Mitchell-Netravali (B = C = 1/3) at distance x and its derivative.
fn mitchell(x: f32) -> vec2<f32> {
    let a = abs(x);
    let s = sign(x);
    if (a < 1.0) {
        let k = (7.0 * a * a * a - 12.0 * a * a + 16.0 / 3.0) / 6.0;
        let d = (21.0 * a * a - 24.0 * a) / 6.0;
        return vec2<f32>(k, d * s);
    }
    if (a < 2.0) {
        let k = (-7.0 / 3.0 * a * a * a + 12.0 * a * a - 20.0 * a + 32.0 / 3.0) / 6.0;
        let d = (-7.0 * a * a + 24.0 * a - 20.0) / 6.0;
        return vec2<f32>(k, d * s);
    }
    return vec2<f32>(0.0, 0.0);
}

// (W_win - W_j) / |grad| back to a distance (smooth.rs DISTANCE_TABLE).
fn true_distance(r: f32) -> f32 {
    let rs = array<f32, 10>(0.0, 0.128, 0.243, 0.389, 0.605, 0.994, 1.596, 2.821, 6.526, 30.0);
    let ds = array<f32, 10>(0.0, 0.125, 0.225, 0.325, 0.425, 0.525, 0.625, 0.725, 0.825, 0.95);
    if (r <= 0.0) {
        return 0.0;
    }
    for (var k = 1; k < 10; k = k + 1) {
        if (r < rs[k]) {
            return ds[k - 1] + (ds[k] - ds[k - 1]) * (r - rs[k - 1]) / (rs[k] - rs[k - 1]);
        }
    }
    return 1.0;
}

struct Smooth {
    // The province drawn here.
    id: u32,
    // Distance (map px) to its border with each other nearby province.
    count: i32,
    others: array<u32, 16>,
    dist: array<f32, 16>,
};

// Each nearby province's filtered indicator over the 4x4 texels around m;
// the largest wins, and (W_win - W_j) / |grad(W_win - W_j)| estimates the
// distance to the border with province j.
fn smooth_sample(m: vec2<f32>) -> Smooth {
    let p = m - vec2<f32>(0.5, 0.5);
    let base = floor(p);
    let f = p - base;
    var wx: array<vec2<f32>, 4>;
    var wy: array<vec2<f32>, 4>;
    for (var k = 0; k < 4; k = k + 1) {
        wx[k] = mitchell(f.x - f32(k - 1));
        wy[k] = mitchell(f.y - f32(k - 1));
    }
    var ids: array<u32, 16>;
    var w: array<vec3<f32>, 16>;
    var n = 0;
    for (var j = 0; j < 4; j = j + 1) {
        for (var i = 0; i < 4; i = i + 1) {
            let q = base + vec2<f32>(f32(i - 1) + 0.5, f32(j - 1) + 0.5);
            let id = province(q);
            let v = vec3<f32>(wx[i].x * wy[j].x, wx[i].y * wy[j].x, wx[i].x * wy[j].y);
            var found = false;
            for (var t = 0; t < n; t = t + 1) {
                if (ids[t] == id) {
                    w[t] = w[t] + v;
                    found = true;
                    break;
                }
            }
            if (!found) {
                ids[n] = id;
                w[n] = v;
                n = n + 1;
            }
        }
    }
    var best = 0;
    for (var t = 1; t < n; t = t + 1) {
        if (w[t].x > w[best].x) {
            best = t;
        }
    }
    var out: Smooth;
    out.id = ids[best];
    out.count = 0;
    for (var t = 0; t < n; t = t + 1) {
        if (t == best) {
            continue;
        }
        let d = w[best] - w[t];
        let g = length(d.yz);
        if (g > 1e-5) {
            out.others[out.count] = ids[t];
            out.dist[out.count] = true_distance(d.x / g);
            out.count = out.count + 1;
        }
    }
    return out;
}

fn map_uv(m: vec2<f32>) -> vec2<f32> {
    var x = m.x;
    if (wraps()) {
        x = wrap_x(x);
    }
    return vec2<f32>(x, m.y) / u.view_map.zw;
}

fn look_on() -> bool {
    return (u.params.z & FLAG_LOOK) != 0u;
}

// Hill shading from the height map: light from the north-west.
fn shade(m: vec2<f32>) -> f32 {
    let d = 1.0 / u.view_map.zw;
    let uv = map_uv(m);
    let hl = textureSampleLevel(heightmap, smp, uv - vec2<f32>(d.x, 0.0), 0.0).r;
    let hr = textureSampleLevel(heightmap, smp, uv + vec2<f32>(d.x, 0.0), 0.0).r;
    let hu = textureSampleLevel(heightmap, smp, uv - vec2<f32>(0.0, d.y), 0.0).r;
    let hd = textureSampleLevel(heightmap, smp, uv + vec2<f32>(0.0, d.y), 0.0).r;
    let n = normalize(vec3<f32>((hl - hr) * 9.0, (hu - hd) * 9.0, 1.0));
    let l = normalize(vec3<f32>(-0.55, -0.6, 0.6));
    let lit = clamp(dot(n, l), 0.0, 1.0);
    return mix(1.0, 0.55 + 0.75 * lit, u.shading.x);
}

// The river mask filtered with a cubic B-spline (four bilinear taps).
fn river_bspline(uv: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(rivers));
    let st = uv * size - vec2<f32>(0.5, 0.5);
    let i = floor(st);
    let f = st - i;
    let f2 = f * f;
    let f3 = f2 * f;
    let w0 = (1.0 - 3.0 * f + 3.0 * f2 - f3) / 6.0;
    let w1 = (4.0 - 6.0 * f2 + 3.0 * f3) / 6.0;
    let w2 = (1.0 + 3.0 * f + 3.0 * f2 - 3.0 * f3) / 6.0;
    let w3 = f3 / 6.0;
    let g0 = w0 + w1;
    let g1 = w2 + w3;
    let h0 = (i - vec2<f32>(0.5, 0.5) + w1 / g0) / size;
    let h1 = (i + vec2<f32>(1.5, 1.5) + w3 / g1) / size;
    let a = textureSampleLevel(rivers, smp, vec2<f32>(h0.x, h0.y), 0.0).r;
    let b = textureSampleLevel(rivers, smp, vec2<f32>(h1.x, h0.y), 0.0).r;
    let c = textureSampleLevel(rivers, smp, vec2<f32>(h0.x, h1.y), 0.0).r;
    let d = textureSampleLevel(rivers, smp, vec2<f32>(h1.x, h1.y), 0.0).r;
    return g0.y * (g0.x * a + g1.x * b) + g1.y * (g0.x * c + g1.x * d);
}

// The fill of one map point (no borders).
fn fill(m: vec2<f32>, id: u32, inf: vec4<u32>) -> vec3<f32> {
    let c = textureLoad(colors, table_pos(id), 0);
    if (look_on()) {
        let uv = map_uv(m);
        if (is_water(inf)) {
            let w = textureSampleLevel(watermap, smp, uv, 0.0).rgb;
            let h = textureSampleLevel(heightmap, smp, uv, 0.0).r;
            // Shallow water near coasts is lighter, the open ocean deep.
            let depth = clamp((u.extra.x - h) * 6.0, 0.0, 1.0);
            let grey = dot(w, vec3<f32>(0.299, 0.587, 0.114));
            var water = mix(vec3<f32>(grey), w, 0.7) * mix(0.92, 0.5, depth * u.shading.z);
            // Information modes tint the sea too (regions, supply).
            water = mix(water, c.rgb, c.a * u.shading.w);
            return water;
        }
        let terrain = textureSampleLevel(colormap, smp, uv, 0.0).rgb;
        let s = shade(m);
        var land = mix(terrain, c.rgb, c.a * u.look.x);
        land = land * s;
        if ((u.params.z & FLAG_HAS_RIVERS) != 0u && u.shading.y > 0.0) {
            var a = 0.0;
            if (u.smoothing.x > 0.0 && u.center_zoom.z >= u.smoothing.x) {
                // Zoomed in: a cubic B-spline of the mask, so rivers are
                // smooth lines instead of chains of pixels.
                a = smoothstep(0.26, 0.42, river_bspline(uv)) * u.shading.y;
            } else {
                let r = textureSampleLevel(rivers, smp, uv, 0.0).r;
                a = smoothstep(0.42, 0.62, r) * u.shading.y;
            }
            let river = vec3<f32>(0.20, 0.36, 0.52);
            land = mix(land, river, 0.8 * a);
        }
        return land;
    }
    if (is_water(inf)) {
        return mix(u.sea.rgb, c.rgb, c.a * u.shading.w);
    }
    return mix(u.land.rgb, c.rgb, c.a);
}

fn lighten(c: vec3<f32>, t: f32) -> vec3<f32> {
    return mix(c, vec3<f32>(1.0, 1.0, 1.0), t);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let view = u.view_map.xy;
    let zoom = u.center_zoom.z;
    let local = in.uv * view;
    let m = u.center_zoom.xy + (local - view * 0.5) / zoom;
    if (m.y < 0.0 || m.y >= u.view_map.w || (!wraps() && (m.x < 0.0 || m.x >= u.view_map.z))) {
        return vec4<f32>(u.bg.rgb, 1.0);
    }
    // Zoomed in, shapes are smoothed (no staircase borders).
    let smooth_on = u.smoothing.x > 0.0 && zoom >= u.smoothing.x;
    var id = province(m);
    var sm: Smooth;
    if (smooth_on) {
        sm = smooth_sample(m);
        id = sm.id;
    }
    let inf = info(id);

    // Fill: supersampled when a screen pixel covers several map pixels.
    var col = vec3<f32>(0.0);
    if (zoom < 0.95) {
        let o = 0.25 / zoom;
        let offs = array<vec2<f32>, 4>(
            vec2<f32>(-o, -o), vec2<f32>(o, -o), vec2<f32>(-o, o), vec2<f32>(o, o));
        for (var k = 0; k < 4; k = k + 1) {
            let q = m + offs[k];
            let qi = province(q);
            col = col + fill(q, qi, info(qi));
        }
        col = col * 0.25;
    } else {
        col = fill(m, id, inf);
    }

    let selected = (inf.w & INFO_SELECTED) != 0u;
    let hovered = (u.params.x != 0u && inf.x == u.params.x && !is_water(inf))
        || (u.params.x == 0u && u.params.y != 0u && id == u.params.y);
    if (hovered) {
        col = lighten(col, 0.16);
    }
    if (selected) {
        col = mix(col, u.selection.rgb, 0.2);
    }
    // Filter preview: matches tinted, other land dimmed.
    let hl_on = (u.params.z & FLAG_HIGHLIGHT_ON) != 0u;
    let highlit = (inf.w & INFO_HIGHLIGHT) != 0u;
    if (hl_on && !is_water(inf)) {
        if (highlit) {
            col = mix(col, u.extra.yzw, 0.55);
        } else {
            let grey = dot(col, vec3<f32>(0.299, 0.587, 0.114));
            col = mix(col, vec3<f32>(grey), 0.7) * 0.55;
        }
    }

    // Borders: the nearest neighbour sample of each kind.
    var dist = array<f32, 5>(99.0, 99.0, 99.0, 99.0, 99.0);
    var sel_dist = 99.0;
    var hl_dist = 99.0;
    let dirs = array<vec2<f32>, 8>(
        vec2<f32>(1.0, 0.0), vec2<f32>(-1.0, 0.0), vec2<f32>(0.0, 1.0), vec2<f32>(0.0, -1.0),
        vec2<f32>(0.7071, 0.7071), vec2<f32>(-0.7071, 0.7071),
        vec2<f32>(0.7071, -0.7071), vec2<f32>(-0.7071, -0.7071));
    let radii = array<f32, 5>(0.5, 1.0, 1.6, 2.3, 3.2);
    let ppp = u.look.w;
    if (smooth_on) {
        for (var t = 0; t < sm.count; t = t + 1) {
            let qi = sm.others[t];
            let qinf = info(qi);
            let rad = max(sm.dist[t], 0.0) * zoom;
            let k = border_kind(inf, qinf);
            dist[k] = min(dist[k], rad);
            if (((qinf.w & INFO_SELECTED) != 0u) != selected) {
                sel_dist = min(sel_dist, rad);
            }
            if (hl_on && ((qinf.w & INFO_HIGHLIGHT) != 0u) != highlit) {
                hl_dist = min(hl_dist, rad);
            }
        }
    }
    for (var r = 0; r < 5 && !smooth_on; r = r + 1) {
        let rad = radii[r] * ppp;
        for (var d = 0; d < 8; d = d + 1) {
            let q = m + dirs[d] * rad / zoom;
            if (q.y < 0.0 || q.y >= u.view_map.w) {
                continue;
            }
            let qi = province(q);
            if (qi != id) {
                let qinf = info(qi);
                let k = border_kind(inf, qinf);
                dist[k] = min(dist[k], rad);
                if (((qinf.w & INFO_SELECTED) != 0u) != selected) {
                    sel_dist = min(sel_dist, rad);
                }
                if (hl_on && ((qinf.w & INFO_HIGHLIGHT) != 0u) != highlit) {
                    hl_dist = min(hl_dist, rad);
                }
            }
        }
    }
    let aa = 0.5 * ppp;
    // Province borders (only zoomed in).
    let wp = 0.9 * ppp;
    let ap = (1.0 - smoothstep(wp * 0.5 - aa, wp * 0.5 + aa, dist[0])) * u.look.z;
    col = mix(col, u.border_province.rgb, ap * u.border_province.a);
    let ws = u.widths.x;
    let a_s = (1.0 - smoothstep(ws * 0.5 - aa, ws * 0.5 + aa, dist[1])) * u.look.y;
    col = mix(col, u.border_state.rgb, a_s * u.border_state.a);
    let wg = u.widths.y;
    let ag = 1.0 - smoothstep(wg * 0.5 - aa, wg * 0.5 + aa, dist[2]);
    col = mix(col, u.border_group.rgb, ag * u.border_group.a);
    let wc = u.widths.z;
    let ac = 1.0 - smoothstep(wc * 0.5 - aa, wc * 0.5 + aa, dist[3]);
    col = mix(col, u.border_country.rgb, ac * u.border_country.a);
    let wk = u.widths.w;
    let ak = 1.0 - smoothstep(wk * 0.5 - aa, wk * 0.5 + aa, dist[4]);
    col = mix(col, u.border_coast.rgb, ak * u.border_coast.a);
    // Highlight outline: a line in the highlight colour with a dark edge
    // outside, so it reads on any fill.
    if (hl_dist < 90.0) {
        let wh = 3.0 * ppp;
        let ah = 1.0 - smoothstep(wh * 0.5 - aa, wh * 0.5 + aa, hl_dist);
        if (highlit) {
            col = mix(col, u.extra.yzw, ah);
        } else {
            col = mix(col, vec3<f32>(0.05, 0.05, 0.06), ah * 0.7);
        }
    }
    // Selection outline: a bright line with a soft glow on the inside.
    if (sel_dist < 90.0) {
        let wl = 3.4 * ppp;
        let al = 1.0 - smoothstep(wl * 0.5 - aa, wl * 0.5 + aa, sel_dist);
        var glow = 0.0;
        if (selected) {
            glow = (1.0 - smoothstep(1.0 * ppp, 3.2 * ppp, sel_dist)) * 0.45;
        }
        col = mix(col, u.selection.rgb, max(al, glow));
    }
    return vec4<f32>(col, 1.0);
}
