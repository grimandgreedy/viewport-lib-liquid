//! Height fields and seas uploaded as textures the surface shader reads.
//!
//! A field is twice as wide as it has cells: the left half holds each cell's
//! height and slope, the right half its flow and shear. A sea's cascades are
//! stacked one above another, the left half holding each cell's displacement
//! and the right half its slope, with how fast the sideways pull changes
//! split between them. Heights are world
//! `z`, so they are kept as full floats, which cannot be filtered; the shader
//! blends between cells itself. A field is uploaded again only when it has
//! changed, and dropped when no item has drawn it for a while.

use std::collections::HashMap;

use glam::Vec2;
use viewport_lib::gpu;

use crate::field::HeightField;
use crate::ocean::{OCEAN_CASCADES, OCEAN_CELLS, OceanField};

/// Set on a sea's id, so it never meets a field's.
const OCEAN_IDS: u64 = 1 << 63;

/// The key a sea's map is kept under.
pub(crate) fn ocean_key(ocean: &OceanField) -> u64 {
    OCEAN_IDS | ocean.id()
}

/// Frames a field stays uploaded after the last frame that drew it.
const KEEP_FRAMES: u64 = 120;

const FORMAT: gpu::TextureFormat = gpu::TextureFormat::Rgba32Float;

pub(crate) struct FieldMap {
    texture: gpu::Texture,
    pub view: gpu::TextureView,
    /// Unique to this texture, so a bind group made with it can be told
    /// from one made with an earlier texture for the same field.
    pub serial: u64,
    size: [u32; 2],
    generation: u64,
    used: u64,
}

impl FieldMap {
    fn new(device: &gpu::Device, size: [u32; 2], serial: u64) -> Self {
        let texture = device.create_texture(&gpu::TextureDescriptor {
            label: Some("liquid_field_map"),
            size: gpu::Extent3d {
                width: 2 * size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: FORMAT,
            usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&gpu::TextureViewDescriptor::default());
        Self {
            texture,
            view,
            serial,
            size,
            generation: u64::MAX,
            used: 0,
        }
    }

    fn write(&self, queue: &gpu::Queue, texels: &[[f32; 4]]) {
        let [cols, rows] = self.size;
        queue.write_texture(
            gpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: gpu::Origin3d::ZERO,
                aspect: gpu::TextureAspect::All,
            },
            bytemuck::cast_slice(texels),
            gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(2 * cols * 16),
                rows_per_image: Some(rows),
            },
            gpu::Extent3d {
                width: 2 * cols,
                height: rows,
                depth_or_array_layers: 1,
            },
        );
    }

    fn bytes(&self) -> u64 {
        2 * self.size[0] as u64 * self.size[1] as u64 * 16
    }
}

/// A field as texels, row by row: each row's cells as height and slope along
/// X and Y, then the same cells as flow and how sharply it changes.
pub(crate) fn texels(field: &HeightField) -> Vec<[f32; 4]> {
    let (cols, rows) = (field.cols() as usize, field.rows() as usize);
    let h = field.heights();
    let flow = field.flow();
    let two = 2.0 * field.cell_size();
    let height = |x: usize, y: usize| h[y * cols + x];
    let velocity = |x: usize, y: usize| flow.get(y * cols + x).copied().unwrap_or(Vec2::ZERO);
    let mut out = Vec::with_capacity(2 * cols * rows);
    for y in 0..rows {
        let (up, down) = ((y + 1).min(rows - 1), y.saturating_sub(1));
        for x in 0..cols {
            let (right, left) = ((x + 1).min(cols - 1), x.saturating_sub(1));
            let sx = (height(right, y) - height(left, y)) / two;
            let sy = (height(x, up) - height(x, down)) / two;
            out.push([height(x, y), sx, sy, 0.0]);
        }
        for x in 0..cols {
            let (right, left) = ((x + 1).min(cols - 1), x.saturating_sub(1));
            let along_x = (velocity(right, y) - velocity(left, y)) / two;
            let along_y = (velocity(x, up) - velocity(x, down)) / two;
            let v = velocity(x, y);
            out.push([v.x, v.y, along_x.length() + along_y.length(), 0.0]);
        }
    }
    out
}

/// A sea as texels, cascade by cascade and row by row: each row's cells as
/// displacement along X, Y and up and the pull's change along Y of X, then
/// the same cells as slope along X and Y and the pull's change along X of X
/// and Y of Y.
pub(crate) fn ocean_texels(ocean: &OceanField) -> Vec<[f32; 4]> {
    let n = OCEAN_CELLS;
    let mut out = Vec::with_capacity(2 * n * n * OCEAN_CASCADES);
    for c in 0..OCEAN_CASCADES {
        let (displacement, slope, stretch) = ocean.grids(c);
        for y in 0..n {
            let row = y * n..(y + 1) * n;
            for i in row.clone() {
                let d = displacement[i];
                out.push([d.x, d.y, d.z, stretch[i].z]);
            }
            for i in row {
                out.push([slope[i].x, slope[i].y, stretch[i].x, stretch[i].y]);
            }
        }
    }
    out
}

