//! The item a host submits each frame.

use std::sync::Arc;

use glam::{DVec2, Vec2, Vec3};
use viewport_lib_types::material::ItemSettings;

use crate::coast;
use crate::field::HeightField;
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
    /// How hard rain is falling on the surface, from 0 (none) to 1 (a
    /// downpour): rings spread from where the drops land. They are drawn
    /// only, so the queries answer for the surface without them; to have the
    /// rain stir the ripple field as well, give it to the sim
    /// ([`RippleSim::set_rain`](crate::RippleSim::set_rain)).
    pub rain: f32,
    /// How much wind the surface is open to, scaling its drifting fine
    /// ripples: 1 for open water, 0 for a sheltered pond or a tank, which
    /// then lies still until something moves it.
    pub wind: f32,
    /// Scene time in seconds that the waves are drawn at. Pass the same time
    /// to the CPU queries so they answer for the surface on screen.
    pub time: f32,
    /// The ground under a sea, as heights, where it comes near the surface:
    /// its waves shrink as the water shallows, break along the shore and run
    /// up the beach. Used by an [`Ocean`](crate::Ocean)'s surface only.
    pub bed: Option<Arc<HeightField>>,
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
            rain: 0.0,
            wind: 1.0,
            time: 0.0,
            bed: None,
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

    pub fn with_rain(mut self, rain: f32) -> Self {
        self.rain = rain;
        self
    }

    pub fn with_wind(mut self, wind: f32) -> Self {
        self.wind = wind;
        self
    }

    pub fn with_bed(mut self, bed: Arc<HeightField>) -> Self {
        self.bed = Some(bed);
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
            LiquidSurface::Ocean(field) => {
                let o = field.surface_at(xy.as_dvec2());
                let w = waves.surface_at(xy, self.time);
                let n = w.normal;
                // Near the shore the waves shrink, and the swash runs up the
                // beach over them.
                let ground = self.bed.as_ref().and_then(|b| {
                    let at = xy.as_dvec2();
                    Some((b.sample(at)?.height, b.reach_at(at)?))
                });
                let bed = ground.map(|g| g.0);
                let height = field.significant_height();
                let keep = bed.map_or(1.0, |b| coast::shoaling(waves.level - b, height));
                let sea = w.height + o.displacement.z * keep;
                let slope = o.slope * keep;
                let normal = Vec3::new(n.x - slope.x * n.z, n.y - slope.y * n.z, n.z).normalize();
                let Some((bed, reach)) = ground else {
                    return Some(SurfaceSample {
                        height: sea,
                        normal,
                    });
                };
                let period = field.peak_period();
                let sea = sea + coast::breaker(xy, self.time, waves.level - bed, height, period);
                let wash = waves.level + coast::swash(xy, self.time, height, period);
                let surface = coast::over_bed(sea, bed, reach, wash)?;
                Some(SurfaceSample {
                    height: surface,
                    normal: if surface > sea { Vec3::Z } else { normal },
                })
            }
            LiquidSurface::Field(field) => {
                let rest = waves.rest_at(xy, self.time).as_dvec2();
                let f = field.sample(rest)?;
                let w = WaveSet {
                    level: 0.0,
                    ..waves
                }
                .surface_at(xy, self.time);
                let n = w.normal;
                Some(SurfaceSample {
                    height: f.height + w.height,
                    normal: Vec3::new(n.x - f.slope.x * n.z, n.y - f.slope.y * n.z, n.z)
                        .normalize(),
                })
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
            LiquidSurface::Field(field) => field.sample(xy.as_dvec2()).map(|s| s.flow),
            LiquidSurface::Ocean(_) => Some(Vec2::ZERO),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sea_answers_for_its_waves_at_its_level() {
        use crate::ocean::{Ocean, OceanSpectrum};
        let field = Ocean::new(OceanSpectrum::default(), 9).at(2.0);
        let item = LiquidItem::new(Arc::clone(&field).into(), WaveSet::new(-2.0)).at_time(2.0);
        let xy = Vec2::new(5000.0, -3000.0);
        let s = item.surface_at(xy).expect("the sea is everywhere");
        let o = field.surface_at(xy.as_dvec2());
        assert!((s.height - (-2.0 + o.displacement.z)).abs() < 1.0e-5);
        assert!(s.normal.z > 0.5);
        assert_eq!(item.flow_at(xy), Some(Vec2::ZERO));
        assert!(item.depth_at(xy.extend(-10.0)).unwrap() > 0.0);
    }

    #[test]
    fn a_field_answers_for_its_own_heights_and_flow() {
        use crate::field::HeightField;
        // Two metres a side, rising a metre along X, flowing along Y.
        let heights = (0..3).flat_map(|_| [1.0, 1.5, 2.0]).collect();
        let mut field = HeightField::new(DVec2::new(10.0, 10.0), 1.0, 3, 3, heights);
        field.flow_mut().fill(Vec2::Y);
        let item = LiquidItem::new(Arc::new(field).into(), WaveSet::new(-50.0));
        let s = item
            .surface_at(Vec2::new(10.5, 11.0))
            .expect("on the field");
        assert!((s.height - 1.25).abs() < 1.0e-5, "{}", s.height);
        assert!(s.normal.x < -0.4 && s.normal.z > 0.8, "{}", s.normal);
        assert!((item.depth_at(Vec3::new(11.0, 11.0, 0.5)).unwrap() - 1.0).abs() < 1.0e-5);
        assert_eq!(item.flow_at(Vec2::new(11.0, 11.0)), Some(Vec2::Y));
        assert!(item.surface_at(Vec2::new(13.0, 11.0)).is_none());
        let (centre, half) = item.surface.bounds();
        assert_eq!((centre, half), (DVec2::new(11.0, 11.0), Vec2::ONE));
    }

    #[test]
    fn flow_is_zero_on_a_patch() {
        let lake = LiquidItem::patch(DVec2::ZERO, Vec2::splat(5.0), WaveSet::new(0.0));
        assert_eq!(lake.flow_at(Vec2::new(1.0, 1.0)), Some(Vec2::ZERO));
        assert_eq!(lake.flow_at(Vec2::new(9.0, 1.0)), None);
    }
}
