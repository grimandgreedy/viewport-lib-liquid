// Shading the surface: what is seen through it, what it reflects, and the
// foam and soft edge where it meets the shore.

// Lit by the scene as a matte surface facing `n`: how the scattering inside
// the liquid, and the foam and cover on it, are lit.
fn liquid_matte(world: vec3<f32>, n: vec3<f32>, v: vec3<f32>, albedo: vec3<f32>, roughness: f32) -> vec3<f32> {
    var inp: PbrInputs;
    inp.world_pos = world;
    inp.world_n = n;
    inp.view_dir = v;
    inp.albedo = albedo;
    inp.metallic = 0.0;
    inp.roughness = roughness;
    inp.ao = 1.0;
    inp.emissive = vec3<f32>(0.0);
    return viewport_pbr_shade(inp);
}

// What the surface reflects, for water's Fresnel factor `fresnel`: the
// scene's lights, then what is on screen along the reflected ray where it
// finds something, and the environment where it does not. The scene is looked
// for along the reflection off `n_scene`, a smoother normal than `n`: the
// finest ripples would turn each pixel's ray on and off the things it finds,
// leaving a speckle no pixel is small enough to average out.
fn liquid_reflection(
    world: vec3<f32>,
    n: vec3<f32>,
    n_scene: vec3<f32>,
    v: vec3<f32>,
    roughness: f32,
    fresnel: f32,
) -> vec3<f32> {
    var inp: PbrInputs;
    inp.world_pos = world;
    inp.world_n = n;
    inp.view_dir = v;
    inp.albedo = vec3<f32>(0.0);
    inp.metallic = 0.0;
    inp.roughness = roughness;
    inp.ao = 1.0;
    inp.emissive = vec3<f32>(0.0);
    var lit = viewport_pbr_shade(inp);
    // The lights' glint as the helper gives it is for a surface reflecting
    // 0.04 straight on; a liquid metal reflects many times that.
    lit *= max(liquid.film.w / 0.04, 1.0);

    // With no albedo, all the helper adds besides the lights is the
    // environment's reflection; take it back out to choose what is reflected
    // instead. The arguments match the helper's own.
    var environment = vec3<f32>(0.0);
    if lights.ibl_enabled != 0u {
        let r_aa = viewport_specular_aa_roughness(n, max(roughness, 0.04));
        let zero = vec3<f32>(0.0);
        lit -= viewport_ibl_ambient(n, v, zero, 0.0, r_aa, vec3<f32>(0.04), 1.0);
        // A ray reflected below the horizon would meet the water again, not
        // the ground of the environment map: keep it just above.
        var r = reflect(-v, n);
        let rise = r.z;
        r = normalize(vec3<f32>(r.xy, max(r.z, 0.03)));
        let n_env = normalize(v + r);
        environment = viewport_ibl_ambient(n_env, v, zero, 0.0, r_aa, vec3<f32>(liquid.film.w), 1.0);
        // The environment is open sky down to the horizon, where a real one
        // has banks, trees and hills. Darken what is reflected from just above
        // the horizon, where those would stand, by the horizon shade.
        let blocked = liquid.half_extent.w * (1.0 - smoothstep(0.0, 0.14, rise));
        environment *= 1.0 - blocked;
    }

    let strength = liquid.absorption.w;
    if strength > 0.0 {
        let r = reflect(-v, n_scene);
        // Rough water blurs reflections out; the environment's prefiltered
        // reflection stands in for them. A ray skimming the surface finds
        // whatever it happens to graze, so it fades out too.
        let sharp = (1.0 - smoothstep(0.25, 0.5, roughness)) * smoothstep(0.02, 0.08, r.z);
        if sharp > 0.0 {
            let scene = liquid_scene_reflection(world, r);
            let w = scene.a * sharp * strength;
            environment = mix(environment, scene.rgb * fresnel, w);
        }
    }
    return lit + environment;
}

