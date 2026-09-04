//! Wave presets and the wave editor, shared by every mode with waves.

use eframe::egui;
use glam::Vec2;
use viewport_lib_liquid::{MAX_WAVES, Wave, WaveSet};

use crate::stage::WATER_LEVEL;

fn wave(degrees: f32, wavelength: f32, amplitude: f32, speed: f32) -> Wave {
    let a = degrees.to_radians();
    Wave {
        direction: Vec2::new(a.cos(), a.sin()),
        wavelength,
        amplitude,
        speed,
    }
}

pub fn calm() -> WaveSet {
    WaveSet::new(WATER_LEVEL)
        .with_wave(wave(20.0, 9.0, 0.06, 1.4))
        .with_wave(wave(-35.0, 4.5, 0.03, 1.0))
        .with_wave(wave(80.0, 2.3, 0.012, 0.8))
        .with_wave(wave(150.0, 0.9, 0.004, 0.6))
}

pub fn choppy() -> WaveSet {
    WaveSet::new(WATER_LEVEL)
        .with_wave(wave(10.0, 6.0, 0.16, 2.2))
        .with_wave(wave(-50.0, 3.4, 0.09, 1.8))
        .with_wave(wave(65.0, 1.9, 0.05, 1.4))
        .with_wave(wave(140.0, 1.1, 0.025, 1.2))
}

pub fn swell() -> WaveSet {
    WaveSet::new(WATER_LEVEL)
        .with_wave(wave(0.0, 16.0, 0.28, 3.0))
        .with_wave(wave(15.0, 11.0, 0.12, 2.5))
}

/// Preset buttons, the rest level and one block of sliders per wave.
pub fn editor(ui: &mut egui::Ui, set: &mut WaveSet) {
    ui.horizontal(|ui| {
        ui.label("Preset:");
        if ui.button("Calm").clicked() {
            *set = calm();
        }
        if ui.button("Choppy").clicked() {
            *set = choppy();
        }
        if ui.button("Swell").clicked() {
            *set = swell();
        }
    });
    ui.add(egui::Slider::new(&mut set.level, -1.5..=0.2).text("rest level"));
    ui.separator();

    let mut remove = None;
    for (i, w) in set.waves.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("Wave {}", i + 1));
                if ui.small_button("remove").clicked() {
                    remove = Some(i);
                }
            });
            let mut degrees = w.direction.y.atan2(w.direction.x).to_degrees();
            if ui
                .add(egui::Slider::new(&mut degrees, -180.0..=180.0).text("direction"))
                .changed()
            {
                let a = degrees.to_radians();
                w.direction = Vec2::new(a.cos(), a.sin());
            }
            ui.add(
                egui::Slider::new(&mut w.wavelength, 0.5..=30.0)
                    .logarithmic(true)
                    .text("wavelength"),
            );
            ui.add(egui::Slider::new(&mut w.amplitude, 0.0..=0.5).text("amplitude"));
            ui.add(egui::Slider::new(&mut w.speed, 0.0..=6.0).text("speed"));
        });
        ui.add_space(4.0);
    }
    if let Some(i) = remove {
        set.waves.remove(i);
    }
    if ui
        .add_enabled(set.waves.len() < MAX_WAVES, egui::Button::new("Add wave"))
        .clicked()
    {
        set.waves.push(wave(45.0, 3.0, 0.05, 1.5));
    }

    ui.separator();
    let peak: f32 = set.waves.iter().map(|w| w.amplitude).sum();
    ui.label(format!("Largest possible height above rest: {peak:.2}"));
}
