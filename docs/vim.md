# Vim mode

RustWarp has an optional, first-class Vim-style input layer. It is **off by default** and works in
both the Web and native builds. When it is off, it must not change layout, pixels, keyboard
handling or the project runtime.

This document is the design contract for the implementation. It is also the working checklist for
parallel work; keep the status table and the parity ledger up to date.

## Decision: core feature, not an addon

The layer is **not** a TurboWarp addon:

- `rw-blocks` depends on `rw-addons`; addons cannot reach block internals.
- Addons have no hook that runs before every widget and owns arbitrary key sequences.
- The addon catalog is the upstream 81-entry `web/addons/manifests.json`; adding a 82nd entry would
  break the pixel-tested addon settings page and the documented counts.
- Web userscripts cannot reach the egui canvas, and native has no userscripts.

The feature is still addon-like in UX: one `enabled` flag, persisted settings, live toggle, no
restart. It lives in `crates/rw-vim` and per-surface adapters.

## Crates

```
crates/rw-vim                 global mode/scope state, key capture, focus graph,
                              command line, HUD, virtual pointer, settings
crates/rw-blocks/src/vim      block cursor, motions, operators, text objects,
                              insert/field editing, search, marks, macros
crates/rw-gui/src/vim         menu bar, tabs, sprite pane, asset lists,
                              stage header/selector, modals, library, settings
crates/rw-paint/src/vim       costume editor tools/canvas/layers
crates/rw-sound/src/vim       sound editor waveform/effects
crates/rw-app/src/vim         frame router, stage/monitors, global commands,
                              Web/Native keyboard isolation
```

Dependency direction is one-way: `rw-vim <- rw-blocks / rw-gui / rw-paint / rw-sound / rw-app`.
`rw-vim` never depends on a domain crate.

## Input model

Priority:

```
Command/Search/Help text
  > modal
  > Insert (real egui text edit)
  > Normal/Visual (active scope)
  > Cmd/Ctrl application shortcuts
  > project (scratch-vm) keyboard input
```

- `rw_vim::begin_frame(ctx)` consumes the events Vim owns before any widget runs.
- Normal/Visual/Pointer/Help capture every printable key; nothing leaks into hidden widgets.
- Insert/Command/Search capture only `Esc` (and `Ctrl+[`); a real `TextEdit` keeps IME, clipboard,
  undo and selection.
- `Cmd+S/O/Z/Y/C/X/V/A/F` pass through to RustWarp.
- `rw_vim::is_capturing(ctx)` is published for the native host and the Web stage.
- `StageInput` mode releases the keyboard to the running project. Player/embedded modes disable
  Vim entirely.

## State and scopes

`rw_vim::VimState` is stored in egui temporary data (like `rw_addons`):

- `mode`: `Normal`, `Insert`, `Visual`, `VisualLine`, `VisualBlock`, `Command`, `Search`, `Help`,
  `Pointer`, `StageInput`.
- `scope`: `Editor`, `MenuBar`, `Menu`, `Tabs`, `StageHeader`, `Stage`, `SpriteList`, `SpriteInfo`,
  `StageSelector`, `AssetList`, `Workspace`, `Flyout`, `Paint`, `Sound`, `Backpack`, `Modal`,
  `CommandLine`, `Help`, `Pointer`.
- `scope_stack`: `Esc` pops; modals push automatically.
- `keys`: captured keys for the current frame; the active adapter drains them.
- `focus`: `FocusRegistry` rebuilt every frame.
- `pointer`: keyboard pointer state.
- `command`: `:`/`/` overlay state.
- `message`, `status`, `count`, `pending`: HUD data.

Public helpers: `take_state`, `set_state`, `with_state`, `set_scope`, `pop_scope`,
`open_command`, `open_search`, `open_help`, `set_enabled`, `apply_settings`.

## Focus graph and mouse parity

Every clickable custom-painted rectangle registers a `FocusNode` each frame:

```rust
FocusNode::new(
    FocusId::item(Scope::SpriteList, target_id),
    rect,
    FocusKind::ListItem,
    label,
    order,
)
```

- `Tab`/`Shift+Tab`: registration order.
- `hjkl`/arrows: spatial nearest in the requested direction.
- `Enter`: activate; `Space`: toggle; `h/l`: adjust ranges.
- The HUD draws a ring around the active node (text fields and block cursors draw their own).
- A mouse click syncs focus to the clicked node (hover does not move focus).

