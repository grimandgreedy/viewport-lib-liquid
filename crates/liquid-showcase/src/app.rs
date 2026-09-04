//! The windowed showcase: a mode bar along the top, scene time and the active
//! mode's controls on the left, and the viewport in the middle.

use eframe::{egui, wgpu};
use viewport_lib::input::adapters::{AdapterCtx, egui as vpl_egui};
use viewport_lib::runners::ViewportInstance;
use viewport_lib::{FrameTime, OffscreenViewportTarget, OrbitCameraController, ViewportContext};

use crate::modes::{ModeId, Modes};
use crate::stage;

pub fn run() -> eframe::Result {
    eframe::run_native(
        "viewport-lib-liquid: showcase",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([1360.0, 820.0]),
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
            *instance.camera_mut() = stage::camera(0.0);
            Ok(Box::new(App {
                instance,
                orbit: OrbitCameraController::new_stateless(),
                modes,
                mode,
                time: 0.0,
                playing: true,
                target: None,
            }))
        }),
    )
}

struct Target {
    inner: OffscreenViewportTarget,
    id: egui::TextureId,
}

struct App {
    instance: ViewportInstance,
    orbit: OrbitCameraController,
    modes: Modes,
    mode: ModeId,
    /// Scene time in seconds.
    time: f32,
    playing: bool,
    target: Option<Target>,
}

impl App {
    /// Make `mode` the active mode.
    fn switch_to(&mut self, mode: ModeId) {
        if mode == self.mode {
            return;
        }
        self.mode = mode;
        self.modes.activate(&mut self.instance, mode);
        self.time = 0.0;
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
            .default_width(280.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let label = if self.playing { "Pause" } else { "Play" };
                    if ui.button(label).clicked() {
                        self.playing = !self.playing;
                    }
                    if ui.button("Reset").clicked() {
                        self.time = 0.0;
                    }
                });
                ui.label(format!("t = {:.2} s", self.time));
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.modes.controls(self.mode, ui);
                });
            });

        let wall_dt = ctx.input(|i| i.stable_dt);
        if self.playing {
            self.time += wall_dt;
            self.modes.step(self.mode, wall_dt);
        }
        self.modes.update(self.mode, &mut self.instance, self.time);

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

                self.instance.frame_data_mut().time = Some(FrameTime::fixed(self.time as f64));
                self.instance.update_orbit(&mut self.orbit, wall_dt);
                self.modes
                    .submit(self.mode, self.instance.frame_data_mut(), self.time);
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
