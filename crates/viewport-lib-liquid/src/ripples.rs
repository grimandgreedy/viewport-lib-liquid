//! Ripples and wakes: a height field over part of a body, moved by the damped
//! wave equation and disturbed by what moves through the surface.
//!
//! The host owns a [`RippleSim`] for each body that ripples, steps it to the
//! scene time each frame with the disturbers in the water, and hands its
//! [`field`](RippleSim::field) to the body's item. The sim runs on the CPU on
//! a fixed step and uses only arithmetic that gives the same result on every
//! machine, so frame N of a run is the same picture everywhere, and the
//! queries a host makes about the surface read the heights that are drawn.
//!
//! The field is a square of cells that can follow a focus (the camera, or a
//! point the host chooses) across a larger body. Cells where the bed is above
//! the rest level are dry: ripples reflect off them, as they do off a shore.
//! The field's own edges absorb what reaches them.
//!
//! Besides the heights, the field keeps a track: where something has moved
//! through the surface lately, fading over a few seconds. A thin liquid draws
//! it as foam; on a liquid with a cover it parts the cover, as a wader opens
//! a path through weed.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use glam::{DVec2, DVec3, Vec2, Vec3};

use crate::kind::Dynamics;

/// Seconds per step. Steps are taken in whole numbers to reach the time a
/// frame asks for.
pub const RIPPLE_STEP: f32 = 1.0 / 120.0;

/// The most steps one call runs. A longer gap (a stall, a jump in time) is
/// skipped rather than replayed.
const MAX_STEPS: u32 = 16;

/// Ripple speed in water, in world units per second, before the liquid's
/// dynamics scale it.
const WAVE_SPEED: f32 = 1.0;

/// Depth below which waves slow down, as they do over a shelving shore.
const SHALLOW: f32 = 0.5;

/// Cells along each edge where the field absorbs what reaches it.
const BORDER: usize = 14;

/// How much of the water a disturber pushes aside shows in the surface. The
/// rest is taken as flowing round it below, so a ball sits in a shallow
/// dimple rather than a hole its own size.
const DISPLACE: f32 = 0.35;

/// Seconds a track takes to fade from full to none.
const TRACK_LIFE: f32 = 6.0;

/// Drops per square world unit per second that a downpour stirs the field
/// with. Only the largest drops are taken: the field cannot hold the rings
/// of most, which the surface draws instead.
const RAIN_DROPS: f32 = 6.0;
const RAIN_DEPTH: f32 = 0.002;

/// Something moving through the surface this frame: a ball, a hull, a wading
/// leg. A shape larger than a ball is a few disturbers in a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Disturber {
    /// The centre of the ball standing in for it, in world units.
    pub position: DVec3,
    pub radius: f32,
    /// World units per second. The sim moves the disturber along it between
    /// its steps.
    pub velocity: Vec3,
}

/// The size and placement of a ripple field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RippleSettings {
    /// Cells along each side.
    pub cells: u32,
    /// Size of a cell in world units. Ripples shorter than about four cells
    /// cannot be held.
    pub cell_size: f32,
    /// The body's rest level.
    pub level: f32,
}

impl Default for RippleSettings {
    fn default() -> Self {
        Self {
            cells: 256,
            cell_size: 0.1,
            level: 0.0,
        }
    }
}

type Bed = Box<dyn Fn(DVec2) -> f32 + Send + Sync>;

/// A ripple simulation over part of one body. See the module docs.
pub struct RippleSim {
    settings: RippleSettings,
    id: u64,
    n: usize,
    /// The cell index, in whole cells from the world origin, of cell (0, 0).
    corner: [i64; 2],
    /// Heights this step, the step before, and scratch for the next.
    height: Vec<f32>,
    previous: Vec<f32>,
    next: Vec<f32>,
    track: Vec<f32>,
    /// How fast waves move in each cell, as a share of the deep-water speed
    /// squared; zero where the cell is dry.
    shoal: Vec<f32>,
    /// Extra damping per step near the field's edges.
    sponge: Vec<f32>,
    bed: Option<Bed>,
    /// How hard it is raining on the field, from 0 to 1.
    rain: f32,
    /// The time the sim has been stepped to, or `None` before the first step.
    time: Option<f32>,
    field: Option<Arc<RippleField>>,
    generation: u64,
}

