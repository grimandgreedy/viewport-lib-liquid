//! What a liquid looks like.

use glam::Vec2;

/// How the surface and the liquid under it are shaded. The surface is lit by
/// the scene's lights and environment; the scene behind it is seen through the
/// liquid, dimmed and tinted by the distance the light travels in it.
///
/// Every liquid is drawn the same way, and its kind comes from the values
/// alone. Clear water absorbs little, so what is behind shows through. A
/// liquid that absorbs a lot per unit, such as mud or oil, hides what is behind
/// it and shows its scatter colour as its own colour. A liquid with
/// `emission` glows, as a molten liquid does, and a `cover` of crust lets the
/// glow through only between its plates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidLook {
    /// How much of each colour channel is absorbed per world unit the light
    /// travels through the liquid. Water loses red first, so a deep pool turns
    /// blue-green and then dark.
    pub absorption: [f32; 3],
    /// Colour of the light the liquid scatters back towards the eye, linear
    /// RGB, lit by the scene. Shows where the liquid is deep enough to hide what
    /// is behind it.
    pub scatter_colour: [f32; 3],
    /// How strongly the ripples focus sunlight into caustics on the ground
    /// under the liquid, from 0 (none) to 1.
    pub caustics: f32,
    /// Surface roughness. Low values give a mirror with a tight sun glint.
    pub roughness: f32,
    /// How much of the scene on screen the surface reflects, from 0 (only the
    /// environment) to 1. Off screen, the environment is reflected instead.
    pub scene_reflection: f32,
    /// How much of the sky just above the horizon the reflection treats as
    /// hidden, from 0 (an open horizon, as at sea) to 1. The environment is
    /// open sky all the way down, where most real horizons have banks, trees
    /// and hills; without this, low views of the water reflect the brightest
    /// part of the sky. The shade fades out over the first 8 degrees above
    /// the horizon.
    pub horizon_shade: f32,
    /// How strongly the surface bends the view of the scene behind it.
    pub refraction: f32,
    /// Depth over which the surface fades in where it meets the shore, in
    /// world units, so there is no hard line at the bank.
    pub shore_softness: f32,
    /// Colour of the foam along the shore, linear RGB.
    pub foam_colour: [f32; 3],
    /// Depth below which foam forms along the shore, in world units. Zero for
    /// none.
    pub foam_depth: f32,
    /// Flow speed, in world units per second, from which a flowing surface
    /// breaks into white water, growing to full by twice this speed. Where
    /// the flow turns or changes speed sharply, it breaks
    /// from under half this speed. Zero for none. Still bodies are not
    /// affected.
    pub rapids: f32,
    /// Ripples finer than the waves, in the shading only.
    pub detail: SurfaceDetail,
    /// Lumps that hold still in a thick liquid's surface, in the shading
    /// only.
    pub relief: Relief,
    /// Light the liquid gives off, linear RGB, in the same units as a
    /// material's emission. It builds up with the depth seen into the liquid,
    /// so an opaque liquid glows fully at its surface. See [`glow`].
    pub emission: [f32; 3],
    /// Patches floating on the surface: scum, crust, a film.
    pub cover: Cover,
    /// Bubbles rising to the surface and bursting.
    pub bubbles: Bubbles,
    /// How much light the surface reflects looking straight down at it, from
    /// 0 to 1: about 0.02 for water and most liquids, about 0.75 for a liquid
    /// metal. More is reflected at a grazing angle.
    pub reflectance: f32,
    /// A thin film floating on the surface, as oil on water.
    pub film: Film,
}

/// A thin film floating on the surface, such as oil on water. Where it lies,
/// the reflection takes the colours of light interfering in it, which change
/// with its thickness and the angle it is seen at, and it calms the finest
/// ripples, so it reads smoother than the water round it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Film {
    /// Share of the surface it covers, from 0 to 1.
    pub coverage: f32,
    /// Its typical thickness, in micrometres. A few tenths show the
    /// strongest colours; much thicker films wash out towards white.
    pub thickness: f32,
    /// Typical size of a patch, in world units.
    pub scale: f32,
}

impl Film {
    pub const NONE: Self = Self {
        coverage: 0.0,
        thickness: 0.4,
        scale: 4.0,
    };
}

/// Patches floating on the surface, drawn over the liquid as a matte layer:
/// weed on still water, a crust on a hot liquid. Low coverage gives scattered
/// patches; high coverage gives a near-continuous layer with thin gaps of
/// liquid in it, which glow on a liquid with emission. `breakup` sets the shape of the gaps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cover {
    /// Linear RGB.
    pub colour: [f32; 3],
    /// Share of the surface covered, from 0 to 1.
    pub coverage: f32,
    /// Typical size of a patch, in world units.
    pub scale: f32,
    pub roughness: f32,
    /// Shape of the gaps, from 0 to 1: 0 splits the cover into plates along a
    /// network of cracks (a crust); 1 breaks it into blotches with ragged
    /// holes and streaks between them (floating weed).
    pub breakup: f32,
    /// Size of the pieces the cover is made of, in world units, such as the
    /// leaves of floating weed: packed edge to edge, each a little tilted and
    /// its own shade, with dark gaps between. Zero for a continuous sheet.
    /// Pieces too small for a pixel average out.
    pub piece: f32,
}

