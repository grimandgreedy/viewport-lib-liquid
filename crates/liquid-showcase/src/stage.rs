//! The scene every mode shares: a basin cut into rolling ground, rocks on the
//! shore and in the water, a post standing in the middle, and a wooden pier
//! running out into the deep end, under a daylight sky.
//!
//! The basin has a deep end, a shallow end and sloped sides, so the modes
//! have depth, shore and things under the surface to show. To the south the
//! land runs down a beach into the open sea.

use glam::{Mat4, Quat, Vec2, Vec3};

use crate::model::{self, Model};
use viewport_lib::runners::ViewportInstance;
use viewport_lib::{
    Aabb, Camera, Colour, EnvironmentLighting, EnvironmentOptions, FrameData, LightKind,
    LightSource, LightingSettings, LookAngles, Material, MeshData, Pose, TextureData,
    TexturePayload, TextureSlot, primitives,
};
use viewport_lib_plugins::item_types::scatter_volume::{ScatterVolume, ScatterVolumeItem};

/// Rest height of the water in the basin.
pub const WATER_LEVEL: f32 = -0.6;

/// How large the basin is: every distance in and round the lake below is
/// written for a lake of a third the area and multiplied by this, so the
/// layout keeps its proportions as the lake grows.
pub const LAKE_SCALE: f32 = 1.732;

/// Half the width of the water's square, centred on the basin.
pub const WATER_HALF_EXTENT: f32 = 13.0 * LAKE_SCALE;

/// The south shore: the land falls away from `BEACH_TOP` to
/// `BEACH_FOOT` (along Y) by `BEACH_DROP`, down a sand beach into the sea.
pub const BEACH_TOP: f32 = -74.0;
pub const BEACH_FOOT: f32 = -118.0;
const BEACH_DROP: f32 = 4.5;

/// How far the land has fallen at `y` towards the south shore: down the
/// beach, then on down the sea floor, steeper, out of sight.
fn beach(y: f32) -> f32 {
    BEACH_DROP * smoothstep(BEACH_TOP, BEACH_FOOT, y) + 0.25 * (BEACH_FOOT - y).max(0.0)
}

/// How far the land and the sea floor reach round the stage's ground: past
/// the sea's own reach, so the sea never shows beyond the land's end.
const LAND_REACH: f32 = viewport_lib_liquid::OCEAN_REACH + 2000.0;
const LAND_FINE: f32 = 400.0;

/// The open sea's rest level, under the land, and the middle of the stretch
/// of it the ocean views look at, well south of the shore.
pub const OCEAN_LEVEL: f32 = -2.0;
pub const OCEAN_CENTRE: [f32; 2] = [0.0, -320.0];

const GROUND_SIZE: f32 = 240.0;

/// The ground's texture repeats every this many metres, turned off the
/// stage's axes so the repeats do not line up with the views.
const GROUND_TILE: f32 = 2.5;
const GROUND_TURN: Vec2 = Vec2::new(0.825, 0.565);

/// The pier: where its shore end stands, and its deck's height. It runs east
/// from the west shore into the deep end, clear of the boat's loop.
const PIER_START: [f32; 2] = [-27.5, 0.6 * LAKE_SCALE];
const PIER_DECK: f32 = WATER_LEVEL + 0.8;
const PIER_ROWS: u32 = 2;
const GROUND_CELLS: u32 = 480;

/// Ground height at `(x, y)`: rolling land with an oval basin at the origin,
/// deeper towards `-x`, and the beach falling away to the south.
pub fn ground_height(x: f32, y: f32) -> f32 {
    land_height(x, y) - beach(y)
}

/// The basin's distance measure: 1 apart along `x`, squeezed along `y`.
fn basin_radius(x: f32, y: f32) -> f32 {
    (x * x + (y * 1.3) * (y * 1.3)).sqrt()
}

/// The ground before the beach shapes it.
fn land_height(x: f32, y: f32) -> f32 {
    let r = basin_radius(x, y);
    let inside = 1.0 - smoothstep(4.0 * LAKE_SCALE, 11.0 * LAKE_SCALE, r);
    let depth = 1.8 + 1.2 * smoothstep(6.0 * LAKE_SCALE, -6.0 * LAKE_SCALE, x);
    let floor = 0.12 * (0.7 * x).sin() * (0.5 * y + 0.3).cos();
    let land = 0.35
        * (0.21 * x + 0.4).sin()
        * (0.17 * y).sin()
        * smoothstep(11.0 * LAKE_SCALE, 18.0 * LAKE_SCALE, r);
    -depth * inside + floor * inside + land
}

