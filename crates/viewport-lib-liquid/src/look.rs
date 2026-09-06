//! What a liquid looks like.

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
    /// Surface roughness. Low values give a mirror with a tight sun glint.
    pub roughness: f32,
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
}

impl LiquidLook {
    /// Clear lake water.
    pub const WATER: Self = Self {
        absorption: [0.45, 0.11, 0.075],
        scatter_colour: [0.008, 0.035, 0.04],
        roughness: 0.06,
        refraction: 0.6,
        shore_softness: 0.12,
        foam_colour: [0.75, 0.78, 0.78],
        foam_depth: 0.25,
    };
}

impl Default for LiquidLook {
    fn default() -> Self {
        Self::WATER
    }
}
