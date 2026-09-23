//! The geometry surfaces are drawn as, in one vertex format.
//!
//! A patch is drawn as a grid of `cells` by `cells` quads over [-1, 1] in X
//! and Y, scaled to the patch in the vertex shader; one grid per cell count is
//! shared by every patch that asks for it. A sea is drawn on rings about the
//! eye, close together under it and further apart out to the horizon, shared
//! by every sea.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use viewport_lib::gpu;
use viewport_lib::gpu::util::DeviceExt as _;

/// One vertex: a position (patch grids: in [-1, 1] at height 0), the flow
/// velocity there, how sharply the flow changes there, where it is with the
/// surface unrolled flat, the surface's normal, and the flow smoothed for
/// drifting broken water along.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct FlowVertex {
    pub position: [f32; 3],
    pub flow: [f32; 2],
    pub shear: f32,
    pub pattern: [f32; 2],
    pub normal: [f32; 3],
    pub drift: [f32; 2],
}

/// Grid corners in [-1, 1], row by row, with no flow, and the triangle list
/// over them.
pub(crate) fn grid(cells: u32) -> (Vec<FlowVertex>, Vec<u32>) {
    let cells = cells.max(1);
    let side = cells + 1;
    let mut vertices = Vec::with_capacity((side * side) as usize);
    for row in 0..side {
        let y = -1.0 + 2.0 * row as f32 / cells as f32;
        for col in 0..side {
            vertices.push(FlowVertex {
                position: [-1.0 + 2.0 * col as f32 / cells as f32, y, 0.0],
                flow: [0.0; 2],
                shear: 0.0,
                pattern: [-1.0 + 2.0 * col as f32 / cells as f32, y],
                normal: [0.0, 0.0, 1.0],
                drift: [0.0; 2],
            });
        }
    }
    let mut indices = Vec::with_capacity((cells * cells * 6) as usize);
    for row in 0..cells {
        for col in 0..cells {
            let a = row * side + col;
            let b = a + 1;
            let c = a + side;
            let d = c + 1;
            indices.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
    (vertices, indices)
}

/// Points round each ring of a sea's rings.
pub(crate) const RING_POINTS: u32 = 192;

/// The innermost ring's radius, in world units.
const RING_START: f32 = 0.2;

/// How much each ring is wider than the one inside it: as much as its points
/// are apart round it, so each cell is about square.
pub(crate) const RING_GROWTH: f32 = 1.0 + std::f32::consts::TAU / RING_POINTS as f32;

/// Rings about a centre point in world units, out past
/// [`OCEAN_REACH`](crate::OCEAN_REACH), and the triangle list over them.
pub(crate) fn rings() -> (Vec<FlowVertex>, Vec<u32>) {
    let vertex = |x: f32, y: f32| FlowVertex {
        position: [x, y, 0.0],
        flow: [0.0; 2],
        shear: 0.0,
        pattern: [x, y],
        normal: [0.0, 0.0, 1.0],
        drift: [0.0; 2],
    };
    let mut vertices = vec![vertex(0.0, 0.0)];
    let mut radius = RING_START;
    let mut rings = 0;
    while radius < crate::surface::OCEAN_REACH * RING_GROWTH {
        for k in 0..RING_POINTS {
            let angle = std::f32::consts::TAU * k as f32 / RING_POINTS as f32;
            vertices.push(vertex(radius * angle.cos(), radius * angle.sin()));
        }
        radius *= RING_GROWTH;
        rings += 1;
    }
    let at = |ring: u32, k: u32| 1 + ring * RING_POINTS + k % RING_POINTS;
    let mut indices = Vec::with_capacity((RING_POINTS * (1 + 2 * rings) * 3) as usize);
    for k in 0..RING_POINTS {
        indices.extend_from_slice(&[0, at(0, k), at(0, k + 1)]);
    }
    for ring in 0..rings - 1 {
        for k in 0..RING_POINTS {
            let (a, b) = (at(ring, k), at(ring, k + 1));
            let (c, d) = (at(ring + 1, k), at(ring + 1, k + 1));
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    (vertices, indices)
}

pub(crate) struct GpuGeometry {
    pub vertices: gpu::Buffer,
    pub indices: gpu::Buffer,
    pub index_count: u32,
}

impl GpuGeometry {
    fn new(device: &gpu::Device, vertices: &[FlowVertex], indices: &[u32]) -> Self {
        Self {
            vertices: device.create_buffer_init(&gpu::util::BufferInitDescriptor {
                label: Some("liquid_vertices"),
                contents: bytemuck::cast_slice(vertices),
                usage: gpu::BufferUsages::VERTEX,
            }),
            indices: device.create_buffer_init(&gpu::util::BufferInitDescriptor {
                label: Some("liquid_indices"),
                contents: bytemuck::cast_slice(indices),
                usage: gpu::BufferUsages::INDEX,
            }),
            index_count: indices.len() as u32,
        }
    }

    pub fn bytes(&self) -> u64 {
        self.vertices.size() + self.indices.size()
    }
}

/// Which geometry a draw uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GeometryKey {
    /// A patch grid of this many cells a side.
    Grid(u32),
    /// The rings a sea is drawn on.
    Rings,
}

#[derive(Default)]
pub(crate) struct GeometryCache {
    grids: HashMap<u32, GpuGeometry>,
    rings: Option<GpuGeometry>,
    frame: u64,
}

impl GeometryCache {
    /// Start a frame.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }

    /// Make sure a grid of `cells` exists.
    pub fn grid(&mut self, device: &gpu::Device, cells: u32) -> GeometryKey {
        self.grids.entry(cells).or_insert_with(|| {
            let (vertices, indices) = grid(cells);
            GpuGeometry::new(device, &vertices, &indices)
        });
        GeometryKey::Grid(cells)
    }

    /// Make sure the sea's rings exist.
    pub fn rings(&mut self, device: &gpu::Device) -> GeometryKey {
        self.rings.get_or_insert_with(|| {
            let (vertices, indices) = rings();
            GpuGeometry::new(device, &vertices, &indices)
        });
        GeometryKey::Rings
    }

    pub fn get(&self, key: GeometryKey) -> Option<&GpuGeometry> {
        match key {
            GeometryKey::Grid(cells) => self.grids.get(&cells),
            GeometryKey::Rings => self.rings.as_ref(),
        }
    }

    pub fn bytes(&self) -> u64 {
        self.grids.values().map(GpuGeometry::bytes).sum::<u64>()
            + self.rings.as_ref().map_or(0, GpuGeometry::bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_covers_the_unit_square() {
        let (vertices, indices) = grid(4);
        assert_eq!(vertices.len(), 25);
        assert_eq!(indices.len(), 4 * 4 * 6);
        assert_eq!(vertices[0].position, [-1.0, -1.0, 0.0]);
        assert_eq!(vertices[24].position, [1.0, 1.0, 0.0]);
        assert!(vertices.iter().all(|v| v.flow == [0.0; 2]));
        assert!(indices.iter().all(|&i| (i as usize) < vertices.len()));
    }

    #[test]
    fn vertex_layout_is_tightly_packed() {
        assert_eq!(std::mem::size_of::<FlowVertex>(), 52);
    }

    #[test]
    fn a_seas_rings_reach_past_the_horizon_in_about_square_cells() {
        let (vertices, indices) = rings();
        assert!(indices.iter().all(|&i| (i as usize) < vertices.len()));
        let far = vertices
            .iter()
            .map(|v| glam::Vec2::new(v.position[0], v.position[1]).length())
            .fold(0.0f32, f32::max);
        assert!(far >= crate::surface::OCEAN_REACH);
        // A cell's width round the ring against its depth out.
        let r = |i: usize| glam::Vec2::from_slice(&vertices[i].position[..2]).length();
        let (inner, outer) = (
            r(1 + 50 * RING_POINTS as usize),
            r(1 + 51 * RING_POINTS as usize),
        );
        let round = inner * std::f32::consts::TAU / RING_POINTS as f32;
        assert!(((outer - inner) / round - 1.0).abs() < 0.05);
    }
}
