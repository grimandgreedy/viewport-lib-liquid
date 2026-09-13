//! Ripple fields uploaded as textures the surface shader samples.
//!
//! Each texel holds a cell's height, track and slope as half floats, so the
//! sampler blends them between cells. A field is uploaded again only when its
//! sim has changed, and dropped when no item has drawn it for a while.

use std::collections::HashMap;

use half::f16;
use viewport_lib::gpu;

use crate::ripples::RippleField;

/// Frames a field stays uploaded after the last frame that drew it.
const KEEP_FRAMES: u64 = 120;

const FORMAT: gpu::TextureFormat = gpu::TextureFormat::Rgba16Float;

pub(crate) struct RippleMap {
    texture: gpu::Texture,
    pub view: gpu::TextureView,
    /// Unique to this texture, so a bind group made with it can be told
    /// from one made with an earlier texture for the same sim.
    pub serial: u64,
    cells: u32,
    generation: u64,
    used: u64,
}

impl RippleMap {
    fn new(device: &gpu::Device, cells: u32, serial: u64) -> Self {
        let texture = device.create_texture(&gpu::TextureDescriptor {
            label: Some("liquid_ripple_map"),
            size: gpu::Extent3d {
                width: cells,
                height: cells,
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
            cells,
            generation: u64::MAX,
            used: 0,
        }
    }

    fn write(&self, queue: &gpu::Queue, texels: &[[u16; 4]]) {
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
                bytes_per_row: Some(self.cells * 8),
                rows_per_image: Some(self.cells),
            },
            gpu::Extent3d {
                width: self.cells,
                height: self.cells,
                depth_or_array_layers: 1,
            },
        );
    }

    fn bytes(&self) -> u64 {
        self.cells as u64 * self.cells as u64 * 8
    }
}

/// A field as texels: height, track, and the slope along X and Y from the
/// neighbouring cells.
pub(crate) fn texels(field: &RippleField) -> Vec<[u16; 4]> {
    let n = field.cells() as usize;
    let h = field.heights();
    let track = field.track();
    let two = 2.0 * field.cell_size();
    let at = |x: usize, y: usize| h[y * n + x];
    let mut out = Vec::with_capacity(n * n);
    for y in 0..n {
        for x in 0..n {
            let sx = (at((x + 1).min(n - 1), y) - at(x.saturating_sub(1), y)) / two;
            let sy = (at(x, (y + 1).min(n - 1)) - at(x, y.saturating_sub(1))) / two;
            out.push([
                f16::from_f32(at(x, y)).to_bits(),
                f16::from_f32(track[y * n + x]).to_bits(),
                f16::from_f32(sx).to_bits(),
                f16::from_f32(sy).to_bits(),
            ]);
        }
    }
    out
}

pub(crate) struct RippleMaps {
    maps: HashMap<u64, RippleMap>,
    /// Bound for items with no ripples.
    pub still: RippleMap,
    pub sampler: gpu::Sampler,
    frame: u64,
    serials: u64,
}

impl RippleMaps {
    pub fn new(device: &gpu::Device) -> Self {
        let still = RippleMap::new(device, 1, 0);
        Self {
            maps: HashMap::new(),
            still,
            sampler: viewport_lib::plugin_api::builders::clamp_linear_sampler(
                device,
                "liquid_ripple_sampler",
            ),
            frame: 0,
            serials: 0,
        }
    }

    /// Start a frame: drop fields nothing has drawn for a while.
    pub fn begin_frame(&mut self, queue: &gpu::Queue) {
        if self.frame == 0 {
            self.still.write(queue, &[[0; 4]]);
        }
        self.frame += 1;
        let frame = self.frame;
        self.maps
            .retain(|_, m| frame.saturating_sub(m.used) <= KEEP_FRAMES);
    }

    /// Make sure `field` is uploaded as it stands.
    pub fn upload(&mut self, device: &gpu::Device, queue: &gpu::Queue, field: &RippleField) {
        let cells = field.cells();
        let stale = self.maps.get(&field.id()).is_none_or(|m| m.cells != cells);
        if stale {
            self.serials += 1;
            self.maps
                .insert(field.id(), RippleMap::new(device, cells, self.serials));
        }
        let map = self.maps.get_mut(&field.id()).expect("inserted above");
        if map.generation != field.generation() {
            map.write(queue, &texels(field));
            map.generation = field.generation();
        }
        map.used = self.frame;
    }

    /// The map to bind for `field`, uploaded this frame, or the still one.
    pub fn map(&self, field: Option<&RippleField>) -> &RippleMap {
        field
            .and_then(|f| self.maps.get(&f.id()))
            .unwrap_or(&self.still)
    }

    pub fn bytes(&self) -> u64 {
        self.still.bytes() + self.maps.values().map(RippleMap::bytes).sum::<u64>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ripples::{RippleSettings, RippleSim};
    use glam::DVec2;

    #[test]
    fn texels_hold_height_track_and_slope() {
        let mut sim = RippleSim::new(
            RippleSettings {
                cells: 40,
                cell_size: 0.1,
                level: 0.0,
            },
            DVec2::ZERO,
        );
        sim.disturb(DVec2::ZERO, 0.4, 0.05);
        let field = sim.field();
        let t = texels(&field);
        let n = 40;
        let middle = t[20 * n + 20];
        assert!(f16::from_bits(middle[0]).to_f32() < -0.01);
        // Down into the dent from the east: the slope along X there is up.
        let east = t[20 * n + 22];
        assert!(f16::from_bits(east[2]).to_f32() > 0.0);
        assert_eq!(f16::from_bits(east[1]).to_f32(), 0.0);
    }
}
