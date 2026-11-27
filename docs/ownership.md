# Ownership

Each task owns the paths listed. Branch names are the ones the integrator merges.

| Task | Branch | Owns | Upstream reference |
|---|---|---|---|
| H1 runtime bridge & web host | `feat/bridge` | `web/`, `crates/rw-bridge/`, `docs/bridge.md`, `start()` in `crates/rw-app/src/lib.rs` | scratch-gui `src/lib/vm-*`, `containers/gui.jsx`, `lib/project-saver-hoc.jsx`, `lib/sb-file-uploader-hoc.jsx`, `reducers/vm.js` |
| H2 block editor | `feat/blocks` | `crates/rw-blocks/` | scratch-blocks (all), scratch-gui `containers/blocks.jsx`, `lib/blocks.js`, `lib/make-toolbox-xml.js`, `lib/themes/blocks` |
| H3 costume editor | `feat/paint` | `crates/rw-paint/` | scratch-paint (all), scratch-gui `containers/costume-tab.jsx`, `containers/paint-editor-wrapper.jsx` |
| H4 addons | `feat/addons` | `crates/rw-addons/`, `docs/addons.md` | scratch-gui `src/addons/` |
| H5 pixel harness | `feat/pixeldiff` | `tools/pixeldiff/`, `docs/pixel-parity.md` | running TurboWarp in a browser |
| H6 theme, fonts, text | `feat/theme` | `crates/rw-theme/`, `RustWarpApp::new` font/theme setup in `crates/rw-app/src/lib.rs` | scratch-gui `src/css/`, `src/lib/themes/` |
| L1 menu bar | `feat/menu-bar` | `crates/rw-gui/src/menu_bar.rs`, `crates/rw-gui/src/menu_bar/` | `components/menu-bar/`, `components/tw-*` menus |
| L2 layout & stage header | `feat/layout` | `fn ui` body in `crates/rw-app/src/lib.rs`, `crates/rw-gui/src/stage_header.rs`, `crates/rw-gui/src/stage_header/` | `components/gui/`, `components/stage-header/`, `components/stage/`, `components/stage-wrapper/` |
| L3 target pane & asset list | `feat/target-pane` | `crates/rw-gui/src/target_pane.rs`, `target_pane/`, `asset_list.rs`, `asset_list/` | `components/target-pane/`, `sprite-selector*/`, `sprite-info/`, `stage-selector/`, `asset-panel/`, `action-menu/` |
| L4 sound editor | `feat/sound` | `crates/rw-sound/` | `containers/sound-editor.jsx`, `components/sound-editor/`, `lib/audio/` |
| L5 modals & libraries | `feat/modals` | `crates/rw-gui/src/modals.rs`, `crates/rw-gui/src/modals/` | `components/library*/`, `containers/*-library.jsx`, `components/tw-settings-modal/`, `components/loader/`, `components/prompt/`, `components/alerts/`, `lib/libraries/` |
| L6 i18n | `feat/i18n` | `crates/rw-i18n/` | scratch-gui `translations`, `@turbowarp/scratch-l10n` |

The integrator (main session) owns `Cargo.toml`, `AGENTS.md`, this file, and merges branches into `integration`.
