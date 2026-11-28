# Fix Batch 10 Blueprint — Target Pane, Sprite Info, Asset List, ActionMenu FAB, Backpack, Libraries & Scroll/Thumbnail Perf

> **Branch**: `integration` (audit baseline verified against current HEAD)
> **Scope**: Surgical, exact `file:line` implementation blueprint covering all 8 workstreams and every regression discovered by `w3-gui-chrome-parity`, `w3-target-asset-reorder-actionmenu`, `w3-stress-leaks-post-b2`, `w3-perf-hotloops`, `w3-responsive-hidpi-seams`, `w3-multilocale-layout`, `w3-fonts-watermark-drop-media`, `w3-focus-pointer-gestures`, `w3-hidpi-resize-scroll-touch`, `w3-focus-modal-stack`, and `w3-libraries-deep` (`96bf552d`).
> **Verification target**: `scratch/w3-verify-suite/verify_batches.mjs` (`runBatch10`: `b10_buffered_input_and_small_stage_info`, `b10_sound_lib_hover_spinner_and_backpack_rtl`) + native & `wasm32-unknown-unknown` builds, clippy, tests.

---

## 0. Cross-Boundary Edits & Ownership Summary

| Crate / Path | Owner Area | Additive / Cross-Boundary Changes |
|---|---|---|
| `crates/rw-theme/src/text/web.rs` | Theme / Text | Split `PHASES` into `X_PHASES = 4.0`, `Y_PHASES = 1.0` (integer device-pixel Y snapping) to eliminate scroll cache thrashing. |
| `crates/rw-core/src/lib.rs` | Core State | Guard `Event::CostumeThumbnail` insertion against deleted target/out-of-bounds index; retain last valid thumbnail metadata per target during `state.running` playback. |
| `crates/rw-core/src/modals.rs` | Core Modals | Add `pub last_hovered_sound: Option<usize>` and `pub last_sprite_tex_url: Option<String>` (or keep in UI temp memory — additive fields on `LibraryUiState` keep state clean and auto-reset on `open_library`). |
| `crates/rw-gui/src/target_pane/*` | GUI Target Pane | `thumbnails.rs`, `sprite_info.rs`, `sprite_list.rs`, `stage_selector.rs`, `selector_item.rs`, `action_menu.rs`, `widgets.rs`, `target_pane.rs`. |
| `crates/rw-gui/src/asset_list.rs` | GUI Asset List | Integer-snap scroll offset, 1024px narrow flex shrink (`70px`), cross-target drag handoff, auto-select newly added sound. |
| `crates/rw-gui/src/backpack.rs` | GUI Backpack | Standard TW context menu, `tw.spriteSelectorItem.rename`, styled Rename modal, styled `More` button, RTL header corner/list border/card flow, `$ui-primary` card hover, dynamic CJK header height, `ctx.forget_image`. |
| `crates/rw-gui/src/modals/{library,frame}.rs`, `crates/rw-gui/src/modals.rs` | GUI Modals & Libraries | `ctx.forget_image` on close/select, Escape close, Sound hover edge & search-stop, Sprite hover repaint timer & pending fallback, rotating spinner, Extension link guard, dark mode 75% alpha, gallery card layout/stretching/RTL, confirm modal i18n title, cursors/tags/focus ring/RemovedTrademarks. |
| `crates/rw-app/src/lib.rs` | App Shell | Pass `DisplaySize` (`StageSizeMode`) into `target_pane::show`; expand `target_pane` clip rect by 4px for Stage selected halo; sync `asset_selection[Costumes]` on `TargetsUpdate` & auto-select newly added sound; pass `inner.width()` to `asset_list::selector_width_for`; render top-level unclipped `Order::Tooltip` DragLayer after panels. |
| `web/host.js`, `web/assets.js`, `web/asset-actions.js` | JS Host Bridge | `emitTargetsUpdate()` after `reorderCostume`/`reorderSound`/`duplicateAsset`/`shareCostumeToTarget`; non-throwing `emitCostumeThumbnail`; `deferredBinary` wakeup; `shareCostumeToTarget` & `shareSoundToTarget`; `paintNewSprite` default `"pop"` sound + `"Sprite1"` name; `surpriseSprite` filter `'letters'`/`'numbers'`; `paintNewBackdrop` `setEditingTarget(stage.id)`. |

---

## Workstream 1 — Text Rasterizer & Scroll Performance (`rw-theme`, `sprite_list.rs`, `asset_list.rs`)

### Root Cause
- `crates/rw-theme/src/text/web.rs:387`: `const PHASES: f32 = 64.0;` buckets both `x` and `y` baseline offsets into 64 fractional subpixel phases (`pixel_phase(baseline.y * scale)` at `web.rs:146-148`).
- During smooth wheel scrolling (`sprite_list.rs:70`, `asset_list.rs:204`, `library.rs:565`), every visible label shifts by fractional CSS pixels each frame, churning through up to 64 rasterized textures per text run:
  - `03-paint-bench.json:272`: **`10,343`** `canvas2dGetImageData` + `fillText` + `webgpuCreateTexture` calls in `costumeListScroll200`.
  - `04-target-sound-bench.json:31`: **`3,960`** calls in `targetPaneScroll100Sprites`.

### Exact Changes

1. **`crates/rw-theme/src/text/web.rs:146-148, 386-393`**
   - Replace single `PHASES = 64.0` with axis-specific phase quantization: snap `Y` to **1 phase (integer device pixels)** and reduce `X` to **4 phases** (0.25 dev-px increments — visually indistinguishable from 1/64 px while bounding horizontal cache cardinality by 16x and cutting vertical scroll misses to **0**):
   ```rust
   // crates/rw-theme/src/text/web.rs:386-393
   const X_PHASES: f32 = 4.0;
   const Y_PHASES: f32 = 1.0;

   fn pixel_phase_x(px: f32) -> (i32, u8) {
       let bucket = (px * X_PHASES).round() as i64;
       let step = X_PHASES as i64;
       (bucket.div_euclid(step) as i32, bucket.rem_euclid(step) as u8)
   }

   fn pixel_phase_y(px: f32) -> (i32, u8) {
       (px.round() as i32, 0)
   }
   ```
   - At `web.rs:146-148`, call `pixel_phase_x(baseline.x * scale)` and `pixel_phase_y(baseline.y * scale)`.
   - At `web.rs:256-258` (where `phase_x`/`phase_y` convert back to draw offset in `rasterize`), divide `phase_x` by `X_PHASES` and `phase_y` by `Y_PHASES` (i.e. `0.0`).
   - Also check `GlyphKey` / `CacheKey` (`web.rs:110-125`): keep `phase_x: u8, phase_y: u8` (now always `0..4` and `0`).

2. **Integer-snap scroll offsets (`crates/rw-gui/src/target_pane/sprite_list.rs:76` & `crates/rw-gui/src/asset_list.rs:209`)**
   - In `sprite_list.rs:76`:
     ```rust
     scroll.offset = (scroll.offset - delta).clamp(0.0, max_scroll).round();
     ```
   - In `asset_list.rs:209`:
     ```rust
     scroll.offset = (scroll.offset - delta).clamp(0.0, max_scroll).round();
     ```
   - Snapping `scroll.offset` also keeps 1px borders and thumbnail icons crisp on integer CSS pixels during wheel scroll.

---

## Workstream 2 — Thumbnails, Playback Retention, Memory Leaks, Pending Repaint & Watermark

### Root Causes
1. **Sprites #2..#36 permanently blank in 100-sprite projects**: `target_pane.rs:78` calls `thumbnails::request_visible(ctx, state, rt)`, whose loop at `thumbnails.rs:172-174` requests **every** target in `state.targets` in one burst. `web/host.js:167` caps `thumbQueue` at `64` entries (LIFO drop via `thumbQueue.splice(0, thumbQueue.length - 64)`), silently dropping the oldest 36 sprites (`#2..#36`). Because `thumbnails.rs:137` already inserted them into `REQUESTED`, Rust never re-requests them.
2. **Gray flicker during project playback**: `rw-core/src/lib.rs:438-441` immediately evicts `costume_thumbnails` whenever `asset_id` changes on `TargetsUpdate`. Combined with the 3 Hz throttle in `thumbnails.rs:155-168`, rapidly animating sprites flash gray placeholder tiles.
3. **5/10 texture leak + `REQUESTED` leak + `Unknown costume index N` console spam**:
   - `thumbnails.rs:63-74` (`sync_cache`) prunes `SOURCES` but never prunes `REQUESTED`.
   - `rw-core/src/lib.rs:454-459` blindly inserts `Event::CostumeThumbnail { target, index, png }` without verifying the target still exists and `index < target.costumes.len()`, leaving orphaned textures in `costume_thumbnails` forever (`stress-v2-telemetry.json`).
   - `web/assets.js:132-140` (`emitCostumeThumbnail`) calls `getTarget(vm, target)` and `getAsset(owner, 'costume', index)`, both of which `throw new Error('Unknown costume index ...')` when a costume/sprite is deleted while a thumbnail job is queued (`stress-telemetry.json:15-35`).
