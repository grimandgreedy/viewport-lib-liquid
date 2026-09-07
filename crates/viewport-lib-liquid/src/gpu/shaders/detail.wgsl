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