// A film on the surface at world `xy`: how much of it lies here (x), its
// thickness in micrometres (y), and how much of its banding a pixel covering
// `footprint` still sees (z). It drifts slowly; within a patch the thickness
// swirls, so the colours band. A thick film's bands are close together, and
// where a pixel spans several they average out.
fn liquid_film(xy: vec2<f32>, t: f32, footprint: f32) -> vec3<f32> {
    let coverage = liquid.film.x;
    if coverage <= 0.0 {
        return vec3<f32>(0.0);
    }
    let scale = liquid.film.z;
    let p = (xy + vec2<f32>(0.03, 0.02) * t) / scale;
    let lies = smoothstep(1.0 - coverage - 0.08, 1.0 - coverage + 0.08, liquid_noise(p));
    let swirl = liquid_noise(p * 3.1 + vec2<f32>(liquid_noise(p * 1.7) * 2.0, 5.3));
    let thickness = liquid.film.y * (0.3 + 1.4 * swirl);
    // Bands a pixel spans: the swirl's change in thickness across it, as a
    // path through the film, over the shortest wavelength.
    let rise = liquid.film.y * 1.4 * 6.0 / scale;
    let bands = 2.0 * 1.47 * 1000.0 * rise * footprint / 450.0;
    let kept = liquid_detail_kept(scale / 3.0, footprint) * (1.0 - smoothstep(0.3, 1.0, bands));
    return vec3<f32>(lies, thickness, kept);
}

// How light reflected from a film `thickness` micrometres thick is changed,
// seen at `cos_view` to the surface's normal: the colours its two faces'
// reflections reinforce, one of them turned over at the denser oil, up to
// four times what one face reflects; twice as bright as one face, and white,
// averaged over a span of thicknesses.
fn liquid_film_colour(thickness: f32, cos_view: f32) -> vec3<f32> {
    let index = 1.47;
    let sin_in = sqrt(max(1.0 - cos_view * cos_view, 0.0)) / index;
    let path = 2.0 * index * thickness * 1000.0 * sqrt(1.0 - sin_in * sin_in);
    let wavelengths = vec3<f32>(650.0, 532.0, 450.0);
    let s = sin(3.14159265 * path / wavelengths);
    return 4.0 * s * s;
}

// Foam along a sea's shore at world `xy`, from 0 to 1: lines of breaking
// waves running in over the shallows, each a sharp white edge on its
// shoreward side trailing lace behind it, and the swash's leading edge where
// it runs thin up the beach. The lines follow the depth, so they lie along
// the shore and bend with it. None away from the shore or with no ground.
// Also how much this is the beach (y), where the swash draws its own foam in
// place of the shore's, and how much of the swash's sheet its foam covers
// (z): the broken wave's foam carried up the beach, a dense band at the front
// and torn sheets behind, left as scattered blobs as it drains.
fn liquid_coast_foam(xy: vec2<f32>, t: f32) -> vec3<f32> {
    let bed = liquid_bed(xy);
    if bed.y < 0.5 {
        return vec3<f32>(0.0);
    }
    let height = max(liquid.coast.x, 0.05);
    let depth = liquid.coast.z - bed.x;
    // White water on each breaker's steep face and crest, its edge ragged,
    // and a trail of foam behind it that thins out; more of it the shallower
    // the water, as the waves break harder.
    let surf = smoothstep(1.6 * height, 1.0 * height, depth) * smoothstep(-0.05, 0.1, depth);
    let p = liquid_breaker_phase(xy, t, depth) + 0.05 * (liquid_noise(xy * 1.3) - 0.5)
        + 0.03 * (liquid_noise(xy * 4.1 + vec2<f32>(3.0, 1.0)) - 0.5);
    let f = p - floor(p);
    let face = smoothstep(0.84, 0.95, f);
    let trail = 0.75 * exp(-f * 5.0);
    let breaking = smoothstep(1.4 * height, 0.6 * height, depth);
    let breakers = surf * clamp(max(face, trail) * (0.35 + 0.65 * breaking), 0.0, 1.0);
    // The swash's sheet: how far it stands over where it reaches, how much
    // this is the beach, and how fresh its foam is: all of it while it runs
    // up, thinning as it drains back.
    let over = liquid.coast.z + liquid_swash(xy, t) - bed.z;
    let beach = smoothstep(0.2, -0.1, depth);
    let p_wash = t / max(liquid.coast.y, 0.5) + liquid_along(xy);
    let f_wash = p_wash - floor(p_wash);
    let fresh = 1.0 - smoothstep(0.15, 0.7, f_wash);
    // Each wave brings its own foam: the pattern is drawn afresh for each,
    // and slides up the beach a little as it runs.
    let wave = floor(p_wash);
    var q = xy * 2.2 + vec2<f32>(fract(wave * 0.37) * 41.0, fract(wave * 0.61) * 29.0);
    // Warped, so the holes are torn shapes rather than the noise's grid.
    q += 1.2 * vec2<f32>(liquid_noise(q * 0.4) - 0.5, liquid_noise(q * 0.4 + vec2<f32>(7.3, 2.1)) - 0.5);
    let n = liquid_noise(q) * 0.45 + liquid_noise(q * 2.3 + vec2<f32>(4.2, 1.7)) * 0.3
        + liquid_noise(q * 5.9 + vec2<f32>(0.6, 3.3)) * 0.25;
    // Bubbles: the finest grain, which breaks up every edge.
    let bubbles = liquid_noise(xy * 31.0) * 0.6 + liquid_noise(xy * 67.0 + vec2<f32>(2.2, 5.1)) * 0.4;
    let m = n + 0.12 * (bubbles - 0.5);
    // A dense band along the front, ragged; behind it torn sheets, the holes
    // opening wider as it drains until only blobs are left.
    let ragged = over + 0.03 * (n - 0.5);
    let front = smoothstep(0.0, 0.006, ragged) * (1.0 - smoothstep(0.05, 0.11, ragged))
        * (0.55 + 0.45 * fresh);
    let holes = mix(0.76, 0.42, fresh);
    let body = smoothstep(holes, holes + 0.04, m) * (0.5 + 0.5 * fresh)
        * (0.75 + 0.25 * smoothstep(0.3, 0.7, bubbles));
    // It thins out into the shallows rather than stopping at the waterline.
    let swash = max(front, body) * smoothstep(0.0, 0.003, over) * smoothstep(0.6, -0.1, depth);
    return vec3<f32>(breakers, beach, swash);
}