impl fmt::Debug for RippleSim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RippleSim")
            .field("settings", &self.settings)
            .field("corner", &self.corner)
            .field("time", &self.time)
            .finish_non_exhaustive()
    }
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

impl RippleSim {
    /// A still field of `settings`, centred on `focus`, wet everywhere until a
    /// bed is given.
    pub fn new(settings: RippleSettings, focus: DVec2) -> Self {
        let n = settings.cells.max(2 * BORDER as u32 + 4) as usize;
        let mut sponge = vec![0.0; n * n];
        for y in 0..n {
            for x in 0..n {
                let edge = x.min(y).min(n - 1 - x).min(n - 1 - y);
                if edge < BORDER {
                    let t = (BORDER - edge) as f32 / BORDER as f32;
                    sponge[y * n + x] = 0.12 * t * t;
                }
            }
        }
        let mut sim = Self {
            settings: RippleSettings {
                cells: n as u32,
                ..settings
            },
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            n,
            corner: [0, 0],
            height: vec![0.0; n * n],
            previous: vec![0.0; n * n],
            next: vec![0.0; n * n],
            track: vec![0.0; n * n],
            shoal: vec![1.0; n * n],
            sponge,
            bed: None,
            rain: 0.0,
            time: None,
            field: None,
            generation: 0,
        };
        sim.corner = sim.corner_for(focus);
        sim
    }

    /// Give the height of the bed under the body, so cells above the rest
    /// level are dry and waves slow over the shallows.
    pub fn with_bed(mut self, bed: impl Fn(DVec2) -> f32 + Send + Sync + 'static) -> Self {
        self.bed = Some(Box::new(bed));
        for i in 0..self.n * self.n {
            self.shoal[i] = self.shoal_at(i % self.n, i / self.n);
        }
        self
    }

    pub fn settings(&self) -> RippleSettings {
        self.settings
    }

    /// The time the sim has been stepped to.
    pub fn time(&self) -> Option<f32> {
        self.time
    }

    /// World XY of the centre of cell `(x, y)`.
    fn cell_centre(&self, x: usize, y: usize) -> DVec2 {
        let s = self.settings.cell_size as f64;
        DVec2::new(
            (self.corner[0] + x as i64) as f64 + 0.5,
            (self.corner[1] + y as i64) as f64 + 0.5,
        ) * s
    }

    fn corner_for(&self, focus: DVec2) -> [i64; 2] {
        let s = self.settings.cell_size as f64;
        let half = (self.n / 2) as i64;
        [
            (focus.x / s).floor() as i64 - half,
            (focus.y / s).floor() as i64 - half,
        ]
    }

    fn shoal_at(&self, x: usize, y: usize) -> f32 {
        let Some(bed) = &self.bed else { return 1.0 };
        let depth = self.settings.level - bed(self.cell_centre(x, y));
        if depth <= 0.0 {
            0.0
        } else {
            (depth / SHALLOW).clamp(0.15, 1.0)
        }
    }

