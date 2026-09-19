//! Floating: crates and a raft riding the lake's waves. Each is a hull of
//! points pushed by the surface as it is drawn; the showcase steps the bodies
//! itself, as a host's physics would.

use eframe::egui;
use glam::{DVec2, DVec3, Mat3, Mat4, Quat, Vec2, Vec3};
use viewport_lib::runners::ViewportInstance;
use viewport_lib::{Colour, FrameData, Material, NodeId, primitives};
use viewport_lib_liquid::{BodyMotion, GRAVITY, Hull, LiquidItem, LiquidKind, Patch, WaveSet};

use super::look_ui;
use super::wave_ui;
use crate::stage::{WATER_HALF_EXTENT, WATER_LEVEL};

const CELLS: u32 = 256;

/// Seconds per physics step.
const SUBSTEP: f32 = 1.0 / 240.0;

const CRATE: Vec3 = Vec3::new(0.6, 0.6, 0.6);
const RAFT: Vec3 = Vec3::new(2.4, 1.4, 0.25);
/// Kilograms per cubic metre: an empty crate is mostly air, and a raft is
/// solid logs. A solid cube half as dense as water floats corner up; a
/// crate this light floats flat.
const CRATE_DENSITY: f32 = 180.0;
const RAFT_DENSITY: f32 = 600.0;

/// Where the lake's crates start.
const LAKE_CRATES: [[f32; 2]; 5] = [
    [4.0, 0.5],
    [-4.5, 0.0],
    [-3.5, 4.4],
    [2.0, -5.0],
    [6.8, -1.0],
];
const RAFT_AT: [f32; 2] = [0.5, -1.0];

struct Body {
    hull: Hull,
    mass: f32,
    /// About the body's own axes.
    inertia: Vec3,
    motion: BodyMotion,
    start: BodyMotion,
    node: NodeId,
}

impl Body {
    fn new(size: Vec3, density: f32, cells: [u32; 3], start: BodyMotion, node: NodeId) -> Self {
        let hull = Hull::boxed(size, cells);
        let mass = density * hull.volume();
        let inertia = Vec3::new(
            size.y * size.y + size.z * size.z,
            size.x * size.x + size.z * size.z,
            size.x * size.x + size.y * size.y,
        ) * (mass / 12.0);
        Self {
            hull,
            mass,
            inertia,
            motion: start,
            start,
            node,
        }
    }

    /// One physics step under gravity and `liquid`'s push.
    fn step(&mut self, liquid: &LiquidItem, dt: f32) {
        let push = liquid.push_on(&self.hull, &self.motion);
        let m = &mut self.motion;
        m.velocity += (push.force / self.mass - Vec3::Z * GRAVITY) * dt;
        let r = Mat3::from_quat(m.orientation);
        let local = r.transpose() * push.torque;
        m.spin += r * (local / self.inertia) * dt;
        m.position += (m.velocity * dt).as_dvec3();
        let turn = m.spin * dt;
        if turn.length_squared() > 0.0 {
            m.orientation = (Quat::from_scaled_axis(turn) * m.orientation).normalize();
        }
    }

    fn model(&self) -> Mat4 {
        Mat4::from_rotation_translation(self.motion.orientation, self.motion.position.as_vec3())
    }
}

pub struct Floating {
    pub kind: LiquidKind,
    pub set: WaveSet,
    bodies: Vec<Body>,
    /// The time the bodies have been stepped to.
    time: Option<f32>,
}

