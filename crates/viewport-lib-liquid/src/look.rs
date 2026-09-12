//! What a liquid looks like.

use glam::Vec2;

/// How the surface and the liquid under it are shaded. The surface is lit by
/// the scene's lights and environment; the scene behind it is seen through the
/// liquid, dimmed and tinted by the distance the light travels in it.
///
/// Every liquid is drawn the same way, and its kind comes from the values
/// alone. Clear water absorbs little, so what is behind shows through. A
/// liquid that absorbs a lot per unit, such as mud, hides what is behind it
/// and shows its scatter colour as its own colour.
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

impl LiquidLook {
    /// Clear lake water.
    pub const WATER: Self = Self {
        absorption: [0.45, 0.07, 0.03],
        scatter_colour: [0.005, 0.02, 0.05],
        caustics: 0.6,
        roughness: 0.06,
        scene_reflection: 1.0,
        refraction: 0.6,
        shore_softness: 0.12,
        foam_colour: [0.75, 0.78, 0.78],
        foam_depth: 0.25,
        rapids: 1.6,
        detail: SurfaceDetail::BREEZE,
    };
}

impl Default for LiquidLook {
    fn default() -> Self {
        Self::WATER
    }
}
