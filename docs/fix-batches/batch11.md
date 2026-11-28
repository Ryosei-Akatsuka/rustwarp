# RustWarp Wave 3 — Batch 11 Architectural Spec & Parity Blueprint

**Scope:** Remaining 27 Bundled Addons Complete Parity, `addons.html` Idle GPU & `themed_icon` Cache Fix, plus `verify_batches.mjs --suite=batch11` Regression Fixes (`editor-number-arrow-keys` & `hide-stage` state leak).  
**Target Verification:** `verify_batches.mjs --suite=batch11` (100% PASS) + full TurboWarp 81/81 bundled addon parity (native + `wasm32-unknown-unknown`).  
**Reference Sources:** `/Users/dia/.t3/projects/rustwarp/reference/scratch-gui/src/addons/addons/*` and `reference/scratch-blocks/media/*`.

---

## 0. Verification Contract (`verify_batches.mjs --suite=batch11`)

Every assertion in `verify_batches.mjs:4816-5151` (`b11_addons_dark_and_menu_fixes`) MUST pass cleanly:

| Part | Scenario (`verify_batches.mjs`) | Exact Pass Condition | Root Cause(s) & Section |
|---|---|---|---|
| **A** | `editor-colored-context-menus` + `editor-theme3` (`text: "colorOnWhite"`) right-click on `b11_move` (`L4873-4920`) | `menuDiff.bbox` non-null (`>=60×40`) AND `contrastingTextPx >= 80` (`|r-bgR|+|g-bgG|+|b-bgB| > 75`) | `crates/rw-blocks/src/widgets.rs:969-975` hardcodes `Color32::WHITE` on `#FFFFFF` fill (1:1 contrast). Fixed in **§6**. |
| **B** | `editor-number-arrow-keys` (`regular: "1"`, `shift: "10"`, `alt: "0.1"`, `useCustom: false`): click `"10"`, fast `Shift+ArrowUp`, `Enter` (`L4926-4950`) | `b11_num.fields.NUM.value === "20"` | **Two bugs:** (1) `widgets.rs:1684` runs `TextEdit` BEFORE `step_number` (`L1715`), so `TextEdit` eats `Shift+ArrowUp` for text selection; (2) `blocks.rs:410-416` rejects numeric strings `"1"`/`"10"`/`"0.1"` (only matching `"one"`/`"ten"`/`"tenth"`), plus same-frame modifier keyup race. Fixed in **§27.1**. |
| **C** | `custom-zoom` (`minZoom: 1, maxZoom: 500, startZoom: 1, zoomSpeed: 200`): 6-block stack + 20× `Ctrl+Wheel` zoom out (`L4955-5020`) | `blueStack.bbox.h <= 6` (proves zoom reached `0.01`, not clamped at `0.05`) | `crates/rw-blocks/src/lib.rs:931-933` clamps `min_zoom()` at `.max(0.05)` instead of `.max(0.01)`. Fixed in **§23**. |
| **D** | `hide-stage`: click Hide Stage (`1142, 70`), open `addons.html#hide-stage`, toggle OFF, toggle ON (`L5022-5110`) | `stageWasHidden` AND `stageAfterDisable.w > 200` AND `stageAfterReenable.hidden === false && stageAfterReenable.w > 200` | `crates/rw-addons/src/lib.rs:229-248` never clears `self.stage.hide = false` when `hide-stage` becomes disabled, leaking hidden state on re-enable. Fixed in **§27.2**. |

---

## 1. `custom-block-shape` (Padding, Corner & Notch Geometry)

**Reference:** `reference/scratch-gui/src/addons/addons/custom-block-shape/userscript.js:13-238`  
**Current Gap:** `SettingsStore::shape_scale()` (`crates/rw-addons/src/theme.rs:244-257`) is dead code with 0 callers in `rw-blocks`.

### Exact Edits
1. **`crates/rw-addons/src/theme.rs:50-55, 244-257`**
   - Derive `PartialEq` on `ShapeScale`, clamp `padding` to `0.5..=2.0`, `corner` to `0.0..=3.0`, `notch` to `0.0..=1.5` (matching manifest min/max `50..200`, `0..300`, `0..150`).
   - Add `ShapeScale::DEFAULT` (`padding: 1.0, corner: 1.0, notch: 1.0`).
2. **`crates/rw-blocks/src/geometry.rs:10-26, 44-49, 51-218, 505-601, 860-890`**
   - Add `pub scale: ShapeScale` (from `rw_addons::theme::ShapeScale`, default `ShapeScale::DEFAULT`) onto `Outline` (and `#[derive(Default)]` helper).
   - Add derived geometry helpers on `ShapeScale` (or a `BlockMetrics::from(ShapeScale)` struct in `geometry.rs`) matching `userscript.js:21-34,147-168,237`:
     - `sep_y = 2.0 * GRID_UNIT * p` (`PADDING` vertical / inline gap)
     - `stack_width = 16.0 * GRID_UNIT * p`
     - `reporter_width = 12.0 * GRID_UNIT * p`
     - `shadow_width = 10.0 * GRID_UNIT * p`
     - `stack_height = 12.0 * GRID_UNIT * p`
     - `mouth_foot = 8.0 * GRID_UNIT * p`
     - `mouth_width = 40.0 * GRID_UNIT * p`
     - `shadow_height = 8.0 * GRID_UNIT * p`
     - `reporter_height = 10.0 * GRID_UNIT * p`
     - `mouth_height = 6.0 * GRID_UNIT * p`
     - `notch_width = 8.0 * GRID_UNIT * p`
     - `notch_height = 2.0 * GRID_UNIT * p * n`
     - `socket_height = 8.0 * GRID_UNIT * p`
     - `input_min_x = 12.0 * GRID_UNIT * p`
     - `field_height = 8.0 * GRID_UNIT * p`
     - `corner = GRID_UNIT * c` (clamped at `<= min(w, h) * 0.5` when building arcs so `c = 3.0` (`12px`) never inverts thin bars!)
     - `notch_start = 12.0` (`3.0 * GRID_UNIT`, fixed per `userscript.js:33`).
   - Update `notch(path, start, dir, p, n)` (`geometry.rs:860-889`) to reproduce `NOTCH_PATH_LEFT` / `NOTCH_PATH_RIGHT` (`userscript.js:35-98`):
     - Entry cubic: `(2, 0), (3, 1*n), (4, 2*n)`
     - Slope: `+(4*p*n, 4*p*n)`
     - Bottom-left cubic: `(1, 1*n), (2, 2*n), (4, 2*n)`
     - Flat bottom: `24.0 * (p - 0.5).max(0.0)`
     - Mirror upward right side back to `y = 0`.
     - If `n <= 0.001`, emit a straight horizontal segment (zero notch protrusion when `notchSize = 0`).
   - Update `Outline::bounds`, `Outline::hit`, `Outline::write_points`, and `triangulate_block_fill` to use `m.corner`, `m.notch_height`, and `notch(..., p, n)`.
3. **`crates/rw-blocks/src/layout.rs:221-226, 788-799, 955-1341` & `crates/rw-blocks/src/toolbox.rs:213-236`**
   - Read `let shape_scale = settings.map_or(ShapeScale::DEFAULT, SettingsStore::shape_scale);` in `Layout::build_with_marker` and pass `BlockMetrics::new(shape_scale)` into `Measure::new`.
   - Replace hardcoded `STACK_WIDTH`, `STACK_HEIGHT`, `REPORTER_WIDTH`, `REPORTER_HEIGHT`, `SHADOW_WIDTH`, `SHADOW_HEIGHT`, `MOUTH_WIDTH`, `MOUTH_HEIGHT`, `MOUTH_FOOT`, `NOTCH_HEIGHT`, `SOCKET_HEIGHT`, `PADDING`, `48.0` (`INPUT_AND_FIELD_MIN_X`), `32.0` (`FIELD_HEIGHT`) with `metrics.*`.
   - Scale `output_padding` (`layout.rs:788-799`): `(Shape::Boolean, None | _)` uses `5.0 * GRID_UNIT * p` (`userscript.js:157-159`).
   - Populate `Outline { scale: shape_scale, .. }`.
   - Ensure `Editor::refresh_addon_options` (`crates/rw-blocks/src/addon_hooks.rs:10-18`) already marks `self.layout_dirty = true; self.flyout_dirty = true;` whenever `Arc::ptr_eq` changes (dynamic updates work immediately without reload).

---

## 2. `cat-blocks` (Cat Ears, Face, Hover Blink/Flick & Cursor Tracking)

**Reference:** `reference/scratch-gui/src/addons/addons/cat-blocks/userscript.js:1-348`  
**Current Gap:** 0 code refs outside `manifests.json`.

### Exact Edits
1. **`crates/rw-addons/src/blocks.rs`**:
   - Add helper on `SettingsStore`:
     ```rust
     pub fn cat_blocks(&self) -> Option<bool> {
         self.enabled("cat-blocks").then(|| self.bool_setting("cat-blocks", "watch"))
     }
     ```
     (Returns `Some(watch_mouse)` when enabled, `None` when disabled.)
2. **`crates/rw-blocks/src/geometry.rs:24, 44-62, 160-175, 522-538`**:
   - Add `pub cat_ears: bool` to `Outline` (true when `cat-blocks` enabled and `(shape == Shape::Hat || define_hat)`).
   - Add `pub(crate) const CAT_HAT_HEIGHT: f32 = 31.0;` (`userscript.js:13`).
   - `Outline::bounds`: when `self.cat_ears`, `top = -CAT_HAT_HEIGHT` (31.0 instead of 16.0 / 20.0).
   - `Outline::write_points` & `triangulate_block_fill`:
     - When `self.cat_ears && !self.define_hat`, emit the 6-cubic cat hat top curve (`START_HAT_PATH`, `userscript.js:15-19`, from `(0, 0)` to `(96, 0)`):
       1. `cubic((0,0) -> (2.6,-2.3), (5.5,-4.3), (8.5,-6.2))`
       2. `cubic((8.5,-6.2) -> (7.5,-18.7), (13.8,-29.5), (16.9,-31.0))` *(left ear up)*
       3. `cubic((16.9,-31.0) -> (20.6,-32.8), (33.4,-17.9), (35.3,-15.6))`
       4. `cubic((35.3,-15.6) -> (43.7,-16.9), (52.3,-16.9), (60.7,-15.6))` *(forehead)*
       5. `cubic((60.7,-15.6) -> (62.6,-17.9), (75.4,-32.8), (79.1,-31.0))` *(right ear up)*
       6. `cubic((79.1,-31.0) -> (82.2,-29.5), (88.5,-18.7), (87.5,-6.2))`
       7. `cubic((87.5,-6.2) -> (90.5,-4.4), (93.4,-2.3), (96.0,-0.1))`
       *(Note: Because `START_HAT_PATH` is non-X-monotone at the outer ear overhangs `x = 7.5` and `x = 88.5`, route `cat_ears` fill through `triangulate_earclip` on `outline.write_points` instead of `emit_monotone_band`!)*
     - When `self.cat_ears && self.define_hat`, emit `TOP_LEFT_CORNER_DEFINE_HAT` (`userscript.js:21-24`) followed by the define-hat top right arc.
   - Add `push_cat_inner_ears` helper in `geometry.rs` triangulating the two `#FFD5E6` inner ear paths (`userscript.js:77-91`) into `SolidBatch` (or painted per-frame in overlay so ear-flick can hide an individual inner ear).
3. **`crates/rw-blocks/src/layout.rs` & `crates/rw-blocks/src/toolbox.rs:213-217`**:
   - In `Measure::new`, set `outline.cat_ears = settings.is_some_and(|s| s.cat_blocks().is_some()) && (shape == Shape::Hat || define_hat)`.
   - In `toolbox.rs:213-217`, use `CAT_HAT_HEIGHT` (`31.0`) instead of `HAT_HEIGHT` (`16.0`) when `first.outline.cat_ears` so flyout cat hats don't overlap category labels above them!
4. **`crates/rw-blocks/src/lib.rs` & `crates/rw-blocks/src/widgets.rs:184-205` (Dynamic Cat Face, Blink, Ear Flick & Cursor Watch)**:
   - Store lightweight transient state on `Editor`: `cat_blink: FxHashMap<Id, f64>` (100ms blink timer on hat hover entry), `cat_ear_flick: FxHashMap<Id, (bool, f64)>` (50ms left/right ear flick on inner-ear hover), `cat_hovered: FxHashSet<Id>`.
   - In `Editor::draw` (both workspace and flyout, after `render::draw` and before highlights/comments), for every visible placed block with `block.measure.outline.cat_ears && !block.measure.outline.define_hat`:
     - Compute face offset `(dx, dy)` in world units:
       - If `watch == true` and `!self.highlights.contains(&script.root)`:
         - `face_center = block.at + vec2(43.5, -4.0)` (world space).
         - `v = pointer_world - face_center`, `delta = v.length()`, `scale_factor = delta / (delta + 1.0)`, `theta = v.x.atan2(v.y)`.
         - Ellipse radius (`a = 2.0, b = 5.0`, `userscript.js:214-220`):
           `r = (a * b) / ((b * theta.cos()).powi(2) + (a * theta.sin()).powi(2)).sqrt()`.
         - `(dx, dy) = (r * scale_factor * theta.sin(), r * scale_factor * theta.cos())`.
       - Else `(dx, dy) = (0.0, 0.0)`.
     - Draw `#FFD5E6` inner ears (skipping whichever ear is actively flicked) and black `60%` opacity (`Color32::from_black_alpha(153)`) cat face translated by `(dx, dy)`:
       - Open eyes: two filled circles at `block.at + vec2(29.1 + dx, -3.3 + dy)` and `(59.2 + dx, -3.3 + dy)` with radius `3.4 * view.zoom`.
       - Blinking (`now < blink_until`): draw the two closed-eye chevron strokes (`userscript.js:32-45`) instead of circles.
       - Mouth (`userscript.js:65-73`): draw the `w` polyline/curve centered at `(43.5 + dx, -1.5 + dy)`.
     - Request repaint ONLY while a blink/flick timer is active or pointer moved while `watch == true` (zero idle repaints!).

