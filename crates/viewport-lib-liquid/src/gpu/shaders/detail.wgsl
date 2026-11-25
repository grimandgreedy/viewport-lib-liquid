// Noise, and the fine ripples drawn from it. Hashed from integer cell
// coordinates, so the pattern is the same on every device.

fn liquid_hash2(cell: vec2<i32>) -> vec2<f32> {
    var v = bitcast<vec2<u32>>(cell) * 1664525u + 1013904223u;
    v.x += v.y * 1664525u;
    v.y += v.x * 1664525u;
    v = v ^ (v >> vec2<u32>(16u));
    v.x += v.y * 1664525u;
    v.y += v.x * 1664525u;
    v = v ^ (v >> vec2<u32>(16u));
    return vec2<f32>(v) * (1.0 / 4294967295.0);
}

// Value noise at `p`, in [0, 1].
fn liquid_noise(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = liquid_hash2(i).x;
    let b = liquid_hash2(i + vec2<i32>(1, 0)).x;
    let c = liquid_hash2(i + vec2<i32>(0, 1)).x;
    let d = liquid_hash2(i + vec2<i32>(1, 1)).x;
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Gradient noise at `p` (x) and its derivative (yz).
fn liquid_gradient_noise(p: vec2<f32>) -> vec3<f32> {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let du = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    let ga = liquid_hash2(i) * 2.0 - 1.0;
    let gb = liquid_hash2(i + vec2<i32>(1, 0)) * 2.0 - 1.0;
    let gc = liquid_hash2(i + vec2<i32>(0, 1)) * 2.0 - 1.0;
    let gd = liquid_hash2(i + vec2<i32>(1, 1)) * 2.0 - 1.0;
    let va = dot(ga, f);
    let vb = dot(gb, f - vec2<f32>(1.0, 0.0));
    let vc = dot(gc, f - vec2<f32>(0.0, 1.0));
    let vd = dot(gd, f - vec2<f32>(1.0, 1.0));
    let corner = va - vb - vc + vd;
    let value = va + u.x * (vb - va) + u.y * (vc - va) + u.x * u.y * corner;
    let deriv = ga + u.x * (gb - ga) + u.y * (gc - ga) + u.x * u.y * (ga - gb - gc + gd)
        + du * (u.yx * corner + vec2<f32>(vb, vc) - va);
    return vec3<f32>(value, deriv);
}

// Slope of the still lumps at world `xy` (xy), and the slope variance of
// the lumps too small for a pixel covering `footprint` world units (z). Each
// layer is the folded noise `|n|`: rounded bulges with sharp creases where
// the noise crosses zero.
fn liquid_relief(xy: vec2<f32>, footprint: f32) -> vec3<f32> {
    let scale = liquid.relief.x;
    let strength = liquid.relief.y;
    var out = vec3<f32>(0.0);
    if strength <= 0.0 || scale <= 0.0 {
        return out;
    }
    var size = scale;
    var weight = 1.0;
    var offset = vec2<f32>(0.0);
    for (var i = 0u; i < 3u; i = i + 1u) {
        let n = liquid_gradient_noise(xy / size + offset);
        // The noise's slope is about 1 per cell; scaled to `strength`.
        let slope = sign(n.x) * n.yz * (strength * weight);
        let kept = liquid_detail_kept(size, footprint);
        out += vec3<f32>(slope * kept, 0.0);
        out.z += 0.5 * strength * strength * weight * weight * (1.0 - kept);
        size *= 0.45;
        weight *= 0.7;
        offset += vec2<f32>(17.3, 9.1);
    }
    return out;
}

const LIQUID_DETAIL_LAYERS: u32 = 5u;

// Slope of the fine ripples at world `xy` and time `t` (xy), and the slope
// variance of the layers too fine for a pixel covering `footprint` world
// units (z).
fn liquid_detail(xy: vec2<f32>, t: f32, footprint: f32) -> vec3<f32> {
    let scale = liquid.detail.x;
    let strength = liquid.detail.y;
    let drift = liquid.detail.zw;
    var out = vec3<f32>(0.0);
    if strength <= 0.0 || scale <= 0.0 {
        return out;
    }
    // Each layer is turned against the last so their grids never line up.
    let turn = mat2x2<f32>(cos(2.4), sin(2.4), -sin(2.4), cos(2.4));
    var rot = mat2x2<f32>(1.0, 0.0, 0.0, 1.0);
    var size = scale;
    var steep = strength;
    for (var i = 0u; i < LIQUID_DETAIL_LAYERS; i = i + 1u) {
        let kept = liquid_detail_kept(size, footprint);
        if kept > 0.0 {
            // Finer ripples drift slower, as short water waves do. Two copies
            // of a layer drift either side of the wind, so the pattern changes
            // as it moves rather than sliding past as one.
            let d = drift * sqrt(size / scale);
            let side = vec2<f32>(-d.y, d.x) * 0.4;
            let a = liquid_gradient_noise(rot * ((xy - (d + side) * t) / size));
            let b = liquid_gradient_noise(rot * ((xy - (d - side) * t) / size) + vec2<f32>(37.0, 11.0));
            let slope = transpose(rot) * (a.yz + b.yz) * (0.7 * steep * kept);
            out = vec3<f32>(out.xy + slope, out.z);
        }
        out.z += 0.5 * steep * steep * (1.0 - kept);
        rot = turn * rot;
        size *= 0.47;
        steep *= 0.8;
    }
    return out;
}

// The cells of a Voronoi pattern at `p`: the distance to the nearest edge
// between cells, in cell units, zero on an edge and about a half at a cell's
// middle (x), and two random values for the cell `p` is in (yz).
fn liquid_voronoi(p: vec2<f32>) -> vec3<f32> {
    let cell = vec2<i32>(floor(p));
    let f = fract(p);
    var nearest = vec2<f32>(0.0);
    var nearest_cell = vec2<i32>(0);
    var best = 8.0;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            let g = vec2<i32>(x, y);
            let r = vec2<f32>(g) + liquid_hash2(cell + g) - f;
            let d = dot(r, r);
            if d < best {
                best = d;
                nearest = r;
                nearest_cell = g;
            }
        }
    }
    var edge = 8.0;
    for (var y = -2; y <= 2; y = y + 1) {
        for (var x = -2; x <= 2; x = x + 1) {
            let g = nearest_cell + vec2<i32>(x, y);
            let r = vec2<f32>(g) + liquid_hash2(cell + g) - f;
            let between = r - nearest;
            if dot(between, between) > 1.0e-5 {
                edge = min(edge, dot(0.5 * (nearest + r), normalize(between)));
            }
        }
    }
    return vec3<f32>(edge, liquid_hash2(cell + nearest_cell + vec2<i32>(17, 29)));
}

