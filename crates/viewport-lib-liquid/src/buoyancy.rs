//! Floating: the force and turn a body of liquid puts on something partly in
//! it.
//!
//! A [`Hull`] is a set of points spread through a floating thing's volume,
//! each standing for a slice of it. For each point the liquid's surface as
//! drawn is looked up; the share of the slice under it is lifted by the
//! weight of the liquid it pushes aside, and dragged towards the liquid's own
//! motion. The sum is a force and a turn about the body's position, which
//! the host's physics applies. Nothing here steps a body: that stays with the
//! host.

use glam::{DVec3, Quat, Vec3};

use crate::item::LiquidItem;

/// Acceleration due to gravity, in world units per second squared, along
/// `-Z`.
pub const GRAVITY: f32 = 9.81;

/// One point of a hull: a slice of the body's volume around `offset`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HullPoint {
    /// Where the slice's middle is, in the body's own frame.
    pub offset: Vec3,
    /// The slice's volume.
    pub volume: f32,
    /// The slice's height: it goes under over this much depth, rather than
    /// all at once, so a body settles smoothly.
    pub height: f32,
}

/// The points a floating body is sampled at. More points follow the
/// surface's shape more closely and cost more.
#[derive(Clone, Debug, PartialEq)]
pub struct Hull {
    points: Vec<HullPoint>,
}

impl Hull {
    pub fn new(points: Vec<HullPoint>) -> Self {
        Self { points }
    }

    /// A box of `size` centred on the body's position, filled with
    /// `cells[0] x cells[1] x cells[2]` points.
    pub fn boxed(size: Vec3, cells: [u32; 3]) -> Self {
        let [nx, ny, nz] = cells.map(|c| c.max(1));
        let cell = size / Vec3::new(nx as f32, ny as f32, nz as f32);
        let volume = cell.x * cell.y * cell.z;
        let mut points = Vec::with_capacity((nx * ny * nz) as usize);
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let at = Vec3::new(i as f32 + 0.5, j as f32 + 0.5, k as f32 + 0.5);
                    points.push(HullPoint {
                        offset: at * cell - size * 0.5,
                        volume,
                        height: cell.z,
                    });
                }
            }
        }
        Self { points }
    }

    /// A cylinder of `radius` and `length` along the body's own Z, centred on
    /// its position: a barrel, a log, a buoy. `across` points span its
    /// width each way and `along` its length; the points are those of a box
    /// that fall inside the round, weighted so they hold the cylinder's volume.
    pub fn cylinder(radius: f32, length: f32, across: u32, along: u32) -> Self {
        let n = across.max(1);
        let box_points = Self::boxed(Vec3::new(2.0 * radius, 2.0 * radius, length), [n, n, along]);
        let inside: Vec<HullPoint> = box_points
            .points
            .into_iter()
            .filter(|p| p.offset.truncate().length() <= radius)
            .collect();
        let held: f32 = inside.iter().map(|p| p.volume).sum();
        let scale = std::f32::consts::PI * radius * radius * length / held.max(f32::EPSILON);
        let points = inside
            .into_iter()
            .map(|p| HullPoint {
                volume: p.volume * scale,
                ..p
            })
            .collect();
        Self { points }
    }

    pub fn points(&self) -> &[HullPoint] {
        &self.points
    }

    pub fn volume(&self) -> f32 {
        self.points.iter().map(|p| p.volume).sum()
    }
}

/// Where a floating body is and how it is moving.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyMotion {
    pub position: DVec3,
    pub orientation: Quat,
    /// World units per second.
    pub velocity: Vec3,
    /// Radians per second about each world axis.
    pub spin: Vec3,
}

impl BodyMotion {
    /// A body at rest at `position`, turned by `orientation`.
    pub fn at(position: DVec3, orientation: Quat) -> Self {
        Self {
            position,
            orientation,
            velocity: Vec3::ZERO,
            spin: Vec3::ZERO,
        }
    }
}

/// What the liquid does to a body this step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LiquidPush {
    /// Lift and drag together.
    pub force: Vec3,
    /// About the body's position.
    pub torque: Vec3,
    /// How much of the hull's volume is under the surface.
    pub submerged: f32,
}

/// Drag on a submerged slice, per second, as a share of the mass of liquid
/// it pushes aside: water's, and how much more a fully thick liquid drags.
const DRAG: f32 = 1.2;
const THICK_DRAG: f32 = 8.0;

impl LiquidItem {
    /// Whether `point` is under the surface as drawn.
    pub fn contains(&self, point: Vec3) -> bool {
        self.depth_at(point).is_some_and(|d| d > 0.0)
    }

