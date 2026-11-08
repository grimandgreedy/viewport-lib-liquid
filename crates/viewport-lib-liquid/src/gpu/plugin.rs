//! The liquid item type.

use std::sync::atomic::{AtomicU32, Ordering};

use glam::DVec3;
use viewport_lib::gpu;
use viewport_lib::plugin_api::{
    EncoderScope, EncoderScopeContext, ItemCollections, ItemFrameContext, ItemTypePlugin,
    LightContext, PluginItem, PluginResources, depth,
};
use viewport_lib::{Candela, Colour, LightSource, Severity};

use super::field_map::{FieldMaps, ocean_key};
use super::grid::{GeometryCache, GeometryKey};
use super::packing::pack;
use super::pipeline::{ItemMaps, ItemSlot, LiquidGpu};
use super::ripple_map::RippleMaps;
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

/// Whether `eye` is in the liquid: under its surface where it stands. Seen
/// from in the liquid every surface is its underside, and from out of it the
/// top, even a wave far off that stands higher than the eye.
fn eye_under(item: &LiquidItem, eye: DVec3) -> bool {
    item.surface_at(eye.truncate().as_vec2())
        .is_some_and(|s| (eye.z as f32) < s.height)
}

/// The light a glowing liquid casts on what is around it: a soft point light
/// a little above the middle of its surface, as bright as the glow that shows
/// between its cover, reaching a few times the body's size. `None` for a
/// liquid that does not glow.
fn glow_light(item: &LiquidItem) -> Option<LightSource> {
    let [r, g, b] = item.look.emission;
    let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    // A glowing sea reaches past the horizon: no one light stands for it.
    if luminance <= 0.0 || matches!(item.surface, LiquidSurface::Ocean(_)) {
        return None;
    }
    let (centre, half) = item.surface.bounds();
    let size = half.max_element();
    let showing = 1.0 - item.look.cover.coverage.clamp(0.0, 1.0);
    // The glow seen from above, through the gaps in the cover, over a surface
    // that is mostly liquid.
    let area = 4.0 * half.x * half.y * 0.6;
    let intensity = luminance * area * (0.25 + 0.75 * showing) * GLOW_LIGHT_SCALE;
    let peak = r.max(g).max(b);
    let rest = match &item.surface {
        LiquidSurface::Patch(_) => item.waves.level as f64,
        LiquidSurface::Field(field) => field.sample(centre).map_or(0.0, |s| s.height as f64),
        LiquidSurface::Ocean(_) => return None,
    };
    let position = DVec3::new(centre.x, centre.y, rest + 0.4 * size as f64);
    let mut light = LightSource::point_candela(position, Candela(intensity), 4.0 * size, size);
    light.colour = Colour::linear_rgb(r / peak, g / peak, b / peak);
    Some(light)
}

/// The most grid cells a side a height field is drawn with.
const MAX_FIELD_CELLS: u32 = 512;

