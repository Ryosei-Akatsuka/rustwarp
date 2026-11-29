# Vim layer verification (`tools/verify/vim.mjs`)

Keyboard-only Playwright coverage for the optional Vim input layer (`crates/rw-vim` and its surface
adapters). The suite boots a built RustWarp with `?vim=1`, then never touches the mouse.

- Unit/integration coverage for the core lives in `crates/rw-vim/tests/vim_core.rs` and runs with
  `cargo test -p rw-vim`.
- This document covers the browser suite.

## Prerequisites

- A built web bundle (`web/dist`), or a server already running one:

  ```sh
  (cd web && npm ci && npm run build)
  ```

- Playwright and `pngjs` in `tools/pixeldiff`:

  ```sh
  npm --prefix tools/pixeldiff ci
  ```

- A browser with WebGPU/WebGL2 (the normal `tools/verify` requirements). On headless Linux CI set
  `VERIFY_GPU_ARGS` to the SwiftShader flags used by `.github/workflows/verify.yml`.

Without a bundle or without Playwright the script exits with status 2 and prints what to install;
it does not report a pass.

## Running

```sh
# Serve web/dist on an ephemeral port and run
node tools/verify/vim.mjs

# Explicitly serve a non-default build
node tools/verify/vim.mjs --serve --build web/dist --screenshots

# Use an already running server (adds ?vim=1 itself)
RUSTWARP_URL=http://127.0.0.1:5173/ node tools/verify/vim.mjs
node tools/verify/vim.mjs --url http://127.0.0.1:5173/

# Regression gate: a skipped scenario is a failure
node tools/verify/vim.mjs --require-all
```

Options:

| Option | Default | Meaning |
| --- | --- | --- |
| `--url <url>` | `$RUSTWARP_URL` | Use a running server instead of serving `--build` |
| `--serve` | off unless there is no URL | Force serving `--build` |
| `--build <dir>` | `$RUSTWARP_BUILD_DIR` or `web/dist` | Static bundle to serve |
| `--out <json>` | `tools/verify/out/vim.json` | Report path (screenshots go to `vim-artifacts/`) |
| `--screenshots` | off | Save every probed clip/full screenshot |
| `--require-all` | `$RUSTWARP_VIM_REQUIRE_ALL=1` | Treat `skip` as failure |
| `--boot-timeout <ms>` | `60000` | Editor boot budget |
| `--step-timeout <ms>` | `15000` | Per-step Playwright budget |

The report shape is the same as the other `tools/verify` harnesses: `{ suite, ok, counts, checks }`,
where each check is `{ id, status: "pass" | "skip" | "fail", details, reason? }`. Exit code is 0
when nothing failed (and, with `--require-all`, nothing was skipped), 1 on failure, 2 on a missing
prerequisite.

## Scenarios

| Check | What it proves |
| --- | --- |
| `boot_editor` | The host, scratch-vm and canvas booted. |
| `vim_enabled` | `?vim=1` actually enabled Vim (`window.__rustwarpVimCapture` or a painted badge). |
| `vim_hud` | The ` NORMAL ` badge is painted in the bottom-left. Fails (does not skip) when Vim is active without its HUD. |
| `vim_capture_bridge` | Normal mode publishes `window.__rustwarpVimCapture`, the signal the Web host uses to stop forwarding keys. |
| `normal_keys_do_not_leak` | With the bridge present, Normal mode owns printable keys: the page does not scroll, the project does not change, and `window.vm.postIOData('keyboard')` sees nothing. |
| `command_line`, `command_line_escape` | `:` paints the bottom-center command popup; `Esc` closes it and restores the pixels. |
| `command_help`, `help_escape` | `:help` opens the center overlay; `Esc` closes it. |
| `workspace_focus` | `j` paints a block focus ring, a second `j` moves it and `k` returns to the first block. |
| `blocks_delete`, `blocks_undo`, `blocks_redo`, `blocks_restore` | `x` decreases the editing target's block count; `u` restores it; `Ctrl+r` redoes; a final `u` restores the fixture. |
| `tabs_gt` | `gt` changes the tab bar and `gT` returns to the starting tab. |
| `sprite_select` | `Tab` reaches the sprite list (focus ring inside `sprite_list`), `j`/`Enter` select a different non-stage sprite. |
| `menu_activate` | `Tab` reaches the menu bar, `Enter` opens a menu, `j` moves the highlight, `Enter` activates an item and the popup closes. |
| `modal_escape` | If the menu activation opened a modal/overlay, `Esc` closes it. |
| `set_novim`, `novim_passthrough` | `:set novim` clears capture and the HUD; scratch-vm receives keyboard events again. |
| `shortcut_toggle`, `shortcut_passthrough` | After a reload, `Ctrl+Alt+V` disables Vim and returns keys to scratch-vm. |
| `keyboard_only` | A wrapper around `page.mouse.*` proves the suite never used the mouse. |
| `no_unexpected_navigation` | Captured `Ctrl` shortcuts did not trigger a browser reload/navigation. |
| `no_page_errors` | No uncaught page errors. |