// The surface seen from under it, facing the eye along `n`. Light from above
// comes through only inside Snell's window, a cone about straight up; past
// its rim the surface is a mirror (total internal reflection) showing what is
// under it on screen, and the lit depths where the screen has nothing, and it
// turns to the mirror towards the rim. Inside the window the sky is seen
// along the ray bent out into the air, and anything standing above the
// surface where it is on screen.
fn liquid_from_below(
    world: vec3<f32>,
    n: vec3<f32>,
    v: vec3<f32>,
    roughness: f32,
    pixel: vec2<f32>,
    d_behind: f32,
    behind: vec3<f32>,
) -> vec3<f32> {
    // Looking along the depths rather than down into them, more of the light
    // scattered in them is seen.
    var deep = 3.0 * liquid_matte(world, vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0, 0.0, 1.0), liquid.scatter.rgb, 1.0)
        + liquid.emission.rgb * camera.exposure;
    // What the mirror shows has come up through the liquid from it, and is
    // dimmed and tinted on the way as anything seen through it is.
    let mirrored = liquid_scene_reflection(world, reflect(-v, n));
    let kept = exp(-liquid.absorption.rgb * liquid_reflected_distance);
    deep = mix(deep, mirrored.rgb * kept + deep * (vec3<f32>(1.0) - kept), mirrored.a);
    let cos_i = clamp(dot(n, v), 0.0, 1.0);
    let sin_t = 1.33 * sqrt(1.0 - cos_i * cos_i);
    if sin_t >= 1.0 {
        return deep;
    }
    let cos_t = sqrt(1.0 - sin_t * sin_t);
    let f0 = liquid.film.w;
    let mirror = f0 + (1.0 - f0) * pow(1.0 - cos_t, 5.0);
    var above = scene_colour_at(pixel);
    let standing = !viewport_depth_is_background(d_behind) && behind.z > world.z;
    if lights.ibl_enabled != 0u && !standing {
        // The environment along the bent ray, looked up as a mirror facing
        // along it would reflect it; darkened just above the horizon, where a
        // real sky has banks and hills, as the reflections are.
        let r = refract(-v, n, 1.33);
        let r_aa = viewport_specular_aa_roughness(r, max(roughness, 0.04));
        above = viewport_ibl_ambient(r, r, vec3<f32>(0.0), 0.0, r_aa, vec3<f32>(1.0), 1.0);
        above *= 1.0 - liquid.half_extent.w * (1.0 - smoothstep(0.0, 0.14, r.z));
    }
    return mix(above, deep, mirror);
}

