# Native desktop editor

The `rustwarp` desktop binary runs TurboWarp's `scratch-vm` in an embedded V8 isolate. The editor uses egui and the stage uses `rw-stage-render` on eframe's wgpu device. The same VM can render into an RGBA buffer for tests without a display or GPU. Native audio uses `rw-native-audio` and CPAL. The Web build uses the browser VM, renderer and audio host. See [architecture.md](architecture.md).

## Status

| Stage | Desktop behavior |
| --- | --- |
| 1. Embedded VM | Loads, runs and saves local `.sb3` projects. Executes TurboWarp-compiled scripts in V8. |
| 2. Stage renderer | Paints the live stage at the editor's stage rectangle, including the pen layer, bitmap and SVG costumes, and say/think bubbles. Native and Web pixel parity still needs verification. |
| 3A. Audio | Scratch sound blocks and Music use the same native mixer and open the default OS output via CPAL. With no usable device, the mixer advances silently on the wall clock so scripts waiting for sounds can finish. |
| 3B. Host | Open and Save As use native file pickers. Smart Save overwrites the associated local file after a successful open or save. Restore points are automatic, persistent and stored in the OS application-data directory. |
| 4. Extensions | Pen, Music and Makey Makey run locally. Video Sensing uses the system camera. Translate and Text to Speech use the same HTTPS endpoints as the pinned TurboWarp VM. |
| 5. Releases | [Native Release](../.github/workflows/native-release.yml) builds and packages macOS arm64, Linux x86_64 and Windows x86_64. Version tags publish archives and SHA-256 checksums. |
| 6. Desktop editor | Green flag, Stop, stage keyboard and pointer input, and stage monitor controls use the embedded VM. The costume and sound editors write edited assets back to the project. The sound editor records, trims and previews microphone input, then adds the selection as a new WAV sound. |

The default `native-camera` feature uses nokhwa because it provides the same capture interface over AVFoundation, Media Foundation and V4L2, with decoding for camera pixel formats and MJPEG. Video Sensing analyzes 480×360 frames, mirrors the preview in `on` mode, and uses the stage's transparency setting. Turning video off closes capture. Without permission or a usable camera, the reporter returns `-1` and the motion hat stays inactive.

Translate sends block text to `trampoline.turbowarp.org/translate/translate` and caches the last successful text and language pair. Text to Speech sends the voice locale, gender and text to `synthesis-service.scratch.mit.edu/synth`, then plays the decoded response in the native mixer. Both HTTPS requests use the upstream ten-second timeout. If a request fails, Translate returns its input and Text to Speech completes silently. Custom extensions and other hardware extensions are unavailable on desktop.

Loudness and the recorder share the default CPAL input stream. The reporter returns `-1` until the microphone is available. The recorder shows an error when the OS denies access or cannot open an input. CI uses fake devices and HTTP responses. Live permission prompts, hardware capture and the public endpoints still need desktop verification.

## Asset imports, libraries and stage dragging

The desktop build performs the same conversions as TurboWarp's browser code without a DOM.

- **Uploads** (`crates/rw-app/src/native_assets.rs`). Sprite, costume, backdrop and sound uploads use native file pickers; the same conversions run for OS drag-and-drop (`web/asset-actions.js` `dropFiles`). Bitmaps are decoded and rescaled with `@turbowarp/scratch-svg-renderer`'s `BitmapAdapter` rules (images at most the 480×360 stage are doubled; larger ones are capped at twice the stage while preserving the aspect ratio) and re-encoded as PNG at `bitmapResolution` 2. Animated GIFs become one costume per frame with disposal-method compositing. SVG uploads go through a port of `scratch-svg-renderer`'s `fixup-svg-string.js` plus the sanitising rules (`script`, `foreignObject`, `on*` handlers and `javascript:` URLs are removed) while TurboWarp's `<!--rotationCenter:x:y-->` metadata comment is preserved. The `better-img-uploads` HD upload wraps the bitmap in a stage-sized SVG. WAV and MP3 bytes are stored untouched; other formats (`ogg`, `flac`, `m4a`, …) are decoded and re-encoded as 16-bit PCM WAV, which is what `lib/tw-convert-audio-wav.js` does in the browser. `.sprite3`/`.sprite2`/`.sprite` archives are passed to `scratch-vm`'s sprite loader; images dropped on the sprite list become a new sprite with the uploaded costume.
- **Libraries** (`crates/rw-app/src/native_library.rs`). Library entries only carry an `md5ext`, so the desktop fetches the asset from `cdn.assets.scratch.mit.edu` (the host `lib/storage.js` registers as the official store) through a content-addressed disk cache and a small background prefetch queue, then caches the bytes in the VM's `ScratchStorage` before posting `addCostumeFromLibrary` / `addBackdrop` / `addSound` / `addSprite`. Sprites wait for all their costume and sound assets. Hovering a library sound decodes it and plays it through the native mixer. The same disk cache backs an egui bytes loader, so library thumbnails keep working offline after they have been viewed once.
- **List monitors** (`crates/rw-app/src/native_monitors/`). A list monitor's context menu offers import and export (`containers/monitor.jsx`): import reads `.csv`, `.tsv` or `.txt` with Papa-compatible quoted fields and, for multi-column files, asks which column to use; export writes the values joined with CRLF to `<list>.txt`.
- **Stage dragging** (`crates/rw-app/src/native_stage_input.rs`). `containers/stage.jsx`'s state machine: the sprite under the pointer is picked with `renderer.pick`, the drag starts after 400 ms or a 3 px move, the sprite is brought to the front and follows the pointer, and blocks cannot move it until release. In the player (`?player`, `?embed`, fullscreen) only sprites with the draggable flag move, matching `useEditorDragStyle`. `wasDragged` is forwarded so a drag does not also fire click hats.

