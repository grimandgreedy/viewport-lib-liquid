//! The look editor and its command-line options, shared by
//! every mode that draws a liquid item.

use eframe::egui;
use viewport_lib_liquid::LiquidLook;

pub fn number(key: &str, value: &str) -> Result<f32, String> {
    value
        .parse()
        .map_err(|_| format!("{key} takes a number, not {value}"))
}

/// Apply a `key=value` option to `look`. `None` when the key is not a look
/// option.
pub fn configure(look: &mut LiquidLook, key: &str, value: &str) -> Option<Result<(), String>> {
    let set = |field: &mut f32| number(key, value).map(|v| *field = v);
    Some(match key {
        "roughness" => set(&mut look.roughness),
        _ => return None,
    })
}

pub fn look_editor(ui: &mut egui::Ui, look: &mut LiquidLook) {
    ui.label("Look");
    ui.horizontal(|ui| {
        ui.label("body colour");
        ui.color_edit_button_rgb(&mut look.body_colour);
    });
    ui.add(egui::Slider::new(&mut look.roughness, 0.02..=1.0).text("roughness"));
}