/// Candela per unit of luminance and square world unit of glowing surface.
const GLOW_LIGHT_SCALE: f32 = 3.0;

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
/// against it. The LDR path has no scope before the see-through content, so
/// there surfaces draw after it, over whatever see-through content is in
/// front of them.
#[derive(Default)]
pub struct LiquidPlugin {
    gpu: Option<LiquidGpu>,
    /// The scene pass's sample count. The surface reads a single-sampled copy
    /// of the scene, so it draws only on a single-sampled scene.
    sample_count: u32,
    geometry: GeometryCache,
    targets: TargetCache,
    ripples: Option<RippleMaps>,
    fields: Option<FieldMaps>,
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
            #[cfg(feature = "wgpu30")]
            multiview_mask: None,
        });
        pass.set_pipeline(&gpu.passes(ctx.is_hdr_pass()).colour);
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
            #[cfg(feature = "wgpu30")]
            multiview_mask: None,
        });
        pass.set_pipeline(&gpu.passes(ctx.is_hdr_pass()).depth);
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
        self.ripples = Some(RippleMaps::new(device));
        self.fields = Some(FieldMaps::new(device));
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
        let (Some(gpu), Some(ripples), Some(fields)) =
            (&self.gpu, &mut self.ripples, &mut self.fields)
        else {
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
        let eye = ctx.camera.eye_position();
        self.geometry.begin_frame();
        ripples.begin_frame(queue);
        fields.begin_frame(queue);
        for item in items.of::<LiquidItem>() {
            if item.settings.hidden {
                continue;
            }
            let geometry = match &item.surface {
                LiquidSurface::Patch(patch) => self.geometry.grid(device, patch.cells),
                // A cell of grid per cell of field, up to a limit.
                LiquidSurface::Field(field) => {
                    let cells = field.cols().max(field.rows()).min(MAX_FIELD_CELLS);
                    self.geometry.grid(device, cells)
                }
                LiquidSurface::Ocean(_) => self.geometry.rings(device),
            };
            let field = match &item.surface {
                LiquidSurface::Field(field) => {
                    fields.upload(device, queue, field);
                    Some(field.id())
                }
                LiquidSurface::Ocean(ocean) => {
                    fields.upload_ocean(device, queue, ocean);
                    Some(ocean_key(ocean))
                }
                _ => None,
            };
            if let Some(bed) = &item.bed {
                fields.upload_bed(device, queue, bed);
            }
            if let Some(field) = &item.ripples {
                ripples.upload(device, queue, field);
            }
            let maps = ItemMaps {
                ripples: ripples.map(item.ripples.as_deref()),
                field: fields.map(field),
                bed: fields.map(item.bed.as_ref().map(|b| b.id())),
                sampler: &ripples.sampler,
            };
            let slot = self.draws.len();
            if slot == self.slots.len() {
                self.slots.push(gpu.item_slot(device, &maps));
            } else {
                gpu.bind_maps(device, &mut self.slots[slot], &maps);
            }
            let mut uniform = pack(item, origin);
            uniform.centre_abs[3] = if eye_under(item, eye) { 1.0 } else { 0.0 };
            queue.write_buffer(&self.slots[slot].buffer, 0, bytemuck::bytes_of(&uniform));
            self.draws.push(Draw { slot, geometry });
        }
        Vec::new()
    }

    fn contribute_lights(
        &self,
        items: &ItemCollections<'_>,
        _ctx: &LightContext<'_>,
    ) -> Vec<LightSource> {
        items
            .of::<LiquidItem>()
            .iter()
            .filter(|item| !item.settings.hidden)
            .filter_map(glow_light)
            .collect()
    }

    fn encoder_scopes(&self) -> &[EncoderScope] {
        // After the opaque scene and before the depth-read and transparent
        // passes, where soft and see-through particles draw. The LDR path has
        // only the scope after the transparent content, so there the surface
        // draws over whatever see-through content is in front of it.
        &[
            EncoderScope::OnOpaqueSurfaces,
            EncoderScope::AfterTransparent,
        ]
    }

    fn encodes_ldr(&self) -> bool {
        true
    }

    fn encode_reads_depth(&self, scope: EncoderScope) -> bool {
        // The LDR path's scope reads the depth too, but never while the
        // scene depth is attached: the colour pass has a depth of its own.
        scope == EncoderScope::OnOpaqueSurfaces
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
        // One scope per path: the first on the HDR path, the only one on the
        // LDR path.
        let scope = if ctx.is_hdr_pass() {
            EncoderScope::OnOpaqueSurfaces
        } else {
            EncoderScope::AfterTransparent
        };
        if ctx.scope != scope {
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
        let ripples = self.ripples.as_ref().map_or(0, RippleMaps::bytes);
        let fields = self.fields.as_ref().map_or(0, FieldMaps::bytes);
        self.geometry.bytes() + self.targets.bytes() + slots + ripples + fields
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LiquidKind;
    use crate::waves::WaveSet;
    use glam::{DVec2, Vec2};
    use viewport_lib::LightKind;

    fn item(kind: LiquidKind) -> LiquidItem {
        LiquidItem::patch(DVec2::new(10.0, -4.0), Vec2::splat(3.0), WaveSet::new(-0.5))
            .with_kind(kind)
    }

    /// Water given a hot glow and a part cover, as a molten liquid has.
    fn glowing() -> LiquidKind {
        let mut kind = LiquidKind::water();
        kind.look.emission = crate::glow(1300.0, 6.0);
        kind.look.cover.coverage = 0.5;
        kind
    }

    #[test]
    fn the_eye_is_under_only_below_the_surface_over_the_body() {
        let item = item(LiquidKind::water());
        assert!(eye_under(&item, DVec3::new(10.0, -4.0, -0.7)));
        assert!(!eye_under(&item, DVec3::new(10.0, -4.0, -0.3)));
        // Beside the body, under its level: not in it.
        assert!(!eye_under(&item, DVec3::new(20.0, -4.0, -0.7)));
    }

    #[test]
    fn only_a_glowing_liquid_casts_light() {
        assert!(glow_light(&item(LiquidKind::water())).is_none());
        let light = glow_light(&item(glowing())).expect("it glows");
        let LightKind::Point {
            position, range, ..
        } = light.kind
        else {
            panic!("a point light");
        };
        assert_eq!((position.x, position.y), (10.0, -4.0));
        assert!(position.z > -0.5);
        assert!(range > 3.0);
        assert!(light.intensity > 0.0);
    }

    #[test]
    fn cover_dims_the_light() {
        let open = glowing();
        let mut crusted = open;
        crusted.look.cover.coverage = 1.0;
        let mut bare = open;
        bare.look.cover.coverage = 0.0;
        let bright = glow_light(&item(bare)).unwrap().intensity;
        let dim = glow_light(&item(crusted)).unwrap().intensity;
        assert!(dim < bright * 0.5);
    }
}
