//! A floating body on a mooring: stepped under gravity and the liquid's push,
//! as a host's physics would, with a soft spring holding it near its anchor
//! (and, if it has one, its heading), so it rides the waves without drifting
//! off over a long dump.

use glam::{DVec3, Mat3, Mat4, Quat, Vec3};
use viewport_lib_liquid::{BodyMotion, GRAVITY, Hull, LiquidItem};

/// How much of each swing back to the anchor or the heading is damped.
const DAMPING: f32 = 0.6;

/// Physics steps within a frame.
const SUBSTEPS: u32 = 4;

pub struct Moored {
    hull: Hull,
    mass: f32,
    /// About the body's own axes.
    inertia: Vec3,
    /// Where the body's centre of mass rests, and how it starts turned.
    anchor: DVec3,
    start: Quat,
    /// How long the body takes to swing back to its anchor, in seconds.
    sway_period: f32,
    /// The heading it is held to, radians from +X, and how long it takes
    /// to swing back to it; `None` lets it turn freely.
    heading: Option<(f32, f32)>,
    motion: BodyMotion,
}

impl Moored {
    /// A body of `hull`, `mass` and `inertia` resting at `anchor`, turned
    /// by `start`.
    pub fn new(
        hull: Hull,
        mass: f32,
        inertia: Vec3,
        anchor: DVec3,
        start: Quat,
        sway_period: f32,
    ) -> Self {
        Self {
            hull,
            mass,
            inertia,
            anchor,
            start,
            sway_period,
            heading: None,
            motion: BodyMotion::at(anchor, start),
        }
    }

    /// Held to `heading` radians from +X, swinging back to it in `period`
    /// seconds.
    pub fn with_heading(mut self, heading: f32, period: f32) -> Self {
        self.heading = Some((heading, period));
        self
    }

    /// Back at the anchor, as it started, and still.
    pub fn reset(&mut self) {
        self.motion = BodyMotion::at(self.anchor, self.start);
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

        // The mooring pulls sideways only, so the sea alone sets how the body
        // heaves, pitches and rolls.
        let sway = std::f32::consts::TAU / self.sway_period;
        let off = (m.position - self.anchor).as_vec3() * Vec3::new(1.0, 1.0, 0.0);
        let drift = m.velocity * Vec3::new(1.0, 1.0, 0.0);
        let mooring = -(off * sway * sway + drift * 2.0 * DAMPING * sway) * self.mass;

        let r = Mat3::from_quat(m.orientation);
        let mut torque = push.torque;
        if let Some((heading, period)) = self.heading {
            let bow = r * Vec3::X;
            let off = wrap(bow.y.atan2(bow.x) - heading);
            let yaw = std::f32::consts::TAU / period;
            torque.z -= (off * yaw * yaw + m.spin.z * 2.0 * DAMPING * yaw) * self.inertia.z;
        }

        m.velocity += ((push.force + mooring) / self.mass - Vec3::Z * GRAVITY) * dt;
        m.spin += r * ((r.transpose() * torque) / self.inertia) * dt;
        m.position += (m.velocity * dt).as_dvec3();
        let turn = m.spin * dt;
        if turn.length_squared() > 0.0 {
            m.orientation = (Quat::from_scaled_axis(turn) * m.orientation).normalize();
        }
    }

    /// Where the body is, as a transform of its centre of mass.
    pub fn transform(&self) -> Mat4 {
        Mat4::from_rotation_translation(self.motion.orientation, self.motion.position.as_vec3())
    }
}

/// `a` brought into `-pi..pi`.
fn wrap(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}