### Feature-missing behaviour

The Vim layer lands surface by surface (see the status table in `docs/vim.md`). A scenario whose
observable prerequisite is absent is reported as `skip` with `feature missing: <reason>` in the
JSON and in the console — for example, "no focus ring appeared in the workspace" means the block
adapter is not wired yet. A skip never counts as a pass; use `--require-all` once the milestone is
complete to turn every skip into a failure.

The only deliberate skip that is a design gap rather than a milestone is `modal_escape` when no
keyboard binding opens a modal: `docs/vim.md` defines command-line, help, menus and the focus graph
but no Normal-mode key that opens the settings/library modal. The menu path exercises that check
as soon as a menu item opens a modal.

## Pixel probes

Everything that has no host event is measured on the egui canvas:

- **HUD**: a solid horizontal run of at least 40 px for at least 4 rows in the bottom-left 300×60
  band, starting at x ≤ 16 (`crates/rw-vim/src/hud.rs:234-250`, badge at `content.left()+8`). The
  light-theme fill is `text_primary` ≈ rgb(87,94,117), so the probe uses a luminance limit of 150
  and requires a filled rectangle (the padding rows above/below the white label), not glyph strokes.
- **Command line**: changed pixels in the bottom-center 980×84 band after `:` (popup at 70% width,
  72 px above the bottom, `crates/rw-vim/src/command.rs:83-97`).
- **Help**: changed pixels in the centered 980×560 region.
- **Focus ring**: changed pixels in the `workspace` / `sprite_list` regions from
  `tools/verify/region_diff.mjs` (`REGIONS_CSS`).
- **Tabs**: changed pixels in `tabs_bar` (0–782 × 48–92).

These thresholds are deliberately loose (a ring is ≥ 120 changed px) because the probes only have
to distinguish "the surface reacted" from "the key was ignored"; exact geometry is covered by the
pixel gates, not here.

## Known gaps

- **`setVimCapture` host bridge.** At `675ce96` `rw-app` sends
  `Command::Raw{method:"setVimCapture"}` but `web/host.js`'s `raw` dispatcher has no such entry, so
  `window.__rustwarpVimCapture` never becomes true and the stage keeps forwarding keys. The suite
  reports this as `vim_capture_bridge` (fail) and skips the leak check rather than hiding it.

- **Scope entry for the sprite list / menu bar.** `docs/vim.md` defines spatial/order navigation
  inside the focus graph but no documented Normal-mode binding that moves focus between scopes.
  The suite therefore tabs up to 20–28 times looking for a focus ring. When a scope-entry binding
  is defined, replace the traversal with the explicit key.
- **`Ctrl+Alt+V` re-enable.** `rw_vim::begin_frame` only consumes the shortcut while Vim is enabled
  (`crates/rw-vim/src/lib.rs:66-81`), so the shortcut can disable but not re-enable. The suite
  reloads the page before testing the toggle and does not assert re-enable. `:set vim` (once the
  command router lands) is the re-enable path.
- **Numeric pixel thresholds** are tuned for the canonical 1280×720 / DPR 1 viewport used by
  `createConfiguredContext`. Font rasterization differences on CI are absorbed by the loose
  thresholds, but the suite is not intended for other viewports.
- The suite loads a fixture built at runtime from
  `tools/verify/variants/cases/blocks/cap-blocks.project.json` plus a second sprite. This avoids
  depending on the default project (which has no blocks).
