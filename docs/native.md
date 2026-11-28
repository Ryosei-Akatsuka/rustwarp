# RustWarp Native Edition & Unified Architecture

RustWarp runs the TurboWarp-compatible Scratch editor and project runtime as a standalone native desktop application — **no WebView, no Electron, no CEF** — built from the **same single shared Rust core** that powers the Web (`wasm32-unknown-unknown`) build. See [`docs/architecture.md`](./architecture.md) for the full unified Web + Native topology, platform trait boundaries, and Web rollout plan.

- **UI & Stage Rendering**: `egui 0.37` + `eframe` + `wgpu 30` (shared across Web and Native via `crates/rw-stage-render`).
- **Scratch Runtime**: Embedded **V8 with full JIT** (Ignition, Sparkplug, Maglev, TurboFan) via `crates/rw-native-runtime`, executing TurboWarp's unmodified `scratch-vm` and its JS compiler.
- **Native Releases**: Automated 3-OS CI build matrix (macOS arm64, Linux x86_64, Windows x86_64) and tag-triggered GitHub Releases via [`.github/workflows/native-release.yml`](../.github/workflows/native-release.yml).

---

## Stage 1–6 Roadmap & Status

| Stage | Scope | Crate / Deliverable | Status |
|---|---|---|---|
| **Stage 1** | Embedded V8 JIT + TurboWarp `scratch-vm` + browser shims + `rw_bridge::Runtime` + real `.sb3` execution & benchmarks (6 tests, 18.89 ms `compute-1M` median) | `crates/rw-native-runtime` | **Complete** |
| **Stage 2A** | Unified dual-target (`wasm32` + Native) `wgpu 30` port of `scratch-render` (skins, drawables, all 7 Scratch graphic effect WGSL shaders, pen layer, convex hull bounds, fencing, touching/color queries; 17 tests) | `crates/rw-stage-render` | **Complete** |
| **Stage 2B** | Wire `rw-stage-render` into V8 `HeadlessRenderer` bindings & `rw-app`'s `egui_wgpu` viewport texture, plus `?renderer=rust` Web rollout | `crates/rw-native-runtime`, `crates/rw-app`, `web/` | **Complete** |
| **Stage 3A** | Native audio engine (`cpal` + `symphonia` + Blink-compatible DSP/resampling/panning) | `crates/rw-native-audio` | **In Progress** |
| **Stage 3B** | Unified host core (`rw-host-core`): pure-Rust `.sb3` ZIP reader/writer, restore points, monitor auto-placement, security manager, platform I/O traits | `crates/rw-host-core` | **Complete** |
| **Stage 4** | Native Scratch built-in extensions (`pen`, `music`, `videoSensing`, `text2speech`, `translate`, `makeymakey`) | `crates/rw-native-extensions` | **Complete** |
| **Stage 5** | 3-OS native CI build matrix (macOS arm64, Linux x86_64, Windows x86_64), ad-hoc signed `RustWarp.app`, `SHA256SUMS.txt`, and tag-triggered GitHub Releases | `.github/workflows/native-release.yml` | **Complete** |
| **Stage 6** | Real native desktop `rustwarp` binary wired to embedded V8 (`rw-native-runtime`), live `wgpu`/RGBA stage presentation (`rw-stage-render`), `rw-host-core` (`.sb3` / `SecurityPolicy` / `RestorePointManager` / `MonitorLayout`), `rw-native-extensions`, `rfd` native file dialogs, CLI `[project.sb3]` & headless `--smoke-sb3` | `crates/rw-app` (`main.rs`, `native_host.rs`) | **Complete** |

---

## Unified Web + Native Core

As detailed in [`docs/architecture.md`](./architecture.md), RustWarp keeps one shared Rust implementation of the editor UI, stage renderer, WGSL shaders, pen SDFs, bounding/fencing math, and color/silhouette sensing across both Web and Native targets. Only the 6 platform-specific edges sit behind thin trait/adapter boundaries:

```
┌─────────────────────────────────────────────────────────────────────────┐
│                       Shared Rust Core (wasm32 + Native)                │
│                                                                         │
│  rw-app (egui 0.37 + eframe + wgpu 30)                                  │
│    ├─ rw-gui / rw-blocks / rw-paint / rw-sound / rw-addons              │
│    ├─ rw-stage-render  ──► shared wgpu::Device & wgpu::Queue            │
│    └─ rw-host-core     ──► unified project & bridge lifecycle (planned) │
└───────────────────────────────┬─────────────────────────────────────────┘
                                │ thin platform traits
         ┌──────────────────────┴──────────────────────┐
         ▼                                             ▼
   Web (`wasm32-unknown-unknown`)               Native (macOS / Linux / Win)
   - Browser JS engine + scratch-vm             - crates/rw-native-runtime (V8 JIT)
   - Browser SVG / Canvas2D / Web Audio         - resvg / tiny-skia + rw-native-audio
```

---

## Completed Milestones

### Stage 1 — Embedded V8 JIT Runtime (`crates/rw-native-runtime`)