/// How much `(x, y)` is shore rather than land, from 0 to 1: round the lake
/// and down the beach.
fn shore(x: f32, y: f32) -> f32 {
    let lake = 1.0 - smoothstep(11.5 * LAKE_SCALE, 14.0 * LAKE_SCALE, basin_radius(x, y));
    let beach = smoothstep(BEACH_TOP + 6.0, BEACH_TOP - 4.0, y);
    lake.max(beach)
}

/// Under the lake, the water's own haze and tint: a scatter volume filling
/// the lake below its surface, drawn while the eye is in it. From above, the
/// surface's own absorption does that job.
pub fn underwater(frame: &mut FrameData) {
    let eye = frame.camera.render_camera.eye_position().as_vec3();
    let h = WATER_HALF_EXTENT;
    if eye.z >= WATER_LEVEL || eye.x.abs() > h || eye.y.abs() > h {
        return;
    }
    let lake = Aabb {
        min: Vec3::new(-h, -h, WATER_LEVEL - 4.0),
        max: Vec3::new(h, h, WATER_LEVEL),
    };
    let haze = ScatterVolume::box_uniform(lake, 0.12, Colour::srgb_rgb(0.12, 0.35, 0.38));
    frame
        .scene
        .items_mut::<ScatterVolumeItem>()
        .push(ScatterVolumeItem::new(haze));
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn ground_mesh() -> MeshData {
    lifted(primitives::grid_plane(
        GROUND_SIZE,
        GROUND_SIZE,
        GROUND_CELLS,
        GROUND_CELLS,
    ))
}

/// The land round the stage's ground, and the sea floor south of it, out
/// to the horizon: a grid with the ground's square left out, two metres
/// across near the ground and along the shore, and growing beyond.
fn land_mesh() -> MeshData {
    let half = GROUND_SIZE / 2.0;
    let xs = axis(&[(-LAND_FINE, LAND_FINE, 2.0)]);
    // Fine across the shore and the land to the north; the sea floor further
    // out is deep and plain.
    let ys = axis(&[(-LAND_FINE, -140.0, 4.0), (-140.0, LAND_FINE, 2.0)]);
    let mut positions = Vec::with_capacity(xs.len() * ys.len());
    for &y in &ys {
        for &x in &xs {
            positions.push([x, y, 0.0]);
        }
    }
    let cols = xs.len() as u32;
    let mut indices = Vec::new();
    for (j, pair) in ys.windows(2).enumerate() {
        for (i, across) in xs.windows(2).enumerate() {
            let middle = Vec2::new(0.5 * (across[0] + across[1]), 0.5 * (pair[0] + pair[1]));
            if middle.x.abs() < half && middle.y.abs() < half {
                continue;
            }
            let a = j as u32 * cols + i as u32;
            let (b, c, d) = (a + 1, a + cols, a + cols + 1);
            indices.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }
    let normals = vec![[0.0, 0.0, 1.0]; positions.len()];
    lifted(MeshData::new(positions, normals, indices))
}

/// Grid lines along one axis: through each `(from, to, step)` span, then
/// out to `LAND_REACH` either way in steps growing a tenth each time.
fn axis(spans: &[(f32, f32, f32)]) -> Vec<f32> {
    let mut lines = Vec::new();
    for &(from, to, step) in spans {
        let n = ((to - from) / step).round() as i32;
        lines.extend((0..n).map(|k| from + k as f32 * step));
    }
    let (first, last) = (spans[0].0, spans[spans.len() - 1].1);
    lines.push(last);
    let mut step = spans[0].2;
    let mut at = first;
    while at > -LAND_REACH {
        step *= 1.1;
        at -= step;
        lines.insert(0, at);
    }
    let mut step = spans[spans.len() - 1].2;
    let mut at = last;
    while at < LAND_REACH {
        step *= 1.1;
        at += step;
        lines.push(at);
    }
    lines
}

/// `mesh`, a flat grid, lifted to the ground's height.
fn lifted(mut mesh: MeshData) -> MeshData {
    let e = 0.05;
    for (p, n) in mesh.positions.iter_mut().zip(mesh.normals.iter_mut()) {
        let (x, y) = (p[0], p[1]);
        p[2] = ground_height(x, y);
        let dx = ground_height(x + e, y) - ground_height(x - e, y);
        let dy = ground_height(x, y + e) - ground_height(x, y - e);
        *n = Vec3::new(-dx, -dy, 2.0 * e).normalize().to_array();
    }
    mesh.uvs = Some(
        mesh.positions
            .iter()
            .map(|p| {
                let uv = GROUND_TURN.rotate(Vec2::new(p[0], p[1])) / GROUND_TILE;
                [uv.x, uv.y]
            })
            .collect(),
    );
    mesh.vertex_colours = Some(
        mesh.positions
            .iter()
            .map(|p| ground_tint(p[0], p[1], p[2]))
            .collect(),
    );
    mesh
}

/// What the ground's sandy texture is multiplied by at `(x, y)`, height `z`:
/// the sand as it is along the water, greener on the land away from it, and
/// darker where it is wet, under the lake and the sea.
fn ground_tint(x: f32, y: f32, z: f32) -> [f32; 4] {
    let land = 1.0 - shore(x, y);
    let wet = 1.0 - smoothstep(WATER_LEVEL - 0.2, WATER_LEVEL + 0.15, z);
    let grass = Vec3::new(0.62, 0.68, 0.42);
    let damp = Vec3::new(0.72, 0.7, 0.66);
    let tint = Vec3::ONE.lerp(grass, land) * Vec3::ONE.lerp(damp, wet);
    tint.extend(1.0).to_array()
}

/// Brightness of the sky just above the horizon, as luminance: the level
/// the stage's sky is kept at, dimmer than sunlit ground.
const SKY_HORIZON: f32 = 0.32;

/// The sky's brightest, as luminance. The sky image's own sun is cut down to
/// this: the stage's sun light makes the glint, and a second sun in the
/// image would make another.
const SKY_CAP: f32 = 2.5;

/// The sky the water reflects: Poly Haven's partly cloudy Kloofendal sky,
/// whose sun stands 48 degrees up, close to the stage's. It is scaled so its
/// horizon is as bright as `SKY_HORIZON`, its sun is capped, and below the
/// horizon it fades to the stage's dark ground, as the plain gradient does.
/// That gradient stands in when the image cannot be read.
fn sky() -> TextureData {
    let path = model::asset("sky/kloofendal_48d_partly_cloudy_puresky_1k.hdr");
    let image = viewport_lib_io::loaders::hdr::texture_from_path(&path)
        .map_err(|e| eprintln!("sky: {}: {e}", path.display()))
        .ok();
    let Some(image) = image else {
        let (px, w, h) = sky_pixels();
        return TextureData::hdr(w, h, px);
    };
    let (w, h) = (image.width() as usize, image.height() as usize);
    let TexturePayload::Rgba32F(mut px) = image.into_payload() else {
        let (px, w, h) = sky_pixels();
        return TextureData::hdr(w, h, px);
    };
    let luminance = |p: &[f32]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
    // The image's top row is the zenith and its middle row the horizon.
    let band = (h / 2 - 4..h / 2)
        .flat_map(|y| px[y * w * 4..(y + 1) * w * 4].chunks(4))
        .map(luminance)
        .sum::<f32>()
        / (4 * w) as f32;
    let scale = SKY_HORIZON / band.max(1.0e-6);
    for p in px[..h / 2 * w * 4].chunks_mut(4) {
        let l = luminance(p) * scale;
        let k = scale * if l > SKY_CAP { SKY_CAP / l } else { 1.0 };
        for c in &mut p[..3] {
            *c *= k;
        }
    }
    let row = (h / 2 - 1) * w * 4;
    let horizon: Vec3 = px[row..row + w * 4]
        .chunks(4)
        .map(|p| Vec3::new(p[0], p[1], p[2]))
        .sum::<Vec3>()
        / w as f32;
    let below = Vec3::new(0.11, 0.1, 0.085);
    for y in h / 2..h {
        let k = ((y - h / 2) as f32 / (h / 2 - 1).max(1) as f32).powf(0.4);
        let c = horizon.lerp(below, k);
        for p in px[y * w * 4..(y + 1) * w * 4].chunks_mut(4) {
            p[..3].copy_from_slice(&c.to_array());
        }
    }
    TextureData::hdr(w as u32, h as u32, px)
}

/// A plain sky from a deep zenith to a paler horizon, with darker ground
/// below, as an equirectangular HDR image. It is kept dimmer than sunlit ground, as a
/// clear sky is: sunlit sand is about twice as bright as the sky near the
/// horizon. A sky brighter than that turns every reflection in the water into
/// glare.
fn sky_pixels() -> (Vec<f32>, u32, u32) {
    const W: u32 = 64;
    const H: u32 = 32;
    let zenith = [0.04, 0.12, 0.42];
    let horizon = [0.25, 0.33, 0.47];
    let below = [0.11, 0.1, 0.085];
    let mut px = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        // 0 at the top row, 1 at the bottom; the horizon sits at 0.5.
        let t = y as f32 / (H - 1) as f32;
        let rgb: [f32; 3] = if t < 0.5 {
            let k = (t / 0.5).powf(1.6);
            std::array::from_fn(|i| zenith[i] + (horizon[i] - zenith[i]) * k)
        } else {
            let k = ((t - 0.5) / 0.5).powf(0.4);
            std::array::from_fn(|i| horizon[i] + (below[i] - horizon[i]) * k)
        };
        for _ in 0..W {
            px.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 1.0]);
        }
    }
    (px, W, H)
}

