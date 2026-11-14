//! The windowed showcase: a mode bar along the top, the clock and the active
//! mode's controls on the left, and the viewport in the middle.

use std::sync::Arc;

use eframe::{egui, egui_wgpu, wgpu};
use glam::DVec3;
use viewport_lib::input::adapters::{AdapterCtx, egui as vpl_egui};
use viewport_lib::runners::ViewportInstance;
use viewport_lib::{
    Action, ActionFrame, FirstPersonCameraController, FrameTime, OffscreenViewportTarget,
    PipelineMode, ViewportContext, ViewportRenderer, wish_xy_from_actions,
};

use crate::clock::{Clock, STEP};
use crate::modes::{ModeId, Modes};
use crate::stage;

pub fn run() -> eframe::Result {
    eframe::run_native(
        "viewport-lib-liquid: showcase",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([1360.0, 820.0]),
            wgpu_options: egui_wgpu::WgpuConfiguration {
                // The features and limits viewport-lib can use, as the dump asks
                // for, so the window and the saved frames draw the same.
                wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(egui_wgpu::WgpuSetupCreateNew {
                    device_descriptor: Arc::new(|adapter| wgpu::DeviceDescriptor {
                        label: Some("liquid-showcase"),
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
            let mut instance = ViewportInstance::new(
                &rs.device,
                OffscreenViewportTarget::render_format(rs.target_format),
            );
            stage::build(&mut instance, &rs.device, &rs.queue);
            let mut modes = Modes::build(&mut instance, &rs.device, &rs.queue);
            let mode = ModeId::Lake;
            modes.activate(&mut instance, mode);
            let mut app = App {
                instance,
                walker: Walker::default(),
                modes,
                mode,
                dev: false,
                clock: Clock::default(),
                target: None,
            };
            app.go_to(mode.view());
            Ok(Box::new(app))
        }),
    )
}

struct Target {
    inner: OffscreenViewportTarget,
    id: egui::TextureId,
}

/// The first-person camera: where the eye is, which way it looks, and how fast
/// it moves. Drag to look; W, A, S and D move across the ground, E and Q up
/// and down, Shift moves faster and the wheel sets the speed.
struct Walker {
    look: FirstPersonCameraController,
    eye: DVec3,
    /// World units per second.
    speed: f32,
}

impl Default for Walker {
    fn default() -> Self {
        Self {
            look: FirstPersonCameraController::default(),
            eye: DVec3::new(0.0, -12.0, 2.0),
            speed: 6.0,
        }
    }
}

/// The side panel's starting width, in points. It can be dragged wider.
const SIDEBAR_WIDTH: f32 = 260.0;

/// The eye stays at least this far above the ground.
const EYE_CLEARANCE: f64 = 0.3;

impl Walker {
    /// Move by one frame of `input` over `dt` seconds.
    fn step(&mut self, input: &ActionFrame, dt: f32) {
        // The wheel scales the speed, an eighth up or down a notch. The zoom
        // delta is in pixels, a notch of the wheel counting as 28.
        let notches = input.navigation.zoom / 28.0;
        self.speed = (self.speed * 1.125f32.powf(notches)).clamp(0.5, 60.0);
        let boost = if input.is_active(Action::FlySpeedBoost) {
            4.0
        } else {
            1.0
        };
        let across = wish_xy_from_actions(input, self.look.forward_dir(), self.look.right_dir());
        let mut rise = 0.0;
        if input.is_active(Action::FlyUp) {
            rise += 1.0;
        }
        if input.is_active(Action::FlyDown) {
            rise -= 1.0;
        }
        let step = (self.speed * boost * dt) as f64;
        self.eye += DVec3::new(across.x as f64, across.y as f64, rise) * step;
        let ground = stage::ground_height(self.eye.x as f32, self.eye.y as f32) as f64;
        self.eye.z = self.eye.z.max(ground + EYE_CLEARANCE);
    }
}

struct App {
    instance: ViewportInstance,
    walker: Walker,
    modes: Modes,
    mode: ModeId,
    /// Show every editor in the side panel, not just each mode's own controls.
    dev: bool,
    clock: Clock,
    target: Option<Target>,
}

impl App {
    /// Put the eye where `view` frames the stage from, looking the same way.
    fn go_to(&mut self, view: stage::View) {
        let camera = view.camera(0.0);
        self.walker.eye = camera.eye();
        self.walker.look.sync_from_camera(&camera);
        *self.instance.camera_mut() = camera;
    }

    /// Make `mode` the active mode. The camera moves only when the new mode
    /// opens on a different view, so walking between modes that share a view
    /// keeps the camera where it is.
    fn switch_to(&mut self, mode: ModeId) {
        if mode == self.mode {
            return;
        }
        if mode.view() != self.mode.view() {
            self.go_to(mode.view());
        }
        self.mode = mode;
        self.modes.activate(&mut self.instance, mode);
        self.clock.reset();
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let rs = frame.wgpu_render_state().expect("wgpu backend required");

        // Cmd+] and Cmd+[ (Ctrl on other platforms) step through the modes.
        let step = ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::COMMAND, egui::Key::CloseBracket) {
                1
            } else if i.consume_key(egui::Modifiers::COMMAND, egui::Key::OpenBracket) {
                -1
            } else {
                0
            }
        });
        if step != 0 {
            self.switch_to(self.mode.cycled(step));
        }

        egui::TopBottomPanel::top("modes").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                for &mode in ModeId::ALL {
                    if ui
                        .selectable_label(self.mode == mode, mode.label())
                        .clicked()
                    {
                        self.switch_to(mode);
                    }
                }
                ui.weak("Cmd+[ / Cmd+] to switch");
            });
        });

        egui::SidePanel::left("controls")
            .resizable(true)
            .default_width(SIDEBAR_WIDTH)
            .width_range(200.0..=420.0)
            .show(ctx, |ui| {
                // Sliders sized to the panel, so a slider and its label fit
                // on a line; button rows and text wrap to the width.
                ui.spacing_mut().slider_width = (ui.available_width() * 0.45).max(80.0);
                ui.horizontal_wrapped(|ui| {
                    let label = if self.clock.playing { "Pause" } else { "Play" };
                    if ui.button(label).clicked() {
                        self.clock.playing = !self.clock.playing;
                    }
                    if ui
                        .add_enabled(!self.clock.playing, egui::Button::new("Step"))
                        .clicked()
                    {
                        self.clock.request_step();
                    }
                    if ui.button("Reset").clicked() {
                        self.clock.reset();
                    }
                });
                egui::CollapsingHeader::new("Views")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for view in stage::View::ALL {
                                if ui.button(view.name()).clicked() {
                                    self.go_to(view);
                                }
                            }
                        });
                    });
                let display = &mut self.instance.effects_mut().display;
                let mut direct = !display.is_hdr();
                if ui
                    .checkbox(&mut direct, "LDR (no HDR pipeline)")
                    .on_hover_text("Draw straight to the output with no post chain, as the lower tiers do.")
                    .changed()
                {
                    display.mode = if direct {
                        PipelineMode::Direct
                    } else {
                        PipelineMode::Hdr
                    };
                }
                ui.checkbox(&mut self.dev, "Dev controls").on_hover_text(
                    "Show the full look, wave and dynamics editors as well as the mode's own controls.",
                );
                ui.label(format!(
                    "t = {:.2} s (step {})",
                    self.clock.time,
                    (self.clock.time / STEP).round() as u64
                ));
                ui.weak(format!(
                    "Drag to look. WASD move, E/Q up/down, Shift faster, wheel sets speed ({:.1} m/s).",
                    self.walker.speed
                ));
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.modes.controls(self.mode, ui, self.dev);
                });
            });

        let wall_dt = ctx.input(|i| i.stable_dt);
        let steps = self.clock.advance(wall_dt);
        for _ in 0..steps {
            self.modes.step(self.mode, STEP);
        }
        self.modes
            .update(self.mode, &mut self.instance, self.clock.time);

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
                let target = self.target.as_ref().unwrap();

                let ownership = vpl_egui::ownership(&response, ui.ctx(), rect, false);
                let viewport = ViewportContext::new(ownership, [rect.width(), rect.height()]);
                self.instance.begin_frame(viewport);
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

                self.instance.frame_data_mut().time =
                    Some(FrameTime::fixed(self.clock.time as f64));
                let input = self.instance.resolve().clone();
                self.walker.step(&input, wall_dt);
                let eye = self.walker.eye;
                self.walker
                    .look
                    .apply(self.instance.camera_mut(), &input, eye);
                self.instance.frame(viewport);
                self.modes
                    .submit(self.mode, self.instance.frame_data_mut(), self.clock.time);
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
                // A click (not a drag to look) is passed to the mode as a ray.
                if response.clicked()
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    let ndc = glam::Vec2::new(
                        (pos.x - rect.left()) / rect.width() * 2.0 - 1.0,
                        1.0 - (pos.y - rect.top()) / rect.height() * 2.0,
                    );
                    let (origin, dir) = self.instance.camera().screen_ray(ndc);
                    self.modes.click(self.mode, &mut self.instance, origin, dir);
                }
                if response.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                } else if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
            });

        ctx.request_repaint();
    }
}
