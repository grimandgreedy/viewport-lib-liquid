//! Rain: rain falling on the lake. Each drop that lands sends a
//! small ring out over the surface; the largest also stir the lake's ripple
//! field, so a downpour roughens the water as a whole. Far off, the rings are
//! drawn broader and fainter and each drop's splash stays a bright speck, so
//! the rain is still seen; further still, the water dulls and lightens.

use std::sync::Arc;

use eframe::egui;
use glam::{DVec2, Vec2};
use viewport_lib::FrameData;
use viewport_lib_liquid::{LiquidItem, LiquidKind, Patch, RippleField, RippleSim, WaveSet};

use super::look_ui;
use super::ripples::lake_sim;
use super::wave_ui;
use crate::stage::WATER_HALF_EXTENT;

const CELLS: u32 = 384;

pub struct Rain {
    sim: RippleSim,
    field: Option<Arc<RippleField>>,
    pub kind: LiquidKind,
    pub set: WaveSet,
    /// How hard it is raining, from 0 to 1.
    pub rain: f32,
    /// Whether the rain stirs the ripple field as well as drawing rings.
    pub stirs: bool,
    /// Scale on the kind's fine ripples.
    pub breeze: f32,
    last_time: f32,
}

impl Default for Rain {
    fn default() -> Self {
        Self {
            sim: lake_sim(),
            field: None,
            kind: LiquidKind::water(),
            set: wave_ui::still(),
            rain: 0.6,
            stirs: true,
            breeze: 0.3,
            last_time: 0.0,
        }
    }
}

impl Rain {
    pub fn update(&mut self, time: f32) {
        if time < self.last_time {
            self.sim.reset();
        }
        self.last_time = time;
        self.sim.set_rain(if self.stirs { self.rain } else { 0.0 });
        self.sim.step_to(time, &self.kind.dynamics, &[]);
        self.field = Some(self.sim.field());
    }

    pub fn submit(&self, frame: &mut FrameData, time: f32) {
        let patch = Patch::new(DVec2::ZERO, Vec2::splat(WATER_HALF_EXTENT)).with_cells(CELLS);
        let mut item = LiquidItem::new(patch.into(), self.set.clone())
            .with_kind(self.kind)
            .with_rain(self.rain)
            .at_time(time);
        item.look.detail.strength *= self.breeze;
        if let Some(field) = &self.field {
            item = item.with_ripples(Arc::clone(field));
        }
        frame.scene.items_mut::<LiquidItem>().push(item);
    }

    pub fn configure(&mut self, key: &str, value: &str) -> Result<(), String> {
        match (key, value) {
            ("rain", v) => self.rain = look_ui::number(key, v)?.clamp(0.0, 1.0),
            ("stirs", "on") => self.stirs = true,
            ("stirs", "off") => self.stirs = false,
            ("breeze", v) => self.breeze = look_ui::number(key, v)?,
            ("preset", "still") => self.set = wave_ui::still(),
            ("preset", "calm") => self.set = wave_ui::calm(),
            ("preset", "choppy") => self.set = wave_ui::choppy(),
            _ => {
                return look_ui::configure(&mut self.kind.look, key, value)
                    .unwrap_or_else(|| Err(format!("rain has no option {key}={value}")));
            }
        }
        Ok(())
    }

    pub fn controls(&mut self, ui: &mut egui::Ui, dev: bool) {
        ui.heading("Rain");
        ui.label("Rain on the lake. Each drop sends a ring out over the surface, and the largest stir the lake's ripples. Far off the rings soften and the splashes stay as bright specks; further still the water dulls and lightens.");
        ui.separator();
        ui.add(egui::Slider::new(&mut self.rain, 0.0..=1.0).text("rain"));
        ui.checkbox(&mut self.stirs, "Stirs the ripples");
        ui.add(egui::Slider::new(&mut self.breeze, 0.0..=1.0).text("breeze"));
        if ui.button("Still the water").clicked() {
            self.sim.reset();
        }
        ui.separator();
        ui.label("Waves");
        wave_ui::editor(ui, &mut self.set, dev);
    }
}
