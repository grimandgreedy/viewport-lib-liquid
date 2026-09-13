//! The look and dynamics editors and their command-line options, shared by
//! every mode that draws a liquid item.

use eframe::egui;
use glam::Vec2;
use viewport_lib_liquid::{Bubbles, Cover, Dynamics, LiquidLook, Relief, SurfaceDetail, glow};

/// What the look editor keeps between frames that the look itself does not
/// hold.
pub struct LookEditor {
    /// Temperature of the glow, in kelvin; the look holds only its colour.
    pub temperature: f32,
}

impl Default for LookEditor {
    fn default() -> Self {
        Self {
            temperature: 1300.0,
        }
    }
}

pub fn number(key: &str, value: &str) -> Result<f32, String> {
    value
        .parse()
        .map_err(|_| format!("{key} takes a number, not {value}"))
}

pub fn triple(key: &str, value: &str) -> Result<[f32; 3], String> {
    let parts: Vec<f32> = value
        .split(',')
        .map(|p| number(key, p))
        .collect::<Result<_, _>>()?;
    parts
        .try_into()
        .map_err(|_| format!("{key} takes three numbers, as r,g,b"))
}

/// Apply a `key=value` option to `look`. `None` when the key is not a look
/// option.
pub fn configure(look: &mut LiquidLook, key: &str, value: &str) -> Option<Result<(), String>> {
    let set = |field: &mut f32| number(key, value).map(|v| *field = v);
    Some(match key {
        "caustics" => set(&mut look.caustics),
        "roughness" => set(&mut look.roughness),
        "reflection" => set(&mut look.scene_reflection),
        "horizon" => set(&mut look.horizon_shade),
        "refraction" => set(&mut look.refraction),
        "foam" => set(&mut look.foam_depth),
        "detail" => set(&mut look.detail.strength),
        "detail_scale" => set(&mut look.detail.scale),
        "relief" => set(&mut look.relief.strength),
        "relief_scale" => set(&mut look.relief.scale),
        "coverage" => set(&mut look.cover.coverage),
        "breakup" => set(&mut look.cover.breakup),
        "piece" => set(&mut look.cover.piece),
        "bubbles" => set(&mut look.bubbles.rate),
        "reflectance" => set(&mut look.reflectance),
        "film" => set(&mut look.film.coverage),
        "film_thickness" => set(&mut look.film.thickness),
        "film_scale" => set(&mut look.film.scale),
        "absorption" => triple(key, value).map(|v| look.absorption = v),
        "scatter" => triple(key, value).map(|v| look.scatter_colour = v),
        "glow" => (|| {
            let (t, s) = value
                .split_once(',')
                .ok_or("glow takes <kelvin>,<strength>")?;
            look.emission = glow(number(key, t)?, number(key, s)?);
            Ok(())
        })(),
        _ => return None,
    })
}

