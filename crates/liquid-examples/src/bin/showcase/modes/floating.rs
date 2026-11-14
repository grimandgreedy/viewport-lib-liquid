//! Floating: crates, barrels and a raft riding the lake's waves and the
//! boat's wake. Each is a hull of points pushed by the surface as it is
//! drawn, waves and ripples included; the showcase
//! steps the bodies itself, as a host's physics would. Floating things bob,
//! so they ripple the water too. A click on the lake drops another crate.

use std::sync::Arc;

use eframe::egui;
use glam::{DVec2, DVec3, Mat3, Mat4, Quat, Vec2, Vec3};
use viewport_lib::runners::ViewportInstance;
use viewport_lib::{Colour, FrameData, Material, MaterialId, MeshId, NodeId, primitives};
use viewport_lib_liquid::{
    BodyMotion, Disturber, GRAVITY, Hull, LiquidItem, LiquidKind, Patch, RippleField, RippleSim,
    WaveSet,
};

use super::boat::Boat;
use super::look_ui;
use super::ripples::lake_sim;
use super::wave_ui;
use crate::model::{Model, Placed};
use crate::stage::{LAKE_SCALE as S, WATER_HALF_EXTENT, WATER_LEVEL};

const CELLS: u32 = 384;

/// Seconds per physics step.
const SUBSTEP: f32 = 1.0 / 240.0;

const CRATE: Vec3 = Vec3::new(0.6, 0.6, 0.6);
const RAFT: Vec3 = Vec3::new(2.4, 1.4, 0.25);
/// Kilograms per cubic metre: an empty crate is mostly air, and a raft is
/// solid logs. A solid cube half as dense as water floats corner up; a
/// crate this light floats flat.
const CRATE_DENSITY: f32 = 180.0;
const RAFT_DENSITY: f32 = 600.0;

/// Where the lake's crates start: near the boat's loop but clear of it.
const LAKE_CRATES: [[f32; 2]; 5] = [
    [4.0 * S, 0.5 * S],
    [-3.0 * S, -2.6 * S],
    [-3.5 * S, 4.4 * S],
    [2.0 * S, -5.0 * S],
    [6.8 * S, -1.0 * S],
];
const RAFT_AT: [f32; 2] = [0.5 * S, -2.0 * S];

/// Barrels: where they start, just outside the boat's loop, and how dense an
/// empty wooden barrel is. Dropped tipped over, they settle on their sides.
const BARRELS: [[f32; 2]; 2] = [[-2.5 * S, 4.3 * S], [6.0 * S, -4.2 * S]];
const BARREL_DENSITY: f32 = 300.0;

/// The most crates a click can add.
const MAX_DROPPED: usize = 8;

struct Body {
    hull: Hull,
    mass: f32,
    /// About the body's own axes.
    inertia: Vec3,
    motion: BodyMotion,
    start: BodyMotion,
    look: Look,
    size: Vec3,
}

/// How a body is drawn: one mesh, or a model with the transform that puts
/// its middle at the body's position.
enum Look {
    Mesh(NodeId),
    Model(Placed, Mat4),
}

impl Look {
    fn place(&self, instance: &mut ViewportInstance, model: Mat4) {
        match self {
            Look::Mesh(node) => instance.scene_mut().set_local_transform(*node, model),
            Look::Model(placed, fit) => placed.place(instance, model * *fit),
        }
    }

    fn set_visible(&self, instance: &mut ViewportInstance, visible: bool) {
        match self {
            Look::Mesh(node) => instance.scene_mut().set_visible(*node, visible),
            Look::Model(placed, _) => placed.set_visible(instance, visible),
        }
    }