fn liquid_cell_edge(p: vec2<f32>) -> f32 {
    return liquid_voronoi(p).x;
}

// The pieces a cover is made of, at world `xy` for pieces of `size`: how
// bright the cover is here (x), from dark in the gaps between pieces to each
// piece's own shade, and a tilt to add to its slope (yz). Pieces too small
// for a pixel covering `footprint` world units average to an even shade.
fn liquid_pieces(xy: vec2<f32>, size: f32, footprint: f32) -> vec3<f32> {
    // The average of the pattern below over a cell.
    const MEAN: f32 = 0.8;
    if size <= 0.0 {
        return vec3<f32>(1.0, 0.0, 0.0);
    }
    let kept = liquid_detail_kept(size, footprint);
    if kept <= 0.0 {
        return vec3<f32>(MEAN, 0.0, 0.0);
    }
    let cell = liquid_voronoi(xy / size);
    let body = smoothstep(0.04, 0.12, cell.x);
    let tone = mix(0.25, 0.85 + 0.3 * cell.y, body);
    let tilt = (cell.yz - 0.5) * (0.4 * body * kept);
    return vec3<f32>(mix(MEAN, tone, kept), tilt);
}

// How much of the surface the floating cover hides at world `xy`, from 0 to
// 1. The cover is cells of a Voronoi pattern, bent out of shape, split again
// by a finer pattern, and shrunk back from every edge: at high coverage the
// cells meet as plates with a network of thin cracks between them, the fine
// cracks thinner than the large ones; at low coverage they are separate mats,
// broken up at their edges.
fn liquid_cover(xy: vec2<f32>, t: f32, footprint: f32) -> f32 {
    let coverage = liquid.cover.w;
    if coverage <= 0.0 {
        return 0.0;
    }
    let scale = max(liquid.cover_params.x, 0.01);
    var p = (xy - liquid.detail.zw * (t * 0.3)) / scale;
    p += (vec2<f32>(liquid_noise(p * 1.3), liquid_noise(p * 1.3 + vec2<f32>(7.1, 3.4))) - 0.5) * 0.5;
    let pixel = footprint / scale;
    // Finer warp, so cracks and edges wander rather than run straight; kept
    // only while the pixel resolves it.
    let wander = liquid_detail_kept(0.25, pixel);
    p += (vec2<f32>(liquid_noise(p * 5.0 + vec2<f32>(2.2, 8.5)), liquid_noise(p * 5.0 + vec2<f32>(6.6, 1.9))) - 0.5) * 0.12 * wander;
    // How far each cell is shrunk back from its edges. Squared, so the share
    // of the surface covered follows `coverage` more closely.
    let open = 1.0 - clamp(coverage, 0.0, 1.0);
    let shrink = 0.5 * open * open;
    // Finer cracks, thinner than the large ones, fade out where they are too
    // thin for the pixel.
    let fine = liquid_detail_kept(0.37 * 8.0 * shrink + 0.05, pixel);
    let cracks = min(
        liquid_cell_edge(p),
        mix(1.0, liquid_cell_edge(p * 2.7 + vec2<f32>(4.3, 9.1)) / 2.7 + 0.6 * shrink, fine),
    );
    // Ragged edges at three scales, each kept only while the pixel resolves
    // it. Raggedness is in proportion to how far the cells are shrunk, so it
    // breaks up a wide gap's edge but only wiggles a thin crack.
    let rag = min(1.0, shrink / 0.06);
    var ragged = (liquid_noise(p * 4.0) - 0.5) * 0.12;
    ragged += (liquid_noise(p * 13.0) - 0.5) * 0.07 * liquid_detail_kept(1.0 / 13.0, pixel);
    ragged += (liquid_noise(p * 41.0) - 0.5) * 0.05 * liquid_detail_kept(1.0 / 41.0, pixel);
    let inside_cracks = cracks + ragged * rag - shrink;

    // Blotches: layered noise, cut where it falls below a level set by
    // `coverage`. The noise sits mostly between 0.25 and 0.75.
    // Drawn out along the drift, as gaps in floating weed open in lines down
    // the wind.
    let drift = liquid.detail.zw;
    var b = p;
    if dot(drift, drift) > 1.0e-8 {
        let along = normalize(drift);
        let across = vec2<f32>(-along.y, along.x);
        b = along * (dot(p, along) / 2.5) + across * dot(p, across);
    }
    // The broad layer sets where holes gather; the finer layers give each hole
    // its shape, so holes come as many small streaks rather than a few lakes.
    var noise = liquid_noise(b * 0.9) * 0.3 + liquid_noise(b * 2.3 + vec2<f32>(1.7, 6.2)) * 0.2
        + liquid_noise(b * 5.1 + vec2<f32>(8.4, 2.6)) * 0.3;
    // Faded to its average, not to nothing, so distance does not open holes.
    noise += mix(0.5, liquid_noise(b * 13.0 + vec2<f32>(5.5, 0.4)), liquid_detail_kept(1.0 / 13.0, pixel)) * 0.2;
    let level = mix(0.75, 0.25, clamp(coverage, 0.0, 1.0));
    let inside_blotches = (noise - level) * 0.5;

    let breakup = clamp(liquid.cover_params.w, 0.0, 1.0);
    let inside = mix(inside_cracks, inside_blotches, breakup);
    let soft = 0.005 + 0.5 * pixel;
    let solid = smoothstep(-soft, soft, inside);
    // A fringe of separate specks along a wide gap's edge, as floating weed
    // breaks up into clusters where it thins out. Specks too small for the
    // pixel blend into the soft edge instead.
    let fringe = 0.1 * max(rag, breakup);
    let specks_kept = liquid_detail_kept(0.04, pixel);
    if fringe > 0.0 && specks_kept > 0.0 {
        let density = smoothstep(-fringe, fringe * 0.3, inside);
        let speck = step(1.0 - density, liquid_noise(p * 25.0 + vec2<f32>(3.3, 5.7)));
        return mix(solid, max(solid, speck), specks_kept);
    }
    return solid;
}

