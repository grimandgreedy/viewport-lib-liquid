//! The scene every mode shares: a basin cut into rolling ground, rocks on the
//! shore and in the water, and a post standing in the middle, under a
//! daylight sky.
//!
//! The basin has a deep end, a shallow end and sloped sides, so the modes
//! have depth, shore and things under the surface to show.

use glam::{Mat4, Quat, Vec3};

use viewport_lib::runners::ViewportInstance;
use viewport_lib::{
    Camera, Colour, EnvironmentLighting, EnvironmentOptions, LightKind, LightSource,
    LightingSettings, LookAngles, Material, MeshData, Pose, TextureData, primitives,
};

/// Rest height of the water in the basin.
pub const WATER_LEVEL: f32 = -0.6;

/// Half the width of the water's square, centred on the basin.
pub const WATER_HALF_EXTENT: f32 = 13.0;

const GROUND_SIZE: f32 = 240.0;

const GROUND_CELLS: u32 = 480;

/// Ground height at `(x, y)`: rolling land with an oval basin at the origin,
/// deeper towards `-x`.
pub fn ground_height(x: f32, y: f32) -> f32 {
    let r = basin_radius(x, y);
    let inside = 1.0 - smoothstep(4.0, 11.0, r);
    let depth = 1.8 + 1.2 * smoothstep(6.0, -6.0, x);
    let floor = 0.12 * (0.7 * x).sin() * (0.5 * y + 0.3).cos();
    let land = 0.35 * (0.21 * x + 0.4).sin() * (0.17 * y).sin() * smoothstep(11.0, 18.0, r);
    -depth * inside + floor * inside + land
}

/// The basin's distance measure: 1 apart along `x`, squeezed along `y`.
fn basin_radius(x: f32, y: f32) -> f32 {
    (x * x + (y * 1.3) * (y * 1.3)).sqrt()
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn ground_mesh() -> MeshData {
    let mut mesh = primitives::grid_plane(GROUND_SIZE, GROUND_SIZE, GROUND_CELLS, GROUND_CELLS);
    let e = 0.05;
    for (p, n) in mesh.positions.iter_mut().zip(mesh.normals.iter_mut()) {
        let (x, y) = (p[0], p[1]);
        p[2] = ground_height(x, y);
        let dx = ground_height(x + e, y) - ground_height(x - e, y);
        let dy = ground_height(x, y + e) - ground_height(x, y - e);
        *n = Vec3::new(-dx, -dy, 2.0 * e).normalize().to_array();
    }
    mesh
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
    /// A person standing at the lake's east shore, the eye 1.8 m above the
    /// water, looking across it (west) and towards the sun.
    WalkLake,
    WalkLakeSun,
}

impl View {
    pub const ALL: [View; 6] = [
        View::Home,
        View::Shore,
        View::Wade,
        View::Ripples,
        View::WalkLake,
        View::WalkLakeSun,
    ];

    pub fn name(self) -> &'static str {
        match self {
            View::Home => "home",
            View::Shore => "shore",
            View::Wade => "wade",
            View::Ripples => "ripples",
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
            View::Home => (Vec3::new(0.0, 0.0, WATER_LEVEL), 15.0, 0.9, 1.28),
            View::Shore => (lake(4.0, -2.0), 6.5, 0.2, 1.36),
            View::Wade => (lake(3.0, 0.5), 6.5, 1.57, 1.25),
            View::Ripples => (lake(1.5, 0.5), 11.0, 0.5, 0.95),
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
    Vec3::new(x, y, WATER_LEVEL)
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
        let shore = |look: f32| (Vec3::new(10.5, 0.0, WATER_LEVEL + EYE_HEIGHT), look);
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
    let (sky, w, h) = sky_pixels();
    let env = instance
        .renderer_mut()
        .upload_environment(
            device,
            queue,
            TextureData::hdr(w, h, sky),
            EnvironmentOptions::default(),
        )
        .expect("sky environment");
    let effects = instance.effects_mut();
    effects.lighting = lighting();
    effects.environment = Some(EnvironmentLighting::new(env));

    let res = instance.resources_mut();
    let ground = res
        .upload_mesh_data(device, &ground_mesh())
        .expect("ground mesh");
    let rock = res
        .upload_mesh_data(device, &primitives::icosphere(1.0, 2))
        .expect("rock mesh");
    let post = res
        .upload_mesh_data(device, &primitives::cylinder(0.12, 4.0, 16))
        .expect("post mesh");
    let earth = res
        .upload_material(Material::pbr(Colour::srgb_rgb(0.52, 0.45, 0.33), 0.0, 0.92))
        .expect("earth material");
    let stone = res
        .upload_material(Material::pbr(Colour::srgb_rgb(0.42, 0.41, 0.4), 0.0, 0.8))
        .expect("stone material");
    let wood = res
        .upload_material(Material::pbr(Colour::srgb_rgb(0.33, 0.22, 0.13), 0.0, 0.75))
        .expect("wood material");

    let scene = instance.scene_mut();
    scene.add(Some(ground), Mat4::IDENTITY, earth);

    // Rocks: on the shore, half in the water, and one under it.
    let rocks = [
        ([7.5, 3.0], [1.4, 1.0, 0.9], 0.4),
        ([-3.0, 6.2], [1.1, 1.3, 0.8], 1.1),
        ([4.0, -4.5], [0.9, 0.8, 0.7], 2.3),
        ([-6.5, -3.0], [1.2, 0.9, 0.6], 0.0),
        ([1.5, 1.0], [0.7, 0.6, 0.5], 0.7),
    ];
    for ([x, y], scale, spin) in rocks {
        let z = ground_height(x, y);
        let model = Mat4::from_scale_rotation_translation(
            Vec3::from_array(scale),
            Quat::from_rotation_z(spin) * Quat::from_rotation_x(0.3 * spin),
            Vec3::new(x, y, z),
        );
        scene.add(Some(rock), model, stone);
    }

    // A post rising out of the deep end, so the surface has something to
    // meet.
    let (px, py) = (-2.5, -1.0);
    let base = ground_height(px, py);
    scene.add(
        Some(post),
        Mat4::from_translation(Vec3::new(px, py, base + 2.0)),
        wood,
    );
}
