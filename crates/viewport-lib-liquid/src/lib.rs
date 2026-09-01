//! Bodies of liquid for `viewport-lib`.
//!
//! A body is a volume of liquid with a surface on top: water in a lake or a
//! pool. The surface is what gets drawn; the volume is what physics and
//! gameplay ask about ("is this point under the surface, and how deep?").
//! The world is Z-up: heights are along `+Z`.