4. **Pending image frames stuck until mouse move**: `widgets.rs:157-196` (`paint_image_contained_in`, `paint_icon_in`), `target_pane.rs:342`, and `library.rs:875-891` ignore `TexturePoll::Pending` without calling `ui.ctx().request_repaint()`. Also in `web/host.js:359-363`, flushing `deferredBinary` after `holdingBinary = false` should explicitly invoke `onEvents?.()` if any binary frames were queued while `events` was already drained.
5. **Watermark upscales `<48px` costumes**: `web/assets.js:101-105` scales every thumbnail to `96px` (`const scale = 96 / Math.max(width, height, 1)`), and `target_pane.rs:345` scales from `texture.size` (96×96) instead of the costume's intrinsic logical size (`costume.size / costume.bitmap_resolution`), turning a 2×2 or 40×40 costume into 48×48 (`report_34.json:104-107, 230-233`).

### Exact Changes

1. **Visible-only sprite thumbnail requests (`crates/rw-gui/src/target_pane/thumbnails.rs:153-175`, `sprite_list.rs:86-115`)**
   - In `thumbnails.rs:153-175`: split `request_visible` so it only calls `sync_cache(ctx, state)` and requests:
     - the **Stage** target (for `stage_selector`), and
     - the **active editing target** (for the code workspace watermark).
   - Remove the unconditional `for target in &state.targets { request_current(target, state, rt); }` loop from `thumbnails.rs:172-174`.
   - Add a public helper `pub fn request_target_current(ctx: &egui::Context, target: &Target, state: &AppState, rt: &mut dyn Runtime)` (reusing the existing 3 Hz `state.running` throttle from `thumbnails.rs:155-168`).
   - In `sprite_list.rs:86-115`: inside the visible-row loop (extending `first_row = first_row.saturating_sub(1)` and `last_row = (last_row + 1).min(rows)` for a 1-row prefetch window, matching `asset_list.rs:233-239`), call `thumbnails::request_target_current(ui.ctx(), target, state, rt)` for each sprite in the visible + prefetch rows!
   - Also in `web/host.js:153-173`: raise the cap or keep `MAX_THUMB_QUEUE = 64` AND avoid silent poisoning by only adding sprites that are actually visible (at most ~25 tiles on 1280×720, ~40 on 1920×1080 — always well below 64!). In addition, in `thumbnails.rs`, store request timestamps `(asset_id, requested_at)` in `REQUESTED` so if a thumbnail still hasn't arrived after e.g. `4.0` seconds while visible, it can be re-requested cleanly.

