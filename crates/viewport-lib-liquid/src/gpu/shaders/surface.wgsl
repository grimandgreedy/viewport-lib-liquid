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
    // Relief scale and strength; z is how much of a track shows as froth;
    // w is how hard it is raining, from 0 to 1.
    relief: vec4<f32>,
    // A height field: world XY of its first cell's centre, cell size, and
    // one when there is one. A sea: each cascade's tile size, and two.
    field: vec4<f32>,
    // A sea's mean square slope in each cascade.
    ocean: vec4<f32>,
    // A film's coverage, thickness in micrometres and patch size; w is the
    // reflectance looking straight down.
    film: vec4<f32>,
    // The ground under a sea: world XY of its first cell's centre, cell
    // size, and one when there is one.
    bed: vec4<f32>,
    // A sea's significant wave height, peak period and rest level in world z.
    coast: vec4<f32>,
    waves: array<LiquidWave, LIQUID_MAX_WAVES>,
};

@group(1) @binding(0) var<uniform> liquid: Liquid;
// Height, track and slope along X and Y of each cell of the ripple field.
@group(1) @binding(1) var liquid_ripple_map: texture_2d<f32>;
@group(1) @binding(2) var liquid_ripple_sampler: sampler;
// A height field's cells, row by row: height and slope along X and Y, then
// the same cells' flow and shear. Or a sea's cascades, one above another.
@group(1) @binding(3) var liquid_field_map: texture_2d<f32>;
// The ground under a sea, as a height field's cells.
@group(1) @binding(4) var liquid_bed_map: texture_2d<f32>;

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

struct LiquidField {
    height: f32,
    slope: vec2<f32>,
    flow: vec2<f32>,
    shear: f32,
};

// The height field at world `xy`, blended between its cells, and held at
// its edge beyond them; all zero when the item has none.
fn liquid_field(xy: vec2<f32>) -> LiquidField {
    var out: LiquidField;
    if liquid.field.w < 0.5 || liquid.field.w > 1.5 {
        return out;
    }
    let size = vec2<i32>(textureDimensions(liquid_field_map));
    let cols = size.x / 2;
    let last = vec2<f32>(f32(cols - 1), f32(size.y - 1));
    let g = clamp((xy - liquid.field.xy) / liquid.field.z, vec2<f32>(0.0), last);
    let c = min(vec2<i32>(floor(g)), vec2<i32>(cols - 2, size.y - 2));
    let f = g - vec2<f32>(c);
    let a = mix(textureLoad(liquid_field_map, c, 0), textureLoad(liquid_field_map, c + vec2<i32>(1, 0), 0), f.x);
    let b = mix(textureLoad(liquid_field_map, c + vec2<i32>(0, 1), 0), textureLoad(liquid_field_map, c + vec2<i32>(1, 1), 0), f.x);
    let cell = mix(a, b, f.y);
    let cf = c + vec2<i32>(cols, 0);
    let fa = mix(textureLoad(liquid_field_map, cf, 0), textureLoad(liquid_field_map, cf + vec2<i32>(1, 0), 0), f.x);
    let fb = mix(textureLoad(liquid_field_map, cf + vec2<i32>(0, 1), 0), textureLoad(liquid_field_map, cf + vec2<i32>(1, 1), 0), f.x);
    let moving = mix(fa, fb, f.y);
    out.height = cell.x;
    out.slope = cell.yz;
    out.flow = moving.xy;
    out.shear = moving.z;
    return out;
}

// Cells along each side of a sea cascade's grid, and how much wider each of
// the rings a sea is drawn on is than the one inside it. Keep in step with
// the CPU.
const LIQUID_OCEAN_CELLS: i32 = 64;
const LIQUID_RING_GROWTH: f32 = 1.0327249;

struct LiquidOcean {
    // How far the surface has moved from its rest point.
    offset: vec3<f32>,
    // Rise per world unit along X and Y.
    slope: vec2<f32>,
    // How much the surface is squeezed together, where waves break.
    squeeze: f32,
    // The slope variance of waves too fine for the pixel.
    lost: f32,
};

// One texel of cascade `c` of the sea, at cell `p` (wrapped round), from its
// displacement half (0) or its slope half (1).
fn liquid_ocean_texel(c: i32, p: vec2<i32>, half: i32) -> vec4<f32> {
    let n = LIQUID_OCEAN_CELLS;
    let w = ((p % n) + n) % n;
    return textureLoad(liquid_field_map, vec2<i32>(w.x + half * n, c * n + w.y), 0);
}