// A bubble at world `xy` and time `t`: the slope it adds to the surface (xy)
// and how much of this point it covers (z). Each spot on a grid six bubbles
// wide may hold one bubble per cycle of a few seconds, at a chance of the
// bubble rate: it swells, then bursts into a ring that spreads and fades.
fn liquid_bubble(xy: vec2<f32>, t: f32) -> vec3<f32> {
    let rate = liquid.emission.w;
    let size = liquid.cover_params.z;
    if rate <= 0.0 || size <= 0.0 {
        return vec3<f32>(0.0);
    }
    let spacing = size * 6.0;
    let cell = vec2<i32>(floor(xy / spacing));
    let timing = liquid_hash2(cell + vec2<i32>(91, 37));
    let period = 2.0 + 3.0 * timing.x;
    let cycles = t / period + timing.y;
    let cycle = i32(floor(cycles));
    if liquid_hash2(cell + vec2<i32>(cycle * 7, cycle * 13)).x >= rate {
        return vec3<f32>(0.0);
    }
    let phase = fract(cycles);
    let place = liquid_hash2(cell + vec2<i32>(cycle * 5 + 3, cycle * 11 + 1));
    let centre = (vec2<f32>(cell) + 0.3 + 0.4 * place) * spacing;
    let d = xy - centre;
    let dist = length(d);
    const SWELL: f32 = 0.85;
    if phase < SWELL {
        // A dome, its radius growing as the bubble rises.
        let radius = size * sqrt(phase / SWELL);
        if dist >= radius {
            return vec3<f32>(0.0);
        }
        let rise = sqrt(max(radius * radius - dist * dist, 1.0e-6));
        let slope = -d / rise * 0.6;
        let len = length(slope);
        return vec3<f32>(slope * min(1.0, 3.0 / max(len, 1.0e-6)), 1.0 - smoothstep(0.8, 1.0, dist / radius));
    }
    // Burst: a ring spreading out and fading.
    let after = (phase - SWELL) / (1.0 - SWELL);
    // Kept inside the bubble's own spot, which reaches 1.8 sizes from it.
    let ring = size * (1.0 + 0.4 * after);
    let width = size * 0.3;
    let x = (dist - ring) / width;
    let bump = -2.0 * x * exp(-x * x) * 0.5 * (1.0 - after);
    return vec3<f32>(d / max(dist, 1.0e-6) * bump, 0.0);
}