---

## 3. `hide-flyout` (Zero 250px Workspace Jump + `speed` Slide Animation + Modes)

**Reference:** `reference/scratch-gui/src/addons/addons/hide-flyout/userscript.js:1-302`, `style.css:1-130`  
**Current Gap:**
1. `crates/rw-blocks/src/lib.rs:872-879` switches `workspace.min.x` between `flyout.right_top()` (`+250px`) and `categories.right_top()`, causing `View { origin: workspace.min + self.pan }` to jump every workspace block horizontally by **250px** whenever the flyout opens/closes!
2. `crates/rw-blocks/src/addon_hooks.rs:37-74` ignores the `speed` setting (`none`/`short`/`default`/`long`) and snaps open/closed instantaneously, and lacks `closeOnMouseUp` while dragging and proper `category`-mode deselect behavior.

### Exact Edits
1. **`crates/rw-blocks/src/lib.rs:238-241, 855-881`**:
   - Add fields on `Editor`:
     ```rust
     flyout_progress: f32,          // 0.0 = hidden, 1.0 = fully open
     flyout_close_on_release: bool, // defer close while dragging block/scrollbar
     hide_flyout_active: bool,      // track transition to compensate pan.x once
     ```
   - In `Editor::show` (`lib.rs:857-880`):
     - Compute `hide_flyout = self.addon_settings.as_deref().is_some_and(|s| s.enabled("hide-flyout"))`.
     - Compensate `self.pan.x` **once** when `hide_flyout != self.hide_flyout_active`:
       - Entering `hide_flyout`: `self.pan.x += flyout_width;` (keeps existing scripts at exact same screen X!).
       - Leaving `hide_flyout`: `self.pan.x -= flyout_width;`
       - Update `self.hide_flyout_active = hide_flyout`.
     - When `hide_flyout` is true:
       - `workspace = Rect::from_min_max(categories.right_top(), rect.max)` **ALWAYS** (never shifts by 250px!).
       - `flyout_base` is still `Rect::from_min_max(categories.right_top(), pos2(categories.right() + flyout_w, rect.bottom()))`.
       - Call `refresh_addon_options(ui, categories, flyout_base)` to determine target open bool `flyout_open` and animate `self.flyout_progress` toward `if flyout_open { 1.0 } else { 0.0 }` with duration from `hide-flyout.speed`:
         - `"none" => 0.0`, `"short" => 0.2`, `"default" => 0.3`, `"long" => 0.5` (`userscript.js:18-24`).
         - Use `dt = ui.input(|i| i.stable_dt).min(0.1)`: step `flyout_progress` linearly/ease-in-out and call `ui.ctx().request_repaint()` ONLY while `(flyout_progress - target).abs() > 0.001`.
       - Slide the rendered flyout rect horizontally by `-(1.0 - eased) * (flyout_w + 10.0)` (or `+(1.0 - eased) * (flyout_w + 10.0)` in RTL), clipping its paint to `workspace` (to the right of `categories.right()` in LTR) so it smoothly slides behind the category rail without touching `workspace.min.x`!
     - When `hide_flyout` is false: `self.flyout_progress = 1.0`, `workspace` starts at `flyout.right_top()` as before.
2. **`crates/rw-blocks/src/addon_hooks.rs:37-74, 907-946`**:
   - In `refresh_addon_options`:
     - Handle `hover` mode: placeholder zone (`flyout_base.expand2(vec2(1.0, 0.0))`) opens flyout on hover (even when currently closed) if primary button is not held (not panning workspace).
     - Handle `cathover` mode: hovering `categories` opens flyout; once open (`was_visible`), hovering `flyout_base` keeps it open.
     - Handle `category` mode: clicking an already-selected category toggles closed; clicking another category opens and jumps immediately (no scroll animation, `userscript.js:198-201`); when closed, don't highlight any category row as selected (`widgets.rs:571`).
     - Drag deferral (`userscript.js:84-88,134-139`): if pointer leaves flyout while `self.drag.is_some()` or scrollbar drag is active, set `self.flyout_close_on_release = true` and close on mouseup.
   - In `draw_flyout_lock` (`addon_hooks.rs:919-945`):
     - Position lock button relative to the *sliding* `flyout_rect` (clips cleanly with flyout).
     - Localize tooltip via `rw_i18n::addon_msg_or("hide-flyout/unlock", "Unlock palette")` and `rw_i18n::addon_msg_or("hide-flyout/lock", "Lock palette")`.
3. **`crates/rw-blocks/src/input.rs:46, 84, 156, 824`**:
   - Treat `in_flyout = self.flyout_progress > 0.05 && flyout_rect.contains(pointer)` so clicks/scrolls inside the overlaid flyout hit flyout blocks/scrollbars and do NOT fall through to workspace pan/blocks beneath it!

---

## 4. `zebra-striping` (Don't Shade `Visual::Text` + CSS `brightness`/`saturate` Parity)

**Reference:** `reference/scratch-gui/src/addons/addons/zebra-striping/userscript.js:1-45`, `userstyle.css:1-12`  
**Current Gap:**
1. `crates/rw-blocks/src/layout.rs:359-361` shades `Visual::Text { color, .. }` alongside `Visual::Separator`, dimming/washing out block text on every striped block! Upstream `userscript.js:28-38` only applies `.sa-zebra-stripe` to `svgPath_`, `input.outlinePath`, and `fieldGroup_` backgrounds — NEVER text fill.
2. `crates/rw-addons/src/theme.rs:259-270` uses `toward_white` / `multiply` instead of CSS `filter: brightness(1 + p) saturate(1 - p)`.

### Exact Edits
1. **`crates/rw-blocks/src/layout.rs:353-370`**:
   - Remove `Visual::Text { color, .. } |` from line 359 so text retains crisp unmodified color:
     ```rust
     for decoration in &mut visual.decorations {
         match decoration {
             Visual::Separator { color, .. } => *color = shade(*color),
             Visual::Matrix { off, .. } => *off = shade(*off),
             Visual::DropdownBox { fill, border, .. } => {
                 *fill = shade(*fill);
                 *border = shade(*border);
             }
             Visual::Text { .. } | Visual::Image { .. } => {}
         }
     }
     ```
