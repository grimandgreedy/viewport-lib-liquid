// Reflections of the scene on screen: the reflected ray is marched through
// the scene depth until it passes behind something, and the scene colour
// there is what the surface reflects.

const LIQUID_REFLECT_STEPS: u32 = 32u;
const LIQUID_REFLECT_REFINE: u32 = 5u;
const LIQUID_REFLECT_START: f32 = 0.05;
const LIQUID_REFLECT_RANGE: f32 = 40.0;
// How deep anything on screen is taken to be. A ray reflected up towards the
// underside of something standing on the water passes behind its front on
// screen; within this depth that counts as a hit and shows the front, which
// is the nearest the screen has to the underside. Too small, and a gap of
// sky opens between a thing and its reflection.
const LIQUID_REFLECT_THICKNESS: f32 = 1.0;

// Where `p` (relative to the world origin) is on screen: pixel (xy), depth
// (z), and w zero when it is behind the eye or off screen.
fn liquid_on_screen(p: vec3<f32>) -> vec4<f32> {
    let c = camera.view_proj * vec4<f32>(p, 1.0);
    if c.w <= 0.0 {
        return vec4<f32>(0.0);
    }
    let ndc = c.xyz / c.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(uv * scene_size(), ndc.z, 1.0);
}

// Whether the ray point `p`, on screen at `s`, is behind what the scene drew
// there, and by how much (in world units along the line of sight).
fn liquid_behind_scene(p: vec3<f32>, s: vec4<f32>) -> f32 {
    let d = scene_depth_at(s.xy);
    if viewport_depth_is_background(d) || !viewport_depth_nearer(d, s.z) {
        return -1.0;
    }
    return distance(camera.eye_pos, p) - distance(camera.eye_pos, scene_point(s.xy, d));
}

// How far the last ray `liquid_scene_reflection` marched went before it
// found something.
var<private> liquid_reflected_distance: f32 = 0.0;

// What the scene shows along the ray from `origin` in direction `dir` (rgb),
// and how far to trust it (a): zero where the ray leaves the screen or finds
// nothing, fading towards the screen's edges and the end of the range.
fn liquid_scene_reflection(origin: vec3<f32>, dir: vec3<f32>) -> vec4<f32> {
    let grow = pow(LIQUID_REFLECT_RANGE / LIQUID_REFLECT_START, 1.0 / f32(LIQUID_REFLECT_STEPS));
    var near = 0.0;
    var far = LIQUID_REFLECT_START;
    var hit = false;
    for (var i = 0u; i < LIQUID_REFLECT_STEPS; i = i + 1u) {
        let p = origin + dir * far;
        let s = liquid_on_screen(p);
        if s.w == 0.0 {
            break;
        }
        let gap = liquid_behind_scene(p, s);
        // Passed just behind a surface: a hit. Far behind one, the ray went
        // round the back of something, where the screen has nothing to show.
        if gap >= 0.0 && gap < max(LIQUID_REFLECT_THICKNESS, (far - near) * 2.0) {
            hit = true;
            break;
        }
        near = far;
        far = far * grow;
    }
    if !hit {
        return vec4<f32>(0.0);
    }
    for (var i = 0u; i < LIQUID_REFLECT_REFINE; i = i + 1u) {
        let mid = 0.5 * (near + far);
        let p = origin + dir * mid;
        let s = liquid_on_screen(p);
        if s.w != 0.0 && liquid_behind_scene(p, s) >= 0.0 {
            far = mid;
        } else {
            near = mid;
        }
    }
    let s = liquid_on_screen(origin + dir * far);
    if s.w == 0.0 {
        return vec4<f32>(0.0);
    }
    liquid_reflected_distance = far;
    let uv = s.xy / scene_size();
    let edge = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));
    let trust = smoothstep(0.0, 0.08, edge)
        * (1.0 - smoothstep(0.6 * LIQUID_REFLECT_RANGE, LIQUID_REFLECT_RANGE, far));
    return vec4<f32>(scene_colour_at(s.xy), trust);
}