// Overlapping grids rain lands on; each cell takes a drop now and then.
const LIQUID_RAIN_LAYERS: u32 = 4u;
const LIQUID_RAIN_SPACING: f32 = 0.5;

// Rain at world `xy`: rings spreading from where drops land, as a slope in
// xy; in z the slope variance of rain too fine for a pixel covering
// `footprint`, which roughens the surface instead; and in w the bright
// splash each drop throws up as it lands. Rings too fine for a pixel are
// drawn broader and fainter rather than dropped, and the splashes are kept
// a pixel or so across, so rain is still seen on the water far off. Rings
// spread less far and die sooner on a thick liquid.
fn liquid_rain(xy: vec2<f32>, t: f32, footprint: f32) -> vec4<f32> {
    let rain = liquid.relief.w;
    if rain <= 0.0 {
        return vec4<f32>(0.0);
    }
    let thin = sqrt(liquid.relief.z);
    let reach = 0.04 + 0.11 * thin;
    let life = 0.25 + 0.45 * thin;
    let strength = 0.3 * (0.3 + 0.7 * thin);
    // Past a few pixels a drop, each drop is too small to draw, and the rain
    // only roughens and lightens the surface as a whole.
    let kept = liquid_detail_kept(1.2 * LIQUID_RAIN_SPACING, footprint);
    let fine = 1.0 - liquid_detail_kept(0.04, footprint);
    var out = vec4<f32>(0.0, 0.0, fine * rain * strength * strength * 0.1, (1.0 - kept) * rain * 0.06);
    if kept <= 0.0 {
        return out;
    }
    // How broad a crest is drawn, and the splash, at the least.
    let blur = 0.8 * footprint;
    let splash_size = max(0.012, 1.1 * footprint);
    for (var i = 0u; i < LIQUID_RAIN_LAYERS; i = i + 1u) {
        let layer = f32(i);
        let p = xy / LIQUID_RAIN_SPACING + vec2<f32>(0.37, 0.61) * layer;
        let cell = vec2<i32>(floor(p));
        let salt = vec2<i32>(i32(i) * 131 + 17, i32(i) * 71 + 5);
        let timing = liquid_hash2(cell + salt);
        let period = 0.6 + 0.6 * timing.x;
        let cycles = t / period + timing.y;
        let cycle = i32(floor(cycles));
        let age = fract(cycles) * period;
        if age >= life || liquid_hash2(cell + salt + vec2<i32>(cycle * 7, cycle * 13)).x >= rain {
            continue;
        }
        // Kept inside its own cell, so no ring is cut off at a cell's edge.
        let place = liquid_hash2(cell + salt + vec2<i32>(cycle * 5 + 3, cycle * 11 + 1));
        let centre = vec2<f32>(cell) + 0.3 + 0.4 * place;
        let d = (p - centre) * LIQUID_RAIN_SPACING;
        let dist = length(d);
        let a = age / life;
        // The splash: bright for the first moment, and dimmer the more it
        // is spread over to stay a pixel or so across.
        let splashing = 1.0 - smoothstep(0.0, 0.12, age);
        if splashing > 0.0 {
            let spot = 1.0 - smoothstep(0.4 * splash_size, splash_size, dist);
            out.w += spot * splashing * pow(0.012 / splash_size, 0.6) * kept;
        }
        // A few crests spreading out, quickly at first, and broadening and
        // fading as they go.
        let radius = reach * pow(a, 0.6);
        let sharp = 0.008 + 0.012 * a;
        let width = max(sharp, blur);
        let x = (dist - radius) / width;
        if abs(x) > 3.0 {
            continue;
        }
        let fade = (1.0 - a) * (1.0 - a) * pow(sharp / width, 0.35);
        let slope = strength * fade * sin(2.5 * x) * exp(-0.5 * x * x);
        out += vec4<f32>(d / max(dist, 1.0e-6) * slope * kept, 0.0, 0.0);
    }
    out.w = min(out.w, 1.0);
    return out;
}