// How much brighter (or darker) the ripples' caustics make sunlit ground at
// `seen`, `below` world units under the surface: a net of bright lines where
// the ripples focus the sunlight, darker between them. Shadowed ground has
// none. Very shallow ground has fine, weak caustics; they sharpen within the
// first few tens of centimetres and spread out and fade with depth.
// Caustics too fine for a pixel covering `footprint` fade to an even light.
fn liquid_caustics(seen: vec3<f32>, below: f32, t: f32, strength: f32, footprint: f32) -> f32 {
    let size = max(liquid.detail.x * 0.3, 0.05);
    let drift = liquid.detail.zw;
    let p = seen.xy / size;
    let side = vec2<f32>(-drift.y, drift.x) * 0.4;
    let a = liquid_gradient_noise(p - (drift + side) * (t / size)).x;
    let b = liquid_gradient_noise(p * 1.37 - (drift - side) * (t / size) + vec2<f32>(19.0, 5.0)).x;
    let lines = (1.0 - smoothstep(0.0, 0.2, abs(a))) * 0.6 + (1.0 - smoothstep(0.0, 0.17, abs(b))) * 0.5;
    // The lines are about a third of a cell across; it is their width that
    // has to cover enough pixels.
    let focus = smoothstep(0.02, 0.3, below) * (1.0 - smoothstep(1.5, 5.0, below))
        * liquid_detail_kept(size * 0.8, footprint);
    let sun = viewport_sample_csm(seen, vec3<f32>(0.0, 0.0, 1.0));
    // About energy-neutral: what the lines gain the ground between them loses.
    return mix(1.0, 0.65 + 1.2 * lines, strength * focus * sun);
}

