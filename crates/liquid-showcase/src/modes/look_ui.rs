//! The look editor and its command-line options, shared by
//! every mode that draws a liquid item.

use eframe::egui;
use glam::Vec2;
use viewport_lib_liquid::{LiquidLook, SurfaceDetail};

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
        "refraction" => set(&mut look.refraction),
        "foam" => set(&mut look.foam_depth),
        "detail" => set(&mut look.detail.strength),
        "detail_scale" => set(&mut look.detail.scale),
        "absorption" => triple(key, value).map(|v| look.absorption = v),
        "scatter" => triple(key, value).map(|v| look.scatter_colour = v),
        _ => return None,
    })
}

pub fn look_editor(ui: &mut egui::Ui, look: &mut LiquidLook) {
    ui.label("Optics");
    ui.horizontal(|ui| {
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
    ui.horizontal(|ui| {
        ui.label("scatter colour");
        ui.color_edit_button_rgb(&mut look.scatter_colour);
    });
    ui.add(egui::Slider::new(&mut look.caustics, 0.0..=1.0).text("caustics"));
    ui.add(egui::Slider::new(&mut look.roughness, 0.02..=1.0).text("roughness"));
    ui.add(
        egui::Slider::new(&mut look.scene_reflection, 0.0..=1.0)
            .text("scene reflection (0: sky only)"),
    );
    ui.add(egui::Slider::new(&mut look.refraction, 0.0..=3.0).text("refraction"));
    ui.add(egui::Slider::new(&mut look.shore_softness, 0.0..=1.0).text("shore softness"));
    ui.separator();

    ui.label("Shore foam");
    ui.horizontal(|ui| {
        ui.label("colour");
        ui.color_edit_button_rgb(&mut look.foam_colour);
    });
    ui.add(egui::Slider::new(&mut look.foam_depth, 0.0..=1.0).text("depth"));
    ui.separator();

    detail_editor(ui, &mut look.detail);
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