impl Floating {
    pub fn build(instance: &mut ViewportInstance, device: &viewport_lib::gpu::Device) -> Self {
        let res = instance.resources_mut();
        let crate_mesh = res
            .upload_mesh_data(device, &primitives::cuboid(CRATE.x, CRATE.y, CRATE.z))
            .expect("crate mesh");
        let raft_mesh = res
            .upload_mesh_data(device, &primitives::cuboid(RAFT.x, RAFT.y, RAFT.z))
            .expect("raft mesh");
        let crate_wood = res
            .upload_material(Material::pbr(Colour::srgb_rgb(0.72, 0.55, 0.33), 0.0, 0.8))
            .expect("crate material");
        let logs = res
            .upload_material(Material::pbr(Colour::srgb_rgb(0.4, 0.27, 0.15), 0.0, 0.85))
            .expect("raft material");
        let scene = instance.scene_mut();
        let mut bodies = Vec::new();
        for [x, y] in LAKE_CRATES {
            let start = BodyMotion::at(
                DVec3::new(x as f64, y as f64, WATER_LEVEL as f64 + 0.1),
                Quat::from_rotation_z(x + y),
            );
            let node = scene.add(Some(crate_mesh), Mat4::IDENTITY, crate_wood);
            bodies.push(Body::new(CRATE, CRATE_DENSITY, [3, 3, 3], start, node));
        }
        let start = BodyMotion::at(
            DVec3::new(
                RAFT_AT[0] as f64,
                RAFT_AT[1] as f64,
                WATER_LEVEL as f64 + 0.05,
            ),
            Quat::from_rotation_z(0.3),
        );
        let node = scene.add(Some(raft_mesh), Mat4::IDENTITY, logs);
        bodies.push(Body::new(RAFT, RAFT_DENSITY, [6, 4, 2], start, node));
        Self {
            kind: LiquidKind::water(),
            set: wave_ui::calm(),
            bodies,
            time: None,
        }
    }

    pub fn set_visible(&self, instance: &mut ViewportInstance, visible: bool) {
        let scene = instance.scene_mut();
        for body in &self.bodies {
            scene.set_visible(body.node, visible);
        }
    }

    /// The lake as drawn at `time`. The bodies are pushed by this same item.
    fn lake(&self, time: f32) -> LiquidItem {
        let patch = Patch::new(DVec2::ZERO, Vec2::splat(WATER_HALF_EXTENT)).with_cells(CELLS);
        LiquidItem::new(patch.into(), self.set.clone())
            .with_kind(self.kind)
            .at_time(time)
    }

    /// Put every body back where it started.
    fn reset(&mut self) {
        for body in &mut self.bodies {
            body.motion = body.start;
        }
    }

    pub fn update(&mut self, instance: &mut ViewportInstance, time: f32) {
        let mut now = match self.time {
            Some(t) if time >= t => t,
            _ => {
                self.reset();
                time
            }
        };
        while now + 0.5 * SUBSTEP < time {
            now += SUBSTEP;
            let lake = self.lake(now);
            for body in &mut self.bodies {
                body.step(&lake, SUBSTEP);
            }
        }
        self.time = Some(time);

        self.set_visible(instance, true);
        let scene = instance.scene_mut();
        for body in &self.bodies {
            scene.set_local_transform(body.node, body.model());
        }
    }

    pub fn submit(&self, frame: &mut FrameData, time: f32) {
        frame.scene.items_mut::<LiquidItem>().push(self.lake(time));
    }

    pub fn configure(&mut self, key: &str, value: &str) -> Result<(), String> {
        match (key, value) {
            ("preset", "still") => self.set = wave_ui::still(),
            ("preset", "calm") => self.set = wave_ui::calm(),
            ("preset", "choppy") => self.set = wave_ui::choppy(),
            ("preset", "swell") => self.set = wave_ui::swell(),
            _ => {
                return look_ui::configure(&mut self.kind.look, key, value)
                    .unwrap_or_else(|| Err(format!("floating has no option {key}={value}")));
            }
        }
        Ok(())
    }

    pub fn controls(&mut self, ui: &mut egui::Ui) {
        ui.heading("Floating");
        ui.label("Crates and a raft riding the lake's waves. Each is pushed by the surface as it is drawn.");
        ui.separator();

        look_ui::dynamics_editor(ui, &mut self.kind.dynamics);
        ui.separator();
        ui.label("Waves");
        wave_ui::editor(ui, &mut self.set);
    }
}
