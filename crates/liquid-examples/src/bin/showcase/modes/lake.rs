//! Lake: the basin filled with a liquid item. The waves are drawn on the GPU
//! with fine ripples over them, the surface reflects the sky and what stands
//! around it, and the basin's floor is seen through the water, fading with
//! depth.

use eframe::egui;
use glam::{DVec2, Vec2};
use viewport_lib::FrameData;
use viewport_lib_liquid::{LiquidItem, LiquidLook, Patch, WaveSet};

use super::look_ui::{self, LookEditor};
use super::wave_ui;
use crate::stage::WATER_HALF_EXTENT;

const CELLS: u32 = 384;

pub struct Lake {
    pub set: WaveSet,
    pub look: LiquidLook,
    editor: LookEditor,
}

impl Default for Lake {
    fn default() -> Self {
        Self {
            set: wave_ui::calm(),
            look: LiquidLook::WATER,
            editor: LookEditor::default(),
        }
    }
}

impl Lake {
    pub fn submit(&self, frame: &mut FrameData, time: f32) {
        let patch = Patch::new(DVec2::ZERO, Vec2::splat(WATER_HALF_EXTENT)).with_cells(CELLS);
        let item = LiquidItem::new(patch.into(), self.set.clone())
            .with_look(self.look)
            .at_time(time);
        frame.scene.items_mut::<LiquidItem>().push(item);
    }

    pub fn configure(&mut self, key: &str, value: &str) -> Result<(), String> {
        match (key, value) {
            ("preset", "still") => self.set = wave_ui::still(),
            ("preset", "calm") => self.set = wave_ui::calm(),
            ("preset", "choppy") => self.set = wave_ui::choppy(),
            ("preset", "swell") => self.set = wave_ui::swell(),
            _ => {
                return look_ui::configure(&mut self.look, key, value)
                    .unwrap_or_else(|| Err(format!("lake has no option {key}={value}")));
            }
        }
        Ok(())
    }

    pub fn controls(&mut self, ui: &mut egui::Ui, dev: bool) {
        ui.heading("Lake");
        ui.label("The basin filled with a liquid item: waves and fine ripples drawn on the GPU, the sky and the scene reflected, the floor seen through the water and fading with depth, foam and a soft edge at the shore.");
        ui.separator();

        wave_ui::editor(ui, &mut self.set, dev);
        if !dev {
            return;
        }
        ui.separator();

        if ui.button("Reset look").clicked() {
            self.look = LiquidLook::WATER;
        }
        look_ui::look_editor(ui, &mut self.look, &mut self.editor);
    }
}
