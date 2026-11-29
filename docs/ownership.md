# Ownership

RustWarp is split into crates and directories with clear owners. A task may edit only the paths it owns; anything
else needs the smallest additive, backward-compatible change and a note in the task report.

## Crate and path map

| Path | Role | Upstream reference |
|---|---|---|
| `crates/rw-core` | Shared state (`AppState`), `Command` (UI → runtime) and `Event` (runtime → UI). No UI dependencies. | scratch-gui reducers, `containers/gui.jsx` |
| `crates/rw-bridge` | `Runtime` trait; `WebRuntime` talks to `window.rustwarpHost`; `NullRuntime` for tests. | scratch-gui `src/lib/vm-*`, `lib/project-saver-hoc.jsx` |
| `crates/rw-host-core` | Native host orchestration: `.sb3` ZIP IO, security policy, monitor layout, restore points. | `lib/tw-restore-point-api.js`, `lib/security-manager.js`, `containers/monitor.jsx` |
| `crates/rw-theme` | Colors, metrics, fonts, text helpers and the `gui_asset!` macro. | scratch-gui `src/css/`, `src/lib/themes/` |
| `crates/rw-i18n` | Localized strings and block messages using scratch-gui's message ids. | scratch-gui `translations`, `@turbowarp/scratch-l10n` |
| `crates/rw-gui` | Menu bar, stage header, target pane, asset list, modals and libraries. | scratch-gui `components/`, `containers/` |
| `crates/rw-blocks` | Block workspace (scratch-blocks parity), toolbox and flyout. | scratch-blocks, scratch-gui `containers/blocks.jsx`, `lib/make-toolbox-xml.js` |
| `crates/rw-paint` | Costume editor. | scratch-paint, scratch-gui `containers/costume-tab.jsx` |
| `crates/rw-sound` | Sound editor. | scratch-gui `containers/sound-editor.jsx`, `components/sound-editor/` |
| `crates/rw-addons` | Reimplementation of the addons bundled with TurboWarp. | scratch-gui `src/addons/` |
| `crates/rw-vim` | Optional modal input layer: mode/scope state, key capture, focus graph, command line, HUD and keyboard pointer. | Vim conventions; Scratch-specific semantics in the surface adapters |
| `crates/rw-stage-render` | Shared Rust/wgpu port of `scratch-render`: drawables, skins, effects, bounds, pen, touching. | scratch-render |
| `crates/rw-native-runtime` | Embedded V8 + `scratch-vm` runtime implementing `rw-bridge::Runtime`. | scratch-vm (pinned bundle) |
| `crates/rw-native-audio` | Native audio engine (CPAL) implementing `scratch-audio` semantics. | scratch-audio |
| `crates/rw-native-extensions` | Native implementations of the six built-in software/hardware extensions. | scratch-vm extension sources |
| `crates/rw-app` | App shell and layout; native binary and wasm entry `start(canvas_id)`. | scratch-gui `containers/gui.jsx` |
| `web/` | JS host page, TurboWarp runtime wiring and the webpack build. | scratch-gui `src/` runtime code |
| `assets/gui/` | Images mirrored from `reference/scratch-gui/src` at the same relative paths. | scratch-gui assets |
| `tools/pixeldiff/` | Reference TurboWarp captures and pixel comparison. | running TurboWarp in a browser |
| `tools/verify/` | Portable Playwright verification suites used by the Verify workflow. | — |
| `tools/native-parity/` | Native stage parity harness. | — |
| `tools/e2e/` | Production browser flows used by the production E2E workflow. | — |
| `tools/perf/` | Load and startup benchmarks. | — |
| `tools/paper-minecraft/` | CI gate for the Paper Minecraft native/web play-through harness. | — |
| `tools/disk-guard/` | Local disk cleanup guard run by launchd. | — |
| `.github/workflows/` | CI, deploy, verification, release and benchmark workflows. | — |
| `docs/` | Architecture, native, parity, performance, addons, bridge, release and ownership notes. | — |

## Rules

- Branch from the latest `origin/integration`; never commit directly to `main` or rewrite shared history.
- Edit only the paths your task owns. For a required change elsewhere, keep it additive and backward compatible and
  list it under "Cross-boundary edits" in the task report.
- Pixel values must cite their TurboWarp source. Copy exact numbers from `reference/scratch-gui/src` (and
  scratch-blocks / scratch-paint) and leave the file and line in a comment.
- Open a pull request into `integration`. CI on the pull request is the gate; the integrator merges it when green.
- Shared files — `Cargo.toml`, `README.md`, `AGENTS.md`, `CLAUDE.md` and this file — belong to the integrator unless
  a task is explicitly assigned one of them.
