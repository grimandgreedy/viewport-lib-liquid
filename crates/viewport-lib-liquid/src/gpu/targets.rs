//! Textures each viewport needs while drawing liquid: a copy of the scene
//! colour to look through, and a depth buffer of the liquid's own, so its
//! waves hide each other while the scene depth is read rather than written.

use std::collections::HashMap;
use std::sync::Mutex;

use viewport_lib::gpu;

/// The liquid's own depth buffer format.
pub(crate) const LIQUID_DEPTH_FORMAT: gpu::TextureFormat = gpu::TextureFormat::Depth32Float;

pub(crate) struct ViewTargets {
    size: [u32; 2],
    format: gpu::TextureFormat,
    pub colour_copy: gpu::Texture,
    pub colour_copy_view: gpu::TextureView,
    pub depth_view: gpu::TextureView,
    _depth: gpu::Texture,
}

impl ViewTargets {
    fn new(device: &gpu::Device, size: [u32; 2], format: gpu::TextureFormat) -> Self {
        let extent = gpu::Extent3d {
            width: size[0].max(1),
            height: size[1].max(1),
            depth_or_array_layers: 1,
        };
        let colour_copy = device.create_texture(&gpu::TextureDescriptor {
            label: Some("liquid_scene_colour_copy"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format,
            usage: gpu::TextureUsages::COPY_DST | gpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let depth = device.create_texture(&gpu::TextureDescriptor {
            label: Some("liquid_depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: LIQUID_DEPTH_FORMAT,
            usage: gpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        Self {
            size,
            format,
            colour_copy_view: colour_copy.create_view(&Default::default()),
            colour_copy,
            depth_view: depth.create_view(&Default::default()),
            _depth: depth,
        }
    }

    pub fn bytes(&self) -> u64 {
        let texels = self.size[0] as u64 * self.size[1] as u64;
        // The colour copy is the HDR scene format (8 bytes a texel), plus four
        // bytes of depth.
        texels * (8 + 4)
    }
}

/// Targets per viewport, rebuilt when a viewport's scene size changes.
#[derive(Default)]
pub(crate) struct TargetCache {
    // Behind a lock because drawing borrows the plugin shared.
    views: Mutex<HashMap<usize, std::sync::Arc<ViewTargets>>>,
}

impl TargetCache {
    pub fn get(
        &self,
        device: &gpu::Device,
        viewport: usize,
        size: [u32; 2],
        format: gpu::TextureFormat,
    ) -> std::sync::Arc<ViewTargets> {
        let mut views = self.views.lock().unwrap();
        let fresh = views
            .get(&viewport)
            .is_some_and(|t| t.size == size && t.format == format);
        if !fresh {
            views.insert(
                viewport,
                std::sync::Arc::new(ViewTargets::new(device, size, format)),
            );
        }
        std::sync::Arc::clone(&views[&viewport])
    }

    pub fn bytes(&self) -> u64 {
        self.views.lock().unwrap().values().map(|t| t.bytes()).sum()
    }
}
