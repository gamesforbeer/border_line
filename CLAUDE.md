# Border Line - Claude Code Instructions

## Project Overview

<!-- One or two paragraphs: what this is, who it is for, what it targets. Include the
     things that are true but not visible in the tree: platform targets, what has to keep
     compiling to wasm, which sister repos it shares code with. -->

Border Line makes ornamental metal borders: picture frames, pipes and posts, mouldings, columns,
knobs and filigree rails. A border is a JSON document of elements (rails along polylines, mitred
frames, revolved knobs, flat or image panels). A wgpu shader extrudes a cross-section profile along
each one, adds a repeating relief ornament, and shades it as metal with cast shadows. The binary
is an egui editor for arranging and tuning them, plus a headless `render` command for PNG export.
It is also a library (taken as a git dependency with `default-features = false`): `Border` loads
and fits a document, `Renderer` turns it into RGBA pixels, with no egui involved.

## Standard Operating Environment

This project follows the house SOE. **Read `.claude/skills/soe/SKILL.md` before running
anything, writing a file, or adding a recipe.** It covers the folder conventions, the `vet`
gate, where output goes, and where new tooling belongs. Do not re-derive them from the tree.

The short version:

- `just vet` is the gate. CI runs the same command.
- `just --list` is the command surface. Recipe comments are the documentation.
- Byproducts go to `.output/`. Subsystem docs go to `doco/`.
- `.plans/` and `todo.md` are the owner's personal space. Do not read or write either
  unless invited by name.
- Python goes through `.venv`; new deps go in `scripts/requirements.txt`.
- ASCII only, everywhere. No em-dashes, curly quotes, ellipses or NBSP.

## Code standard

`code_standard.md` in the repo root. It is not advisory. The parts that bite most often: no
`unwrap()` or `panic!` or printing in production code, no silent fallbacks, one-line
comments, never delete an existing comment, area breaks at col 120 with code above and tests
below three of them.

## Deep-dive docs

Subsystem details live in `doco/`. Read the relevant file when a task touches that area:

<!-- Add one line per doc as they are written. A doc that is not linked here does not exist. -->
- [doco/about_document_format.md](doco/about_document_format.md): the JSON format, every field and default.
- [doco/about_rendering.md](doco/about_rendering.md): Document -> Scene -> shader, mitres, shadows, adding profiles and patterns.

## Layout

```
border_line/
|-- src/
|   |-- lib.rs        # scaffolding only: module declarations and re-exports
|   |-- border.rs     # the library front door: Border (load, images, fit_to), Renderer (own device or yours, -> Pixels)
|   |-- fit.rs        # fitting to a new size by lengthening along the stretch spans
|   |-- insets.rs     # margins of the content area inside a border, from its edge rails and frames
|   |-- prelude.rs    # the everyday names, re-exported
|   |-- main.rs       # a shell around the lib: logging, then cli::parse
|   |-- document.rs   # the JSON model (serde, strict)
|   |-- profile.rs    # cross-section profiles and the built-ins
|   |-- library.rs    # name lookup: document materials/profiles, then built-ins
|   |-- scene.rs      # Document -> GpuPrim list, mitres, picking
|   |-- render.rs     # wgpu pipelines and buffers for drawing a Scene (no egui)
|   |-- shaders/border.wgsl  # the profile/ornament/metal/shadow shader
|   |-- export.rs     # offscreen render to PNG, headless device
|   |-- app.rs        # the eframe editor and its egui paint callback (feature "editor")
|   \-- ui_panels.rs  # the editor's side panels (feature "editor")
|-- examples/embed.rs  # library use: an embedded border, fitted and rendered to PNG
|-- data/           # product data: background.png and the sample borders in data/borders/
|-- doco/           # about_<subsystem>.md deep dives, indexed above; images/ holds the README pictures (just readme-images)
|-- test_data/      # fixtures and inputs for tests and dev utilities
|-- scripts/        # all shell/python tooling; always run from the repo root
|   |-- _lib.sh              # shared shell helpers: log/err/die/run/need/banner/repo_root
|   |-- _venv_bootstrap.py   # re-exec a python script through .venv
|   |-- check_for_shit_code.py   # in-house smell scanner (just find-smells)
|   |-- vet_*.sh             # the static half of the vet gate
|   |-- git/                 # CI beacon, artefact housekeeping
|-- justfile        # every build/run/test/deploy command
\-- .plans/         # the owner's notes (tracked, and off limits unless invited)
```

## Build & Run

Use `just`, not make:

```bash
just setup          # first-time setup on a fresh clone (toolchain, tools, venv, .output)
just build          # debug build
just build-release  # release build
just run            # build + run
just test           # cargo test
just nextest        # same, faster
just vet            # THE gate: must pass before pushing
```

## Key Conventions

- Document units are pixels, y down; profile u = 0 is the left of travel (a frame's outside).
- Colours in documents are sRGB hex; the shader works in linear and encodes sRGB itself.
- `GpuPrim` (scene.rs) and `Prim` (border.wgsl) must match field for field.
- wgpu is a direct dependency pinned to eframe's version; bump the two together (see doco/about_rendering.md).
- No egui outside `app.rs` and `ui_panels.rs`: the library builds without the `editor` feature (`just vet-lib`).
- Fitting never scales anything; it only moves points (see doco/about_document_format.md).
- Visual changes: check with `just render-samples` and look at `.output/samples/`.

<!-- Fill in as the project grows one. The template has none of these on purpose; they are
     the things a newcomer gets wrong. Examples of what belongs here:

### Time
     Which clock is authoritative, and what is banned.

### Logging
     The log macros, what each level means, any tagged-logging side effects.

### Error Handling
     The project's Result alias, how errors are converted, what the UI does with them.

### Localisation
     The translation macros and the file format rules.
-->

## Architecture Notes

See doco/about_rendering.md. In one line: the editor mutates a `Document`; any change rebuilds an
`Arc<Scene>`, which the renderer uploads when its generation changes. Undo snapshots the whole
document once the pointer is released.

<!-- The invariants that are expensive to rediscover and easy to break. Which crate must
     stay GUI-free, which module must not import which, where the state machine lives,
     what is driven per frame. -->

## Key Files

| File | Purpose |
|------|---------|
| `justfile` | All build/run commands |
| `code_standard.md` | How code is written here |
| `.claude/skills/soe/SKILL.md` | The environment: folders, gates, where things go |
| `src/shaders/border.wgsl` | All the look: profiles, ornament, metal, shadows |
| `data/borders/*.json` | Sample borders; a test builds every one |
