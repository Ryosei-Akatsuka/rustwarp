# RustWarp Pure Native Edition

RustWarp's Pure Native Edition runs the full TurboWarp editor and project runtime as a standalone native executable — **no WebView, no Electron, no CEF**. The UI renders natively via `egui` + `eframe` + `wgpu`, and Scratch/TurboWarp project logic runs inside **embedded V8 with full JIT** (Sparkplug, Maglev, and TurboFan) executing TurboWarp's unmodified `scratch-vm` and its JS compiler.

---

## Stage 1–5 Roadmap & Status

| Stage | Scope | Crate / Deliverable | Status |
|---|---|---|---|
| **Stage 1** | Embedded V8 JIT + TurboWarp `scratch-vm` + browser shims + `rw_bridge::Runtime` + real `.sb3` execution & benchmarks | `crates/rw-native-runtime` | **Complete** |
| **Stage 2** | Native `wgpu` port of `scratch-render` (skins, drawables, Scratch graphic effects, pen layer, silhouette/touching/color queries) | `crates/rw-stage-render` | Planned |
| **Stage 3** | Native SVG/bitmap skin rasterization (`resvg` / `tiny-skia` / `rustybuzz` / `libjpeg-turbo`) & Audio engine (`cpal` / `symphonia` with Blink-compatible resampling & panning) | `crates/rw-stage-render`, `crates/rw-audio` | Planned |
| **Stage 4** | Native replacement for `web/` host glue (file dialogs, restore points, native WebSocket cloud variables, security manager) & 6 built-in Scratch extensions | `crates/rw-native-runtime`, `crates/rw-app` | Planned |
| **Stage 5** | 3-OS release pipeline (macOS arm64/x64, Linux x64/arm64, Windows x64) in GitHub Actions | `.github/workflows/` | Planned |

---

## Architecture

### Stage 1 (Implemented)

```
┌──────────────────────────────────────────────────────────────────────┐
│ RustWarp Native Process                                              │
│                                                                      │
│  rw-gui / rw-blocks / tests / CLI                                    │
│        │  rw_core::Command / Vec<rw_core::Event>                     │
│        ▼                                                             │
│  crates/rw-native-runtime (NativeRuntime: impl rw_bridge::Runtime)   │
│  ├── v8_platform.rs : Process-wide V8 default platform (JIT enabled) │
│  ├── isolate.rs     : v8::OwnedIsolate + zero-copy ArrayBuffer load  │
│  │                    + Rust callbacks (__rw_now_ms, __rw_emit,      │
│  │                      UTF-8, Base64, PRNG, timer hooks, console)   │
│  ├── timers.rs      : Monotonic setTimeout/setInterval/rAF queue     │
│  ├── sb3.rs         : Pure-Rust ZIP (.sb3) builder & disk loader     │
│  └── Embedded V8 Isolate                                             │
│      ├── js/shims.js              (Web globals + headless stubs)     │
│      ├── js/scratch-vm.bundle.js.gz (TurboWarp scratch-vm + storage) │
│      └── js/host.js               (Command dispatch & Event bridge)  │
└──────────────────────────────────────────────────────────────────────┘
```

### Target Full Native Stack (Stages 2–5)

```
┌──────────────────────────────────────────────────────────────────────┐
│ Single Native Binary (no WebView / Electron / CEF)                   │
│                                                                      │
│  eframe + egui + wgpu (UI & shared GPU device)                       │
│    ├── rw-gui / rw-blocks / rw-paint / rw-sound / rw-addons          │
│    ├── rw-stage-render (Stage 2: wgpu Scratch renderer, shared GPU)  │
│    ├── rw-audio        (Stage 3: cpal + symphonia + Blink DSP)       │
│    └── rw-native-runtime (Stage 1: V8 JIT + TurboWarp scratch-vm)    │
│          └── Native FFI bindings replacing HeadlessRenderer / Audio  │
└──────────────────────────────────────────────────────────────────────┘
```

