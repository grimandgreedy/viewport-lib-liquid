//! Travelling waves summed into a surface height field.

use glam::{Vec2, Vec3};

/// One travelling wave across the surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wave {
    /// Direction of travel in the XY plane. Normalised when sampled.
    pub direction: Vec2,
    /// Distance between crests, in world units.
    pub wavelength: f32,
    /// Height of a crest above the rest level.
    pub amplitude: f32,
    /// Speed the crests move at, in world units per second.
    pub speed: f32,
}

/// Height and normal of the surface at one point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceSample {
    /// World height of the surface.
    pub height: f32,
    /// Unit surface normal.
    pub normal: Vec3,
}

/// A surface at rest height `level`, moved by a sum of waves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WaveSet {
    pub level: f32,
    pub waves: Vec<Wave>,
}

impl WaveSet {
    pub fn new(level: f32) -> Self {
        Self {
            level,
            waves: Vec::new(),
        }
    }

    pub fn with_wave(mut self, wave: Wave) -> Self {
        self.waves.push(wave);
        self
    }

    /// The surface at `xy` at time `t` seconds.
    pub fn surface_at(&self, xy: Vec2, t: f32) -> SurfaceSample {
        let mut height = self.level;
        let mut slope = Vec2::ZERO;
        for w in &self.waves {
            if w.wavelength <= 0.0 {
                continue;
            }
            let dir = w.direction.normalize_or_zero();
            let k = std::f32::consts::TAU / w.wavelength;
            let phase = k * (dir.dot(xy) - w.speed * t);
            height += w.amplitude * phase.sin();
            slope += dir * (w.amplitude * k * phase.cos());
        }
        SurfaceSample {
            height,
            normal: Vec3::new(-slope.x, -slope.y, 1.0).normalize(),
        }
    }

    /// How far `point` is below the surface; negative above it.
    pub fn depth_at(&self, point: Vec3, t: f32) -> f32 {
        self.surface_at(point.truncate(), t).height - point.z
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(amplitude: f32) -> Wave {
        Wave {
            direction: Vec2::new(1.0, 0.3),
            wavelength: 4.0,
            amplitude,
            speed: 1.5,
        }
    }

    #[test]
    fn still_surface_is_flat_at_its_level() {
        let s = WaveSet::new(2.0).surface_at(Vec2::new(3.0, -1.0), 7.0);
        assert_eq!(s.height, 2.0);
        assert_eq!(s.normal, Vec3::Z);
    }

    #[test]
    fn height_stays_within_the_summed_amplitudes() {
        let set = WaveSet::new(0.0).with_wave(wave(0.3)).with_wave(wave(0.2));
        for i in 0..200 {
            let p = Vec2::new(i as f32 * 0.37, i as f32 * -0.11);
            let s = set.surface_at(p, i as f32 * 0.05);
            assert!(s.height.abs() <= 0.5 + 1e-5);
            assert!((s.normal.length() - 1.0).abs() < 1e-5);
            assert!(s.normal.z > 0.0);
        }
    }

    #[test]
    fn depth_is_positive_below_and_negative_above() {
        let set = WaveSet::new(1.0).with_wave(wave(0.1));
        assert!(set.depth_at(Vec3::new(0.0, 0.0, 0.0), 0.0) > 0.0);
        assert!(set.depth_at(Vec3::new(0.0, 0.0, 2.0), 0.0) < 0.0);
    }
}
