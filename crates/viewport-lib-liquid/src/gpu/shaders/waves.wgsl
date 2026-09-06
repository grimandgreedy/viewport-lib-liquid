// The wave sum: the GPU side of `WaveSet`. Keep the two in step.

struct LiquidWave {
    // Unit direction of travel, wavenumber (radians per world unit), amplitude.
    dir_k_amp: vec4<f32>,
    // Speed in world units per second, steepness; the rest is padding.
    speed_steepness: vec4<f32>,
};

// The waves summed at one rest position.
struct LiquidWaveSum {
    // Horizontal offset of the surface point from its rest position.
    offset: vec2<f32>,
    // Height above the rest level.
    height: f32,
    // Rise of the surface per unit of rest position along X and Y.
    slope: vec2<f32>,
    // How much the waves squeeze the surface horizontally: XX, XY, YY.
    squeeze: vec3<f32>,
};

// Add one wave at rest position `xy` and time `t` to `sum`.
fn liquid_wave_add(sum: ptr<function, LiquidWaveSum>, w: LiquidWave, xy: vec2<f32>, t: f32) {
    let dir = w.dir_k_amp.xy;
    let k = w.dir_k_amp.z;
    let amp = w.dir_k_amp.w;
    let steepness = w.speed_steepness.y;
    let phase = k * (dot(dir, xy) - w.speed_steepness.x * t);
    let s = sin(phase);
    let c = cos(phase);
    (*sum).offset += dir * (steepness / k * c);
    (*sum).height += amp * s;
    (*sum).slope += dir * (amp * k * c);
    (*sum).squeeze += vec3<f32>(dir.x * dir.x, dir.x * dir.y, dir.y * dir.y) * (steepness * s);
}

// Unit normal of the surface the sum describes, with `extra` slope added (the
// fine ripples).
fn liquid_wave_normal(sum: LiquidWaveSum, extra: vec2<f32>) -> vec3<f32> {
    let slope = sum.slope + extra;
    let along_x = vec3<f32>(1.0 - sum.squeeze.x, -sum.squeeze.y, slope.x);
    let along_y = vec3<f32>(-sum.squeeze.y, 1.0 - sum.squeeze.z, slope.y);
    return normalize(cross(along_x, along_y));
}