/// The sun, low enough to glint off the water from most views.
pub fn sun_direction() -> Vec3 {
    Vec3::new(-0.45, 0.3, 0.55).normalize()
}

/// The sun's strength, against the renderer's default key light: strong
/// enough that sunlit ground outshines the sky.
const SUN_STRENGTH: f32 = 1.6;

fn lighting() -> LightingSettings {
    let mut ls = LightingSettings::default();
    let mut sun = LightSource::default();
    sun.kind = LightKind::Directional {
        direction: sun_direction().to_array(),
    };
    sun.intensity *= SUN_STRENGTH;
    ls.lights = vec![sun];
    ls.shadows.enabled = true;
    ls.shadows.cascade_count = 3;
    ls
}

/// A framing of the stage the window and the dump can jump to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    /// Across the basin from above the shallow end.
    Home,
    /// Low over the shallow end, looking along the bank into the deep end.
    Shore,
    /// Standing at the water's edge at the shallow end, looking out over the
    /// shallows: the framing of a photo taken from the shore.
    Wade,
    /// Over the lake from its south-east shore, high enough to see a wake's
    /// shape.
    Ripples,
    /// Close to the bobbing ball in the Ripples mode, low over the water.
    RipplesBall,
    /// A couple of metres from the water, looking down into it.
    Close,
    /// Under the lake, looking up at the surface.
    Under,
    /// Looking across the lake with the eye at the surface, so waves pass
    /// over and under it.
    Waterline,
    /// The open sea from a deck ten metres up, looking south away from the
    /// land to the horizon; from just above the water; and from high
    /// over it.
    Ocean,
    OceanLow,
    OceanHigh,
    /// The south shore, where the sea breaks on the beach: from the
    /// beach, from the water's edge, and from above.
    Coast,
    CoastLow,
    CoastHigh,
    /// A person standing at the lake's east shore, the eye 1.8 m above the
    /// water, looking across it (west) and towards the sun.
    WalkLake,
    WalkLakeSun,
}

