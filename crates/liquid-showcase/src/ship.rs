//! A ship riding the sea: Poly Haven's Dutch ship, floated on the liquid's
//! push.
//!
//! The ship's buoyancy is a box of hull points the size of its hull below
//! the deck, with the centre of mass low in it, as ballast keeps a real ship
//! upright. It is moored: a soft spring holds it near its anchor and its
//! heading, so it rides the waves without drifting off over a long dump.

use glam::{DVec3, Mat3, Mat4, Quat, Vec2, Vec3};
use viewport_lib::runners::ViewportInstance;
use viewport_lib_liquid::{BodyMotion, GRAVITY, Hull, HullPoint, LiquidItem};

use crate::model::{Model, Placed};

/// The Dutch ship's file under `assets/`.
pub const SHIP: &str = "dutch_ship_medium/dutch_ship_medium_1k.gltf";

/// The ship's average density against water's 1000 kg/m^3: half its hull
/// box under water, so it floats at the model's waterline.
const DENSITY: f32 = 500.0;

/// Share of the hull's length and beam the buoyancy box covers. The hull
/// narrows to the bow and stern, so a box as long as the hull floats it too
/// high there.
const BOX_SHARE: Vec2 = Vec2::new(0.8, 0.85);

/// The mooring: how long the ship takes to swing back to its anchor, and to
/// its heading, in seconds, and how much of each swing is damped.
const SWAY_PERIOD: f32 = 25.0;
const YAW_PERIOD: f32 = 30.0;
const MOORING_DAMPING: f32 = 0.6;

/// Physics steps within a frame.
const SUBSTEPS: u32 = 4;

pub struct Ship {
    placed: Placed,
    /// From the ship's centre of mass to the model's origin.
    to_model: Mat4,
    hull: Hull,
    mass: f32,
    /// About the ship's own axes.
    inertia: Vec3,
    anchor: DVec3,
    heading: f32,
    motion: BodyMotion,
}

impl Ship {
    /// Place `model`, the Dutch ship, in `instance`, moored at `anchor` (on
    /// the water line) with its bow along `heading` radians from +X.
    pub fn new(
        instance: &mut ViewportInstance,
        model: &Model,
        anchor: DVec3,
        heading: f32,
    ) -> Option<Self> {
        // The hull's extent sets the buoyancy box; the masts and sails stand
        // above it and are left out.
        let Some((lo, hi)) = model.bounds(|name| name.ends_with("hull")) else {
            eprintln!("ship: no hull mesh");
            return None;
        };
        // The model's origin is its water line. The box runs from the keel
        // as far above the water as below, and the centre of mass sits a
        // quarter of the way up it, below the water, so the ship rights itself.
        let draft = -lo.z;
        let size = ((hi - lo).truncate() * BOX_SHARE).extend(2.0 * draft);
        let centre = Vec3::new(
            0.5 * (lo.x + hi.x),
            0.5 * (lo.y + hi.y),
            lo.z + 0.25 * size.z,
        );
        let lift = Vec3::new(0.0, 0.0, 0.25 * size.z);
        let points = Hull::boxed(size, [9, 3, 4])
            .points()
            .iter()
            .map(|p| HullPoint {
                offset: p.offset + lift,
                ..*p
            })
            .collect();
        let hull = Hull::new(points);
        let mass = DENSITY * hull.volume();
        let s = size * size;
        let inertia = Vec3::new(s.y + s.z, s.x + s.z, s.x + s.y) * (mass / 12.0);

        let mut ship = Self {
            placed: model.add(instance, Mat4::IDENTITY),
            to_model: Mat4::from_translation(-centre),
            hull,
            mass,
            inertia,
            anchor: anchor + centre.as_dvec3(),
            heading,
            motion: BodyMotion::at(DVec3::ZERO, Quat::IDENTITY),
        };
        ship.reset();
        Some(ship)
    }

    /// Back at the anchor, level and still.
    pub fn reset(&mut self) {
        self.motion = BodyMotion::at(self.anchor, Quat::from_rotation_z(self.heading));
    }

    pub fn set_visible(&self, instance: &mut ViewportInstance, visible: bool) {
        self.placed.set_visible(instance, visible);
    }

    /// Ride `liquid` for `dt` seconds.
    pub fn step(&mut self, liquid: &LiquidItem, dt: f32) {
        let h = dt / SUBSTEPS as f32;
        for _ in 0..SUBSTEPS {
            self.substep(liquid, h);
        }
    }

    fn substep(&mut self, liquid: &LiquidItem, dt: f32) {
        let push = liquid.push_on(&self.hull, &self.motion);
        let m = &mut self.motion;

        // The mooring pulls sideways only, so the sea alone sets how the ship
        // heaves, pitches and rolls.
        let sway = std::f32::consts::TAU / SWAY_PERIOD;
        let off = (m.position - self.anchor).as_vec3() * Vec3::new(1.0, 1.0, 0.0);
        let drift = m.velocity * Vec3::new(1.0, 1.0, 0.0);
        let mooring = -(off * sway * sway + drift * 2.0 * MOORING_DAMPING * sway) * self.mass;

        let r = Mat3::from_quat(m.orientation);
        let bow = r * Vec3::X;
        let yaw_off = wrap(bow.y.atan2(bow.x) - self.heading);
        let yaw = std::f32::consts::TAU / YAW_PERIOD;
        let yaw_torque =
            -(yaw_off * yaw * yaw + m.spin.z * 2.0 * MOORING_DAMPING * yaw) * self.inertia.z;

        m.velocity += ((push.force + mooring) / self.mass - Vec3::Z * GRAVITY) * dt;
        let torque = push.torque + Vec3::Z * yaw_torque;
        m.spin += r * ((r.transpose() * torque) / self.inertia) * dt;
        m.position += (m.velocity * dt).as_dvec3();
        let turn = m.spin * dt;
        if turn.length_squared() > 0.0 {
            m.orientation = (Quat::from_scaled_axis(turn) * m.orientation).normalize();
        }
    }

    pub fn place(&self, instance: &mut ViewportInstance) {
        let body = Mat4::from_rotation_translation(
            self.motion.orientation,
            self.motion.position.as_vec3(),
        );
        self.placed.place(instance, body * self.to_model);
    }
}

/// `a` brought into `-pi..pi`.
fn wrap(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}