    /// Keep the field over `focus`. It moves in whole cells, and only once the
    /// focus has strayed an eighth of the field from its middle, so it moves
    /// seldom; what moves out of the field is lost, and what moves in starts
    /// still.
    pub fn follow(&mut self, focus: DVec2) {
        let target = self.corner_for(focus);
        let slack = (self.n / 8) as i64;
        let dx = target[0] - self.corner[0];
        let dy = target[1] - self.corner[1];
        if dx.abs() <= slack && dy.abs() <= slack {
            return;
        }
        let n = self.n as i64;
        let old_corner = self.corner;
        self.corner = target;
        let shift = |v: &mut Vec<f32>| {
            let mut out = vec![0.0; v.len()];
            for y in 0..n {
                let sy = y + dy;
                if !(0..n).contains(&sy) {
                    continue;
                }
                for x in 0..n {
                    let sx = x + dx;
                    if (0..n).contains(&sx) {
                        out[(y * n + x) as usize] = v[(sy * n + sx) as usize];
                    }
                }
            }
            *v = out;
        };
        shift(&mut self.height);
        shift(&mut self.previous);
        shift(&mut self.track);
        shift(&mut self.shoal);
        // Cells that came in from outside the old field have no bed yet.
        for y in 0..self.n {
            for x in 0..self.n {
                let ox = self.corner[0] + x as i64 - old_corner[0];
                let oy = self.corner[1] + y as i64 - old_corner[1];
                if !(0..n).contains(&ox) || !(0..n).contains(&oy) {
                    self.shoal[y * self.n + x] = self.shoal_at(x, y);
                }
            }
        }
        self.changed();
    }

    /// Clear every ripple and the track, and forget the time stepped to.
    pub fn reset(&mut self) {
        self.height.fill(0.0);
        self.previous.fill(0.0);
        self.track.fill(0.0);
        self.time = None;
        self.changed();
    }

    /// Set how hard rain is falling on the field, from 0 (none) to 1 (a
    /// downpour). Each step, drops land at places and times that depend only
    /// on the step, so a run rains the same everywhere.
    pub fn set_rain(&mut self, rain: f32) {
        self.rain = rain.clamp(0.0, 1.0);
    }

    pub fn rain(&self) -> f32 {
        self.rain
    }

    /// The drops that land in the step ending at `at`.
    fn rain_step(&mut self, at: f32) {
        let s = self.settings.cell_size;
        let side = self.n as f32 * s;
        let expected = RAIN_DROPS * self.rain * side * side * RIPPLE_STEP;
        let step = (at / RIPPLE_STEP).round() as i64 as u64;
        let count = (expected as f64 + unit(mix(step, 0))).floor() as u64;
        let corner = DVec2::new(self.corner[0] as f64, self.corner[1] as f64) * s as f64;
        for k in 1..=count {
            let xy = corner
                + DVec2::new(unit(mix(step, 2 * k)), unit(mix(step, 2 * k + 1))) * side as f64;
            self.disturb(xy, 1.5 * s, RAIN_DEPTH);
        }
    }

    /// Push the surface down by `depth` at `xy`, in a smooth dent `radius`
    /// across, and let it go: a dropped stone, a raindrop, a tap on the
    /// water.
    pub fn disturb(&mut self, xy: DVec2, radius: f32, depth: f32) {
        let r = radius.max(self.settings.cell_size);
        self.each_cell_near(xy, r, |sim, i, d| {
            if sim.shoal[i] > 0.0 {
                let t = 1.0 - (d / r) * (d / r);
                let dent = depth * t * t;
                sim.height[i] -= dent;
                sim.previous[i] -= dent;
            }
        });
        self.changed();
    }

    /// Mark the track at `xy` by up to `amount`, fading out over `radius`:
    /// where something has just gone in, so the cover parts and thin
    /// liquids froth there.
    pub fn churn(&mut self, xy: DVec2, radius: f32, amount: f32) {
        let r = radius.max(self.settings.cell_size);
        self.each_cell_near(xy, r, |sim, i, d| {
            if sim.shoal[i] > 0.0 {
                sim.track[i] = (sim.track[i] + amount * (1.0 - d / r)).min(1.0);
            }
        });
        self.changed();
    }

