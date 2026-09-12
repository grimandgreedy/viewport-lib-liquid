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
