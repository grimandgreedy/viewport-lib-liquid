//! Travelling waves summed into a moving surface.
//!
//! Each wave lifts the surface as a sine and, with steepness, also draws it
//! towards the crests (the Gerstner form), so crests are sharp and troughs
//! broad. The GPU evaluates the same sum (`gpu/shaders/waves.wgsl`); the two
//! must be changed together so a query answers for the surface that is drawn.

use glam::{Vec2, Vec3};

/// How many waves a set uses. Waves past this are ignored, on the CPU and on
/// the GPU alike.
pub const MAX_WAVES: usize = 8;

/// Passes `surface_at` makes to find the surface point over a position.
const RESOLVE_PASSES: usize = 8;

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
    /// How far the surface is drawn towards the crests, from 0 (a sine) to 1
    /// (crests just come to a point). The steepness of all waves in a set
    /// should add up to less than 1, or crests fold over.
    pub steepness: f32,
}

impl Wave {
    /// A sine wave travelling along `direction`.
    pub fn new(direction: Vec2, wavelength: f32, amplitude: f32, speed: f32) -> Self {
        Self {
            direction,
            wavelength,
            amplitude,
            speed,
            steepness: 0.0,
        }
    }

    pub fn with_steepness(mut self, steepness: f32) -> Self {
        self.steepness = steepness;
        self
    }
}

/// A wave in the form the sum evaluates: unit direction and wavenumber.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ActiveWave {
    pub direction: Vec2,
    /// Radians per world unit along `direction`.
    pub wavenumber: f32,
    pub amplitude: f32,
    pub speed: f32,
    pub steepness: f32,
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

    /// The waves the sum uses: the first [`MAX_WAVES`], less any with no
    /// wavelength.
    pub(crate) fn active(&self) -> impl Iterator<Item = ActiveWave> + '_ {
        self.waves
            .iter()
            .take(MAX_WAVES)
            .filter(|w| w.wavelength > 0.0)
            .map(|w| ActiveWave {
                direction: w.direction.normalize_or_zero(),
                wavenumber: std::f32::consts::TAU / w.wavelength,
                amplitude: w.amplitude,
                speed: w.speed,
                steepness: w.steepness,
            })
    }

    /// Where the surface point that rests at `rest` is at time `t`: its
    /// horizontal offset from `rest`, its height above the rest level and its
    /// normal.
    fn displace(&self, rest: Vec2, t: f32) -> (Vec2, f32, Vec3) {
        let mut offset = Vec2::ZERO;
        let mut height = 0.0;
        let mut slope = Vec2::ZERO;
        // How much the waves squeeze the surface together horizontally:
        // the XX, XY and YY terms of a symmetric matrix.
        let mut squeeze = Vec3::ZERO;
        for w in self.active() {
            let phase = w.wavenumber * (w.direction.dot(rest) - w.speed * t);
            let (sin, cos) = phase.sin_cos();
            let d = w.direction;
            offset += d * (w.steepness / w.wavenumber * cos);
            height += w.amplitude * sin;
            slope += d * (w.amplitude * w.wavenumber * cos);
            squeeze += Vec3::new(d.x * d.x, d.x * d.y, d.y * d.y) * (w.steepness * sin);
        }
        let along_x = Vec3::new(1.0 - squeeze.x, -squeeze.y, slope.x);
        let along_y = Vec3::new(-squeeze.y, 1.0 - squeeze.z, slope.y);
        (offset, height, along_x.cross(along_y).normalize())
    }

    /// The rest position of the surface point the waves have moved to `xy`
    /// at time `t`.
    pub(crate) fn rest_at(&self, xy: Vec2, t: f32) -> Vec2 {
        // Each pass shrinks the error by the summed steepness.
        let mut rest = xy;
        for _ in 0..RESOLVE_PASSES {
            rest = xy - self.displace(rest, t).0;
        }
        rest
    }

    /// The surface at `xy` at time `t` seconds.
    pub fn surface_at(&self, xy: Vec2, t: f32) -> SurfaceSample {
        // The waves move surface points sideways, so find the point that has
        // moved to `xy`.
        let rest = self.rest_at(xy, t);
        let (_, height, normal) = self.displace(rest, t);
        SurfaceSample {
            height: self.level + height,
            normal,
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
        Wave::new(Vec2::new(1.0, 0.3), 4.0, amplitude, 1.5)
    }

    fn steep() -> WaveSet {
        WaveSet::new(0.5)
            .with_wave(wave(0.3).with_steepness(0.5))
            .with_wave(Wave::new(Vec2::new(-0.4, 1.0), 2.5, 0.1, 1.0).with_steepness(0.3))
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

    #[test]
    fn waves_past_the_limit_are_ignored() {
        let mut set = WaveSet::new(0.0);
        for _ in 0..MAX_WAVES {
            set.waves.push(wave(0.1));
        }
        let before = set.surface_at(Vec2::new(1.3, 0.4), 0.7);
        set.waves.push(wave(5.0));
        assert_eq!(set.surface_at(Vec2::new(1.3, 0.4), 0.7), before);
    }

    #[test]
    fn steep_waves_move_points_and_queries_find_them() {
        let set = steep();
        for i in 0..50 {
            let rest = Vec2::new(i as f32 * 0.31 - 7.0, i as f32 * 0.17);
            let t = i as f32 * 0.07;
            let (offset, height, normal) = set.displace(rest, t);
            let s = set.surface_at(rest + offset, t);
            assert!((s.height - (set.level + height)).abs() < 1e-4);
            assert!((s.normal - normal).length() < 1e-3);
        }
    }

    #[test]
    fn steep_normal_matches_the_surface_shape() {
        let set = steep();
        let (t, e) = (0.4, 1e-3);
        for i in 0..20 {
            let xy = Vec2::new(i as f32 * 0.43, 1.0 - i as f32 * 0.29);
            let dx = set.surface_at(xy + Vec2::X * e, t).height
                - set.surface_at(xy - Vec2::X * e, t).height;
            let dy = set.surface_at(xy + Vec2::Y * e, t).height
                - set.surface_at(xy - Vec2::Y * e, t).height;
            let expected = Vec3::new(-dx / (2.0 * e), -dy / (2.0 * e), 1.0).normalize();
            let n = set.surface_at(xy, t).normal;
            assert!((n - expected).length() < 2e-2, "{n} vs {expected}");
        }
    }

    #[test]
    fn steepness_sharpens_crests() {
        // A crest is narrower than a trough: the surface spends less of a
        // wavelength above the rest level than below it.
        let set =
            WaveSet::new(0.0).with_wave(Wave::new(Vec2::X, 4.0, 0.2, 0.0).with_steepness(0.6));
        let above = (0..400)
            .filter(|&i| set.surface_at(Vec2::new(i as f32 * 0.01, 0.0), 0.0).height > 0.0)
            .count();
        assert!(above < 180, "{above} of 400 above rest");
    }
}