impl View {
    pub const ALL: [View; 16] = [
        View::Home,
        View::Shore,
        View::Wade,
        View::Ripples,
        View::RipplesBall,
        View::Close,
        View::Under,
        View::Waterline,
        View::Ocean,
        View::OceanLow,
        View::OceanHigh,
        View::Coast,
        View::CoastLow,
        View::CoastHigh,
        View::WalkLake,
        View::WalkLakeSun,
    ];

    pub fn name(self) -> &'static str {
        match self {
            View::Home => "home",
            View::Shore => "shore",
            View::Wade => "wade",
            View::Ripples => "ripples",
            View::RipplesBall => "ripples-ball",
            View::Close => "close",
            View::Under => "under",
            View::Waterline => "waterline",
            View::Ocean => "ocean",
            View::OceanLow => "ocean-low",
            View::OceanHigh => "ocean-high",
            View::Coast => "coast",
            View::CoastLow => "coast-low",
            View::CoastHigh => "coast-high",
            View::WalkLake => "walk-lake",
            View::WalkLakeSun => "walk-lake-sun",
        }
    }

    pub fn from_name(name: &str) -> Option<View> {
        Self::ALL.into_iter().find(|v| v.name() == name)
    }

    /// The camera for this view, turned by `yaw` radians about its centre.
    /// The frame dump turns it to sweep the scene on a fixed path.
    pub fn camera(self, yaw: f32) -> Camera {
        if let Some((eye, look_yaw)) = self.walking() {
            let look = LookAngles::new(look_yaw + yaw, WALK_PITCH);
            return Camera::new(Pose::new(eye.as_dvec3(), look.orientation().as_dquat()));
        }
        let (centre, distance, heading, pitch) = match self {
            View::Home => (
                Vec3::new(0.0, 0.0, WATER_LEVEL),
                15.0 * LAKE_SCALE,
                0.9,
                1.28,
            ),
            View::Shore => (lake(4.0, -2.0), 6.5, 0.2, 1.36),
            View::Wade => (lake(3.0, 0.5), 6.5, 1.57, 1.25),
            View::Ripples => (lake(1.5, 0.5), 11.0 * LAKE_SCALE, 0.5, 0.95),
            View::RipplesBall => (lake(2.5, -1.2), 3.0, 0.5, 1.3),
            View::Close => (lake(0.5, -1.5), 2.0, 0.5, 1.0),
            View::Under => (Vec3::new(0.0, 0.0, WATER_LEVEL), 2.2, 0.9, 2.1),
            View::Waterline => (Vec3::new(0.0, 0.0, WATER_LEVEL), 6.0, 0.9, 1.58),
            View::Ocean => (ocean(0.0, OCEAN_LEVEL + 10.0), 30.0, 3.4, 1.45),
            View::OceanLow => (ocean(0.0, OCEAN_LEVEL + 1.5), 12.0, 3.0, 1.52),
            View::OceanHigh => (ocean(0.0, OCEAN_LEVEL), 90.0, 3.4, 0.9),
            View::Coast => (Vec3::new(0.0, -100.0, OCEAN_LEVEL), 16.0, 3.3, 1.25),
            View::CoastLow => (Vec3::new(4.0, -99.0, OCEAN_LEVEL), 6.0, 3.6, 1.42),
            View::CoastHigh => (Vec3::new(0.0, -100.0, OCEAN_LEVEL), 45.0, 3.3, 0.55),
            _ => unreachable!("walking views return above"),
        };
        Camera::orbit(
            centre.as_dvec3(),
            distance,
            Quat::from_rotation_z(heading + yaw) * Quat::from_rotation_x(pitch),
        )
    }
}