    /// Step the field to `time` (scene seconds), with `disturbers` where they
    /// are at `time`, for a liquid of `dynamics`. Runs as many whole steps
    /// as fit; the first call only sets the clock. A time before the one
    /// stepped to starts the field again from still.
    pub fn step_to(&mut self, time: f32, dynamics: &Dynamics, disturbers: &[Disturber]) {
        let Some(mut now) = self.time else {
            self.time = Some(time);
            return;
        };
        if time < now - 0.5 * RIPPLE_STEP {
            self.reset();
            self.time = Some(time);
            return;
        }
        let mut steps = ((time - now) / RIPPLE_STEP + 1.0e-3).floor() as u32;
        if steps > MAX_STEPS {
            now = time - MAX_STEPS as f32 * RIPPLE_STEP;
            steps = MAX_STEPS;
        }
        for k in 1..=steps {
            let at = now + k as f32 * RIPPLE_STEP;
            for d in disturbers {
                // Where the disturber is at the end of this step and was at
                // its start.
                let back = (time - at) as f64;
                let end = d.position - d.velocity.as_dvec3() * back;
                let start = end - d.velocity.as_dvec3() * RIPPLE_STEP as f64;
                self.displace(start, d.radius, -1.0);
                self.displace(end, d.radius, 1.0);
                self.mark_track(end, d);
            }
            if self.rain > 0.0 {
                self.rain_step(at);
            }
            self.advance(dynamics);
        }
        if steps > 0 {
            self.time = Some(now + steps as f32 * RIPPLE_STEP);
            self.changed();
        }
    }

    /// One step of the damped wave equation. A dry neighbour mirrors the
    /// cell, so waves reflect off the shore; past the field's edge is still
    /// water, and the sponge there absorbs what arrives.
    fn advance(&mut self, dynamics: &Dynamics) {
        let n = self.n;
        let dt = RIPPLE_STEP;
        let c = WAVE_SPEED * dynamics.speed.max(0.05) * dt / self.settings.cell_size;
        let pull = (c * c).min(0.45);
        let viscosity = dynamics.viscosity.clamp(0.0, 1.0);
        let keep = 1.0 - (0.3 + 10.0 * viscosity * viscosity) * dt;
        // Thick liquid damps short ripples hardest.
        let smear = 0.1 * viscosity;
        let fade = 1.0 - dt / TRACK_LIFE;
        let (h, p, shoal) = (&self.height, &self.previous, &self.shoal);
        for y in 0..n {
            for x in 0..n {
                let i = y * n + x;
                if shoal[i] == 0.0 {
                    self.next[i] = 0.0;
                    continue;
                }
                let hi = h[i];
                let vi = hi - p[i];
                let mut sum_h = 0.0;
                let mut sum_v = 0.0;
                for j in [
                    (x > 0).then(|| i - 1),
                    (x + 1 < n).then(|| i + 1),
                    (y > 0).then(|| i - n),
                    (y + 1 < n).then(|| i + n),
                ] {
                    match j {
                        Some(j) if shoal[j] > 0.0 => {
                            sum_h += h[j];
                            sum_v += h[j] - p[j];
                        }
                        Some(_) => {
                            sum_h += hi;
                            sum_v += vi;
                        }
                        None => {}
                    }
                }
                let lap_h = sum_h - 4.0 * hi;
                let lap_v = sum_v - 4.0 * vi;
                let v = vi * (keep - self.sponge[i]) + smear * lap_v;
                self.next[i] = hi + v + pull * shoal[i] * lap_h;
            }
        }
        std::mem::swap(&mut self.previous, &mut self.height);
        std::mem::swap(&mut self.height, &mut self.next);
        for f in &mut self.track {
            *f = (*f * fade).max(0.0);
        }
    }

    /// Call `f(sim, index, distance)` for every cell within `radius` of `xy`.
    fn each_cell_near(&mut self, xy: DVec2, radius: f32, mut f: impl FnMut(&mut Self, usize, f32)) {
        let s = self.settings.cell_size as f64;
        let n = self.n as i64;
        let cx = (xy.x / s).floor() as i64 - self.corner[0];
        let cy = (xy.y / s).floor() as i64 - self.corner[1];
        let reach = (radius as f64 / s).ceil() as i64 + 1;
        for y in (cy - reach).max(0)..(cy + reach + 1).min(n) {
            for x in (cx - reach).max(0)..(cx + reach + 1).min(n) {
                let d = (self.cell_centre(x as usize, y as usize) - xy).length() as f32;
                if d < radius {
                    f(self, (y * n + x) as usize, d);
                }
            }
        }
    }

