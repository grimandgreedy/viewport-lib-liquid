//! The open sea: waves from a spectrum the wind sets, out to the horizon.
//!
//! An [`Ocean`] holds the spectrum's random start and works out the sea at
//! any time with a fast Fourier transform, in a few cascades: square tiles
//! of different sizes laid over one another, each a grid of heights,
//! sideways pulls (which sharpen the crests and flatten the troughs) and
//! slopes that repeats across the sea, each holding its own band of
//! wavelengths. The host keeps one per sea and asks it for the field at each
//! frame's time ([`Ocean::at`]); the field is drawn and answers the queries,
//! so what floats rides the waves on screen.
//!
//! The spectrum is the Pierson-Moskowitz spectrum of a sea the wind has
//! raised fully, spread about the wind's direction, with little running
//! against it.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use glam::{DVec2, Vec2, Vec3};

use crate::buoyancy::GRAVITY;

/// Cells along each side of a cascade's grid.
pub const OCEAN_CELLS: usize = 64;

/// How many cascades a sea is made of.
pub const OCEAN_CASCADES: usize = 3;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

/// The sea the wind raises.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OceanSpectrum {
    /// Wind speed ten metres up, in metres per second. The waves' height
    /// grows with its square: about 1.4 m from crest to trough at 8 m/s.
    pub wind_speed: f32,
    /// The way the wind blows, in world XY.
    pub wind_direction: Vec2,
    /// How far crests are pulled sharp, from 0 (round) to about 1.5; past
    /// that the surface folds over itself.
    pub choppiness: f32,
    /// Scale on the waves' height.
    pub height: f32,
    /// Side of each cascade's tile, in world units, largest first. Sizes
    /// that are not multiples of one another hide where the tiles repeat.
    pub tiles: [f32; OCEAN_CASCADES],
}

impl Default for OceanSpectrum {
    fn default() -> Self {
        Self {
            wind_speed: 8.0,
            wind_direction: Vec2::X,
            choppiness: 0.9,
            height: 1.0,
            tiles: [251.0, 41.0, 7.3],
        }
    }
}

/// A complex number, for the transforms.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct C {
    re: f32,
    im: f32,
}

impl C {
    const ZERO: C = C { re: 0.0, im: 0.0 };

    fn new(re: f32, im: f32) -> Self {
        Self { re, im }
    }

    fn mul(self, o: C) -> C {
        C::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }

    fn add(self, o: C) -> C {
        C::new(self.re + o.re, self.im + o.im)
    }

    fn sub(self, o: C) -> C {
        C::new(self.re - o.re, self.im - o.im)
    }

    fn scale(self, s: f32) -> C {
        C::new(self.re * s, self.im * s)
    }

    fn conj(self) -> C {
        C::new(self.re, -self.im)
    }

    /// Times `i`.
    fn turn(self) -> C {
        C::new(-self.im, self.re)
    }

    fn unit(angle: f32) -> C {
        C::new(angle.cos(), angle.sin())
    }
}

/// `data` (a power of two long) turned from waves back into values in place:
/// `x[j] = sum over m of X[m] e^(2 pi i m j / n)`.
fn inverse(data: &mut [C], twiddles: &[C]) {
    let n = data.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if j > i {
            data.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let step = n / len;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let w = twiddles[k * step];
                let a = data[start + k];
                let b = data[start + k + len / 2].mul(w);
                data[start + k] = a.add(b);
                data[start + k + len / 2] = a.sub(b);
            }
        }
        len *= 2;
    }
}

/// The same over a square grid, row by row, `n` a side.
fn inverse_2d(data: &mut [C], n: usize, twiddles: &[C], column: &mut [C]) {
    for row in data.chunks_exact_mut(n) {
        inverse(row, twiddles);
    }
    for x in 0..n {
        for y in 0..n {
            column[y] = data[y * n + x];
        }
        inverse(column, twiddles);
        for y in 0..n {
            data[y * n + x] = column[y];
        }
    }
}

