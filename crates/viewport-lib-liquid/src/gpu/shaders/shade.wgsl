// Shading the surface: what is seen through it, what it reflects, and the
// foam and soft edge where it meets the shore.

// Noise for the foam's pattern, hashed from integer cell coordinates so the
// pattern is the same on every device.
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

// Lit by the scene as a matte surface facing `n`: how the scattering inside
// the liquid, and the foam on it, are lit.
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

// What the surface reflects: the scene's lights and the environment, off a
// smooth dielectric with no diffuse part.
fn liquid_reflection(world: vec3<f32>, n: vec3<f32>, v: vec3<f32>, roughness: f32) -> vec3<f32> {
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

    // With no albedo, all the helper adds besides the lights is the
    // environment's reflection; take it back out to reflect it along a ray
    // kept above the horizon instead. The arguments match the helper's own.
    var environment = vec3<f32>(0.0);
    if lights.ibl_enabled != 0u {
        let r_aa = viewport_specular_aa_roughness(n, max(roughness, 0.04));
        let zero = vec3<f32>(0.0);
        lit -= viewport_ibl_ambient(n, v, zero, 0.0, r_aa, vec3<f32>(0.04), 1.0);
        // A ray reflected below the horizon would meet the water again, not
        // the ground of the environment map: keep it just above.
        var r = reflect(-v, n);
        r = normalize(vec3<f32>(r.xy, max(r.z, 0.03)));
        let n_env = normalize(v + r);
        environment = viewport_ibl_ambient(n_env, v, zero, 0.0, r_aa, vec3<f32>(0.02), 1.0);
    }
    return lit + environment;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let pixel = in.clip.xy;
    let d_behind = scene_depth_at(pixel);
    // Hidden behind something the opaque scene drew.
    if !viewport_depth_nearer(in.clip.z, d_behind) {
        discard;
    }
    let t = liquid.centre_rel.w;

    // The normal comes from the waves at the pixel rather than the vertices,
    // so ripples shorter than a grid cell still shade.
    let s = liquid_surface(in.world_xy);
    var n = normalize(vec3<f32>(-s.y, -s.z, 1.0));
    let to_eye = camera.eye_pos - in.world_rel;
    let v = normalize(to_eye);
    // Seen from below: the underside faces down. Which side the eye is on is
    // taken from the rest level rather than the triangle's facing, because
    // the back of a wave seen at a grazing angle is still the top of the
    // water.
    let under = to_eye.z < 0.0;
    if under {
        n = -n;
    }
    // The waves can tilt the normal past the edge of what the eye sees; tilt
    // it back so it faces the eye a little.
    let facing = dot(n, v);
    if facing < 0.05 {
        n = normalize(n + v * (0.05 - facing));
    }
    let roughness = liquid.params.x;

    let refraction = liquid.params.y;
    let shore_softness = liquid.params.z;
    let foam_depth = liquid.params.w;

    // How deep the liquid is under this pixel, straight down to what is
    // behind.
    let behind = scene_point(pixel, d_behind);
    let depth = max(in.world_rel.z - behind.z, 0.0);

    // Refraction: look at the scene through a pixel offset along the surface
    // normal as the camera sees it, more where the liquid is deeper and less
    // with distance. Only what is under the surface can be seen through it,
    // so an offset landing on anything in front of the surface or above the
    // waterline falls back to no offset.
    let n_view = (camera.view * vec4<f32>(n, 0.0)).xy;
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
    // the liquid to reach it, and then travels back up to the surface.
    var path = 1.0e4;
    if !viewport_depth_is_background(d_refracted) {
        path = distance(in.world_rel, seen) + max(in.world_rel.z - seen.z, 0.0);
    }
    let transmittance = exp(-liquid.absorption.rgb * path);
    let scattered = liquid_matte(in.world_rel, vec3<f32>(0.0, 0.0, 1.0), v, liquid.scatter.rgb, 1.0);
    let through = scene_colour_at(refracted) * transmittance
        + scattered * (vec3<f32>(1.0) - transmittance);

    // What is not reflected is transmitted.
    let fresnel = 0.02 + 0.98 * pow(1.0 - clamp(dot(n, v), 0.0, 1.0), 5.0);
    var colour = liquid_reflection(in.world_rel, n, v, roughness) + (1.0 - fresnel) * through;

    // Foam along the shore: patches and streaks close together at the waterline and thinning out to none at
    // `foam_depth`.
    if foam_depth > 0.0 {
        let p = in.world_xy;
        let fine = liquid_noise(p * 5.3 + vec2<f32>(3.1, 7.7)) * 0.6
            + liquid_noise(p * 13.0 + vec2<f32>(1.3, 2.9)) * 0.4;
        let pattern = liquid_noise(p * 1.7) * 0.55 + fine * 0.45;
        let band = 1.0 - smoothstep(0.0, foam_depth, depth);
        let threshold = 0.74 - 0.3 * band;
        let patches = smoothstep(threshold, threshold + 0.2, pattern);
        // Thin where the fine noise is low, so patches read as bubbles and
        // lace rather than paint.
        let lace = 0.45 + 0.55 * smoothstep(0.3, 0.7, fine);
        let foam = patches * lace * smoothstep(0.0, 0.3, band) * 0.85;
        let foam_lit = liquid_matte(in.world_rel, n, v, liquid.foam.rgb, 1.0);
        colour = mix(colour, foam_lit, foam);
    }

    // Fade in from the shore, so the surface meets the bank without a line.
    let edge = smoothstep(0.0, max(shore_softness, 1.0e-4), depth);
    colour = mix(scene_colour_at(pixel), colour, edge);
    return vec4<f32>(colour, 1.0);
}