    /// Add `sign` times the surface a ball at `centre` pushes aside: the
    /// water it stands in is pushed out from under it and raised in a ring
    /// round it, by the same volume. The difference of two of these, a step
    /// apart, is what a moving ball does to the water: a bow wave ahead and a
    /// trough behind, or a ring as it bobs.
    fn displace(&mut self, centre: DVec3, radius: f32, sign: f32) {
        let level = self.settings.level;
        let r = radius.max(self.settings.cell_size);
        let reach = 2.5 * r;
        let xy = centre.truncate();
        let z = centre.z as f32;
        let submerged = |d: f32| {
            if d >= r {
                return 0.0;
            }
            let s = (r * r - d * d).sqrt();
            (level - (z - s)).clamp(0.0, 2.0 * s)
        };
        let ring = |d: f32| {
            if d < r {
                return 0.0;
            }
            let t = (d - 1.75 * r) / (0.75 * r);
            let w = (1.0 - t * t).max(0.0);
            w * w
        };
        let mut under = 0.0;
        let mut around = 0.0;
        self.each_cell_near(xy, reach, |sim, i, d| {
            if sim.shoal[i] > 0.0 {
                under += submerged(d);
                around += ring(d);
            }
        });
        if under == 0.0 {
            return;
        }
        let lift = if around > 0.0 { under / around } else { 0.0 };
        self.each_cell_near(xy, reach, |sim, i, d| {
            if sim.shoal[i] > 0.0 {
                // Moved, not set moving: the previous height moves with it.
                let dz = sign * DISPLACE * (lift * ring(d) - submerged(d));
                sim.height[i] += dz;
                sim.previous[i] += dz;
            }
        });
    }

    /// Mark the track where a disturber cuts through the surface, more the
    /// faster it moves.
    fn mark_track(&mut self, centre: DVec3, d: &Disturber) {
        let r = d.radius.max(self.settings.cell_size);
        let z = centre.z as f32;
        let level = self.settings.level;
        // Only while it is cutting the surface.
        if z - r > level || z + r < level {
            return;
        }
        let amount = 1.5 * d.velocity.length() * RIPPLE_STEP;
        if amount <= 0.0 {
            return;
        }
        let reach = 1.3 * r;
        self.each_cell_near(centre.truncate(), reach, |sim, i, dist| {
            if sim.shoal[i] > 0.0 {
                let t = 1.0 - dist / reach;
                sim.track[i] = (sim.track[i] + amount * t).min(1.0);
            }
        });
    }

    fn changed(&mut self) {
        self.generation += 1;
        self.field = None;
    }

    /// The field as it stands, for an item to draw and for queries. The same
    /// `Arc` is returned until the sim next changes.
    pub fn field(&mut self) -> Arc<RippleField> {
        if let Some(field) = &self.field {
            return Arc::clone(field);
        }
        let s = self.settings.cell_size as f64;
        let field = Arc::new(RippleField {
            id: self.id,
            generation: self.generation,
            origin: DVec2::new(self.corner[0] as f64 + 0.5, self.corner[1] as f64 + 0.5) * s,
            cell_size: self.settings.cell_size,
            cells: self.n as u32,
            height: self.height.clone(),
            track: self.track.clone(),
        });
        self.field = Some(Arc::clone(&field));
        field
    }
}

/// A well-mixed 64-bit hash of `a` and `b` (SplitMix64's finaliser).
fn mix(a: u64, b: u64) -> u64 {
    let mut x = a.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ b.wrapping_add(0x6a09_e667_f3bc_c909);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// `x` as a number in [0, 1).
fn unit(x: u64) -> f64 {
    (x >> 11) as f64 / (1u64 << 53) as f64
}

/// A ripple field as it stood at one step: heights above the rest level and
/// the track, cell by cell. Shared by the item that draws it and the host's
/// queries.
#[derive(Clone, PartialEq)]
pub struct RippleField {
    id: u64,
    generation: u64,
    /// World XY of the centre of cell (0, 0).
    origin: DVec2,
    cell_size: f32,
    cells: u32,
    height: Vec<f32>,
    track: Vec<f32>,
}

impl fmt::Debug for RippleField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RippleField")
            .field("id", &self.id)
            .field("generation", &self.generation)
            .field("origin", &self.origin)
            .field("cell_size", &self.cell_size)
            .field("cells", &self.cells)
            .finish_non_exhaustive()
    }
}

