//! Drawing liquid on the GPU: the item type, its pipeline and shaders, and the
//! one-call installer.

mod field_map;
mod grid;
mod install;
mod packing;
mod pipeline;
mod plugin;
mod ripple_map;
mod targets;

pub use install::{Liquid, LiquidHandle};
pub use plugin::LiquidPlugin;
