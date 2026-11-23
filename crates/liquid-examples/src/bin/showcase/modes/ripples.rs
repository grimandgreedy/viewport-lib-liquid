//! Ripples: the lake reacting to what moves through it. A ball bobs and sends
//! out rings, a boat runs a loop and leaves a wake and a fading trail of foam,
//! stones drop in now and then, and a click on the water drops another. The
//! rings reflect off the shore and die away; a thick liquid barely ripples.

use std::f32::consts::TAU;
use std::sync::Arc;

use eframe::egui;
use glam::{DVec2, DVec3, Mat4, Vec2, Vec3};
use viewport_lib::runners::ViewportInstance;
use viewport_lib::{Colour, FrameData, Material, NodeId, primitives};
use viewport_lib_liquid::{
    Disturber, LiquidItem, LiquidKind, Patch, RippleField, RippleSettings, RippleSim, WaveSet,
};

use super::boat::Boat;
use super::look_ui;
use super::wave_ui;
use crate::model::Model;
use crate::stage::{self, LAKE_SCALE, WATER_HALF_EXTENT, WATER_LEVEL};

const CELLS: u32 = 384;

/// Where the ball bobs, and how.
const BALL_AT: [f32; 2] = [2.5 * LAKE_SCALE, -1.2 * LAKE_SCALE];
const BALL_RADIUS: f32 = 0.35;
const BALL_RISE: f32 = 0.16;
const BALL_HZ: f32 = 0.8;

/// Seconds between dropped stones, and the dent each leaves.
const DROP_EVERY: f32 = 1.6;
const DROP_RADIUS: f32 = 0.22;
const DROP_DEPTH: f32 = 0.12;

pub struct Ripples {
    sim: RippleSim,
    field: Option<Arc<RippleField>>,
    pub kind: LiquidKind,
    pub set: WaveSet,
    pub ball: bool,
    pub boat: Boat,
    pub drops: bool,
    /// Scale on the kind's fine ripples: a still day shows the sim's
    /// ripples best.
    pub breeze: f32,
    ball_node: NodeId,
    /// The time the last frame stepped to, for spotting drops between frames.
    last_time: f32,
}

/// A ripple field over the whole lake, with the basin as its bed.
pub fn lake_sim() -> RippleSim {
    RippleSim::new(
        RippleSettings {
            // Wide enough to cover the lake's water.
            cells: 384,
            cell_size: 0.12,
            level: WATER_LEVEL,
        },
        DVec2::ZERO,
    )
    .with_bed(|p| stage::ground_height(p.x as f32, p.y as f32))
}

impl Ripples {
    pub fn build(
        instance: &mut ViewportInstance,
        device: &viewport_lib::gpu::Device,
        ship: Option<&Model>,
    ) -> Self {
        let res = instance.resources_mut();
        let ball = res
            .upload_mesh_data(device, &primitives::icosphere(BALL_RADIUS, 3))
            .expect("ball mesh");
        let red = res
            .upload_material(Material::pbr(Colour::srgb_rgb(0.75, 0.16, 0.1), 0.0, 0.45))
            .expect("ball material");
        let ball_node = instance.scene_mut().add(Some(ball), Mat4::IDENTITY, red);
        Self {
            sim: lake_sim(),
            field: None,
            kind: LiquidKind::water(),
            set: wave_ui::still(),
            ball: true,
            boat: Boat::build(instance, ship),
            drops: true,
            breeze: 0.3,
            ball_node,
            last_time: 0.0,
        }
    }

    pub fn set_visible(&self, instance: &mut ViewportInstance, visible: bool) {
        instance
            .scene_mut()
            .set_visible(self.ball_node, visible && self.ball);
        self.boat.set_visible(instance, visible);
    }

    /// The ball's centre and velocity at `time`.
    fn ball_at(time: f32) -> (Vec3, Vec3) {
        let w = TAU * BALL_HZ;
        let z = WATER_LEVEL - 0.05 + BALL_RISE * (w * time).sin();
        let vz = BALL_RISE * w * (w * time).cos();
        (
            Vec3::new(BALL_AT[0], BALL_AT[1], z),
            Vec3::new(0.0, 0.0, vz),
        )
    }

    fn disturbers(&self, time: f32) -> Vec<Disturber> {
        let mut out = Vec::new();
        if self.ball {
            let (p, v) = Self::ball_at(time);
            out.push(Disturber {
                position: p.as_dvec3(),
                radius: BALL_RADIUS,
                velocity: v,
            });
        }
        out.extend(self.boat.disturbers(time));
        out
    }