Sound recording lives in `crates/rw-app/src/native_media/` (recorded through the shared CPAL input stream) and is covered by the section above.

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

## Restore points, remote projects and cloud variables

Restore points are stored under the OS application-data directory that eframe uses (Linux
`~/.local/share/rustwarp` or `$XDG_DATA_HOME/rustwarp`, macOS `~/Library/Application Support/RustWarp`,
Windows `%APPDATA%\RustWarp\data`), in a `restore-points/` subdirectory:

```
restore-points/metadata.json
restore-points/archives/<id>.sb3
restore-points/thumbnails/<id>.png
```

`metadata.json` is the `rw-host-core` `RestorePointManager` state, so the same retention algorithm as
`tw-restore-point-api.js` applies: automatic points are capped at 24 total, 12 per project title and four per
hourly subgroup, while manual points are never deleted automatically. The default interval is five minutes;
choosing another interval (or "never") is persisted in `settings.json`. `RUSTWARP_APP_DATA_DIR` overrides the
application-data directory for portable installs and tests.

The command line accepts a local `.sb3` path, a Scratch project id/`#id` (with optional `?token=…`) or a project
URL:

```sh
cargo run --locked -p rw-app -- 12345
cargo run --locked -p rw-app -- https://turbowarp.org/12345
cargo run --locked -p rw-app -- '#12345?token=abcdef'
```

Project metadata (title, author, instructions, credits, `project_token`) is fetched from the TurboWarp
trampoline hosts, the project from `projects.scratch.mit.edu/<id>` and every referenced costume/sound from
`assets.scratch.mit.edu/internalapi/asset/<md5ext>/get/`; a bare `project.json` response is packed into an
in-memory `.sb3` before loading. Unshared (HTTP 400/404) and legal (HTTP 451) responses use the existing
`ProjectLoadErrorKind::Unshared` / `Legal` dialogs and messages from
`tw-project-meta-fetcher-hoc.jsx`.

Cloud variables use TurboWarp's cloud data protocol over native WebSocket/TLS (`wss://clouddata.turbowarp.org`
for projects loaded by id). The embedded VM's cloud provider forwards `create`/`set`/`rename`/`delete` requests
through `Event::CloudSend`; the Rust worker keeps a single connection, throttles sends to one every 50 ms,
reconnects with `(2^min(attempts,5)-1)` seconds of jittered backoff and forwards server `set` messages through
`postIOData('cloud', …)`. Close code 4002 disconnects and opens the must-change username modal; 4003/4004 stop
without reconnecting. Usernames are limited to 20 characters of `[A-Za-z0-9_-]`, `player####` names are
anonymized to `player`, and the choice is persisted in `settings.json`. `tw.toggleCloudVariables`,
`tw.setUsername`, `tw.resetUsername` and `tw.changeUsername` are handled natively.

## Remaining native checklist

- [x] Add desktop providers for camera frames, translation and speech synthesis, and microphone input for the loudness reporter.
- [x] Move and resize monitors, set scalar readout modes and slider ranges from the context menu, change variables with sliders, and scroll and edit list items.
- [x] Save edited bitmap and SVG costumes and edited sound PCM to the project. Preview selected or edited sounds through the native mixer.
- [x] Record, trim, audition and add sounds to the project.
- [x] Add asset imports (file pickers and OS drops), costume/sound/sprite/backdrop library actions with a disk cache and sound hover preview, monitor list import and export, and sprite dragging on the stage.
- [ ] Validate the GPU stage and bubble typography against TurboWarp across stage sizes, themes and locales. Bubble fonts depend on the fonts available on the system.
- [x] Add persistent and automatic restore points, remote project loading and cloud variables.
  - Restore points use TurboWarp's 5 minute default (configurable, 0 disables), automatic-only retention (24 total, 12 per project title, four per hourly subgroup) and manual points that are never deleted automatically. Metadata, `.sb3` archives and PNG thumbnails live in the OS application-data directory; List, Load, Delete, Delete All, Export and thumbnails work in the existing dialog.
  - Remote loading accepts `#123`, `123`, `#123?token=…`, `scratch.mit.edu/projects/123`, `turbowarp.org/123` and direct `.sb3`/`project.json` URLs on the command line (`rustwarp <id or URL>`). Metadata comes from the TurboWarp trampoline, the project from `projects.scratch.mit.edu` and assets from `assets.scratch.mit.edu`. TurboWarp Desktop has no "Load from URL" menu item, so the native File menu keeps `Load from your computer`; `Command::LoadProjectUrl`/`LoadProjectId` and the `tw.loadProjectURL`/`tw.loadProjectId` raw methods are wired for future UI.
  - Cloud variables connect to `wss://clouddata.turbowarp.org` when a project with an id contains cloud data and cloud variables are enabled. The username rules, 50 ms send throttle, exponential reconnect jitter, close-code handling (4002 opens the change-username modal) and `set` message forwarding match `web/cloud-provider.js`. Local projects have no server project id, so they do not connect, matching the web build; the desktop app also does not implement TurboWarp Desktop's cross-window `BroadcastChannel` mode. A custom server can be set with `cloudHost` in `<app data>/settings.json`.
