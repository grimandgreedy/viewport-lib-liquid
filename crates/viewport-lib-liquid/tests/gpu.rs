//! The liquid item drawn on a real device: it draws on both render paths,
//! the surface drawn is the surface the CPU queries answer for, and a frame
//! is the same picture from run to run.
//!
//! Each test skips when there is no GPU adapter.

#![cfg(all(feature = "gpu", feature = "wgpu27"))]

use std::sync::Arc;

use glam::{DVec2, DVec3, Vec2, Vec3};
use viewport_lib::runners::ViewportInstance;
use viewport_lib::{
    Camera, FrameTime, InputOwnership, PipelineMode, Projection, ViewportContext, gpu,
};
use viewport_lib_liquid::{
    HeightField, Liquid, LiquidItem, LiquidLook, Patch, Wave, WaveSet, glow,
};

const SIZE: u32 = 128;
const FORMAT: gpu::TextureFormat = gpu::TextureFormat::Rgba8UnormSrgb;
const TIME: f32 = 1.3;

fn device() -> Option<(gpu::Device, gpu::Queue)> {
    let instance = gpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&gpu::RequestAdapterOptions {
        power_preference: gpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .ok()?;
    pollster::block_on(adapter.request_device(&gpu::DeviceDescriptor {
        label: Some("liquid-gpu-test"),
        required_features: viewport_lib::ViewportRenderer::recommended_device_features(&adapter),
        required_limits: viewport_lib::ViewportRenderer::recommended_device_limits(&adapter),
        ..Default::default()
    }))
    .ok()
}

/// A renderer with the liquid plugin, drawing into a target it reads back.
struct Scene {
    device: gpu::Device,
    queue: gpu::Queue,
    instance: ViewportInstance,
    texture: gpu::Texture,
    view: gpu::TextureView,
}

impl Scene {
    fn new() -> Option<Self> {
        let (device, queue) = device()?;
        let mut instance = ViewportInstance::new(&device, FORMAT);
        instance
            .install_plugin(Liquid, &device, &queue)
            .expect("liquid plugin");
        let texture = device.create_texture(&gpu::TextureDescriptor {
            label: Some("liquid-test-target"),
            size: gpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: FORMAT,
            usage: gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&gpu::TextureViewDescriptor::default());
        Some(Self {
            device,
            queue,
            instance,
            texture,
            view,
        })
    }

    /// Draw `items` from `camera` a few times, as a host would over frames,
    /// and read back the last frame's RGBA pixels, row by row from the top.
    fn draw(&mut self, camera: &Camera, direct: bool, items: &[LiquidItem]) -> Vec<u8> {
        let size = [SIZE as f32; 2];
        self.instance.effects_mut().display.mode = if direct {
            PipelineMode::Direct
        } else {
            PipelineMode::Hdr
        };
        for _ in 0..3 {
            *self.instance.camera_mut() = camera.clone();
            self.instance
                .camera_mut()
                .set_aspect_ratio(size[0], size[1]);
            let ctx = ViewportContext::new(InputOwnership::NONE, size);
            self.instance.begin_frame(ctx);
            self.instance.set_pixels_per_point(1.0);
            self.instance.frame_data_mut().time = Some(FrameTime::fixed(TIME as f64));
            self.instance.frame(ctx);
            let frame = self.instance.frame_data_mut();
            frame.viewport.show_grid = false;
            frame.viewport.show_axes_indicator = false;
            frame
                .scene
                .items_mut::<LiquidItem>()
                .extend(items.iter().cloned());
            let cmd = self.instance.render(&self.device, &self.queue, &self.view);
            self.queue.submit(std::iter::once(cmd));
        }
        self.read()
    }

    fn read(&self) -> Vec<u8> {
        let row = SIZE * 4;
        let align = gpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded = row.div_ceil(align) * align;
        let staging = self.device.create_buffer(&gpu::BufferDescriptor {
            label: Some("liquid-test-staging"),
            size: (padded * SIZE) as u64,
            usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&gpu::CommandEncoderDescriptor {
                label: Some("liquid-test-copy"),
            });
        encoder.copy_texture_to_buffer(
            gpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: gpu::Origin3d::ZERO,
                aspect: gpu::TextureAspect::All,
            },
            gpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: gpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(SIZE),
                },
            },
            gpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(std::iter::once(encoder.finish()));
        let (tx, rx) = std::sync::mpsc::channel();
        staging.slice(..).map_async(gpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(gpu::PollType::wait_indefinitely())
            .expect("waiting for the frame");
        rx.recv().expect("readback").expect("mapping the frame");
        let mut out = Vec::with_capacity((row * SIZE) as usize);
        {
            let mapped = gpu::mapped_range(staging.slice(..));
            for y in 0..SIZE as usize {
                let start = y * padded as usize;
                out.extend_from_slice(&mapped[start..start + row as usize]);
            }
        }
        staging.unmap();
        out
    }
}

fn pixel(rgba: &[u8], x: u32, y: u32) -> [i32; 3] {
    let i = ((y * SIZE + x) * 4) as usize;
    [rgba[i] as i32, rgba[i + 1] as i32, rgba[i + 2] as i32]
}

fn differs(a: [i32; 3], b: [i32; 3], by: i32) -> bool {
    (0..3).map(|k| (a[k] - b[k]).abs()).sum::<i32>() > by
}

/// An opaque liquid that glows, with waves at their full height: bright and
/// opaque, so where the surface is shows plainly against the empty frame.
fn glowing(waves: WaveSet) -> LiquidItem {
    let patch = Patch::new(DVec2::ZERO, Vec2::new(8.0, 3.0)).with_cells(256);
    let mut look = LiquidLook::WATER;
    look.absorption = [30.0; 3];
    look.scatter_colour = [0.02, 0.006, 0.003];
    look.caustics = 0.0;
    look.roughness = 0.55;
    look.scene_reflection = 0.0;
    look.refraction = 0.0;
    look.foam_depth = 0.0;
    look.emission = glow(1100.0, 1.6);
    LiquidItem::new(patch.into(), waves)
        .with_look(look)
        .at_time(TIME)
}

#[test]
fn a_surface_draws_on_both_paths() {
    let Some(mut scene) = Scene::new() else {
        eprintln!("skipping: no GPU adapter available");
        return;
    };
    let camera = Camera::look_at(DVec3::new(0.0, -3.0, 4.0), DVec3::ZERO, Vec3::Z);
    let item = glowing(WaveSet::new(0.0));
    for direct in [false, true] {
        let empty = scene.draw(&camera, direct, &[]);
        let drawn = scene.draw(&camera, direct, std::slice::from_ref(&item));
        let centre = SIZE / 2;
        assert!(
            differs(
                pixel(&empty, centre, centre),
                pixel(&drawn, centre, centre),
                60
            ),
            "direct {direct}: the surface does not show"
        );
    }
}

/// How far the surface `item` draws is from the one it answers queries for,
/// at worst. The surface must lie along X, the same at every Y, over Y from
/// -3 to 3. It is seen from the side with no foreshortening, looking a little
/// down so the sky behind it is below it: the top of the surface in each
/// column of pixels is the far edge, at the surface's height there.
fn drawn_against_queried(scene: &mut Scene, item: &LiquidItem) -> f32 {
    let (height, down, far_edge) = (6.0, 0.15f32, 3.0);
    let camera = Camera::look_at(
        DVec3::new(0.0, -20.0 * down.cos() as f64, 20.0 * down.sin() as f64),
        DVec3::ZERO,
        Vec3::Z,
    )
    .with_projection(Projection::Orthographic {
        height,
        near: None,
        far: None,
    });
    let empty = scene.draw(&camera, false, &[]);
    let drawn = scene.draw(&camera, false, std::slice::from_ref(item));
    let metres_per_pixel = height / SIZE as f32;
    let mut worst = 0.0f32;
    for x in (4..SIZE - 4).step_by(4) {
        let top = (0..SIZE)
            .find(|&y| differs(pixel(&empty, x, y), pixel(&drawn, x, y), 30))
            .expect("the surface in every column");
        // The top edge of the first pixel the surface covers, up the screen
        // from the middle, and the height that puts the far edge there.
        let up = height / 2.0 - top as f32 * metres_per_pixel;
        let drawn_z = (up - far_edge * down.sin()) / down.cos();
        let world_x = (x as f32 + 0.5 - SIZE as f32 / 2.0) * metres_per_pixel;
        let queried = item
            .surface_at(Vec2::new(world_x, far_edge))
            .expect("over the surface")
            .height;
        worst = worst.max((drawn_z - queried).abs());
    }
    // In pixels, as heights.
    worst * down.cos() / metres_per_pixel
}

#[test]
fn the_waves_drawn_are_the_ones_queried() {
    let Some(mut scene) = Scene::new() else {
        eprintln!("skipping: no GPU adapter available");
        return;
    };
    let waves = WaveSet::new(0.0).with_wave(Wave::new(Vec2::X, 4.0, 0.4, 0.0));
    let pixels = drawn_against_queried(&mut scene, &glowing(waves));
    assert!(pixels < 2.5, "the drawn waves are {pixels} pixels off");
}

#[test]
fn the_field_drawn_is_the_one_queried() {
    let Some(mut scene) = Scene::new() else {
        eprintln!("skipping: no GPU adapter available");
        return;
    };
    // Rising and falling along X, a little sharper than a sine.
    let (cols, rows, cell) = (65, 25, 0.25);
    let heights = (0..rows)
        .flat_map(|_| {
            (0..cols).map(move |x| {
                let a = std::f32::consts::TAU * x as f32 * cell / 3.0;
                0.35 * a.sin() + 0.1 * (2.0 * a).cos()
            })
        })
        .collect();
    let field = HeightField::new(DVec2::new(-8.0, -3.0), cell, cols, rows, heights);
    let mut item = glowing(WaveSet::new(0.0));
    item.surface = Arc::new(field).into();
    let pixels = drawn_against_queried(&mut scene, &item);
    assert!(pixels < 2.5, "the drawn field is {pixels} pixels off");
}

#[test]
fn a_frame_is_the_same_each_run() {
    let camera = Camera::look_at(DVec3::new(0.0, -6.0, 3.0), DVec3::ZERO, Vec3::Z);
    let waves = WaveSet::new(0.0)
        .with_wave(Wave::new(Vec2::X, 3.0, 0.1, 1.0))
        .with_wave(Wave::new(Vec2::new(0.6, 0.8), 1.3, 0.03, 0.6));
    let patch = Patch::new(DVec2::ZERO, Vec2::splat(6.0)).with_cells(128);
    let item = LiquidItem::new(patch.into(), waves)
        .with_rain(0.5)
        .at_time(TIME);
    let mut frames = Vec::new();
    for _ in 0..2 {
        let Some(mut scene) = Scene::new() else {
            eprintln!("skipping: no GPU adapter available");
            return;
        };
        frames.push(scene.draw(&camera, false, std::slice::from_ref(&item)));
    }
    assert!(frames[0] == frames[1], "two runs drew different frames");
}
