# Native desktop editor

The `rustwarp` desktop binary runs TurboWarp's `scratch-vm` in an embedded V8 isolate. The editor uses egui and the stage uses `rw-stage-render` on eframe's wgpu device. The same VM can render into an RGBA buffer for tests without a display or GPU. Native audio uses `rw-native-audio` and CPAL. The Web build uses the browser VM, renderer and audio host. See [architecture.md](architecture.md).

## Status

| Stage | Desktop behavior |
| --- | --- |
| 1. Embedded VM | Loads, runs and saves local `.sb3` projects. Executes TurboWarp-compiled scripts in V8. |
| 2. Stage renderer | Paints the live stage at the editor's stage rectangle, including the pen layer, bitmap and SVG costumes, and say/think bubbles. Native and Web pixel parity still needs verification. |
| 3A. Audio | Scratch sound blocks and Music use the same native mixer and open the default OS output via CPAL. With no usable device, the mixer advances silently on the wall clock so scripts waiting for sounds can finish. |
| 3B. Host | Open and Save As use native file pickers. Smart Save overwrites the associated local file after a successful open or save. Manual restore points are in memory. |
| 4. Extensions | Pen, Music and Makey Makey run locally. Video Sensing, Translate and Text to Speech load with the fallback behaviors below. |
| 5. Releases | [Native Release](../.github/workflows/native-release.yml) builds and packages macOS arm64, Linux x86_64 and Windows x86_64. Version tags publish archives and SHA-256 checksums. |
| 6. Desktop editor | Green flag, Stop, stage keyboard and pointer input, and stage monitor controls use the embedded VM. The costume and sound editors write edited assets back to the project. Sound editor preview uses the native mixer. |

Video Sensing reports `-1` and its motion hat stays inactive without a camera provider. Translate returns the original text and Text to Speech completes without audio. The editor reports each unavailable provider once per session when its block is used. Custom extensions and hardware extensions outside the six listed above are unavailable.

## Run and verify

Use the repository's Rust toolchain. On Debian or Ubuntu, install the development packages used by the native matrix.

```sh
sudo apt-get install -y libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev \
  libxrandr-dev libxi-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libvulkan-dev libgl1-mesa-dev libgtk-3-dev libasound2-dev pkg-config
```

```sh
cargo run --locked -p rw-app -- /path/to/project.sb3
CARGO_BUILD_JOBS=1 cargo test --locked -p rw-native-runtime
CARGO_BUILD_JOBS=1 cargo test --locked -p rw-app
CARGO_BUILD_JOBS=1 cargo run --locked -p rw-app -- --smoke-sb3 --builtin
```

The built-in smoke project runs green-flag scripts, draws with pen, displays a speech bubble and a variable monitor, requests a bitmap thumbnail and sound editor PCM, mixes a tone, stops and serializes the project. Pass an `.sb3` path in place of `--builtin` to exercise a local project. The default smoke mode uses offline audio with deterministic mixer output. Add `--audio-output` to try the same CPAL stream and silent fallback used by the desktop window. The report shows which backend opened.

Native integration tests check talk bubble pixels, monitor values and layout, stage texture, file association, and extension fallback behavior. The headless tests also exercise the editor's monitor commands, trimmed sound previews through the offline mixer, and costume and sound writeback to a saved `.sb3`. Checking the file picker, the window's GPU composition and device output requires a desktop session.

To rebuild the embedded VM bundle, install the Web workspace's pinned dependencies first.

```sh
NODE_PATH=web/node_modules web/node_modules/.bin/webpack \
  --config crates/rw-native-runtime/scripts/webpack.config.cjs
gzip -9 -c crates/rw-native-runtime/js/scratch-vm.bundle.js \
  > crates/rw-native-runtime/js/scratch-vm.bundle.js.gz
```

## Remaining native checklist

- [ ] Add desktop providers for camera frames, translation and speech synthesis, and microphone input for the loudness reporter.
- [x] Move and resize monitors, set scalar readout modes and slider ranges from the context menu, change variables with sliders, and scroll and edit list items.
- [x] Save edited bitmap and SVG costumes and edited sound PCM to the project. Preview selected or edited sounds through the native mixer.
- [ ] Add sound recording, asset imports and library actions, monitor list import and export, and sprite dragging.
- [ ] Validate the GPU stage and bubble typography against TurboWarp across stage sizes, themes and locales. Bubble fonts depend on the fonts available on the system.

## Stage and bubble parity

`tools/native-parity` renders a fixed set of fixture projects twice: with TurboWarp's own
`scratch-render` (the Reference TurboWarp build in headless Chromium) and with the native path
(`GpuStageRenderer` on a wgpu adapter, plus `StageRenderer::render_to_rgba8` as a second
backend). Both sides capture after the same number of VM ticks, with no animation frames in
between, at 480×360 and 960×720.

The comparison reuses the `>16/255` metric from `tools/verify/region_diff.mjs` and ratchets a
per-fixture ceiling from the first measurement (measured + 0.25 percentage points, only ever
tightening). The job is `.github/workflows/native-stage-parity.yml`; it runs on pushes and pull
requests that touch `crates/rw-stage-render`, `crates/rw-native-runtime` or `tools/native-parity`.
The markdown table with `>16/255`, `>64/255`, MAE and RMSE per fixture and size is rendered into
the run's step summary, and the PNGs (reference, RustWarp, side-by-side, heatmap) are uploaded as
the `native-stage-parity` artifact.

Fixtures cover bitmap and vector costumes, the three rotation styles, scale, rotation, layering,
the seven graphic effects, ghost, pen lines/stamps/clear, say and think bubbles (short, wrapping,
empty and CJK text) and a visible monitor (monitors are not part of the stage canvas).

Locally, only fixture generation is expected to work without the toolchain and `node_modules`:

```sh
node tools/native-parity/run_parity.mjs --fixtures-only --out=/tmp/native-parity
```

Capture runs need Playwright from `tools/pixeldiff`, the Reference build, and a built
`stage_parity` example.
- [ ] Add persistent and automatic restore points, remote project loading and cloud variables.
