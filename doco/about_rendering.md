# Rendering: document to pixels

The pipeline is `Document` -> `Scene` (CPU, `src/scene.rs`) -> one WGSL shader
(`src/shaders/border.wgsl`) driven by `BorderRenderer` (`src/render.rs`). The editor and the
PNG export use the same renderer, so what the viewport shows is what gets exported.

## The library surface

For use as a crate, `src/border.rs` is the front door: `Border` (a document plus its images,
`load` / `from_json` / `with_image`, `fit_to` via `src/fit.rs`) and `Renderer` (a device plus a
`BorderRenderer` on an `Rgba8Unorm` target, `render` -> `Pixels`, read back through
`export::render_pixels`). Nothing in the library touches egui: the editor's paint callback
(`ViewportCallback`) lives in `src/app.rs`, and `app`, `ui_panels`, eframe, rfd and flexi_logger
all sit behind the default `editor` feature. `just vet-lib` builds the library without it, so a
stray egui use outside the editor fails the gate.

A `Renderer` either shares the caller's device (`Renderer::with_device`) or opens its own
(`Renderer::new(Gpu)`, through `export::headless_device`). There is no default GPU: the caller
picks `Gpu::LowPower` (integrated, what a library user wants) or `Gpu::HighPerformance`
(discrete, what the `render` command uses). The editor uses eframe's device directly.

`Border::insets` (`src/insets.rs`) gives the margins of the content area for callers laying out
inside the border. Only edge pieces count: a rail segment or frame side whose box crosses the
canvas centre line on one axis and lies wholly to one side of it on the other. Knobs, short trim
and panels are ignored; metal over the canvas centre is an error (no inside). The framed samples
keep their margins at any fitted size, and a test pins that.

wgpu is a direct dependency pinned to the version eframe uses, and re-exported as
`border_line::wgpu`. If eframe moves to a new wgpu, bump both together: two wgpu versions in one
tree make the editor's device types and the renderer's disagree, which is a compile error.

## Scene: flattening

`Scene::build` turns every visible element into `GpuPrim`s, a 144-byte struct (nine vec4s)
that the WGSL `Prim` mirrors field for field (a unit test pins the size):

- **Panel** -> one prim (the canvas background is prim 0, a panel).
- **Knob** -> one prim.
- **Rail / frame** -> one prim per straight run. Each run carries outward clip normals at
  both ends: the mitre bisector where it meets a neighbouring run, or its own direction for a
  butt end. Flags say whether each end is a joint (clipped hard), round (capsule cap) or butt
  (anti-aliased clip). Hard clipping on the shared bisector means neighbours partition the
  corner pixels exactly, with no seam.

Profiles referenced by name are sampled into a table of 256 (height, slope) pairs each and
packed into one storage buffer; slope comes from a central difference, so normals are smooth.
Unknown names, bad widths and missing images are collected in `scene.problems` (and logged),
and the element is skipped; the editor shows them in the status bar.

## Shader

Each prim is drawn as a screen quad over its bounds. Per fragment:

1. **Geometry** (`geo_rail` / `geo_knob`): where the pixel sits across the profile (u),
   along the moulding (v, in pixels), the across and along directions, and the signed distance
   to the edge for anti-aliasing.
2. **Profile**: height and slope at u, from the table.
3. **Ornament**: `pattern_at` returns relief 0..1 for a band position and cell position;
   three samples give its gradient. Relief adds to height and slope, and darkens the ground
   (raised work) or the cuts (engraved work). Grime goes by height including the relief, so
   raised work stands up out of it. `vine` builds its strokes with `strap` (flat top, crisp
   shoulder) so they read as cast metal; `scroll` and `laurel` use the rounder `tube`.
4. **Normal** from the combined gradient, scaled by the element's `height`.
5. **Light**: for rails, `relief_light` swings the light towards the rail's own cross-section
   by the document's `across` (Globals `viewport.w`), so posts and pipes shine alike.
   The document's `smooth` (Globals `view.w`, rails only) blends the crisp result towards
   `environment_smooth`: dark floor, soft horizon, key lobe and far-edge bounce, all tinted by
   the metal with a broad tinted core instead of a white highlight, so it stays metallic.
6. **Metal**: reflect the view ray and look up a procedural studio surround (bright soft box
   on the light's side, mid tone straight back, dark floor opposite, faint rim), plus a key
   specular, Fresnel to white at grazing angles, and grime from profile height.
7. **Finish**: light over 1.0 spills into the other channels (hot gold goes cream, not lemon),
   then sRGB encode if the target is not an sRGB format, and premultiplied output.

Shadows are a separate entry point (`vs_shadow` / `fs_shadow`) drawn just before each prim,
so a shadow falls on everything below that element. The outline is swept from the foot to the
full offset (offset = element top height x shadow length, away from the light) and blurs with
distance, so shadows stay attached even under grazing light.

## Adding things

- **A built-in profile**: a `fn(f32) -> f32` in `src/profile.rs`, added to `BUILTIN_PROFILES`.
  The tests check every built-in is finite and non-negative.
- **An ornament pattern**: a variant in `Pattern` (`src/document.rs`) with a new `shader_id`,
  and a case in `pattern_at` in the shader. Work in band units: y across (-0.5..0.5), x along
  the cell centred on 0, and `a` = cell length in band widths, so round things stay round.
- **A material**: `builtin_materials` in `src/library.rs`.

## Checking the look

`just render-samples` renders every document in `data/borders/` to `.output/samples/`.
`just render <doc> <png>` renders one. Neither needs a window, so they work for
before/after comparisons of shader changes. The editor's viewport target is
`Rgba8Unorm`/`Bgra8Unorm` (non-sRGB, as egui-wgpu picks), which is why the shader encodes sRGB
itself; export uses the same format.