/// A well-mixed 64-bit hash of `a` and `b` (SplitMix64's finaliser).
fn mix(a: u64, b: u64) -> u64 {
    let mut z = a ^ b.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Two independent normal deviates from `seed` and `key` (Box-Muller).
fn normal_pair(seed: u64, key: u64) -> (f32, f32) {
    let h = mix(seed, key);
    let u1 = ((h >> 40) as f32 + 0.5) / (1u64 << 24) as f32;
    let u2 = ((h & 0xff_ffff) as f32 + 0.5) / (1u64 << 24) as f32;
    let r = (-2.0 * u1.ln()).sqrt();
    (r * (TAU * u2).cos(), r * (TAU * u2).sin())
}

/// The spectrum's density at wavevector `k`, in square metres per square
/// radian per metre: Pierson-Moskowitz for a fully raised sea, spread about
/// the wind as the square of the cosine, with a little against it.
fn density(spectrum: &OceanSpectrum, k: Vec2) -> f32 {
    let length = k.length();
    if length < 1.0e-6 || spectrum.wind_speed <= 0.0 {
        return 0.0;
    }
    let omega = (GRAVITY * length).sqrt();
    // The wind at 19.5 m, which the spectrum is written for.
    let peak = GRAVITY / (1.026 * spectrum.wind_speed);
    let s_omega =
        8.1e-3 * GRAVITY * GRAVITY / omega.powi(5) * (-0.74 * (peak / omega).powi(4)).exp();
    // Per unit wavenumber: d omega / d k = g / (2 omega).
    let s_k = s_omega * GRAVITY / (2.0 * omega);
    let wind = spectrum.wind_direction.normalize_or(Vec2::X);
    let along = k.dot(wind) / length;
    let spread = if along > 0.0 {
        along * along
    } else {
        0.07 * along * along
    };
    s_k / length * spread * (2.0 / PI)
}

/// One cascade's grids at one time: displacement (sideways X and Y, then up)
/// and slope per cell, and how fast the sideways pull changes across the
/// cell (along X of X, along Y of Y, along Y of X), from which where the
/// surface bunches up and breaks is found.
#[derive(Clone, Debug)]
struct Cascade {
    tile: f32,
    displacement: Vec<Vec3>,
    slope: Vec<Vec2>,
    stretch: Vec<Vec3>,
    /// The mean square slope the cascade's waves give.
    mean_square_slope: f32,
}

/// The sea at one time.
#[derive(Clone, Debug)]
pub struct OceanField {
    id: u64,
    generation: u64,
    time: f32,
    cascades: Vec<Cascade>,
    height: f32,
    period: f32,
}

/// The sea at one point.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OceanSample {
    /// How far the surface has moved from its rest point: sideways along X
    /// and Y, and up from the sea's level.
    pub displacement: Vec3,
    /// Rise per world unit along X and Y.
    pub slope: Vec2,
    /// How much the surface is squeezed together here, from 0 where it is
    /// not to 1 where it folds over itself: where waves break and whitecaps
    /// form.
    pub squeeze: f32,
}

impl OceanField {
    /// The same sea at other times, for the renderer's cache of uploads.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Changes with every new time.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn time(&self) -> f32 {
        self.time
    }

    /// The significant wave height, crest to trough: four times the
    /// deviation of the surface's height.
    pub fn significant_height(&self) -> f32 {
        self.height
    }

    /// Seconds between the largest waves, at the spectrum's peak.
    pub fn peak_period(&self) -> f32 {
        self.period
    }

    /// Side of each cascade's tile, in world units.
    pub fn tiles(&self) -> [f32; OCEAN_CASCADES] {
        std::array::from_fn(|c| self.cascades[c].tile)
    }

    /// The mean square slope each cascade's waves give, for how much a pixel
    /// too coarse to draw them roughens.
    pub fn mean_square_slopes(&self) -> [f32; OCEAN_CASCADES] {
        std::array::from_fn(|c| self.cascades[c].mean_square_slope)
    }

    /// Cascade `c`'s grids, row by row: displacement, slope and stretch.
    pub(crate) fn grids(&self, c: usize) -> (&[Vec3], &[Vec2], &[Vec3]) {
        let c = &self.cascades[c];
        (&c.displacement, &c.slope, &c.stretch)
    }

    /// The sea at rest point `rest` (world XY): where the point there has
    /// moved, the slope there and how squeezed it is, blended between cells.
    pub fn sample(&self, rest: DVec2) -> OceanSample {
        let n = OCEAN_CELLS;
        let mut displacement = Vec3::ZERO;
        let mut slope = Vec2::ZERO;
        let mut stretch = Vec3::ZERO;
        for c in &self.cascades {
            let g = rest / c.tile as f64 * n as f64;
            let base = g.floor();
            let f = (g - base).as_vec2();
            let wrap = |v: f64| v.rem_euclid(n as f64) as usize;
            let (x0, y0) = (wrap(base.x), wrap(base.y));
            let (x1, y1) = ((x0 + 1) % n, (y0 + 1) % n);
            let at = |x: usize, y: usize| y * n + x;
            let blend3 = |v: &[Vec3]| {
                v[at(x0, y0)]
                    .lerp(v[at(x1, y0)], f.x)
                    .lerp(v[at(x0, y1)].lerp(v[at(x1, y1)], f.x), f.y)
            };
            let blend2 = |v: &[Vec2]| {
                v[at(x0, y0)]
                    .lerp(v[at(x1, y0)], f.x)
                    .lerp(v[at(x0, y1)].lerp(v[at(x1, y1)], f.x), f.y)
            };
            displacement += blend3(&c.displacement);
            slope += blend2(&c.slope);
            stretch += blend3(&c.stretch);
        }
        OceanSample {
            displacement,
            slope,
            squeeze: squeeze(stretch),
        }
    }

    /// The sea over world point `xy`: the point whose sideways pull has
    /// brought it over `xy`, found by working back from `xy` a few times.
    pub fn surface_at(&self, xy: DVec2) -> OceanSample {
        let mut rest = xy;
        let mut s = self.sample(rest);
        for _ in 0..4 {
            rest = xy - s.displacement.truncate().as_dvec2();
            s = self.sample(rest);
        }
        s
    }
}