// `n`, a normal about straight up, turned to lie about the surface's own
// normal `surface` instead, by the turn that takes straight up to it, so
// detail on a sloping surface tilts about its slope as it would about level
// liquid.
fn liquid_onto(n: vec3<f32>, surface: vec3<f32>) -> vec3<f32> {
    let c = surface.z;
    if c > 0.9999 {
        return n;
    }
    let axis = normalize(vec3<f32>(-surface.y, surface.x, 0.0));
    let s = sqrt(max(1.0 - c * c, 0.0));
    return n * c + cross(axis, n) * s + axis * dot(axis, n) * (1.0 - c);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // World units this pixel covers, taken before any pixel is discarded.
    let footprint = max(length(dpdx(in.world_rel)), length(dpdy(in.world_rel)));
    let shear = in.shear;
    let pixel = in.clip.xy;
    let d_behind = scene_depth_at(pixel);
    // Hidden behind something the opaque scene drew.
    if !viewport_depth_nearer(in.clip.z, d_behind) {
        discard;
    }
    let t = liquid.centre_rel.w;
    let surface = normalize(in.normal);

    // The normal comes from the waves and ripples at the pixel rather than the
    // vertices, so detail finer than a grid cell still shades. Detail too fine
    // for the pixel is left out and roughens the surface instead.
    let s = liquid_surface(in.world_xy, footprint);
    let carried = liquid_carried(in.shear);
    var detail = liquid_carried_detail(in.world_xy, in.flow, in.drift, carried, t, footprint);
    let bubble = liquid_bubble(in.world_xy, t);
    // Ripples and wakes are part of the surface's shape, as the waves are.
    let ripple = liquid_ripple(in.world_xy);
    // A height field's slope is part of the shape, as the waves are; taken
    // at the pixel so it is smooth between cells.
    let field_slope = liquid_field(in.world_xy).slope;
    // So is a sea's, taken at the pixel too; where it squeezes together its
    // waves break white.
    let ocean = liquid_ocean(in.world_xy, footprint);
    var shape_slope = field_slope + ocean.slope;
    // How steep a breaking wave's face is here, where light comes through it.
    var breaker_face = 0.0;
    if liquid.bed.w > 0.5 {
        // The breaking waves' own slope; the sea's shrinks in the shallows.
        let bed = liquid_bed(in.world_xy);
        // Past the swash's reach the ground is dry: cut here rather than at
        // the mesh's corners, so its edge is as smooth as the ground. The
        // scene behind is written rather than the pixel discarded, which on
        // Metal can leave it black.
        if bed.y > 0.5 && liquid.coast.z + liquid_swash(in.world_xy, t) < bed.z {
            return vec4<f32>(scene_colour_at(pixel), 1.0);
        }
        let keep = select(1.0, liquid_shoaling(liquid.coast.z - bed.x), bed.y > 0.5);
        let breaking = liquid_breaker_slope(in.world_xy, t);
        shape_slope = field_slope + ocean.slope * keep + breaking;
        breaker_face = smoothstep(0.25, 1.0, length(breaking));
    }
    let relief = liquid_relief(in.world_xy, footprint);
    let rain = liquid_rain(in.world_xy, t, footprint);
    // A film calms the finest ripples where it lies.
    let film = liquid_film(in.world_xy, t, footprint);
    detail = vec3<f32>(detail.xy * (1.0 - 0.75 * film.x), detail.z * (1.0 - film.x));
    var n = liquid_onto(liquid_wave_normal(s, detail.xy + bubble.xy + ripple.slope + shape_slope + relief.xy + rain.xy), surface);
    let to_eye = camera.eye_pos - in.world_rel;
    let v = normalize(to_eye);
    // Seen from below: the underside faces down. Which side the eye is on is
    // whether it is in the liquid, worked out where it stands, rather than
    // the triangle's facing: the back of a wave seen at a grazing angle, or
    // a wave far off standing higher than the eye, is still the top of the
    // water.
    let under = liquid.centre_abs.w > 0.5;
    if under {
        n = -n;
    }
    // Ripples tilted away from the eye are partly hidden behind the ones in
    // front of them, more so the more they turn away and the lower the eye.
    // A pixel sees the faces turned towards it, so a normal turned away is
    // eased back towards the waves' own surface, in proportion to how far.
    // Left as it is, it reflects the bright sky near the horizon at a
    // grazing angle, and low views fill with glare.
    var n_waves = liquid_onto(liquid_wave_normal(s, ripple.slope + shape_slope), surface);
    if under {
        n_waves = -n_waves;
    }
    let facing_waves = max(dot(n_waves, v), 0.05);
    let facing = dot(n, v);
    if facing < facing_waves {
        n = normalize(mix(n_waves, n, clamp(facing / facing_waves, 0.0, 1.0)));
    }
    // Then never past the edge of what the eye sees.
    let facing_now = dot(n, v);
    if facing_now < 0.05 {
        n = normalize(n + v * (0.05 - facing_now));
    }
    let r = liquid.params.x;
    // Looking across the sea near the horizon, the faces of the waves
    // turned away are hidden behind the ones in front, so what is seen of
    // the waves too fine to draw spreads the reflection less.
    let seen_lost = ocean.lost * clamp(4.0 * dot(surface, v), 0.0, 1.0);
    let roughness = min(pow(r * r * r * r + 2.0 * (s.lost + seen_lost + detail.z + relief.z + rain.z), 0.25), 1.0);

    let refraction = liquid.params.y;
    let shore_softness = liquid.params.z;
    let foam_depth = liquid.params.w;

    // How deep the liquid is under this pixel, straight down to what is
    // behind.
    let behind = scene_point(pixel, d_behind);
    // From below, what is behind is above the surface: take it as deep, so
    // there is no shore to fade in from or froth along.
    let depth = select(max(in.world_rel.z - behind.z, 0.0), 1.0e4, under);

    // Refraction: look at the scene through a pixel offset by the surface's
    // tilt as the camera sees it, more where the liquid is deeper and less
    // with distance. Only the tilt bends the view, so flat water shifts
    // nothing from any angle. Only what is under the surface can be seen
    // through it, so an offset landing on anything in front of the surface
    // or above the waterline falls back to no offset.
    let flat = select(surface, -surface, under);
    let n_view = (camera.view * vec4<f32>(n - flat, 0.0)).xy;
    let bend = refraction * min(depth, 1.0) / max(length(to_eye), 1.0);
    var refracted = pixel + vec2<f32>(n_view.x, -n_view.y) * bend * scene_size().y;
    var d_refracted = scene_depth_at(refracted);
    var seen = scene_point(refracted, d_refracted);
    if !viewport_depth_nearer(in.clip.z, d_refracted)
        || viewport_depth_is_background(d_refracted)
        || seen.z > in.world_rel.z {
        refracted = pixel;
        d_refracted = d_behind;
        seen = behind;
    }
    // The scene lit what is behind as if in air. The light came down through
    // the liquid to reach it, and then travels back up to the surface along
    // the view ray, which bends towards straight down as it enters (Snell's
    // law, water's index of 1.33).
    let below = max(in.world_rel.z - seen.z, 0.0);
    let cos_in = clamp(dot(n, v), 0.0, 1.0);
    let cos_bent = sqrt(1.0 - (1.0 - cos_in * cos_in) / (1.33 * 1.33));
    var path = 1.0e4;
    if !viewport_depth_is_background(d_refracted) {
        path = below / max(cos_bent, 0.1) + below;
    }
    let transmittance = exp(-liquid.absorption.rgb * path);
    var behind_colour = scene_colour_at(refracted);
    let agitation = liquid_agitation() + 2.0 * length(ripple.slope);
    let caustics = liquid.scatter.w * smoothstep(0.0, 0.12, agitation);
    if caustics > 0.0 && below > 0.0 {
        behind_colour *= liquid_caustics(seen, below, t, caustics, footprint);
    }
    // The liquid's own light builds up with the depth seen into it, as its
    // scattering does.
    let scattered = liquid_matte(in.world_rel, surface, v, liquid.scatter.rgb, 1.0)
        + liquid.emission.rgb * camera.exposure;
    let through = behind_colour * transmittance
        + scattered * (vec3<f32>(1.0) - transmittance);

    // What is not reflected is transmitted.
    let f0 = liquid.film.w;
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - clamp(dot(n, v), 0.0, 1.0), 5.0);
    var n_scene = liquid_onto(liquid_wave_normal(s, (detail.xy + relief.xy + rain.xy) * 0.3 + ripple.slope + shape_slope), surface);
    if under {
        n_scene = -n_scene;
    }
    var reflected = liquid_reflection(in.world_rel, n, n_scene, v, roughness, fresnel);
    if film.x > 0.0 {
        // Where its bands are too fine to see, the film still doubles what
        // is reflected, white.
        let banded = mix(vec3<f32>(2.0), liquid_film_colour(film.y, dot(n, v)), film.z);
        reflected *= mix(vec3<f32>(1.0), banded, film.x);
    }
    var colour = reflected + (1.0 - fresnel) * through;
    // A breaker's face is thin enough near its crest for the light to come
    // through it, green-blue, as the liquid tints it; seen from the side, not
    // looking down on it.
    let side_on = 1.0 - smoothstep(0.4, 0.85, dot(surface, v));
    if breaker_face * side_on > 0.0 {
        let lit_through = liquid_matte(in.world_rel, surface, v, exp(-liquid.absorption.rgb * 1.5) * 0.35, 1.0);
        colour = mix(colour, lit_through + reflected, 0.6 * breaker_face * side_on);
    }
    if under {
        colour = liquid_from_below(in.world_rel, n, v, roughness, pixel, d_behind, behind);
    }

    // Patches floating on top hide the liquid, except where a bubble breaks
    // through them or something has moved through lately.
    // A fresh track parts the cover, which closes again as it fades. The
    // edge of the opening is ragged, as weed and crust break unevenly;
    // raggedness too fine for the pixel averages out.
    let rag = mix(0.5, liquid_noise(in.world_xy * 7.0), liquid_detail_kept(1.0 / 7.0, footprint))
        + mix(0.5, liquid_noise(in.world_xy * 23.0 + vec2<f32>(4.1, 7.7)), liquid_detail_kept(1.0 / 23.0, footprint)) * 0.5
        - 0.75;
    let parted = smoothstep(0.1, 0.45, ripple.track + rag * 0.4 * smoothstep(0.0, 0.1, ripple.track));
    let cover = liquid_cover(in.world_xy, t, footprint) * (1.0 - bubble.z) * (1.0 - parted);
    if cover > 0.0 {
        let pieces = liquid_pieces(in.world_xy, liquid.foam.w, footprint);
        let n_cover = liquid_onto(liquid_wave_normal(s, pieces.yz + ripple.slope + shape_slope + relief.xy), surface);
        // Mottled at two scales, and grained at a few centimetres, so a patch
        // does not read as flat paint. Detail finer than the pixel averages
        // to its middle value.
        let cover_scale = max(liquid.cover_params.x, 0.01);
        let grain_kept = liquid_detail_kept(0.03, footprint);
        let grain = mix(0.5, liquid_noise(in.world_xy * 33.0), grain_kept);
        let blotch_kept = liquid_detail_kept(cover_scale / 12.0, footprint);
        let blotch = mix(0.5, liquid_noise(in.world_xy * (12.0 / cover_scale)), blotch_kept);
        let mottle = (0.88 + 0.24 * liquid_noise(in.world_xy * (4.0 / cover_scale)))
            * (0.88 + 0.24 * blotch) * (0.85 + 0.3 * grain) * pieces.x;
        var cover_lit = liquid_matte(in.world_rel, n_cover, v, liquid.cover.rgb * mottle, liquid.cover_params.y);
        if under {
            // Its underside, in its own shadow.
            cover_lit *= 0.25;
        }
        colour = mix(colour, cover_lit, cover);
    }

    // Foam: along the shore, close together at the waterline and thinning
    // out to none at `foam_depth`; white water where the flow is fast; and
    // the tracks of things moving through, on a liquid thin enough to froth.
    // All drift with the ripples, or are carried along by the flow.
    let shore = select(0.0, 1.0 - smoothstep(0.0, foam_depth, depth), foam_depth > 0.0)
        * smoothstep(0.03, 0.2, agitation);
    // White water where the flow is fast, and sooner where it is also
    // turning or changing speed sharply.
    let rapids = liquid.half_extent.z;
    let speed = length(in.flow);
    let broken = smoothstep(0.6, 2.0, shear) * smoothstep(0.4 * rapids, rapids, speed);
    let white = select(0.0, max(smoothstep(rapids, 2.0 * rapids, speed), broken), rapids > 0.0);
    // Rain throws up a bright splash where each drop lands.
    if rain.w > 0.0 {
        colour = mix(colour, liquid_matte(in.world_rel, surface, v, liquid.foam.rgb, 1.0), rain.w);
    }
    var whitecap = smoothstep(0.12, 0.45, ocean.squeeze);
    // Along a sea's shore: waves breaking in white lines that run in over
    // the shallows, each trailing lace, and a foamy edge to the swash.
    let coast = liquid_coast_foam(in.world_xy, t);
    whitecap = max(whitecap, coast.x);
    // Foam the swash carries up the beach covers its sheet outright.
    if coast.z > 0.0 {
        let fine = liquid_noise(in.world_xy * 9.0) * 0.5 + liquid_noise(in.world_xy * 23.0) * 0.5;
        let albedo = liquid.foam.rgb * (0.82 + 0.18 * fine);
        colour = mix(colour, liquid_matte(in.world_rel, n, v, albedo, 1.0), coast.z * 0.95);
    }
    let band = max(max(max(shore * (1.0 - coast.y), white), ripple.track * liquid.relief.z), whitecap);
    if band > 0.0 {
        // Where the flow is smooth the foam rides it; where it turns sharply
        // it is carried a shorter way at a time, and where it turns sharpest
        // it churns as it drifts, rather than being drawn out along the swirl.
        var pattern: vec2<f32>;
        if carried.x >= 1.0 {
            pattern = liquid_flowing_foam(in.world_xy, in.flow, LIQUID_FLOW_PERIOD, t);
        } else {
            // Blended as the ripples are (`liquid_carried_detail`).
            let w = vec3<f32>(carried, max(1.0 - carried.x - carried.y, 0.0));
            var blend = vec2<f32>(0.0);
            if w.z > 0.0 {
                blend += liquid_churning_foam(in.world_xy, in.drift, t) * w.z;
            }
            if w.x > 0.0 {
                blend += liquid_flowing_foam(in.world_xy, in.flow, LIQUID_FLOW_PERIOD, t) * w.x;
            }
            if w.y > 0.0 {
                blend += liquid_flowing_foam(in.world_xy + vec2<f32>(-23.1, 5.7), in.flow, LIQUID_QUICK_PERIOD, t) * w.y;
            }
            // Spread back out about the middle so the foam keeps its patches.
            pattern = vec2<f32>(0.5) + (blend - vec2<f32>(0.5)) / sqrt(dot(w, w));
        }
        let threshold = 0.74 - 0.3 * band;
        let patches = smoothstep(threshold, threshold + 0.2, pattern.x);
        // Thin where the fine noise is low, so patches read as bubbles and
        // lace rather than paint.
        let lace = 0.45 + 0.55 * smoothstep(0.3, 0.7, pattern.y);
        let foam = patches * lace * smoothstep(0.0, 0.3, band) * 0.85;
        let foam_lit = liquid_matte(in.world_rel, n, v, liquid.foam.rgb, 1.0);
        colour = mix(colour, foam_lit, foam);
    }

    // Fade in from the shore, so the surface meets the bank without a line.
    // The swash's foamy edge shows however thin the sheet under it is.
    let edge = max(smoothstep(0.0, max(shore_softness, 1.0e-4), depth), 0.9 * max(coast.x, coast.z));
    colour = mix(scene_colour_at(pixel), colour, edge);
    return vec4<f32>(colour, 1.0);
}
