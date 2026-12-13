# justfile
# Border Line task runner.
#
# `just` is the only task runner; there is no make. Anything you would otherwise type twice
# belongs here, and anything longer than about ten lines belongs in scripts/ with a one-line
# recipe pointing at it, so CI can call the script directly and the logic stays testable.
#
# Comment style, because `just --list` only shows the LAST comment line above a recipe:
#   - prose block first (the why, the gotchas, example invocations)
#   - blank line
#   - ONE summary line, directly above the recipe
# A recipe with no summary line is a recipe nobody else can use.

set shell := ["bash", "-cu"]
set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

# The project's python. Every python recipe goes through the venv explicitly, so system and
# --user packages are never touched. Created by `just setup`.
PYTHON := ".venv/bin/python3"

# List every recipe (this is what you get for a bare `just`).
default:
    @just --list

# -------------------------------------------------------
# setup

# Every tool the project needs is installed here. Never install ad-hoc: a machine set up by
# following this recipe must end up able to build. Uncomment the lines as the project grows
# into them.

# First-time setup on a fresh clone or a new machine.
setup:
    rustup toolchain install                      # honours rust-toolchain.toml
    cargo install --locked cargo-nextest
    python3 -m venv .venv
    {{PYTHON}} -m pip install --upgrade pip
    {{PYTHON}} -m pip install -r scripts/requirements.txt
    # Dump folder for script/util byproducts. Gitignored; recipes assume it exists.
    mkdir -p .output
    # rustup target add wasm32-unknown-unknown
    # cargo install wasm-pack
    # No LFS here (see .gitattributes); this is the line to bring back if it returns.
    # git lfs install --local && git lfs pull
    # npm --prefix web/website install --no-audit --no-fund
    # sudo apt-get install -y jq ffmpeg libvips-tools
    # rfd's GTK file dialogs need the GTK 3 headers to build (CI installs the same).
    # sudo apt-get install -y libgtk-3-dev


# Open the projects page on GitHub, because it a pain to nav github sometimes.
github:
    #!/usr/bin/env bash
    set -euo pipefail
    remote=$(git remote get-url origin 2>/dev/null) || { echo "no 'origin' remote here"; exit 1; }
    # git@host:owner/repo.git, ssh://git@host/owner/repo and https://host/owner/repo.git
    # all end up as https://host/owner/repo.
    url=$(sed -E -e 's#^ssh://git@#https://#' -e 's#^git@([^:]+):#https://\1/#' -e 's#\.git$##' <<<"$remote")
    echo "$url"
    for opener in xdg-open open; do
        command -v "$opener" >/dev/null || continue
        "$opener" "$url" >/dev/null 2>&1 &
        exit 0
    done
    echo "no xdg-open or open on this machine - the address is above"


# -------------------------------------------------------
# build

# Debug build.
build:
    clear; cargo build

# Type-check without producing a binary.
check:
    clear; cargo check

# Optimised build.
build-release:
    clear; cargo build --release

# Build and run. Args pass through: just run --help
run *ARGS:
    cargo run --bin border_line -- {{ARGS}}

# Build and run, optimised.
run-release *ARGS:
    cargo run --release --bin border_line -- {{ARGS}}

# Open the editor on a border document; the samples live in data/borders/.
# Example: just edit data/borders/picture_frame.json

# Open the editor on a document (optimised build).
edit DOC="data/borders/s1_panel.json":
    cargo run --release --bin border_line -- {{DOC}}

# Same renderer as the editor's Export, without a window. Options: --scale N, --transparent,
# --size WxH (fit first: rails and frames get longer, nothing scales).
# Example: just render data/borders/s1_panel.json .output/s1.png --scale 2 --size 900x150

# Render a border document straight to PNG, no window.
render DOC OUT *ARGS:
    cargo run --release --bin border_line -- render {{DOC}} {{OUT}} {{ARGS}}