/// What a ripple field adds to the surface at one point.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RippleSample {
    pub height: f32,
    /// Rise per world unit along X and Y.
    pub slope: Vec2,
    /// How freshly something has moved through here, from 0 to 1.
    pub track: f32,
}

impl RippleField {
    /// Which sim this came from; the same for every step of one sim.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Counts the sim's changes; a newer field has a larger one.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn origin(&self) -> DVec2 {
        self.origin
    }

    pub fn cell_size(&self) -> f32 {
        self.cell_size
    }

    pub fn cells(&self) -> u32 {
        self.cells
    }

    /// Heights, row by row from the cell at `origin`.
    pub fn heights(&self) -> &[f32] {
        &self.height
    }

    pub fn track(&self) -> &[f32] {
        &self.track
    }

    /// The ripples at world `xy`, blended between cells as the shader blends
    /// them, and faded out towards the field's edges. Zero outside it.
    pub fn sample(&self, xy: DVec2) -> RippleSample {
        let n = self.cells as usize;
        let g = ((xy - self.origin) / self.cell_size as f64).as_vec2();
        let fade = edge_fade(g, n);
        if fade <= 0.0 {
            return RippleSample::default();
        }
        let at = |v: &[f32], x: i64, y: i64| {
            let x = x.clamp(0, n as i64 - 1) as usize;
            let y = y.clamp(0, n as i64 - 1) as usize;
            v[y * n + x]
        };
        let x0 = g.x.floor();
        let y0 = g.y.floor();
        let (fx, fy) = (g.x - x0, g.y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let blend = |v: &[f32]| {
            let a = at(v, x0, y0) + (at(v, x0 + 1, y0) - at(v, x0, y0)) * fx;
            let b = at(v, x0, y0 + 1) + (at(v, x0 + 1, y0 + 1) - at(v, x0, y0 + 1)) * fx;
            a + (b - a) * fy
        };
        // The slope blended from each cell's central difference, as the
        // shader's texture holds it.
        let two = 2.0 * self.cell_size;
        let slope_at = |x: i64, y: i64| {
            Vec2::new(
                at(&self.height, x + 1, y) - at(&self.height, x - 1, y),
                at(&self.height, x, y + 1) - at(&self.height, x, y - 1),
            ) / two
        };
        let sa = slope_at(x0, y0).lerp(slope_at(x0 + 1, y0), fx);
        let sb = slope_at(x0, y0 + 1).lerp(slope_at(x0 + 1, y0 + 1), fx);
        RippleSample {
            height: blend(&self.height) * fade,
            slope: sa.lerp(sb, fy) * fade,
            track: blend(&self.track) * fade,
        }
    }
}

/// How much of the field shows at grid position `g`: none past its edge,
/// fading in over the absorbing border. The shader fades the same way.
fn edge_fade(g: Vec2, n: usize) -> f32 {
    let last = (n - 1) as f32;
    let edge = g.x.min(g.y).min(last - g.x).min(last - g.y);
    smoothstep(0.0, BORDER as f32, edge)
}

