//! A boat running a loop round the lake, for the modes that need a wake: a
//! flattened capsule moved along an ellipse, pushing the water aside as three
//! balls in a row.

use glam::{Mat4, Quat, Vec3};
use viewport_lib::runners::ViewportInstance;
use viewport_lib::{Colour, Material, NodeId, primitives};
use viewport_lib_liquid::Disturber;

use crate::stage::WATER_LEVEL;

/// The loop: an ellipse east of the basin's middle. Its west end, at
/// `x = -5`, keeps the boat about three metres clear of the pier's end, and
/// its south side passes the rocks there.
const LOOP: [f32; 2] = [8.0, 6.0];
const LOOP_CENTRE: Vec3 = Vec3::new(3.0, 0.0, 0.0);

/// The hull's length, bow to stern, and its beam.
const HULL_LENGTH: f32 = 5.25;
const HULL_BEAM: f32 = 1.8;

pub struct Boat {
    node: NodeId,
    pub on: bool,
    /// Metres per second along the loop.
    pub speed: f32,
}

impl Boat {
    pub fn build(instance: &mut ViewportInstance, device: &viewport_lib::gpu::Device) -> Self {
        let res = instance.resources_mut();
        let hull = res
            .upload_mesh_data(
                device,
                &primitives::capsule(HULL_BEAM / 2.0, HULL_LENGTH - HULL_BEAM, 24, 12),
            )
            .expect("hull mesh");
        let paint = res
            .upload_material(Material::pbr(Colour::srgb_rgb(0.85, 0.82, 0.74), 0.0, 0.6))
            .expect("hull material");
        let node = instance.scene_mut().add(Some(hull), Mat4::IDENTITY, paint);
        Self {
            node,
            on: true,
            speed: 2.4,
        }
    }

    /// The boat's middle, heading and velocity at `time`. It keeps about
    /// `speed` all round the loop.
    fn at(&self, time: f32) -> (Vec3, f32, Vec3) {
        let [a, b] = LOOP;
        let around = (0.5 * (a * a + b * b)).sqrt();
        let w = self.speed / around;
        let th = w * time;
        let p = LOOP_CENTRE + Vec3::new(a * th.cos(), b * th.sin(), WATER_LEVEL);
        let v = Vec3::new(-a * w * th.sin(), b * w * th.cos(), 0.0);
        (p, v.y.atan2(v.x), v)
    }

    /// The hull as three balls, bow to stern, the middle one broadest; none
    /// when the boat is off.
    pub fn disturbers(&self, time: f32) -> Vec<Disturber> {
        if !self.on {
            return Vec::new();
        }
        let (p, heading, v) = self.at(time);
        let along = Vec3::new(heading.cos(), heading.sin(), 0.0);
        [(1.65, 0.45), (0.0, 0.6), (-1.65, 0.45)]
            .into_iter()
            .map(|(offset, radius)| Disturber {
                position: (p + along * offset).as_dvec3(),
                radius,
                velocity: v,
            })
            .collect()
    }

    pub fn set_visible(&self, instance: &mut ViewportInstance, visible: bool) {
        instance
            .scene_mut()
            .set_visible(self.node, visible && self.on);
    }

    /// Move the boat's mesh to where it is at `time`.
    pub fn place(&self, instance: &mut ViewportInstance, time: f32) {
        let (p, heading, _) = self.at(time);
        // The capsule lies along Z; turn it onto its side along the heading
        // and flatten it into a hull.
        let model = Mat4::from_translation(p + Vec3::Z * 0.05)
            * Mat4::from_quat(Quat::from_rotation_z(heading))
            * Mat4::from_scale(Vec3::new(1.0, 1.0, 0.4))
            * Mat4::from_quat(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        instance.scene_mut().set_local_transform(self.node, model);
    }
}