// The sea at rest point `xy`, its cascades blended between cells, with those
// too fine for `footprint` world units left out and counted as lost slope;
// all zero when the item is not a sea.
fn liquid_ocean(xy: vec2<f32>, footprint: f32) -> LiquidOcean {
    var out: LiquidOcean;
    if liquid.field.w < 1.5 {
        return out;
    }
    var stretch = vec3<f32>(0.0);
    for (var c = 0; c < 3; c = c + 1) {
        let tile = liquid.field[c];
        let n = f32(LIQUID_OCEAN_CELLS);
        // The finest waves a cascade holds are two cells long.
        let keep = liquid_detail_kept(4.0 * tile / n, footprint);
        out.lost += (1.0 - keep) * liquid.ocean[c];
        if keep <= 0.0 {
            continue;
        }
        let g = xy / tile * n;
        let base = floor(g);
        let f = g - base;
        let p = vec2<i32>(base);
        let d = mix(
            mix(liquid_ocean_texel(c, p, 0), liquid_ocean_texel(c, p + vec2<i32>(1, 0), 0), f.x),
            mix(liquid_ocean_texel(c, p + vec2<i32>(0, 1), 0), liquid_ocean_texel(c, p + vec2<i32>(1, 1), 0), f.x),
            f.y,
        );
        let s = mix(
            mix(liquid_ocean_texel(c, p, 1), liquid_ocean_texel(c, p + vec2<i32>(1, 0), 1), f.x),
            mix(liquid_ocean_texel(c, p + vec2<i32>(0, 1), 1), liquid_ocean_texel(c, p + vec2<i32>(1, 1), 1), f.x),
            f.y,
        );
        out.offset += d.xyz * keep;
        out.slope += s.xy * keep;
        stretch += vec3<f32>(s.z, s.w, d.w) * keep;
    }
    let jacobian = (1.0 + stretch.x) * (1.0 + stretch.y) - stretch.z * stretch.z;
    out.squeeze = clamp(1.0 - jacobian, 0.0, 1.0);
    return out;
}

// The ground under a sea at world `xy`, in world z (x), one where the item
// has ground there (y), and how high water must stand to reach it from the
// open sea (z).
fn liquid_bed(xy: vec2<f32>) -> vec3<f32> {
    if liquid.bed.w < 0.5 {
        return vec3<f32>(0.0);
    }
    let size = vec2<i32>(textureDimensions(liquid_bed_map));
    let cols = size.x / 2;
    let last = vec2<f32>(f32(cols - 1), f32(size.y - 1));
    let g = (xy - liquid.bed.xy) / liquid.bed.z;
    if any(g < vec2<f32>(0.0)) || any(g > last) {
        return vec3<f32>(0.0);
    }
    let c = min(vec2<i32>(floor(g)), vec2<i32>(cols - 2, size.y - 2));
    let f = g - vec2<f32>(c);
    let a = mix(textureLoad(liquid_bed_map, c, 0).xw, textureLoad(liquid_bed_map, c + vec2<i32>(1, 0), 0).xw, f.x);
    let b = mix(textureLoad(liquid_bed_map, c + vec2<i32>(0, 1), 0).xw, textureLoad(liquid_bed_map, c + vec2<i32>(1, 1), 0).xw, f.x);
    let m = mix(a, b, f.y);
    return vec3<f32>(m.x, 1.0, m.y);
}

// The coast's sums: keep in step with the CPU's.
const LIQUID_RUNUP: f32 = 0.35;
const LIQUID_SHEET_SHARE: f32 = 0.12;
const LIQUID_SHEET_MOST: f32 = 0.15;
const LIQUID_FILM: f32 = 0.004;
// How far past the swash's reach, in height, the surface still lies on the
// ground for the pixels to cut.
const LIQUID_REACH_MARGIN: f32 = 0.4;

// How high above the sea's rest level the swash has run at world `xy`.
fn liquid_swash(xy: vec2<f32>, t: f32) -> f32 {
    let height = liquid.coast.x;
    let period = max(liquid.coast.y, 0.5);
    let p = t / period + liquid_along(xy);
    let f = p - floor(p);
    let surge = smoothstep(0.0, 0.25, f) * (1.0 - smoothstep(0.25, 1.0, f));
    return LIQUID_RUNUP * height * surge;
}

// Where world `xy` along the shore is in the waves' arrival.
fn liquid_along(xy: vec2<f32>) -> f32 {
    return 0.35 * sin(0.045 * xy.x + 0.7) + 0.2 * sin(0.031 * xy.y - 0.011 * xy.x)
        + 0.06 * sin(0.23 * xy.x + 0.17 * xy.y) + 0.04 * sin(0.37 * xy.x - 0.29 * xy.y + 1.1);
}

// The breaking waves' phase at `xy` over `depth`: crests lie along lines of
// equal depth and run in to the shore each period.
fn liquid_breaker_phase(xy: vec2<f32>, t: f32, depth: f32) -> f32 {
    let height = max(liquid.coast.x, 0.05);
    return t / max(liquid.coast.y, 0.5) + depth / (0.45 * height + 0.05) + liquid_along(xy);
}

// How far the breaking waves lift the surface at `xy` over `depth`: a bore
// with a steep face ahead of its crest and a long back, breaking in sections.
fn liquid_breaker(xy: vec2<f32>, t: f32, depth: f32) -> f32 {
    if depth <= 0.0 {
        return 0.0;
    }
    let height = max(liquid.coast.x, 0.05);
    let zone = smoothstep(1.6 * height, 1.0 * height, depth);
    let sections = 0.7 + 0.3 * sin(0.11 * xy.x + 1.3) * cos(0.07 * xy.x - 0.05 * xy.y);
    let size = min(0.6 * depth, 0.5 * height) * zone * sections;
    let p = liquid_breaker_phase(xy, t, depth);
    let f = p - floor(p);
    var shape = 1.0 - smoothstep(0.0, 0.88, f);
    if f > 0.88 {
        shape = smoothstep(0.88, 1.0, f);
    }
    return size * (shape - 0.3);
}

