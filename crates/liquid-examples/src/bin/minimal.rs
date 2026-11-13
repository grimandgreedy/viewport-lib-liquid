//! The smallest host of a liquid: a walled pool of water with waves on it and
//! a crate floating in it, in an eframe window.
//!
//! It shows the three things every host does: install [`Liquid`] once, submit
//! a [`LiquidItem`] each frame, and ask that item about the surface. The crate
//! is moved by the host's own physics (here, a few lines of it), with the
//! force and turn the water puts on it from [`LiquidItem::push_on`], so it
//! rides the waves that are drawn.
//!
//! ```text
//! cargo run --release -p liquid-examples --bin minimal
//! ```
//!
//! Navigation: left or middle drag orbits, right drag pans, scroll zooms.

use std::sync::Arc;

use eframe::{egui, egui_wgpu, wgpu};
use glam::{DVec2, DVec3, Mat3, Mat4, Quat, Vec2, Vec3};
use viewport_lib::input::adapters::{AdapterCtx, egui as vpl_egui};
use viewport_lib::runners::ViewportInstance;
use viewport_lib::{
    Camera, Colour, EnvironmentLighting, EnvironmentOptions, FrameTime, LightKind, LightSource,
    LightingSettings, Material, NodeId, OffscreenViewportTarget, OrbitCameraController,
    TextureData, ViewportContext, ViewportRenderer, primitives,
};
use viewport_lib_liquid::{
    BodyMotion, GRAVITY, Hull, Liquid, LiquidItem, LiquidLook, Patch, Wave, WaveSet,
};

/// Half the width of the pool's water, in metres.
const POOL_HALF: f32 = 8.0;
/// Depth of the water at rest.
const POOL_DEPTH: f32 = 2.0;
/// The crate's size, and its density against water's 1000 kg/m^3.
const CRATE: Vec3 = Vec3::new(1.2, 0.9, 0.7);
const CRATE_DENSITY: f32 = 450.0;
/// The crate's physics runs in fixed steps of this many seconds.
const STEP: f32 = 1.0 / 120.0;

fn main() -> eframe::Result {
    eframe::run_native(
        "viewport-lib-liquid: minimal",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 720.0]),
            wgpu_options: egui_wgpu::WgpuConfiguration {
                wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(egui_wgpu::WgpuSetupCreateNew {
                    device_descriptor: Arc::new(|adapter| wgpu::DeviceDescriptor {
                        label: Some("liquid-minimal"),
                        required_features: ViewportRenderer::recommended_device_features(adapter),
                        required_limits: ViewportRenderer::recommended_device_limits(adapter),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            },
            ..Default::default()
        },
        Box::new(|cc| {
            let rs = cc
                .wgpu_render_state
                .as_ref()
                .expect("wgpu backend required");
            Ok(Box::new(App::new(&rs.device, &rs.queue, rs.target_format)))
        }),
    )
}

/// The waves on the pool: a long swell and a shorter wave across it.
fn waves() -> WaveSet {
    WaveSet::new(0.0)
        .with_wave(Wave::new(Vec2::new(1.0, 0.3), 6.0, 0.12, 1.2).with_steepness(0.5))
        .with_wave(Wave::new(Vec2::new(-0.4, 1.0), 2.5, 0.05, 0.8).with_steepness(0.4))
}

/// A sky from a blue zenith to a paler horizon, as a tiny equirectangular HDR
/// image. The water reflects it, so a liquid needs an environment to look wet.
fn sky() -> TextureData {
    const W: u32 = 8;
    const H: u32 = 16;
    let zenith = [0.05, 0.13, 0.42];
    let horizon = [0.26, 0.33, 0.46];
    let below = [0.1, 0.09, 0.08];
    let mut px = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        let t = y as f32 / (H - 1) as f32;
        let (a, b, k) = if t < 0.5 {
            (zenith, horizon, t / 0.5)
        } else {
            (horizon, below, (t - 0.5) / 0.5)
        };
        for _ in 0..W {
            px.extend((0..3).map(|i| a[i] + (b[i] - a[i]) * k));
            px.push(1.0);
        }
    }
    TextureData::hdr(W, H, px)
}

