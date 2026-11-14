//! Wave presets and the wave editor, shared by every mode with waves.

use eframe::egui;
use glam::Vec2;
use viewport_lib_liquid::{MAX_WAVES, Wave, WaveSet};

use crate::stage::WATER_LEVEL;

/// A wave with the speed of a deep-water wave of its length.
fn wave(degrees: f32, wavelength: f32, amplitude: f32, steepness: f32) -> Wave {
    let a = degrees.to_radians();
    let speed = (9.81 * wavelength / std::f32::consts::TAU).sqrt();
    Wave::new(Vec2::new(a.cos(), a.sin()), wavelength, amplitude, speed).with_steepness(steepness)
}

/// Near-mirror water: one faint, long swell.
pub fn still() -> WaveSet {
    WaveSet::new(WATER_LEVEL).with_wave(wave(20.0, 12.0, 0.008, 0.0))
}

pub fn calm() -> WaveSet {
    WaveSet::new(WATER_LEVEL)
        .with_wave(wave(20.0, 7.0, 0.035, 0.25))
        .with_wave(wave(-5.0, 4.3, 0.022, 0.2))
        .with_wave(wave(50.0, 2.9, 0.014, 0.15))
        .with_wave(wave(-30.0, 1.7, 0.008, 0.12))
        .with_wave(wave(75.0, 1.1, 0.005, 0.1))
        .with_wave(wave(5.0, 0.7, 0.003, 0.08))
}

pub fn choppy() -> WaveSet {
    WaveSet::new(WATER_LEVEL)
        .with_wave(wave(10.0, 5.5, 0.12, 0.3))
        .with_wave(wave(-25.0, 3.6, 0.07, 0.25))
        .with_wave(wave(35.0, 2.3, 0.045, 0.2))
        .with_wave(wave(-55.0, 1.5, 0.025, 0.12))
        .with_wave(wave(70.0, 0.95, 0.014, 0.08))
}

pub fn swell() -> WaveSet {
    WaveSet::new(WATER_LEVEL)
        .with_wave(wave(0.0, 16.0, 0.28, 0.35))
        .with_wave(wave(15.0, 11.0, 0.12, 0.25))
        .with_wave(wave(-20.0, 6.0, 0.04, 0.15))
}

/// The preset buttons, and with `dev` the rest level and every wave's
/// settings.
pub fn editor(ui: &mut egui::Ui, set: &mut WaveSet, dev: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Preset:");
        if ui.button("Still").clicked() {
            *set = still();
        }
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
    if !dev {
        return;
    }
    ui.add(egui::Slider::new(&mut set.level, -1.5..=0.2).text("rest level"));
    ui.separator();

    let mut remove = None;
    for (i, w) in set.waves.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal_wrapped(|ui| {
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
            ui.add(egui::Slider::new(&mut w.steepness, 0.0..=1.0).text("steepness"));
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
        set.waves.push(wave(45.0, 3.0, 0.05, 0.1));
    }

    ui.separator();
    let peak: f32 = set.waves.iter().map(|w| w.amplitude).sum();
    ui.label(format!("Largest possible height above rest: {peak:.2}"));
    let steepness: f32 = set.waves.iter().map(|w| w.steepness).sum();
    if steepness >= 1.0 {
        ui.colored_label(
            egui::Color32::YELLOW,
            format!("Steepness adds up to {steepness:.2}: crests can fold over"),
        );
    }
}