    fn remove(&self, instance: &mut ViewportInstance) {
        match self {
            Look::Mesh(node) => {
                instance.scene_mut().remove(*node);
            }
            Look::Model(placed, _) => placed.set_visible(instance, false),
        }
    }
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
            look: Look::Mesh(node),
            size,
        }
    }

    /// A cylinder of `radius` and `length` along its own Z, drawn as `look`.
    fn cylinder(radius: f32, length: f32, density: f32, start: BodyMotion, look: Look) -> Self {
        let hull = Hull::cylinder(radius, length, 5, 5);
        let mass = density * hull.volume();
        let across = mass * (3.0 * radius * radius + length * length) / 12.0;
        Self {
            hull,
            mass,
            inertia: Vec3::new(across, across, 0.5 * mass * radius * radius),
            motion: start,
            start,
            look,
            size: Vec3::new(2.0 * radius, 2.0 * radius, length),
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

    /// What the body does to the water: a ball about as wide as it, held at
    /// the rest level, so it leaves a wake as it drifts. Its bobbing is left
    /// out: the push already counts the water the body stands in, and a
    /// dent that followed it down would take its lift away twice.
    fn disturber(&self) -> Disturber {
        let p = self.motion.position;
        let v = self.motion.velocity;
        Disturber {
            position: DVec3::new(p.x, p.y, WATER_LEVEL as f64),
            radius: 0.5 * self.size.x.min(self.size.y),
            velocity: Vec3::new(v.x, v.y, 0.0),
        }
    }

    fn model(&self) -> Mat4 {
        Mat4::from_rotation_translation(self.motion.orientation, self.motion.position.as_vec3())
    }
}

pub struct Floating {
    sim: RippleSim,
    field: Option<Arc<RippleField>>,
    pub kind: LiquidKind,
    pub set: WaveSet,
    pub boat: Boat,
    bodies: Vec<Body>,
    /// How many of `bodies`, from the end, were dropped by clicks.
    dropped: usize,
    crate_mesh: MeshId,
    crate_wood: MaterialId,
    /// The time the bodies have been stepped to.
    time: Option<f32>,
}

impl Floating {
    pub fn build(
        instance: &mut ViewportInstance,
        device: &viewport_lib::gpu::Device,
        queue: &viewport_lib::gpu::Queue,
        ship: Option<&Model>,
    ) -> Self {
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
        if let Some(barrel) = Model::load(
            instance,
            device,
            queue,
            "wine_barrel_01/wine_barrel_01_1k.gltf",
        ) && let Some((lo, hi)) = barrel.bounds(|_| true)
        {
            let radius = 0.5 * (hi.x - lo.x).max(hi.y - lo.y);
            let length = hi.z - lo.z;
            // The body's position is the barrel's middle.
            let fit = Mat4::from_translation(-0.5 * (lo + hi));
            for (i, [x, y]) in BARRELS.into_iter().enumerate() {
                let start = BodyMotion::at(
                    DVec3::new(x as f64, y as f64, WATER_LEVEL as f64 + 0.3),
                    Quat::from_rotation_z(1.3 * i as f32) * Quat::from_rotation_x(1.2),
                );
                let look = Look::Model(barrel.add(instance, Mat4::IDENTITY), fit);
                bodies.push(Body::cylinder(radius, length, BARREL_DENSITY, start, look));
            }
        }
        Self {
            sim: lake_sim(),
            field: None,
            kind: LiquidKind::water(),
            set: wave_ui::calm(),
            boat: Boat::build(instance, ship),
            bodies,
            dropped: 0,
            crate_mesh,
            crate_wood,
            time: None,
        }
    }

    pub fn set_visible(&self, instance: &mut ViewportInstance, visible: bool) {
        for body in &self.bodies {
            body.look.set_visible(instance, visible);
        }
        self.boat.set_visible(instance, visible);
    }

    /// The lake as drawn at `time`. The bodies are pushed by this same item.
    fn lake(&self, time: f32) -> LiquidItem {
        let patch = Patch::new(DVec2::ZERO, Vec2::splat(WATER_HALF_EXTENT)).with_cells(CELLS);
        let mut item = LiquidItem::new(patch.into(), self.set.clone())
            .with_kind(self.kind)
            .at_time(time);
        if let Some(field) = &self.field {
            item = item.with_ripples(Arc::clone(field));
        }
        item
    }

    /// Put every body back where it started and still the water.
    fn reset(&mut self, instance: &mut ViewportInstance) {
        for body in self.bodies.drain(self.bodies.len() - self.dropped..) {
            body.look.remove(instance);
        }
        self.dropped = 0;
        for body in &mut self.bodies {
            body.motion = body.start;
        }
        self.sim.reset();
        self.field = None;
    }

    pub fn update(&mut self, instance: &mut ViewportInstance, time: f32) {
        let mut now = match self.time {
            Some(t) if time >= t => t,
            _ => {
                self.reset(instance);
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

        let mut disturbers = self.boat.disturbers(time);
        disturbers.extend(self.bodies.iter().map(Body::disturber));
        self.sim.step_to(time, &self.kind.dynamics, &disturbers);
        self.field = Some(self.sim.field());

        self.set_visible(instance, true);
        self.boat.place(instance, time);
        for body in &self.bodies {
            body.look.place(instance, body.model());
        }
    }

    pub fn submit(&self, frame: &mut FrameData, time: f32) {
        frame.scene.items_mut::<LiquidItem>().push(self.lake(time));
    }

    /// Drop a crate from above where the ray from `origin` along `dir` meets
    /// the lake.
    pub fn click(&mut self, instance: &mut ViewportInstance, origin: Vec3, dir: Vec3) {
        if dir.z >= -1.0e-4 {
            return;
        }
        let t = (WATER_LEVEL - origin.z) / dir.z;
        if t <= 0.0 {
            return;
        }
        let hit = origin + dir * t;
        if !self
            .lake(self.time.unwrap_or(0.0))
            .contains(hit - Vec3::Z * 0.1)
        {
            return;
        }
        if self.dropped == MAX_DROPPED {
            let oldest = self.bodies.len() - MAX_DROPPED;
            let body = self.bodies.remove(oldest);
            body.look.remove(instance);
            self.dropped -= 1;
        }
        let start = BodyMotion::at(
            DVec3::new(hit.x as f64, hit.y as f64, WATER_LEVEL as f64 + 2.5),
            Quat::from_rotation_z(hit.x * 3.0) * Quat::from_rotation_x(0.5),
        );
        let node = instance
            .scene_mut()
            .add(Some(self.crate_mesh), Mat4::IDENTITY, self.crate_wood);
        self.bodies
            .push(Body::new(CRATE, CRATE_DENSITY, [3, 3, 3], start, node));
        self.dropped += 1;
    }

    pub fn configure(&mut self, key: &str, value: &str) -> Result<(), String> {
        match (key, value) {
            ("boat", "on") => self.boat.on = true,
            ("boat", "off") => self.boat.on = false,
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

    pub fn controls(&mut self, ui: &mut egui::Ui, dev: bool) {
        ui.heading("Floating");
        ui.label("Crates, barrels and a raft riding the lake's waves and the boat's wake. Each is pushed by the surface as it is drawn. Click the lake to drop a crate in.");
        ui.separator();

        ui.checkbox(&mut self.boat.on, "Boat");
        ui.add(egui::Slider::new(&mut self.boat.speed, 0.5..=5.0).text("boat m/s"));
        ui.separator();

        if dev {
            look_ui::dynamics_editor(ui, &mut self.kind.dynamics);
            ui.separator();
        }
        ui.label("Waves");
        wave_ui::editor(ui, &mut self.set, dev);
    }
}