The **keyboard pointer** is the universal fallback for anything without a semantic binding:
`raw_input_hook` injects synthetic pointer events at the start of the next frame. `Enter` clicks,
`Space` presses/releases (drag), `Shift` moves 10px, `Ctrl` 0.1px.

## Vim engine

The engine is new; `tw-vim` is only a behavioural reference (Scratch block semantics). Nothing is
copied from it.

- `Command` AST: `[count] [register] [operator] [motion/text-object]`.
- `Selection`/`Range`: one model for `v`, `V`, `Ctrl+v`, operators and visual mode.
- `VimAdapter`: every surface exposes a `VimBuffer` and implements delete/yank/paste/insert/activate.
- `Change`: structured replay unit for `.`; `c` is one transaction, not two undo steps.
- Registers: unnamed, `a-z`, `A-Z` append, `"0`, `"-`, `"+`/`"*`; block trees and text.
- Insert sessions: one transaction covering delete + typed value; IME-safe.
- Search: opcode aliases + rendered labels + fields + comments + custom block names.
- Macros: recorded key sequences, counts, recursive guard.
- Marks, jump list (`Ctrl+o/i`), change list (`g;`/`g,`).
- Command line: history, completion, ranges, `:help`, `:set`, `:normal`, `:s`, `:g`, `:w`, `:q`,
  `:run`, `:stop`, `:pause`, `:resume`, `:broadcast`, `:mk`, `:rename`, `:define`, `:format`,
  `:sprites`, `:menu`, `:tabs`, `:paint`, `:sound`, `:settings`, `:restore`.

### Block navigation

Default (`Navigation::PreOrder`):

| Key | Meaning |
| --- | --- |
| `j` / `k` | next/previous block in pre-order (enters/leaves C-blocks) |
| `gj` / `gk` | next/previous top-level stack |
| `w` / `b` | next/previous stack head |
| `h` / `l` | previous/next argument, field or empty slot |
| `0` / `$` | first/last block of the current stack |
| `gg` / `G` / `{n}gg` | first/last/nth stack |
| `H` / `M` / `L` | viewport top/middle/bottom |
| `Ctrl+d/u/f/b/e/y` | scroll |
| `{` / `}` | previous/next C-block boundary |
| `(` / `)` | previous/next argument boundary |
| `f`/`t`/`F`/`T` + `;`/`,` | label search within the buffer |
| `%` | parent/child structural jump |
| `/` `?` `n` `N` `*` `#` | search |
| `m{a-z}` `'{a-z}` `` `{a-z} `` | marks |
| `Ctrl+o` / `Ctrl+i` | jump back/forward |
| `g;` / `g,` | change list |

`Navigation::Stack` makes `j`/`k` move between top-level stacks and leaves block walking to
`w`/`b`.

### Block keymap (Normal)

`x` `dd` `D` delete, `yy` `Y` yank, `d/y/c{motion}`, text objects
`iw/aw ib/ab is/as ic/ac iB/aB iS/aS`, `p`/`P`, `u`/`Ctrl+r`, `.`, `v`/`V`, `i/a/o/O` insert,
`I`/`A` value edit, `Enter` field edit, `gd`, `Ctrl+o`/`Ctrl+i`, `m`/`'`, `q`/`@`, `s` flash,
`zz`/`zt`/`zb`, `+`/`-`, `gt`/`gT`.

## Pane navigation

