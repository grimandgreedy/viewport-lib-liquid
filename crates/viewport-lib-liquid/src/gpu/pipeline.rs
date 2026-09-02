//! The surface shader and the pipeline that draws it.
//!
//! The surface draws in its own pass after the opaque scene, onto the scene
//! colour with the scene depth attached, so the pipeline targets exactly those
//! two attachments rather than the scene pass's pair.

use viewport_lib::gpu;
use viewport_lib::plugin_api::{PluginResources, builders, depth, shared_wgsl};

use super::packing::LiquidUniform;

// The shared sections this shader composes are pinned to the catalogue version
// it was written against, so a change in their signatures stops the build here.
const _: () = assert!(shared_wgsl::WGSL_VERSION == 12);

const WAVES_WGSL: &str = include_str!("shaders/waves.wgsl");
const SURFACE_WGSL: &str = include_str!("shaders/surface.wgsl");
const SHADE_WGSL: &str = include_str!("shaders/shade.wgsl");

/// The surface shader: the shared group-0 bindings and lighting helpers, then
/// the liquid's own sections.
pub(crate) fn shader_source() -> String {
    [
        shared_wgsl::SHARED_BINDINGS_WGSL,
        shared_wgsl::SHARED_PBR_WGSL,
        WAVES_WGSL,
        SURFACE_WGSL,
        SHADE_WGSL,
    ]
    .join("\n")
}

pub(crate) struct LiquidGpu {
    pub pipeline: gpu::RenderPipeline,
    /// Group 1: one item's `LiquidUniform`.
    item_layout: gpu::BindGroupLayout,
}

fn vertex_layout() -> gpu::VertexBufferLayout<'static> {
    const ATTRIBUTES: [gpu::VertexAttribute; 1] = [gpu::VertexAttribute {
        format: gpu::VertexFormat::Float32x2,
        offset: 0,
        shader_location: 0,
    }];
    gpu::VertexBufferLayout {
        array_stride: 8,
        step_mode: gpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}

/// Both sides: the camera can look up at the surface from below it.
fn two_sided() -> gpu::PrimitiveState {
    gpu::PrimitiveState {
        cull_mode: None,
        ..Default::default()
    }
}

impl LiquidGpu {
    pub fn new(device: &gpu::Device, resources: &dyn PluginResources) -> Self {
        let item_layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("liquid_item_layout"),
            entries: &[builders::uniform_entry(
                0,
                gpu::ShaderStages::VERTEX_FRAGMENT,
            )],
        });
        let shader = resources.lazy_module(device, "liquid_shader", &shader_source());
        let target = resources.opaque_target_desc();
        let vertex = [vertex_layout()];

        let layout = builders::pipeline_layout(
            device,
            "liquid_pipeline_layout",
            &[resources.group0_layout(), &item_layout],
        );
        let pipeline = builders::render_pipeline(
            device,
            builders::RenderPipelineDesc {
                label: "liquid_pipeline",
                layout: &layout,
                vertex_module: shader.get(),
                vertex_entry: "vs_main",
                vertex_buffers: &vertex,
                fragment: Some(gpu::FragmentState {
                    module: shader.get(),
                    entry_point: Some("fs_main"),
                    targets: &[Some(gpu::ColorTargetState {
                        format: target.color_format,
                        blend: None,
                        write_mask: gpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: two_sided(),
                // The surface writes depth, so what draws after it is hidden
                // below it.
                depth_stencil: Some(builders::depth_stencil(
                    target.depth_format,
                    true,
                    depth::DEPTH_COMPARE,
                )),
                multisample: gpu::MultisampleState {
                    count: target.sample_count,
                    ..Default::default()
                },
                cache: None,
            },
        );

        Self {
            pipeline,
            item_layout,
        }
    }

    /// A uniform buffer and its bind group for one item.
    pub fn item_slot(&self, device: &gpu::Device) -> ItemSlot {
        let buffer = device.create_buffer(&gpu::BufferDescriptor {
            label: Some("liquid_item_uniform"),
            size: std::mem::size_of::<LiquidUniform>() as u64,
            usage: gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("liquid_item_bind_group"),
            layout: &self.item_layout,
            entries: &[gpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        ItemSlot { buffer, bind_group }
    }
}

/// One item's uniform buffer and bind group, reused frame to frame.
pub(crate) struct ItemSlot {
    pub buffer: gpu::Buffer,
    pub bind_group: gpu::BindGroup,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waves::MAX_WAVES;

    #[test]
    fn shader_wave_limit_matches_the_cpu() {
        assert!(SURFACE_WGSL.contains(&format!("const LIQUID_MAX_WAVES: u32 = {MAX_WAVES}u;")));
    }
}