/// Cells along each edge the field fades out over, for the shader.
#[cfg(all(test, feature = "gpu"))]
pub(crate) const FADE_CELLS: f32 = BORDER as f32;

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sim() -> RippleSim {
        RippleSim::new(
            RippleSettings {
                cells: 96,
                cell_size: 0.1,
                level: 0.0,
            },
            DVec2::ZERO,
        )
    }

    fn total(sim: &RippleSim) -> f32 {
        sim.height.iter().sum()
    }

    fn step_for(sim: &mut RippleSim, seconds: f32, disturbers: &[Disturber]) {
        let start = sim.time.unwrap_or(0.0);
        sim.step_to(start, &Dynamics::WATER, disturbers);
        let steps = (seconds / RIPPLE_STEP).round() as u32;
        for k in 1..=steps {
            sim.step_to(start + k as f32 * RIPPLE_STEP, &Dynamics::WATER, disturbers);
        }
    }

    #[test]
    fn a_dent_spreads_into_a_ring() {
        let mut s = sim();
        s.disturb(DVec2::ZERO, 0.3, 0.05);
        step_for(&mut s, 1.0, &[]);
        let field = s.field();
        // One second at a metre a second: the ring is near a metre out, and
        // the middle has settled well below the dent.
        let middle = field.sample(DVec2::ZERO).height.abs();
        let ring = (0..20)
            .map(|i| {
                field
                    .sample(DVec2::new(0.6 + i as f64 * 0.05, 0.0))
                    .height
                    .abs()
            })
            .fold(0.0, f32::max);
        assert!(ring > middle, "ring {ring}, middle {middle}");
        // Symmetric about the middle.
        let east = field.sample(DVec2::new(0.8, 0.0)).height;
        let north = field.sample(DVec2::new(0.0, 0.8)).height;
        assert!((east - north).abs() < 1.0e-5);
    }

    #[test]
    fn ripples_die_away() {
        let mut s = sim();
        s.disturb(DVec2::ZERO, 0.3, 0.05);
        step_for(&mut s, 0.2, &[]);
        let early = s.height.iter().map(|h| h.abs()).fold(0.0, f32::max);
        step_for(&mut s, 12.0, &[]);
        let late = s.height.iter().map(|h| h.abs()).fold(0.0, f32::max);
        assert!(late < early * 0.05, "{late} vs {early}");
    }

    #[test]
    fn thick_liquid_barely_ripples() {
        let run = |dynamics: Dynamics| {
            let mut s = sim();
            s.step_to(0.0, &dynamics, &[]);
            s.disturb(DVec2::ZERO, 0.3, 0.05);
            s.step_to(0.5, &dynamics, &[]);
            s.field().sample(DVec2::new(0.5, 0.0)).height.abs()
                + s.field().sample(DVec2::new(0.4, 0.0)).height.abs()
        };
        let water = run(Dynamics::WATER);
        let thick = run(Dynamics {
            amplitude: 0.12,
            speed: 0.2,
            viscosity: 0.85,
            density: 2700.0,
        });
        assert!(thick < water * 0.1, "thick {thick}, water {water}");
    }

    #[test]
    fn a_dry_wall_reflects() {
        // A wall a metre east of the dent: ripples come back from it.
        let mut s = sim().with_bed(|p| if p.x > 1.0 { 1.0 } else { -1.0 });
        s.disturb(DVec2::ZERO, 0.25, 0.05);
        step_for(&mut s, 1.6, &[]);
        let east = s.field().sample(DVec2::new(0.3, 0.0)).height.abs();
        let west = s.field().sample(DVec2::new(-0.3, 0.0)).height.abs();
        assert!(east > west * 1.5, "east {east}, west {west}");
        // Dry cells never move.
        assert_eq!(s.field().sample(DVec2::new(1.5, 0.0)).height, 0.0);
    }

    #[test]
    fn a_still_ball_bobbing_makes_rings_and_a_moving_one_a_wake() {
        let mut s = sim();
        let ball = |t: f32| Disturber {
            position: DVec3::new(-1.5 + 2.0 * t as f64, 0.0, 0.0),
            radius: 0.3,
            velocity: Vec3::new(2.0, 0.0, 0.0),
        };
        s.step_to(0.0, &Dynamics::WATER, &[ball(0.0)]);
        for k in 1..=120 {
            let t = k as f32 * RIPPLE_STEP;
            s.step_to(t, &Dynamics::WATER, &[ball(t)]);
        }
        let field = s.field();
        // Ahead of the ball is still; behind it the water is moving, and
        // its path is marked.
        let ahead = field.sample(DVec2::new(1.5, 0.0)).height.abs();
        let behind = (0..10)
            .map(|i| {
                field
                    .sample(DVec2::new(-0.5, 0.2 + i as f64 * 0.1))
                    .height
                    .abs()
            })
            .fold(0.0, f32::max);
        assert!(
            behind > 10.0 * ahead.max(1.0e-6),
            "behind {behind}, ahead {ahead}"
        );
        assert!(field.sample(DVec2::new(-0.5, 0.0)).track > 0.1);
        assert!(field.sample(DVec2::new(0.0, 2.5)).track == 0.0);
    }

    #[test]
    fn moving_a_ball_keeps_the_volume() {
        let mut s = sim();
        let ball = |x: f64| Disturber {
            position: DVec3::new(x, 0.0, 0.0),
            radius: 0.3,
            velocity: Vec3::X,
        };
        s.step_to(0.0, &Dynamics::WATER, &[ball(0.0)]);
        s.step_to(RIPPLE_STEP, &Dynamics::WATER, &[ball(RIPPLE_STEP as f64)]);
        assert!(total(&s).abs() < 1.0e-3, "{}", total(&s));
    }

    #[test]
    fn the_same_steps_give_the_same_field() {
        let run = || {
            let mut s = sim();
            s.disturb(DVec2::new(0.3, -0.2), 0.3, 0.05);
            step_for(&mut s, 0.7, &[]);
            s.field().heights().to_vec()
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn rain_stirs_the_field_the_same_each_run() {
        let run = |rain: f32| {
            let mut s = sim();
            s.set_rain(rain);
            step_for(&mut s, 0.5, &[]);
            s.field().heights().to_vec()
        };
        let still = run(0.0);
        assert!(still.iter().all(|h| *h == 0.0));
        let light = run(0.2);
        let heavy = run(1.0);
        assert_eq!(heavy, run(1.0));
        let stirred = |f: &[f32]| f.iter().map(|h| h.abs()).sum::<f32>();
        assert!(stirred(&light) > 0.0);
        assert!(stirred(&heavy) > 2.0 * stirred(&light));
    }

    #[test]
    fn churning_marks_the_track_round_a_point() {
        let mut s = sim();
        s.churn(DVec2::new(1.0, 0.5), 0.4, 0.8);
        let field = s.field();
        assert!(field.sample(DVec2::new(1.0, 0.5)).track > 0.6);
        assert_eq!(field.sample(DVec2::new(2.0, 0.5)).track, 0.0);
    }

    #[test]
    fn going_back_in_time_starts_again() {
        let mut s = sim();
        s.step_to(1.0, &Dynamics::WATER, &[]);
        s.disturb(DVec2::ZERO, 0.3, 0.05);
        s.step_to(1.1, &Dynamics::WATER, &[]);
        s.step_to(0.0, &Dynamics::WATER, &[]);
        assert!(s.height.iter().all(|&h| h == 0.0));
        assert_eq!(s.time(), Some(0.0));
    }

    #[test]
    fn following_keeps_ripples_in_place_in_the_world() {
        let mut s = sim();
        s.disturb(DVec2::new(2.0, 0.0), 0.3, 0.05);
        let before = s.field().sample(DVec2::new(2.0, 0.0)).height;
        // Less than an eighth of the field: it stays put.
        let corner = s.corner;
        s.follow(DVec2::new(0.5, 0.0));
        assert_eq!(s.corner, corner);
        s.follow(DVec2::new(2.0, 0.0));
        assert_ne!(s.corner, corner);
        let after = s.field().sample(DVec2::new(2.0, 0.0)).height;
        assert!((before - after).abs() < 1.0e-6 && before < 0.0);
    }

    #[test]
    fn the_field_fades_out_at_its_edge() {
        let mut s = sim();
        s.height.fill(0.01);
        s.changed();
        let field = s.field();
        assert!((field.sample(DVec2::ZERO).height - 0.01).abs() < 1.0e-6);
        assert_eq!(field.sample(DVec2::new(20.0, 0.0)).height, 0.0);
        let near_edge = field.sample(DVec2::new(4.7, 0.0)).height;
        assert!(near_edge > 0.0 && near_edge < 0.01);
    }
}