Every surface registers a `FocusId::Scope(scope)` rectangle. `Ctrl+w` (or the browser-safe `\`) is the pane prefix:

| Key | Pane |
| --- | --- |
| `Ctrl+w h/j/k/l` or `\ h/j/k/l` | nearest pane to the left / below / above / right |
| `Ctrl+w w` | cycle panes |
| `Ctrl+w m` | menu bar |
| `Ctrl+w t` | tabs |
| `Ctrl+w s` | sprite pane |
| `Ctrl+w a` | asset list |
| `Ctrl+w c` | code workspace |
| `Ctrl+w p` | costume editor |
| `Ctrl+w o` | sound editor |
| `Ctrl+w b` | backpack |

Inside a pane, `Tab`/`Shift+Tab` walks its registered items and `hjkl` moves spatially. `Esc`
returns to the pane's parent scope.

## Settings and activation

- Default off.
- `?vim=1` (Web), `RUSTWARP_VIM=1` (native), `:set vim`/`:set novim`, `Ctrl+Alt+V`.
- Persisted as `rw:vim` (Web localStorage) / `vim` key in the native `settings.json`.
- HUD is an overlay; it never reserves layout space.
- Pixel gates and the default screenshots run with Vim off.

## Worktree workflow

Base commit: the `feat/vim` core commit. Create worktrees under
`$HOME/programming/rustwarp-worktree/<task>` from that commit. Each task owns a disjoint crate
surface and must run `cargo check -p <crate>` before handing back. Integration into `feat/vim` is
sequential; resolve conflicts in the integration worktree, not in a task worktree.

Ownership:

| Task | Owns |
| --- | --- |
| core | `crates/rw-vim/**`, `docs/vim.md` |
| blocks | `crates/rw-blocks/**` |
| gui | `crates/rw-gui/**` |
| paint | `crates/rw-paint/**` |
| sound | `crates/rw-sound/**` |
| app | `crates/rw-app/**`, `web/**` |
| tests | `tools/verify/**`, `crates/*/tests/**` |

## Status

| Milestone | Status |
| --- | --- |
| M0 core skeleton, settings, HUD, capture, pointer | implemented |
| M1 Vim engine + block adapter | implemented (motions, operators, insert, search, Ex commands) |
| M2 chrome adapters | implemented |
| M3 modals/library/settings/backpack | implemented (incl. restore points, recorder, security) |
| M4 costume editor | implemented (incl. reshape/colour/addons) |
| M5 sound editor | implemented |
| M6 stage/monitors/stage input isolation | implemented (Web monitors pointer-only) |
| M7 polish (which-key/help/marks/macros/audit) | implemented (user keymap overrides pending) |

## Parity ledger

Fill this table as surfaces land. `semantic` means a real command exists; `pointer` means only the
keyboard pointer reaches it.

| Surface | Semantic | Pointer | Test |
| --- | --- | --- | --- |
| Block workspace | implemented (incl. `:mk`/`:s`/`:normal`) | pending | `cargo test -p rw-blocks` |
| Menu bar | implemented | pending | `cargo test -p rw-gui` |
| Tabs | pending | pending | pending |
| Stage header | pending | pending | pending |
| Sprite pane | implemented | pending | `cargo test -p rw-gui` |
| Asset lists | implemented | pending | `cargo test -p rw-gui` |
| Stage / monitors | pending | pending | pending |
| Modals / library / settings | implemented | pending | `cargo test -p rw-gui` |
| Costume editor | implemented (incl. reshape/colour/addons) | pointer fallback | `cargo test -p rw-paint` |
| Sound editor | implemented | pending | `cargo test -p rw-sound` |
| Backpack | implemented | pending | `cargo test -p rw-gui` |
| Addon settings | implemented | pending | `cargo test -p rw-addons` |

## Known gaps

- Web monitors are DOM overlays and are not in the Rust focus graph; they are reachable with the
  keyboard pointer. Native monitors have semantic focus and editing.
- The full-surface project-load error modal and the sprite delete badge are still pointer-only (the
  delete badge duplicates the `x` shortcut).
- Paint addon settings popups and the native colour-chip popup are reached through the pointer
  fallback; the colour picker itself has semantic controls.
- `"+`/`"*` in the block workspace alias the internal unnamed register; text fields use the normal
  OS clipboard.
- Player/embedded/fullscreen player pages keep Vim disabled so the project owns the keyboard.
- The block adapter's `H`/`M`/`L`, `{`/`}`, `(`/`)` are structural approximations over the buffer.

## Verification status

`tools/verify/vim.mjs` (editor.html, 1280x720, `?vim=1`, keyboard only) passes all 25 checks:
boot, enable, HUD, capture bridge, leak isolation, command line/help, block focus and
edit/undo/redo, tabs, sprite selection, menu activation, modal Esc, `:set novim`, the global
toggle, pointer guard, navigation and page errors.

`cargo test --workspace --locked -- --test-threads=1` passes 774 tests; the per-crate Vim counts are
142 blocks, 76 GUI, 76 paint, 80 sound, 53 addons, 67 core and 102 app.

## Verification

- `cargo check -p rw-vim` / `cargo test -p rw-vim`
- `cargo check -p rw-blocks` etc.
- Web E2E: `tools/verify/vim.mjs` with `?vim=1`, keyboard only.
- Native: headless engine tests; manual smoke for window focus.
- Regression: Vim off must leave `tools/pixeldiff` and `tools/verify` results unchanged.
