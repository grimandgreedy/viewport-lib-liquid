//! The item a host submits each frame.

use glam::{DVec2, Vec2, Vec3};
use viewport_lib_types::material::ItemSettings;

use crate::look::LiquidLook;
use crate::surface::{LiquidSurface, Patch};
use crate::waves::{SurfaceSample, WaveSet};

/// One body of liquid, as drawn this frame.
#[derive(Clone, Debug)]
pub struct LiquidItem {
    pub settings: ItemSettings,
    pub surface: LiquidSurface,
    /// The waves, and the rest level they move about.
    pub waves: WaveSet,
    pub look: LiquidLook,
    /// Scene time in seconds that the waves are drawn at. Pass the same time
    /// to the CPU queries so they answer for the surface on screen.
    pub time: f32,
}

impl LiquidItem {
    pub fn new(surface: LiquidSurface, waves: WaveSet) -> Self {
        Self {
            settings: ItemSettings::default(),
            surface,
            waves,
            look: LiquidLook::default(),
            time: 0.0,
        }
    }

    /// A rectangular patch centred on `centre`.
    pub fn patch(centre: DVec2, half_extent: Vec2, waves: WaveSet) -> Self {
        Self::new(LiquidSurface::Patch(Patch::new(centre, half_extent)), waves)
    }

    pub fn with_look(mut self, look: LiquidLook) -> Self {
        self.look = look;
        self
    }

    pub fn at_time(mut self, time: f32) -> Self {
        self.time = time;
        self
    }

    /// The surface as drawn at world `xy`, at the item's time, or `None` where
    /// the body has no surface.
    pub fn surface_at(&self, xy: Vec2) -> Option<SurfaceSample> {
        self.wave_surface_at(xy)
    }

    /// The surface from the waves.
    fn wave_surface_at(&self, xy: Vec2) -> Option<SurfaceSample> {
        let waves = &self.waves;
        match &self.surface {
            LiquidSurface::Patch(patch) => {
                let rest = waves.rest_at(xy, self.time);
                patch
                    .contains(rest.as_dvec2())
                    .then(|| waves.surface_at(xy, self.time))
            }
        }
    }

    /// How far `point` is below the surface as drawn, negative above it, or
    /// `None` where the body has no surface.
    pub fn depth_at(&self, point: Vec3) -> Option<f32> {
        Some(self.surface_at(point.truncate())?.height - point.z)
    }
}
