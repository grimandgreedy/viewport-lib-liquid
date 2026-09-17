//! The item a host submits each frame.

use std::sync::Arc;

use glam::{DVec2, Vec2, Vec3};
use viewport_lib_types::material::ItemSettings;

use crate::kind::{Dynamics, LiquidKind};
use crate::look::LiquidLook;
use crate::ripples::RippleField;
use crate::surface::{LiquidSurface, Patch};
use crate::waves::{SurfaceSample, WaveSet};

/// One body of liquid, as drawn this frame.
#[derive(Clone, Debug)]
pub struct LiquidItem {
    pub settings: ItemSettings,
    pub surface: LiquidSurface,
    /// The waves, and the rest level they move about, before `dynamics`
    /// scales them.
    pub waves: WaveSet,
    pub look: LiquidLook,
    pub dynamics: Dynamics,
    /// Ripples and wakes over the surface, from the host's
    /// [`RippleSim`](crate::RippleSim) for this body.
    pub ripples: Option<Arc<RippleField>>,
    /// How much wind the surface is open to, scaling its drifting fine
    /// ripples: 1 for open water, 0 for a sheltered pond or a tank, which
    /// then lies still until something moves it.
    pub wind: f32,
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
            dynamics: Dynamics::default(),
            ripples: None,
            wind: 1.0,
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

    pub fn with_kind(mut self, kind: LiquidKind) -> Self {
        self.look = kind.look;
        self.dynamics = kind.dynamics;
        self
    }

    pub fn with_ripples(mut self, field: Arc<RippleField>) -> Self {
        self.ripples = Some(field);
        self
    }

    pub fn with_wind(mut self, wind: f32) -> Self {
        self.wind = wind;
        self
    }

    pub fn at_time(mut self, time: f32) -> Self {
        self.time = time;
        self
    }

    /// The waves as drawn: `waves` scaled by `dynamics`.
    pub fn moving_waves(&self) -> WaveSet {
        self.dynamics.apply(&self.waves)
    }

    /// The surface as drawn at world `xy`, at the item's time, or `None` where
    /// the body has no surface.
    pub fn surface_at(&self, xy: Vec2) -> Option<SurfaceSample> {
        let mut s = self.wave_surface_at(xy)?;
        if let Some(field) = &self.ripples {
            let r = field.sample(xy.as_dvec2());
            let n = s.normal;
            s.height += r.height;
            s.normal = Vec3::new(n.x - r.slope.x * n.z, n.y - r.slope.y * n.z, n.z).normalize();
        }
        Some(s)
    }

    /// The surface from the waves and the source alone, without ripples.
    fn wave_surface_at(&self, xy: Vec2) -> Option<SurfaceSample> {
        let waves = self.moving_waves();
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

    /// The velocity the liquid flows with at world `xy`, in world units per
    /// second, or `None` where the body has no surface. Zero on a patch.
    pub fn flow_at(&self, xy: Vec2) -> Option<Vec2> {
        match &self.surface {
            LiquidSurface::Patch(patch) => patch.contains(xy.as_dvec2()).then_some(Vec2::ZERO),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flow_is_zero_on_a_patch() {
        let lake = LiquidItem::patch(DVec2::ZERO, Vec2::splat(5.0), WaveSet::new(0.0));
        assert_eq!(lake.flow_at(Vec2::new(1.0, 1.0)), Some(Vec2::ZERO));
        assert_eq!(lake.flow_at(Vec2::new(9.0, 1.0)), None);
    }
}