pub(crate) struct FieldMaps {
    maps: HashMap<u64, FieldMap>,
    /// Bound for items with no field.
    pub none: FieldMap,
    frame: u64,
    serials: u64,
}

impl FieldMaps {
    pub fn new(device: &gpu::Device) -> Self {
        Self {
            maps: HashMap::new(),
            none: FieldMap::new(device, [1, 1], 0),
            frame: 0,
            serials: 0,
        }
    }

    /// Start a frame: drop fields nothing has drawn for a while.
    pub fn begin_frame(&mut self, queue: &gpu::Queue) {
        if self.frame == 0 {
            self.none.write(queue, &[[0.0; 4]; 2]);
        }
        self.frame += 1;
        let frame = self.frame;
        self.maps
            .retain(|_, m| frame.saturating_sub(m.used) <= KEEP_FRAMES);
    }

    /// Make sure `field` is uploaded as it stands.
    pub fn upload(&mut self, device: &gpu::Device, queue: &gpu::Queue, field: &HeightField) {
        let size = [field.cols(), field.rows()];
        self.upload_with(device, queue, field.id(), field.generation(), size, || {
            texels(field)
        });
    }

    /// Make sure `bed`, the ground under a sea, is uploaded as it stands,
    /// with how high water must stand to reach each cell in place of the
    /// fourth channel.
    pub fn upload_bed(&mut self, device: &gpu::Device, queue: &gpu::Queue, bed: &HeightField) {
        let size = [bed.cols(), bed.rows()];
        self.upload_with(device, queue, bed.id(), bed.generation(), size, || {
            let mut texels = texels(bed);
            let cols = bed.cols() as usize;
            for (i, reach) in bed.reach().iter().enumerate() {
                texels[(i / cols) * 2 * cols + i % cols][3] = *reach;
            }
            texels
        });
    }

    /// Make sure `ocean` is uploaded as it stands. Its id is kept apart from
    /// the fields'.
    pub fn upload_ocean(&mut self, device: &gpu::Device, queue: &gpu::Queue, ocean: &OceanField) {
        let n = OCEAN_CELLS as u32;
        let size = [n, n * OCEAN_CASCADES as u32];
        self.upload_with(
            device,
            queue,
            ocean_key(ocean),
            ocean.generation(),
            size,
            || ocean_texels(ocean),
        );
    }

    fn upload_with(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        id: u64,
        generation: u64,
        size: [u32; 2],
        texels: impl FnOnce() -> Vec<[f32; 4]>,
    ) {
        let stale = self.maps.get(&id).is_none_or(|m| m.size != size);
        if stale {
            self.serials += 1;
            self.maps
                .insert(id, FieldMap::new(device, size, self.serials));
        }
        let map = self.maps.get_mut(&id).expect("inserted above");
        if map.generation != generation {
            map.write(queue, &texels());
            map.generation = generation;
        }
        map.used = self.frame;
    }

    /// The map to bind for the field with `id` (or, set with
    /// [`ocean_key`], the sea), uploaded this frame, or the empty one.
    pub fn map(&self, id: Option<u64>) -> &FieldMap {
        id.and_then(|id| self.maps.get(&id)).unwrap_or(&self.none)
    }

    pub fn bytes(&self) -> u64 {
        self.none.bytes() + self.maps.values().map(FieldMap::bytes).sum::<u64>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec2;

    #[test]
    fn texels_hold_height_and_slope_then_flow() {
        let heights = (0..3)
            .flat_map(|_| (0..4).map(|x| 0.1 * x as f32))
            .collect();
        let mut field = HeightField::new(DVec2::ZERO, 0.5, 4, 3, heights);
        // Row 1, cell 2.
        field.flow_mut()[4 + 2] = Vec2::new(2.0, 0.0);
        let t = texels(&field);
        assert_eq!(t.len(), 2 * 4 * 3);
        // Row 1, cell 1: height 0.1, rising 0.2 per unit along X.
        let cell = t[8 + 1];
        assert!((cell[0] - 0.1).abs() < 1.0e-6 && (cell[1] - 0.2).abs() < 1.0e-5);
        // Its flow half: the flow next door changes it sharply.
        let flow = t[8 + 4 + 1];
        assert_eq!(&flow[..2], &[0.0, 0.0]);
        assert!(flow[2] > 1.0);
        assert_eq!(&t[8 + 4 + 2][..2], &[2.0, 0.0]);
    }
}
