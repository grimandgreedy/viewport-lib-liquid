//! Where a body's surface comes from.

use std::sync::Arc;

use glam::{DVec2, Vec2};

use crate::field::HeightField;

/// The shape a liquid's surface is drawn over. The waves move it; this says
/// where it is and how finely it is tessellated.
#[derive(Clone, Debug)]
pub enum LiquidSurface {
    /// A flat rectangle at the waves' rest level, displaced by the waves. The
    /// liquid does not flow.
    Patch(Patch),
    /// A height and flow over a grid that the host writes, such as a tide
    /// or a solver's output. The waves move it about its heights; their rest
    /// level is not used.
    Field(Arc<HeightField>),
}

impl LiquidSurface {
    /// The middle and half size of the surface in world XY.
    pub fn bounds(&self) -> (DVec2, Vec2) {
        match self {
            LiquidSurface::Patch(patch) => (patch.centre, patch.half_extent),
            LiquidSurface::Field(field) => field.bounds(),
        }
    }
}

impl From<Patch> for LiquidSurface {
    fn from(patch: Patch) -> Self {
        LiquidSurface::Patch(patch)
    }
}

impl From<Arc<HeightField>> for LiquidSurface {
    fn from(field: Arc<HeightField>) -> Self {
        LiquidSurface::Field(field)
    }
}

/// A rectangle in the XY plane, centred on `centre`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    /// Centre in world XY. Double precision so a patch far from the world
    /// origin is placed exactly; the renderer draws it relative to its origin.
    pub centre: DVec2,
    /// Half the size along X and Y.
    pub half_extent: Vec2,
    /// Grid cells along each side. More cells follow shorter waves.
    pub cells: u32,
}

impl Patch {
    pub const DEFAULT_CELLS: u32 = 192;

    pub fn new(centre: DVec2, half_extent: Vec2) -> Self {
        Self {
            centre,
            half_extent,
            cells: Self::DEFAULT_CELLS,
        }
    }

    pub fn with_cells(mut self, cells: u32) -> Self {
        self.cells = cells.max(1);
        self
    }

    /// Whether world `xy` is over the patch.
    pub fn contains(&self, xy: DVec2) -> bool {
        let d = (xy - self.centre).abs();
        d.x <= self.half_extent.x as f64 && d.y <= self.half_extent.y as f64
    }
}
