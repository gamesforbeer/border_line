# Border Line

[![CI](https://github.com/gamesforbeer/border_line/actions/workflows/ci.yml/badge.svg)](https://github.com/gamesforbeer/border_line/actions/workflows/ci.yml)
![Rust 1.95](https://img.shields.io/badge/rust-1.95-orange?logo=rust)
![egui 0.31](https://img.shields.io/badge/egui-0.31-blue)
![wgpu 24](https://img.shields.io/badge/wgpu-24-blueviolet)
![Linux](https://img.shields.io/badge/platform-linux-lightgrey?logo=linux)
![vibe coded](https://img.shields.io/badge/vibe-coded-ff69b4)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)

A quick little vibe-coded tool for making fancy metal borders: picture frames, pipes and
posts, mouldings, columns, knobs and filigree rails. You describe the border in a small JSON
file, a wgpu shader turns it into shiny gold (or brass, or silver), and an egui editor lets you
push the pieces around until it looks right. Then you export a PNG for your game UI, web page
or whatever needs a frame, or pull it into your own Rust program as a crate and render
borders at whatever size you need.

![A gold rail panel with filigree, pipes, posts and knobs over red marble](doco/images/s1_panel.png)

## What it looks like

| Picture frame | Close up |
|---|---|
| ![A gold picture frame with laurel leaves, a pearl edge and rosettes at the corners](doco/images/picture_frame.png) | ![Close-up of a post, knobs, collars and filigree rails](doco/images/s1_detail.png) |

All the profiles and ornaments in one place:

![Rope, reeded, scroll, engraved, cornice, beaded and knurled rails, a mitred zigzag, a hexagon, knobs and a fluted column](doco/images/showcase.png)

The editor:

![The editor: element list on the left, the border in the middle, and the inspector with a profile plot and the light dial on the right](doco/images/editor.png)

Nothing here is a bitmap except the red marble, which is a tiling texture laid under the metal.
Every bit of gold comes from a profile, an ornament pattern and a light.

## How it works

Each border is a stack of **elements**:

- **rail**: a profile run along a polyline, with mitred corners. Open or closed, round or butt ends.
- **frame**: a rectangle of rail, mitred at the corners like a real picture frame.
- **knob**: a profile spun into a circle: spheres, domes, flared bosses, rosettes.
- **panel**: a flat colour or a tiled image to sit underneath.

A **profile** is the cross-section of the moulding: its height across its width. There are
12 built in (`round`, `flat`, `ridge`, `rim_flat`, `reeded`, `picture_frame`, `cornice`,
`ogee`, `cove`, `collar`, `dome`, `flared`), and you can draw your own by dragging points.

An **ornament** is a relief pattern stamped along the length, inside a band of the profile:
`scroll` and `vine` filigree, `laurel` leaves, `beads`, `rope`, `flutes` and `knurl`. Positive depth is
raised, negative is engraved. The repeat stretches so each straight run holds whole copies.

A **material** is a metal colour plus roughness and grime: `gold`, `old_gold`, `brass`,
`bronze`, `copper`, `silver` and `iron` are built in, and a document can add its own.

One **light** sets the direction, the strength of the reflected studio surround, how far each
rail turns it across itself (so upright posts shine like the pipes), how soft the studio is
on rails (gradual metallic shading round tubes rather than a hard highlight line), and the length, blur and
darkness of the cast shadows.

### A tiny example

```json
{
  "version": 1,
  "canvas": { "width": 320, "height": 120, "background": "#1c1714" },
  "light": { "azimuth_deg": 125, "elevation_deg": 45 },
  "elements": [
    { "type": "frame", "name": "moulding", "rect": [8, 8, 304, 104], "width": 24,
      "profile": "picture_frame", "material": "gold",
      "ornament": { "pattern": "laurel", "band": [0.56, 0.85], "period": 24, "depth": 0.3 } },
    { "type": "rail", "name": "pipe", "points": [[60, 60], [260, 60]], "width": 10,
      "profile": "round", "material": "silver" },
    { "type": "knob", "name": "left", "center": [60, 60], "radius": 12, "profile": "flared" },
    { "type": "knob", "name": "right", "center": [260, 60], "radius": 12, "profile": "flared" }
  ]
}
```

Later elements sit on top and cast shadows onto earlier ones. The format is strict, so a
misspelt key is an error rather than quietly ignored. Every field and default is in
[doco/about_document_format.md](doco/about_document_format.md), and the shader is explained in
[doco/about_rendering.md](doco/about_rendering.md).

### Any size, without stretching the picture

A border can be fitted to a new size. Rails and frames get longer or shorter and the ornament
repeats to fill them, but nothing is scaled: knobs, corners and moulding widths stay exactly as
drawn. Each axis has a stretch span (`stretch_x`, `stretch_y` on the canvas, default the middle
third). Things before the span stay put, things after it move with the edge, and things inside
it spread out.

![The same picture frame fitted to three sizes: small and square, tall, and long and thin](doco/images/fit_sizes.png)

## Running it

You need Linux with a Vulkan driver, [just](https://github.com/casey/just) and the GTK 3 headers (`sudo apt install libgtk-3-dev`) for the file dialogs.

```bash
just setup                                  # toolchain, tools, venv
just edit                                   # the editor, on the rail panel sample
just edit data/borders/showcase.json        # or any other document
just render data/borders/picture_frame.json .output/frame.png --scale 2
just render-samples                         # every sample, to .output/samples/
```

`render` takes `--scale N` for a bigger PNG, `--size WxH` to fit the border to a size first,
and `--transparent` to drop the background colour. Hide the panel elements too if you want only
the metal.

### In the editor

- Click to select, drag to move, drag the blue dots to reshape.
- Scroll to zoom, middle or right drag to pan, `F` to fit, `1` for actual size.
- Arrow keys nudge (Shift for 10 px), `Ctrl+D` duplicates, `Del` deletes.
- `Ctrl+Z` / `Ctrl+Shift+Z` to undo and redo, `Ctrl+S` to save.
- The file is watched, so you can edit the JSON in another editor and watch it update.
- File > Export PNG writes the same image as `just render`.
- The Canvas section sets the stretch spans (the orange bars beside the canvas) and has a Fit
  button to try a new size; undo puts it back.

## Rust Library

It's not on crates.io yet.
Note: default features off to avoid the baggage that comes with the editor.

```toml
[dependencies]
border_line = { git = "https://github.com/gamesforbeer/border_line", default-features = false }
```

```rust
use border_line::{wgpu, Border, Gpu, Pixels, RenderOptions, Renderer};

const FRAME_JSON: &str = include_str!("borders/ui_frame.json");  // the .json made in the editor

struct FrameArt {
    renderer: Renderer,  // make once and reuse (opens GPU device, or shares yours)
    border: Border,      // the settings 
}

impl FrameArt {
    /// New render, low-power gpu if available to play nice on laptops.
    fn new() -> anyhow::Result<Self> {
        Self::from_device(None)
    }

    /// If you want to reuse an existing wgpu device (None opens one).
    fn from_device(shared: Option<(wgpu::Device, wgpu::Queue)>) -> anyhow::Result<Self> {
        let renderer = match shared {
            Some((device, queue)) => Renderer::with_device(device, queue),
            None => Renderer::new(Gpu::LowPower)?,
        };
        Ok(Self { renderer, border: Border::from_json(FRAME_JSON)? })
    }

    /// Call when your window changes size, not every frame.
    fn render_image(&mut self, width: f32, height: f32) -> anyhow::Result<Pixels> {
        self.border.fit_to(width, height)?;
        self.renderer.render(&self.border, &RenderOptions { scale: 1.0, transparent: true })
    }
}
```

[data/borders/ui_frame.json](data/borders/ui_frame.json) is pure metal with a see-through
middle, made to go around a window or panel. A border with an image panel (like the marble in
the samples) needs its image too: `.with_image("../background.png", png_bytes)`, under the name
its JSON uses.

You get `Pixels { width, height, rgba }`: straight-alpha sRGB RGBA8, no row padding. What you
do with them is up to you:

- **egui**: `egui::ColorImage::from_rgba_unmultiplied([w, h], &pixels.rgba)`, then
  `ctx.load_texture(...)`.
- **wgpu**: `queue.write_texture(...)` into an `Rgba8UnormSrgb` texture.
- **a file**: `pixels.to_png()` gives PNG bytes.

`Border::load(path)` reads a document from disk and finds its images next to it instead.

To place your controls or viewport inside the frame, `border.insets()?` gives the margins from
each window edge to the inside: `Insets { left, right, top, bottom }`, in pixels at `scale: 1.0`
(multiply by the scale otherwise), for the border's current size. Only the rails and frame sides
running along the edges count; corner knobs and short trim pieces may poke a little past it.

The renderer needs a GPU device, and you say which:

- **Your program already has one** (a wgpu app, or eframe on its default wgpu backend): share
  it with `Renderer::with_device(device, queue)`. From eframe that is
  `frame.wgpu_render_state()`, then `Some((rs.device.clone(), rs.queue.clone()))` (the clones
  are cheap handles). Your wgpu must be the version border_line uses (`border_line::wgpu`,
  currently 24).
- **It has none**: `Renderer::new(Gpu::LowPower)` opens a windowless device of its own, on the
  integrated GPU if there are two (`Gpu::HighPerformance` for the other one). Opening it takes
  a moment and holds a few hundred MB of driver memory, so keep it while you need it and drop
  it when you are done.

Either way it renders on the GPU, so it needs a working Vulkan, Metal or DX12 driver even with
no window.

[examples/embed.rs](examples/embed.rs) is the whole thing as a runnable program:
`cargo run --example embed -- out.png 640 360` (it renders twice from one renderer, as a
window resize would).

## Status

It does the job it was made for, but it is a weekend toy, not a product:

- The filigree is procedural, so it is neater and finer than hand-painted ornament.
- Shadows are a soft approximation, not real occlusion.
- Linux only so far. Nothing deliberately stops other platforms; it just has not been tried.
- No wear, patina or texture on the metal itself.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

