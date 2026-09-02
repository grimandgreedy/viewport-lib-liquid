// Shading the surface: lit as a smooth dielectric, so it reflects the scene's
// environment and catches the sun.

@fragment
fn fs_main(in: VertexOutput, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    // The normal comes from the waves at the pixel rather than the vertices, so
    // ripples shorter than a grid cell still shade.
    let s = liquid_surface(in.world_xy);
    var n = normalize(vec3<f32>(-s.y, -s.z, 1.0));
    if !front {
        n = -n;
    }
    var inp: PbrInputs;
    inp.world_pos = in.world_rel;
    inp.world_n = n;
    inp.view_dir = normalize(camera.eye_pos - in.world_rel);
    inp.albedo = liquid.body.rgb;
    inp.metallic = 0.0;
    inp.roughness = liquid.body.a;
    inp.ao = 1.0;
    inp.emissive = vec3<f32>(0.0);
    return vec4<f32>(viewport_pbr_shade(inp), 1.0);
}
