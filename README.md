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
or whatever needs a frame.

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
`scroll` filigree, `laurel` leaves, `beads`, `rope`, `flutes` and `knurl`. Positive depth is
raised, negative is engraved. The repeat stretches so each straight run holds whole copies.

A **material** is a metal colour plus roughness and grime: `gold`, `old_gold`, `brass`,
`bronze`, `copper`, `silver` and `iron` are built in, and a document can add its own.

One **light** sets the direction, the strength of the reflected studio surround, and the
length, blur and darkness of the cast shadows.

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

## Running it

You need Linux with a Vulkan driver, [just](https://github.com/casey/just) and the GTK 3 headers (`sudo apt install libgtk-3-dev`) for the file dialogs.

```bash
just setup                                  # toolchain, tools, venv
just edit                                   # the editor, on the rail panel sample
just edit data/borders/showcase.json        # or any other document
just render data/borders/picture_frame.json .output/frame.png --scale 2
just render-samples                         # every sample, to .output/samples/
```

`render` takes `--scale N` for a bigger PNG and `--transparent` to drop the background colour.
Hide the panel elements too if you want only the metal.

### In the editor

- Click to select, drag to move, drag the blue dots to reshape.
- Scroll to zoom, middle or right drag to pan, `F` to fit, `1` for actual size.
- Arrow keys nudge (Shift for 10 px), `Ctrl+D` duplicates, `Del` deletes.
- `Ctrl+Z` / `Ctrl+Shift+Z` to undo and redo, `Ctrl+S` to save.
- The file is watched, so you can edit the JSON in another editor and watch it update.
- File > Export PNG writes the same image as `just render`.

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