/// How squeezed the surface is, from how fast its sideways pull changes: one
/// less the factor its area is scaled by, clamped to 0 to 1.
fn squeeze(stretch: Vec3) -> f32 {
    let jacobian = (1.0 + stretch.x) * (1.0 + stretch.y) - stretch.z * stretch.z;
    (1.0 - jacobian).clamp(0.0, 1.0)
}

/// The wavevectors a cascade holds, as an index along a side into the
/// wavenumber it stands for.
fn wavenumber(i: usize, tile: f32) -> f32 {
    let n = OCEAN_CELLS as i32;
    let m = if (i as i32) < n / 2 {
        i as i32
    } else {
        i as i32 - n
    };
    TAU * m as f32 / tile
}

/// A sea: its spectrum's random start, and the field last worked out.
pub struct Ocean {
    spectrum: OceanSpectrum,
    /// Per cascade, each wavevector's starting amplitude, and the one for
    /// the opposite wavevector, conjugated.
    starts: Vec<Vec<(C, C)>>,
    twiddles: Vec<C>,
    field: Arc<OceanField>,
}

impl Ocean {
    /// A sea with `spectrum`, its waves placed by `seed`: the same seed gives
    /// the same sea.
    pub fn new(spectrum: OceanSpectrum, seed: u64) -> Self {
        let n = OCEAN_CELLS;
        let twiddles = (0..n / 2)
            .map(|k| C::unit(TAU * k as f32 / n as f32))
            .collect();
        let tiles = spectrum.tiles;
        // Each cascade holds the wavelengths between its neighbours': from
        // where the larger one's grid grows too coarse up to where its own
        // does.
        let nyquist = |tile: f32| PI * n as f32 / tile;
        let bands: Vec<(f32, f32)> = (0..OCEAN_CASCADES)
            .map(|c| {
                let low = if c == 0 {
                    0.0
                } else {
                    0.75 * nyquist(tiles[c - 1])
                };
                let high = if c + 1 < OCEAN_CASCADES {
                    0.75 * nyquist(tiles[c])
                } else {
                    0.9 * nyquist(tiles[c])
                };
                (low, high)
            })
            .collect();
        let amplitude = |c: usize, x: usize, y: usize| -> C {
            let tile = tiles[c];
            let k = Vec2::new(wavenumber(x, tile), wavenumber(y, tile));
            let (low, high) = bands[c];
            let length = k.length();
            if length < low || length >= high {
                return C::ZERO;
            }
            let dk = TAU / tile;
            let key = ((c as u64) << 32) | ((y as u64) << 16) | x as u64;
            let (a, b) = normal_pair(seed, key);
            let size = (density(&spectrum, k) * dk * dk * 0.5).sqrt()
                * spectrum.height
                * std::f32::consts::FRAC_1_SQRT_2;
            C::new(a, b).scale(size)
        };
        let starts: Vec<Vec<(C, C)>> = (0..OCEAN_CASCADES)
            .map(|c| {
                let mut out = Vec::with_capacity(n * n);
                for y in 0..n {
                    for x in 0..n {
                        let here = amplitude(c, x, y);
                        let opposite = amplitude(c, (n - x) % n, (n - y) % n).conj();
                        out.push((here, opposite));
                    }
                }
                out
            })
            .collect();
        let variance: f32 = starts
            .iter()
            .flatten()
            .map(|(a, b)| a.re * a.re + a.im * a.im + b.re * b.re + b.im * b.im)
            .sum();
        let peak = 0.877 * GRAVITY / (1.026 * spectrum.wind_speed.max(0.1));
        let mut ocean = Self {
            spectrum,
            starts,
            twiddles,
            field: Arc::new(OceanField {
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                generation: 0,
                time: f32::NAN,
                cascades: Vec::new(),
                height: 4.0 * variance.sqrt(),
                period: TAU / peak,
            }),
        };
        ocean.at(0.0);
        ocean
    }

