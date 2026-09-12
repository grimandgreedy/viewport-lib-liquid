//! The geometry surfaces are drawn as, in one vertex format.
//!
//! A patch is drawn as a grid of `cells` by `cells` quads over [-1, 1] in X
//! and Y, scaled to the patch in the vertex shader; one grid per cell count is
//! shared by every patch that asks for it.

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
}

#[derive(Default)]
pub(crate) struct GeometryCache {
    grids: HashMap<u32, GpuGeometry>,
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

    pub fn get(&self, key: GeometryKey) -> Option<&GpuGeometry> {
        match key {
            GeometryKey::Grid(cells) => self.grids.get(&cells),
        }
    }

    pub fn bytes(&self) -> u64 {
        self.grids.values().map(GpuGeometry::bytes).sum::<u64>()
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
}
