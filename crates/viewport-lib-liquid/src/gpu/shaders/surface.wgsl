// The surface's geometry: the item's uniform, the wave sum over it, and the
// vertex stage both passes share.

const LIQUID_MAX_WAVES: u32 = 8u;

struct Liquid {
    // Where the vertices are placed from (a patch's centre at its rest level),
    // relative to the world origin; w is the time.
    centre_rel: vec4<f32>,
    // The same place in world XY, for the wave phase; z is the wave count.
    centre_abs: vec4<f32>,
    // Scale on vertex XY (a patch's half size).
    half_extent: vec4<f32>,
    // Roughness, refraction, shore softness, foam depth.
    params: vec4<f32>,
    // Absorption per world unit; w is the scene reflection strength.
    absorption: vec4<f32>,
    // Scatter colour; w is the caustics' strength.
    scatter: vec4<f32>,
    // Foam colour.
    foam: vec4<f32>,
    // Fine detail scale, strength, drift along X and Y.
    detail: vec4<f32>,
    waves: array<LiquidWave, LIQUID_MAX_WAVES>,
};

@group(1) @binding(0) var<uniform> liquid: Liquid;
struct VertexOutput {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_rel: vec3<f32>,
    // The rest position in world XY of the surface point drawn here.
    @location(1) world_xy: vec2<f32>,
};

// The waves summed at world rest position `xy`, with those too fine for a
// pixel covering `footprint` world units left out of the shape.
fn liquid_surface(xy: vec2<f32>, footprint: f32) -> LiquidWaveSum {
    let t = liquid.centre_rel.w;
    let count = min(u32(liquid.centre_abs.z), LIQUID_MAX_WAVES);
    var sum: LiquidWaveSum;
    for (var i = 0u; i < count; i = i + 1u) {
        liquid_wave_add(&sum, liquid.waves[i], xy, t, footprint);
    }
    return sum;
}

// How disturbed the surface is: the summed slope of its waves.
// Still water has neither foam nor caustics.
fn liquid_agitation() -> f32 {
    let count = min(u32(liquid.centre_abs.z), LIQUID_MAX_WAVES);
    var slope = liquid.detail.y;
    for (var i = 0u; i < count; i = i + 1u) {
        slope += liquid.waves[i].dir_k_amp.z * liquid.waves[i].dir_k_amp.w;
    }
    return slope;
}

@vertex
fn vs_main(@location(0) local: vec2<f32>) -> VertexOutput {
    let offset = local * liquid.half_extent.xy;
    let world_xy = liquid.centre_abs.xy + offset;
    let s = liquid_surface(world_xy, 0.0);
    let rel = vec3<f32>(
        liquid.centre_rel.xy + offset + s.offset,
        liquid.centre_rel.z + s.height,
    );
    var out: VertexOutput;
    out.clip = camera.view_proj * vec4<f32>(rel, 1.0);
    out.world_rel = rel;
    out.world_xy = world_xy;
    return out;
}
