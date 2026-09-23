//! The surface shader and the two pipelines that draw it.
//!
//! The colour pipeline shades the surface onto the scene colour, reading a
//! copy of the scene and the scene depth to see through the liquid; it tests
//! depth against a buffer of the liquid's own, because the scene depth it
//! reads cannot also be its attachment. The depth pipeline then writes the
//! surface into the scene depth, so what draws after it sorts against it.

use viewport_lib::gpu;
use viewport_lib::plugin_api::{PluginResources, builders, depth, shared_wgsl};

use super::field_map::FieldMap;
use super::grid::FlowVertex;
use super::packing::LiquidUniform;
use super::ripple_map::RippleMap;
use super::targets::LIQUID_DEPTH_FORMAT;

// The shared sections this shader composes are pinned to the catalogue version
// it was written against, so a change in their signatures stops the build here.
const _: () = assert!(shared_wgsl::WGSL_VERSION == 12);

const WAVES_WGSL: &str = include_str!("shaders/waves.wgsl");
const SURFACE_WGSL: &str = include_str!("shaders/surface.wgsl");
const DETAIL_WGSL: &str = include_str!("shaders/detail.wgsl");
const SCENE_WGSL: &str = include_str!("shaders/scene.wgsl");
const REFLECT_WGSL: &str = include_str!("shaders/reflect.wgsl");
const SHADE_WGSL: &str = include_str!("shaders/shade.wgsl");

/// The surface shader: the shared group-0 bindings, depth and lighting
/// helpers, then the liquid's own sections.
pub(crate) fn shader_source() -> String {
    [
        shared_wgsl::SHARED_BINDINGS_WGSL,
        shared_wgsl::SHARED_DEPTH_WGSL,
        shared_wgsl::SHARED_DEPTH_TEXEL_WGSL,
        shared_wgsl::SHARED_PBR_WGSL,
        WAVES_WGSL,
        SURFACE_WGSL,
        DETAIL_WGSL,
        SCENE_WGSL,
        REFLECT_WGSL,
        SHADE_WGSL,
    ]
    .join("\n")
}

pub(crate) struct LiquidGpu {
    pub colour: gpu::RenderPipeline,
    pub depth: gpu::RenderPipeline,
    /// Group 1: one item's `LiquidUniform` and its ripple map.
    item_layout: gpu::BindGroupLayout,
    /// Group 2: the scene colour copy and the scene depth.
    scene_layout: gpu::BindGroupLayout,
    colour_sampler: gpu::Sampler,
    depth_sampler: gpu::Sampler,
}