pub fn look_editor(ui: &mut egui::Ui, look: &mut LiquidLook, editor: &mut LookEditor) {
    ui.label("Optics");
    ui.horizontal_wrapped(|ui| {
        ui.label("absorption per metre");
        for (c, label) in look.absorption.iter_mut().zip(["r", "g", "b"]) {
            ui.add(
                egui::DragValue::new(c)
                    .speed(0.02)
                    .range(0.0..=50.0)
                    .prefix(label),
            );
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("scatter colour");
        ui.color_edit_button_rgb(&mut look.scatter_colour);
    });
    ui.add(egui::Slider::new(&mut look.caustics, 0.0..=1.0).text("caustics"));
    ui.add(egui::Slider::new(&mut look.roughness, 0.02..=1.0).text("roughness"));
    ui.add(egui::Slider::new(&mut look.scene_reflection, 0.0..=1.0).text("scene reflection"));
    ui.add(egui::Slider::new(&mut look.horizon_shade, 0.0..=1.0).text("horizon shade"));
    ui.add(egui::Slider::new(&mut look.refraction, 0.0..=3.0).text("refraction"));
    ui.add(egui::Slider::new(&mut look.shore_softness, 0.0..=1.0).text("shore softness"));
    glow_editor(ui, look, editor);
    ui.separator();

    ui.label("Shore foam");
    ui.horizontal_wrapped(|ui| {
        ui.label("colour");
        ui.color_edit_button_rgb(&mut look.foam_colour);
    });
    ui.add(egui::Slider::new(&mut look.foam_depth, 0.0..=1.0).text("depth"));
    ui.separator();

    cover_editor(ui, &mut look.cover);
    bubbles_editor(ui, &mut look.bubbles);
    ui.separator();
    ui.add(egui::Slider::new(&mut look.reflectance, 0.0..=1.0).text("reflectance"));
    ui.label("Film");
    ui.add(egui::Slider::new(&mut look.film.coverage, 0.0..=1.0).text("coverage"));
    ui.add(egui::Slider::new(&mut look.film.thickness, 0.05..=2.0).text("thickness um"));
    ui.add(egui::Slider::new(&mut look.film.scale, 0.5..=20.0).text("patch size"));
    ui.separator();
    detail_editor(ui, &mut look.detail);
    relief_editor(ui, &mut look.relief);
}

fn glow_editor(ui: &mut egui::Ui, look: &mut LiquidLook, editor: &mut LookEditor) {
    let mut strength = look.emission.iter().cloned().fold(0.0, f32::max);
    let hot = ui
        .add(egui::Slider::new(&mut editor.temperature, 700.0..=3000.0).text("glow K"))
        .changed();
    let bright = ui
        .add(egui::Slider::new(&mut strength, 0.0..=12.0).text("glow strength"))
        .changed();
    if hot || bright {
        look.emission = glow(editor.temperature, strength);
    }
}

fn cover_editor(ui: &mut egui::Ui, cover: &mut Cover) {
    ui.label("Cover (scum, crust)");
    ui.horizontal_wrapped(|ui| {
        ui.label("colour");
        ui.color_edit_button_rgb(&mut cover.colour);
    });
    ui.add(egui::Slider::new(&mut cover.coverage, 0.0..=1.0).text("coverage"));
    ui.add(
        egui::Slider::new(&mut cover.scale, 0.1..=5.0)
            .logarithmic(true)
            .text("patch size"),
    );
    ui.add(egui::Slider::new(&mut cover.roughness, 0.05..=1.0).text("roughness"));
    ui.add(egui::Slider::new(&mut cover.breakup, 0.0..=1.0).text("breakup"));
    ui.add(egui::Slider::new(&mut cover.piece, 0.0..=0.1).text("piece size"));
}

fn bubbles_editor(ui: &mut egui::Ui, bubbles: &mut Bubbles) {
    ui.label("Bubbles");
    ui.add(egui::Slider::new(&mut bubbles.rate, 0.0..=1.0).text("rate"));
    ui.add(
        egui::Slider::new(&mut bubbles.size, 0.01..=0.3)
            .logarithmic(true)
            .text("size"),
    );
}

fn relief_editor(ui: &mut egui::Ui, relief: &mut Relief) {
    ui.label("Lumps");
    ui.add(
        egui::Slider::new(&mut relief.scale, 0.05..=2.0)
            .logarithmic(true)
            .text("largest size"),
    );
    ui.add(egui::Slider::new(&mut relief.strength, 0.0..=1.0).text("strength"));
}

fn detail_editor(ui: &mut egui::Ui, detail: &mut SurfaceDetail) {
    ui.label("Fine ripples");
    ui.add(
        egui::Slider::new(&mut detail.scale, 0.2..=6.0)
            .logarithmic(true)
            .text("largest size"),
    );
    ui.add(egui::Slider::new(&mut detail.strength, 0.0..=0.4).text("strength"));
    let mut degrees = detail.drift.y.atan2(detail.drift.x).to_degrees();
    let mut speed = detail.drift.length();
    let turned = ui
        .add(egui::Slider::new(&mut degrees, -180.0..=180.0).text("drift direction"))
        .changed();
    let sped = ui
        .add(egui::Slider::new(&mut speed, 0.0..=2.0).text("drift speed"))
        .changed();
    if turned || sped {
        let a = degrees.to_radians();
        detail.drift = Vec2::new(a.cos(), a.sin()) * speed;
    }
}

pub fn dynamics_editor(ui: &mut egui::Ui, dynamics: &mut Dynamics) {
    ui.label("Dynamics");
    ui.add(egui::Slider::new(&mut dynamics.amplitude, 0.0..=2.0).text("wave height"));
    ui.add(egui::Slider::new(&mut dynamics.speed, 0.0..=2.0).text("wave speed"));
    ui.add(egui::Slider::new(&mut dynamics.viscosity, 0.0..=1.0).text("viscosity"));
}
