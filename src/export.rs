// --------------------------------------------------------------------------------------------------------------------
// Offscreen rendering of a whole canvas to RGBA pixels and PNG files, with or without a window.

use std::future::Future;
use std::path::Path;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use anyhow::{anyhow, bail, Context as _};

use crate::border::{Border, Gpu, RenderOptions, Renderer};
use crate::document::Document;
use crate::images::ImageStore;
use crate::render::{BorderRenderer, View};
use crate::scene::Scene;

/// Straight-alpha sRGB RGBA8 pixels, row major, 4 bytes a pixel with no row padding.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pixels({}x{})", self.width, self.height)
    }
}

/// Runs a wgpu future to completion; native wgpu resolves these without needing a real executor.
fn block_on<F: Future>(fut: F) -> F::Output {
    let mut fut = pin!(fut);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(out) = fut.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::yield_now();
    }
}

/// A device with no window, for the command line renderer and tests.
pub fn headless_device(gpu: Gpu) -> anyhow::Result<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor { backends: wgpu::Backends::PRIMARY, ..Default::default() });
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: gpu.power_preference(),
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .ok_or_else(|| anyhow!("no GPU adapter available"))?;
    log::info!("rendering on {}", adapter.get_info().name);
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))?;
    Ok((device, queue))
}

/// The canvas-sized scene for export, with the background made transparent if asked.
pub fn export_scene(doc: &Document, images: &mut ImageStore, transparent: bool) -> Scene {
    if !transparent {
        return Scene::build(doc, images);
    }
    let mut doc = doc.clone();
    doc.canvas.background.0[3] = 0;
    Scene::build(&doc, images)
}

/// Draws the whole canvas at scale pixels per document unit.
pub fn render_pixels(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut BorderRenderer,
    scene: &Scene,
    scale: f32,
) -> anyhow::Result<Pixels> {
    let format = renderer.format();
    let swap_rb = match format {
        wgpu::TextureFormat::Rgba8Unorm => false,
        wgpu::TextureFormat::Bgra8Unorm => true,
        other => bail!("export needs an 8 bit non-sRGB target, the renderer uses {other:?}"),
    };
    let size_doc = scene.canvas.max - scene.canvas.min;
    let width = (size_doc.x * scale).round() as u32;
    let height = (size_doc.y * scale).round() as u32;
    let max_dim = device.limits().max_texture_dimension_2d;
    if width == 0 || height == 0 || width > max_dim || height > max_dim {
        bail!("export size {width}x{height} is outside 1..{max_dim}");
    }

    let extent = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("border export target"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
    renderer.upload(device, queue, scene);
    let view = View { origin: scene.canvas.min, doc_per_px: 1.0 / scale, size_px: [width as f32, height as f32] };
    renderer.set_view(queue, &view, &scene.light);

    let row_bytes = width * 4;
    let padded = row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("border export readback"),
        size: padded as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("border export") });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("border export pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        renderer.draw(&mut pass);
    }
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: &target, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(height) },
        },
        extent,
    );
    queue.submit([encoder.finish()]);

    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        // The receiver only goes away if we have already given up, so a failed send needs no handling.
        let _ = tx.send(res);
    });
    device.poll(wgpu::Maintain::Wait);
    rx.recv().context("export readback was dropped")?.context("mapping the export readback")?;

    let mut rgba = Vec::with_capacity((row_bytes * height) as usize);
    {
        let data = slice.get_mapped_range();
        for row in data.chunks_exact(padded as usize) {
            rgba.extend_from_slice(&row[..row_bytes as usize]);
        }
    }
    readback.unmap();
    for px in rgba.chunks_exact_mut(4) {
        if swap_rb {
            px.swap(0, 2);
        }
        unpremultiply(px);
    }
    Ok(Pixels { width, height, rgba })
}

/// The shader writes premultiplied colour; PNG wants straight alpha.
fn unpremultiply(px: &mut [u8]) {
    let a = px[3] as u32;
    if a == 0 || a == 255 {
        return;
    }
    for c in &mut px[..3] {
        *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
    }
}

impl Pixels {
    /// The pixels as a PNG file's bytes.
    pub fn to_png(&self) -> anyhow::Result<Vec<u8>> {
        let mut out = Vec::new();
        encode_png(&mut out, self)?;
        Ok(out)
    }
}

fn encode_png(sink: impl std::io::Write, pixels: &Pixels) -> anyhow::Result<()> {
    let mut enc = png::Encoder::new(sink, pixels.width, pixels.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header()?;
    writer.write_image_data(&pixels.rgba)?;
    writer.finish()?;
    Ok(())
}

pub fn write_png(path: &Path, pixels: &Pixels) -> anyhow::Result<()> {
    let file = std::fs::File::create(path).with_context(|| format!("creating {}", path.display()))?;
    encode_png(std::io::BufWriter::new(file), pixels)
}

/// Loads a document, optionally fits it to a size, renders it without a window, and writes a PNG.
pub fn render_file(doc_path: &Path, out_path: &Path, size: Option<[f32; 2]>, options: &RenderOptions) -> anyhow::Result<()> {
    let mut border = Border::load(doc_path)?;
    if let Some([width, height]) = size {
        border.fit_to(width, height)?;
    }
    let pixels = Renderer::new(Gpu::HighPerformance)?.render(&border, options)?;
    write_png(out_path, &pixels)?;
    log::info!("wrote {} ({}x{})", out_path.display(), pixels.width, pixels.height);
    Ok(())
}

// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpremultiply_restores_straight_colour() {
        let mut px = [64, 32, 0, 128];
        unpremultiply(&mut px);
        assert_eq!(px, [128, 64, 0, 128]);
        let mut clear = [0, 0, 0, 0];
        unpremultiply(&mut clear);
        assert_eq!(clear, [0, 0, 0, 0]);
    }

    #[test]
    fn png_bytes_decode_back_to_the_same_pixels() {
        let pixels = Pixels { width: 2, height: 1, rgba: vec![255, 0, 0, 255, 0, 128, 255, 64] };
        let (w, h, rgba) = crate::images::decode_png(&pixels.to_png().unwrap()).unwrap();
        assert_eq!((w, h, rgba), (2, 1, pixels.rgba.clone()));
    }

    #[test]
    fn transparent_export_drops_only_the_background_alpha() {
        let doc = Document::new(10.0, 10.0);
        let scene = export_scene(&doc, &mut ImageStore::default(), true);
        assert_eq!(scene.prims[0].color[3], 0.0);
        assert!(scene.prims[0].color[0] > 0.0);
    }
}