/// The point `(x, y)` of the lake's layout, on the water.
fn lake(x: f32, y: f32) -> Vec3 {
    Vec3::new(x * LAKE_SCALE, y * LAKE_SCALE, WATER_LEVEL)
}

/// A point over the open sea, `along` east of its middle, at height `z`.
fn ocean(along: f32, z: f32) -> Vec3 {
    Vec3::new(OCEAN_CENTRE[0] + along, OCEAN_CENTRE[1], z)
}

/// How far above the water a walker's eye is.
const EYE_HEIGHT: f32 = 1.8;

/// A walker looks a little below the horizon.
const WALK_PITCH: f32 = -0.14;

impl View {
    /// For a walking view, the eye and the direction looked in (yaw: 0 looks
    /// north, along +Y; a quarter turn looks east, along +X).
    fn walking(self) -> Option<(Vec3, f32)> {
        use std::f32::consts::FRAC_PI_2;
        let sun = sun_direction();
        let to_sun = sun.x.atan2(sun.y);
        // On the lake's east shore.
        let shore = |look: f32| {
            (
                Vec3::new(10.5 * LAKE_SCALE, 0.0, WATER_LEVEL + EYE_HEIGHT),
                look,
            )
        };
        Some(match self {
            View::WalkLake => shore(-FRAC_PI_2),
            View::WalkLakeSun => shore(to_sun),
            _ => return None,
        })
    }
}