---

## Stage 1 Details (`crates/rw-native-runtime`)

### Engine Choice: `v8` (`rusty_v8` 152.2.0)

We embed V8 directly via the `v8` crate (`152.2.0`) rather than QuickJS (no JIT) or `deno_core` (adds Tokio + 150+ crates):

- **Full V8 JIT enabled**: TurboWarp's JS compiler compiles Scratch scripts into JavaScript functions at runtime; V8 tiers them up through Ignition → Sparkplug → Maglev → TurboFan.
- **Prebuilt static archives**: `v8` automatically downloads prebuilt `librusty_v8.a` binaries for macOS (arm64/x86_64), Linux (x86_64/arm64), and Windows (x86_64) — **no from-source C++ V8 build** on developer machines or CI.
- **Zero `wasm32` impact**: `v8` is gated behind `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]` and `rw-app` does not depend on `rw-native-runtime` on `wasm32-unknown-unknown`, keeping the web `.wasm` bundle completely untouched.
- **Zero-copy `.sb3` ingestion**: `Command::LoadProject { bytes }` transfers `Vec<u8>` directly into a V8 `ArrayBuffer` backing store (`v8::ArrayBuffer::new_backing_store_from_vec`) with no JSON array serialization.

### Browser Shims (`js/shims.js`)

Minimal globals required by TurboWarp's `scratch-vm` and `@turbowarp/scratch-storage`:

- `performance.now()` (Rust `Instant`-backed monotonic clock)
- `setTimeout` / `clearTimeout` / `setInterval` / `clearInterval` / `requestAnimationFrame` / `cancelAnimationFrame` / `queueMicrotask`
- `TextEncoder` / `TextDecoder` (Rust UTF-8 backed)
- `atob` / `btoa` (Rust `base64` backed)
- `crypto.getRandomValues` / `crypto.randomUUID` (Rust PRNG backed)
- `console` (routed to Rust `log` crate)
- `Event` / `CustomEvent` / `EventTarget`
- `URL` / `URLSearchParams`
- Minimal `window` / `self` / `navigator` / `location` / `document` stubs
- `HeadlessRenderer`, `HeadlessAudioEngine`, and `HeadlessBitmapAdapter` stubs (the exact FFI seam for Stages 2 & 3)

### `scratch-vm` Bundle (`js/scratch-vm.bundle.js.gz`)

- Built from the exact TurboWarp `scratch-vm` + `@turbowarp/scratch-storage` versions pinned in `web/package.json`.
- Stored compressed as `crates/rw-native-runtime/js/scratch-vm.bundle.js.gz` (**748 KiB** gzipped; 1.74 MiB uncompressed) and decompressed once per isolate via `flate2`.
- Reproducible bundler scripts live in `crates/rw-native-runtime/scripts/`:
  ```sh
  NODE_PATH=web/node_modules web/node_modules/.bin/webpack \
    --config crates/rw-native-runtime/scripts/webpack.config.cjs
  gzip -9 -c crates/rw-native-runtime/js/scratch-vm.bundle.js \
    > crates/rw-native-runtime/js/scratch-vm.bundle.js.gz
  rm crates/rw-native-runtime/js/scratch-vm.bundle.js
  ```

### `rw_bridge::Runtime` Parity

`NativeRuntime` implements `rw_bridge::Runtime`:

- `send(&mut self, cmd: Command)` handles `GreenFlag`, `StopAll`, `LoadProject`, `SaveProject`, `SetEditingTarget`, `SetTurboMode`, `SetFramerate`, `SetInterpolation`, `SetHighQualityPen`, `SetStageSize`, `GetToolbox`, and `Command::Raw` (`renameSprite`, `postSpriteInfo`, `setTargetPosition`, `keyDown`, `keyUp`, `postIOData`, `setCompilerOptions`, `setRuntimeOptions`, `setVariableValue`, `precompile`).
- `poll(&mut self) -> Vec<Event>` pumps V8 microtasks + due timers and drains `rw_core::Event` items (`ProjectLoaded`, `TargetsUpdate`, `RunningChanged`, `MonitorsUpdate`, `WorkspaceUpdate`, `ToolboxUpdate`, `TurboModeChanged`, `FramerateChanged`, `StageSizeChanged`, `RuntimeOptionsChanged`, `CompilerOptionsChanged`, `ProjectChanged`, `ProjectSaved`, `CompileError`, etc.).

