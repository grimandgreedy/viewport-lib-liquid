//! Where a sea meets the land.
//!
//! Given the ground under a sea ([`LiquidItem::with_bed`](crate::LiquidItem::with_bed)),
//! its waves shrink as the water shallows towards the shore, and each wave
//! that arrives runs up the beach as a thin sheet and drains back: the swash.
//! The shader draws the waves breaking in lines along the shore and the
//! swash's foamy edge; the queries answer for the same surface.
//!
//! Keep the sums here in step with the shader's.

/// How much of a wave's height it runs up the beach, at most.
pub(crate) const RUNUP: f32 = 0.35;

/// How thick the swash's sheet is: a share of how far below its top the
/// ground is, up to a most, and at its thinnest.
pub(crate) const SHEET: f32 = 0.12;
pub(crate) const SHEET_MOST: f32 = 0.15;
pub(crate) const FILM: f32 = 0.004;

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How high above the sea's rest level the swash has run at world `xy` and
/// `time`, for waves `height` high arriving every `period` seconds. Each
/// surge rises quickly and drains slowly, and stretches of beach a little
/// apart are out of step.
pub fn swash(xy: glam::Vec2, time: f32, height: f32, period: f32) -> f32 {
    let along = 0.35 * (0.045 * xy.x + 0.7).sin() + 0.2 * (0.031 * xy.y - 0.011 * xy.x).sin();
    let f = (time / period.max(0.5) + along).rem_euclid(1.0);
    let surge = smoothstep(0.0, 0.25, f) * (1.0 - smoothstep(0.25, 1.0, f));
    RUNUP * height * surge
}

/// How much of its waves a sea keeps over `depth` of water, for waves
/// `height` high: all of them in deep water, none at the waterline.
pub fn shoaling(depth: f32, height: f32) -> f32 {
    smoothstep(0.0, 1.5 * height.max(0.05), depth)
}

/// The surface over ground at `bed`, where the sea's waves alone would put it
/// at `waves` and its swash has run up to `wash`: the waves, or the swash's
/// thin sheet over the ground where that is higher; `None` where the ground
/// stands above the swash and is dry.
pub fn over_bed(waves: f32, bed: f32, wash: f32) -> Option<f32> {
    (bed < wash).then(|| waves.max(bed + (SHEET * (wash - bed)).min(SHEET_MOST) + FILM))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    #[test]
    fn the_swash_runs_up_and_drains_back_each_period() {
        let at = Vec2::new(3.0, -90.0);
        let levels: Vec<f32> = (0..80)
            .map(|i| swash(at, i as f32 * 0.1, 1.0, 8.0))
            .collect();
        let most = levels.iter().cloned().fold(0.0, f32::max);
        let least = levels.iter().cloned().fold(f32::MAX, f32::min);
        assert!(most > 0.3 && most <= RUNUP + 1.0e-5, "{most}");
        assert!(least < 0.05, "{least}");
        // The same a period later.
        assert!((swash(at, 1.3, 1.0, 8.0) - swash(at, 9.3, 1.0, 8.0)).abs() < 1.0e-4);
    }

    #[test]
    fn waves_die_out_towards_the_waterline_and_the_swash_covers_the_beach_it_reaches() {
        assert_eq!(shoaling(0.0, 1.0), 0.0);
        assert_eq!(shoaling(5.0, 1.0), 1.0);
        assert!(shoaling(0.5, 1.0) > 0.0 && shoaling(0.5, 1.0) < 1.0);
        // Ground under the swash's top is covered by a thin sheet; above it
        // is dry.
        let sheet = over_bed(-2.0, -1.8, -1.5).expect("covered");
        assert!(sheet > -1.8 && sheet < -1.7);
        assert!(over_bed(-2.0, -1.4, -1.5).is_none());
        // Deep water is the waves.
        assert_eq!(over_bed(-1.9, -6.0, -1.9), Some(-1.9));
    }
}
