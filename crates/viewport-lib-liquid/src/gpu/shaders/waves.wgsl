// One travelling wave's contribution to the surface: the GPU side of
// `WaveSet::surface_at`. Keep the two in step.

struct LiquidWave {
    // Unit direction of travel, wavenumber (radians per world unit), amplitude.
    dir_k_amp: vec4<f32>,
    // Speed in world units per second; the rest is padding.
    speed: vec4<f32>,
};

// Height (x) and slope along X and Y (yz) one wave adds at `xy` at time `t`.
fn liquid_wave_term(w: LiquidWave, xy: vec2<f32>, t: f32) -> vec3<f32> {
    let dir = w.dir_k_amp.xy;
    let k = w.dir_k_amp.z;
    let amp = w.dir_k_amp.w;
    let phase = k * (dot(dir, xy) - w.speed.x * t);
    return vec3<f32>(amp * sin(phase), dir * (amp * k * cos(phase)));
}
