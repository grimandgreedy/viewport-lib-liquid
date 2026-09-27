//! Height fields the host writes: the height of the liquid's surface over a
//! grid, from wherever it comes from (a tide, a solver's output, a data
//! set), drawn and queried as any other body is.
//!
//! The host owns the field and changes it in place through
//! [`HeightField::heights_mut`] and [`HeightField::flow_mut`]; each change
//! gives it a new generation, and the renderer uploads it again only then.
//! Held in an `Arc`, it is shared with the item that draws it; changing it
//! while an item still holds it copies it first (`Arc::make_mut`), and the
//! copy keeps its identity.
//!
//! There is no mask for where the field is dry: give a height under the
//! ground there, and the scene hides it, as it hides any surface under the
//! ground. The surface meets the ground with the item's shore softness.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use glam::{DVec2, Vec2};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

/// The surface's height and flow over a grid of cells.
#[derive(Clone, Debug)]
pub struct HeightField {
    id: u64,
    generation: u64,
    origin: DVec2,
    cell_size: f32,
    cols: u32,
    rows: u32,
    heights: Vec<f32>,
    flow: Vec<Vec2>,
    /// As the ground under a sea: how high water must stand to reach each
    /// cell from the field's edges, worked out when first asked for.
    reach: OnceLock<Vec<f32>>,
}

/// The field at one point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldSample {
    /// World `z` of the surface.
    pub height: f32,
    /// Rise per world unit along X and Y.
    pub slope: Vec2,
    /// The liquid's velocity, in world units per second.
    pub flow: Vec2,
}