fn vertex_layout() -> gpu::VertexBufferLayout<'static> {
    const ATTRIBUTES: [gpu::VertexAttribute; 6] = [
        gpu::VertexAttribute {
            format: gpu::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        },
        gpu::VertexAttribute {
            format: gpu::VertexFormat::Float32x2,
            offset: 12,
            shader_location: 1,
        },
        gpu::VertexAttribute {
            format: gpu::VertexFormat::Float32,
            offset: 20,
            shader_location: 2,
        },
        gpu::VertexAttribute {
            format: gpu::VertexFormat::Float32x2,
            offset: 24,
            shader_location: 3,
        },
        gpu::VertexAttribute {
            format: gpu::VertexFormat::Float32x3,
            offset: 32,
            shader_location: 4,
        },
        gpu::VertexAttribute {
            format: gpu::VertexFormat::Float32x2,
            offset: 44,
            shader_location: 5,
        },
    ];
    gpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<FlowVertex>() as u64,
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
        let fragment = gpu::ShaderStages::FRAGMENT;
        let item_layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("liquid_item_layout"),
            entries: &[
                builders::uniform_entry(0, gpu::ShaderStages::VERTEX_FRAGMENT),
                builders::texture_entry(1, gpu::ShaderStages::VERTEX_FRAGMENT),
                builders::sampler_entry(2, gpu::ShaderStages::VERTEX_FRAGMENT),
                // The height field: full floats, read cell by cell.
                gpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: gpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: gpu::BindingType::Texture {
                        sample_type: gpu::TextureSampleType::Float { filterable: false },
                        view_dimension: gpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let scene_layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("liquid_scene_layout"),
            entries: &[
                builders::texture_entry(0, fragment),
                builders::sampler_entry(1, fragment),
                builders::depth_texel_entry(2, fragment),
                builders::nearest_sampler_entry(3, fragment),
            ],
        });
        let shader = resources.lazy_module(device, "liquid_shader", &shader_source());
        let target = resources.opaque_target_desc();
        let vertex = [vertex_layout()];

        let colour_layout = builders::pipeline_layout(
            device,
            "liquid_colour_layout",
            &[resources.group0_layout(), &item_layout, &scene_layout],
        );
        let colour = builders::render_pipeline(
            device,
            builders::RenderPipelineDesc {
                label: "liquid_colour",
                layout: &colour_layout,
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
                depth_stencil: Some(builders::depth_stencil(
                    LIQUID_DEPTH_FORMAT,
                    true,
                    depth::DEPTH_COMPARE,
                )),
                multisample: gpu::MultisampleState::default(),
                cache: None,
            },
        );

        let depth_layout = builders::pipeline_layout(
            device,
            "liquid_depth_layout",
            &[resources.group0_layout(), &item_layout],
        );
        let depth = builders::render_pipeline(
            device,
            builders::RenderPipelineDesc {
                label: "liquid_depth",
                layout: &depth_layout,
                vertex_module: shader.get(),
                vertex_entry: "vs_main",
                vertex_buffers: &vertex,
                fragment: None,
                primitive: two_sided(),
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
            colour,
            depth,
            item_layout,
            scene_layout,
            colour_sampler: builders::clamp_linear_sampler(device, "liquid_scene_colour_sampler"),
            depth_sampler: builders::clamp_nearest_sampler(device, "liquid_scene_depth_sampler"),
        }
    }

    /// A uniform buffer for one item, bound with `ripples` and `field`.
    pub fn item_slot(
        &self,
        device: &gpu::Device,
        ripples: &RippleMap,
        field: &FieldMap,
        sampler: &gpu::Sampler,
    ) -> ItemSlot {
        let buffer = device.create_buffer(&gpu::BufferDescriptor {
            label: Some("liquid_item_uniform"),
            size: std::mem::size_of::<LiquidUniform>() as u64,
            usage: gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = self.item_bind_group(device, &buffer, ripples, field, sampler);
        ItemSlot {
            buffer,
            bind_group,
            bound: (ripples.serial, field.serial),
        }
    }

    /// Bind `slot` with `ripples` and `field`, if it is not already.
    pub fn bind_maps(
        &self,
        device: &gpu::Device,
        slot: &mut ItemSlot,
        ripples: &RippleMap,
        field: &FieldMap,
        sampler: &gpu::Sampler,
    ) {
        let bound = (ripples.serial, field.serial);
        if slot.bound != bound {
            slot.bind_group = self.item_bind_group(device, &slot.buffer, ripples, field, sampler);
            slot.bound = bound;
        }
    }

    fn item_bind_group(
        &self,
        device: &gpu::Device,
        buffer: &gpu::Buffer,
        ripples: &RippleMap,
        field: &FieldMap,
        sampler: &gpu::Sampler,
    ) -> gpu::BindGroup {
        device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("liquid_item_bind_group"),
            layout: &self.item_layout,
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: gpu::BindingResource::TextureView(&ripples.view),
                },
                gpu::BindGroupEntry {
                    binding: 2,
                    resource: gpu::BindingResource::Sampler(sampler),
                },
                gpu::BindGroupEntry {
                    binding: 3,
                    resource: gpu::BindingResource::TextureView(&field.view),
                },
            ],
        })
    }

    /// Group 2 for one draw: the scene colour copy and the scene depth. Built
    /// per draw because the renderer can reallocate its depth target.
    pub fn scene_bind_group(
        &self,
        device: &gpu::Device,
        colour_copy: &gpu::TextureView,
        scene_depth: &gpu::TextureView,
    ) -> gpu::BindGroup {
        device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("liquid_scene_bind_group"),
            layout: &self.scene_layout,
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu::BindingResource::TextureView(colour_copy),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: gpu::BindingResource::Sampler(&self.colour_sampler),
                },
                gpu::BindGroupEntry {
                    binding: 2,
                    resource: gpu::BindingResource::TextureView(scene_depth),
                },
                gpu::BindGroupEntry {
                    binding: 3,
                    resource: gpu::BindingResource::Sampler(&self.depth_sampler),
                },
            ],
        })
    }
}

/// One item's uniform buffer and bind group, reused frame to frame.
pub(crate) struct ItemSlot {
    pub buffer: gpu::Buffer,
    pub bind_group: gpu::BindGroup,
    /// The serials of the ripple and field maps the bind group holds.
    bound: (u64, u64),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waves::MAX_WAVES;

    #[test]
    fn shader_ripple_fade_matches_the_cpu() {
        let fade = crate::ripples::FADE_CELLS;
        assert!(SURFACE_WGSL.contains(&format!("const LIQUID_RIPPLE_FADE: f32 = {fade:.1};")));
    }

    #[test]
    fn shader_wave_limit_matches_the_cpu() {
        assert!(SURFACE_WGSL.contains(&format!("const LIQUID_MAX_WAVES: u32 = {MAX_WAVES}u;")));
    }

    #[test]
    fn shader_sea_constants_match_the_cpu() {
        let cells = crate::ocean::OCEAN_CELLS;
        assert!(SURFACE_WGSL.contains(&format!("const LIQUID_OCEAN_CELLS: i32 = {cells};")));
        let growth: f32 = SURFACE_WGSL
            .split("const LIQUID_RING_GROWTH: f32 = ")
            .nth(1)
            .and_then(|rest| rest.split(';').next())
            .and_then(|v| v.parse().ok())
            .expect("the ring growth in the shader");
        assert!((growth - super::super::grid::RING_GROWTH).abs() < 1.0e-6);
        // The shader samples three cascades.
        assert_eq!(crate::ocean::OCEAN_CASCADES, 3);
    }
}
