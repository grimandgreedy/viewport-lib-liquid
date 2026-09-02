//! What a liquid looks like.

/// The surface's shading. Lit by the scene's lights and environment, so the
/// sky and the sun it reflects are the scene's own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidLook {
    /// Colour of the light scattered back up out of the liquid, linear RGB.
    /// Seen looking down into it; at grazing angles the reflection takes over.
    pub body_colour: [f32; 3],
    /// Surface roughness. Low values give a mirror with a tight sun glint.
    pub roughness: f32,
}

impl LiquidLook {
    /// Deep, clear water.
    pub const WATER: Self = Self {
        body_colour: [0.006, 0.03, 0.035],
        roughness: 0.06,
    };
}

impl Default for LiquidLook {
    fn default() -> Self {
        Self::WATER
    }
}
