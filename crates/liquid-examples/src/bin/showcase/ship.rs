//! A ship riding the sea: Poly Haven's Dutch ship, floated on the liquid's
//! push.
//!
//! The ship's buoyancy is a box of hull points the size of its hull below
//! the deck, with the centre of mass low in it, as ballast keeps a real ship
//! upright. It is moored, near its anchor and its heading.

use glam::{DVec3, Mat4, Quat, Vec2, Vec3};
use viewport_lib::runners::ViewportInstance;
use viewport_lib_liquid::{Hull, HullPoint, LiquidItem};

use crate::model::{Model, Placed};
use crate::moored::Moored;

/// The Dutch ship's file under `assets/`.
pub const SHIP: &str = "dutch_ship_medium/dutch_ship_medium_1k.gltf";

/// The ship's average density against water's 1000 kg/m^3: half its hull
/// box under water, so it floats at the model's waterline.
const DENSITY: f32 = 500.0;

/// Share of the hull's length and beam the buoyancy box covers. The hull
/// narrows to the bow and stern, so a box as long as the hull floats it too
/// high there.
const BOX_SHARE: Vec2 = Vec2::new(0.8, 0.85);

/// How long the ship takes to swing back to its anchor, and to its heading,
/// in seconds.
const SWAY_PERIOD: f32 = 25.0;
const YAW_PERIOD: f32 = 30.0;

pub struct Ship {
    placed: Placed,
    /// From the ship's centre of mass to the model's origin.
    to_model: Mat4,
    body: Moored,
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
        let body = Moored::new(
            hull,
            mass,
            inertia,
            anchor + centre.as_dvec3(),
            Quat::from_rotation_z(heading),
            SWAY_PERIOD,
        )
        .with_heading(heading, YAW_PERIOD);
        Some(Self {
            placed: model.add(instance, Mat4::IDENTITY),
            to_model: Mat4::from_translation(-centre),
            body,
        })
    }

    /// Back at the anchor, level and still.
    pub fn reset(&mut self) {
        self.body.reset();
    }

    pub fn set_visible(&self, instance: &mut ViewportInstance, visible: bool) {
        self.placed.set_visible(instance, visible);
    }

    /// Ride `liquid` for `dt` seconds.
    pub fn step(&mut self, liquid: &LiquidItem, dt: f32) {
        self.body.step(liquid, dt);
    }

    pub fn place(&self, instance: &mut ViewportInstance) {
        self.placed
            .place(instance, self.body.transform() * self.to_model);
    }
}
