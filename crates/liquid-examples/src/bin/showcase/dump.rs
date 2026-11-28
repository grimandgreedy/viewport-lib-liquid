//! Saving a mode's frames as PNG files, with no window.
//!
//! Each frame is one fixed step after the last, and the camera follows a fixed
//! sweep, so frame N of a mode is the same picture on every run.

use std::path::{Path, PathBuf};

use viewport_lib::runners::ViewportInstance;
use viewport_lib::{FrameTime, InputOwnership, PipelineMode, ViewportContext, gpu};

use crate::clock::{Clock, STEP};
use crate::modes::{ModeId, Modes};
use crate::stage;

const FORMAT: gpu::TextureFormat = gpu::TextureFormat::Rgba8UnormSrgb;

/// Frames drawn with the mode's items before the first saved frame.
const WARM_FRAMES: u32 = 30;

pub struct DumpOptions {
    pub mode: ModeId,
    pub frames: u32,
    pub dir: PathBuf,
    pub size: [u32; 2],
    pub view: stage::View,
    /// How far the camera turns about the view's centre each second, in
    /// radians.
    pub sweep: f32,
    /// `key=value` settings applied to the mode before the first frame.
    pub options: Vec<(String, String)>,
    /// Draw on the LDR path: straight to the output, with no post chain.
    pub direct: bool,
}

pub fn run(opts: &DumpOptions) -> Result<(), String> {
    let mut scene = DumpScene::new(opts)?;

    // Warm up before the first saved frame, so frame 0 does not depend on how
    // fast this machine compiles and uploads. The mode's items are drawn for a
    // fixed number of frames, so anything that counts the frames it has been
    // drawn for starts the same way; any upload still pending after that is
    // waited out without them.
    for _ in 0..WARM_FRAMES {
        scene.draw(0.0, true);
    }
    let mut waited = 0;
    while !scene.instance.all_uploads_complete() && waited < 600 {
        scene.draw(0.0, false);
        waited += 1;
    }

    let mut clock = Clock::default();
    std::fs::create_dir_all(&opts.dir).map_err(|e| format!("{}: {e}", opts.dir.display()))?;
    for frame in 0..opts.frames {
        scene.draw(clock.time, true);
        let rgba = scene.target.read(&scene.device, &scene.queue)?;
        let path = opts
            .dir
            .join(format!("{}_{frame:04}.png", opts.mode.name()));
        write_png(&path, opts.size, &rgba)?;
        scene.modes.step(opts.mode, STEP);
        clock.tick();
    }
    println!(
        "wrote {} frames of {} to {}",
        opts.frames,
        opts.mode.name(),
        opts.dir.display()
    );
    Ok(())
}

/// Everything one dump draws with.
struct DumpScene<'a> {
    opts: &'a DumpOptions,
    device: gpu::Device,
    queue: gpu::Queue,
    instance: ViewportInstance,
    modes: Modes,
    target: Target,
}

impl<'a> DumpScene<'a> {
    fn new(opts: &'a DumpOptions) -> Result<Self, String> {
        let (device, queue) = device()?;
        let mut instance = ViewportInstance::new(&device, FORMAT);
        stage::build(&mut instance, &device, &queue);
        if opts.direct {
            instance.effects_mut().display.mode = PipelineMode::Direct;
        }
        let mut modes = Modes::build(&mut instance, &device, &queue);
        modes.activate(&mut instance, opts.mode);
        for (key, value) in &opts.options {
            modes.configure(opts.mode, key, value)?;
        }
        let target = Target::new(&device, opts.size);
        Ok(Self {
            opts,
            device,
            queue,
            instance,
            modes,
            target,
        })
    }

    /// Draw the mode at scene time `time`, with or without the items it
    /// submits.
    fn draw(&mut self, time: f32, submit: bool) {
        let mode = self.opts.mode;
        let instance = &mut self.instance;
        self.modes.update(mode, instance, time);
        *instance.camera_mut() = self.opts.view.camera(self.opts.sweep * time);
        let size = [self.opts.size[0] as f32, self.opts.size[1] as f32];
        instance.camera_mut().set_aspect_ratio(size[0], size[1]);
        let ctx = ViewportContext::new(InputOwnership::NONE, size);
        instance.begin_frame(ctx);
        instance.set_pixels_per_point(1.0);
        instance.frame_data_mut().time = Some(FrameTime::fixed(time as f64));
        instance.frame(ctx);
        // Saved frames show the scene only, with no axes in the corner.
        instance.frame_data_mut().viewport.show_axes_indicator = false;
        if submit {
            self.modes.submit(mode, instance.frame_data_mut(), time);
        }
        let cmd = instance.render(&self.device, &self.queue, &self.target.view);
        self.queue.submit(std::iter::once(cmd));
    }
}

fn device() -> Result<(gpu::Device, gpu::Queue), String> {
    let instance = gpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&gpu::RequestAdapterOptions {
        power_preference: gpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .map_err(|e| format!("no GPU adapter: {e}"))?;
    pollster::block_on(adapter.request_device(&gpu::DeviceDescriptor {
        label: Some("liquid-showcase-dump"),
        required_features: viewport_lib::ViewportRenderer::recommended_device_features(&adapter),
        required_limits: viewport_lib::ViewportRenderer::recommended_device_limits(&adapter),
        ..Default::default()
    }))
    .map_err(|e| format!("no GPU device: {e}"))
}

struct Target {
    texture: gpu::Texture,
    view: gpu::TextureView,
    size: [u32; 2],
}

impl Target {
    fn new(device: &gpu::Device, size: [u32; 2]) -> Self {
        let texture = device.create_texture(&gpu::TextureDescriptor {
            label: Some("liquid_dump_target"),
            size: gpu::Extent3d {
                width: size[0],
                height: size[1],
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
        Self {
            texture,
            view,
            size,
        }
    }

    fn read(&self, device: &gpu::Device, queue: &gpu::Queue) -> Result<Vec<u8>, String> {
        let [width, height] = self.size;
        let row = width * 4;
        let align = gpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded = row.div_ceil(align) * align;
        let staging = device.create_buffer(&gpu::BufferDescriptor {
            label: Some("liquid_dump_staging"),
            size: (padded * height) as u64,
            usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&gpu::CommandEncoderDescriptor {
            label: Some("liquid_dump_copy"),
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
                    rows_per_image: Some(height),
                },
            },
            gpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));

        let (tx, rx) = std::sync::mpsc::channel();
        staging
            .slice(..)
            .map_async(gpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        device
            .poll(gpu::PollType::wait_indefinitely())
            .map_err(|e| format!("waiting for the frame: {e}"))?;
        rx.recv()
            .map_err(|_| "the frame readback was dropped".to_string())?
            .map_err(|e| format!("mapping the frame: {e}"))?;

        let mut out = Vec::with_capacity((row * height) as usize);
        {
            let mapped = gpu::mapped_range(staging.slice(..));
            for y in 0..height as usize {
                let start = y * padded as usize;
                for px in mapped[start..start + row as usize].chunks_exact(4) {
                    out.extend_from_slice(&[px[0], px[1], px[2], 255]);
                }
            }
        }
        staging.unmap();
        Ok(out)
    }
}

fn write_png(path: &Path, size: [u32; 2], rgba: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), size[0], size[1]);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    // The pixels are sRGB-encoded already.
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())
}