    /// Where stone `i` drops: spread over the basin by a fixed sequence, some
    /// near the shore so their rings come back off it.
    fn drop_at(i: u32) -> DVec2 {
        let h = |k: u32| {
            let mut x = i.wrapping_mul(0x9e37_79b9) ^ k.wrapping_mul(0x85eb_ca6b);
            x ^= x >> 15;
            x = x.wrapping_mul(0x2c1b_3c6d);
            x ^= x >> 12;
            (x & 0xffff) as f64 / 65535.0
        };
        let angle = h(1) * std::f64::consts::TAU;
        let reach = 2.0 + 5.0 * h(2).sqrt();
        DVec2::new(angle.cos() * reach, angle.sin() * reach / 1.3)
    }

    pub fn update(&mut self, instance: &mut ViewportInstance, time: f32) {
        if time < self.last_time {
            self.sim.reset();
        }
        // Stones that land between the last frame and this one.
        if self.drops && time > self.last_time {
            let first = (self.last_time / DROP_EVERY).floor() as u32 + 1;
            let last = (time / DROP_EVERY).floor() as u32;
            for i in first..=last {
                self.sim.disturb(Self::drop_at(i), DROP_RADIUS, DROP_DEPTH);
            }
        }
        self.last_time = time;
        let disturbers = self.disturbers(time);
        self.sim.step_to(time, &self.kind.dynamics, &disturbers);
        self.field = Some(self.sim.field());

        self.set_visible(instance, true);
        let (ball, _) = Self::ball_at(time);
        instance
            .scene_mut()
            .set_local_transform(self.ball_node, Mat4::from_translation(ball));
        self.boat.place(instance, time);
    }

    pub fn submit(&self, frame: &mut FrameData, time: f32) {
        let patch = Patch::new(DVec2::ZERO, Vec2::splat(WATER_HALF_EXTENT)).with_cells(CELLS);
        let mut item = LiquidItem::new(patch.into(), self.set.clone())
            .with_kind(self.kind)
            .at_time(time);
        item.look.detail.strength *= self.breeze;
        if let Some(field) = &self.field {
            item = item.with_ripples(Arc::clone(field));
        }
        frame.scene.items_mut::<LiquidItem>().push(item);
    }

    /// Drop a stone where the ray from `origin` along `dir` meets the water.
    pub fn click(&mut self, origin: Vec3, dir: Vec3) {
        if dir.z >= -1.0e-4 {
            return;
        }
        let t = (WATER_LEVEL - origin.z) / dir.z;
        if t <= 0.0 {
            return;
        }
        let hit = origin + dir * t;
        self.sim
            .disturb(DVec3::from(hit).truncate(), DROP_RADIUS, DROP_DEPTH);
    }

    pub fn configure(&mut self, key: &str, value: &str) -> Result<(), String> {
        let on = |v: &str| match v {
            "on" => Ok(true),
            "off" => Ok(false),
            _ => Err(format!("{key} takes on or off, not {v}")),
        };
        match (key, value) {
            ("ball", v) => self.ball = on(v)?,
            ("boat", v) => self.boat.on = on(v)?,
            ("drops", v) => self.drops = on(v)?,
            ("boat_speed", v) => self.boat.speed = look_ui::number(key, v)?,
            ("breeze", v) => self.breeze = look_ui::number(key, v)?,
            ("preset", "still") => self.set = wave_ui::still(),
            ("preset", "calm") => self.set = wave_ui::calm(),
            ("preset", "choppy") => self.set = wave_ui::choppy(),
            ("preset", "swell") => self.set = wave_ui::swell(),
            _ => {
                return look_ui::configure(&mut self.kind.look, key, value)
                    .unwrap_or_else(|| Err(format!("ripples has no option {key}={value}")));
            }
        }
        Ok(())
    }

    pub fn controls(&mut self, ui: &mut egui::Ui, dev: bool) {
        ui.heading("Ripples");
        ui.label("The lake reacting to what moves through it: rings from a bobbing ball, a boat's wake and trail of foam, stones dropping in. Click the water to drop one. Rings reflect off the shore and die away.");
        ui.separator();

        ui.checkbox(&mut self.ball, "Bobbing ball");
        ui.checkbox(&mut self.boat.on, "Boat");
        ui.add(egui::Slider::new(&mut self.boat.speed, 0.5..=5.0).text("boat m/s"));
        ui.checkbox(&mut self.drops, "Stones dropping");
        ui.add(egui::Slider::new(&mut self.breeze, 0.0..=1.0).text("breeze"));
        if ui.button("Still the water").clicked() {
            self.sim.reset();
        }
        ui.separator();

        if dev {
            look_ui::dynamics_editor(ui, &mut self.kind.dynamics);
            ui.separator();
        }
        ui.label("Waves");
        wave_ui::editor(ui, &mut self.set, dev);
    }
}
