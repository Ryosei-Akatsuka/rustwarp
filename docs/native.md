# Native desktop editor

The `rustwarp` desktop binary runs TurboWarp's `scratch-vm` in an embedded V8 isolate. The editor uses egui and the stage uses `rw-stage-render` on eframe's wgpu device. The same VM can render into an RGBA buffer for tests without a display or GPU. Native audio uses `rw-native-audio` and CPAL. The Web build uses the browser VM, renderer and audio host. See [architecture.md](architecture.md).

## Status

| Stage | Desktop behavior |
| --- | --- |
| 1. Embedded VM | Loads, runs and saves local `.sb3` projects. Executes TurboWarp-compiled scripts in V8. |
| 2. Stage renderer | Paints the live stage at the editor's stage rectangle, including the pen layer, bitmap and SVG costumes, and say/think bubbles. Native and Web pixel parity still needs verification. |
| 3A. Audio | Scratch sound blocks and Music use the same native mixer and open the default OS output via CPAL. With no usable device, the mixer advances silently on the wall clock so scripts waiting for sounds can finish. |
| 3B. Host | Open and Save As use native file pickers. Smart Save overwrites the associated local file after a successful open or save. Manual restore points are in memory. |
| 4. Extensions | Pen, Music and Makey Makey run locally. Video Sensing uses the system camera. Translate and Text to Speech use the same HTTPS endpoints as the pinned TurboWarp VM. |
| 5. Releases | [Native Release](../.github/workflows/native-release.yml) builds and packages macOS arm64, Linux x86_64 and Windows x86_64. Version tags publish archives and SHA-256 checksums. |
| 6. Desktop editor | Green flag, Stop, stage keyboard and pointer input, and stage monitor controls use the embedded VM. The costume and sound editors write edited assets back to the project. The sound editor records, trims and previews microphone input, then adds the selection as a new WAV sound. |

The default `native-camera` feature uses nokhwa because it provides the same capture interface over AVFoundation, Media Foundation and V4L2, with decoding for camera pixel formats and MJPEG. Video Sensing analyzes 480×360 frames, mirrors the preview in `on` mode, and uses the stage's transparency setting. Turning video off closes capture. Without permission or a usable camera, the reporter returns `-1` and the motion hat stays inactive.

Translate sends block text to `trampoline.turbowarp.org/translate/translate` and caches the last successful text and language pair. Text to Speech sends the voice locale, gender and text to `synthesis-service.scratch.mit.edu/synth`, then plays the decoded response in the native mixer. Both HTTPS requests use the upstream ten-second timeout. If a request fails, Translate returns its input and Text to Speech completes silently. Custom extensions and other hardware extensions are unavailable on desktop.

Loudness and the recorder share the default CPAL input stream. The reporter returns `-1` until the microphone is available. The recorder shows an error when the OS denies access or cannot open an input. CI uses fake devices and HTTP responses. Live permission prompts, hardware capture and the public endpoints still need desktop verification.

## Run and verify

Use the repository's Rust toolchain. On Debian or Ubuntu, install the development packages used by the native matrix.

```sh
sudo apt-get install -y libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev \
  libxrandr-dev libxi-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libvulkan-dev libgl1-mesa-dev libgtk-3-dev libasound2-dev libclang-dev pkg-config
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

- [x] Add desktop providers for camera frames, translation and speech synthesis, and microphone input for the loudness reporter.
- [x] Move and resize monitors, set scalar readout modes and slider ranges from the context menu, change variables with sliders, and scroll and edit list items.
- [x] Save edited bitmap and SVG costumes and edited sound PCM to the project. Preview selected or edited sounds through the native mixer.
- [x] Record, trim, audition and add sounds to the project.
- [ ] Add asset imports and library actions, monitor list import and export, and sprite dragging.
- [ ] Validate the GPU stage and bubble typography against TurboWarp across stage sizes, themes and locales. Bubble fonts depend on the fonts available on the system.
- [ ] Add persistent and automatic restore points, remote project loading and cloud variables.