---

## Stage 1 Benchmark Results (Embedded V8 vs Node.js V8)

Measured on macOS (Apple Silicon) running the **identical** bundled TurboWarp `scratch-vm` (`compilerOptions.enabled = true`, `warpTimer = false`):

- **RustWarp Native (`NativeRuntime`)**: `v8` crate `152.2.0` (`dev` profile with `opt-level = 1`, dependencies `opt-level = 2`).
- **Node.js Baseline (Chrome V8)**: `Node.js v26.0.0` (`V8 14.6.202.33-node.19`).

| Benchmark | Rust `NativeRuntime` (Embedded V8 152) | Node.js v26 (V8 14.6) | Notes |
|---|---:|---:|---|
| **Cold Boot** (gunzip + compile `scratch-vm` + init VM) | **109.5 ms** | 109.7 ms | Parity with Chrome/Node V8 |
| **`movement-100`** (100-step loop: `change x by 2`, `change y by 1`, variable sum) | **21.6 ms** (4,676 steps/s; ~78× 60 FPS) | 16.1 ms (6,282 steps/s) | Rust includes 101× Rust↔V8 FFI + `Event` serde; `Runner=(200, 100)`, `sum=5050` |
| **`compute-1M` warmup** (1,000,000-iter warp block: `acc += i * 3 - 1`) | **23.4 ms** | 44.9 ms | TurboWarp JS compiler + V8 JIT tier-up |
| **`compute-1M` median (5 runs)** | **18.89 ms** (**52.94 M iter/s**) | 21.24 ms (47.08 M iter/s) | **~12% faster** than Node.js V8 baseline; exact `acc = 1500000500000` |
| **`compute-1M` best (min)** | **16.74 ms** (59.7 M iter/s) | 19.38 ms (51.6 M iter/s) | Full V8 TurboFan JIT throughput |

### Reproducing Benchmarks & Running Real `.sb3` Files

```sh
# Unit + integration tests (6 tests: shims, movement+math .sb3, 1M JIT loop, commands/input, .sb3 save/reload)
CARGO_BUILD_JOBS=1 cargo test -p rw-native-runtime

# Built-in benchmarks (embedded V8)
CARGO_BUILD_JOBS=1 cargo run -p rw-native-runtime --example bench

# Run any real .sb3 project from disk for N steps (default 180)
CARGO_BUILD_JOBS=1 cargo run -p rw-native-runtime --example bench -- /path/to/project.sb3 180

# Node.js V8 baseline comparison
node crates/rw-native-runtime/scripts/bench-node.mjs
```

---

## Next Steps: Stage 2 (`crates/rw-stage-render`)

1. Replace `HeadlessRenderer` methods in `js/shims.js` with synchronous/batched Rust V8 bindings (`__rw_render_*`) writing into a native `StageRenderer` backed by `wgpu`.
2. Port `scratch-render`'s drawable/skin table, layer-group ordering, transformation matrices, and WGSL fragment shaders for all 7 Scratch graphic effects (`color`, `fisheye`, `whirl`, `pixelate`, `mosaic`, `brightness`, `ghost`).
3. Implement GPU/CPU silhouette rasterization for `isTouchingDrawables`, `isTouchingColor`, `colorTouchingColor`, `getTightBoundingBox`, and `pick`.
4. Composite the stage render target directly into `rw-app`'s `eframe`/`wgpu` viewport texture via `egui_wgpu::Callback` — eliminating the DOM `<canvas>` layer entirely.