// How long a pattern is carried along the flow before it is sent back to
// where it started, in seconds. Longer carries it further before a reset but
// stretches it more where the flow changes.
const LIQUID_FLOW_PERIOD: f32 = 0.8;

// The period for patterns where the flow changes too sharply for the usual
// one: carried a shorter way before each reset, they
// follow a flow that changes four times as sharply before they fold, and
// change faster, as broken water does.
const LIQUID_QUICK_PERIOD: f32 = 0.2;

// The two phases of a pattern carried along the flow for `period` seconds:
// how far each has been carried, in seconds of flow (xy), and the weight of
// the first (z). Each copy is pushed along the flow for one period and then
// sent back, half a period apart from the other, and the two are
// cross-faded so neither reset shows: a copy's weight is zero at its reset.
fn liquid_flow_phases(t: f32, period: f32) -> vec3<f32> {
    let first = fract(t / period);
    let second = fract(first + 0.5);
    return vec3<f32>(first * period, second * period, 1.0 - abs(2.0 * first - 1.0));
}

// The fine ripples at world `xy`, carried along `flow` for `period` seconds
// at a time. Where there is no flow this is `liquid_detail` itself.
fn liquid_flowing_detail(xy: vec2<f32>, flow: vec2<f32>, period: f32, t: f32, footprint: f32) -> vec3<f32> {
    if dot(flow, flow) < 1.0e-8 {
        return liquid_detail(xy, t, footprint);
    }
    let phases = liquid_flow_phases(t, period);
    let wa = phases.z;
    let wb = 1.0 - wa;
    let a = liquid_detail(xy - flow * phases.x, t, footprint);
    let b = liquid_detail(xy - flow * phases.y + vec2<f32>(17.3, 9.1), t, footprint);
    // Two unrelated patterns averaged are flatter than either; scale back so
    // the ripples keep their strength through the cross-fade.
    let keep = 1.0 / sqrt(wa * wa + wb * wb);
    return vec3<f32>((a.xy * wa + b.xy * wb) * keep, a.z * wa + b.z * wb);
}

