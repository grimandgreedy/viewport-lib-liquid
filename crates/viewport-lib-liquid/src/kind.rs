//! Kinds of liquid: a look and the way the liquid moves, as values.

use crate::look::{LiquidLook, SurfaceDetail};
use crate::waves::WaveSet;

/// How a liquid moves, applied to the waves it is given. A thick liquid
/// carries smaller, slower waves than water raised by the same wind, and
/// fewer fine ripples.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dynamics {
    /// Scale on the height of every wave.
    pub amplitude: f32,
    /// Scale on the speed of every wave and of the drifting ripples.
    pub speed: f32,
    /// How thick the liquid is, from 0 (water) to 1 (barely moving). Damps
    /// the fine ripples and the ripple sim, and drags on floating bodies.
    pub viscosity: f32,
    /// Mass per cubic world unit, in kilograms if the world is in metres: how
    /// hard the liquid lifts what is in it.
    pub density: f32,
}

impl Dynamics {
    pub const WATER: Self = Self {
        amplitude: 1.0,
        speed: 1.0,
        viscosity: 0.0,
        density: 1000.0,
    };

    /// `waves` as this liquid carries them.
    pub fn apply(&self, waves: &WaveSet) -> WaveSet {
        let mut out = waves.clone();
        for w in &mut out.waves {
            w.amplitude *= self.amplitude;
            w.speed *= self.speed;
        }
        out
    }

    /// `detail` as this liquid carries it: thicker liquids hold fewer and
    /// slower fine ripples.
    pub fn apply_detail(&self, detail: SurfaceDetail) -> SurfaceDetail {
        let thin = 1.0 - self.viscosity.clamp(0.0, 1.0);
        SurfaceDetail {
            strength: detail.strength * thin,
            drift: detail.drift * self.speed,
            ..detail
        }
    }
}

impl Default for Dynamics {
    fn default() -> Self {
        Self::WATER
    }
}

/// A kind of liquid: how it looks and how it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidKind {
    pub look: LiquidLook,
    pub dynamics: Dynamics,
}

impl LiquidKind {
    /// Clear lake water.
    pub fn water() -> Self {
        Self {
            look: LiquidLook::WATER,
            dynamics: Dynamics::WATER,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waves::Wave;
    use glam::Vec2;

    #[test]
    fn dynamics_scale_every_wave() {
        let set =
            WaveSet::new(0.5).with_wave(Wave::new(Vec2::X, 4.0, 0.2, 2.0).with_steepness(0.3));
        let d = Dynamics {
            amplitude: 0.5,
            speed: 0.25,
            viscosity: 0.0,
            density: 1000.0,
        };
        let w = d.apply(&set).waves[0];
        assert_eq!((w.amplitude, w.speed), (0.1, 0.5));
        assert_eq!((w.wavelength, w.steepness), (4.0, 0.3));
        assert_eq!(d.apply(&set).level, 0.5);
    }

    #[test]
    fn viscosity_damps_the_ripples() {
        let d = Dynamics {
            viscosity: 0.75,
            density: 1000.0,
            ..Dynamics::WATER
        };
        let detail = d.apply_detail(SurfaceDetail::BREEZE);
        assert!((detail.strength - SurfaceDetail::BREEZE.strength * 0.25).abs() < 1e-6);
    }
}