2. **`crates/rw-addons/src/theme.rs:259-271`**:
   - Implement exact W3C Filter Effects Level 1 `brightness(bright) saturate(sat)` formula matching `userstyle.css:2-5`:
     ```rust
     pub fn zebra_color(&self, color: Color32, same_color_depth: usize) -> Color32 {
         if !self.enabled("zebra-striping") || same_color_depth.is_multiple_of(2) {
             return color;
         }
         let [r, g, b, a] = color.to_srgba_unmultiplied();
         let sign = if self.string_setting("zebra-striping", "shade") == "darker" { -1.0 } else { 1.0 };
         let percent = sign * (self.number_setting("zebra-striping", "intensity").clamp(0.0, 100.0) / 100.0);
         let bright = (1.0 + percent).max(0.0);
         let sat = (1.0 - percent).max(0.0);
         // Step 1: brightness(bright)
         let (br, bg, bb) = (
             (f64::from(r) / 255.0 * bright).clamp(0.0, 1.0),
             (f64::from(g) / 255.0 * bright).clamp(0.0, 1.0),
             (f64::from(b) / 255.0 * bright).clamp(0.0, 1.0),
         );
         // Step 2: SVG/CSS feColorMatrix type="saturate" (Rec.709 luma weights)
         let sr = (0.213 + 0.787 * sat) * br + (0.715 - 0.715 * sat) * bg + (0.072 - 0.072 * sat) * bb;
         let sg = (0.213 - 0.213 * sat) * br + (0.715 + 0.285 * sat) * bg + (0.072 - 0.072 * sat) * bb;
         let sb = (0.213 - 0.213 * sat) * br + (0.715 - 0.715 * sat) * bg + (0.072 + 0.928 * sat) * bb;
         Color32::from_rgba_unmultiplied(
             (sr.clamp(0.0, 1.0) * 255.0).round() as u8,
             (sg.clamp(0.0, 1.0) * 255.0).round() as u8,
             (sb.clamp(0.0, 1.0) * 255.0).round() as u8,
             a,
         )
     }
     ```
   - *(Note: Verify `layout.rs:342-351` tracks `original` color per block BEFORE striping, and `shadow` blocks inherit parent's `depth` so shadow dropdowns stripe identically to their host block — already true!)*

---

## 5. `editor-theme3` (`comment-color`, `Pen-color`, `sa-color`, `dark_icons`, `quaternary`)

**Reference:** `reference/scratch-gui/src/addons/addons/editor-theme3/theme3.js:1-386`, `theme3.css:1-23`  
**Current Gaps:**
1. `widgets.rs:633-634, 693, 718` hardcode yellow comment paper/border/black text, ignoring `FieldColors::{comment, comment_border, comment_text}`.
2. `layout.rs:931` passes `def.extension.then_some(colors[0])` for ALL extension blocks, which short-circuits `theme.rs:177` (`extension_color.or_else(...)`) so `Pen-color` and `sa-color` are NEVER used!
3. `BlockColors::quaternary` (`theme.rs:34`) is never stored on `Measure` or used for empty boolean sockets, dropdown box fills, or hover backgrounds.
4. `FieldColors::dark_icons` (`theme.rs:47`) is never used for `dropdown-arrow.svg`, `repeat.svg`, `rotate-left.svg`, `rotate-right.svg`.

### Exact Edits
1. **`crates/rw-blocks/src/widgets.rs:632-739` (`comment-color`) & `crates/rw-addons/src/blocks.rs:1069-1085`**:
   - In `Editor::draw_comments`:
     ```rust
     let field_colors = self.addon_settings.as_deref().and_then(rw_addons::SettingsStore::field_colors);
     let paper = field_colors.map_or(Color32::from_rgb(254, 244, 156), |f| f.comment);
     let border = field_colors.map_or(Color32::from_rgb(188, 169, 3), |f| f.comment_border);
     let fg = field_colors.map_or(Color32::BLACK, |f| f.comment_text);
     let placeholder = fg.gamma_multiply(0.5);
     ```
     Use `fg` at `L693` & `L718`, `placeholder` at `L716`.
   - Update `paint_comment_preview` (`crates/rw-addons/src/blocks.rs:1069`) to accept `settings: &SettingsStore` and use `settings.field_colors()` for fill/text when `editor-theme3` is enabled.
2. **`crates/rw-blocks/src/layout.rs:929-936` & `crates/rw-addons/src/theme.rs:155-224` (`Pen-color`, `sa-color`, custom extensions)**:
   - Distinguish standard Scratch extensions (which inherit `"Pen-color"`) and addon blocks (`def.category == "addons" || def.category == "a-b" || block.opcode.starts_with("procedures_call")` with `\u{200b}\u{200b}` prefix -> `"sa-color"`) from custom extensions that explicitly specify non-default `colors[0]` in `def.colors` (`!def.colors.is_empty()`).
   - Specifically: in `layout.rs:930-932`:
     ```rust
     let is_sa_block = block.opcode == "procedures_call"
         && block.mutation.as_ref().and_then(|m| m.attr("proccode"))
             .is_some_and(|p| p.starts_with('\u{200b}') || p == "sa-pause");
     let theme_category = if is_sa_block { "addons" } else { &def.category };
     let custom_ext_color = (def.extension && !is_sa_block && !def.colors.is_empty()).then_some(colors[0]);
     let block_colors = settings.and_then(|s| s.block_colors(theme_category, custom_ext_color));
     ```
   - Also in `widgets.rs:575-587` (`draw_categories`), pass `None` for built-in/pen/addon categories and `Some(category.color[0])` only for custom-colored third-party extensions so `Pen-color` and `sa-color` recolor category bubbles too!
3. **`quaternary` color (`crates/rw-blocks/src/layout.rs:68-79, 404-414, 934-936, 1228-1237`)**:
   - Store `pub quaternary: Color32` on `Measure` (default `colors[2]`; when `Some(custom) = block_colors`, `custom.quaternary`).
   - Empty input sockets (`layout.rs:404-414`): when `editor-theme3` is in `colorOnWhite` / `colorOnBlack` (`theme3.js:207-217`), fill empty sockets with `visual.quaternary` instead of `visual.colors[2]`.
   - `Visual::DropdownBox` (`layout.rs:1228-1237`): fill with `quaternary` when `editor-theme3` text mode is `black` / `colorOnWhite` / `colorOnBlack` (`theme3.js:111-126`).
   - Store `quaternary` for context menu hover (`widgets.rs:965-968`) and dropdown popup item hover (`widgets.rs:1450+`) when `editor-theme3` is active (`theme3.js:224,299`).
4. **`dark_icons` (`crates/rw-blocks/src/geometry.rs:387-432`, `layout.rs:112-116, 480-496`, `render.rs:194-205, 1505`)**:
   - Add `arrow_color: Color32` parameter to `geometry::push_dropdown_arrow` (replacing hardcoded `Color32::WHITE` at `geometry.rs:430`). In `layout.rs:482-488`, pass `arrow_color` derived from `text_color` (in `editor-theme3`: matches `fieldTextColor`, `theme3.js:274`; in `high-contrast`: `Color32::BLACK`; in `three`/`dark`: `Color32::WHITE`).
   - Add `pub tint: Option<Color32>` to `ImageInstance` (`layout.rs:112-116`). For `repeat.svg`, `rotate-left.svg`, `rotate-right.svg`, when `field_colors.is_some_and(|f| f.dark_icons) || palette.is_high_contrast()`, set `tint = Some(Color32::BLACK)` (or tint `#000000` in `render.rs:paint_media_tinted`, since those 3 SVGs are monochrome white!).
   - Also check `editor-theme3/theme3.js:328` (`uncoloredTextColor`) — expose `SettingsStore::editor_theme3_uncolored_text(&self) -> Option<Color32>` returning `Some(Color32::BLACK)` for `black`/`colorOnWhite` and `Some(Color32::WHITE)` for `white`/`colorOnBlack`.

---

## 6. `editor-colored-context-menus` (`ScratchBlocks.Colours.text` Contrast Fix — P0)

**Reference:** `reference/scratch-gui/src/addons/addons/editor-colored-context-menus/userscript.js:6-22`, `userscript.css`  
**Current Gap:** `crates/rw-blocks/src/widgets.rs:969-975` hardcodes `Color32::WHITE` whenever `menu_colors.is_some()`, producing **1.00:1 invisible white-on-white** text in `editor-theme3` `colorOnWhite` and **2.06:1 WCAG failure** in `high-contrast` and `editor-theme3` `text: "black"`. Also fails `verify_batches.mjs` Batch 11 Part A!

### Exact Edits
1. **`crates/rw-blocks/src/widgets.rs:805-810, 940-990`**:
   - Compute `menu_colors` as `Option<(Color32, Color32, Color32, Color32)>` = `(fill, border, text, hover)`:
     ```rust
     let menu_colors = settings
         .as_deref()
         .filter(|s| s.enabled("editor-colored-context-menus"))
         .and_then(|s| {
             let block = self.context_block.as_deref().and_then(|id| self.layout.block(id))?;
             let [raw_fill, _, border] = block.measure.colors;
             // Match userscript.js:15 removeAlpha(fill)
             let fill = Color32::from_rgb(raw_fill.r(), raw_fill.g(), raw_fill.b());
             // Match userscript.js:17 ScratchBlocks.Colours.text
             let text = s
                 .editor_theme3_uncolored_text()
                 .unwrap_or_else(|| palette.get("text"));
             let hover = if s.enabled("editor-theme3") {
                 block.measure.quaternary
             } else {
                 Color32::from_black_alpha(51) // rgba(0, 0, 0, 0.2)
             };
             Some((fill, border, text, hover))
         });
     ```
   - Remove the redundant `popup = popup.frame(...)` at `L808-810` (it is overwritten at `L954` anyway).
   - At `L965-981`:
     - Hover fill: `menu_colors.map_or_else(|| palette.get("contextMenuActiveBackground"), |(_, _, _, hover)| hover)`.
     - Text color:
       ```rust
       let text_color = if let Some((_, _, fg, _)) = menu_colors {
           if enabled { fg } else { fg.gamma_multiply(0.55) }
       } else {
           palette.get(if enabled {
               "contextMenuForeground"
           } else {
               "contextMenuDisabledForeground"
           })
       };
       ```
   - **Result across all 5 themes:**
     - `three`: blue fill + `#FFFFFF` text (OK)
     - `dark`: navy fill + `rgba(255,255,255,0.7)` from `palette.get("text")` (exact TW match!)
     - `high-contrast`: pastel fill + `#000000` text from `palette.get("text")` (10.2:1)
     - `editor-theme3` (`black`): pastel fill + `#000000` text
     - `editor-theme3` (`colorOnWhite`): `#FFFFFF` fill + `#000000` text (21:1 — **passes Batch 11 Part A!**)
     - `editor-theme3` (`colorOnBlack`): `#282828` fill + `#FFFFFF` text

---

## 7. `blocks2image` (SVG & 2× PNG Export of Workspace or Selected Stack)

**Reference:** `reference/scratch-gui/src/addons/addons/blocks2image/userscript.js:1-253`  
**Current Gap:** `crates/rw-blocks/src/widgets.rs:920-926` explicitly filters out `BlockAction::SaveImage`, and `export.rs` only draws bare polygons + text for a single script.

### Exact Edits
1. **`crates/rw-addons/src/blocks.rs:125-151, 218-252`**:
   - Replace `BlockAction::SaveImage` with 4 explicit actions matching upstream `blocks2image/userscript.js:57-105`:
     - `ExportAllSvg` → `rw_i18n::addon_msg_or("blocks2image/export_all_to_SVG", "Export all as SVG")`
     - `ExportAllPng` → `rw_i18n::addon_msg_or("blocks2image/export_all_to_PNG", "Export all as PNG")`
     - `ExportSelectedSvg` → `rw_i18n::addon_msg_or("blocks2image/export_selected_to_SVG", "Export block as SVG")`
     - `ExportSelectedPng` → `rw_i18n::addon_msg_or("blocks2image/export_selected_to_PNG", "Export block as PNG")`
   - Emit `ExportAllSvg` / `ExportAllPng` in `Menu::Workspace`, and `ExportSelectedSvg` / `ExportSelectedPng` in `Menu::Block` when `self.enabled("blocks2image")`.
2. **`crates/rw-blocks/src/widgets.rs:919-928, 1070-1095`**:
   - Remove `SaveImage` exclusion. For `ExportAllSvg | ExportAllPng`, set `enabled = !self.layout.scripts.is_empty()`.
   - Handle all 4 actions in `L1070-1095`:
     - Selected: build a temporary `Script` slice for the subtree rooted at `context_block` (filtering `script.blocks` to descendants of `id`, or rendering the clicked block's subtree via `Layout::build`), call `export::blocks_svg(&blocks, bounds, scale, &self.layout.text, settings)`.
     - All: call `export::workspace_svg(&self.layout, scale, settings)` (`scale = 2.0` for PNG, `1.0` for SVG).
     - Dispatch via `rw_addons::blocks::download_blocks_image(&svg, is_png)`.
3. **`crates/rw-blocks/src/export.rs:1-61`**:
   - Upgrade `script_svg` / add `blocks_svg` & `workspace_svg` to serialize ALL block elements cleanly:
     - Block outline `<polygon>` with fill & stroke (including cat ears if enabled).
     - Empty sockets (`measure.empty`).
     - `Visual::DropdownBox` (`<rect rx="4" ...>`), `Visual::Separator` (`<rect ...>`), `Visual::Matrix` (25 `<rect>` cells).
     - `Visual::Image`: inline dropdown chevron `<path>` (`arrowPath` + shadow) and embed bundled SVG media (`green-flag.svg`, `repeat.svg`, `rotate-left.svg`, `rotate-right.svg`) as `data:image/svg+xml;base64,...` `<image>` elements.
     - `Visual::Text`: replace `\u{00A0}` with space, apply `font-weight` (`700` if `custom-block-text` bold else `500`) and optional drop shadow.
4. **`web/addons/runtime.js` + `crates/rw-addons/src/platform.rs`**:
   - Add `exportBlocksImage` method in `web/addons/runtime.js:83-168`:
     - Timestamped filename: `block_${date.toLocaleDateString()}-${date.toLocaleTimeString()}.${png ? 'png' : 'svg'}`.
     - If `!args.png`: `download(new Blob([args.svg], { type: 'image/svg+xml;charset=utf-8' }), filename)`.
     - If `args.png`: encode SVG as base64 data URI, load into `new Image()`, draw onto `<canvas width=img.width height=img.height>`, `canvas.toBlob(blob => download(blob, filename), 'image/png')`.
   - Native fallback in `platform.rs`: no-op / return `false` cleanly (no panic).

---

## 8. `mediarecorder` (Record Stage Video with Audio/Format Options)

**Reference:** `reference/scratch-gui/src/addons/addons/mediarecorder/userscript.js:1-350`  
**Current Gap:** Only capability detection (`settings.rs:104`, `web/addons/index.js:31`) exists.

### Exact Edits
1. **`web/addons/runtime.js` & `web/addons/index.js:72-92`**:
   - Add `enableMediaRecorder(addon)` in `runtime.js` and register `scripts.set("mediarecorder", ({ addon }) => runtime.enableMediaRecorder(addon));` in `web/addons/index.js`.
   - Negotiate supported `mimeType` (`video/webm; codecs=vp9` → `video/webm` → `video/mp4`) and `fileExtension` (`webm` / `mp4`).
   - Track recorder state: `mediaRecorder = { phase: "idle" | "waitingFlag" | "delay" | "recording", countdown: 0, extension: fileExtension }`.
   - Include `mediaRecorder` in `buildStatePayload()` (`L173`) and `pollState()` signature (`L211`), calling `host?.notify?.()` on every state/countdown transition.
   - Add `invoke` cases:
     - `"startMediaRecorder"` (`{ secs, delay, audioEnabled, micEnabled, waitUntilFlag, useStopSign }`): exact implementation of `userscript.js:239-329` — clamp `secs` `1..=600`, optionally request `navigator.mediaDevices.getUserMedia({ audio: true })`, optionally wait for `PROJECT_START` (with `AbortController`), capture `vm.runtime.renderer.canvas.captureStream()`, mix `vm.runtime.audioEngine.inputNode` + mic into `AudioContext.createMediaStreamDestination()`, run 1s countdown loop updating `countdown` + `host.notify()`, start `new MediaRecorder(stream, { mimeType })` with `start(1000)`, auto-stop on `secs` timeout or `PROJECT_STOP_ALL`, and download `${title || 'video'}.${fileExtension}` on stop! Cleanly close temporary `AudioContext` and stop mic tracks on dispose.
     - `"stopMediaRecorder"` (`{ force }`): abort wait or stop recorder cleanly.
2. **`crates/rw-addons/src/runtime.rs`**:
   - Add `pub media_recorder: MediaRecorderState` (`phase: String`, `countdown: u32`, `extension: String`).
3. **`crates/rw-addons/src/stage.rs` & `crates/rw-gui/src/menu_bar.rs`**:
   - Add `MediaRecorderModal` state in `StageAddons` (or `crates/rw-addons/src/stage.rs`) with fields: `open: bool`, `secs: String` (`"30"`), `delay: String` (`"0"`), `audio: bool` (`true`), `mic: bool` (`false`), `wait_flag: bool` (`true`), `stop_sign: bool` (`true`).
   - Expose `Addons::media_recorder_state_for(ctx)` (published via `ctx.data_mut` in `Addons::before_frame`) and `Addons::open_media_recorder(ctx)` / `stop_media_recorder(ctx)` temp trigger.
   - In `crates/rw-gui/src/menu_bar.rs:86-105, 248-316, 390-500`:
     - When `settings.enabled("mediarecorder")`, append `BarKind::Record` at the end of `labels` (works in both editor AND player mode since `mediarecorder` is NOT `editorOnly`!).
     - Dynamic label from `phase`: `"idle"` → `"Record"`, `"waitingFlag"` → `"Click green flag"`, `"delay"` → `"Starting in {n}..."`, `"recording"` → `"Stop"`.
     - Click when `idle` opens the modal; click otherwise calls `stopMediaRecorder`.
   - Render the Recording Options modal inside `Addons::show_stage_dialogs` (`crates/rw-addons/src/stage.rs:461`) centered on viewport (`egui::Modal` with TurboWarp styling: description showing `.webm`/`.mp4`, Duration input `1..600`, Start delay `0..600`, checkboxes for Record sounds / Record microphone / Wait until green flag / Stop on stop sign [disabled when `!wait_flag`], Cancel + Start buttons).

---

## 9. `columns` (2-Column Category Menu Above Flyout)

**Reference:** `reference/scratch-gui/src/addons/addons/columns/userscript.js:1-181`, `style.css:1-106`  
**Current Gap:** 0 code refs; `CATEGORY_WIDTH = 60.0` is hardcoded as a left vertical rail (`crates/rw-blocks/src/toolbox.rs:14`, `lib.rs:857-870`).

### Exact Edits
1. **`crates/rw-blocks/src/lib.rs:855-881`**:
   - Check `let columns_mode = self.addon_settings.as_deref().is_some_and(|s| s.enabled("columns"));` and `let rtl = rw_i18n::is_rtl();`.
   - Compute category & flyout rects:
     - **Standard mode (`!columns_mode`)**:
       - `cat_w = CATEGORY_WIDTH` (60.0), `fly_w = FLYOUT_WIDTH` (250.0).
       - In LTR: `categories` on left (`x..x+60`), `flyout` at `x+60..x+310`.
       - In RTL: mirror `categories` to right (`max.x-60..max.x`), `flyout` at `max.x-310..max.x-60` (also fixes RTL toolbox mirroring!).
     - **`columns` mode (`columns_mode`)**:
       - Total toolbox width `tb_w = 310.0_f32.min(rect.width())` (`columns/style.css:2`).
       - Split categories into `builtin_count` (built-in IDs `motion`, `looks`, `sound`, `events`, `control`, `sensing`, `operators`, `variables`, `lists`, `myBlocks`) and `ext_count` (remaining extension categories).
       - Row height `row_h = 28.0` (`20px` bubble + `4px` top/bottom pad), `builtin_rows = builtin_count.div_ceil(2)`, `ext_rows = ext_count.div_ceil(2)`.
       - `cat_h = 4.0 + builtin_rows as f32 * row_h + if ext_rows > 0 { 4.0 + ext_rows as f32 * row_h } else { 0.0 } + 36.0` (bottom `36px` holds the full-width Add Extension button at `y = cat_h - 33.0`). Clamp `cat_h <= rect.height() * 0.6`.
       - LTR: `categories` = `(rect.left(), rect.top()) .. (rect.left() + tb_w, rect.top() + cat_h)`; `flyout` = `(rect.left(), categories.bottom()) .. (rect.left() + tb_w, rect.bottom())`.
       - RTL: `categories` & `flyout` anchored at `rect.right() - tb_w .. rect.right()`.
       - Compatibility with `hide-flyout`: `categories` stays visible (or slides with flyout width `310px`), `workspace` spans full editor width below/beside without jumping.
2. **`crates/rw-blocks/src/widgets.rs:531-630` (`draw_categories`) & `crates/rw-blocks/src/input.rs:147-156` & `addon_hooks.rs:51-66`**:
   - Extract a shared helper `category_rects(categories_rect: Rect, categories: &[Category], columns: bool, scroll: f32, compact: bool, rtl: bool) -> (Vec<Rect>, Rect)` returning `(item_rects, add_extension_rect)` used by BOTH rendering (`widgets.rs`) AND hit-testing (`input.rs`, `addon_hooks.rs`)!
   - In `columns` mode:
     - Built-in categories flow column-major across 2 columns (`col = i / builtin_rows`, `row = i % builtin_rows`, matching CSS `columns: 2`), `col_w = (rect.width() - 8.0 - 8.0) / 2.0` (`147px` at `310px` width).
     - Extension categories flow row-major in 2 columns (`col = j % 2`, `row = j / 2`, matching `grid-template-columns: repeat(2, 1fr)`).
     - Each pill (`corner_radius = 14.0`): `20×20` color bubble (or `16×16` in `editor-compact`) on the leading edge + `8px` gap + left-aligned (RTL: right-aligned) label at `11.0px` vertically centered.
     - Add Extension button: `Rect::from_min_size(pos2(rect.left() + 8.0, rect.bottom() - 33.0), vec2(rect.width() - 16.0, 26.0))`, `corner_radius = 4.0`, `1px` border `theme.ui_black_transparent`, transparent bg (white/accent on hover), dark-tinted `icon--extensions.svg` (`18×18`) + localized `rw_i18n::t("gui.gui.addExtension", "Add Extension")` (`10.4px`).

---

## 10. `no-script-bumping` (Disable Automatic Script Collision Bump)

**Reference:** `reference/scratch-gui/src/addons/addons/no-script-bumping/userscript.js:1-9`  
**Current Gap:** `connect::bump_neighbours` is called unconditionally at `crates/rw-blocks/src/input.rs:533-540` and `crates/rw-blocks/src/widgets.rs:1984`.

### Exact Edits
1. **`crates/rw-blocks/src/input.rs:533-540`**:
   - Guard `connect::bump_neighbours`:
     ```rust
     let allow_bump = !self
         .addon_settings
         .as_deref()
         .is_some_and(|s| s.enabled("no-script-bumping"));
     if allow_bump {
         let bumps = connect::bump_neighbours(&mut self.workspace, &layout, &self.definitions, &target_root);
         if !bumps.is_empty() {
             for (script_idx, delta) in bumps {
                 layout.translate_script(script_idx, delta);
             }
             layout.rebuild_spatial_index();
         }
     }
     ```
2. **`crates/rw-blocks/src/widgets.rs:1984`**:
   - Guard `connect::bump_neighbours` in `commit_field` with the exact same `!self.addon_settings.as_deref().is_some_and(|s| s.enabled("no-script-bumping"))` check.

---

## 11. `editor-sounds` (Block Snap Click & Delete Audio Effects)

**Reference:** `reference/scratch-gui/src/addons/addons/editor-sounds/userscript.js:1-27`, `reference/scratch-blocks/media/{click,delete}.mp3`  
**Current Gap:** 0 code refs.

### Exact Edits
1. **Assets**:
   - Copy `reference/scratch-blocks/media/click.mp3` and `reference/scratch-blocks/media/delete.mp3` to `web/addons/media/click.mp3` and `web/addons/media/delete.mp3` (imported as static URLs in `web/addons/runtime.js` so webpack emits them cleanly into `web/dist/`).
2. **`web/addons/runtime.js:83-168` & `web/addons/index.js`**:
   - Import `clickUrl from "./media/click.mp3"` and `deleteUrl from "./media/delete.mp3"`.
   - Maintain a small pool of preloaded `HTMLAudioElement`s (`new Audio(clickUrl)`, `new Audio(deleteUrl)`), playing via `el.cloneNode(true).play().catch(() => {})` (preserves `HTMLMediaElement.play` behavior matching TurboWarp & Playwright audio checks, supports overlapping rapid snaps!).
   - Add `invoke` case `"playBlockSound"` (`{ kind: "click" | "delete" }`).
3. **`crates/rw-addons/src/blocks.rs`**:
   - Add `SettingsStore::play_editor_sound(&self, kind: &str)`:
     ```rust
     pub fn play_editor_sound(&self, kind: &str) {
         if self.enabled("editor-sounds") {
             crate::platform::Platform::new().invoke("playBlockSound", &json!({ "kind": kind }));
         }
     }
     ```
4. **`crates/rw-blocks/src/input.rs:509-550` & `crates/rw-blocks/src/lib.rs` (`remove_block`)**:
   - In `input.rs:finish_drag`:
     - Before `connect::drop`, capture `let snapped = drag.snap.is_some();`. After `connect::drop`, if `snapped`, call `if let Some(s) = self.addon_settings.as_deref() { s.play_editor_sound("click"); }`.
     - In the `else` branch (`L547`, dropped on flyout/categories to delete), if `drag.before.is_some()` (not cancelling a fresh flyout drag), call `s.play_editor_sound("delete")`.
   - In `Editor::remove_block` (`crates/rw-blocks/src/lib.rs`, called by Delete/Backspace shortcut & context menu `"Delete Block"`): call `s.play_editor_sound("delete")` when a block is deleted.

---

## 12. `variable-manager` (4th "Variables" Tab + Live Editable Table & Search)

**Reference:** `reference/scratch-gui/src/addons/addons/variable-manager/userscript.js:1-414`, `style.css`, `icon.svg`  
**Current Gap:** `EditorTab` only has 3 variants (`Code`, `Costumes`, `Sounds`); 0 code refs.

### Exact Edits
1. **Asset**:
   - Copy `reference/scratch-gui/src/addons/addons/variable-manager/icon.svg` to `crates/rw-addons/assets/icons/variable-manager.svg`.
2. **`crates/rw-core/src/lib.rs:13-19`** *(minimal additive cross-boundary edit)*:
   - Add `Variables` variant to `EditorTab`: `pub enum EditorTab { Code, Costumes, Sounds, Variables }`.
3. **`web/addons/runtime.js` & `crates/rw-addons/src/runtime.rs`**:
   - Add `invoke` methods in `runtime.js`:
     - `"getVariables"`: returns `{ editingTargetId, isStage, local: [{ id, name, type, isCloud, value }], global: [...] }` from `vm.editingTarget.variables` (empty if `isStage`) and `vm.runtime.getTargetForStage().variables` (filtering `type === "" || type === "list"`, capping display preview string lengths with `tooBig` flag at `1_000_000` / `5_000_000` chars).
     - `"renameVariable"` (`{ targetId, id, newName }`): enforces `☁ ` cloud prefix + conflict validation (`vm.runtime.getAllVarNamesOfType` for global, target+stage lookup for local) matching `variable-manager/userscript.js:168-200`, renames in VM + updates all block fields referencing `id`, calls `refreshProject()`, returns `{ ok, name }`.
     - `"setVariableValue"` (`{ targetId, id, value, isList }`): calls `vm.setVariableValue(targetId, id, isList ? value.split("\n") : value)` and `vm.runtime.emitProjectChanged()`.
4. **New UI module: `crates/rw-addons/src/variable_manager.rs`** (exported from `crates/rw-addons/src/lib.rs`):
   - Renders inside `tab_panel` when `state.tab == EditorTab::Variables`:
     - Top search input (`hint_text: rw_i18n::addon_msg_or("variable-manager/search", "Search")`) filtering case-insensitively by variable name.
     - Scrollable body with two sections:
       - `"For this sprite"` heading (hidden if no matching locals or on Stage) + 2-column table (`Name` | `Value`).
       - `"For all sprites"` heading (hidden if no matching globals) + 2-column table (`Name` | `Value`).
     - Each row has:
       - Editable name `TextEdit::singleline` (commits on `Enter` or `lost_focus()` via `renameVariable`, reverts on invalid/duplicate).
       - Editable value (`TextEdit::singleline` for scalars; `TextEdit::multiline` newline-joined for lists; `"Too big"` button if over threshold). Commits on `Enter` (scalars) or `lost_focus()` via `setVariableValue`.
     - While any input in the table has focus, pause live value overwrites (`freeze` mode matching `userscript.js:208-215`). While `state.running` and unfocused, request repaint every `100ms` to show live values (0 idle repaints when stopped!).
5. **`crates/rw-app/src/lib.rs:580-666, 1322-1495` & `crates/rw-blocks/src/addon_hooks.rs:236-460`**:
   - If `!self.addons.active().enabled("variable-manager") && state.tab == EditorTab::Variables`, reset `state.tab = EditorTab::Sounds` (`userscript.js:400-404`).
   - In `show_tabs` (`crates/rw-app/src/lib.rs:1322-1410`): accept `show_variables: bool`, build a `Vec` of 3 or 4 tabs (adding `(EditorTab::Variables, rw_i18n::addon_msg_or("variable-manager/variables", "Variables"), Icon::Variables)`), compute dynamic z-order `(0..items.len()).rev()`, and allow the 4th tab to extend rightward past `TAB_LIST_WIDTH` (matching TW `#react-tabs-sa-variable-manager` at `x≈302, w≈116`) so `find-bar` shifts cleanly to `tabs_end + 8.0`.
   - In `crates/rw-app/src/lib.rs:580`: handle `EditorTab::Variables => self.addons.show_variable_manager(ui, state, &theme)`.
   - In `addon_hooks.rs:236`: handle `EditorTab::Variables => {}` in `find_items`.

---

## 13. `swap-local-global` (Right-Click Convert Local ↔ Global + Edit Dialog)

**Reference:** `reference/scratch-gui/src/addons/addons/swap-local-global/userscript.js:1-396`  
**Current Gap:** 0 code refs; flyout variable blocks cannot be right-clicked.

### Exact Edits
1. **`web/addons/runtime.js`**:
   - Add `invoke` case `"convertVariable"` (`{ id, newLocal, newCloud, newName }`):
     - Port exact validation & state-preservation logic from `userscript.js:127-221`:
       - Look up variable in `vm.editingTarget` (`lookupVariableById(id)`).
       - Reject `newCloud && newLocal` → `alert("Cloud variables can't be for this sprite only.")`.
       - Global → Local: reject if `editingTarget.isStage`; scan all `isOriginal` targets' `blocks._blocks` for references to `id`; if used in any target `!== editingTarget`, `alert(...)` listing sprite names and return `{ ok: false }`.
       - Local → Global: scan all other `isOriginal` targets for local variable with same name & type; if conflict exists, `alert(...)` listing sprite names and return `{ ok: false }`.
       - Preserve `oldValue = variable.value` and `oldMonitor = vm.runtime._monitorState.get(id)`.
       - Update `☁ ` prefix on `newName` when `isCloud !== newCloud`.
       - Move variable between `stage.variables[id]` and `editingTarget.variables[id]`, update `isCloud` & `name`, sync all block fields referencing `id`, restore `variable.value = oldValue`, update `oldMonitor` (`targetId`, `spriteName`, `params`) via `vm.runtime.requestAddMonitor(newMonitor)`, call `refreshProject()`.
2. **`crates/rw-blocks/src/widgets.rs:752-775, 848-870, 1044-1046, 2101-2212`**:
   - **Enable flyout right-click for variable/list blocks**: in `context_menu` (`L752-763`), if `pointer` is inside `flyout` (when `self.options.show_flyout`), hit-test `self.flyout.layout.hit(self.flyout_view(flyout).world(pointer))` — if the hit block has opcode `"data_variable"` or `"data_listcontents"`, open a flyout variable context menu with `"Rename/Edit variable"`, `"Delete variable"`, and (when `swap-local-global` is enabled) `"Convert to ..."`!
   - At `L848-870`: when `settings.enabled("swap-local-global")`:
     - Rename label `"Rename variable"` → `"Edit variable"` and `"Rename list"` → `"Edit list"`.
     - Look up `var = self.workspace.variables.get(&var_id)`; push `MenuAction::ConvertVariable(var_id)` with label `if var.local { "Convert to \"For all sprites\"" } else { "Convert to \"For this sprite only\"" }` (localized via `swap-local-global/to-global` / `to-local`).
   - In `show_variable_dialog` (`L2101-2135`): when `id.is_some()` and `kind != "broadcast_msg"` and `settings.enabled("swap-local-global")`:
     - Use title `"Edit Variable"` / `"Edit List"` and build `PromptKind::Variable` (with `show_variable_options: true`, `is_stage`, `show_cloud_option: kind.is_empty() && can_use_cloud`, `global_selected: !*local`, `cloud_selected: *cloud`).
     - In `submit_dialog` (`L2172-2186`): if `*local != prev_local || *cloud != prev_cloud`, invoke `convertVariable` via `rw_addons::blocks::convert_variable(...)` (also updates name in the same call!).
   - Handle `MenuAction::ConvertVariable(var_id)` calling `convertVariable({ id, newLocal: !var.local, newCloud: var.cloud, newName: var.name })`.

---

## 14. `copy-reporter` (Reporter Bubble Copy Button + Monitor & Block Context Menus)

**Reference:** `reference/scratch-gui/src/addons/addons/copy-reporter/userscript.js:1-71`, `copy.svg`, `style.css`  
**Current Gap:** `crates/rw-blocks/src/widgets.rs:920-926` explicitly filters out `BlockAction::CopyReporter`; reporter bubble has no copy button; `web/monitors.js:84-118` has no `"Copy value"` item.

### Exact Edits
1. **Asset**: Copy `reference/scratch-gui/src/addons/addons/copy-reporter/copy.svg` to `crates/rw-addons/assets/icons/copy.svg`.
2. **`crates/rw-addons/src/platform.rs`**:
   - Add `pub fn copy_text(&self, text: &str) -> bool`: on `wasm32`, call `window.navigator.clipboard.writeText(text)` (fallback `document.execCommand('copy')` if clipboard API unavailable); on native, return `false` and let caller fall back to `ui.ctx().copy_text(text.to_owned())`.
   - Expose `rw_addons::blocks::copy_text_to_clipboard(ctx: &egui::Context, text: &str)` and `rw_addons::blocks::copy_icon() -> egui::ImageSource<'static>`.
3. **`crates/rw-blocks/src/widgets.rs:296-324` (Reporter Value Bubble)**:
   - When `self.report` is `Some((id, raw_text))` and `settings.enabled("copy-reporter") && !raw_text.is_empty()`:
     - Expand bubble width by `+22.0` to place a `16×16` copy button (`copy_icon()`) on the right side (`rect.right() - 14.0, rect.center().y`).
     - Allocate interactive click rect via `ui.interact(btn_rect, ui.scope_id().with("sa-copy-reporter"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(rw_i18n::addon_msg_or("copy-reporter/copy-to-clipboard", "Copy to clipboard"))`.
     - On click (or `Cmd/Ctrl+C` while bubble is open and no text edit focused), call `copy_text_to_clipboard(ui.ctx(), raw_text)`.
     - Make sure `Editor::input` (`input.rs:104`) checks whether a click landed on the copy button rect before dismissing `self.report`!
4. **`crates/rw-blocks/src/widgets.rs:919-928, 1070-1095` (Block Context Menu)**:
   - Remove `BlockAction::CopyReporter` from the exclusion filter at `L922`.
   - On `BlockAction::CopyReporter`: if `self.report` matches `context_block`, copy its value immediately; otherwise set `self.pending_copy_report = Some(block_id)` and send `stackclick` (`json!({"type":"ui","element":"stackclick","blockId":block_id})`), copying the value as soon as `Event::VisualReport { id, value }` arrives in `Editor::on_event`!
5. **`web/monitors.js:84-118` & `web/addons/index.js:214-225`**:
   - Expose `isEnabled(id) { return Boolean(records.get(id)?.enabled); }` on `host.addons` (`web/addons/index.js:214`).
   - In `web/monitors.js:110` (for `monitor.mode !== 'list'`): if `window.rustwarpHost?.addons?.isEnabled?.('copy-reporter')`, add `add('copy value', () => { const text = String(monitor.value ?? ''); if (text.length) navigator.clipboard?.writeText?.(text); });` as the first item (`order: 0`).

---

## 15. `hide-new-variables` (Fix Baseline Auto-Show + Suppress When Enabled)

**Reference:** `reference/scratch-gui/src/addons/addons/hide-new-variables/userscript.js:1-23`  
**Current Gap:** Creating a variable/list in RustWarp NEVER auto-shows a monitor even when `hide-new-variables` is OFF (`w3-addons-combo-sweep/REPORT.md:65`), AND the addon has 0 code refs.

### Exact Edits
1. **`crates/rw-blocks/src/widgets.rs:2188-2212, 2278-2280`**:
   - Track `let created_var: Option<(Id, String, String)> = ...` when `Dialog::Variable` creates a brand-new variable/list (`id.is_none() && kind != "broadcast_msg"`).
   - Immediately after `self.finish(before, rt)` at `L2279` (so `var_create` has already been dispatched to `scratch-vm`):
     - Check `let hide_new = self.addon_settings.as_deref().is_some_and(|s| s.enabled("hide-new-variables"));`.
     - If `!hide_new`, auto-show the new variable/list monitor by dispatching the exact flyout `create` + `change checkbox: true` events (matching `click_flyout` at `input.rs:666-702`) for `opcode = if kind == "list" { "data_listcontents" } else { "data_variable" }`, `field = if kind == "list" { "LIST" } else { "VARIABLE" }`, `blockId = var_id`, and inserting `var_id` into `self.monitors`!
     - If `hide_new` IS true, do NOT emit `checkbox: true` and ensure `self.monitors.remove(&var_id)` (newly created variable/list stays hidden with `monitorVisible: false`).
   - *(Note: When `var_create` is undone via `Ctrl+Z`, VM deletes the variable and removes its monitor automatically.)*

---

## 16. `sprite-properties` (Collapsible Sprite Info Panel Toggle)

**Reference:** `reference/scratch-gui/src/addons/addons/sprite-properties/userscript.js:1-141`, `userstyle.css:1-125`, `info.svg`, `collapse.svg`  
**Current Gap:** 0 code refs; `crates/rw-gui/src/target_pane.rs:138-142` always renders `sprite_info::HEIGHT` (`101.0`).

### Exact Edits
1. **Assets**: Copy `info.svg` and `collapse.svg` from `reference/.../sprite-properties/` into `crates/rw-addons/assets/icons/sprite-info.svg` and `crates/rw-addons/assets/icons/sprite-collapse.svg`.
2. **`crates/rw-addons/src/stage.rs` (or `theme.rs`)**:
   - Add `pub struct SpritePropertiesConfig { pub auto_collapse: bool, pub hide_by_default: bool, pub duration_secs: f32 }` via `SettingsStore::sprite_properties(&self) -> Option<SpritePropertiesConfig>`:
     - `duration_secs`: `"none" => 0.0`, `"short" => 0.15`, `"default" => 0.3`, `"long" => 0.6` (matching `sprite-properties` CSS `--spriteProperties-transitionDuration`).
3. **`crates/rw-gui/src/target_pane.rs:138-154`**:
   - Maintain temp state `SpritePropsState { open: bool, initialized: bool, last_enabled: bool }` in `ui.ctx().data`:
     - When addon transitions `false → true` (or first frame enabled): `open = !cfg.auto_collapse && !cfg.hide_by_default`.
     - When addon is disabled: `open = true`.
     - When `cfg.auto_collapse` and `open`: if pointer is outside `selector_rect` and `rw_direction_popover` is NOT open (`!sprite_info::is_popover_open(ui)`), set `open = false` (`userscript.js:33-51`).
   - Animate height with `ctx.animate_bool_with_time(id, open, cfg.duration_secs)`:
     - Target open height: `sprite_info::height_for(ui.ctx())` (`109.0` when `sprite-properties` is enabled — `101.0 - 12.0 + 20.0` close bar; `76.0 + 12.0 = 88.0` when combined with `editor-compact`; `101.0` otherwise).
     - `current_h = (target_h * factor).round()`.
     - Render `sprite_info::show` inside clipped `info_rect` (height `current_h`) whenever `current_h > 0.5`; if close bar clicked, toggle `open = false`.
4. **`crates/rw-gui/src/target_pane/sprite_info.rs:23-93`**:
   - Add `pub fn is_popover_open(ui: &Ui) -> bool`.
   - When `sprite-properties` is enabled, draw the `20px` full-width collapse button bar at the bottom of `sprite_info` with centered `collapse.svg` (hover opacity `0.75`, tooltip `"Close properties panel"`). Return `bool` (`close_clicked`).
5. **`crates/rw-gui/src/target_pane/selector_item.rs:14-28, 176-213` & `sprite_list.rs:101-120`**:
   - Add `pub show_info_badge: bool` to `ItemOptions` and `pub info_clicked: bool` to `ItemResponse`.
   - When `selected && options.show_info_badge` (i.e. `sprite-properties` enabled AND panel currently collapsed): draw a `16×16` circular accent button (`theme.looks_secondary`) with `10×10` white `sprite-info.svg` at `top: -2px`, `left: -2px` (LTR) / `right: -2px` (RTL) of the selected sprite tile (`userstyle.css:54-79`). Clicking it opens the panel!
   - Double-clicking anywhere in `sprite_list` (`list_rect` double-clicked) toggles `open = !open` (`userscript.js:17-21`).

---

## 17. `better-img-uploads` (HD Upload Action Menu Button + SVG Sizing)

**Reference:** `reference/scratch-gui/src/addons/addons/better-img-uploads/userscript.js:1-254`, `icon.svg`  
**Current Gap:** Only referenced inside dead helper `stage.rs:98`; `web/asset-actions.js:55-75` always rasterizes uploads to PNG at `bitmapResolution: 1`.

### Exact Edits
1. **Asset**: Copy `reference/scratch-gui/src/addons/addons/better-img-uploads/icon.svg` to `crates/rw-addons/assets/icons/hd-upload.svg`.
2. **`crates/rw-gui/src/target_pane/action_menu.rs`**:
   - Add helper `pub(crate) fn apply_hd_upload(ctx: &egui::Context, target_kind: &str, spec: &mut ActionMenuSpec)`:
     - When `settings.enabled("better-img-uploads")` and `target_kind` is `"sprite" | "costume" | "backdrop"`:
       - Read `fitting = settings.string_setting("better-img-uploads", "fitting")` (`"fit" | "fill" | "full"`).
       - Prepend (index 0, top of pop-up menu, matching `userscript.js:78` `menu.prepend(menuItem)`) a `MoreButton`:
         - `title`: `rw_i18n::addon_msg_or("better-img-uploads/upload", "HD Upload")`
         - `icon`: `rw_addons::stage::hd_upload_icon()`
         - `action`: `Command::Raw { method: format!("uploadHd{CapKind}"), args_json: json!([fitting]).to_string() }` (`uploadHdSprite` / `uploadHdCostume` / `uploadHdBackdrop`).
   - Call `action_menu::apply_hd_upload(...)` right before `apply_default` in:
     - `crates/rw-gui/src/target_pane.rs:200` (`"sprite"`)
     - `crates/rw-gui/src/target_pane/stage_selector.rs:192` (`"backdrop"`)
     - `crates/rw-gui/src/asset_list.rs:406` (`"costume"` / `"backdrop"`, NOT `"sound"`).
3. **`web/asset-actions.js:55-75, 86-120` & `web/host.js:481-484`**:
   - Add `'uploadHdSprite'`, `'uploadHdCostume'`, `'uploadHdBackdrop'` to `immediate` set in `web/host.js:481-484` so `input.click()` stays inside the user gesture!
   - Implement `wrapRasterAsHdSvg(file, fitting)` in `web/asset-actions.js` matching `userscript.js:119-238`:
     - Decode via `createImageBitmap(file)`, redraw onto `<canvas>` at original `(origW, origH)` (strips EXIF, produces PNG data URL via `canvas.toDataURL('image/png')`).
     - Compute `(w, h)`:
       - `"fit"`: if `origW <= 480 && origH <= 360` keep `(origW, origH)`; else if `origW / origH >= 480 / 360` → `(480, Math.floor(480 * origH / origW))`; else `(Math.floor(360 * origW / origH), 360)`.
       - `"fill"`: scale to cover `480×360` (`h = origH / origW * 480, w = 480`; if `h < 360`, `w = w / h * 360, h = 360`).
       - `"full"`: `(origW, origH)`.
     - Build the exact SVG string with `viewBox="0,0,${w},${h}" width="${w}" height="${h}"` and `<image width="${origW}" height="${origH}" transform="scale(${w / origW},${h / origH})" xlink:href="${dataURL}"/>`.
     - Add via `addImage(kind, `${name}.svg`, { name, dataFormat: 'svg', bitmapResolution: 1, bytes: TextEncoder.encode(svg) }, target)` (or for `uploadHdSprite`, create a new sprite containing that SVG costume, falling back to `vm.addSprite` for `.sprite2`/`.sprite3` files).
   - Export `wrapRasterAsHdSvg` so `drag-drop` (`use-hd-upload` setting) reuses the exact same conversion.

---

## 18. `editor-compact` (Compact Chrome Spacing & `hideLabels`)

**Reference:** `reference/scratch-gui/src/addons/addons/editor-compact/userstyle.css:1-512`, `hide-labels.css:1-66`  
**Current Gap:** 0 code refs; fixed layout constants everywhere (`MENU_BAR_HEIGHT = 48`, `HEADER_HEIGHT = 44`, `sprite_info::HEIGHT = 101`, `BUTTON_SIZE = 34`, paint/sound labels always shown).

### Exact Edits
1. **`crates/rw-addons/src/theme.rs`**:
   - Add `CompactMetrics` struct + `SettingsStore::compact(&self) -> CompactMetrics`:
     | Field | Vanilla | `editor-compact` (`userstyle.css`) |
     |---|---|---|
     | `enabled` | `false` | `true` |
     | `hide_labels` | `false` | `bool_setting("editor-compact", "hideLabels")` |
     | `menu_bar_height` | `48.0` | `32.0` (`2rem`, `L45`) |
     | `header_height` | `44.0` | `32.0` (`2rem`, `L221,261`) |
     | `stage_button_size` | `34.0` | `24.0` (`1.5rem`, `L228-230,254`) |
     | `stage_control_size` | `32.0` | `24.0` (`1.5rem`, `L228-230`) |
     | `sprite_info_height` | `101.0` | `76.0` (`4.75rem`, `L95`) |
     | `asset_selector_width` | `144.0` | `100.0` (`L305`) |
     | `action_menu_button` | `44.0` | `32.0` (`2rem`, `L197`) |
     | `category_bubble` | `20.0` | `16.0` (`1rem`, `L288`) |
     | `extension_btn_height` | `54.0` | `32.0` (`2rem`, `L300`) |
     | `tab_radius` | `16` | `8` (`0.5rem`, `L266`) |
     | `delete_badge_size` | `28.0` | `16.0` (`1rem`, `L172`) |
2. **Wire `CompactMetrics` across crates (all additive, zero change when disabled)**:
   - **`crates/rw-app/src/lib.rs:231-365, 1322-1486`**: Pass `compact` into `Layout::new_with_options` (`menu_bar` height `32`, `tab_list` & `stage_header` height `32`). In `show_tabs` / `draw_tab`: hide tab icons (`userstyle.css:268-270`), use `tab_radius = 8`, horizontal padding `16px` (`1rem`).
   - **`crates/rw-gui/src/menu_bar.rs:242-385, 505-525`**: When `compact.enabled`: hide divider (`userstyle.css:27`), hide menu icons at `> 1024px` (keep first icon at `<= 1024px`, `L26-41`), button heights `24px` (`1.5rem`, `L63`), title input height `24px` (`1.5rem`, `L72`).
   - **`crates/rw-gui/src/stage_header.rs:20-30, 178-399` & `controls.rs`**: Use `compact.stage_button_size` (`24px` in non-fullscreen editor mode) and `compact.stage_control_size` (`24px`) for green flag, pause, stop, size toggles, fullscreen, hide-stage, debugger, gamepad — eliminates kitchen-sink `1024px` / small-stage overlaps!
   - **`crates/rw-gui/src/target_pane.rs:138-167`, `sprite_info.rs:17-69`, `selector_item.rs:179-207`, `action_menu.rs`**: Use `compact.sprite_info_height` (`76px`, padding `8px`, `24px` inputs, `40px` small/larger widths), `compact.delete_badge_size` (`16px`), `compact.action_menu_button` (`32px`).
   - **`crates/rw-gui/src/asset_list.rs:620` (`selector_width`)**: Return `compact.asset_selector_width` (`100.0`).
   - **`crates/rw-blocks/src/widgets.rs:543-619` & `input.rs:148, 779, 851`**: Use `compact.category_bubble` (`16.0`) and `compact.extension_btn_height` (`32.0`) when `!columns_mode`.
   - **`hideLabels` in `crates/rw-paint/src/toolbar.rs:287-305` & `crates/rw-sound/src/editor/mod.rs`**:
     - In `rw-paint/src/toolbar.rs`: when `compact.hide_labels` is true, `labeled()` renders a `24×24` bordered icon-only button (`20×20` icon, `1px` border `ui_black_transparent`, `corner_radius = 4`, hover tooltip `&spec.label`), omits dashed borders, and hides `Costume` / `Fill` / `Outline` text labels (`hide-labels.css:1-46`).
     - In `rw-sound/src/editor/mod.rs`: when `compact.hide_labels` is true, render compact `24×24` icon-only effect/tool buttons with hover tooltips.

---

## 19. `tw-disable-cloud-variables` (`can_add_cloud_variable` & Host Wiring)

**Reference:** `reference/scratch-gui/src/addons/addons/tw-disable-cloud-variables/userscript.js:1-6`  
**Current Gap:** `web/addons/index.js:90` calls nonexistent `host.setCloudEnabled(false)`, `web/editor-actions.js:50` still emits `cloudVariablesChanged: { enabled: true }`, and `crates/rw-blocks/src/widgets.rs:2126` hardcodes `can_add_cloud_variable: true`.

### Exact Edits
1. **`web/editor-actions.js:28, 50, 125-153` & `web/host.js:522-566`**:
   - Add `setCloudEnabled(enabled, forceDisable = false)` to `editorActions`: sets `cloudEnabled = Boolean(enabled)`, tracks `cloudLockedOff = Boolean(forceDisable)`, calls `if (!cloudEnabled) vm.setCloudProvider(null)`, and calls `emit('cloudVariablesChanged', { enabled: cloudEnabled })`.
   - In `'tw.toggleCloudVariables'`: if `cloudLockedOff`, keep `cloudEnabled = false` and emit `{ enabled: false }`.
   - Expose `setCloudEnabled: (enabled) => editor.setCloudEnabled(enabled, !enabled)` on `window.rustwarpHost` (`web/host.js:522-566`).
2. **`web/addons/index.js:89-92`**:
   - Keep `host.setCloudEnabled(false)` — now actually invokes `editor.setCloudEnabled(false, true)` and emits `cloudVariablesChanged: { enabled: false }`!
3. **`crates/rw-blocks/src/widgets.rs:2121-2128`**:
   - Replace `can_add_cloud_variable: true` with:
     ```rust
     let cloud_allowed = state.cloud_variables_enabled
         && !self.addon_settings.as_deref().is_some_and(|s| s.enabled("tw-disable-cloud-variables"));
     prompt.kind = PromptKind::Variable {
         show_variable_options: true,
         is_stage: state.editing().is_some_and(|target| target.is_stage),
         show_list_message: kind == "list",
         show_cloud_option: kind.is_empty() && cloud_allowed,
         can_add_cloud_variable: cloud_allowed,
         is_adding_cloud_variable_scratch_safe: cloud_count < 10,
     };
     ```
4. **`crates/rw-gui/src/menu_bar.rs:812-819`**:
   - When `Addons::settings_for(ctx).is_some_and(|s| s.enabled("tw-disable-cloud-variables"))`, omit (or disable) the `ToggleCloudVariables` entry in the Edit menu (matching TurboWarp hiding cloud controls when disabled by addon).

---

## 20. `block-count` (`host.notify()` + Hide in Player Mode + Timer Cleanup)

**Reference:** `reference/scratch-gui/src/addons/addons/block-count/blockcount.js`  
**Current Gap:** (1) `web/addons/runtime.js:242-251` updates `blockCount` after 1000ms debounce WITHOUT calling `host?.notify?.()`, leaving UI stale until mouse move; (2) `crates/rw-gui/src/menu_bar.rs:527` draws `"Blocks: N"` even in `?player=1` mode despite `editorOnly: true`; (3) `updateTimer` is not cleared on disable.

### Exact Edits
1. **`web/addons/runtime.js:240-256`**:
   - Call `host?.notify?.()` inside `update()` whenever `blockCount` is recomputed!
   - Add `addon.self.addEventListener("disabled", () => { clearTimeout(updateTimer); host?.notify?.(); });`.
2. **`crates/rw-gui/src/menu_bar.rs:527-541`**:
   - Gate on `!player`:
     ```rust
     if !player && let Some(count) = Addons::block_count_for(&ctx) {
     ```
   - Localize label via `rw_i18n::addon_msg_or("block-count/blocks", "Blocks: {num}").replace("{num}", &count.to_string())`.

---

## 21. `editor-devtools` (`paste_at_cursor`, `unused_locals`, `Ctrl+Arrow` Costumes)

**Reference:** `reference/scratch-gui/src/addons/addons/editor-devtools/DevTools.js:250-318, 588-673`  
**Current Gap:** `paste_at_cursor()` (`blocks.rs:263`) and `unused_locals()` (`blocks.rs:1103`) have 0 callers; `Ctrl+ArrowLeft/Right` costume switching is absent.

### Exact Edits
1. **`paste_at_cursor` (`crates/rw-blocks/src/input.rs:742-753` & `crates/rw-blocks/src/widgets.rs:1072`)**:
   - Pass `workspace: Rect` into `Editor::shortcuts(&mut self, ui, workspace, rt)`.
   - On `paste` (`L742`):
     ```rust
     let paste_at = self
         .addon_settings
         .as_deref()
         .filter(|s| s.paste_at_cursor())
         .and_then(|s| {
             ui.ctx()
                 .pointer_hover_pos()
                 .filter(|p| workspace.contains(*p))
                 .map(|p| s.snap_script(self.view(workspace).world(p)))
         })
         .unwrap_or(at);
     ```
     Use `paste_at` for both `include_next == true` (`self.paste_blocks(&source, &id, paste_at, rt)`) and `include_next == false`.
   - In `widgets.rs:1072` (`BlockAction::Paste`), apply `settings.snap_script(self.context_at)`.
2. **`unused_locals` (`crates/rw-blocks/src/addon_hooks.rs:690-747` & `crates/rw-blocks/src/widgets.rs:8-25, 2009-2057`)**:
   - At the end of `cleanup_plus` (only when `make_space.is_none()`):
     - Build `referenced: BTreeSet<&str>` of every `field.id` across `self.workspace.blocks.values()`.
     - Collect local variable IDs (`var.local && var.kind.is_empty()`) and local list IDs (`var.local && var.kind == "list"`).
     - Call `rw_addons::blocks::unused_locals(local_var_ids, &referenced)` and `rw_addons::blocks::unused_locals(local_list_ids, &referenced)`.
     - If either list is non-empty, open a confirmation dialog `Dialog::DeleteUnusedLocals { vars: Vec<(Id, String)>, lists: Vec<(Id, String)> }` (matching `DevTools.js:266-315`: *"Found N unused local variables. Here is a list of them: a, b. Would you like to delete them?"*, then same for lists; on OK, remove them from `self.workspace.variables` and call `self.finish(before, rt)` so `var_delete` events sync to VM!).
3. **`Ctrl/Cmd+ArrowLeft` / `Ctrl/Cmd+ArrowRight` Costumes (`crates/rw-app/src/lib.rs:632-647`)**:
   - Inside `EditorTab::Costumes` when `!ctx.text_edit_focused()` and `self.addons.active().enabled("editor-devtools")`:
     - Consume `Modifiers::COMMAND + Key::ArrowLeft` (delta `-1`) and `Modifiers::COMMAND + Key::ArrowRight` (delta `+1`).
     - If `let Some(target) = state.editing()` and `!target.costumes.is_empty()`:
       - Compute `next = (current as isize + delta).clamp(0, target.costumes.len() as isize - 1) as usize`.
       - If `next != current`, update `*selection = Some((target.id.clone(), next))`, send `Command::Raw { method: "setCostume".into(), args_json: format!("[{next}]") }`, and `ctx.request_repaint()`.

---

## 22. `block-switching` (`argument_switches`, `customargsmode`, Clean Menu Labels)

**Reference:** `reference/scratch-gui/src/addons/addons/block-switching/userscript.js:942-1066`  
**Current Gap:** `SettingsStore::argument_switches()` (`crates/rw-addons/src/switches.rs:92-119`) is unconsumed, `customargsmode` is unread, and `widgets.rs:908-916` leaks raw `%1` placeholders & raw opcode `motion setx`.

### Exact Edits
1. **`crates/rw-blocks/src/widgets.rs:149, 901-918, 1097-1101`**:
   - Change `MenuAction::Switch(&'static rw_addons::switches::BlockSwitch)` → `MenuAction::Switch(rw_addons::switches::BlockSwitch)` (owned clone, allowing both static `RULES` and dynamic `argument_switches`).
   - Add `argument_switches` wiring right after `block_switches` (`L902-918`):
     - When `matches!(block.opcode.as_str(), "argument_reporter_boolean" | "argument_reporter_string_number")` and `!block.shadow` and `settings.enabled("block-switching") && settings.bool_setting("block-switching", "customargs")`:
       - Determine `want_bool = block.opcode == "argument_reporter_boolean"`.
       - Helper `extract_proto_args(proto: &Block, want_bool: bool) -> Vec<String>`: parse `proccode` `%[nbs]` tokens paired with `argumentnames` JSON array (`userscript.js:1034-1060`).
       - Read `mode = settings.string_setting("block-switching", "customargsmode")`:
         - `"all"`: iterate all `procedures_prototype` blocks in `self.workspace.blocks.values()` and collect matching-shape argument names.
         - `"defOnly"` (default): walk `self.workspace.parents()` from `id` to root block; if root has `opcode == "procedures_definition"`, read its `custom_block` prototype and collect matching-shape argument names (else empty).
       - `current = block.fields.get("VALUE").map(|f| f.text.as_str()).unwrap_or_default()`.
       - Call `settings.argument_switches(current, arg_names.iter().map(String::as_str))` and emit each switch entry (`enabled = !rule.is_noop` or clickable noop matching upstream, label = `rule.msg`).
   - Clean up switch label fallback at `L908-916`:
     - When `rule.msg` is `None`, resolve `target_opcode = rule.opcode.as_deref().unwrap_or(&block.opcode)` (fixes `noopSwitch` showing raw `"motion setx"`!), look up `definitions::definition(&self.definitions, target_opcode)`, join row messages, and replace `%1`/`%2`... tokens with clean spaces / `"()"` (or localize via `rw_i18n::addon_msg_or(&format!("block-switching/{target_opcode}"), ...)`).

---

## 23. `custom-zoom` (`0.01` Min Zoom, `zoomSpeed`, `startZoom`, `autohide` + `speed`)

**Reference:** `reference/scratch-gui/src/addons/addons/custom-zoom/userscript.js:1-90`, `style.css:1-13`  
**Current Gap:** `crates/rw-blocks/src/lib.rs:932` clamps `min_zoom()` at `0.05` (fails Batch 11 Part C!), `zoomSpeed` does not scale mouse-wheel zoom, `startZoom` is never applied on initial workspace load, and `autohide` ignores `speed` animation & RTL placement.

### Exact Edits
1. **`crates/rw-blocks/src/lib.rs:238-242, 931-936`**:
   - Lower floor in `Editor::min_zoom()`:
     ```rust
     fn min_zoom(&self) -> f32 {
         self.options.min_zoom.max(0.01)
     }
     ```
   - Track `zoom_initialized: bool` and `zoom_controls_alpha: f32` (or slide progress `0.0..=1.0`).
   - On first `refresh_addon_options` (when `!self.zoom_initialized`), set `self.zoom = self.options.start_zoom.clamp(self.min_zoom(), self.max_zoom()); self.zoom_initialized = true;`.
2. **`crates/rw-addons/src/blocks.rs:171-177, 331-345`**:
   - Add `pub speed_secs: f32` to `Zoom`:
     - `"none" => 0.0`, `"short" => 0.2`, `"default" => 0.3`, `"long" => 0.5` (`custom-zoom/userscript.js:6-11`).
3. **`crates/rw-blocks/src/addon_hooks.rs:24-35`, `input.rs:84-90, 893-900`, `widgets.rs:445-458`**:
   - In `input.rs:85-86`: apply `zoomSpeed` multiplier to wheel zoom delta: `let effective_zoom = zoom.powf(self.options.zoom_step_multiplier);` (where `zoom_step_multiplier = zoom.speed_multiplier`, default `1.0`).
   - In `input.rs:893-900` (`zoom_buttons`): accept `rtl: bool` and `slide_offset: f32` — anchor at `rect.left_bottom() + vec2(23.0 - slide_offset, ...)` in RTL and `rect.right_bottom() - vec2(59.0 - slide_offset, ...)` in LTR.
   - Autohide trigger rect (`60×148` at bottom-right in LTR / bottom-left in RTL, matching `custom-zoom/style.css:1-8`): animate `slide_t` with `zoom.speed_secs` (`slide_offset = (1.0 - slide_t) * 80.0`), keeping buttons visible & clickable while `slide_t > 0.05`.

---

## 24. `custom-menu-bar` (`<= 1024px` Icons-Only & Hide Carets in `labels` Mode)

**Reference:** `reference/scratch-gui/src/addons/addons/custom-menu-bar/menu-labels.css:1-19`, `menu-icons.css:1-5`  
**Current Gap:** (1) `crates/rw-addons/src/theme.rs:86` returns `MenuLabels::Both` at `<= 1024px` instead of `MenuLabels::Icons`; (2) `crates/rw-gui/src/menu_bar.rs:281-292, 428-438, 463-473` renders dropdown carets `▾` in `"labels"` mode even though upstream hides all `> img` children.

### Exact Edits
1. **`crates/rw-addons/src/theme.rs:80-90`**:
   - Fix `menu_labels`:
     ```rust
     pub fn menu_labels(&self, viewport_width: f32) -> MenuLabels {
         let narrow = viewport_width <= 1024.0;
         if !self.enabled("custom-menu-bar") {
             return if narrow { MenuLabels::Icons } else { MenuLabels::Both };
         }
         match self.string_setting("custom-menu-bar", "menu-labels") {
             "icons" => MenuLabels::Icons,
             "labels" if narrow => MenuLabels::Icons,
             "labels" => MenuLabels::Labels,
             _ if narrow => MenuLabels::Icons,
             _ => MenuLabels::Both,
         }
     }
     ```
2. **`crates/rw-gui/src/menu_bar.rs:242, 281-295, 428-438, 463-473`**:
   - At `L242`: when `settings` is `None`, also collapse at `bar_rect.width() <= 1024.0` → `MenuLabels::Icons` (matching `menu-bar.css` `@media (max-width: 1024px)`).
   - Compute `let show_carets = show_icons;` (in `"labels"` mode, `show_icons` is `false`, so both left icons AND `Icon::DropdownCaret` are hidden — exact match to `menu-labels.css:1-3`!).
   - Gate width addition at `L291` (`if has_caret[index] && show_carets { 8.0 } else { 0.0 }`) and caret painting at `L428` and `L463` (`if has_caret[index] && show_carets`).

---

## 25. `tw-straighten-comments` (Header-Center Y Alignment)

**Reference:** `reference/scratch-gui/src/addons/addons/tw-straighten-comments/userscript.js:1-11`  
**Current Gap:** `crates/rw-blocks/src/input.rs:410-414` sets `comment.at.y = block.at.y`, aligning the top edge of the comment to the block's origin instead of centering the 32px comment header vertically on the parent block's connector anchor!

### Exact Edits
1. **`crates/rw-blocks/src/input.rs:409-415`**:
   - Align comment header center (`comment.at.y + 16.0`, where `comment_header(comment).height() == 32.0`) to `block.bounds.center().y` (the exact Y used by `draw_comments` at `widgets.rs:665` `view.rect(block.bounds).right_center()` → `header.left_center()`):
     ```rust
     if self
         .addon_settings
         .as_deref()
         .is_some_and(|settings| settings.enabled("tw-straighten-comments"))
         && let Some(block) = comment.block.as_deref().and_then(|id| self.layout.block(id))
     {
         comment.at.y = block.bounds.center().y - comment_header(comment).height() * 0.5;
     }
     ```
2. **`crates/rw-blocks/src/widgets.rs:638-643`** *(live drag preview parity)*:
   - Optionally keep drag free during drag and snap cleanly on release (matching `endBubbleDrag` in `userscript.js:4-9`).

---

## 26. `addons.html`: Idle GPU Fix, Static `OnceLock` `themed_icon` Cache & UI Polish

**Current Gaps:**
1. `crates/rw-addons/src/settings_ui.rs:276-281` auto-focuses the search `TextEdit` on frame 0 (`!self.first_frame && self.search.is_empty()`), causing egui's text caret blink timer (`~500ms`) to trigger **2 GPU submits/s forever** on an idle `addons.html` tab!
2. `crates/rw-addons/src/settings_ui.rs:35-61` (`themed_icon`) runs 4× `String::replace` + `format!` + `into_bytes()` (~85 times per frame across 81 addon cards + header icons), allocating fresh owned `Vec<u8>` buffers every frame.
3. **P1-6 (`settings_ui.rs:874-893`)**: `SettingKind::Color` only calls `ui.color_edit_button_srgb(&mut color)` with no `#RRGGBB` hex text input inside the color picker popup (or beside the swatch), so users/tests cannot type or paste an exact hex color.
4. **P2-3a (`settings_ui.rs:904-920`)**: `TextEdit::singleline(draft).frame(frame).margin(Margin::symmetric(12, 0))` loses all left/right padding because in egui 0.37 (`text_edit/builder.rs:693-705`) passing `.frame(frame)` completely ignores `.margin(...)` — causing integer/text digits to touch the `20px` left pill curve (`reference/scratch-gui/src/addons/settings/settings.css:426` requires `padding: 8px 12px`).
5. **P2-3b (`settings_ui.rs:1033-1070`)**: `dirty_notice` paints on `egui::Order::Foreground` unconditionally, floating ABOVE dimmed confirmation modals (`egui::Modal` renders on `Order::Middle` / modal backdrop), and `ui.horizontal(...)` aligns text top-left instead of vertically centered (`settings.css:559-576`).
6. **P2-3c (`settings_ui.rs:674-679`)**: Credit hyperlinks use `colors.text(...)` (plain body color, no underline) instead of `$link-color` + `text-decoration: underline` (`settings.css:27-30`).
7. **P2-3d (`settings_ui.rs:1092, 1135, 1137, 1150`)**: Confirmation and error dialog buttons hardcode English `"OK"`, `"Enable"`, `"Copy"`, `"Cancel"` instead of `rw_i18n::t(...)`.

### Exact Edits
1. **`crates/rw-addons/src/settings_ui.rs:276-281` (Zero Idle GPU Submits)**:
   - Remove the unconditional first-frame auto-focus `(!self.first_frame && self.search.is_empty()) ||`:
     ```rust
     if !response.has_focus()
         && ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::F))
     {
         response.request_focus();
     }
     ```
   - Notice lines `284-317` ALREADY intercept any typed non-space character when nothing is focused, append it to `self.search`, and focus the search bar — so UX is 100% preserved (typing immediately searches, `Ctrl/Cmd+F` focuses search) while an idle `addons.html` page has **0.0 GPU submits/s**!
2. **`crates/rw-addons/src/settings_ui.rs:33-61` (Static `OnceLock` `themed_icon` Cache)**:
   - Replace per-frame string replacement + allocation with compile-time static URI + per-icon `OnceLock<&'static [u8]>` inside `icon_tinted!`:
     ```rust
     fn recolor_white_svg(raw: &'static [u8]) -> &'static [u8] {
         let svg = std::str::from_utf8(raw).unwrap_or_default();
         let white = svg
             .replace("fill=\"black\"", "fill=\"#ffffff\"")
             .replace("fill=\"#000\"", "fill=\"#ffffff\"")
             .replace("fill=\"#000000\"", "fill=\"#ffffff\"");
         let white = if !white.contains("fill=\"#ffffff\"") {
             white.replacen("<svg ", "<svg fill=\"#ffffff\" ", 1)
         } else {
             white
         };
         Box::leak(white.into_bytes().into_boxed_slice())
     }

     macro_rules! icon_tinted {
         ($name:literal, $color:expr) => {{
             static CACHED: std::sync::OnceLock<&'static [u8]> = std::sync::OnceLock::new();
             let bytes = *CACHED.get_or_init(|| {
                 recolor_white_svg(
                     include_bytes!(concat!("../assets/icons/", $name, ".svg")).as_slice(),
                 )
             });
             egui::Image::from_bytes(
                 concat!("bytes://addon-settings/", $name, "-themed.svg"),
                 bytes,
             )
             .tint($color)
         }};
     }
     ```
   - Zero heap allocations per frame (computed once per process per icon, ~5 icons total), static `Cow::Borrowed` URI, `Bytes::Static` slice -> egui texture cache hits in O(1)!
3. **`crates/rw-addons/src/settings_ui.rs:874-893` (P1-6: Color Picker `#RRGGBB` Hex Input)**:
   - Replace `ui.color_edit_button_srgb(&mut color)` with a custom swatch button (`100×30`, matching `settings.css:449-458` `border-radius: 4px 0 0 4px`) + `egui::Popup::from_toggle_button_response(&swatch)` containing BOTH `egui::color_picker::color_picker_color32(ui, &mut srgba, egui::color_picker::Alpha::Opaque)` AND a synced `#RRGGBB` `TextEdit::singleline` hex input row:
     - Store per-setting hex text draft in `self.drafts` keyed by `let hex_id = ui.scope_id().with("color-hex");`, initialized to `format!("#{r:02x}{g:02x}{b:02x}")`.
     - When `color_picker_color32` changes `srgba`, update `*draft = format!("#{:02x}{:02x}{:02x}", srgba.r(), srgba.g(), srgba.b())` and set `update = Some(json!(draft.clone()))`.
     - Render `ui.horizontal(|ui| { ui.label(colors.text("Hex", 12.0)); let resp = ui.add_sized(vec2(96.0, 28.0), TextEdit::singleline(draft).id(hex_id).font(FontId::monospace(13.0))); ... })`:
       - On `resp.changed()` or `resp.lost_focus()`: normalize optional leading `#`, parse 6-digit hex (`u8::from_str_radix` for R/G/B) or 3-digit shorthand `#RGB` (`#abc` → `#aabbcc`), update `srgba` and set `update = Some(json!(format!("#{r:02x}{g:02x}{b:02x}")))`.
       - On `resp.lost_focus()` with invalid text, revert `*draft = format!("#{r:02x}{g:02x}{b:02x}")`.
     - When `reset_button` is clicked (`L890`), also `self.drafts.remove(&hex_id)` so the hex field immediately reflects the reset default color.
4. **`crates/rw-addons/src/settings_ui.rs:904-920` (P2-3a: Pill Integer/Text Input Left Padding)**:
   - Move padding directly onto `Frame::inner_margin` (matching `settings.css:426` `padding: 8px 12px;`) because egui 0.37 ignores `TextEdit::margin(...)` whenever `TextEdit::frame(frame)` is set (`egui-0.37.0/src/widgets/text_edit/builder.rs:693-705`):
     ```rust
     let frame = Frame::new()
         .fill(colors.input)
         .stroke(colors.border())
         .inner_margin(Margin {
             left: 12,
             right: 8,
             top: 8,
             bottom: 8,
         })
         .corner_radius(CornerRadius {
             nw: 20,
             sw: 20,
             ..CornerRadius::ZERO
         });
     let response = ui.add_sized(
         vec2(75.0, 35.0),
         TextEdit::singleline(draft)
             .id(id)
             .font(FontId::proportional(14.0))
             .frame(frame)
             .align(Align2::LEFT_CENTER),
     );
     ```
   - This gives full `12px` left inset away from the `20px` left pill curve (and `8px` top/bottom/right matching `settings.css:426`) without changing the `75×35` outer box size.
5. **`crates/rw-addons/src/settings_ui.rs:191-195, 1033-1070` (P2-3b: Dirty Reload Banner Z-Order & Vertical Centering)**:
   - At `L191-195`: pass `let modal_open = self.dialog.is_some() || self.error.is_some();` into `self.dirty_notice(ui, header, &colors, modal_open)` (or gate Z-order inside `dirty_notice`).
   - At `L1044-1047`: use `egui::Order::Middle` (instead of `egui::Order::Foreground`) — and render `dirty_notice` BEFORE `self.dialogs(...)` (which already runs at `L216`, where `egui::Modal` draws its backdrop + dialog card on top of earlier `Order::Middle` areas, OR explicitly use `Order::Background`/`Order::Middle` and pass `Sense` disabled when `modal_open` so the dirty banner sits cleanly **behind** the modal's dimmed backdrop and cannot be clicked while a modal is open).
   - At `L1038`: match `settings.css:559` `top: calc(100% - 8px)` (`let top = header.bottom() - 8.0;` or `header.bottom() + 2.0` if avoiding header overlap).
   - At `L1055-1064`: replace `ui.horizontal(...)` with `ui.with_layout(Layout::left_to_right(Align::Center), |ui| { ui.set_min_height(32.0); ... })` so the `16px` message label and `32px` `"Reload now"` button are vertically centered (`settings.css:574-576` `display: flex; align-items: center;`).
6. **`crates/rw-addons/src/settings_ui.rs:664-682` (P2-3c: Credit Hyperlinks Underline & Link Color)**:
   - Match `settings.css:27-30` (`a[href] { color: $link-color; text-decoration: underline; }`):
     ```rust
     for (i, credit) in addon.credits.iter().enumerate() {
         if let Some(link) = &credit.link {
             let label = RichText::new(&credit.name)
                 .size(14.0)
                 .color(colors.theme.link_color)
                 .underline();
             ui.hyperlink_to(label, link);
         } else {
             ui.label(colors.text(&credit.name, 14.0));
         }
         if i + 1 < addon.credits.len() {
             ui.label(colors.text(",", 14.0));
         }
     }
     ```
   - Keeps the comma non-underlined/non-linked (exact match to `settings.jsx`), uses `colors.theme.link_color` (`#2255dd` light / `#44aaff` dark), and underlines all clickable credit links.
7. **`crates/rw-addons/Cargo.toml:7-15` & `crates/rw-addons/src/settings_ui.rs:1092, 1135, 1137, 1150` (P2-3d: Confirmation Dialog Buttons i18n)**:
   - Add `rw-i18n.workspace = true` to `crates/rw-addons/Cargo.toml` `[dependencies]` (ensuring `rw_i18n::set_locale` is already synced by the shell, or call `rw_i18n::t(...)` directly).
   - Replace the 4 hardcoded English button strings in `SettingsPage::dialogs`:
     - `L1092`: `button_text("OK", colors)` → `button_text(rw_i18n::t("gui.prompt.ok", "OK"), colors)`
     - `L1135`: `Dialog::Danger(_) => "Enable"` → `Dialog::Danger(_) => rw_i18n::t("tw.addons.confirmEnable", "Enable")` *(or `rw_i18n::t("gui.prompt.ok", "OK")` if matching native `confirm()` — keep `"Enable"` as default fallback with `rw_i18n::t("tw.addons.enable", "Enable")`)*
     - `L1137`: `Dialog::Export => "Copy"` → `Dialog::Export => rw_i18n::t("tw.copy", "Copy")` *(or `rw_i18n::addon_msg_or("copy-reporter/copy-value", "Copy")` — using `rw_i18n::t("tw.addons.copy", "Copy")`)*
     - `L1150`: `button_text("Cancel", colors)` → `button_text(rw_i18n::t("gui.prompt.cancel", "Cancel"), colors)`
   - Also localize `L361` `"Close"` (`rw_i18n::t("gui.modal.close", "Close")`) for consistency when `closable` is true.

---

## 27. `verify_batches.mjs --suite=batch11` Extra Regression Fixes

Two critical assertions in `runBatch11` (`verify_batches.mjs:4816-5151`) depend on these surgical fixes:

### 27.1 `editor-number-arrow-keys`: Fast `Shift+ArrowUp` (10 → 20) & Modifier Race (`verify_batches.mjs:4926-4950`)
- **Root Cause 1 (`crates/rw-blocks/src/widgets.rs:1679-1729`)**: `egui::TextEdit::singleline` runs BEFORE `settings.step_number(ui, &mut edit.value)`. When `Shift+ArrowUp` arrives, `TextEdit` consumes the key event for selection movement, so `step_number` never sees it!
  - **Fix**: Give the `TextEdit` a deterministic ID `let text_id = ui.make_persistent_id(("field-edit", &edit.block, &edit.field.arg.name));`. **BEFORE** `ui.add(TextEdit::singleline(...).id(text_id))`, check if `ui.memory(|m| m.has_focus(text_id))` (or `edit.fresh`) and call `settings.step_number(ui, &mut edit.value)` FIRST! If `step_number` returns `true`, run `restrict_number_input` (when `numeric`) and move cursor to end of `edit.value` after `TextEdit` renders.
- **Root Cause 2 (`crates/rw-addons/src/blocks.rs:382-417`)**:
  1. Inspect `ui.input_mut(|input| ...)` directly over `input.events` for `egui::Event::Key { key: Key::ArrowUp | Key::ArrowDown, pressed: true, modifiers, .. }` (ignoring when `modifiers.ctrl || modifiers.mac_cmd`), checking `modifiers.shift` → `"shift"`, `modifiers.alt` → `"alt"`, else `"regular"` on the **event's own `modifiers`** (and removing that event from `input.events` so `TextEdit` cannot also process it). This completely eliminates the same-frame modifier keyup race!
  2. In `L410-416`, accept BOTH manifest enum IDs AND raw numeric strings (matching `verify_batches.mjs:4834-4836` which passes `regular: '1', shift: '10', alt: '0.1'`):
     ```rust
     match self.string_setting(addon, mode) {
         "hundredth" | "0.01" => "0.01",
         "tenth" | "0.1" => "0.1",
         "one" | "1" => "1",
         "ten" | "10" => "10",
         "none" | "0" => "0",
         other if decimal(other).is_some() => other,
         _ => "0",
     }
     ```
  3. Because `widgets.rs:1679` already runs for both numeric and string (`field_input`) fields and `step_number` returns `false` when `decimal(value.trim())` is `None`, moving `step_number` above `TextEdit` automatically works for `say [10]` as well!
- **P1 Panic Safety Guard (`crates/rw-addons/src/blocks.rs:428-439`)**:
  - `L431` (`step.abs().checked_mul(step_factor)`) panics/overflows on `i128::MIN` (if a user types a 39-digit negative custom step `-170141183460469231731687303715884105728`), and `L437` (`direction * step`) performs unchecked signed multiplication.
  - **Fix**: Switch step magnitude arithmetic to `u128` (`unsigned_abs()`) + `checked_add_unsigned` / `checked_sub_unsigned`:
    ```rust
    let Some(step_factor) = 10_u128.checked_pow(scale - step_places) else {
        return false;
    };
    let Some(step_mag) = step.unsigned_abs().checked_mul(step_factor) else {
        return false;
    };
    let Some(unit) = 10_u128.checked_pow(scale) else {
        return false;
    };
    let Some(next) = (if direction >= 0 {
        current.checked_add_unsigned(step_mag)
    } else {
        current.checked_sub_unsigned(step_mag)
    }) else {
        return false;
    };
    ```
  - Completely eliminates signed overflow/panic across the full `i128` domain (including `i128::MIN` and `i128::MAX`).

### 27.2 `hide-stage` Dynamic Disable/Re-Enable State Leak (`verify_batches.mjs:5022-5110`)
- **Root Cause (`crates/rw-addons/src/lib.rs:229-248`, `stage.rs:118-124`)**: When `hide-stage` is dynamically disabled via `BroadcastChannel('addons-change')`, `self.active.enabled("hide-stage")` becomes `false` (so `stage_hidden()` returns `false`), **but `self.stage.hide` remains `true`!** As soon as the user re-enables `hide-stage`, `self.active.enabled("hide-stage") && self.stage.hide` immediately flips back to `true`, hiding the stage unexpectedly!
- **Fix (`crates/rw-addons/src/lib.rs:235-248`)**:
  - Right after `self.before_frame_settings(ctx);` in `Addons::before_frame`:
    ```rust
    if !self.active.enabled("hide-stage") {
        self.stage.hide = false;
    }
    if !self.active.enabled("debugger") {
        self.stage.debugger = false;
    }
    if !self.active.enabled("gamepad") {
        self.stage.gamepad = false;
    }
    ```
  - *(Also add a `window.addEventListener("storage", ...)` listener for key `"tw:addons"` in `crates/rw-addons/src/platform.rs` and `web/addons/index.js:186-191` so cross-tab `localStorage` edits sync even without `BroadcastChannel`.)*

---

## 28. Complete File Ownership & Impact Map

| File | Crate / Layer | Summary of Changes |
|---|---|---|
| `crates/rw-core/src/lib.rs` | `rw-core` *(additive)* | Add `EditorTab::Variables` variant (§12) |
| `crates/rw-addons/src/theme.rs` | `rw-addons` | `ShapeScale` clamp/Default (§1), CSS `brightness`/`saturate` `zebra_color` (§4), `editor_theme3_uncolored_text` (§5/§6), `CompactMetrics` (§18), `custom-menu-bar` `<=1024px` `MenuLabels::Icons` (§24) |
| `crates/rw-addons/src/blocks.rs` | `rw-addons` | `cat_blocks()` (§2), `blocks2image` 4 split `BlockAction`s + `download_blocks_image` (§7), `play_editor_sound` (§11), `copy_text_to_clipboard` + `copy_icon` (§14), `Zoom.speed_secs` (§23), `step_number` event-modifier + numeric-string + `unsigned_abs`/`checked_{add,sub}_unsigned` P1 panic-safety fix (§27.1), `paint_comment_preview` comment color (§5) |
| `crates/rw-addons/src/stage.rs` | `rw-addons` | `SpritePropertiesConfig` (§16), `hd_upload_icon()` (§17), `MediaRecorderModal` UI in `show_stage_dialogs` (§8), `StageAddons` reset on disable (§27.2) |
| `crates/rw-addons/src/runtime.rs` | `rw-addons` | Add `MediaRecorderState` (§8) |
| `crates/rw-addons/src/variable_manager.rs` *(NEW)* | `rw-addons` | Live searchable Variables/Lists table panel (§12) |
| `crates/rw-addons/src/lib.rs` | `rw-addons` | Export `variable_manager`, reset `stage.{hide,debugger,gamepad}` when disabled (§27.2), expose `media_recorder_state_for` (§8) |
| `crates/rw-addons/src/platform.rs` | `rw-addons` | `copy_text` (§14), `storage` event listener (§27.2) |
| `crates/rw-addons/Cargo.toml` | `rw-addons` | Add `rw-i18n.workspace = true` for dialog button i18n (§26 P2-3d) |
| `crates/rw-addons/src/settings_ui.rs` | `rw-addons` | Remove frame-0 search auto-focus, `OnceLock` `icon_tinted!` cache, color picker `#RRGGBB` hex input (P1-6), pill `Frame::inner_margin` padding (P2-3a), dirty banner Z-order + center alignment (P2-3b), underlined `$link-color` credit links (P2-3c), i18n dialog buttons (P2-3d) (§26) |
| `crates/rw-addons/assets/icons/*` *(NEW)* | `rw-addons` | Copy `copy.svg` (§14), `sprite-info.svg`, `sprite-collapse.svg` (§16), `hd-upload.svg` (§17), `variable-manager.svg` (§12) |
| `crates/rw-blocks/src/geometry.rs` | `rw-blocks` | `BlockMetrics(ShapeScale)` + scaled notch/corner/bounds (§1), cat-ear hat curves + `CAT_HAT_HEIGHT` (§2), tinted `push_dropdown_arrow` (§5) |
| `crates/rw-blocks/src/layout.rs` | `rw-blocks` | Apply `ShapeScale` metrics (§1), `cat_ears` (§2), stop shading `Visual::Text` in zebra (§4), `Pen-color`/`sa-color`/`quaternary`/`dark_icons` (§5) |
| `crates/rw-blocks/src/render.rs` | `rw-blocks` | `ImageInstance.tint` for dark icons `repeat`/`rotate-*` (§5) |
| `crates/rw-blocks/src/export.rs` | `rw-blocks` | Full SVG serializer for workspace & selected stacks (`blocks2image`, §7) |
| `crates/rw-blocks/src/lib.rs` | `rw-blocks` | `hide-flyout` overlay & zero-jump `pan.x` compensation (§3), `columns` 2-col layout rects & RTL mirroring (§9), `min_zoom >= 0.01` & `zoom_initialized` (§23), `editor-sounds` delete hook (§11) |
| `crates/rw-blocks/src/addon_hooks.rs` | `rw-blocks` | `hide-flyout` slide animation + modes + drag deferral (§3), `custom-zoom` autohide + speed (§23), `cleanup_plus` `unused_locals` prompt (§21), `EditorTab::Variables` match arm (§12) |
| `crates/rw-blocks/src/input.rs` | `rw-blocks` | `hide-flyout` overlay hit-test (§3), `columns` category hit-test (§9), `no-script-bumping` guard (§10), `editor-sounds` click/delete triggers (§11), `paste_at_cursor` (§21), `custom-zoom` wheel speed + RTL `zoom_buttons` (§23), `tw-straighten-comments` header-center Y (§25) |
| `crates/rw-blocks/src/widgets.rs` | `rw-blocks` | Cat face overlay/blink/watch (§2), `editor-theme3` comment colors & quaternary hover (§5), `editor-colored-context-menus` `ScratchBlocks.Colours.text` (§6), `blocks2image` menu actions (§7), `columns` 2-col category renderer (§9), `no-script-bumping` guard (§10), `swap-local-global` flyout+block menu & Edit dialog (§13), `copy-reporter` bubble button + menu action (§14), `hide-new-variables` auto-show/suppress (§15), `tw-disable-cloud-variables` `can_add_cloud_variable` (§19), `block-switching` `argument_switches` + clean labels (§22), `step_number` BEFORE `TextEdit` (§27.1) |
| `crates/rw-blocks/src/toolbox.rs` | `rw-blocks` | `CAT_HAT_HEIGHT` flyout offset (§2) |
| `crates/rw-gui/src/menu_bar.rs` | `rw-gui` | `mediarecorder` Record button (§8), `editor-compact` 32px bar (§18), `tw-disable-cloud-variables` Edit menu hide (§19), `block-count` `!player` guard (§20), `custom-menu-bar` hide carets in `labels` mode (§24) |
| `crates/rw-gui/src/stage_header.rs` & `controls.rs` | `rw-gui` | `editor-compact` 24px button/control sizing (§18) |
| `crates/rw-gui/src/target_pane.rs`, `sprite_info.rs`, `sprite_list.rs`, `selector_item.rs`, `action_menu.rs`, `stage_selector.rs` | `rw-gui` | `sprite-properties` animated collapse + close bar + selected-tile info badge + double-click (§16), `better-img-uploads` HD Upload menu item (§17), `editor-compact` 76px info / 32px action menu / 16px delete badge (§18) |
| `crates/rw-gui/src/asset_list.rs` | `rw-gui` | `better-img-uploads` HD Upload item (§17), `editor-compact` 100px selector width (§18) |
| `crates/rw-paint/src/toolbar.rs` & `crates/rw-sound/src/editor/mod.rs` | `rw-paint`, `rw-sound` | `editor-compact` `hideLabels` icon-only 24px tool buttons (§18) |
| `crates/rw-app/src/lib.rs` | `rw-app` | `EditorTab::Variables` 4th tab + view (§12), `editor-compact` 32px menu/header/tab chrome (§18), `editor-devtools` `Ctrl+ArrowLeft/Right` costume switching (§21) |
| `web/addons/index.js`, `web/addons/runtime.js`, `web/addons/media/{click,delete}.mp3` | `web/` | `exportBlocksImage` (§7), `mediarecorder` capture/mix/download (§8), `editor-sounds` audio playback (§11), `getVariables`/`renameVariable`/`setVariableValue` (§12), `convertVariable` (§13), `host.addons.isEnabled` (§14), `block-count` `host.notify()` + timer cleanup (§20), `storage` listener (§27.2) |
| `web/host.js`, `web/editor-actions.js`, `web/asset-actions.js`, `web/monitors.js` | `web/` | `uploadHd*` immediate gestures + SVG HD wrapping (§17), `host.setCloudEnabled` (§19), monitor `"copy value"` menu item (§14) |

---

## 29. Build, Test & Verification Gate

After implementing all sections:
1. `cargo test --workspace && cargo clippy --workspace --all-targets` (zero warnings, all unit tests pass).
2. `cargo build --target wasm32-unknown-unknown -p rw-app --lib` + `web/build.sh` (rebuild `web/dist`).
3. Run `node verify_batches.mjs --suite=batch11` → verify `b11_addons_dark_and_menu_fixes` passes 4/4 sub-checks (`coloredMenuReadable`, `arrowKeys.ok`, `allows001Zoom`, `noHideStageLeak`).
4. Verify `addons.html` idle GPU submits = `0/s` over 2s window (and typing/Ctrl+F still immediately focuses search).
5. Spot-check `batch1` (`addons.html` lifecycle) and `batch2` (no idle WebGPU submit regression).