/// A low sun, so the waves glint.
fn lighting() -> LightingSettings {
    let mut sun = LightSource::default();
    sun.kind = LightKind::Directional {
        direction: Vec3::new(-0.5, 0.3, 0.5).normalize().to_array(),
    };
    sun.intensity *= 1.6;
    let mut ls = LightingSettings::default();
    ls.lights = vec![sun];
    ls.shadows.enabled = true;
    ls
}

/// The crate: its hull, mass and motion, stepped by the host.
struct Floater {
    hull: Hull,
    mass: f32,
    /// About the crate's own axes.
    inertia: Vec3,
    motion: BodyMotion,
    node: NodeId,
}

impl Floater {
    fn new(node: NodeId) -> Self {
        let hull = Hull::boxed(CRATE, [4, 3, 2]);
        let mass = CRATE_DENSITY * hull.volume();
        let s = CRATE * CRATE;
        let inertia = Vec3::new(s.y + s.z, s.x + s.z, s.x + s.y) * (mass / 12.0);
        // Dropped from just above the water, a little tipped.
        let start = BodyMotion::at(
            DVec3::new(0.0, 0.0, 1.0),
            Quat::from_rotation_x(0.3) * Quat::from_rotation_z(0.5),
        );
        Self {
            hull,
            mass,
            inertia,
            motion: start,
            node,
        }
    }

