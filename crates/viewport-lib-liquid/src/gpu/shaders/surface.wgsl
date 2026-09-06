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
    // Absorption per world unit.
    absorption: vec4<f32>,
    scatter: vec4<f32>,
    // Foam colour.
    foam: vec4<f32>,
    waves: array<LiquidWave, LIQUID_MAX_WAVES>,
};

@group(1) @binding(0) var<uniform> liquid: Liquid;
struct VertexOutput {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_rel: vec3<f32>,
    @location(1) world_xy: vec2<f32>,
};

// Height (x) and slope (yz) of the whole surface at world `xy`, about the rest
// level.
fn liquid_surface(xy: vec2<f32>) -> vec3<f32> {
    let t = liquid.centre_rel.w;
    let count = min(u32(liquid.centre_abs.z), LIQUID_MAX_WAVES);
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < count; i = i + 1u) {
        sum = sum + liquid_wave_term(liquid.waves[i], xy, t);
    }
    return sum;
}

@vertex
fn vs_main(@location(0) local: vec2<f32>) -> VertexOutput {
    let offset = local * liquid.half_extent.xy;
    let world_xy = liquid.centre_abs.xy + offset;
    let s = liquid_surface(world_xy);
    let rel = vec3<f32>(liquid.centre_rel.xy + offset, liquid.centre_rel.z + s.x);
    var out: VertexOutput;
    out.clip = camera.view_proj * vec4<f32>(rel, 1.0);
    out.world_rel = rel;
    out.world_xy = world_xy;
    return out;
}