impl Cover {
    pub const NONE: Self = Self {
        colour: [0.0; 3],
        coverage: 0.0,
        scale: 1.0,
        roughness: 1.0,
        breakup: 0.0,
        piece: 0.0,
    };
}

/// Bubbles that swell at the surface and burst, each in its own spot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bubbles {
    /// Share of the surface where a bubble is on its way up at any time, from
    /// 0 to 1.
    pub rate: f32,
    /// Radius of a bubble just before it bursts, in world units.
    pub size: f32,
}

impl Bubbles {
    pub const NONE: Self = Self {
        rate: 0.0,
        size: 0.05,
    };
}

/// The colour of something glowing at `temperature` kelvin, as linear RGB
/// scaled so its brightest channel is `strength`: deep red at 900 K, orange at
/// 1300 K, yellow-white towards 3000 K. Sampled from Planck's law at the red,
/// green and blue primaries.
pub fn glow(temperature: f32, strength: f32) -> [f32; 3] {
    // Second radiation constant, in metre kelvins.
    const C2: f64 = 1.4388e-2;
    let planck = |wavelength_nm: f64| {
        let l = wavelength_nm * 1e-9;
        1.0 / (l.powi(5) * ((C2 / (l * temperature.max(1.0) as f64)).exp() - 1.0))
    };
    let rgb = [planck(610.0), planck(550.0), planck(465.0)];
    let peak = rgb.iter().cloned().fold(f64::MIN_POSITIVE, f64::max);
    rgb.map(|c| (c / peak) as f32 * strength)
}

/// Ripples too fine to move the surface, shaded over it: several layers of
/// noise, each finer and slower than the last, drifting with the wind. Where a
/// layer is too fine for the pixels it covers it fades out and the surface
/// grows rougher in its place, so distant water stays still rather than
/// shimmering.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceDetail {
    /// Size of the largest ripples, in world units.
    pub scale: f32,
    /// How steep the ripples are, as a slope. Zero for a surface with only
    /// the waves on it.
    pub strength: f32,
    /// Direction and speed the largest ripples drift at, in world units per
    /// second; finer ones drift slower.
    pub drift: Vec2,
}

impl SurfaceDetail {
    pub const NONE: Self = Self {
        scale: 1.0,
        strength: 0.0,
        drift: Vec2::ZERO,
    };

    /// Ripples raised by a light breeze.
    pub const BREEZE: Self = Self {
        scale: 1.6,
        strength: 0.12,
        drift: Vec2::new(0.45, 0.2),
    };
}

/// Lumps standing in the surface of a thick liquid, such as mud: rounded
/// bulges with creases between them, at two or three sizes, holding still.
/// Each lump turns its own way, so a glossy surface catches a glint on each.
/// Lumps too small for the pixel fade out and roughen the surface instead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Relief {
    /// Size of the largest lumps, in world units.
    pub scale: f32,
    /// How steep they are, as a slope. Zero for a smooth surface.
    pub strength: f32,
}

impl Relief {
    pub const NONE: Self = Self {
        scale: 0.3,
        strength: 0.0,
    };
}

impl LiquidLook {
    /// Clear lake water.
    pub const WATER: Self = Self {
        absorption: [0.45, 0.07, 0.03],
        scatter_colour: [0.005, 0.02, 0.05],
        caustics: 0.6,
        roughness: 0.06,
        scene_reflection: 1.0,
        horizon_shade: 0.5,
        refraction: 0.6,
        shore_softness: 0.12,
        foam_colour: [0.75, 0.78, 0.78],
        foam_depth: 0.25,
        rapids: 1.6,
        detail: SurfaceDetail::BREEZE,
        relief: Relief::NONE,
        emission: [0.0; 3],
        cover: Cover::NONE,
        bubbles: Bubbles::NONE,
        reflectance: 0.02,
        film: Film::NONE,
    };
}

impl Default for LiquidLook {
    fn default() -> Self {
        Self::WATER
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glow_reddens_as_it_cools() {
        let hot = glow(3000.0, 1.0);
        let warm = glow(1300.0, 1.0);
        let dull = glow(900.0, 1.0);
        assert_eq!(warm[0], 1.0);
        assert!(dull[1] / dull[0] < warm[1] / warm[0]);
        assert!(warm[1] / warm[0] < hot[1] / hot[0]);
        assert!(warm[2] < warm[1]);
    }

    #[test]
    fn glow_scales_to_its_strength() {
        let g = glow(1300.0, 4.0);
        assert!((g.iter().cloned().fold(0.0, f32::max) - 4.0).abs() < 1e-5);
    }
}
