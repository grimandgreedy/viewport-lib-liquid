//! A boat running a loop round the lake, for the modes that need a wake: the
//! ocean's Dutch ship at a small size, moved along an ellipse, pushing the
//! water aside as three balls in a row.

use glam::{Mat4, Quat, Vec3};
use viewport_lib::runners::ViewportInstance;
use viewport_lib_liquid::Disturber;

use crate::model::{Model, Placed};
use crate::stage::WATER_LEVEL;

/// The loop: an ellipse east of the basin's middle. Its west end, at
/// `x = -5`, keeps the ship and its yards about three metres clear of the
/// pier's end, and its south side passes the rocks there.
const LOOP: [f32; 2] = [8.0, 6.0];
const LOOP_CENTRE: Vec3 = Vec3::new(3.0, 0.0, 0.0);

/// The hull's length, bow to stern.
const HULL_LENGTH: f32 = 5.25;

pub struct Boat {
    /// The model and the transform that sets it bow forward along +X, at the
    /// hull's size, its water line at the origin. `None` when its asset
    /// could not be read: the wake still runs.
    hull: Option<(Placed, Mat4)>,
    pub on: bool,
    /// Metres per second along the loop.
    pub speed: f32,
}

impl Boat {
    /// A boat drawn as `ship`, the Dutch ship; without it the wake still
    /// runs.
    pub fn build(instance: &mut ViewportInstance, ship: Option<&Model>) -> Self {
        let hull = ship.and_then(|model| {
            // The ship lies along X with its bow towards +X, and its origin
            // on its water line.
            let (lo, hi) = model.bounds(|name| name.ends_with("hull"))?;
            let scale = HULL_LENGTH / (hi.x - lo.x);
            let fit = Mat4::from_scale(Vec3::splat(scale))
                * Mat4::from_translation(Vec3::new(
                    -0.5 * (lo.x + hi.x),
                    -0.5 * (lo.y + hi.y),
                    0.0,
                ));
            Some((model.add(instance, Mat4::IDENTITY), fit))
        });
        Self {
            hull,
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
        if let Some((placed, _)) = &self.hull {
            placed.set_visible(instance, visible && self.on);
        }
    }

    /// Move the boat's mesh to where it is at `time`.
    pub fn place(&self, instance: &mut ViewportInstance, time: f32) {
        let Some((placed, fit)) = &self.hull else {
            return;
        };
        let (p, heading, _) = self.at(time);
        let model = Mat4::from_translation(p) * Mat4::from_quat(Quat::from_rotation_z(heading));
        placed.place(instance, model * *fit);
    }
}
