// The surface's geometry: the item's uniform, the wave sum over it, and the
// vertex stage both passes share.

const LIQUID_MAX_WAVES: u32 = 8u;

struct Liquid {
    // Where the vertices are placed from (a patch's centre at its rest level),
    // relative to the world origin; w is the time.
    centre_rel: vec4<f32>,
    // The same place in world XY, for the wave phase; z is the wave count.
    centre_abs: vec4<f32>,
    // Scale on vertex XY (a patch's half size); z is the flow speed white
    // water forms at, w the horizon shade.
    half_extent: vec4<f32>,
    // Roughness, refraction, shore softness, foam depth.
    params: vec4<f32>,
    // Absorption per world unit; w is the scene reflection strength.
    absorption: vec4<f32>,
    // Scatter colour; w is the caustics' strength.
    scatter: vec4<f32>,
    // Foam colour; w is the size of the cover's pieces.
    foam: vec4<f32>,
    // Fine detail scale, strength, drift along X and Y.
    detail: vec4<f32>,
    // Emission; w is the bubble rate.
    emission: vec4<f32>,
    // Cover colour; w is its coverage.
    cover: vec4<f32>,
    // Cover scale, cover roughness, bubble size, cover breakup.
    cover_params: vec4<f32>,
    // The ripple field: world XY of its first cell's centre, cell size and
    // cells a side; no cells when there is none.
    ripples: vec4<f32>,
    // Relief scale and strength; z is how much of a track shows as froth.
    relief: vec4<f32>,
    // A film's coverage, thickness in micrometres and patch size; w is the
    // reflectance looking straight down.
    film: vec4<f32>,
    waves: array<LiquidWave, LIQUID_MAX_WAVES>,
};

@group(1) @binding(0) var<uniform> liquid: Liquid;
// Height, track and slope along X and Y of each cell of the ripple field.
@group(1) @binding(1) var liquid_ripple_map: texture_2d<f32>;
@group(1) @binding(2) var liquid_ripple_sampler: sampler;

// Cells along each edge the ripple field fades out over. Keep in step with
// the CPU sample.
const LIQUID_RIPPLE_FADE: f32 = 14.0;

struct LiquidRipple {
    height: f32,
    // How freshly something has moved through here, from 0 to 1.
    track: f32,
    // Rise per world unit along X and Y.
    slope: vec2<f32>,
};

// The ripples at world `xy`, faded out towards the field's edges.
fn liquid_ripple(xy: vec2<f32>) -> LiquidRipple {
    var out: LiquidRipple;
    let cells = liquid.ripples.w;
    if cells < 1.0 {
        return out;
    }
    let g = (xy - liquid.ripples.xy) / liquid.ripples.z;
    let last = cells - 1.0;
    let edge = min(min(g.x, g.y), min(last - g.x, last - g.y));
    let fade = smoothstep(0.0, LIQUID_RIPPLE_FADE, edge);
    if fade <= 0.0 {
        return out;
    }
    let t = textureSampleLevel(liquid_ripple_map, liquid_ripple_sampler, (g + 0.5) / cells, 0.0) * fade;
    out.height = t.x;
    out.track = t.y;
    out.slope = t.zw;
    return out;
}

struct VertexOutput {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_rel: vec3<f32>,
    // Where the surface point drawn here is in world XY with the surface
    // unrolled flat: its rest position wherever the surface is level. The
    // surface's patterns are laid out over it.
    @location(1) world_xy: vec2<f32>,
    // The flow velocity here, in world units per second.
    @location(2) flow: vec2<f32>,
    // How sharply the flow changes here, per second.
    @location(3) shear: f32,
    // The surface's own normal, before waves and ripples.
    @location(4) normal: vec3<f32>,
    // The flow smoothed, for drifting broken water along.
    @location(5) drift: vec2<f32>,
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

// How disturbed the surface is: the summed slope of its waves and ripples.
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
fn vs_main(
    @location(0) local: vec3<f32>,
    @location(1) flow: vec2<f32>,
    @location(2) shear: f32,
    @location(3) pattern: vec2<f32>,
    @location(4) normal: vec3<f32>,
    @location(5) drift: vec2<f32>,
) -> VertexOutput {
    var out: VertexOutput;
    let offset = local.xy * liquid.half_extent.xy;
    let world_xy = liquid.centre_abs.xy + pattern * liquid.half_extent.xy;
    let s = liquid_surface(world_xy, 0.0);
    let ripple = liquid_ripple(world_xy);
    let rel = vec3<f32>(liquid.centre_rel.xy + offset + s.offset, liquid.centre_rel.z + local.z)
        + normal * (s.height + ripple.height);
    out.clip = camera.view_proj * vec4<f32>(rel, 1.0);
    out.world_rel = rel;
    out.world_xy = world_xy;
    out.flow = flow;
    out.shear = shear;
    out.normal = normal;
    out.drift = drift;
    return out;
}
