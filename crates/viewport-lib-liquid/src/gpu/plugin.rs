//! The liquid item type.

use std::sync::atomic::{AtomicU32, Ordering};

use viewport_lib::Severity;
use viewport_lib::gpu;
use viewport_lib::plugin_api::{
    EncoderScope, EncoderScopeContext, ItemCollections, ItemFrameContext, ItemTypePlugin,
    PluginItem, PluginResources, depth,
};

use super::grid::{GeometryCache, GeometryKey};
use super::packing::pack;
use super::pipeline::{ItemSlot, LiquidGpu};
use super::targets::TargetCache;
use crate::TYPE_NAME;
use crate::item::LiquidItem;
use crate::surface::LiquidSurface;

impl PluginItem for LiquidItem {
    const TYPE_NAME: &'static str = TYPE_NAME;

    fn settings(&self) -> &viewport_lib::ItemSettings {
        &self.settings
    }
}

/// One surface to draw this frame.
struct Draw {
    slot: usize,
    geometry: GeometryKey,
}

/// Draws [`LiquidItem`]s. Register it with
/// [`ViewportRenderer::with_item_type_plugin`](viewport_lib::ViewportRenderer::with_item_type_plugin),
/// or install it with [`Liquid`](crate::Liquid).
///
/// Surfaces draw after the opaque scene and before anything see-through: the
/// scene is copied, the surface shaded over it looking through the copy, and
/// its depth then written, so spray and other see-through effects sort
/// against it. Surfaces draw on the HDR path only.
#[derive(Default)]
pub struct LiquidPlugin {
    gpu: Option<LiquidGpu>,
    /// The scene pass's sample count. The surface reads a single-sampled copy
    /// of the scene, so it draws only on a single-sampled scene.
    sample_count: u32,
    geometry: GeometryCache,
    targets: TargetCache,
    /// Uniform slots, one per drawn item, kept across frames.
    slots: Vec<ItemSlot>,
    draws: Vec<Draw>,
    issued: AtomicU32,
}

impl LiquidPlugin {
    fn encode_colour(
        &self,
        gpu: &LiquidGpu,
        encoder: &mut gpu::CommandEncoder,
        ctx: &EncoderScopeContext<'_>,
    ) {
        let targets = self.targets.get(
            ctx.device,
            ctx.viewport_index,
            ctx.scene_size,
            ctx.target_format,
        );
        let [width, height] = ctx.scene_size;
        encoder.copy_texture_to_texture(
            ctx.scene_colour_texture.as_image_copy(),
            targets.colour_copy.as_image_copy(),
            gpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let scene =
            gpu.scene_bind_group(ctx.device, &targets.colour_copy_view, ctx.scene_depth_only);
        let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
            label: Some("liquid_colour_pass"),
            color_attachments: &[Some(gpu::RenderPassColorAttachment {
                view: ctx.scene_colour,
                resolve_target: None,
                ops: gpu::Operations {
                    load: gpu::LoadOp::Load,
                    store: gpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: Some(gpu::RenderPassDepthStencilAttachment {
                view: &targets.depth_view,
                depth_ops: Some(gpu::Operations {
                    load: gpu::LoadOp::Clear(depth::DEPTH_CLEAR),
                    store: gpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&gpu.colour);
        pass.set_bind_group(0, ctx.camera_bind_group, &[]);
        pass.set_bind_group(2, &scene, &[]);
        self.draw_all(&mut pass);
    }

    fn encode_depth(
        &self,
        gpu: &LiquidGpu,
        encoder: &mut gpu::CommandEncoder,
        ctx: &EncoderScopeContext<'_>,
    ) {
        let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
            label: Some("liquid_depth_pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(gpu::RenderPassDepthStencilAttachment {
                view: ctx.scene_depth,
                depth_ops: Some(gpu::Operations {
                    load: gpu::LoadOp::Load,
                    store: gpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&gpu.depth);
        pass.set_bind_group(0, ctx.camera_bind_group, &[]);
        self.draw_all(&mut pass);
    }

    fn draw_all(&self, pass: &mut gpu::RenderPass<'_>) {
        for draw in &self.draws {
            let Some(geometry) = self.geometry.get(draw.geometry) else {
                continue;
            };
            pass.set_bind_group(1, &self.slots[draw.slot].bind_group, &[]);
            pass.set_vertex_buffer(0, geometry.vertices.slice(..));
            pass.set_index_buffer(geometry.indices.slice(..), gpu::IndexFormat::Uint32);
            pass.draw_indexed(0..geometry.index_count, 0, 0..1);
            self.issued.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl ItemTypePlugin for LiquidPlugin {
    fn type_name(&self) -> &'static str {
        TYPE_NAME
    }

    fn init_gpu(&mut self, device: &gpu::Device, resources: &dyn PluginResources) {
        self.sample_count = resources.opaque_target_desc().sample_count;
        self.gpu = Some(LiquidGpu::new(device, resources));
    }

    fn prepare(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        ctx: &ItemFrameContext<'_>,
        items: &ItemCollections<'_>,
    ) -> Vec<gpu::CommandBuffer> {
        self.draws.clear();
        self.issued.store(0, Ordering::Relaxed);
        let Some(gpu) = &self.gpu else {
            return Vec::new();
        };
        if self.sample_count != 1 {
            let count = self.sample_count;
            ctx.report_notice(Severity::Warning, "liquid.multisampled", || {
                format!("liquid surfaces are not drawn on a {count}x multisampled scene")
            });
            return Vec::new();
        }
        let origin = ctx.world_origin();
        self.geometry.begin_frame();
        for item in items.of::<LiquidItem>() {
            if item.settings.hidden {
                continue;
            }
            let geometry = match &item.surface {
                LiquidSurface::Patch(patch) => self.geometry.grid(device, patch.cells),
            };
            let slot = self.draws.len();
            if slot == self.slots.len() {
                self.slots.push(gpu.item_slot(device));
            }
            queue.write_buffer(
                &self.slots[slot].buffer,
                0,
                bytemuck::bytes_of(&pack(item, origin)),
            );
            self.draws.push(Draw { slot, geometry });
        }
        Vec::new()
    }

    fn encoder_scopes(&self) -> &[EncoderScope] {
        // After the opaque scene and before the depth-read and transparent
        // passes, where soft and see-through particles draw.
        &[EncoderScope::OnOpaqueSurfaces]
    }

    fn encode(
        &self,
        encoder: &mut gpu::CommandEncoder,
        ctx: &EncoderScopeContext<'_>,
        items: &ItemCollections<'_>,
    ) {
        // `prepare` is skipped on a frame with no items, so an empty frame is
        // told apart here rather than by the draw list it left behind.
        if items.of::<LiquidItem>().is_empty() || self.draws.is_empty() {
            return;
        }
        let Some(gpu) = &self.gpu else { return };
        self.encode_colour(gpu, encoder, ctx);
        self.encode_depth(gpu, encoder, ctx);
    }

    fn draw_calls(&self) -> u32 {
        self.issued.load(Ordering::Relaxed)
    }

    fn resident_bytes(&self) -> u64 {
        let slots = self.slots.iter().map(|s| s.buffer.size()).sum::<u64>();
        self.geometry.bytes() + self.targets.bytes() + slots
    }
}