/// Build the shared scene into `instance`.
pub fn build(
    instance: &mut ViewportInstance,
    device: &viewport_lib::gpu::Device,
    queue: &viewport_lib::gpu::Queue,
) {
    let env = instance
        .renderer_mut()
        .upload_environment(device, queue, sky(), EnvironmentOptions::default())
        .expect("sky environment");
    let effects = instance.effects_mut();
    effects.lighting = lighting();
    effects.environment = Some(EnvironmentLighting::new(env));

    let res = instance.resources_mut();
    let ground = res
        .upload_mesh_data(device, &ground_mesh())
        .expect("ground mesh");
    let land = res
        .upload_mesh_data(device, &land_mesh())
        .expect("land mesh");
    let earth = ground_material(instance, device, queue);
    let scene = instance.scene_mut();
    scene.add(Some(ground), Mat4::IDENTITY, earth);
    scene.add(Some(land), Mat4::IDENTITY, earth);

    // Scanned rocks, each fitted into the unit sphere's box so it is placed
    // and scaled as a sphere would be.
    let rocks = [
        Model::load(instance, device, queue, "rock_07/rock_07_1k.gltf"),
        Model::load(instance, device, queue, "rock_09/rock_09_1k.gltf"),
    ];
    let rocks: Vec<Model> = rocks.into_iter().flatten().collect();
    let rock = |instance: &mut ViewportInstance, i: usize, size: Vec3, turn: Quat, at: Vec3| {
        if let Some(r) = rocks.get(i % rocks.len().max(1)) {
            let model = Mat4::from_scale_rotation_translation(size, turn, at);
            r.add(instance, model * r.unit_along(size));
        }
    };

    // Rocks: on the shore, half in the water, and one under it.
    let shore_rocks = [
        ([7.5, 3.0], [1.4, 1.0, 0.9], 0.4),
        ([-3.0, 6.2], [1.1, 1.3, 0.8], 1.1),
        ([4.0, -4.5], [0.9, 0.8, 0.7], 2.3),
        ([-6.5, -3.0], [1.2, 0.9, 0.6], 0.0),
        ([1.5, 1.0], [0.7, 0.6, 0.5], 0.7),
    ];
    for (i, ([x, y], scale, spin)) in shore_rocks.into_iter().enumerate() {
        let (x, y) = (x * LAKE_SCALE, y * LAKE_SCALE);
        let z = ground_height(x, y);
        rock(
            instance,
            i,
            Vec3::from_array(scale) * LAKE_SCALE.sqrt(),
            Quat::from_rotation_z(spin) * Quat::from_rotation_x(0.3 * spin),
            Vec3::new(x, y, z),
        );
    }

    pier(instance, device, queue);

    // A post rising out of the middle of the lake, so the surface has
    // something to meet and a shadow falls across it.
    let res = instance.resources_mut();
    let post = res
        .upload_mesh_data(device, &primitives::cylinder(0.12, 4.0, 16))
        .expect("post mesh");
    let wood = res
        .upload_material(Material::pbr(Colour::srgb_rgb(0.33, 0.22, 0.13), 0.0, 0.75))
        .expect("wood material");
    let (px, py) = (0.0, 0.0);
    let base = ground_height(px, py);
    instance.scene_mut().add(
        Some(post),
        Mat4::from_translation(Vec3::new(px, py, base + 2.0)),
        wood,
    );
}

/// The ground's material: Poly Haven's sandy gravel, tinted per vertex by
/// `ground_tint`. A plain earth colour stands in when the textures cannot be
/// read.
fn ground_material(
    instance: &mut ViewportInstance,
    device: &viewport_lib::gpu::Device,
    queue: &viewport_lib::gpu::Queue,
) -> viewport_lib::MaterialId {
    let res = instance.resources_mut();
    let mut upload = |name: &str, slot: TextureSlot| {
        let path = model::asset(&format!("sandy_gravel_02/sandy_gravel_02_{name}_1k.jpg"));
        let mut image = model::image(&path, slot)?;
        if slot == TextureSlot::Albedo {
            image = even_out(image);
        }
        res.upload_texture(device, queue, image).ok()
    };
    let colour = upload("diff", TextureSlot::Albedo);
    let normal = upload("nor_gl", TextureSlot::Normal);
    // Ambient occlusion, roughness and metal, packed as glTF packs them.
    let arm = upload("arm", TextureSlot::MetallicRoughness);
    let mut material = match colour {
        Some(_) => Material::pbr(Colour::linear_rgb(1.0, 1.0, 1.0), 0.0, 1.0),
        None => Material::pbr(Colour::srgb_rgb(0.52, 0.45, 0.33), 0.0, 0.92),
    };
    material.set_texture(TextureSlot::Albedo, colour);
    material.set_texture(TextureSlot::Normal, normal);
    material.set_texture(TextureSlot::MetallicRoughness, arm);
    material.set_texture(TextureSlot::Ao, arm);
    res.upload_material(material).expect("earth material")
}

