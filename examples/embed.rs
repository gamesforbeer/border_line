// --------------------------------------------------------------------------------------------------------------------
// Using border_line as a library: a border built into the binary, fitted to sizes, rendered to RGBA pixels.
//
//     cargo run --example embed -- out.png 640 360
//
// Writes out.png at that size, plus out_small.png at half of it from the same renderer. The pixels are
// straight-alpha sRGB RGBA8, ready for egui::ColorImage::from_rgba_unmultiplied, a wgpu texture upload, or a PNG.

use anyhow::{Context, Result};
use border_line::{wgpu, Border, Gpu, Pixels, RenderOptions, Renderer};

// The document, carried inside the binary: metal only, with a transparent middle.
const FRAME_JSON: &str = include_str!("../data/borders/ui_frame.json");

/// Owns the GPU renderer and the parsed border. Make one at startup and keep it: opening the GPU device is the
/// slow part, a render after that is quick.
struct FrameArt {
    renderer: Renderer,
    border: Border,
}

impl FrameArt {
    /// No wgpu device of your own: opens a low-power one.
    fn new() -> Result<Self> {
        Self::from_device(None)
    }

    /// Pass your program's wgpu device and queue if it has them (eframe: frame.wgpu_render_state()), or None
    /// to open a low-power device of its own.
    fn from_device(shared: Option<(wgpu::Device, wgpu::Queue)>) -> Result<Self> {
        let renderer = match shared {
            Some((device, queue)) => Renderer::with_device(device, queue),
            None => Renderer::new(Gpu::LowPower)?,
        };
        // A border with an image panel would also need .with_image(name_in_the_json, png_bytes).
        Ok(Self { renderer, border: Border::from_json(FRAME_JSON)? })
    }

    /// The frame at a new size: longer rails, same corners, nothing scaled. Call it when the size changes.
    fn pixels(&mut self, width: f32, height: f32) -> Result<Pixels> {
        self.border.fit_to(width, height)?;
        self.renderer.render(&self.border, &RenderOptions { scale: 1.0, transparent: true })
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: embed <out.png> <width> <height>";
    let out = args.first().context(usage)?;
    let width: f32 = args.get(1).context(usage)?.parse()?;
    let height: f32 = args.get(2).context(usage)?.parse()?;

    // A program with no wgpu device of its own, so the renderer opens one.
    let mut art = FrameArt::new()?;
    let big = art.pixels(width, height)?;
    std::fs::write(out, big.to_png()?).with_context(|| format!("writing {out}"))?;

    // Same renderer, new size: as a window resize would do it.
    let small = art.pixels(width / 2.0, height / 2.0)?;
    let small_out = out.strip_suffix(".png").unwrap_or(out).to_string() + "_small.png";
    std::fs::write(&small_out, small.to_png()?).with_context(|| format!("writing {small_out}"))?;
    Ok(())
}