    /// The force and turn this body of liquid puts on `hull`, moving as
    /// `body`, at the item's time: lift from the liquid each slice pushes
    /// aside, and drag on each slice towards the liquid's flow, more in a
    /// thick liquid. Slices outside the body of liquid feel nothing.
    pub fn push_on(&self, hull: &Hull, body: &BodyMotion) -> LiquidPush {
        let density = self.dynamics.density;
        let drag = DRAG + THICK_DRAG * self.dynamics.viscosity.clamp(0.0, 1.0);
        let mut out = LiquidPush::default();
        for point in hull.points() {
            let arm = body.orientation * point.offset;
            let world = body.position + arm.as_dvec3();
            let at = world.as_vec3();
            let Some(surface) = self.surface_at(at.truncate()) else {
                continue;
            };
            let depth = surface.height - at.z;
            let share = (depth / point.height.max(1.0e-4) + 0.5).clamp(0.0, 1.0);
            if share <= 0.0 {
                continue;
            }
            let displaced = density * point.volume * share;
            let lift = Vec3::Z * (displaced * GRAVITY);
            let flow = self.flow_at(at.truncate()).unwrap_or_default();
            let moving = body.velocity + body.spin.cross(arm);
            let slip = moving - flow.extend(0.0);
            let force = lift - slip * (drag * displaced);
            out.force += force;
            out.torque += arm.cross(force);
            out.submerged += point.volume * share;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waves::WaveSet;
    use glam::{DVec2, Mat3, Vec2};

    /// A box of `size` and `density`, stepped under gravity and the liquid's
    /// push for `seconds`, as a host's physics would.
    fn float(
        item: &LiquidItem,
        size: Vec3,
        density: f32,
        start: BodyMotion,
        seconds: f32,
    ) -> BodyMotion {
        let hull = Hull::boxed(size, [4, 4, 4]);
        let mass = density * hull.volume();
        let inertia = Vec3::new(
            size.y * size.y + size.z * size.z,
            size.x * size.x + size.z * size.z,
            size.x * size.x + size.y * size.y,
        ) * (mass / 12.0);
        let dt = 1.0 / 240.0;
        let mut body = start;
        for _ in 0..(seconds / dt) as u32 {
            let push = item.push_on(&hull, &body);
            let force = push.force - Vec3::Z * (mass * GRAVITY);
            body.velocity += force / mass * dt;
            let r = Mat3::from_quat(body.orientation);
            let local = r.transpose() * push.torque;
            body.spin += r * (local / inertia) * dt;
            body.position += (body.velocity * dt).as_dvec3();
            let turn = body.spin * dt;
            if turn.length_squared() > 0.0 {
                body.orientation = (Quat::from_scaled_axis(turn) * body.orientation).normalize();
            }
        }
        body
    }

    fn lake() -> LiquidItem {
        LiquidItem::patch(DVec2::ZERO, Vec2::splat(20.0), WaveSet::new(0.0))
    }

    #[test]
    fn a_cylinder_holds_its_volume_inside_its_round() {
        let (radius, length) = (0.4, 1.2);
        let hull = Hull::cylinder(radius, length, 6, 4);
        let volume = std::f32::consts::PI * radius * radius * length;
        assert!((hull.volume() - volume).abs() < 1.0e-4 * volume);
        for p in hull.points() {
            assert!(p.offset.truncate().length() <= radius);
            assert!(p.offset.z.abs() <= 0.5 * length);
        }
    }

    #[test]
    fn a_cylinder_floats_as_deep_as_its_density_says() {
        // Upright and half as dense as water: half its length under.
        let hull = Hull::cylinder(0.4, 1.0, 6, 8);
        let mass = 500.0 * hull.volume();
        let mut body = BodyMotion::at(DVec3::new(0.0, 0.0, 0.3), Quat::IDENTITY);
        let dt = 1.0 / 240.0;
        let item = lake();
        for _ in 0..(12.0 / dt) as u32 {
            let push = item.push_on(&hull, &body);
            body.velocity += (push.force / mass - Vec3::Z * GRAVITY) * dt;
            body.position += (body.velocity * dt).as_dvec3();
        }
        assert!(
            body.position.z.abs() < 0.02,
            "middle at {}",
            body.position.z
        );
    }

    #[test]
    fn a_box_floats_as_deep_as_its_density_says() {
        // Half as dense as water: half under.
        let size = Vec3::new(1.0, 1.0, 0.6);
        let start = BodyMotion::at(DVec3::new(0.0, 0.0, 0.5), Quat::IDENTITY);
        let body = float(&lake(), size, 500.0, start, 12.0);
        let bottom = body.position.z as f32 - 0.3;
        assert!((bottom + 0.3).abs() < 0.02, "bottom at {bottom}");
        assert!(body.velocity.length() < 0.02);
    }

    #[test]
    fn denser_liquid_floats_it_higher() {
        let size = Vec3::new(1.0, 1.0, 0.6);
        let start = BodyMotion::at(DVec3::new(0.0, 0.0, 0.5), Quat::IDENTITY);
        let water = float(&lake(), size, 500.0, start, 8.0);
        let mut dense = lake();
        dense.dynamics.density = 2700.0;
        let dense = float(&dense, size, 500.0, start, 8.0);
        assert!(dense.position.z > water.position.z + 0.15);
    }

    #[test]
    fn a_tilted_raft_rights_itself() {
        let size = Vec3::new(2.4, 1.4, 0.25);
        let start = BodyMotion::at(DVec3::new(0.0, 0.0, 0.0), Quat::from_rotation_x(0.4));
        let body = float(&lake(), size, 600.0, start, 10.0);
        let up = body.orientation * Vec3::Z;
        assert!(up.z > 0.995, "still tilted: {up}");
    }

    #[test]
    fn nothing_pushes_outside_the_body() {
        let hull = Hull::boxed(Vec3::ONE, [2, 2, 2]);
        let body = BodyMotion::at(DVec3::new(50.0, 0.0, -1.0), Quat::IDENTITY);
        assert_eq!(lake().push_on(&hull, &body), LiquidPush::default());
        assert!(!lake().contains(Vec3::new(50.0, 0.0, -1.0)));
        assert!(lake().contains(Vec3::new(0.0, 0.0, -1.0)));
    }

    #[test]
    fn a_boxed_hull_fills_its_box() {
        let hull = Hull::boxed(Vec3::new(2.0, 1.0, 0.5), [4, 2, 2]);
        assert_eq!(hull.points().len(), 16);
        assert!((hull.volume() - 1.0).abs() < 1.0e-5);
        let centre: Vec3 = hull.points().iter().map(|p| p.offset).sum();
        assert!(centre.length() < 1.0e-5);
    }
}
