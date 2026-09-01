//! Bodies of liquid for `viewport-lib`.
//!
//! A body is a volume of liquid with a surface on top: water in a lake or a
//! pool. The surface is what gets drawn; the volume is what physics and
//! gameplay ask about ("is this point under the surface, and how deep?").
//!
//! The crate answers those questions on the CPU from the same wave description
//! the surface is drawn with, so a floating body sits on the water that is on
//! screen. The world is Z-up: heights are along `+Z`.

pub mod waves;

pub use waves::{SurfaceSample, Wave, WaveSet};