// How much of a pattern rides the flow where it changes by `shear` per
// second: the share carried for the usual period (x) and for the quick one
// (y); the rest churns along the smoothed flow. Where the flow changes
// sharply, a pattern carried along it is squeezed
// until it folds over itself, which shows as a thin bright line along the
// fold. A pattern carried for a period folds where the shear is one over the
// period, so each blend is over by under three quarters of that: first into
// the quick carry, which follows the flow's real speed, then, where it
// turns sharpest, into the churn. Blending patterns never folds, where
// carrying one less far would: the change in how far it is carried folds it
// just the same.
fn liquid_carried(shear: f32) -> vec2<f32> {
    let usual = 1.0 - smoothstep(0.25, 0.7, shear * LIQUID_FLOW_PERIOD);
    let quick = 1.0 - smoothstep(0.25, 0.7, shear * LIQUID_QUICK_PERIOD);
    return vec2<f32>(usual, (1.0 - usual) * quick);
}

// How fast the two copies of a churning pattern slide past each other, in
// world units per second. Each moves the same way everywhere, so neither
// folds however sharply the flow turns, and their sum changes shape without
// going anywhere, as broken water does.
const LIQUID_CHURN_A: vec2<f32> = vec2<f32>(0.3, 0.12);
const LIQUID_CHURN_B: vec2<f32> = vec2<f32>(-0.2, -0.26);

// The fine ripples at world `xy`, churning as they drift along `drift`: the
// two copies carried along it as `liquid_flowing_detail` carries its own,
// each also sliding its own way.
fn liquid_churning_detail(xy: vec2<f32>, drift: vec2<f32>, t: f32, footprint: f32) -> vec3<f32> {
    let phases = liquid_flow_phases(t, LIQUID_FLOW_PERIOD);
    let wa = phases.z;
    let wb = 1.0 - wa;
    let a = liquid_detail(xy - drift * phases.x - LIQUID_CHURN_A * t + vec2<f32>(31.7, 12.9), t, footprint);
    let b = liquid_detail(xy - drift * phases.y - LIQUID_CHURN_B * t + vec2<f32>(-8.3, 21.1), t, footprint);
    let keep = 1.0 / sqrt(wa * wa + wb * wb);
    return vec3<f32>((a.xy * wa + b.xy * wb) * keep, a.z * wa + b.z * wb);
}