2. **Prune `REQUESTED` & Retain last thumbnail during playback (`crates/rw-gui/src/target_pane/thumbnails.rs:19-74`, `crates/rw-core/src/lib.rs:431-459`)**
   - In `rw-core/src/lib.rs:431-446` (`Event::TargetsUpdate`):
     - During playback (`self.running`), do **not** drop a target's last valid thumbnail on costume change until a replacement thumbnail arrives — keep an entry `last_target_thumbnails: HashMap<String, (usize, String, Arc<[u8]>)>` (or only evict entries whose `target_id` no longer exists or `index >= target.costumes.len()`, and in `thumbnails.rs` keep `LAST_SHOWN: HashMap<String, ImageSource<'static>>` keyed by `target.id`!).
     - Even simpler and zero-bloat in `thumbnails.rs`:
       - Add `LAST_TARGET_SOURCE: HashMap<String, (String /*uri*/, ImageSource<'static>)>` inside `Cache`.
       - Whenever `source_for(state, target_id, index)` returns `Some(src)`, update `LAST_TARGET_SOURCE.insert(target_id, src)` (only for `index == target.current_costume`).
       - When `source_for` misses **and** `state.running` is true (or while a new costume thumbnail is in flight for the same target), fall back to `LAST_TARGET_SOURCE.get(target_id)` instead of returning `None` (gray placeholder)!
       - Prune `LAST_TARGET_SOURCE` in `sync_cache` whenever `target_id` is no longer in `state.targets` (and call `ctx.forget_image(&uri)` on eviction!).
   - In `thumbnails.rs:63-74` (`sync_cache`): prune `cache.requested` against live `state.targets`:
     ```rust
     cache.requested.retain(|(target_id, index), (asset_id, _)| {
         state
             .targets
             .iter()
             .find(|t| t.id == *target_id)
             .and_then(|t| t.costumes.get(*index))
             .is_some_and(|c| c.asset_id == *asset_id)
     });
     ```
   - In `rw-core/src/lib.rs:454-459` (`Event::CostumeThumbnail`): guard insertion against stale/deleted targets or out-of-range indices:
     ```rust
     Event::CostumeThumbnail { target, index, png } => {
         if let Some(asset_id) = self
             .targets
             .iter()
             .find(|t| t.id == target)
             .and_then(|t| t.costumes.get(index))
             .map(|c| c.asset_id.clone())
         {
             self.costume_thumbnails.insert((target, index), (asset_id, png));
         }
     }
     ```
   - In `web/assets.js:132-140` (`emitCostumeThumbnail`): replace throwing `getTarget`/`getAsset` calls with non-throwing early returns:
     ```js
     async function emitCostumeThumbnail(vm, emit, target, index) {
         const owner = target == null ? vm.editingTarget : vm.runtime.getTargetById(target);
         if (!owner) return;
         const costume = owner.getCostumes()[index];
         if (!costume) return;
         const png = await renderCostumeThumbnail(costume);
         if (!png) return;
         // Re-check target & index still exist after async decode before emitting
         const stillOwner = target == null ? vm.editingTarget : vm.runtime.getTargetById(target);
         if (!stillOwner || !stillOwner.getCostumes()[index]) return;
         emit({ type: 'costumeThumbnail', target: stillOwner.id, index }, png);
     }
     ```

3. **Repaint on `TexturePoll::Pending` & `deferredBinary` flush**
   - `crates/rw-gui/src/target_pane/widgets.rs:157-196` (`paint_image_contained_in` and `paint_icon_in`): handle `Ok(TexturePoll::Pending { .. }) => { ui.ctx().request_repaint(); }` explicitly so thumbnails/icons never stall waiting for pointer input.
   - `crates/rw-gui/src/target_pane.rs:342` (`show_watermark`): same `Ok(TexturePoll::Pending { .. }) => { ui.ctx().request_repaint(); }`!
   - `web/host.js:359-363` (`loadProject`): after flushing `deferredBinary` into `binaryEvents`, explicitly invoke `if (deferredBinary.length > 0) onEvents?.();` (before clearing `deferredBinary.length = 0`) so binary payloads that arrived while `holdingBinary === true` are guaranteed to wake Rust even if `events` had already been polled.

4. **Watermark `<48px` no-upscale (`crates/rw-gui/src/target_pane.rs:51-67, 322-358`)**
   - Delete dead unused `paint_costume_watermark` (`target_pane.rs:51-67`).
   - In `show_watermark` (`target_pane.rs:322-358`): look up the active costume (`let costume = target.costumes.get(target.current_costume);`) and compute logical intrinsic size:
     ```rust
     let intrinsic = costume
         .and_then(|c| c.size)
         .map(|[w, h]| {
             let res = costume.map_or(1.0, |c| c.bitmap_resolution.max(1.0) as f32);
             vec2((w as f32 / res).max(1.0), (h as f32 / res).max(1.0))
         })
         .unwrap_or(texture.size);
     let max_dim = 48.0_f32;
     let scale = (max_dim / intrinsic.x).min(max_dim / intrinsic.y).min(1.0);
     let size = intrinsic * scale;
     ```
     This preserves aspect ratio, caps at `48×48`, and **never upscales** costumes smaller than `48px` (e.g. a 40×40 bitmap stays 40×40, a 2×2 backdrop stays 2×2), matching `reference/scratch-gui/src/components/watermark/watermark.css` (`max-width: 48px; max-height: 48px; opacity: 0.4;`).

---

## Workstream 3 — `sprite_info.rs` & Target Pane Layout, Input & Visual Parity

### Exact Changes

1. **`StageSizeMode::Small` (2-row `97px`), `DisplaySize::Constrained` (`99px` at 1024×768), and `is_wide_locale()` (`labelAbove`)**
   - **Signature plumbing**:
     - `crates/rw-app/src/lib.rs:711`: pass `layout.display_size` (or `rw_gui::stage_header::StageDisplaySize` / `rw_core::StageSizeMode` + `is_constrained: bool` — note `DisplaySize` is currently private to `rw-app/src/lib.rs:212`; expose a small enum `pub enum SpriteInfoSize { Small, Constrained, Full }` in `rw_gui::target_pane` and map `DisplaySize::Small => Small`, `DisplaySize::Constrained => Constrained`, `DisplaySize::Full | DisplaySize::Large => Full`).
     - Update `target_pane::show` (`target_pane.rs:69`) to accept `info_size: SpriteInfoSize` and forward it to `sprite_info::height(ui.ctx(), info_size)` and `sprite_info::show(..., info_size)`.
   - **`is_wide_locale()` (`crates/rw-gui/src/target_pane/sprite_info.rs`)**:
     - Port exact 11-locale list from `reference/scratch-gui/src/lib/locale-utils.js:6-18`:
       ```rust
       fn is_wide_locale() -> bool {
           let code = rw_i18n::locale_code();
           matches!(
               code.to_ascii_lowercase().as_str(),
               "ab" | "ca" | "de" | "el" | "it" | "ja" | "ja-hira" | "ko" | "hu" | "ru" | "vi"
           )
       }
       ```
     - Note `label_above = is_wide_locale() && info_size != SpriteInfoSize::Small` (upstream `sprite-info.jsx:108, 136, 161` never puts labels above in Small stage because Small hides the Sprite label and Row 2 completely).
   - **Dynamic `sprite_info::height(ctx: &egui::Context, info_size: SpriteInfoSize) -> f32`** (replaces `pub const HEIGHT: f32 = 101.0` at `sprite_info.rs:28`):
     - Vertical chrome: `PADDING_TOP (12.0) + ROW_GAP (8.0) + PADDING_BOTTOM (12.0) + BORDER (1.0) = 33.0`.
     - If `info_size == SpriteInfoSize::Small`:
       - Row 1 height = `32.0` (input only, no label, no icons).
       - Row 2 height = `32.0` (`x` and `y` inputs only, no icons, NO Show/Size/Direction!).
       - Total = `12 + 32 + 8 + 32 + 12 + 1 = 97.0` px! (Matches `test3b_smallstage_addons.json:27` `twSpriteInfo.height = 97` and `verify_batches.mjs:4565` `90..99px`!)
     - If `info_size == SpriteInfoSize::Constrained` (`1024×768`, `width ≈ 328px`):
       - No `x`/`y` icons in Row 1; no `"Show"` label in Row 2 (`sprite-info.jsx:161-175`).
       - If `!label_above`: Row 1 = `32.0` (no 34px icons), Row 2 = `34.0` (ToggleButtons height 34px) → Total = `12 + 32 + 8 + 34 + 12 + 1 = 99.0` px! (Matches `test1_matrix_resize.json:3145`: `height: 99`, `spriteInfoIconCount: 0`!)
       - If `label_above`: measure label height `lh = text::measure(ctx, "A", TextStyle::gui(10.0).bold()).y.ceil()` (`~13–15px` Latin, `~17px` CJK). Row 1 = `lh + 4.0 + 32.0`, Row 2 = `lh + 4.0 + 34.0` → Total ≈ `129–135px` (matches `w3-multilocale-layout/telemetry.json`: `de@1024 = 129`, `ja@1024 = 135`).
     - If `info_size == SpriteInfoSize::Full`:
       - Row 1 has `x`/`y` icons (`20×20`, row min-height `34px`); Row 2 has `"Show"` label + toggles + Size + Direction (`34px`).
       - If `!label_above`: `12 + 34 + 8 + 34 + 12 + 1 = 101.0` px.
       - If `label_above`: Row 1 = `(lh + 4.0 + 32.0).max(34.0)`, Row 2 = `lh + 4.0 + 34.0` → Total ≈ `131–137px` (matches `de@1280 = 131`, `ja@1280 = 137`).
   - **Layout details in `sprite_info::show` (`sprite_info.rs:100-510`)**:
     - `Small`:
       - Row 1: full-width (up to `128px`, `.sprite-input` `width: 8rem`) Sprite name input ONLY (no `"Sprite"` label, no `x`/`y`).
       - Row 2: `x` label + small input (`40px` / `2.5rem`) and `y` label + small input (`40px` / `2.5rem`), justified `space-between`, NO icons (`x-icon`/`y-icon` omitted), NO Show/Hide/Size/Direction controls!
     - `Constrained`:
       - Row 1: `"Sprite"` label (above if `label_above`, inline otherwise) + Sprite name input (flex-shrink to available width before `x`/`y`) + `x` label + small input + `y` label + small input (NO x/y icons!).
       - Row 2: Show/Hide toggle buttons (NO `"Show"` label!) + `"Size"` label (above if `label_above`) + Size input + `"Direction"` label (above if `label_above`) + Direction input.
     - `Full`: existing layout when `!label_above`; when `label_above`, place `"Sprite"`, `"Show"`, `"Size"`, `"Direction"` labels `4px` (`0.25rem`) above their respective input/toggle widgets (`label.css: .input-group-column { flex-direction: column; }`).

2. **RTL Sprite Name Alignment & Arabic RTL Target Pane Gap**
   - `crates/rw-gui/src/target_pane/widgets.rs:258` (`buffered_input`): when `!centered`, pass `.right_aligned(rw_i18n::is_rtl())` to `TextInput::unframed(...)` so Arabic sprite names align right inside the pill input.
   - `crates/rw-gui/src/target_pane.rs:92-101`: in upstream CSS, `.sprite-selector { margin-right: 4px; }` (LTR & RTL) and `[dir="rtl"] .stage-selector-wrapper { margin-right: 4px; }` (with `width: 72px`). Update RTL rect math so the gap between Stage Selector and Sprite Selector is **`4px`** (`metrics::SPACE / 2.0`), NOT `8px`:
     ```rust
     // crates/rw-gui/src/target_pane.rs:92-101
     let (selector_rect, stage_rect) = if rw_i18n::is_rtl() {
         let stage = Rect::from_min_size(content.min, vec2(STAGE_SELECTOR_WIDTH, content.height()));
         let selector = Rect::from_min_max(
             pos2(stage.right() + 4.0, content.top()),
             pos2((content.right() - 4.0).max(stage.right() + 4.0), content.bottom()),
         );
         (selector, stage)
     } else {
         let stage_left = (content.right() - STAGE_SELECTOR_WIDTH).max(content.left());
         let selector = Rect::from_min_max(
             content.min,
             pos2((stage_left - 4.0).max(content.left()), content.bottom()),
         );
         let stage = Rect::from_min_max(pos2(stage_left, content.top()), content.max);
         (selector, stage)
     };
     ```
     Matches `measurements.json:863-874`: RTL `stageSelector: x=8, w=72 -> right=80`; `spriteSelector: x=84, w=402 -> right=486` (exact `4px` gap!).

3. **`buffered_input` Blur / `Shift+Tab` Commit + Undoer Reset + Sanitize (`crates/rw-gui/src/target_pane/widgets.rs:236-323`, `sprite_info.rs:275, 418, 470`)**
   - **Root cause**: `widgets.rs:246` checked `ui.memory(|m| m.has_focus(id))`. On the frame a user clicks outside or presses `Tab`/`Shift+Tab`, egui has already transferred focus away BEFORE `buffered_input` executes, so `has_focus(id)` is `false` and lines 250-256 overwrite the buffer with the old `display` string BEFORE `TextEdit` reports `lost_focus()`!
   - **Exact fix in `widgets.rs:236-323`**:
     ```rust
     #[derive(Clone, Default)]
     struct BufferedState {
         value: String,
         dirty: bool,
         last_display: String,
     }
     ```
     - Check focus across previous + current frame:
       ```rust
       let was_focused = ui.memory(|m| m.has_focus(id) || m.had_focus_last_frame(id));
       ```
     - Load `state = ui.data_mut(|d| d.get_temp::<BufferedState>(data_id).unwrap_or_else(|| BufferedState { value: display.to_owned(), dirty: false, last_display: display.to_owned() }))`.
     - If `!was_focused`:
       - If `state.last_display != display`: clear the `TextEdit` undoer so Ctrl+Z cannot undo into a previously selected sprite's value:
         ```rust
         if let Some(mut edit_state) = egui::TextEdit::load_state(ui.ctx(), id) {
             edit_state.clear_undoer();
             egui::TextEdit::store_state(ui.ctx(), id, edit_state);
         }
         ```
       - Sync `state.value = display.to_owned(); state.last_display = display.to_owned(); state.dirty = false;`.
     - Render `TextInput` against `&mut state.value`; strip `\r` and `\n` if `response.changed()`:
       ```rust
       if response.changed() {
           if state.value.contains(['\r', '\n']) {
               state.value.retain(|c| c != '\r' && c != '\n');
           }
           state.dirty = true;
       }
       ```
     - Handle arrow-key stepping (`stepped` sets `state.dirty = true`).
     - Compute `let entered = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));` and `let blurred = response.lost_focus();`.
     - **Commit rule**:
       ```rust
       let mut submitted = None;
       if !disabled && (entered || blurred || stepped) && state.dirty {
           submitted = Some(state.value.clone());
           state.dirty = false;
           if let Some(mut edit_state) = egui::TextEdit::load_state(ui.ctx(), id) {
               edit_state.clear_undoer();
               egui::TextEdit::store_state(ui.ctx(), id, edit_state);
           }
       }
       ```
       Why the `state.dirty` guard matters: clicking into `x` (displaying `"12"` for `12.34`) and blurring without typing will **not** overwrite `12.34` with `12`, while typing `"42"` + clicking outside OR typing `"-33"` + pressing `Shift+Tab` immediately commits!
     - Expose `pub entered: bool` on `BufferedEvents` (in addition to `submitted: Option<String>`, `focused`, `clicked`) so `sprite_info.rs` knows when `Enter` specifically triggered submission.
   - **Numeric sanitization (`sprite_info.rs:275, 418, 470`)**:
     - Before emitting `setSpriteInfo` JSON for `x`, `y`, `size`, `direction`, validate `parsed.is_finite()` (rejects `"NaN"`, `"inf"`, `"-Infinity"`, preventing `[{"x":NaN}]` JSON `SyntaxError` seen in `report-part2.json:15-26`!).

4. **Direction Dial `Enter` (`crates/rw-gui/src/target_pane/sprite_info.rs:469-482, 615-617`)**
   - When `events.entered` is true on the direction `buffered_input` (or when `Enter` is pressed while the direction popover is open), set `close_popover = true` so the direction dial closes cleanly after committing.

5. **`Show` / `Hide` Toggle Buttons Focus Ring & `Space`/`Enter` (`crates/rw-gui/src/target_pane/widgets.rs:380-438`)**
   - Upstream `reference/scratch-gui/src/components/toggle-buttons/toggle-buttons.css:41-65`:
     - `.button:focus::before` draws an inset/outline ring (`1px solid $looks-secondary`, outer 4px corner radius on first/last button).
     - `.button:active` fills with `$looks-transparent` (`theme.looks_transparent()`).
   - In `widgets.rs:380-438`:
     - Add `Sense::click()` (already focusable) and trigger click on `response.clicked() || (response.has_focus() && ui.input(|i| i.key_pressed(Key::Space) || i.key_pressed(Key::Enter)))`.
     - If `response.is_pointer_button_down_on()`: paint `theme.looks_transparent()` fill before icon.
     - If `response.has_focus()`: stroke focus ring `Stroke::new(1.5, theme.looks_secondary)` with matching left/right outer `CornerRadius { nw/sw: 4 }` or `{ ne/se: 4 }` (RTL-aware).

6. **Selected Stage 4px Halo Clipping & Dark-Mode Selected Text (`crates/rw-app/src/lib.rs:711`, `crates/rw-gui/src/target_pane/stage_selector.rs:31-42, 100`, `selector_item.rs:130`)**
   - `rw-app/src/lib.rs:711`: `component_ui(ui, target_wrapper, ...)` clips strictly to `target_wrapper`, slicing off the 4px `rect.expand(4.0)` selected Stage halo at top/right (LTR) or top/left (RTL)!
   - Fix in `rw-app/src/lib.rs:711`: use a child UI whose `clip_rect` is `target_wrapper.expand2(vec2(4.0, 4.0)).intersect(ui.clip_rect())` (leaving `max_rect(target_wrapper)` unchanged for layout!).
   - In `stage_selector.rs:31-42`: ensure the painter used for the `rect.expand(4.0)` halo uses the parent `ui.painter()` (not a rect-clipped `painter_at(rect)`).
   - In `stage_selector.rs:100` & `selector_item.rs:130`: when `selected`, draw header/name text in `Color32::WHITE` (not `theme.ui_white`, which is `#111111` in dark mode!).

7. **Sprite List Visible Scrollbar, `8px` Bottom Padding & Modal Scroll Guard (`crates/rw-gui/src/target_pane/sprite_list.rs:63-80`)**
   - `sprite_list.rs:63`: change bottom padding from `MARGIN` (`4px`) to `8.0` (`sprite-selector.css:67-70`: `padding-top: 4px; padding-bottom: 8px`):
     ```rust
     let content_h = MARGIN + rows as f32 * ROW_HEIGHT + 8.0;
     ```
   - Gate manual wheel scrolling (`sprite_list.rs:68-77`) on `!state.modals.any_modal_open()` AND `!ui.ctx().is_pointer_over_area()`? More accurately: check `ui.rect_contains_pointer(rect) && !state.modals.any_modal_open()` (fixes `suite3_scroll_report.json:26,32` where wheel events scrolled `sprite_list` through an open modal!).
   - Draw a visible interactive scrollbar when `max_scroll > 0.0` (thin 6px rounded track/thumb on the trailing edge — right in LTR, left in RTL — with pointer drag support so 100-sprite lists show scroll position and are mouse-draggable, matching browser `overflow-y: scroll`).

8. **Stage Selector Hover Propagation, Inset Shadow & Sprite Thumbnail Drop-Shadow**
   - `stage_selector.rs:25`: `action_menu::show` allocates an interactive FAB inside `stage_rect`, causing `response.hovered()` to become `false` when hovering the Backdrop FAB. Fix:
     ```rust
     let hovered = response.hovered() || ui.rect_contains_pointer(rect);
     ```
   - `stage_selector.rs:120-126`: draw `inset 0 0 4px rgba(0,0,0,0.15)` inside `thumb_box` (`stage-selector.css:92`, `measurements.json:717`) via concentric inset strokes (1px alpha 38, 2px alpha 20, 3px alpha 10 inside `thumb_box.shrink(1.0)`).
   - `selector_item.rs:93-101`: when `options.selected || hovered`, paint a subtle `0 0 2px rgba(0,0,0,0.15)` drop-shadow behind the sprite image (`sprite-selector-item.css:36-38`) — e.g. tinted/expanded 1px soft silhouette or `Shadow { offset: [0,0], blur: 2, spread: 0, color: Color32::from_black_alpha(38) }` behind the thumbnail rect.

---

## Workstream 4 — Asset List, Reorder Sync & 1024px Narrow Flex Shrink

### Exact Changes

1. **`emitTargetsUpdate()` after reorder & duplicate (`web/host.js:468-469`, `web/assets.js:290-296`)**
   - Upstream `reference/scratch-vm/src/virtual-machine.js:1838-1867` calls `emitProjectChanged()` in `reorderCostume`/`reorderSound` but does **not** call `vm.emitTargetsUpdate()`, leaving Rust's UI stale (`w3-target-asset-reorder-actionmenu/report.json:127,196,306,327`).
   - **`web/host.js:468-469`**:
     ```js
     reorderCostume: (...args) => {
         const ok = vm.reorderCostume(...args);
         if (ok) vm.emitTargetsUpdate();
         return ok;
     },
     reorderSound: (...args) => {
         const ok = vm.reorderSound(...args);
         if (ok) vm.emitTargetsUpdate();
         return ok;
     },
     ```
   - **`web/assets.js:290-296`** (`duplicateAsset`): call `vm.emitTargetsUpdate()` after `vm.reorderCostume` + `target.setCostume` (for costumes) and after `vm.reorderSound` (for sounds).

2. **Sync `asset_selection` with external `setCostume` & Auto-Select Newly Added Sound (`crates/rw-app/src/lib.rs:180-202, 615-635`, `crates/rw-gui/src/modals/library.rs:1342-1359`, `crates/rw-gui/src/asset_list.rs:165-178`)**
   - **Costumes (`rw-app/src/lib.rs:180-202, 615-635`)**:
     - Currently `self.asset_selection[AssetKind::Costumes as usize]` overrides `target.current_costume` in `asset_list.rs:179-185`, so external `setCostume` (VM blocks, library add, paint, surprise, duplicate, reorder) never moves the highlight.
     - On `Event::TargetsUpdate` in `pump_events()` (`rw-app/src/lib.rs:180-202`): sync `self.asset_selection[AssetKind::Costumes as usize] = self.state.editing_target.as_ref().and_then(|id| self.state.targets.iter().find(|t| &t.id == id).map(|t| (id.clone(), t.current_costume)));`.
   - **Sounds (`P0-4` from `96bf552d`)**:
     - `scratch-vm` has no `currentSound` field, so `asset_selection[Sounds]` stays at index `0` after adding a sound from Sound Library (`library.rs:1342-1359`) or Surprise Sound (`asset_list.rs:165-178`)!
     - Fix: add a lightweight flag on `AppState` (or `RwApp`) — e.g. `pub select_last_sound_on_next_update: bool` on `AppState` (additive field in `rw-core/src/lib.rs`, default `false`).
     - Set `state.select_last_sound_on_next_update = true` in:
       1. `library.rs:1354-1358` (when selecting `LibraryKind::Sound`),
       2. `asset_list.rs` sound Surprise / Upload / Record actions (`action_menu` handler for `AssetKind::Sounds`).
     - In `rw-app/src/lib.rs:180-202` on `Event::TargetsUpdate`: if `self.state.select_last_sound_on_next_update` is true and the editing target's `sounds.len()` grew (or is non-empty), set `let idx = target.sounds.len() - 1; self.asset_selection[AssetKind::Sounds as usize] = Some((target.id.clone(), idx)); self.sound.set_selected_index(idx); self.state.select_last_sound_on_next_update = false;`.

3. **`NARROW_WIDTH` Flex Shrink to `70px` at 1024px (`crates/rw-gui/src/asset_list.rs:50-56, 113-119`, `crates/rw-app/src/lib.rs:620`)**
   - In upstream CSS, `selector.css` `.wrapper { width: 80px; }` has default `flex-shrink: 1` while `paint-editor.css:29` `.paint-editor { min-width: 524px; }` + `1px` `.detail-area` border = `525px`. At 1024×768, `inner.width()` is `~595px`, so CSS flex-shrinks `.wrapper` from `80px` to **`70px`** (`595 - 525 = 70px`), leaving the Paint Editor unclipped.
   - Add `pub fn selector_width_for(ctx: &egui::Context, kind: AssetKind, inner_width: f32) -> f32` in `asset_list.rs`:
     ```rust
     pub fn selector_width_for(ctx: &egui::Context, kind: AssetKind, inner_width: f32) -> f32 {
         let base = selector_width(ctx);
         if kind == AssetKind::Costumes {
             const PAINT_MIN_WIDTH: f32 = 525.0; // 524px paint-editor + 1px detail border
             if inner_width - base < PAINT_MIN_WIDTH {
                 return (inner_width - PAINT_MIN_WIDTH).clamp(64.0, base);
             }
         }
         base.min(inner_width)
     }
     ```
   - Call `asset_list::selector_width_for(&ctx, kind, inner.width())` at `rw-app/src/lib.rs:620`. Keep `selector_width(&ctx)` for backward compatibility.

---

## Workstream 5 — ActionMenu FAB (`31fe99a7` P0-2, P0-3, P1-7, P1-10 + `96bf552d` P0-3, P1-6, P2-13)

### Exact Changes

1. **150ms Expand Curve, Clipped `more-buttons-outer`, Instant Post-Click Snap-Collapse & Stationary Leave Timer (`crates/rw-gui/src/target_pane/action_menu.rs:19-20, 72-190`)**
   - **Expand curve (`action_menu.rs:19, 85-95`)**:
     - Upstream CSS transitions `max-height: 0 -> 1000px` over `1s`, so 3–4 buttons (`108–144px`) reveal in **~150ms** (`action-menu.css:79-91`).
     - Change `const ANIMATION_TIME: f32 = 0.15;` (matches 150ms reveal).
     - Paint the expanded drawer (`more-buttons`) using a clipped painter `let drawer_painter = ui.painter().with_clip_rect(menu_rect.intersect(ui.clip_rect()));` and animate `menu_rect` height from `0.0` to `total_h` smoothly via `factor` (`animate_bool_with_time_and_easing` with cubic ease-out), translating the button stack inside `menu_rect` instead of popping discrete buttons one-by-one!
   - **Instant post-click snap-collapse (`action_menu.rs:78-90, 155-185`)**:
     - Root cause (`w3-libraries-deep/followup.json:187-188`): clicking sets `state.open = false; state.force_hidden = true;`, then on the next frame line 80 clears `force_hidden = false` while `animate_bool_with_time` is still at `~0.98`, causing the drawer to flash back open for ~900ms!
     - Fix: on any main or secondary button click:
       ```rust
       state.open = false;
       state.close_at = None;
       state.force_hidden = true;
       // Immediately snap ONLY this menu's animation to 0.0 (do not call ctx.clear_animations()!)
       let _ = ui.ctx().animate_bool_with_time(id.with("open"), false, 0.0);
       ```
       And clear `state.force_hidden = false` only when `!hovered` (pointer leaves the FAB), matching upstream `setForceHidden(true)` -> `handleMouseLeave -> setForceHidden(false)`!
   - **Stationary mouse-leave auto-collapse repaint (`P1-6`, `action_menu.rs:116-125`)**:
     - Currently `state.close_at = Some(now + CLOSE_DELAY)` schedules NO repaint, so leaving the FAB and keeping the cursor still leaves the menu stuck open forever (`rwStillOpenAfterLeave700msStationary: true`).
     - Fix: whenever `state.open && state.close_at.is_some()`:
       ```rust
       if let Some(deadline) = state.close_at {
           let remaining = (deadline - now).max(0.0);
           if remaining == 0.0 {
               state.open = false;
               state.close_at = None;
           } else {
               ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(remaining));
           }
       }
       ```

2. **Stage & Sprite Paint / Surprise / Upload Auto-Switch & Default `"pop"` Sound (`P0-3`, `P2-13`)**
   - **`web/asset-actions.js:23-33` (`paintNewSprite`)**:
     - Upstream `containers/target-pane.jsx:119-130` creates an empty sprite named `"Sprite1"` (localized / auto-numbered by `vm.addSprite`) with **both** an empty SVG costume AND the default `"pop"` sound (`soundLibrary[0]` / pop md5ext `83a9787d4cb6f3b7632b4ddfebf74367.wav`, rate 48000, sampleCount 1123). Add the default `"pop"` sound to `emptySprite` in `web/asset-actions.js:23-33` and change `name: 'Sprite'` -> `name: 'Sprite1'`.
   - **`web/asset-actions.js:103` (`surpriseSprite`)**:
     - Upstream `containers/target-pane.jsx:112` filters out sprites tagged `'letters'` or `'numbers'`:
       ```js
       const filtered = sprites.filter(s => !s.tags?.includes('letters') && !s.tags?.includes('numbers'));
       ```
   - **`web/asset-actions.js:116-118` (`paintNewBackdrop`)**:
     - Upstream `containers/stage-selector.jsx:88-96` calls `vm.setEditingTarget(stage.id)` BEFORE adding the blank backdrop so the Stage is selected! Add `const stage = vm.runtime.getTargetForStage(); if (stage) vm.setEditingTarget(stage.id);` before adding the backdrop (and likewise in `uploadBackdrop` per `stage-selector.jsx:111-115`).
   - **Tab auto-switch in Rust (`crates/rw-gui/src/target_pane.rs:180-210`, `stage_selector.rs:165-190`)**:
     - Sprite FAB → **Paint** (`paintNewSprite`): set `state.tab = EditorTab::Costumes;`!
     - Sprite FAB → **Surprise** (`surpriseSprite`): set `state.tab = EditorTab::Code;`!
     - Stage FAB → **Paint** (`paintNewBackdrop`): set `state.tab = EditorTab::Costumes;`!
     - Stage FAB → **Upload** (`uploadBackdrop`): set `state.tab = EditorTab::Costumes;`!
     - Stage FAB → **Surprise** (`surpriseBackdrop`): do **NOT** change editing target or tab (`shouldActivateTab = false` in `stage-selector.jsx:99`).

3. **ActionMenu Tooltip Parity (`crates/rw-gui/src/target_pane/widgets.rs:587-636`)**
   - Upstream `reference/scratch-gui/src/components/action-menu/action-menu.css:135-200` + `measurements.json:940-957`:
     - Font: **Regular `13.0`px** (`TextStyle::gui(13.0)`, NOT bold `12.0`px!).
     - Text color: **`Color32::WHITE`** (NOT `theme.ui_white`, which is `#111111` in dark mode!).
     - Padding: **`21.0`px horizontal, `8.0`px vertical** (`padding: 8px 21px`).
     - Corner radius: **`4`** (`4px`).
     - Border: **`1px solid rgba(0, 0, 0, 0.1)`** (`Color32::from_black_alpha(26)`).
     - Box shadow: **`0 0 8px rgba(0, 0, 0, 0.25)`** (`egui::Shadow { offset: [0, 0], blur: 8, spread: 0, color: Color32::from_black_alpha(64) }`).
     - Arrow: **edge-anchored rotated 8×8 square** (`inset -4px`, center positioned directly ON `body.right()` for `Left` placement, `body.left()` for `Right`, `body.bottom()` for `Top` — NOT offset by `+ arrow/2` which created a detached floating diamond!). Draw order:
       1. Paint tooltip `Shadow` for `body`.
       2. Paint rotated 8×8 diamond centered on the edge (with outer 2 edges stroked `1px rgba(0,0,0,0.1)`).
       3. Paint `body` fill (`theme.looks_secondary`) + `1px` border (`rgba(0,0,0,0.1)`).
       4. Re-paint inner half of diamond fill (`theme.looks_secondary`) with NO border so the seam disappears seamlessly!
     - **Viewport clamping**: clamp `body` inside `ctx.content_rect().shrink(4.0)` (adjusting `body.min`/`body.max` while keeping the arrow aligned to the button center clamped within `[body.top() + 8.0, body.bottom() - 8.0]` or `[body.left() + 8.0, body.right() - 8.0]`).

4. **`paint-by-default` Keep Main FAB Icon Unchanged (`crates/rw-gui/src/target_pane/action_menu.rs:36-56`)**
   - Delete line 54 (`spec.main_icon = button.icon.clone();`)! Upstream `reference/scratch-gui/src/addons/addons/paint-by-default/userscript.js` swaps ONLY `title` and `main_action` (the click handler and tooltip text), leaving `spec.main_icon` intact.

5. **Arabic RTL Horizontal Flip of Main FAB Icons (`crates/rw-gui/src/target_pane/action_menu.rs:206`)**
   - Upstream `action-menu.css:63-65`: `[dir="rtl"] .main-icon { transform: scaleX(-1); }`.
   - When `rw_i18n::is_rtl()`, render `spec.main_icon` with `crate::stage_header::icons::paint_image_flipped(ui, egui::Image::new(spec.main_icon.clone()), icon_rect, Color32::WHITE)` (preserving `TexturePoll::Pending` repaint).

---

## Workstream 6 — Top-Level Cross-Target DragLayer & `shareCostumeToTarget` / `shareSoundToTarget`

### Root Cause
- `sprite_list.rs:227-245` and `asset_list.rs:380-389` paint their floating dragged item using the local clipped `ui.painter()`, so the dragged thumbnail disappears the instant the pointer leaves the list rect.
- Dropping a costume or sound onto another sprite tile or the Stage Selector does nothing; dropping a sprite outside `sprite_list` clamps to index `0` instead of cancelling (`w3-target-asset-reorder-actionmenu/report.json:494-503`).

### Exact Changes

1. **JS Host Wrappers (`web/host.js:468-475`)**
   - Add to `raw` methods in `web/host.js`:
     ```js
     shareCostumeToTarget: async (costumeIndex, targetId) => {
         await vm.shareCostumeToTarget(costumeIndex, targetId);
         vm.emitTargetsUpdate();
     },
     shareSoundToTarget: async (soundIndex, targetId) => {
         await vm.shareSoundToTarget(soundIndex, targetId);
         vm.emitTargetsUpdate();
     },
     ```
     (Calling `vm.emitTargetsUpdate()` is mandatory because upstream `scratch-vm`'s `shareCostumeToTarget` only calls `emitProjectChanged()`, not `emitTargetsUpdate()`!)

2. **Top-Level Unclipped `Order::Tooltip` DragLayer (`crates/rw-gui/src/target_pane/widgets.rs`, `crates/rw-app/src/lib.rs`)**
   - Define a shared drag preview payload stored in `ctx.data_mut` (temp data):
     ```rust
     #[derive(Clone)]
     pub struct DragPreview {
         pub source: Option<egui::ImageSource<'static>>,
         pub label: String,
     }
     ```
   - Whenever `sprite_list.rs`, `asset_list.rs`, or `backpack.rs` is actively dragging an item, publish `DragPreview` (and stop painting the clipped local floating tile in `sprite_list.rs:227-245` and `asset_list.rs:380-389`!).
   - In `rw-app/src/lib.rs` (at the end of `ui()`, right before modals): call `rw_gui::target_pane::show_drag_layer(&ctx, &theme)` which paints on `ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("rw-drag-layer")))` at pointer position, styled per `reference/scratch-gui/src/components/drag-layer/drag-layer.css`:
     - Card size: `min 50×50`, `max 80×80` (e.g. `64×64`), `4px` padding, `CornerRadius::same(8)`, fill `theme.ui_white`, stroke `Stroke::new(2.0, theme.looks_secondary)`, `Shadow { offset: [5, 5], blur: 5, spread: 0, color: Color32::from_black_alpha(38) }`.
     - Clear `DragPreview` when primary pointer is no longer down.

3. **Cross-Target Drop Handling & Out-of-Bounds Cancel (`sprite_list.rs`, `stage_selector.rs`, `asset_list.rs`)**
   - In `sprite_list.rs` & `stage_selector.rs`:
     - Detect active `DragAndDrop::payload::<AssetSource>(ctx)` (from `asset_list.rs`).
     - When pointer hovers over a sprite tile (`sprite_list.rs`) or the Stage Selector (`stage_selector.rs`) while dragging an `AssetSource` whose `target` differs (or any target for copy), paint the `.raised` drop highlight (`theme.drop_highlight` / `looks_secondary` 2px ring + slight scale/fill per `sprite-selector-item.css:15-18`).
     - On `pointer.button_released(Primary)` over that target:
       - If `asset.kind == AssetKind::Costumes`: send `raw("shareCostumeToTarget", json!([asset.index, target.id]))`.
       - If `asset.kind == AssetKind::Sounds`: send `raw("shareSoundToTarget", json!([asset.index, target.id]))`.
       - Clear `DragAndDrop` payload and trigger subtle target-received bounce/repaint!
   - **Out-of-bounds reorder cancel**:
     - In `sprite_list.rs:248-262` and `asset_list.rs:391-405`: only emit `reorderTarget` / `reorderCostume` / `reorderSound` if the release `pointer` is inside `rect` (the list bounds). If released outside `rect`, cancel the drag without reordering!

---

## Workstream 7 — Backpack (`crates/rw-gui/src/backpack.rs`, `crates/rw-gui/src/target_pane/{widgets,selector_item}.rs`)

### Exact Changes

1. **Standard TurboWarp Context Menu (`backpack.rs:448-467`, `widgets.rs:515-580`)**
   - Replace egui's default unstyled `response.context_menu(|ui| ...)` at `backpack.rs:448-467` with TurboWarp's styled context menu (`context-menu.css`: `ui_white` bg, `1px solid ui_black_transparent` border, `0 0 5px $shadow`, `min-width: 130px`, `4px` radius, `bordered` separator above delete, orange `$error-primary` delete hover with white text!).
   - Because Backpack dispatches via `enqueue(ctx, ...)` rather than `rt.send(Command)`, add a thin generic helper in `crates/rw-gui/src/target_pane/widgets.rs` alongside `show_context_menu`:
     ```rust
     pub fn show_context_menu_with(
         ctx: &egui::Context,
         theme: &Theme,
         on_select: impl FnOnce(Command),
     )
     ```
     (existing `show_context_menu` delegates to `show_context_menu_with(ctx, theme, |cmd| rt.send(cmd))`), OR pass a `Command::Raw { method: "backpack:rename", args_json }` / handle Backpack's own menu state via a shared `paint_styled_context_menu(ctx, theme, pos, &entries) -> Option<usize>` helper in `widgets.rs`!
   - On secondary click on a backpack item (`backpack.rs:448`): open the styled context menu with:
     - If `item.kind != Kind::Sprite`: **`rw_i18n::t("tw.spriteSelectorItem.rename", "rename")`** (`bordered: false, dangerous: false`) — fixes the wrong `"gui.spriteSelectorItem.contextMenuRename"` key at `backpack.rs:452`!
     - Always: **`rw_i18n::t("gui.spriteSelectorItem.contextMenuDelete", "delete")`** (`bordered: item.kind != Kind::Sprite, dangerous: true`).

2. **Styled Rename Modal (`backpack.rs:482-506`)**
   - Replace raw `egui::Modal::new(...).show(...)` + unstyled `ui.button(...)` at `backpack.rs:482-506` with `crate::modals::frame::modal(ctx, theme, "rw-backpack-rename", &ModalSpec::new(t("tw.backpack.rename", "New name:")).width(360.0), ...)` styled identically to `crates/rw-gui/src/modals/prompt.rs` (accent header bar, rounded `TextInput` pill with focus ring, styled Cancel & OK buttons, Enter to commit, Escape / backdrop / × to cancel)!
   - Pass `&Theme` into `self.rename_dialog(&ctx, theme)` at `backpack.rs:297`.

3. **Styled `"More"` Button (`backpack.rs:469-476`)**
   - Replace unstyled `ui.button(t("gui.backpack.more", "More"))` at `backpack.rs:472` with `backpack.css:90-101`:
     - Measure text with `TextStyle::gui(13.6).bold()`.
     - Button size = `text_size + vec2(16.0, 16.0)` (`padding: 8px`), outer margin `8px` (`margin: 0.5rem`).
     - Fill `theme.looks_secondary`, `CornerRadius::same(8)`, text color `Color32::WHITE`, `.on_hover_cursor(egui::CursorIcon::PointingHand)`.

4. **Arabic RTL Closed Header Corner, RTL List Border & RTL Right-to-Left Card Flow (`backpack.rs:266-275, 310-316, 398`)**
   - **Closed/open header corner (`backpack.rs:266-275`)** — verified directly by `verify_batches.mjs:4757-4758`:
     ```rust
     let rtl = rw_i18n::is_rtl();
     ui.painter().rect(
         header,
         CornerRadius {
             nw: if rtl { 8 } else { 0 },
             ne: if rtl { 0 } else { 8 },
             sw: 0,
             se: 0,
         },
         theme.ui_white,
         Stroke::new(1.0, theme.ui_black_transparent),
         StrokeKind::Inside,
     );
     ```
   - **List side border (`backpack.rs:310-316`)**:
     ```rust
     let border_x = if rtl { rect.left() + 0.5 } else { rect.right() - 0.5 };
     ui.painter().line_segment(
         [pos2(border_x, rect.top()), pos2(border_x, rect.bottom())],
         Stroke::new(1.0, theme.ui_black_transparent),
     );
     ```
     Also ensure the list container has transparent background (showing `$ui-secondary`) while the header uses `theme.ui_white` fill + `theme.ui_black_transparent` border (never `ui_white` as a border stroke).
   - **RTL right-to-left card flow (`backpack.rs:397-478`)**:
     - When `rtl` is true, lay out horizontal rows with `egui::Layout::right_to_left(Align::Center)` (or explicit `x` decrementing from `row_rect.right() - MARGIN - TILE.x`, matching `measurements.json:1169-1191` where RTL items sit at `x = 1211, 1139, 1067`)!

5. **Card Hover Background (`$ui-primary`), `100%` Opacity Details Text & `ui_white` Card Border Check (`backpack.rs:412-435`, `selector_item.rs:66-78, 152-158`)**
   - **Root cause**: `backpack.rs:413` painted `theme.ui_primary`, then `selector_item.rs:66-71` painted `theme.ui_white` over it on hover! Also `selector_item.rs:152-158` applied `alpha = 204` (80%) to `details`, whereas upstream `sprite-selector-item.css:70, 85-88` keeps details text at **100% opacity** (`theme.text_primary`, alpha `255`).
   - Add `pub hover_fill: Option<Color32>` (default `None`, using `theme.ui_white` when `None`) to `selector_item::ItemOptions` — set `hover_fill: Some(theme.ui_primary)` in `backpack.rs:414-425` so Backpack cards keep `$ui-primary` on both idle and hover (`backpack.css:85-88`)!
   - In `selector_item.rs:152-158`: remove `.gamma_multiply` / alpha `204` so unselected `detail_color` is `theme.text_primary` at **100% opacity** (and `Color32::WHITE` when selected).
   - In `backpack.rs:412`: use `ui.painter()` clipped to `tile` (or expand by `0.0` with `StrokeKind::Inside` — already `Inside` in `selector_item.rs:73-78`) and confirm dark-mode border uses `theme.ui_black_transparent` (not hardcoded white/black).

6. **Dynamic CJK/Arabic Header Height (`backpack.rs:20, 236-263`)**
   - Replace hardcoded `const HEADER_HEIGHT: f32 = 26.0;` with:
     ```rust
     fn header_height(ctx: &Context) -> f32 {
         let label = t("gui.backpack.header", "Backpack");
         let text_h = text::measure(ctx, &label, TextStyle::gui(FONT_SIZE)).y.ceil();
         // 4px top + 4px bottom padding + 2px top/bottom border = 10px
         (text_h + 10.0).max(26.0)
     }
     ```
     Update `Backpack::height(&self, ctx, settings)` and `list_rect` / `header` rect calculations to use `header_height(ctx)`.

7. **Forget Backpack Thumbnail Images (`backpack.rs:292, 464, 515`)**
   - Add `fn forget_contents_images(ctx: &Context, contents: &Contents)`:
     ```rust
     for item in &contents.items {
         ctx.forget_image(&format!("bytes://backpack/{}.png", item.id));
     }
     ```
   - Call it when:
     - collapsing the backpack (`backpack.rs:292`, before `self.contents = Contents::default()`),
     - replacing `self.contents` on refresh (`backpack.rs:515`, forget IDs no longer in the new `contents`),
     - deleting a single item (`backpack.rs:464`, `ctx.forget_image(&format!("bytes://backpack/{}.png", item.id))`).

---

## Workstream 8 — Asset & Extension Libraries (`library.rs`, `frame.rs`, `modals.rs`, `rw-core/src/modals.rs`)

### Exact Changes

1. **`ctx.forget_image` on Library Close & Select (`crates/rw-gui/src/modals/library.rs:163-175, 763-777, 952-965, 1254-1362`)**
   - Root cause (`stress-v2-telemetry.json:1106-1112, 1274-1280`): opening/closing libraries leaked `+183..219` WebGPU textures (`+18.4 MB`) because `egui_extras` caches every loaded CDN/gallery/icon URI permanently.
   - Maintain a thread-local `LOADED_LIBRARY_URIS: RefCell<HashSet<String>>` in `library.rs`.
   - Whenever `ordinary_item` (`library.rs:764, 774`) or `featured_item` (`library.rs:953, 960, 988`) paints an image URI (remote CDN `https://...`, gallery URL, or `bytes://...`), insert that URI into `LOADED_LIBRARY_URIS`.
   - Add `fn forget_library_images(ctx: &egui::Context)` that drains `LOADED_LIBRARY_URIS` and calls `ctx.forget_image(&uri)` for every tracked URI.
   - Call `forget_library_images(ctx)` in BOTH:
     - `if frame.close` (`library.rs:163-175`), and
     - `select(ctx, state, rt, theme, kind, &item)` (`library.rs:1254-1362`, right before `state.modals.close()`).

2. **Escape Closes Library Modals (`crates/rw-gui/src/modals/library.rs:136-175`, `crates/rw-gui/src/modals/frame.rs:325-327`)**
   - Root cause: when `library-search` (`TextInput`, `library.rs:416-425`) has focus, `egui::TextEdit` consumes `Key::Escape` to surrender focus before `frame.rs:325` calls `response.should_close()`, so Escape fails to close the library modal in 1 keypress.
   - Fix in `library.rs:136-163`:
     - Check whether this Library modal is the **topmost** modal: `let is_top = state.modals.top() == Some(ModalKind::Library(kind));`.
     - **Before** calling `frame::modal(...)`, check `let escape_pressed = is_top && !ctx.any_popup_open() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));`.
     - Treat `if frame.close || escape_pressed` as closing the library (stopping any active sound preview, calling `on_extension_library_closed()`, calling `forget_library_images(ctx)`, and `state.modals.close()`).
     - Note: because `is_top` is `false` when `ModalKind::Confirm` is stacked on top of `LibraryKind::Extension`, Escape still closes ONLY the Confirm modal first!

3. **P0-1 Sound Library Hover Edge & P1-5 Search Change Stops Preview (`crates/rw-core/src/modals.rs`, `crates/rw-gui/src/modals/library.rs:426-429, 824-834`)**
   - Root cause (`verify_batches.mjs:4697-4716`, `w3-libraries-deep/followup.json:4-49`): `library.rs:829` checked `image_resp.hovered() && lib.playing != Some(data_index)`. When `Event::SoundPreviewEnded` cleared `lib.playing = None`, the stationary pointer immediately re-triggered `Action::Play` in an infinite loop (5 replays in 1.8s!).
   - Add `pub last_hovered_sound: Option<usize>` to `LibraryUiState` (`crates/rw-core/src/modals.rs`, reset to `None` in `open_library`).
   - In `library.rs:582` (`grid()`): track `let mut hovered_sound_now: Option<usize> = None;`.
   - In `ordinary_item` (`library.rs:823-834`):
     ```rust
     let image_resp = ui.interact(
         image_container,
         ui.scope_id().with(("sound-hover", favorite_copy, data_index)),
         Sense::hover(),
     );
     if image_resp.hovered() {
         *hovered_sound_now = Some(data_index);
         if lib.last_hovered_sound != Some(data_index) {
             *action = Some(Action::Play(data_index));
         }
     } else if lib.last_hovered_sound == Some(data_index) && !play_resp.hovered() {
         if lib.playing == Some(data_index) {
             *action = Some(Action::Stop);
         }
     }
     ```
     And after the grid loop (`library.rs:634`):
     - If `lib.last_hovered_sound.is_some() && hovered_sound_now.is_none() && lib.playing.is_some()` (e.g. card scrolled/filtered out under stationary cursor): `*action = Some(Action::Stop);`.
     - Update `lib.last_hovered_sound = hovered_sound_now;`.
   - **P1-5 (`library.rs:426-429` & `455-458`)**: when `response.changed()` on search input OR clear `×` is clicked, stop any active preview:
     ```rust
     if response.changed() {
         lib.scroll_to_top = true;
         lib.selected_tag = "all".to_string();
         if lib.playing.is_some() {
             lib.playing = None;
             *action = Some(Action::Stop);
         }
         lib.last_hovered_sound = None;
     }
     ```

4. **P0-2 Sprite Library Hover Repaint Timer & Pending Fallback (`crates/rw-gui/src/modals/library.rs:753-777, 875-891`)**
   - **Hover repaint timer (`library.rs:753-761`)**:
     ```rust
     if hovered && item.icons.len() > 1 {
         if lib.hovered != Some(data_index) {
             lib.hovered = Some(data_index);
             lib.icon_index = 1;
             lib.next_rotate_at = time + 0.3;
         } else if time >= lib.next_rotate_at {
             lib.icon_index = (lib.icon_index + 1) % item.icons.len();
             lib.next_rotate_at = time + 0.3;
         }
         let wait = (lib.next_rotate_at - time).clamp(0.016, 0.3);
         ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
     } else if hovered && lib.hovered != Some(data_index) {
         lib.hovered = Some(data_index);
         lib.icon_index = 0;
     }
     ```
   - **No white flash on `TexturePoll::Pending` (`library.rs:766-776, 875-891`)**:
     - Store `last_ready_url: Option<String>` per hovered card (or pass `fallback_url: Option<&str>` = base costume URL `item.md5ext` / last ready URL in `lib.last_sprite_icon_url`) into `paint_library_thumbnail(ui, image_container, primary_url, fallback_url)`.
     - Inside `paint_library_thumbnail`:
       - Try `egui::Image::new(primary_url).load_for_size(ui.ctx(), rect.size())`.
       - On `Ok(TexturePoll::Ready { texture })`: paint it and record `primary_url` as last ready URL.
       - On `Ok(TexturePoll::Pending { .. })`: call `ui.ctx().request_repaint()` AND paint `fallback_url` if `Ready`! Eliminates all 3 white flashes measured in `w3-libraries-deep/report.json:315-397` (`rwDelayWhiteFlashes: 3 -> 0`).

5. **Rotating Loading Spinner (`crates/rw-gui/src/modals.rs:187-203`)**
   - Upstream `reference/scratch-gui/src/components/spinner/spinner.css`: rotates 360° continuously (`1s linear infinite`).
   - Replace static `-FRAC_PI_4` start angle in `paint_spinner` (`crates/rw-gui/src/modals.rs:187-203`):
     ```rust
     let time = painter.ctx().input(|i| i.time);
     let start = (time as f32 * std::f32::consts::TAU) % std::f32::consts::TAU;
     // Draw ~90 deg arc (e.g. FRAC_PI_2 across 12 segments) starting at `start`
     ...
     painter.ctx().request_repaint();
     ```
     Matches `verify_batches.mjs:4667-4680` (`spinnerVisible && spinnerChangedPx >= 20` over 250ms).

6. **Extension Link Click Guard, Dark Mode 75% Alpha, Gallery Card Layout/Stretching/RTL & Confirm Modal i18n (`library.rs:188-192, 650, 700-706, 897-1237`)**
   - **Extension link click guard (`library.rs:1074-1076, 1175-1177, 1194-1196, 1233-1235`)**:
     - Track `let mut link_clicked = false;`. Set `link_clicked = true;` whenever any `credit-link`, `docs-link`, or `sample-link` is clicked.
     - Guard line 1233: `if !link_clicked && resp.clicked() { *action = Some(Action::Select(data_index)); }`.
   - **P2-13 `credit-link` egui ID (`library.rs:1070`)**:
     - Change `ui.scope_id().with(("credit-link", data_index, idx))` -> `ui.scope_id().with(("credit-link", favorite_copy, data_index, idx))` to avoid ID collisions between favorites section and main grid.
   - **P1-7 Dark Mode 75% alpha (`library.rs:650, 1114, 1146`)**:
     - Replace hardcoded `Color32::from_rgba_unmultiplied(87, 94, 117, 191)` with `let muted_text = pal.text_primary.gamma_multiply(0.75);` (or `Color32::from_rgba_unmultiplied(pal.text_primary.r(), pal.text_primary.g(), pal.text_primary.b(), 191)`).
   - **P1-8 Gallery card section order, row stretching & Arabic RTL**:
     - **Section order** (`reference/scratch-gui/src/components/library-item/library-item.jsx:93-203` & `library-item.css:192-204`):
       1. Title + Description (`featured-extension-text`)
       2. `Documentation` ↔ `Sample project` (`extension-links`: `display: flex; justify-content: space-between; width: 300px; padding: 0 20px 16px 20px; opacity: 0.75; font-size: 16px;`) — place **BEFORE** `Created by:`!
       3. `Created by: ...` (`extension-links`: `16px` font, `75%` opacity, **wrapped** across lines within `FEATURED_TEXT_WIDTH` instead of truncating at `cx + name_w > max_x`! Update `featured_height` at `library.rs:911-913` to measure wrapped credit lines dynamically).
       4. `Requires` / `Collaboration with` (`featured-extension-metadata`).
     - **Row height stretching (`library.rs:662-716`)**: track `row_start = placed.len()` for each row in `place_cells`; when wrapping to the next row (and after the loop), stretch every `placed[row_start..]` cell's `outer.max.y = outer.min.y + row_height` (matches `library-item.css:26-28`: `.library-item-extension { align-self: stretch; }`).
     - **Arabic RTL alignment (`library.rs:1021-1032, 1036-1198`)**:
       - Description: align right (`name_rect.right() - description.size.x` or right-aligned multi-line layout when `rtl`).
       - `Documentation` ↔ `Sample project`: in RTL, `Documentation` aligns to the right (`inner.right() - 20.0`) and `Sample project` to the left (`inner.left() + 20.0`); in LTR, `Documentation` left and `Sample project` right (`justify-content: space-between`).
       - `Created by:`: flow right-to-left starting at `inner.right() - 20.0` when `rtl`.
   - **P1-9 Extension Confirm Modal duplicate i18n key (`library.rs:188-192`)**:
     - Upstream `containers/extension-library.jsx` uses browser `confirm(intl.formatMessage(messages.confirmIncompatibleExtension))`, so there is NO separate TW title key — use `title: rw_i18n::t("tw.confirmIncompatibleExtension.title", "Are you sure?")` (falls back to `"Are you sure?"` cleanly instead of duplicating the full warning paragraph as the modal title!).

7. **P2-10..12 Cursors, Tag Pills Font, `RemovedTrademarks` on Empty Search & Search Focus Ring (`frame.rs:220`, `library.rs:389-390, 443, 483, 513, 574-575, 735, 938`)**
   - **`PointingHand` cursor**: chain `.on_hover_cursor(egui::CursorIcon::PointingHand)` on:
     - `frame.rs:220` (`modal-back` button),
     - `frame.rs:273` (`modal-help` button) & `frame.rs:345` (`close_button`),
     - `library.rs:443` (`library-search-clear` `×`),
     - `library.rs:513` (`library-tag` pills),
     - `library.rs:735` (`ordinary_item` card) & `library.rs:802` (`sound-play` button),
     - `library.rs:938` (`featured_item` card, unless `item.disabled`).
   - **Tag pills font (`library.rs:483`)**: change `TextStyle::gui(16.0)` -> `TextStyle::gui(14.0)` (matches `library.css:30` `.filter-bar { font-size: .875rem; }` = `14px`). Also use `Color32::WHITE` for tag label text (`library.rs:527`: `tag-button.css:7` `color: white`, NOT `pal.ui_white` which is dark in dark mode!).
   - **`RemovedTrademarks` note (`library.rs:574-575, 640-652`)**:
     - Show `has_note = matches!(kind, LibraryKind::Sprite | LibraryKind::Costume)` **even when `cells.is_empty()`** (matches `w3-libraries-deep/report.json:21-24`), and draw a `2px` horizontal separator (`pal.ui_black_transparent`) above the note when `!cells.is_empty()`.
   - **Search input focus ring (`library.rs:389-390`)**:
     - Upstream `filter.css:35-37`: `.filter:focus-within { box-shadow: 0 0 0 .25rem $looks-transparent; }`.
     - When `search_focused` is true, paint `ui.painter().rect_filled(filter_rect.expand(4.0), FILTER_HEIGHT / 2.0 + 4.0, theme.looks_transparent())` right behind `filter_rect`!

---

## 9. Verification Alignment (`scratch/w3-verify-suite/verify_batches.mjs`)

| `verify_batches.mjs` Check | Assertion & Coordinates | Covered By |
|---|---|---|
| `b10_buffered_input_and_small_stage_info` (A1) | Click `x` `(1043, 516)`, type `"42"`, click outside `(450, 300)` without Enter → `sprite.x === 42` | Workstream 3.3 (`buffered_input` `had_focus_last_frame` + `dirty`) |
| `b10_buffered_input_and_small_stage_info` (A2) | Click `y` `(1145, 516)`, type `"-33"`, press `Shift+Tab` → `sprite.y === -33` | Workstream 3.3 (`buffered_input` `lost_focus()` commit) |
| `b10_buffered_input_and_small_stage_info` (B) | Click Small Stage `(1180, 70)` → white Sprite Info card height `90..99px` (`~97px`), `< 8` dark overlap px at `row2` (`ShowDirection` absent) | Workstream 3.1 (`StageSizeMode::Small` 2-row `97px`, hides Show/Size/Direction) |
| `b10_sound_lib_hover_spinner_and_backpack_rtl` (B) | Open Extension Library `(30, 665)` with 1.5s delayed gallery → spinner visible & `spinnerChangedPx >= 20` over 250ms | Workstream 8.5 (`paint_spinner` time-based `TAU` rotation + `request_repaint()`) |
| `b10_sound_lib_hover_spinner_and_backpack_rtl` (A) | Open Sound Library, hover card 0 `(150, 250)` stationary for 2.2s → `playSoundPreview` called **exactly 1 time** | Workstream 8.3 (`last_hovered_sound` edge trigger) |
| `b10_sound_lib_hover_spinner_and_backpack_rtl` (C) | `?locale=ar` → Stage on left (`x < 100`), Backpack closed header top-left (`nw`) rounded (`b - r >= 10`), top-right (`ne`) square (`b - r < 10`) | Workstream 7.4 (`CornerRadius { nw: 8, ne: 0 }` in RTL) |

### Post-Implementation Verification Commands
1. `cargo build` (native)
2. `cargo build --target wasm32-unknown-unknown -p rw-app --lib` (wasm32)
3. `cargo clippy --workspace --all-targets`
4. `cargo test --workspace`
5. Rebuild web bundle & run `node scratch/w3-verify-suite/verify_batches.mjs --batch 10` (plus targeted re-checks on 100-sprite thumbnail load, `costumeListScroll200` `getImageData` count, and library open/close texture leak count).