    pub fn spectrum(&self) -> &OceanSpectrum {
        &self.spectrum
    }

    /// The sea at `time`, worked out again only when the time has changed.
    pub fn at(&mut self, time: f32) -> Arc<OceanField> {
        if self.field.time != time {
            let cascades = (0..OCEAN_CASCADES).map(|c| self.cascade(c, time)).collect();
            self.field = Arc::new(OceanField {
                id: self.field.id,
                generation: NEXT_GENERATION.fetch_add(1, Ordering::Relaxed),
                time,
                cascades,
                height: self.field.height,
                period: self.field.period,
            });
        }
        Arc::clone(&self.field)
    }

    fn cascade(&self, c: usize, time: f32) -> Cascade {
        let n = OCEAN_CELLS;
        let tile = self.spectrum.tiles[c];
        let chop = self.spectrum.choppiness;
        // Height and slope along X, sideways pull along X and Y, slope along
        // Y: each pair of real grids made in one transform, as the real and
        // imaginary parts.
        let mut height_slope_x = vec![C::ZERO; n * n];
        let mut pull = vec![C::ZERO; n * n];
        let mut slope_y = vec![C::ZERO; n * n];
        let mut mean_square_slope = 0.0;
        for y in 0..n {
            for x in 0..n {
                let i = y * n + x;
                let k = Vec2::new(wavenumber(x, tile), wavenumber(y, tile));
                let length = k.length();
                let (start, opposite) = self.starts[c][i];
                let omega = (GRAVITY * length).sqrt();
                let h = start
                    .mul(C::unit(omega * time))
                    .add(opposite.mul(C::unit(-omega * time)));
                let along = if length > 1.0e-6 {
                    k / length
                } else {
                    Vec2::ZERO
                };
                // Slope: i k h. Pull towards the crests: -i k/|k| h.
                let sx = h.turn().scale(k.x);
                let sy = h.turn().scale(k.y);
                let px = h.turn().scale(-along.x * chop);
                let py = h.turn().scale(-along.y * chop);
                height_slope_x[i] = h.add(sx.turn());
                pull[i] = px.add(py.turn());
                slope_y[i] = sy;
                let (a, _) = self.starts[c][i];
                mean_square_slope += 2.0 * (a.re * a.re + a.im * a.im) * length * length;
            }
        }
        let mut column = vec![C::ZERO; n];
        inverse_2d(&mut height_slope_x, n, &self.twiddles, &mut column);
        inverse_2d(&mut pull, n, &self.twiddles, &mut column);
        inverse_2d(&mut slope_y, n, &self.twiddles, &mut column);
        let displacement: Vec<Vec3> = (0..n * n)
            .map(|i| Vec3::new(pull[i].re, pull[i].im, height_slope_x[i].re))
            .collect();
        let slope = (0..n * n)
            .map(|i| Vec2::new(height_slope_x[i].im, slope_y[i].re))
            .collect();
        // How fast the pull changes across each cell, by central differences.
        let cell = tile / n as f32;
        let stretch = (0..n * n)
            .map(|i| {
                let (x, y) = (i % n, i / n);
                let d = |dx: usize, dy: usize| displacement[((y + dy) % n) * n + (x + dx) % n];
                let (right, left) = (d(1, 0), d(n - 1, 0));
                let (up, down) = (d(0, 1), d(0, n - 1));
                Vec3::new(
                    (right.x - left.x) / (2.0 * cell),
                    (up.y - down.y) / (2.0 * cell),
                    (up.x - down.x) / (2.0 * cell),
                )
            })
            .collect();
        Cascade {
            tile,
            displacement,
            slope,
            stretch,
            mean_square_slope,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_inverse_transform_rebuilds_a_wave() {
        let n = 16;
        let twiddles: Vec<C> = (0..n / 2)
            .map(|k| C::unit(TAU * k as f32 / n as f32))
            .collect();
        let mut data = vec![C::ZERO; n];
        // cos(2 pi 3 j / n): half at +3 and half at -3.
        data[3] = C::new(0.5, 0.0);
        data[n - 3] = C::new(0.5, 0.0);
        inverse(&mut data, &twiddles);
        for (j, v) in data.iter().enumerate() {
            let want = (TAU * 3.0 * j as f32 / n as f32).cos();
            assert!(
                (v.re - want).abs() < 1.0e-5 && v.im.abs() < 1.0e-5,
                "{j}: {v:?}"
            );
        }
    }

    #[test]
    fn a_wind_raises_waves_of_about_the_right_height() {
        let mut ocean = Ocean::new(OceanSpectrum::default(), 7);
        let field = ocean.at(3.0);
        // Significant wave height, four times the deviation, against the
        // spectrum's 0.21 U^2 / g.
        let mut sum = 0.0;
        let mut count = 0.0;
        for y in 0..40 {
            for x in 0..40 {
                let h = field
                    .sample(DVec2::new(x as f64 * 6.1, y as f64 * 5.3))
                    .displacement
                    .z as f64;
                sum += h * h;
                count += 1.0;
            }
        }
        let significant = 4.0 * (sum / count).sqrt() as f32;
        let want = 0.21 * 8.0 * 8.0 / GRAVITY;
        let told = field.significant_height();
        assert!(
            (told - significant).abs() < 0.35 * want,
            "{told} told, {significant} found"
        );
        assert!(field.peak_period() > 4.0 && field.peak_period() < 8.0);
        assert!(
            significant > 0.6 * want && significant < 1.5 * want,
            "{significant} m against {want} m"
        );
    }

    #[test]
    fn the_sea_moves_and_repeats_the_same_from_its_seed() {
        let mut a = Ocean::new(OceanSpectrum::default(), 3);
        let mut b = Ocean::new(OceanSpectrum::default(), 3);
        let p = DVec2::new(12.0, -40.0);
        let (fa, fb) = (a.at(2.0), b.at(2.0));
        assert_eq!(fa.sample(p), fb.sample(p));
        let later = a.at(2.5);
        assert_ne!(later.sample(p), fa.sample(p));
        assert_ne!(later.generation(), fa.generation());
        assert_eq!(later.id(), fa.id());
    }

    #[test]
    fn the_slope_follows_the_rise_of_the_height() {
        let spectrum = OceanSpectrum {
            choppiness: 0.0,
            ..Default::default()
        };
        let field = Ocean::new(spectrum, 11).at(1.0);
        // The finest waves are near what the grid holds, where blending
        // between cells loses some of their rise, so compare the two as a
        // correlation rather than value for value.
        let e = 0.02;
        let (mut sr, mut ss, mut rr) = (0.0f64, 0.0f64, 0.0f64);
        for i in 0..400 {
            let p = DVec2::new(1.37 * i as f64, -0.91 * i as f64);
            let h = |d: DVec2| field.sample(p + d).displacement.z;
            let rise = Vec2::new(
                h(DVec2::new(e, 0.0)) - h(DVec2::new(-e, 0.0)),
                h(DVec2::new(0.0, e)) - h(DVec2::new(0.0, -e)),
            ) / (2.0 * e as f32);
            let slope = field.sample(p).slope;
            sr += rise.dot(slope) as f64;
            ss += slope.length_squared() as f64;
            rr += rise.length_squared() as f64;
        }
        let correlation = sr / (ss * rr).sqrt();
        assert!(correlation > 0.8, "{correlation}");
    }

    #[test]
    fn the_surface_over_a_point_is_found_through_the_pull() {
        let field = Ocean::new(OceanSpectrum::default(), 5).at(4.0);
        for i in 0..10 {
            let xy = DVec2::new(17.0 * i as f64, 9.0 * i as f64);
            let s = field.surface_at(xy);
            let rest = xy - s.displacement.truncate().as_dvec2();
            let moved = rest + field.sample(rest).displacement.truncate().as_dvec2();
            assert!((moved - xy).length() < 0.02, "{i}: {moved} for {xy}");
        }
    }
}