// The fine ripples at world `xy`: carried along `flow` for the usual and the
// quick periods in the shares `carried` gives (see `liquid_carried`), the
// rest churning as they drift along `drift`, the flow smoothed.
fn liquid_carried_detail(xy: vec2<f32>, flow: vec2<f32>, drift: vec2<f32>, carried: vec2<f32>, t: f32, footprint: f32) -> vec3<f32> {
    if carried.x >= 1.0 {
        return liquid_flowing_detail(xy, flow, LIQUID_FLOW_PERIOD, t, footprint);
    }
    let w = vec3<f32>(carried, max(1.0 - carried.x - carried.y, 0.0));
    var out = vec3<f32>(0.0);
    if w.x > 0.0 {
        out += w.x * liquid_flowing_detail(xy, flow, LIQUID_FLOW_PERIOD, t, footprint);
    }
    if w.y > 0.0 {
        out += w.y * liquid_flowing_detail(xy + vec2<f32>(-23.1, 5.7), flow, LIQUID_QUICK_PERIOD, t, footprint);
    }
    if w.z > 0.0 {
        out += w.z * liquid_churning_detail(xy, drift, t, footprint);
    }
    // Unrelated patterns blended are flatter than any one of them; scale the
    // slopes back so the ripples keep their strength through the blend.
    let keep = 1.0 / sqrt(dot(w, w));
    return vec3<f32>(out.xy * keep, out.z);
}

// Foam's pattern at `p`: the overall pattern (x) and its finest layer (y).
fn liquid_foam_pattern(p: vec2<f32>) -> vec2<f32> {
    let fine = liquid_noise(p * 5.3 + vec2<f32>(3.1, 7.7)) * 0.6
        + liquid_noise(p * 13.0 + vec2<f32>(1.3, 2.9)) * 0.4;
    return vec2<f32>(liquid_noise(p * 1.7) * 0.55 + fine * 0.45, fine);
}

// The foam pattern at world `xy`, drifting with the ripples and along
// `drift`, the flow smoothed, and churning as it goes, as foam does where
// the water breaks.
fn liquid_churning_foam(xy: vec2<f32>, drift: vec2<f32>, t: f32) -> vec2<f32> {
    let still = xy - liquid.detail.zw * (t * 0.5);
    let phases = liquid_flow_phases(t, LIQUID_FLOW_PERIOD);
    let a = liquid_foam_pattern(still - drift * phases.x - LIQUID_CHURN_A * t);
    let b = liquid_foam_pattern(still - drift * phases.y - LIQUID_CHURN_B * t + vec2<f32>(5.9, 2.3));
    // Two patterns blended are flatter than either; spread back out about
    // the middle so the foam keeps its patches.
    let wa = phases.z;
    let keep = 1.0 / sqrt(wa * wa + (1.0 - wa) * (1.0 - wa));
    return vec2<f32>(0.5) + (mix(b, a, wa) - vec2<f32>(0.5)) * keep;
}

// The foam pattern at world `xy`, drifting with the ripples where the liquid
// is still and carried along `flow` for `period` seconds at a time where it
// flows, drawn out along the flow as fast water draws foam into streaks.
fn liquid_flowing_foam(xy: vec2<f32>, flow: vec2<f32>, period: f32, t: f32) -> vec2<f32> {
    let still = xy - liquid.detail.zw * (t * 0.5);
    let speed = length(flow);
    if speed < 1.0e-4 {
        return liquid_foam_pattern(still);
    }
    let along = flow / speed;
    let across = vec2<f32>(-along.y, along.x);
    // Drawn out the further the period carries it: where the quick period
    // is used, the flow turns too sharply for streaks along it
    // to read as anything but hairs.
    let stretch = 1.0 + min(speed, 3.0) * smoothstep(LIQUID_QUICK_PERIOD, LIQUID_FLOW_PERIOD, period);
    let phases = liquid_flow_phases(t, period);
    let pa = still - flow * phases.x;
    let pb = still - flow * phases.y + vec2<f32>(5.9, 2.3);
    let a = liquid_foam_pattern(along * (dot(pa, along) / stretch) + across * dot(pa, across));
    let b = liquid_foam_pattern(along * (dot(pb, along) / stretch) + across * dot(pb, across));
    return mix(b, a, phases.z);
}
