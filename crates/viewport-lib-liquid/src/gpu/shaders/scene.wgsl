// What is behind the surface: a copy of the lit opaque scene and the scene
// depth, read at a pixel.

@group(2) @binding(0) var scene_colour: texture_2d<f32>;
@group(2) @binding(1) var scene_colour_sampler: sampler;
@group(2) @binding(2) var scene_depth: texture_2d<f32>;
@group(2) @binding(3) var scene_depth_sampler: sampler;

fn scene_size() -> vec2<f32> {
    return vec2<f32>(textureDimensions(scene_depth));
}

fn scene_depth_at(pixel: vec2<f32>) -> f32 {
    return depth_texel(scene_depth, scene_depth_sampler, vec2<i32>(pixel));
}

fn scene_colour_at(pixel: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(scene_colour, scene_colour_sampler, pixel / scene_size(), 0.0).rgb;
}

// The position, relative to the world origin, of what the scene drew at
// `pixel` with depth `d`.
fn scene_point(pixel: vec2<f32>, d: f32) -> vec3<f32> {
    let uv = pixel / scene_size();
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, viewport_depth_finite(d), 1.0);
    let h = camera.inv_view_proj * ndc;
    return h.xyz / h.w;
}