impl HeightField {
    /// A field of `cols` by `rows` cells, `cell_size` apart, with the centre
    /// of its first cell at world `origin`. `heights` are world `z`, row by
    /// row from the first; the liquid is still until given a flow.
    ///
    /// # Panics
    ///
    /// When the field has fewer than two cells along a side, or `heights` is
    /// not one per cell.
    pub fn new(origin: DVec2, cell_size: f32, cols: u32, rows: u32, heights: Vec<f32>) -> Self {
        assert!(cols >= 2 && rows >= 2, "two cells along each side");
        assert_eq!(heights.len(), (cols * rows) as usize, "one height per cell");
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            generation: NEXT_GENERATION.fetch_add(1, Ordering::Relaxed),
            origin,
            cell_size: cell_size.max(1.0e-4),
            cols,
            rows,
            heights,
            flow: Vec::new(),
            reach: OnceLock::new(),
        }
    }

    /// A level field at `height`.
    pub fn level(origin: DVec2, cell_size: f32, cols: u32, rows: u32, height: f32) -> Self {
        Self::new(
            origin,
            cell_size,
            cols,
            rows,
            vec![height; (cols * rows) as usize],
        )
    }

    /// The same field and its copies, for the renderer's cache of uploads.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Changes with every change to the heights or flow.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The centre of the first cell, in world XY.
    pub fn origin(&self) -> DVec2 {
        self.origin
    }

    pub fn cell_size(&self) -> f32 {
        self.cell_size
    }

    pub fn cols(&self) -> u32 {
        self.cols
    }

    pub fn rows(&self) -> u32 {
        self.rows
    }

    pub fn heights(&self) -> &[f32] {
        &self.heights
    }

    /// The flow per cell, or empty while the liquid is still.
    pub fn flow(&self) -> &[Vec2] {
        &self.flow
    }

    /// The heights to change, row by row.
    pub fn heights_mut(&mut self) -> &mut [f32] {
        self.changed();
        &mut self.heights
    }

    /// The flow to change, row by row; still until set.
    pub fn flow_mut(&mut self) -> &mut [Vec2] {
        self.changed();
        if self.flow.is_empty() {
            self.flow = vec![Vec2::ZERO; self.heights.len()];
        }
        &mut self.flow
    }

    fn changed(&mut self) {
        self.generation = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
        self.reach = OnceLock::new();
    }

    /// As the ground under a sea, how high the water must stand to reach
    /// each cell from the field's edges, row by row.
    pub(crate) fn reach(&self) -> &[f32] {
        self.reach.get_or_init(|| {
            crate::coast::reach(self.cols, self.rows, self.cell_size, &self.heights)
        })
    }

    /// The middle and half size of the field in world XY, from the first
    /// cell's centre to the last's.
    pub fn bounds(&self) -> (DVec2, Vec2) {
        let half =
            Vec2::new((self.cols - 1) as f32, (self.rows - 1) as f32) * (0.5 * self.cell_size);
        (self.origin + half.as_dvec2(), half)
    }

    /// The four cells about world `xy` and how far across them it is, or
    /// `None` outside the field.
    fn corners(&self, xy: DVec2) -> Option<([usize; 4], Vec2)> {
        let g = ((xy - self.origin) / self.cell_size as f64).as_vec2();
        let last = Vec2::new((self.cols - 1) as f32, (self.rows - 1) as f32);
        if g.x < 0.0 || g.y < 0.0 || g.x > last.x || g.y > last.y {
            return None;
        }
        let x0 = (g.x.floor() as u32).min(self.cols - 2);
        let y0 = (g.y.floor() as u32).min(self.rows - 2);
        let f = g - Vec2::new(x0 as f32, y0 as f32);
        let i = |x: u32, y: u32| (y * self.cols + x) as usize;
        Some((
            [i(x0, y0), i(x0 + 1, y0), i(x0, y0 + 1), i(x0 + 1, y0 + 1)],
            f,
        ))
    }

    /// As the ground under a sea, how high the water must stand to reach
    /// world `xy`, or `None` outside the field.
    pub(crate) fn reach_at(&self, xy: DVec2) -> Option<f32> {
        let (corners, f) = self.corners(xy)?;
        let [a, b, c, d] = corners.map(|i| self.reach()[i]);
        Some((a * (1.0 - f.x) + b * f.x) * (1.0 - f.y) + (c * (1.0 - f.x) + d * f.x) * f.y)
    }

    /// The field at world `xy`, blended between cells, or `None` outside it.
    pub fn sample(&self, xy: DVec2) -> Option<FieldSample> {
        let (corners, f) = self.corners(xy)?;
        let [h00, h10, h01, h11] = corners.map(|c| self.heights[c]);
        let height =
            (h00 * (1.0 - f.x) + h10 * f.x) * (1.0 - f.y) + (h01 * (1.0 - f.x) + h11 * f.x) * f.y;
        let slope = Vec2::new(
            (h10 - h00) * (1.0 - f.y) + (h11 - h01) * f.y,
            (h01 - h00) * (1.0 - f.x) + (h11 - h10) * f.x,
        ) / self.cell_size;
        let flow = if self.flow.is_empty() {
            Vec2::ZERO
        } else {
            let [v00, v10, v01, v11] = corners.map(|c| self.flow[c]);
            (v00 * (1.0 - f.x) + v10 * f.x) * (1.0 - f.y) + (v01 * (1.0 - f.x) + v11 * f.x) * f.y
        };
        Some(FieldSample {
            height,
            slope,
            flow,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp() -> HeightField {
        // Rising a tenth along X, 4 by 3 cells half a unit apart.
        let heights = (0..3)
            .flat_map(|_| (0..4).map(|x| 1.0 + 0.05 * x as f32))
            .collect();
        HeightField::new(DVec2::new(10.0, 20.0), 0.5, 4, 3, heights)
    }

    #[test]
    fn samples_blend_between_cells_and_stop_at_the_edge() {
        let field = ramp();
        let s = field.sample(DVec2::new(10.75, 20.5)).expect("inside");
        assert!((s.height - 1.075).abs() < 1.0e-5, "{}", s.height);
        assert!((s.slope - Vec2::new(0.1, 0.0)).length() < 1.0e-5);
        assert_eq!(s.flow, Vec2::ZERO);
        assert!(field.sample(DVec2::new(9.9, 20.5)).is_none());
        assert!(field.sample(DVec2::new(11.5, 21.0)).is_some());
        let (centre, half) = field.bounds();
        assert_eq!(centre, DVec2::new(10.75, 20.5));
        assert_eq!(half, Vec2::new(0.75, 0.5));
    }

    #[test]
    fn changes_bump_the_generation_and_copies_keep_the_id() {
        let mut field = ramp();
        let (id, first) = (field.id(), field.generation());
        let copy = field.clone();
        field.heights_mut()[0] = 2.0;
        assert_eq!(field.id(), id);
        assert_ne!(field.generation(), first);
        assert_eq!(copy.generation(), first);
        field.flow_mut()[5] = Vec2::X;
        let s = field.sample(DVec2::new(10.5, 20.5)).unwrap();
        assert_eq!(s.flow, Vec2::X);
    }
}