# Render every sample in data/borders/ to .output/samples/ at 2x, to eyeball shader changes.
render-samples:
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p .output/samples
    cargo build --release --bin border_line
    for doc in data/borders/*.json; do
        ./target/release/border_line render "$doc" ".output/samples/$(basename "${doc%.json}").png" --scale 2
    done

# The README's pictures. editor.png is a hand-taken screenshot and is not touched here.
# Needs ImageMagick (convert) for the close-up crop.

# Re-render the sample images the README shows, into doco/images/.
readme-images:
    #!/usr/bin/env bash
    set -euo pipefail
    command -v convert >/dev/null || { echo "readme-images needs ImageMagick (convert)"; exit 1; }
    cargo build --release --bin border_line
    bin=./target/release/border_line
    for name in s1_panel picture_frame showcase; do
        "$bin" render "data/borders/$name.json" "doco/images/$name.png" --scale 1
    done
    "$bin" render data/borders/s1_panel.json .output/s1_3x.png --scale 3
    convert .output/s1_3x.png -crop 900x450+0+0 +repage doco/images/s1_detail.png
    # The fitting demo: one frame at three sizes, side by side.
    "$bin" render data/borders/picture_frame.json .output/fit_a.png --size 300x260
    "$bin" render data/borders/picture_frame.json .output/fit_b.png --size 420x420
    "$bin" render data/borders/picture_frame.json .output/fit_c.png --size 760x300
    convert .output/fit_a.png .output/fit_b.png .output/fit_c.png -bordercolor '#1c1714' -border 10 \
        -background '#1c1714' -gravity center +append doco/images/fit_sizes.png

# -------------------------------------------------------
# test

# Run the unit tests.
test:
    clear; cargo test

# Run the unit tests through nextest (faster, better output).
nextest:
    clear; cargo nextest run

# By convention `_dev` is a chunk of code kept around to poke at something under
# development. Warnings are muted so the output is just what the test printed.

# Run the _dev scratch test with output.
[unix]
dev:
    RUSTFLAGS="-A warnings" cargo test _dev -- --nocapture --ignored

# Run the _dev scratch test with output.
[windows]
dev:
    $env:RUSTFLAGS="-A warnings"; cargo test _dev -- --nocapture --ignored

# -------------------------------------------------------
# vet
#
# THE gate. There is only one. `vet` passing means good to go, so every check the project
# has lives in this list. No fast tier, no full tier: a second tier just means the first one
# stops meaning anything.
#
# The order reads: cheap static checks, the build, the tests, the smell scan, then the report
# on the last CI run. check-last-ci stays LAST because the earlier recipes clear the screen.
#
# CI runs this identical command. If vet and CI ever check different things the dev box stops
# being trustworthy, so a new check goes here, never straight into the workflow.
#
# A check the project grows later (vet-wasm, an asset-manifest check, whatever it is) gets
# added to the dependency list below, before check-last-ci. Nowhere else.

# THE gate. Everything the project checks. Must pass before anything is pushed.
vet: vet-editor vet-chars vet-scripts build vet-lib test vet-doc find-new-smells check-last-ci
    @just banner "vet passed" green

# Without this a long vet can pass against a stale working tree while the real edit sits in
# an unsaved editor buffer.

# Fail if VS Code is holding unsaved buffers.
vet-editor:
    bash scripts/vet_editor.sh

# Scan tracked rs/py/sh for AI-ism non-ASCII punctuation. Args override the extension list.
vet-chars *EXTS:
    bash scripts/vet_chars.sh {{EXTS}}

# Parse-check the justfile and every .sh / .py under scripts/.
vet-scripts:
    bash scripts/vet_scripts.sh

# Doc tests are real tests and rustdoc is a real compiler: this catches examples that stopped
# compiling and intra-doc links that stopped resolving. Neither shows up in `cargo test`.

# Run the doc tests and build the docs.
vet-doc:
    cargo test --doc
    cargo doc --workspace --no-deps

# The library must build with no GUI stack, as a git dependency with default-features = false
# gets it. Catches an egui or eframe use that slipped outside the editor modules.

# Build the library alone, without the editor feature.
vet-lib:
    cargo build --lib --no-default-features

# Does the wasm target still build? Uncomment it in `vet` once a wasm target exists.
vet-wasm:
    cargo build --target wasm32-unknown-unknown

# Scan every .rs for in-house smells: unwrap in production, stray printing, sentinel uuids,
# AI comment bloat. Project-specific smells are added in the script.

# Full in-house code smell sweep over the whole tree.
find-smells:
    {{PYTHON}} scripts/check_for_shit_code.py

# Same scan, scoped to files with pending git changes (staged, unstaged and new untracked),
# so you clean up what you are working on rather than the whole repo. This is the one in
# `vet`; the full sweep is a deliberate act.

# Code smell sweep over files with pending git changes only.
find-new-smells:
    {{PYTHON}} scripts/check_for_shit_code.py --git-pending

# Print the result of the last CI run. Skips quietly if .upstash.env is absent.
check-last-ci:
    bash scripts/git/check_ci.sh

# -------------------------------------------------------
# docs

# Build the API docs.
doco:
    clear; cargo doc --workspace --no-deps

# Build the API docs and open them.
open-doco:
    clear; cargo doc --workspace --no-deps --open



# -------------------------------------------------------
# helpers

# Body lives in scripts/_lib.sh so scripts can call it too. Colors: red, orange, green, blue.

# Print a centred, coloured banner.
banner message color="orange":
    bash scripts/banner.sh "{{message}}" "{{color}}"

# List open issues assigned to you. Args pass through: just issues --label bug
issues *ARGS:
    gh issue list --assignee "@me" --limit 100 {{ARGS}}

# Wipe the derived-output folders. Never touches anything git tracks.
clean:
    cargo clean
    rm -rf .output/* deploy .website
    rm -rf utils/*/target
    mkdir -p .output