/// The pier: rows of three sections of Poly Haven's modular wooden pier, end
/// to end, from the west shore out over the deep end, its legs standing in
/// the water.
fn pier(
    instance: &mut ViewportInstance,
    device: &viewport_lib::gpu::Device,
    queue: &viewport_lib::gpu::Queue,
) {
    let Some(kit) = Model::load(
        instance,
        device,
        queue,
        "modular_wooden_pier/modular_wooden_pier_1k.gltf",
    ) else {
        return;
    };
    let section = |name: &str| {
        ["section_01", "section_02", "section_03"]
            .iter()
            .any(|s| name.ends_with(s))
    };
    let (Some((lo, hi)), Some((_, deck))) =
        (kit.bounds(section), kit.bounds(|n| n.ends_with("planks")))
    else {
        return;
    };
    // The kit lays its sections out in a row along +Y; turned a quarter, the
    // row runs east, from its south end at the shore. Two rows end to end
    // reach out over the deep end.
    let shore_end = Vec3::new(0.5 * (lo.x + hi.x), lo.y, deck.z);
    let row = hi.y - lo.y;
    for k in 0..PIER_ROWS {
        let model = Mat4::from_translation(Vec2::from(PIER_START).extend(PIER_DECK))
            * Mat4::from_rotation_z(-std::f32::consts::FRAC_PI_2)
            * Mat4::from_translation(Vec3::Y * row * k as f32 - shore_end);
        kit.add_some(instance, model, section);
    }
}

/// `image` with its slow changes of brightness taken out, keeping its grain.
/// The photo is lighter at one edge than the other; repeated across the
/// ground, that shows as bands. Each texel is divided by the average round
/// it (wrapping, as the texture tiles) and scaled back to the whole image's.
fn even_out(image: TextureData) -> TextureData {
    const CELLS: usize = 8;
    let (w, h) = (image.width() as usize, image.height() as usize);
    let TexturePayload::Rgba8(px) = image.payload() else {
        return image;
    };
    if w % CELLS != 0 || h % CELLS != 0 {
        return image;
    }
    let (cw, ch) = (w / CELLS, h / CELLS);
    let mut cells = vec![Vec3::ZERO; CELLS * CELLS];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            cells[(y / ch) * CELLS + x / cw] +=
                Vec3::new(px[i] as f32, px[i + 1] as f32, px[i + 2] as f32);
        }
    }
    for c in &mut cells {
        *c /= (cw * ch) as f32;
    }
    let whole = cells.iter().sum::<Vec3>() / cells.len() as f32;
    // The average round a texel, blended between the cells' middles.
    let around = |x: usize, y: usize| {
        let fx = (x as f32 + 0.5) / cw as f32 - 0.5;
        let fy = (y as f32 + 0.5) / ch as f32 - 0.5;
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let cell = |cx: f32, cy: f32| {
            let cx = (cx as i32).rem_euclid(CELLS as i32) as usize;
            let cy = (cy as i32).rem_euclid(CELLS as i32) as usize;
            cells[cy * CELLS + cx]
        };
        let top = cell(x0, y0).lerp(cell(x0 + 1.0, y0), tx);
        let bottom = cell(x0, y0 + 1.0).lerp(cell(x0 + 1.0, y0 + 1.0), tx);
        top.lerp(bottom, ty)
    };
    let mut out = px.clone();
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let k = whole / around(x, y).max(Vec3::ONE);
            for c in 0..3 {
                out[i + c] = (px[i + c] as f32 * k[c]).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    TextureData::srgb(w as u32, h as u32, out)
}
