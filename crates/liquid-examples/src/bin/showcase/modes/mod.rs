//! The showcase modes. Each owns what it adds to the shared stage and the
//! controls that drive it.
//!
//! A frame runs in this order: `step` once per fixed step, `update` for work
//! on the CPU before the frame is assembled, then `submit` to add items to the
//! assembled frame.

mod boat;
mod floating;
mod lake;
mod look_ui;
mod ocean;
mod rain;
mod ripples;
mod wave_ui;

use crate::model::Model;
use crate::ship::SHIP;
use eframe::egui;
use viewport_lib::FrameData;
use viewport_lib::runners::ViewportInstance;
use viewport_lib_liquid::Liquid;
use viewport_lib_plugins::item_types::scatter_volume::ScatterVolumePlugin;

use crate::stage::{self, View};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModeId {
    Lake,
    Ripples,
    Floating,
    Ocean,
    Rain,
}

impl ModeId {
    pub const ALL: &'static [ModeId] = &[
        ModeId::Lake,
        ModeId::Ripples,
        ModeId::Floating,
        ModeId::Ocean,
        ModeId::Rain,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ModeId::Lake => "1: Lake",
            ModeId::Ripples => "2: Ripples",
            ModeId::Floating => "3: Floating",
            ModeId::Ocean => "4: Ocean",
            ModeId::Rain => "5: Rain",
        }
    }

    /// The name `--dump` takes.
    pub fn name(self) -> &'static str {
        match self {
            ModeId::Lake => "lake",
            ModeId::Ripples => "ripples",
            ModeId::Floating => "floating",
            ModeId::Ocean => "ocean",
            ModeId::Rain => "rain",
        }
    }

    /// The view a mode opens on.
    pub fn view(self) -> View {
        match self {
            ModeId::Lake => View::Home,
            ModeId::Ripples | ModeId::Floating | ModeId::Rain => View::Ripples,
            ModeId::Ocean => View::Ocean,
        }
    }

    /// The mode `step` places along the mode bar from this one, wrapping
    /// round at either end.
    pub fn cycled(self, step: isize) -> ModeId {
        let n = Self::ALL.len() as isize;
        let at = Self::ALL.iter().position(|&m| m == self).unwrap_or(0) as isize;
        Self::ALL[(at + step).rem_euclid(n) as usize]
    }

    pub fn from_name(name: &str) -> Option<ModeId> {
        Self::ALL.iter().copied().find(|m| m.name() == name)
    }
}

/// Every mode's state, and what they share, built once at startup.
pub struct Modes {
    lake: lake::Lake,
    ripples: ripples::Ripples,
    floating: floating::Floating,
    rain: rain::Rain,
    ocean: ocean::Ocean,
}

impl Modes {
    /// Install the liquid plugin and build every mode.
    pub fn build(
        instance: &mut ViewportInstance,
        device: &viewport_lib::gpu::Device,
        queue: &viewport_lib::gpu::Queue,
    ) -> Self {
        instance
            .install_plugin(Liquid, device, queue)
            .expect("liquid plugin");
        // The haze under the lake, after the liquid so it hazes the surface.
        instance
            .renderer_mut()
            .with_item_type_plugin(device, Box::new(ScatterVolumePlugin::default()))
            .expect("scatter volume plugin");
        // The Dutch ship, loaded once: the ocean's ship and the lake's boat.
        let ship = Model::load(instance, device, queue, SHIP);
        Self {
            lake: lake::Lake::default(),
            ripples: ripples::Ripples::build(instance, device, ship.as_ref()),
            floating: floating::Floating::build(instance, device, queue, ship.as_ref()),
            rain: rain::Rain::default(),
            ocean: ocean::Ocean::build(instance, device, ship.as_ref()),
        }
    }

    /// Show `active` and hide every other mode's content.
    pub fn activate(&mut self, instance: &mut ViewportInstance, active: ModeId) {
        self.ripples
            .set_visible(instance, active == ModeId::Ripples);
        self.floating
            .set_visible(instance, active == ModeId::Floating);
        self.ocean.set_visible(instance, active == ModeId::Ocean);
    }

    /// A click on the viewport, as a ray from `origin` along unit `dir`.
    pub fn click(
        &mut self,
        active: ModeId,
        instance: &mut ViewportInstance,
        origin: glam::Vec3,
        dir: glam::Vec3,
    ) {
        match active {
            ModeId::Ripples => self.ripples.click(origin, dir),
            ModeId::Floating => self.floating.click(instance, origin, dir),
            _ => {}
        }
    }

    /// Advance `active` by one fixed step.
    pub fn step(&mut self, active: ModeId, _dt: f32) {
        match active {
            ModeId::Lake | ModeId::Ripples | ModeId::Floating | ModeId::Rain | ModeId::Ocean => {}
        }
    }

    pub fn update(&mut self, active: ModeId, instance: &mut ViewportInstance, time: f32) {
        match active {
            ModeId::Ripples => self.ripples.update(instance, time),
            ModeId::Floating => self.floating.update(instance, time),
            ModeId::Ocean => self.ocean.update(instance, time),
            ModeId::Rain => self.rain.update(time),
            ModeId::Lake => {}
        }
    }

    /// Add `active`'s items to the assembled frame.
    pub fn submit(&mut self, active: ModeId, frame: &mut FrameData, time: f32) {
        match active {
            ModeId::Lake => self.lake.submit(frame, time),
            ModeId::Ripples => self.ripples.submit(frame, time),
            ModeId::Floating => self.floating.submit(frame, time),
            ModeId::Ocean => self.ocean.submit(frame, time),
            ModeId::Rain => self.rain.submit(frame, time),
        }
        stage::underwater(frame);
    }

    /// Apply a `key=value` option from the command line.
    pub fn configure(&mut self, active: ModeId, key: &str, value: &str) -> Result<(), String> {
        match active {
            ModeId::Lake => self.lake.configure(key, value),
            ModeId::Ripples => self.ripples.configure(key, value),
            ModeId::Floating => self.floating.configure(key, value),
            ModeId::Ocean => self.ocean.configure(key, value),
            ModeId::Rain => self.rain.configure(key, value),
        }
    }

    /// Draw `active`'s controls. `dev` adds the full look, wave and dynamics
    /// editors to the controls each mode shows by default.
    pub fn controls(&mut self, active: ModeId, ui: &mut egui::Ui, dev: bool) {
        match active {
            ModeId::Lake => self.lake.controls(ui, dev),
            ModeId::Ripples => self.ripples.controls(ui, dev),
            ModeId::Floating => self.floating.controls(ui, dev),
            ModeId::Ocean => self.ocean.controls(ui, dev),
            ModeId::Rain => self.rain.controls(ui, dev),
        }
    }
}