    /// One step under gravity and the push of `liquid`.
    fn step(&mut self, liquid: &LiquidItem, dt: f32) {
        let push = liquid.push_on(&self.hull, &self.motion);
        let m = &mut self.motion;
        m.velocity += (push.force / self.mass - Vec3::Z * GRAVITY) * dt;
        let r = Mat3::from_quat(m.orientation);
        m.spin += r * ((r.transpose() * push.torque) / self.inertia) * dt;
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

struct Target {
    inner: OffscreenViewportTarget,
    id: egui::TextureId,
}

struct App {
    instance: ViewportInstance,
    orbit: OrbitCameraController,
    waves: WaveSet,
    floater: Floater,
    /// Scene time in seconds, and the part of a physics step not yet run.
    time: f32,
    pending: f32,
    target: Option<Target>,
}

impl App {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, target_format: wgpu::TextureFormat) -> Self {
        let mut instance = ViewportInstance::new(
            device,
            OffscreenViewportTarget::render_format(target_format),
        );
        instance
            .install_plugin(Liquid, device, queue)
            .expect("liquid plugin");

        let env = instance
            .renderer_mut()
            .upload_environment(device, queue, sky(), EnvironmentOptions::default())
            .expect("sky environment");
        let effects = instance.effects_mut();
        effects.lighting = lighting();
        effects.environment = Some(EnvironmentLighting::new(env));

        // The pool: a floor under the water and four walls standing out of it.
        let res = instance.resources_mut();
        let wall = 0.4;
        let span = 2.0 * (POOL_HALF + wall);
        let height = POOL_DEPTH + 0.5;
        let floor = res
            .upload_mesh_data(device, &primitives::cuboid(span, span, 0.2))
            .expect("floor mesh");
        let side = res
            .upload_mesh_data(device, &primitives::cuboid(span, wall, height))
            .expect("wall mesh");
        let crate_mesh = res
            .upload_mesh_data(device, &primitives::cuboid(CRATE.x, CRATE.y, CRATE.z))
            .expect("crate mesh");
        let tiles = res
            .upload_material(Material::pbr(Colour::srgb_rgb(0.62, 0.66, 0.6), 0.0, 0.7))
            .expect("tile material");
        let wood = res
            .upload_material(Material::pbr(Colour::srgb_rgb(0.72, 0.55, 0.33), 0.0, 0.8))
            .expect("wood material");

        let scene = instance.scene_mut();
        scene.add(
            Some(floor),
            Mat4::from_translation(Vec3::new(0.0, 0.0, -POOL_DEPTH - 0.1)),
            tiles,
        );
        let mid = POOL_HALF + 0.5 * wall;
        let z = 0.5 - 0.5 * height;
        for (offset, turn) in [
            (Vec3::new(0.0, mid, z), 0.0),
            (Vec3::new(0.0, -mid, z), 0.0),
            (Vec3::new(mid, 0.0, z), std::f32::consts::FRAC_PI_2),
            (Vec3::new(-mid, 0.0, z), std::f32::consts::FRAC_PI_2),
        ] {
            let model = Mat4::from_translation(offset) * Mat4::from_rotation_z(turn);
            scene.add(Some(side), model, tiles);
        }
        let node = scene.add(Some(crate_mesh), Mat4::IDENTITY, wood);

        *instance.camera_mut() = Camera::orbit(
            DVec3::ZERO,
            18.0,
            Quat::from_rotation_z(0.6) * Quat::from_rotation_x(1.15),
        );

        Self {
            instance,
            orbit: OrbitCameraController::new_stateless(),
            waves: waves(),
            floater: Floater::new(node),
            time: 0.0,
            pending: 0.0,
            target: None,
        }
    }

    /// The pool's water at the current time.
    fn liquid(&self) -> LiquidItem {
        let patch = Patch::new(DVec2::ZERO, Vec2::splat(POOL_HALF)).with_cells(192);
        LiquidItem::new(patch.into(), self.waves.clone())
            .with_look(LiquidLook::WATER)
            .at_time(self.time)
    }

    /// Advance the scene by `dt` seconds of wall time: the waves, and the
    /// crate on them in fixed steps.
    fn advance(&mut self, dt: f32) {
        self.pending += dt.min(0.1);
        while self.pending >= STEP {
            self.pending -= STEP;
            self.time += STEP;
            let liquid = self.liquid();
            self.floater.step(&liquid, STEP);
        }
        let model = self.floater.model();
        self.instance
            .scene_mut()
            .set_local_transform(self.floater.node, model);
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let rs = frame.wgpu_render_state().expect("wgpu backend required");
        let dt = ctx.input(|i| i.stable_dt);
        self.advance(dt);

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let (rect, response) =
                    ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
                let ppp = ui.ctx().pixels_per_point();
                let size = [
                    (rect.width() * ppp).round().max(1.0) as u32,
                    (rect.height() * ppp).round().max(1.0) as u32,
                ];
                if self.target.as_ref().is_none_or(|t| t.inner.size() != size) {
                    if let Some(old) = self.target.take() {
                        rs.renderer.write().free_texture(&old.id);
                    }
                    let inner = OffscreenViewportTarget::new(&rs.device, rs.target_format, size);
                    let id = rs.renderer.write().register_native_texture(
                        &rs.device,
                        inner.sample_view(),
                        wgpu::FilterMode::Linear,
                    );
                    self.target = Some(Target { inner, id });
                }

                let ownership = vpl_egui::ownership(&response, ui.ctx(), rect, false);
                self.instance.begin_frame(ViewportContext::new(
                    ownership,
                    [rect.width(), rect.height()],
                ));
                self.instance.set_pixels_per_point(ppp);
                let actx = AdapterCtx::new(1.0, glam::Vec2::new(rect.left(), rect.top()));
                let mut events = Vec::new();
                ui.input(|i| {
                    vpl_egui::begin_frame(i, &actx, &mut events);
                    for event in &i.events {
                        vpl_egui::translate(event, &actx, &mut events);
                    }
                });
                for ev in events {
                    self.instance.handle_event(ev);
                }

                // The shaders draw the waves at the same time the crate was
                // stepped to, so it sits on the water that is on screen.
                self.instance.frame_data_mut().time = Some(FrameTime::fixed(self.time as f64));
                self.instance.update_orbit(&mut self.orbit, dt);
                let liquid = self.liquid();
                self.instance
                    .frame_data_mut()
                    .scene
                    .items_mut::<LiquidItem>()
                    .push(liquid);

                let target = self.target.as_ref().unwrap();
                let cmd = self
                    .instance
                    .render(&rs.device, &rs.queue, target.inner.render_view());
                rs.queue.submit(std::iter::once(cmd));
                ui.painter().image(
                    target.id,
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
                if response.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                } else if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
            });

        ctx.request_repaint();
    }
}