// The slope the breaking waves give the surface at `xy`, across a few
// tenths of a metre; zero away from the ground.
fn liquid_breaker_slope(xy: vec2<f32>, t: f32) -> vec2<f32> {
    let e = 0.15;
    let level = liquid.coast.z;
    let a = liquid_bed(xy + vec2<f32>(e, 0.0));
    let b = liquid_bed(xy - vec2<f32>(e, 0.0));
    let c = liquid_bed(xy + vec2<f32>(0.0, e));
    let d = liquid_bed(xy - vec2<f32>(0.0, e));
    if a.y * b.y * c.y * d.y < 0.5 {
        return vec2<f32>(0.0);
    }
    let dx = liquid_breaker(xy + vec2<f32>(e, 0.0), t, level - a.x) - liquid_breaker(xy - vec2<f32>(e, 0.0), t, level - b.x);
    let dy = liquid_breaker(xy + vec2<f32>(0.0, e), t, level - c.x) - liquid_breaker(xy - vec2<f32>(0.0, e), t, level - d.x);
    return vec2<f32>(dx, dy) / (2.0 * e);
}

// How much of its waves a sea keeps over `depth` of water.
fn liquid_shoaling(depth: f32) -> f32 {
    return smoothstep(0.0, 1.5 * max(liquid.coast.x, 0.05), depth);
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
    if liquid.field.w > 1.5 {
        slope += sqrt(liquid.ocean.x + liquid.ocean.y + liquid.ocean.z);
    }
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
    if liquid.field.w > 1.5 {
        // A sea's rings are about the eye. Each cascade is left out where
        // the rings are too far apart to hold it, so the far sea does not
        // shimmer as the eye moves; the pixels draw its slope there.
        let rest_rel = camera.eye_pos.xy + local.xy;
        let world_xy = liquid.centre_abs.xy + rest_rel - liquid.centre_rel.xy;
        let spacing = max(length(local.xy), 0.2) * (LIQUID_RING_GROWTH - 1.0);
        let ocean = liquid_ocean(world_xy, spacing);
        let s = liquid_surface(world_xy, 0.0);
        // Near the shore the waves shrink, and the swash runs up the beach as
        // a thin sheet over them; ground it has not reached stays dry, the
        // surface held under it.
        let bed = liquid_bed(world_xy);
        let level = liquid.coast.z;
        let keep = select(1.0, liquid_shoaling(level - bed.x), bed.y > 0.5);
        var z = liquid.centre_rel.z + s.height + ocean.offset.z * keep;
        if bed.y > 0.5 {
            // Where the rings are too far apart for a breaker's face, it is
            // left to the pixels' shading rather than drawn as a jagged edge.
            let held = 1.0 - smoothstep(0.3, 0.9, spacing);
            z += liquid_breaker(world_xy, liquid.centre_rel.w, level - bed.x) * held;
        }
        if bed.y > 0.5 {
            let to_rel = liquid.centre_rel.z - level;
            let wash = level + liquid_swash(world_xy, liquid.centre_rel.w);
            if bed.z < wash {
                z = max(z, bed.x + min(LIQUID_SHEET_SHARE * (wash - bed.z), LIQUID_SHEET_MOST) + LIQUID_FILM + to_rel);
            } else if bed.z < wash + LIQUID_REACH_MARGIN {
                // Just past the swash's reach, the surface lies on the ground
                // so the pixels can draw its edge where it falls between
                // corners, rather than along the mesh.
                z = bed.x + LIQUID_FILM + to_rel;
            } else {
                z = bed.x - 0.2 + to_rel;
            }
        }
        let rel = vec3<f32>(rest_rel + s.offset + ocean.offset.xy * keep, z);
        out.clip = camera.view_proj * vec4<f32>(rel, 1.0);
        out.world_rel = rel;
        out.world_xy = world_xy;
        out.normal = vec3<f32>(0.0, 0.0, 1.0);
        return out;
    }
    let offset = local.xy * liquid.half_extent.xy;
    let world_xy = liquid.centre_abs.xy + pattern * liquid.half_extent.xy;
    let s = liquid_surface(world_xy, 0.0);
    let ripple = liquid_ripple(world_xy);
    let field = liquid_field(world_xy);
    let rel = vec3<f32>(liquid.centre_rel.xy + offset + s.offset, liquid.centre_rel.z + local.z + field.height)
        + normal * (s.height + ripple.height);
    out.clip = camera.view_proj * vec4<f32>(rel, 1.0);
    out.world_rel = rel;
    out.world_xy = world_xy;
    // A field brings its own flow, added to the vertices'.
    out.flow = flow + field.flow;
    out.shear = shear + field.shear;
    out.normal = normal;
    out.drift = drift;
    return out;
}