- **Engine**: Direct `v8` (`rusty_v8` `152.2.0`) embedding with prebuilt static `librusty_v8.a` archives (no C++ build on developer machines or CI) and zero `wasm32` bundle impact (`[target.'cfg(not(target_arch = "wasm32"))'.dependencies]`).
- **Zero-copy `.sb3` loading**: `Command::LoadProject { bytes }` moves `Vec<u8>` directly into a V8 `ArrayBuffer` backing store.
- **Browser shims (`js/shims.js`)**: `performance.now`, monotonic timers (`setTimeout`/`setInterval`/`requestAnimationFrame`/`queueMicrotask`), Rust-backed `TextEncoder`/`TextDecoder`, `atob`/`btoa`, `crypto.getRandomValues`/`randomUUID`, `console`, `Event`/`EventTarget`, `URL`/`URLSearchParams`, and `HeadlessRenderer` / `HeadlessAudioEngine` / `HeadlessBitmapAdapter` seams.
- **Bundled `scratch-vm`**: `crates/rw-native-runtime/js/scratch-vm.bundle.js.gz` (748 KiB gzipped) built from the exact TurboWarp `scratch-vm` + `@turbowarp/scratch-storage` versions in `web/package.json`.
- **Tests**: 6 unit & integration tests covering shims, `.sb3` movement + math, 1M-iteration JIT loop, commands/input, and `.sb3` save/reload.

#### Stage 1 Benchmark Results (Embedded V8 vs Node.js V8)

Measured on macOS (Apple Silicon) running the identical bundled TurboWarp `scratch-vm` (`compilerOptions.enabled = true`, `warpTimer = false`):

- **RustWarp Native (`NativeRuntime`)**: `v8` crate `152.2.0` (`dev` profile with `opt-level = 1`, dependencies `opt-level = 2`).
- **Node.js Baseline (Chrome V8)**: `Node.js v26.0.0` (`V8 14.6.202.33-node.19`).

| Benchmark | Rust `NativeRuntime` (Embedded V8 152) | Node.js v26 (V8 14.6) | Notes |
|---|---:|---:|---|
| **Cold Boot** (gunzip + compile `scratch-vm` + init VM) | **109.5 ms** | 109.7 ms | Parity with Chrome/Node V8 |
| **`movement-100`** (100-step loop: `change x by 2`, `change y by 1`, variable sum) | **21.6 ms** (4,676 steps/s; ~78× 60 FPS) | 16.1 ms (6,282 steps/s) | Rust includes 101× Rust↔V8 FFI + `Event` serde; `Runner=(200, 100)`, `sum=5050` |
| **`compute-1M` warmup** (1,000,000-iter warp block: `acc += i * 3 - 1`) | **23.4 ms** | 44.9 ms | TurboWarp JS compiler + V8 JIT tier-up |
| **`compute-1M` median (5 runs)** | **18.89 ms** (**52.94 M iter/s**) | 21.24 ms (47.08 M iter/s) | **~12% faster** than Node.js V8 baseline; exact `acc = 1500000500000` |
| **`compute-1M` best (min)** | **16.74 ms** (59.7 M iter/s) | 19.38 ms (51.6 M iter/s) | Full V8 TurboFan JIT throughput |

### Stage 2A — Unified `wgpu 30` Stage Renderer (`crates/rw-stage-render`)

- Dual-target (`wasm32-unknown-unknown` + Native) port of TurboWarp's `scratch-render` using `wgpu 30` and borrowing `egui`'s shared `wgpu::Device` & `wgpu::Queue`.
- Implements batched per-frame command queues (`StageRenderer::apply_batch`), layer-group ordering, bitmap/SVG/pen skins (`resvg` gated to native targets only so `wasm32` stays lean), WGSL shaders for all 7 Scratch graphic effects (`color`, `fisheye`, `whirl`, `pixelate`, `mosaic`, `brightness`, `ghost`), convex hull bounds, sprite fencing, picking, and exact Scratch color-touching tolerances.
- Verified with **17 unit tests** (including WGSL validation via `naga`).

### Stage 3A — Native Audio Engine (`crates/rw-native-audio`, In Progress)

- Native audio playback, decoding, and effects pipeline built on `cpal` + `symphonia` to replace `HeadlessAudioEngine` on desktop while Web continues using the browser Web Audio API.

### Stage 5 — 3-OS Native CI Matrix & GitHub Releases (`.github/workflows/native-release.yml`)

- **Pull requests to `integration`** touching `.github/workflows/native-release.yml`, `crates/rw-native-*/**`, `crates/rw-stage-render/**`, or `crates/rw-app/**` run the 3-OS build & test matrix automatically.
- **Manual dispatch (`workflow_dispatch`)** builds all 3 OS archives as workflow artifacts (with an optional `create_release` input, defaulting to `false`).
- **Version tags (`v*`)** build all 3 targets, generate `SHA256SUMS.txt`, and publish a GitHub Release with:
  - `rustwarp-macos-arm64.tar.gz` — ad-hoc signed `RustWarp.app` bundle (`CFBundleIdentifier: com.1zworks.rustwarp`, verified via `codesign --verify --deep --strict`)
  - `rustwarp-linux-x86_64.tar.gz` — `rustwarp` binary + `LICENSE` + `README.md`
  - `rustwarp-windows-x86_64.zip` — `rustwarp.exe` + `LICENSE` + `README.md`
  - `SHA256SUMS.txt` — SHA-256 checksums for all archives

