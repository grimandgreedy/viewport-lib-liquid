//! The scene every mode shares: flat ground under a daylight sky.

use glam::{Mat4, Quat, Vec3};

use viewport_lib::runners::ViewportInstance;
use viewport_lib::{
    Camera, Colour, EnvironmentLighting, EnvironmentOptions, LightKind, LightSource,
    LightingSettings, Material, TextureData, primitives,
};

/// Rest height of the water.
pub const WATER_LEVEL: f32 = -0.6;

/// Half the width of the water's square, centred on the origin.
pub const WATER_HALF_EXTENT: f32 = 13.0;

const GROUND_SIZE: f32 = 240.0;

/// Height of the ground, a little under the water's rest level.
const GROUND_LEVEL: f32 = -0.8;

/// A sky from a deep zenith to a pale horizon, with darker ground below, as an
/// equirectangular HDR image.
fn sky_pixels() -> (Vec<f32>, u32, u32) {
    const W: u32 = 64;
    const H: u32 = 32;
    let zenith = [0.18, 0.38, 0.85];
    let horizon = [0.85, 0.9, 0.95];
    let below = [0.22, 0.2, 0.17];
    let mut px = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        // 0 at the top row, 1 at the bottom; the horizon sits at 0.5.
        let t = y as f32 / (H - 1) as f32;
        let rgb: [f32; 3] = if t < 0.5 {
            let k = (t / 0.5).powf(2.5);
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

fn lighting() -> LightingSettings {
    let mut ls = LightingSettings::default();
    let mut sun = LightSource::default();
    sun.kind = LightKind::Directional {
        direction: sun_direction().to_array(),
    };
    ls.lights = vec![sun];
    ls.shadows.enabled = true;
    ls.shadows.cascade_count = 3;
    ls
}

/// The camera across the water from above, turned by `yaw` radians about the
/// water's centre. The frame dump turns it to sweep the
/// scene on a fixed path.
pub fn camera(yaw: f32) -> Camera {
    Camera::orbit(
        Vec3::new(0.0, 0.0, WATER_LEVEL).as_dvec3(),
        15.0,
        Quat::from_rotation_z(0.9 + yaw) * Quat::from_rotation_x(1.28),
    )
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
        .upload_mesh_data(
            device,
            &primitives::grid_plane(GROUND_SIZE, GROUND_SIZE, 1, 1),
        )
        .expect("ground mesh");
    let earth = res
        .upload_material(Material::pbr(Colour::srgb_rgb(0.52, 0.45, 0.33), 0.0, 0.92))
        .expect("earth material");
    instance.scene_mut().add(
        Some(ground),
        Mat4::from_translation(Vec3::new(0.0, 0.0, GROUND_LEVEL)),
        earth,
    );
}
