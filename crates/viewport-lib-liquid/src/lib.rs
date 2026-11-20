//! Bodies of liquid for `viewport-lib`.
//!
//! A body is a volume of liquid with a surface on top: water in a lake, a
//! pool or the open sea. The surface is what gets drawn; the volume is what
//! physics and gameplay ask about ("is this point under the surface, and how
//! deep?").
//!
//! The crate answers those questions on the CPU from the same wave description
//! the surface is drawn with, so a floating body sits on the water that is on
//! screen. The world is Z-up: heights are along `+Z`.
//!
//! Drawing needs the `gpu` feature (on by default): install [`Liquid`] on the
//! renderer, then submit a [`LiquidItem`] per body each frame with
//! `frame.scene.items_mut::<LiquidItem>()`. Without `gpu` the crate holds only
//! the data types and the CPU queries.
//!
//! A body's surface is a [`Patch`] (a still lake or pool, moved by its waves),
//! a [`HeightField`] the host writes (a tide, a solver's output), or an
//! [`OceanField`] from an [`Ocean`] (the open sea, to the horizon; given the
//! ground under it with [`LiquidItem::with_bed`], it breaks along the shore
//! and runs up the beach). How it looks is its [`LiquidLook`], and how it
//! moves its [`Dynamics`].
//!
//! Something floating is a [`Hull`] of points; [`LiquidItem::push_on`] gives
//! the force and turn the liquid puts on it, for the host's physics to apply.
//!
//! Ripples and wakes come from a [`RippleSim`] the host keeps for a body and
//! steps each frame with whatever is moving through the water; its field is
//! drawn on the body's item and answers the same queries. Rain on a body is
//! [`LiquidItem::with_rain`], with [`RippleSim::set_rain`] to stir its field.

mod buoyancy;
mod coast;
mod field;
mod item;
mod kind;
mod look;
mod ocean;
mod ripples;
mod surface;
pub mod waves;

#[cfg(feature = "gpu")]
mod gpu;

pub use buoyancy::{BodyMotion, GRAVITY, Hull, HullPoint, LiquidPush};
pub use field::{FieldSample, HeightField};
pub use item::LiquidItem;
pub use kind::{Dynamics, LiquidKind};
pub use look::{Bubbles, Cover, Film, LiquidLook, Relief, SurfaceDetail, glow};
pub use ocean::{OCEAN_CASCADES, OCEAN_CELLS, Ocean, OceanField, OceanSample, OceanSpectrum};
pub use ripples::{Disturber, RIPPLE_STEP, RippleField, RippleSample, RippleSettings, RippleSim};
pub use surface::{LiquidSurface, OCEAN_REACH, Patch};
pub use waves::{MAX_WAVES, SurfaceSample, Wave, WaveSet};

#[cfg(feature = "gpu")]
pub use gpu::{Liquid, LiquidHandle, LiquidPlugin};

/// The name liquid items are submitted and registered under.
pub const TYPE_NAME: &str = "liquid.body";