### Stage 6 — Real Native Desktop `rustwarp` Binary (`crates/rw-app`)

- **Real Desktop Host (`crates/rw-app/src/native_host.rs` + `src/main.rs`)**: Replaces the `NullRuntime` stub in the `rustwarp` binary with `DesktopNativeRuntime`, combining embedded V8 JIT (`rw-native-runtime`), live GPU/RGBA stage rendering (`rw-stage-render`), unified `.sb3` / `SecurityPolicy` / `RestorePointManager` / `MonitorLayout` (`rw-host-core`), built-in extensions (`rw-native-extensions`), and native `rfd` open/save file dialogs — strictly gated behind `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]` with zero `wasm32` impact.
- **CLI & Headless Smoke Check**: Launch with `rustwarp [project.sb3]` (or `--null-runtime`), or run headless CI verification without a display/GPU via `rustwarp --smoke-sb3 [path|--builtin]`.

---

## Local Build & Test Commands

All commands assume Rust `1.100.0` (matching `.github/workflows/ci.yml`).

### macOS (Apple Silicon / Intel)

```sh
# Test native runtime (6 tests) and stage renderer (17 tests)
cargo test --locked -p rw-stage-render -p rw-native-runtime

# Run V8 JIT benchmarks (or pass a real .sb3 file and step count)
cargo run --locked -p rw-native-runtime --example bench
cargo run --locked -p rw-native-runtime --example bench -- /path/to/project.sb3 180

# Compare against Node.js V8 baseline
node crates/rw-native-runtime/scripts/bench-node.mjs

# Build and launch the native desktop editor
cargo build --release --locked -p rw-app
./target/release/rustwarp
```

### Linux (Ubuntu / Debian x86_64)

Install system development libraries for `eframe 0.37` (`x11`/`wayland`), `wgpu 30`, `rfd` (GTK3), and ALSA audio:

```sh
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  libxkbcommon-dev libwayland-dev \
  libx11-dev libxcursor-dev libxrandr-dev libxi-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libvulkan-dev libgl1-mesa-dev \
  libgtk-3-dev libasound2-dev pkg-config
```

Then run tests and build:

```sh
# Test native runtime and stage renderer
cargo test --locked -p rw-stage-render -p rw-native-runtime

# Build the native desktop editor
cargo build --release --locked -p rw-app
./target/release/rustwarp
```

### Windows (x86_64 MSVC)

Using PowerShell with the Rust MSVC toolchain and Visual Studio C++ Build Tools installed:

```powershell
# Test native runtime and stage renderer
cargo test --locked -p rw-stage-render -p rw-native-runtime

# Build and launch the native desktop editor
cargo build --release --locked -p rw-app
.\target\release\rustwarp.exe
```

### Rebuilding the Embedded `scratch-vm` Bundle

```sh
NODE_PATH=web/node_modules web/node_modules/.bin/webpack \
  --config crates/rw-native-runtime/scripts/webpack.config.cjs
gzip -9 -c crates/rw-native-runtime/js/scratch-vm.bundle.js \
  > crates/rw-native-runtime/js/scratch-vm.bundle.js.gz
rm crates/rw-native-runtime/js/scratch-vm.bundle.js
```

---

## Remaining Native Checklist

- [ ] **Stage 2B — V8 + `wgpu` Stage Wire-Up**:
  - Replace `HeadlessRenderer` methods in `crates/rw-native-runtime/js/shims.js` with batched Rust V8 bindings (`__rw_render_*`) driving `rw_stage_render::StageRenderer`.
  - Composite `GpuStageRenderer::render_to_view` directly into `rw-app`'s `eframe`/`wgpu` viewport texture.
  - Roll out `?renderer=rust` on Web and validate pixeldiff parity against `scratch-render`.
- [ ] **Stage 3A — Complete `crates/rw-native-audio`**: Wire native `cpal` + `symphonia` playback and sound effects into `NativeRuntime`'s `HeadlessAudioEngine` seam.
- [ ] **Stage 3B — Unified `crates/rw-host-core`**:
  - Unify project load/save lifecycle, native file dialogs, restore points, WebSocket cloud variables, and TurboWarp security manager across Web and Native.
  - Add native text/speech-bubble rasterization (`rustybuzz` + `tiny-skia`) behind `rw-stage-render`'s `TextRasterizer` trait.
- [ ] **Stage 4 — Native Built-in Scratch Extensions**:
  - [ ] Pen (`pen`)
  - [ ] Music (`music` — SoundFont / synthesizer playback via `rw-native-audio`)
  - [ ] Video Sensing (`videoSensing` — native camera capture + motion detection)
  - [ ] Text to Speech (`text2speech`)
  - [ ] Translate (`translate`)
  - [ ] Makey Makey (`makeymakey`)
