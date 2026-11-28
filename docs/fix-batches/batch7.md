# Fix Batch 7 Implementation Blueprint — `rw-paint` Core, Vector/Bitmap Fidelity, CJK/Fonts, SVG Depth Safety, Perf & Paint Addons

**Target branch:** `integration` (`/Users/dia/.t3/projects/rustwarp`)
**Primary crates / paths:** `crates/rw-paint`, `crates/rw-addons`, `crates/rw-core`, `crates/rw-gui`, `crates/rw-app`, `crates/rw-theme`, `web/host.js`, `web/assets.js`
**Verification suite:** `scratch/w3-verify-suite/verify_batches.mjs --suite=batch7` + unit & visual parity checks below.

---

## 0. Verification Contract (`verify_batches.mjs` Batch 7)

All changes MUST satisfy the two automated Batch 7 Playwright checks in `scratch/w3-verify-suite/verify_batches.mjs:3296-3771`, plus the per-item unit/visual criteria in Sections 1–5:

1. **`b7_paint_viewbox_double_g_and_gradient_undo` (`verify_batches.mjs:3300-3552`):**
   - **Part A (Scaled `viewBox` + Double `<g>` + `viewBox` Export + Zero Bloat):**
     - Loads `<svg width="200" height="200" viewBox="0 0 100 100"><g transform="translate(0,0)"><g><rect x="10" y="10" width="80" height="80" fill="#ff3333" stroke="#000000" stroke-width="1"/></g></g></svg>`.
     - Switches to Costumes tab, presses `Cmd/Ctrl+A`, nudges `ArrowRight` 1× (`after1`) then 2× more (`after3`).
     - **PASS criteria:**
       - `after1.w >= 156 && after1.w <= 168 && after1.h >= 156 && after1.h <= 168` (exact expected `162 × 162`).
       - `after1.hasViewBox === true` (exported SVG contains `viewBox="..."`).
       - `Math.abs(after3.w - after1.w) <= 0.5 && Math.abs(after3.h - after1.h) <= 0.5` (zero `+1px` per-edit bloat).
   - **Part B (HSB Gradient Slider Preview/Commit — 1 `<linearGradient>` & 1 Undo):**
     - Loads 100×100 red rect SVG, selects it, clicks Fill swatch `(206, 182)`, clicks Horizontal Gradient icon, drags Hue slider 20 steps from `5%` to `68%`.
     - **PASS criteria:**
       - `afterDrag.linearGradientCount === 1` (not 20 leaked `<linearGradient>` definitions).
       - Single click on Undo `(375, 128)` reverts the entire drag in **1 step** (`stopColors` returns to initial `#ff0000` / solid fill, NOT 1/20th of the hue drag).

2. **`b7_paint_addons_and_bitmap_nearest` (`verify_batches.mjs:3555-3768`):**
   - Boots with `tw:addons = { 'disable-paste-offset': {enabled:true}, 'paint-skew': {enabled:true}, 'paint-snap': {enabled:true, 'enable-default':true}, 'onion-skinning': {enabled:false} }`.
   - **Part A (`paint-snap` magnet control):**
     - `scanRegion(page, 452, 642, 160, 34)` (bottom Paint bar between Convert to Bitmap `x<=440` and theme moon button `x>=622`) has `>= 35` non-white (`luminance < 235`) pixels.
   - **Part B (`disable-paste-offset` in Vector mode):**
     - Selects green rect, clicks toolbar Copy `(454, 180)` then Paste `(500, 180)`.
     - **PASS criteria:** `rects.length >= 2` and `Math.hypot(dx, dy) < 0.5` (zero `(10, 10)` offset).
   - **Part C (`paint-skew` in Bitmap mode):**
     - Undoes paste, clicks Convert to Bitmap `(380, 658)`, presses `Cmd/Ctrl+A`, holds `Control`/`Meta` and drags top-middle handle horizontally `+50px`.
     - **PASS criteria:** `Math.abs(afterSkew.signedDelta - beforeSkew.signedDelta) >= 8` px (top-row vs bottom-row center-X shear).

---

## 1. P0 — Safety, Core Correctness, Text/Fonts & Mode Parity

### 1.1 SVG Nesting Depth Cap (`MAX_SVG_DEPTH = 128`)

- **Current buggy behavior:**
  - `crates/rw-paint/src/vector.rs:55-101` (`Element::parse`) recurses on every child element with zero depth tracking. Several other helpers also recurse unboundedly over `Element::children`: `Element::write` (`vector.rs:467`), `Element::erase` (`vector.rs:380`), `Element::fill_at` (`vector.rs:338`), `Element::single_shape` (`vector.rs:1118`), `Element::single_shape_mut` (`vector.rs:1132`), `Element::has_id` (`vector.rs:1145`), `Element::contains_ids` (`vector.rs:1153`), `Element::collect_ids` (`vector.rs:1161`), `Element::rewrite_ids` (`vector.rs:1172`).
  - `crates/rw-paint/src/vector.rs:744-751` (`Vector::tree_with_fonts`) feeds raw SVG straight into `usvg::Tree::from_str(&svg, &options)` without checking nesting depth first.
  - `crates/rw-paint/src/onion.rs:131-133` calls `Vector::import` -> `tree()` with no depth guard.
  - **Failure mode (verified in `w3-fuzz-panic-audit/fuzz_report_2.json:151-185`):** 600 nested `<g>` elements triggers WASM `RuntimeError: memory access out of bounds` (linear stack overflow inside `usvg` recursive parser); 2500 nested `<g>` triggers JS `RangeError: Maximum call stack size exceeded`.
- **Reference TurboWarp behavior:**
  - Browser DOMParser / `paper.js` caps or gracefully fails deeply nested SVG without crashing the WASM heap or browser tab.
- **Proposed fix:**
  1. Add `pub const MAX_SVG_DEPTH: usize = 128;` in `crates/rw-paint/src/vector.rs`.
  2. Add a zero-recursion pre-pass validator `validate_svg_depth(svg: &str, max_depth: usize) -> Result<(), String>` using `roxmltree::Document::parse(svg)` with an explicit `Vec<(roxmltree::Node, usize)>` stack (never Rust call-stack recursion!). If any element exceeds `max_depth`, return `Err(format!("SVG nesting depth exceeds limit ({max_depth})"))`.
  3. Call `validate_svg_depth(svg, MAX_SVG_DEPTH)?` at the entry of **both** `Vector::import` (`vector.rs:644`) **and** `Vector::tree_with_fonts` (`vector.rs:744`, BEFORE `usvg::Tree::from_str`), and pass `depth: usize` into `Element::parse(node, depth)` returning `Option<Self>` / `Result` that refuses `depth > MAX_SVG_DEPTH` (so even programmatic `group()` calls cannot exceed `MAX_SVG_DEPTH`).
  4. In `Vector::group` (`vector.rs:883-902`), check max subtree depth of selected items + 1 <= `MAX_SVG_DEPTH`; if exceeded, no-op rather than exceeding the cap.
  5. When `Vector::import` returns `Err(msg)` in `editor.rs:687-703`, set `self.error = Some(msg)` and leave a valid empty `Vector::new(self.board)` without panicking; in `onion.rs:131`, silently skip layers whose import fails.
- **Verification:**
  - Unit test in `crates/rw-paint/src/vector.rs`: importing an SVG with 600 and 2500 nested `<g>` tags returns `Err(...)` cleanly on both native and `wasm32` without panicking or overflowing the stack; an SVG with 120 nested `<g>` tags imports and renders cleanly.

---

### 1.2 Vector Font Switch Writing XML `font-family="..."` Attribute

- **Current buggy behavior:**
  - `crates/rw-paint/src/vector.rs:114` (`Element::text`) writes `font-family` as an XML attribute (`node.set("font-family", font)`).
  - However, `crates/rw-paint/src/vector.rs:620` (`Item::replace_text`) calls `node.set_property("font-family", font)` and `crates/rw-paint/src/editor.rs:855,871` (`preview_font`, `commit_font`) call `vector.apply_property(items, "font-family", font)`.
  - `Element::set_property` (`vector.rs:190-208`) writes `style="font-family:Marker"` while **leaving the original XML attribute `font-family="Sans Serif"` untouched**!
  - `web/node_modules/@turbowarp/scratch-svg-renderer/src/font-inliner.js:54` scans SVGs exclusively with regex `/font-family="([^"]*)"/g`! Consequently, the Stage never sees `style="font-family:..."` and renders all 6 Scratch fonts (`Serif`, `Handwriting`, `Marker`, `Curly`, `Pixel`, `Scratch`) with the exact same fallback (`w3-paint-fonts-gradients-reshape/report_1c_all10_matrix.json:37-126`).
- **Reference TurboWarp behavior:**
  - `paper.js` exports `<text font-family="Marker" font-weight="normal" ...>` as XML attributes (never buried in `style="..."`), so `font-inliner.js:54` matches `font-family="Marker"` and embeds the `@font-face` CSS.
- **Proposed fix:**
  1. Add a helper `Element::remove_style_property(&mut self, name: &str)` in `crates/rw-paint/src/vector.rs` that strips `name: ...` from the `style` attribute (and removes `style` altogether if empty).
  2. In `Element::set_property` (`vector.rs:190-208`), for presentation attributes that Scratch/SVG tooling inspects as XML attributes — specifically `"font-family"`, `"font-weight"`, `"font-size"`, `"fill"`, `"stroke"`, `"stroke-width"`, `"fill-rule"` — write the XML attribute `self.set(name, value)` AND call `self.remove_style_property(name)` so no conflicting inline `style` declaration remains.
  3. Specifically update `Item::replace_text` (`vector.rs:620`) and `Element::apply_property` (`vector.rs:175-188`) to recurse through `<text>` and child `<tspan>` elements, setting XML `font-family="..."` (and stripping `font-family` from `style`) on `<text>` and removing stale overriding `font-family` on child `<tspan>`s.
  4. Verify `Vector::import` / `Element::editable_text` (`vector.rs:582-610`) reads `self.property("font-family")` (checking both `style` and XML attr) and strips surrounding quotes (`'...'` / `"..."`).
- **Verification:**
  - Switching a vector `<text>` through all 7 fonts (`Sans Serif`, `Serif`, `Handwriting`, `Marker`, `Curly`, `Pixel`, `Scratch`) exports XML `font-family="<Name>"` with no `style="font-family:..."` override; Stage renders 7 visually distinct hashes.

---

### 1.3 Clear `font_preview` in `reset_document` & Fix Font Dropdown Cancel Vanishing Newly Created Text

- **Current buggy behavior (2 distinct bugs):**
  1. **Stale preview overwrites Costume B:** `crates/rw-paint/src/editor.rs:661-676` (`reset_document`) resets `gesture`, `text`, `floating`, `selection`, `anchor`, `undo`, `redo`, `eyedropper`, but **never clears `self.font_preview = None`**! If the user switches costumes while the font dropdown is open, `toolbar.rs:679-680` runs `editor.cancel_font_preview()` on the next frame, restoring Costume A's cloned `Document` into Costume B!
  2. **Font dropdown cancel vanishes newly created text:** `editor.rs:836-887` stores `font_preview: Option<(String, Document)>` (a full `Document` clone). When the user creates new text (`entry.item == None`) and clicks the Font dropdown:
     - `begin_font_preview()` captures `self.document` **before** the new text is committed (or while `TextEdit` loses focus on `canvas.rs:1346`, committing the text on the same/next frame).
     - Clicking outside / pressing Escape cancels the dropdown -> `toolbar.rs:679-680` calls `editor.cancel_font_preview()` -> `self.document = doc` restores the pre-text `Document`, **completely deleting the newly typed text** (`report_1c_all10_matrix.json:187-200`, `paint.inkCount = 0`).
- **Reference TurboWarp behavior (`reference/scratch-paint/src/containers/font-dropdown.jsx:123-144`):**
  - `handleOpenDropdown` saves ONLY `this.savedFont = this.props.font` and `this.savedSelection = getSelectedLeafItems()` (NEVER clones the whole document).
  - Hovering a font calls `changeFont(font)` on active text / selected text items in memory without pushing undo.
  - Cancelling (`handleClickOutsideDropdown`) simply calls `this.props.changeFont(this.savedFont)` — restoring ONLY the font attribute on the saved text target/selection, leaving newly typed text intact!
  - Furthermore, clicking the font dropdown while actively typing text MUST NOT abort/commit the text box (just like `text-tool.js` keeps `textEditTarget` alive when interacting with the font dropdown).
- **Proposed fix:**
  1. Replace `font_preview: Option<(String, Document)>` (`editor.rs:256`) with:
     ```rust
     struct FontPreview {
         font: String,
         /// Original `font-family` per vector item index (before hover preview), plus
         /// `before_doc` ONLY used as the undo snapshot if the user actually commits a change.
         saved_fonts: Vec<(usize, Option<String>)>,
         before_doc: Option<Document>,
     }
     ```
  2. In `reset_document` (`editor.rs:661-676`) and `hide()` (Section 5.5), explicitly set `self.font_preview = None;` and close any open font dropdown popup.
  3. In `begin_font_preview()`:
     - If `self.text.is_some()`, store `saved_fonts: Vec::new()`, `before_doc: None` (text edit handles its own undo via `TextEntry::original`).
     - Otherwise, record `(idx, vector.item_font(idx))` for each selected text item in `self.selection.items()`, and `before_doc: Some(self.document.clone())`.
  4. In `cancel_font_preview()`:
     - Restore `self.font = preview.font;`.
     - If `self.text.is_some()`, call `self.preview_text()` (never overwrite `self.document`!).
     - Otherwise, restore each `(idx, orig_font)` in `preview.saved_fonts` onto `vector.items[idx]` (if still valid) and `self.invalidate()`. **Never** overwrite `self.document = doc`.
  5. In `canvas.rs:1342-1352` (`text_editor`): do NOT call `editor.commit_text()` on `response.lost_focus()` when the pointer clicked inside the Font dropdown button or Font dropdown popup rect (store `toolbar::font_dropdown_rect` / check `editor.font_preview.is_some()` or popup open state). Keep `self.text` open and re-focus `TextEdit` after picking a font, matching TurboWarp (`font-dropdown.jsx:115-120`).
- **Verification:**
  - Type `"Hello"` with Text tool -> open Font dropdown -> hover `"Marker"` -> click outside dropdown to cancel -> `"Hello"` remains visible in `"Sans Serif"` (does NOT vanish).
  - Open Font dropdown on Costume A -> hover `"Pixel"` -> click Costume B in asset list -> Costume B's artwork is completely untouched.

---

### 1.4 CJK / Arabic Paint Canvas + Bitmap Text (Zero Tofu `□□□`)

- **Current buggy behavior:**
  - `crates/rw-paint/src/fonts.rs:52-60, 127-163` loads ONLY 7 embedded Latin-only TTFs (`NotoSans-Medium.ttf`, `SourceSerifPro-Regular.ttf`, `handlee-regular.ttf`, `Knewave.ttf`, `Griffy-Regular.ttf`, `Grand9K-Pixel.ttf`, `ScratchSavers_b2.ttf`) into `usvg::fontdb::Database`.
  - On `wasm32`, `usvg::fontdb` has **zero system fonts**, so `resvg::render` draws missing-glyph tofu boxes (`□□□`) or empty zero-width boxes for CJK (`日本語`, `中文`, `한국어`), Arabic (`مرحبا`), Emoji, or any system font!
  - This affects **both** the Vector Paint Canvas (`vector::render`) AND Bitmap `commit_text` (`editor.rs:1738-1760`, which renders via `layer.tree_with_fonts` -> `vector::render`), AND `vector::bounds` (which returns `None` or wrong bbox width for unshaped CJK `<text>`).
  - Note: `crates/rw-theme/src/text/web.rs` already demonstrates zero-tofu browser Canvas2D (`web_sys::CanvasRenderingContext2d`) text rasterization on `wasm32`.
- **Reference TurboWarp behavior:**
  - `paper.js` renders `<text>` directly onto HTML5 Canvas2D, automatically using the browser's full font fallback stack (Hiragino/PingFang/Noto CJK/Geeza Pro/Arial Unicode/system fonts + `@font-face` loaded Scratch & custom fonts) with proper BiDi/RTL shaping for Arabic/Hebrew.
- **Proposed fix:**
  1. Add a module `crates/rw-paint/src/text_raster.rs` (with `#[cfg(target_arch = "wasm32")]` browser Canvas2D implementation + native fallback using `usvg`/`fontdb::load_system_fonts()`):
     - **Scratch/Custom font registration in `document.fonts`:** Ensure all 7 Scratch fonts (already loaded in CSS/WASM or registered via `web_sys::FontFace` from the bytes in `fonts.rs`) AND all project `CostumeFont`s (see Section 4.1) are registered in `document.fonts` so browser Canvas2D uses exact Scratch glyphs for Latin AND falls back cleanly to system CJK/Arabic fonts for non-Latin glyphs!
     - **`rasterize_text_element(elem: &Element, zoom: f64, project_fonts: &[CostumeFont]) -> Option<(RgbaImage, Rect)>`:**
       - Extracts `x`, `y`, `font-size` (default `40.0`), `font-family` (mapped via CSS fallback chain e.g. `"'Sans Serif', 'Helvetica Neue', Helvetica, Arial, sans-serif"`), `font-weight`, `font-style`, `text-anchor`, `fill` (solid or gradient resolved against `Vector::resources`), `stroke`, `stroke-width`, and all lines (`<tspan>` with `dy` / `x` / `y` or direct text).
       - Computes Canvas2D `measureText` per line (including `actualBoundingBoxAscent`/`actualBoundingBoxDescent`, `fontBoundingBoxAscent`, `width`) to produce exact logical `Rect` bounds and tight offscreen `<canvas>` dimensions scaled by `raster_scale = zoom.clamp(1.0, 4.0)`.
       - Sets `ctx.set_font(...)`, `ctx.set_text_baseline("alphabetic")` (matching SVG `<text>` baseline!), `ctx.set_direction(...)` (auto-detect RTL chars for Arabic/Hebrew), strokes (if `stroke != none`) then fills each line, and reads `getImageData` -> `RgbaImage`.
     - **When to use Canvas2D text rasterization:**
       - Helper `needs_browser_text(elem: &Element, project_fonts: &[CostumeFont]) -> bool`: returns `true` on `wasm32` whenever a `<text>` node contains any non-ASCII / non-Latin character (CJK, Arabic, Hebrew, Thai, Cyrillic, Emoji, etc., i.e. any char where bundled Latin TTF lacks a glyph) OR references a system font (`CostumeFont` with `data: None`) OR has `font-weight: bold` (Section 4.4). (In fact, using Canvas2D for all `<text>` on `wasm32` or a cached per-text-item raster is even cleaner and guarantees 100% WYSIWYG parity with Stage!)
  2. **Integration in `Vector::tree_with_fonts` (`vector.rs:736-751`):**
     - Before serializing SVG for `usvg::Tree::from_str`, for any `<text>` item where `needs_browser_text` is true (keep original `<text>` untouched in `Vector::items` for `Vector::export`!), substitute a render-only `<image x="..." y="..." width="..." height="..." href="data:image/png;base64,..."/>` (preserving the `<text>`'s `transform` and `id`!) in the temporary SVG passed to `usvg`.
     - Cache the `(text_hash, zoom_bucket) -> (data_url, Rect)` in an LRU cache (max 64 entries) so panning/unrelated edits never re-rasterize unchanged `<text>`.
     - Because the substitute `<image>` has exact Canvas2D bounding box and keeps `id="rw_item_N"`, `usvg` automatically computes accurate `vector::bounds(tree, i)`, accurate hit-testing, and accurate selection handles for CJK/Arabic text!
  3. **Integration in Bitmap `commit_text` (`editor.rs:1738-1760`):**
     - On `wasm32`, rasterize Bitmap text directly via `text_raster::rasterize_text_element` at `1.0` scale (or `2.0` if high-res bitmap) into the floating text layer (Section 1.9) instead of relying solely on `usvg` Latin-only `fontdb`.
  4. **Native (`#[cfg(not(target_arch = "wasm32"))]`) fallback:** Call `db.load_system_fonts()` once in `fonts::default_database()` so native builds also render CJK/Arabic with zero tofu.
- **Verification:**
  - Type `"こんにちは世界"` and `"مرحبا"` in both Vector Text tool and Bitmap Text tool -> zero tofu `□□□` boxes on Paint Canvas, accurate non-zero selection bounding box, accurate exported `<text>` (Vector) and crisp rasterized CJK/Arabic pixels (Bitmap), matching Stage rendering.

---

### 1.5 `pick-colors-from-stage` Normal Click + Stage Loupe

- **Current buggy behavior (verified in `w3-paint-fonts-gradients-reshape/report_2c_eyedropper_exact.json:16-43`):**
  1. **Normal click on Stage is broken:** `crates/rw-paint/src/canvas.rs:146-148`:
     ```rust
     if editor.eyedropper.is_some() && pressed && !hovered {
         editor.eyedropper = None;
     }
     ```
     On `pointerdown` over the Stage, `!hovered` is true (pointer is outside paint canvas), so `canvas.rs:147` immediately sets `editor.eyedropper = None`! By the time `pointerup` fires, `editor.rs:442-453` (`if let Some((field, stop)) = self.eyedropper ... primary_released()`) sees `None` and NEVER picks the Stage color. Only dragging from inside the paint canvas out onto the Stage worked.
  2. **No Stage loupe on hover:** `canvas.rs:291-296` only calls `loupe(...)` when `hovered` inside the paint canvas. Hovering the Stage with the eyedropper active shows no magnifying loupe at all.
- **Reference TurboWarp behavior (`reference/scratch-gui/src/addons/addons/pick-colors-from-stage/userscript.js` + `reference/scratch-gui/src/components/loupe/loupe.jsx`):**
  - While the paint eyedropper is active and `pick-colors-from-stage` is enabled:
    - Hovering the Stage displays the same magnifying loupe (`ZOOM_SCALE = 3`, `LOUPE_RADIUS = 20`, outer diameter `120px`, 2px border in sampled color, center pixel crosshair) showing live pixels from the Stage canvas (`renderer.extractColor(x, y, 20)`).
    - A normal single click (`pointerdown` + `pointerup`) on the Stage picks the exact RGBA color under the cursor, applies it to the active fill/stroke stop, and exits eyedropper mode (without triggering Stage sprite clicks or Green Flag events!).
    - Clicking outside BOTH the paint canvas AND `stage_rect` (or pressing `Escape`) cancels eyedropper mode.
- **Proposed fix:**
  1. **Pass `stage_rect` + `pick_stage_enabled` into `canvas::show` (or store `editor.stage_rect: Option<egui::Rect>` on `Editor` each frame in `editor.rs:442`):**
     - In `canvas.rs:146-148`, change the cancel condition to:
       ```rust
       let in_stage = editor.stage_pick_rect()
           .is_some_and(|r| pointer.is_some_and(|p| r.contains(p)));
       if editor.eyedropper.is_some() && pressed && !hovered && !in_stage {
           editor.eyedropper = None;
       }
       ```
     - Also consume/block Stage canvas pointer interaction while `editor.eyedropper.is_some()` (in `crates/rw-app/src/lib.rs` / `rw-gui` stage click forwarding) so clicking the Stage to pick a color does not drag sprites or fire `when this sprite clicked`.
  2. **Fix pick timing in `editor.rs:442-453`:**
     - Support BOTH `primary_pressed()` / `primary_released()` over `stage_rect`: track `eyedropper_pressed_in_stage: bool` on `pointerdown` inside `stage_rect`, and commit sample on `primary_released()` (or immediately on click inside `stage_rect`).
     - Notice `crates/rw-core/src/lib.rs:162` ALREADY has `Event::StageColorSampled { x, y, width, height, rgba, pixels, selected }` (used by the Scratch `touching color` eyedropper!) AND `crates/rw-addons/src/stage.rs` / `web/host.js` already reads Stage pixels via `stageColorAt` / `renderer.extractColor`!
  3. **Stage Loupe rendering:**
     - Add a lightweight `stage_color_patch(stage_rect, pointer, radius: 20)` helper on `rw_addons::Addons` / `web/host.js` (or reuse `renderer.extractColor(x, y, 20)` synchronously via `window.rustwarpHost.stageColorPatch(nx, ny, 20)` returning `{ rgba: [r,g,b,a], width, height, pixels: Uint8Array }`).
     - In `editor.rs` / `canvas.rs` (on an overlay `egui::Area` / foreground layer above the whole window so it isn't clipped by `canvas_rect`!): when `editor.eyedropper.is_some()` and pointer is inside `stage_rect` (and `pick-colors-from-stage` is enabled), draw the exact same `loupe()` widget (`radius = 60px`, `zoom = 3x`, center reticle, sampled color ring) at `pointer`!
- **Verification:**
  - Enable `pick-colors-from-stage`, open Fill picker -> click Eyedropper -> hover Stage -> magnifying loupe appears showing Stage pixels -> normal click on red/orange Scratch Cat on Stage -> Fill color updates to exact sampled Stage pixel RGB and eyedropper deactivates.

---

### 1.6 Reshape Tool — 6 Fidelity Fixes

All 6 bugs are verified in `w3-paint-fonts-gradients-reshape/report_3_eraser_reshape.json` and `report_3b_reshape_circle_line.json`:

1. **Closed-path anchor 0 circle rip (`crates/rw-paint/src/geometry.rs:12, 143-197`):**
   - **Bug:** `kurbo::Ellipse::to_path(0.1)` (`geometry.rs:12`) emits `[MoveTo(p0), CurveTo(..), CurveTo(..), CurveTo(..), CurveTo(.., p0_approx)]` WITHOUT `ClosePath` (or with `ClosePath` where `p0_approx` is within `1e-12` of `p0`). `move_point` (`geometry.rs:143-163`) only updates `elements[index]` and `elements[index + 1]`. When moving anchor `0` (`MoveTo`), the closing `CurveTo`'s endpoint `p3` and incoming handle `p2` are NEVER moved -> rips the circle open! Also `control_handles` (`geometry.rs:172-197`) skips the closing `CurveTo`'s `p2` as anchor 0's `handleIn`.
   - **Reference (`reference/scratch-paint/src/helper/selection-tools/point-tool.js` + `handle-tool.js`):** Paper.js represents closed paths as a cyclic ring of `Segment { point, handleIn, handleOut }`; moving segment `0` moves `p`, `handleIn` (on closing curve), and `handleOut` (on segment 1).
   - **Fix:**
     - Normalize closed shapes in `geometry::ellipse` / `geometry::rect` / `Element::bezier` so closed paths end cleanly with `PathEl::ClosePath` and NEVER leave a duplicate coinciding endpoint (`|last_end - move_to| < 1e-3`).
     - Introduce a helper `subpath_range(elements: &[PathEl], index: usize) -> (usize, usize, bool)` returning `(start_moveto, last_seg_idx, is_closed)` for the subpath containing `index` (handles compound paths with multiple `MoveTo..ClosePath` subpaths too!).
     - In `move_point` (`geometry.rs:143-163`): when `index == start_moveto && is_closed`, ALSO translate the closing segment (`last_seg_idx` before `ClosePath`): if `CurveTo(c1, c2, end)`, update `c2 += delta; end += delta` (if `end` coincides with `MoveTo`); if `QuadTo(c1, end)`, update `end += delta`; if `LineTo(end)` coinciding with `MoveTo`, update `end += delta`. And if `last_seg_idx` is a `ClosePath` directly following a `LineTo`/`CurveTo` whose endpoint != `MoveTo` (implicit closing line), `MoveTo` already moves the implicit closing line's destination!
     - In `control_handles` (`geometry.rs:172-197`) and `move_handle` (`geometry.rs:199-277`): when `index == start_moveto && is_closed`, locate the incoming handle on `last_seg_idx` (if its endpoint coincides with `MoveTo`), and mirror opposite handle across `MoveTo` when `symmetric == true` (unless `Alt` is held).
     - Deduplicate coinciding closing anchor in `anchors()` (`geometry.rs:116-141`): if a closed subpath ends with `CurveTo(..., p)` where `p.distance(start_pt) < 1e-3`, do NOT emit a duplicate anchor for that closing element — anchor `0` represents both start & end!

2. **Cyclic `set_curved` (`crates/rw-paint/src/geometry.rs:344-390`):**
   - **Bug:** `set_curved` (`geometry.rs:347-355`) immediately returns unchanged when `index == 0` or when `elements.get(index + 1)` has no `endpoint()` (i.e. `ClosePath` on the last corner of a rectangle or anchor 0 of a circle!). Thus corners 0 and 3 of a rectangle and anchor 0 of a circle can NEVER be curved or pointed.
   - **Reference (`reference/scratch-paint/src/containers/mode-tools.jsx:88-146`, `HANDLE_RATIO = 1/3`):**
     - For closed subpaths, `prev_anchor` wraps around to the last unique anchor of the subpath, and `next_anchor` wraps around to `start_moveto`!
     - For open-path endpoints (`index == start_moveto` or `index == last_seg_idx` with `!is_closed`): `Curved` sets the single existing outgoing/incoming handle along the chord at `HANDLE_RATIO = 1/3`; `Pointed` clears that single handle.
   - **Fix:** Use `subpath_range(elements, index)` to resolve cyclic `(prev_seg, next_seg)` for closed subpaths and single-sided `(prev_seg, next_seg)` for open endpoints. Compute tangent `dir = (next_pt - prev_pt).normalize()` and handle lengths `prev_len = (pt - prev_pt).hypot() / 3.0`, `next_len = (next_pt - pt).hypot() / 3.0`, setting `in_handle = pt - dir * prev_len` on the incoming segment and `out_handle = pt + dir * next_len` on the outgoing segment.

3. **`Pointed` destroys neighbor's handle (`crates/rw-paint/src/geometry.rs:364-377`):**
   - **Bug:** When `curved == false`, `geometry.rs:365` blindly overwrites `elements[index] = PathEl::LineTo(point)` and `elements[index + 1] = PathEl::LineTo(after)`. If the PREVIOUS anchor was curved (had a non-zero `handleOut` stored as `c1` of `elements[index]`), converting `index` to `Pointed` destroys the previous anchor's `handleOut`! Similarly, overwriting `elements[index + 1]` with `LineTo(after)` destroys the NEXT anchor's `handleIn` (`c2`)!
   - **Reference (`mode-tools.jsx:140-141`):**
     ```js
     seg.handleIn = null;
     seg.handleOut = null;
     ```
     Only the target anchor's own `handleIn` and `handleOut` are zeroed; neighbor handles stay untouched!
   - **Fix:**
     - On incoming segment (`prev_pt -> point`): preserve `c1` (previous anchor's `handleOut`). If `c1.distance(prev_pt) > 1e-3`, write `PathEl::CurveTo(c1, point, point)`; else `PathEl::LineTo(point)`.
     - On outgoing segment (`point -> next_pt`): preserve `c2` (next anchor's `handleIn`). If `c2.distance(next_pt) > 1e-3`, write `PathEl::CurveTo(point, c2, next_pt)`; else `PathEl::LineTo(next_pt)`.

4. **Multi-anchor selection & drag (`crates/rw-paint/src/editor.rs:249`, `canvas.rs:425-560`):**
   - **Bug:** `editor.rs:249` stores `pub(crate) anchor: Option<(usize, usize)>` — only ONE anchor can ever be selected. Shift+click cannot multi-select anchors, marquee drag in Reshape mode cannot select anchors, and dragging/nudging/deleting/curving/pointing only ever affects 1 anchor.
   - **Reference (`reference/scratch-paint/src/helper/selection-tools/point-tool.js:122-135`, `reshape-tool.js:334-345`):**
     - Multiple anchors (across one or more selected paths) can be selected via Shift+click or marquee drag in Reshape mode.
     - Dragging any selected anchor moves ALL selected anchors together by `delta`.
     - Arrow / Shift+Arrow nudge moves all selected anchors; `Delete`/`Backspace` deletes all selected anchors (in descending index order per path); `Curved`/`Pointed` toolbar buttons apply to ALL selected anchors!
     - `Cmd+A` in Reshape mode (`keyboard-shortcuts-hoc.jsx:132-133`) selects ALL anchors of all shapes (or of the currently selected shape).
   - **Fix:**
     - Replace `anchor: Option<(usize, usize)>` with `anchors: Vec<AnchorRef>` (where `AnchorRef { item: NodePath, index: usize }`, deduplicated & sorted).
     - Shift+click on an anchor toggles it in `self.anchors`; plain click on an already-selected anchor keeps the multi-selection for group drag; plain click on an unselected anchor sets `self.anchors = vec![clicked]`.
     - Marquee drag on empty space in Reshape mode collects all anchors of hit/selected shapes (or all paths in the document) whose position lies inside the marquee `Rect`.
     - Update `GestureKind::Anchor` (`editor.rs:1469-1479`), `Action::Curve` (`editor.rs:1071-1081`), `Action::Delete` (`editor.rs:990-999`), arrow-key nudge (`editor.rs:1897`), and `canvas.rs` anchor rendering (draw all selected anchors filled with `theme.looks_secondary` / Scratch blue `#4D97FF` and show control handles for all selected anchors).

5. **`<g>` subselect in Reshape mode (`crates/rw-paint/src/vector.rs:1024-1028, 1118-1139`, `editor.rs:1188`):**
   - **Bug:** `Vector::anchors(item)` (`vector.rs:1024`) calls `single_shape()`, which returns `None` if a `<g>` has more than 1 child! Users cannot reshape individual paths inside a grouped `<g>` (including almost all Scratch library costumes, which wrap multi-part shapes in `<g>`).
   - **Reference (`reference/scratch-paint/src/helper/selection-tools/reshape-tool.js:245`):** Reshape hit-testing passes `subselect: true`, descending recursively into `<g>` groups to select and reshape leaf `<path>`/`<rect>`/`<ellipse>`/`<circle>`/`<polygon>`/`<polyline>`/`<line>` items while keeping the group intact.
   - **Fix:**
     - Define `#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)] pub struct NodePath(pub Vec<usize>);` (index 0 = top-level `vector.items[i]`, subsequent indices = child indices inside nested `<g>` elements).
     - Add `Vector::hit_leaf(&self, tree: &usvg::Tree, point: Point, tolerance: f64) -> Option<NodePath>`, accumulating combined parent transforms `world_affine: Affine` along the path.
     - Add `Vector::anchors_at(&self, path: &NodePath) -> Option<(BezPath, Affine)>` and `Vector::replace_path_at(&mut self, path: &NodePath, bez: &BezPath)` operating directly on the leaf `Element` inside its parent `<g>` hierarchy, transforming between local leaf space and artboard space via the accumulated ancestor `Affine`.

6. **Double-click segment guard (`crates/rw-paint/src/canvas.rs:446-466`):**
   - **Bug:** `canvas.rs:446-466` calls `editor.insert_anchor(...)` unconditionally on segment click even when `response.double_clicked()` is true (or on the second click of a double-click), causing a double-click on a curve to insert a point and immediately trigger unwanted state (`report_3b_reshape_circle_line.json:11-12`).
   - **Reference (`reshape-tool.js:253`):** Double-clicking on a path segment does NOT insert an extra point; double-clicking an anchor deletes it (or selects the whole path on fill double-click).
   - **Fix:** Track `last_reshape_click: Option<(Instant, Point)>` (threshold `300ms`, `4px`). If `double_clicked` (or within double-click window of previous click):
     - On an existing anchor: delete that anchor (same as `point-tool.js:116-120` double-click-to-delete if desired, or select whole path without inserting).
     - On a curve segment: do NOT call `insert_anchor`! Only insert a new anchor on a clean single click on a curve segment (`!double_clicked && !just_inserted`).

- **Verification:**
  - Circle (4 anchors): drag anchor 0 -> circle stays cleanly closed (zero rip); click `Pointed` on anchor 0 -> sharp corner while anchors 1 & 3 keep their smooth handles; click `Curved` on anchor 0 -> smooth again.
  - Rectangle: click `Curved` on corner 0 and corner 3 -> both curve symmetrically.
  - Grouped `<g>` containing 2 rects: switch to Reshape -> click 1st rect -> anchors appear and drag cleanly without ungrouping.
  - Shift+click 2 anchors -> drag -> both anchors move together; `Delete` removes both.
  - Double-click on a segment -> anchor count does NOT increment twice.

---

### 1.7 Cross-Mode Copy / Paste (Vector ↔ Bitmap)

- **Current buggy behavior:**
  - `crates/rw-paint/src/editor.rs:915-919` (`can(Action::Paste)`) and `editor.rs:973-986` (`Action::Paste`) explicitly reject cross-mode pastes:
    ```rust
    Action::Paste => matches!(
        (&self.clipboard, &self.document),
        (Some(Clipboard::Vector(_)), Document::Vector(_))
            | (Some(Clipboard::Bitmap(..)), Document::Bitmap(_))
    ),
    ```
    Copying a Vector shape and switching to a Bitmap costume disables Paste (and vice versa).
- **Reference TurboWarp behavior (`reference/scratch-paint/src/hocs/copy-paste-hoc.jsx:75-120`):**
  - `Clipboard` works seamlessly across Vector and Bitmap costumes:
    - **Vector → Bitmap:** Rasterizes the copied vector items into a tight `RgbaImage` at their bounding box (with `crispEdges` or crisp bitmap resolution, matching `bitmap.js:450-480`), then places it as a floating `FloatingBitmap` selection at `bounds.origin() + paste_offset`.
    - **Bitmap → Vector:** Encodes the copied `RgbaImage` as a PNG data URI (`data:image/png;base64,...`), inserts a `<image>` item via `Vector::raster_item(&url, Rect::from_origin_size(origin + paste_offset, size))`, selects it, and switches to `Mode::Select`.
- **Proposed fix:**
  1. In `editor.rs:915-919`: simplify `Action::Paste => self.clipboard.is_some()`!
  2. In `Clipboard::Vector(VectorCopy)`: also store `bounds: Rect` (computed at copy time via `self.scene` / `vector::bounds`) so Vector→Bitmap knows the exact placement origin even after switching costumes.
  3. In `editor.rs:973-986` (`Action::Paste`), add the two cross-mode arms:
     - **`(Some(Clipboard::Vector(copy)), Document::Bitmap(bitmap))`:**
       - Build a temp `Vector` containing `copy.items` + `copy.resources`.
       - Compute its tight `bounds` via `temp.tree_with_fonts(&self.project_fonts)` -> `union_bounds`.
       - Rasterize `temp` into a tight `RgbaImage` of size `(bounds.width().ceil() as u32, bounds.height().ceil() as u32)` with translation `(-bounds.x0, -bounds.y0)` and `ShapeRendering::CrispEdges` (matching Section 3.6).
       - Compute `offset = self.next_paste_offset()` (Section 3.10).
       - Place as `FloatingBitmap::new(bitmap.clone(), pixels, bounds.origin() + offset)`, compose onto `bitmap`, set `self.selection = Selection::Bitmap(...)`, `self.floating = Some(...)`, `self.mode = Mode::Select`.
     - **`(Some(Clipboard::Bitmap(copy, origin)), Document::Vector(vector))`:**
       - Encode `copy` as PNG bytes via `bitmap::png_bytes(copy)` -> `format!("data:image/png;base64,{}", BASE64_STANDARD.encode(&png))`.
       - Compute `offset = self.next_paste_offset()` (Section 3.10).
       - Create `rect = Rect::from_origin_size(*origin + offset, Size::new(f64::from(copy.width()), f64::from(copy.height())))`.
       - Push `Vector::raster_item(&url, rect)` into `vector.items`, set `self.selection = Selection::Vector(vec![idx])`, `self.mode = Mode::Select`.
- **Verification:**
  - Copy vector rect -> switch to bitmap costume -> `Cmd+V` -> floating bitmap rect appears at `origin + offset`, commits on click outside.
  - Copy bitmap region -> switch to vector costume -> `Cmd+V` -> `<image href="data:image/png;base64,...">` item appears selected in SVG.

---

### 1.8 Bitmap `TextureOptions::NEAREST` (Currently Inverted!)

- **Current buggy behavior:**
  - `crates/rw-paint/src/canvas.rs:943-947`:
    ```rust
    let options = if editor.document.is_bitmap() {
        egui::TextureOptions::LINEAR
    } else {
        egui::TextureOptions::NEAREST
    };
    ```
    The condition is **literally backwards**! Bitmap mode uses bilinear (`LINEAR`) filtering, making pixels blurry at 200%/400%/800%/1600% zoom (`w3-paint-bitmap-deep/03-conversion-res-zoom-results.json:372-422`), while Vector mode used `NEAREST`.
- **Reference TurboWarp behavior (`reference/scratch-paint/src/containers/paper-canvas.jsx` + `bitmap.js`):**
  - Bitmap canvas renders with `imageSmoothingEnabled = false` (`NEAREST` magnification) so every pixel displays as a crisp square grid when zoomed in.
  - Vector canvas is rasterized directly at the view's pixel resolution (`LINEAR` when subpixel-translated during pan cache).
- **Proposed fix:**
  - Swap `canvas.rs:943-947` to:
    ```rust
    let options = if editor.document.is_bitmap() {
        egui::TextureOptions::NEAREST
    } else {
        egui::TextureOptions::LINEAR
    };
    ```
  - Also ensure any floating bitmap overlay / preview texture in Bitmap mode uses `TextureOptions::NEAREST`.
- **Verification:**
  - In Bitmap mode at 800% zoom, draw a 1px red dot next to transparent/blue -> screenshot shows sharp 8×8 CSS-pixel squares with zero intermediate blurred RGB gradient pixels at pixel boundaries.

---

### 1.9 Bitmap Text / Rect / Oval Floating Post-Draw Editability

- **Current buggy behavior (verified in `w3-paint-bitmap-deep/01-draw-tools-results.json:461,508` and `02-text-select-results.json:203-218`):**
  - `crates/rw-paint/src/editor.rs:1599-1608`: On mouseup of Bitmap `Rectangle` or `Oval`, `paint()` bakes pixels directly onto `bitmap` and leaves `self.selection = Selection::None` — the user cannot move, resize, rotate, nudge, change fill color, toggle Filled/Outlined, or change outline width after drawing!
  - `crates/rw-paint/src/editor.rs:1738-1760`: On clicking outside Bitmap `Text`, `commit_text()` bakes pixels directly onto `bitmap` with `Selection::None` — the user cannot nudge, drag, resize, rotate, or change color/font of the newly typed text before committing!
- **Reference TurboWarp behavior (`reference/scratch-paint/src/helper/bit-tools/{rect-tool,oval-tool}.js`, `tools/text-tool.js`, `hocs/update-image-hoc.jsx:73-101`):**
  - **Bitmap Rect / Oval:** After dragging to draw a shape, the shape stays live as a selected **floating shape** (with bounding box + 8 scale handles + rotation handle). While floating:
    - Dragging, arrow-nudging, scaling, rotating, flipping, changing Fill color, toggling Filled/Outlined, or changing brush/outline size live-updates the floating shape without re-baking onto the underlying bitmap (no pixel loss when moved over existing artwork!).
    - Clicking outside the bounding box, switching tools, starting a new shape, or pressing Escape commits the floating shape permanently onto the bitmap.
    - `update-image-hoc.jsx:73-101`: Exporting the costume (`export()`) composites the floating item onto a temporary bitmap clone so Stage & thumbnails stay live while editing, WITHOUT prematurely baking the floating selection!
  - **Bitmap Text:**
    - While typing (`TEXT_EDIT_MODE`): live text input cursor; clicking the Font dropdown or Color picker updates font/color live without baking.
    - First click outside (`TEXT_EDIT_MODE -> SELECT_MODE`): exits text editing and keeps the text as a **selected floating text object** with bounding box handles! User can Arrow-nudge, drag, resize, rotate, change color, or change font.
    - Second click outside (or clicking another tool / pressing Escape): commits the floating text onto the bitmap!
- **Proposed fix:**
  1. Generalize `FloatingBitmap` (`editor.rs:64-100`) into a `FloatingLayer` enum (or `FloatingContent` field inside `FloatingBitmap`):
     ```rust
     pub(crate) enum FloatingKind {
         Pixels(RgbaImage),
         Shape {
             oval: bool,
             filled: bool,
             thickness: u32,
             paint: Paint,
             local_size: Size,
         },
         Text {
             text: String,
             font: String,
             size: f64,
             paint: Paint,
             cached: Option<(RgbaImage, Rect)>,
         },
     }
     ```
     With shared `base: Bitmap`, `origin: Point`, `transform: Affine`, `before_doc: Document` (for clean single-step Undo!).
  2. `FloatingBitmap::render_pixels(&mut self, project_fonts: &[CostumeFont]) -> &RgbaImage`:
     - For `Pixels`: returns `&pixels`.
     - For `Shape`: renders crisp `Bitmap::shape` at `local_size` (with `outline_rect` / `outline_oval` from Section 3.7) into an `RgbaImage`.
     - For `Text`: renders via `text_raster::rasterize_text_element` (Section 1.4) at current `font`, `paint`, `size`.
  3. On mouseup of Bitmap `Rectangle`/`Oval` (`editor.rs:1599-1616`): instead of baking directly, construct `FloatingBitmap` with `FloatingKind::Shape`, compose onto `bitmap` (updating `self.selection = Selection::Bitmap(rect)`), mark `self.dirty = true` (Stage sees it live!), and keep `self.floating = Some(...)` so handles appear and `style()` / `filled` / `bitmap_brush` re-render the floating shape live!
  4. On first click outside Bitmap `Text` (`editor.rs:1738-1760`): construct `FloatingBitmap` with `FloatingKind::Text`, compose onto `bitmap`, set `self.selection = Selection::Bitmap(rect)`, `self.floating = Some(...)`. Do NOT clear selection until the NEXT click outside, tool change, `select_all`, or `Escape`!
  5. When `self.floating` is `Some(FloatingKind::Shape | Text)` and the user changes `self.fill`, `self.filled`, `self.bitmap_brush`, or `self.font`: re-render `floating`, re-compose onto `bitmap` from `floating.base`, `self.invalidate()`, `self.dirty = true`.
  6. Add `commit_floating(&mut self)` called on click outside bounding box, `set_mode`, `select_all`, `Action::Convert`, `hide()`, `Escape`: drops `self.floating` (since `self.document` already has the latest composed bitmap) and clears `self.selection`.
- **Verification:**
  - Bitmap Text: type `"Hello"` -> 1st click outside -> ArrowRight 10× -> `artboardOrigin.x` moves `+10px`; drag `(+30, +20)` -> moves `(+30, +20)`; 2nd click outside -> commits cleanly.
  - Bitmap Rect/Oval: draw rect -> bounding handles appear -> drag over existing blue square -> move away -> blue square underneath survives intact; change Fill color while floating -> rect color updates live!

---

### 1.10 `Vector::import` Scaled `viewBox`/`pt`/`%` & `Vector::export` Emit `viewBox="0 0 W H"`

- **Current buggy behavior (verified in `w3-svg-fidelity/out/report.json` and `verify_batches.mjs:3300-3420`):**
  1. **Ignored `viewBox` scale & origin (`crates/rw-paint/src/vector.rs:675-677`):**
     ```rust
     let offset = Vec2::new(
         board.center().x - center.x,
         board.center().y - center.y,
     );
     ```
     `Vector::import` NEVER reads the root `<svg>`'s `viewBox="minX minY vbW vbH"` or `width`/`height`! For `<svg width="200" height="200" viewBox="0 0 100 100">` containing an 80×80 rect with `stroke-width="1"`, `Vector::import` imports it at `81×81` instead of scaling by `(200/100, 200/100) = (2, 2)` to `162×162`!
  2. **Broken CSS units (`pt`, `pc`, `in`, `cm`, `mm`, `%`, `em`):** `parse_number` / `length` (`vector.rs:1400-1430`) strips suffixes or parses raw floats without unit conversion: `1pt = 96/72 = 4/3 px`, `1pc = 16 px`, `1in = 96 px`, `1cm = 96/2.54 px`, `1mm = 96/25.4 px`, `%` relative to viewport/artboard (`480` / `360`).
  3. **Missing Scratch 3.0 double-`<g>` unwrap (`paper-canvas.jsx:288-316`):** Scratch/TurboWarp exports `<svg ...><g transform="translate(-x,-y)"><g ...>items...</g></g></svg>`. Without unwrapping the Scratch wrapper `<g>` (applying its `translate` and propagating inherited attributes like `stroke-miterlimit`), every import adds an extra group layer and prevents direct item selection/reshaping!
  4. **Missing `viewBox` on export + `+1px` per-edit bloat (`crates/rw-paint/src/vector.rs:708-710`):**
     ```rust
     writeln!(out, "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{}\" height=\"{}\">", ...)
     ```
     Omits `viewBox="0,0,{w},{h}"` (or `viewBox="0 0 {w} {h}"`). Without `viewBox`, `scratch-svg-renderer`'s `loadSvgString` falls back to DOM `getBBox()` with stroke/rounding expansion, causing width/height to grow by `+1px` on repeated nudge/export cycles!
- **Reference TurboWarp behavior (`reference/scratch-paint/src/containers/paper-canvas.jsx:230-335` & `reference/scratch-paint/src/helper/layer.js`):**
  - On import:
    - Parse root `width`/`height` with CSS length conversion (`px`, `pt`, `pc`, `in`, `cm`, `mm`, `%` relative to `480×360`).
    - Parse `viewBox="minX minY vbW vbH"`.
    - Compute root SVG viewport transform: `sx = width / vbW`, `sy = height / vbH` (respecting `preserveAspectRatio`, default `xMidYMid meet`: uniform `s = sx.min(sy)` with centering offset `(width - vbW*s)/2`, `(height - vbH*s)/2`, or `(sx, sy)` when `preserveAspectRatio="none"`). Note: when `width/vbW == height/vbH` (e.g. `200/100 == 200/100`), both give exact scale `2.0`.
    - Translate by `(-minX, -minY)`, scale by `(sx, sy)`, then translate by `board.center() - center` (`offset = (480 - center.x, 360 - center.y)` in artboard coords, or `(240 - center.x, 180 - center.y)` in 480×360 SVG coords).
    - **Double-`<g>` unwrap:** If root has a single `<g>` child (Scratch 3.0 outer translation group) containing a single `<g>` child (Scratch 3.0 style group), unwrap both while composing the outer transform and merging inherited presentation attributes (`fill`, `stroke`, `stroke-width`, `stroke-linecap`, `stroke-linejoin`, `stroke-miterlimit`, `fill-rule`, `font-family`, `font-size`) onto children! (Keep non-trivial nested user `<g>` groups intact.)
  - On export (`vector.rs:691-735`):
    - Compute exact visual bounds `bounds = union_bounds(...)` using `tree` (which already accounts for stroke width, miter/cap, and transforms — do NOT artificially inflate or `ceil()` asymmetrically on every edit!).
    - Use exact `width = bounds.width()`, `height = bounds.height()`, `origin = bounds.origin()`.
    - Emit:
      ```xml
      <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{w}" height="{h}" viewBox="0,0,{w},{h}">
      ```
      with `center = board.center() - origin` (`rotationCenterX = 240 - bounds.x0` in 480×360 space; note `rw-paint` uses `board = 960×720` or `480×360` — preserve exact `Vector::board` coordinate convention consistently so `center` matches `bounds.origin()` to `< 1e-4`!).
    - Format floats cleanly (`format_num`: trim trailing zeros, round to 5 decimals, avoid `-0`).
    - When `items` is empty: emit `width="0" height="0" viewBox="0,0,0,0"` and `center = Point::ORIGIN`.
- **Verification:**
  - Passes **`b7_paint_viewbox_double_g_and_gradient_undo` Part A**: `<svg width="200" height="200" viewBox="0 0 100 100">` with `80×80` `stroke-width=1` rect exports `width=162`, `height=162`, has `viewBox="..."`, and 3× `ArrowRight` nudges change `w`/`h` by `<= 0.5` (exact `0.0`).
  - Unit tests for `pt` (`75pt` = `100px`), `in` (`1in` = `96px`), `%` (`50%` of `480×360` = `240×180`), non-zero `viewBox` origin (`viewBox="50 50 100 100"`), and round-trip 5× import→nudge→export showing `0.0px` drift.

---

### 1.11 Line Tool Polyline Joining & Polygon Closing

- **Current buggy behavior (`crates/rw-paint/src/vector.rs:1030-1048`, `editor.rs:1529-1588`, verified in `w3-paint-vector-tools-deep/suite1_line.json`):**
  - `Vector::snap_endpoint` (`vector.rs:1030-1048`) returns only `Option<Point>`, discarding which `item` index and which end (`first` vs `last`) was snapped!
  - `Editor::apply_draw` (`editor.rs:1529-1588`) ALWAYS constructs a brand-new 2-point `geometry::line(start, end)` and pushes a separate `<path>` into `vector.items`.
  - Consequently:
    1. Drawing a chain of 3 connected lines creates 3 disconnected 2-point `<path>` elements instead of 1 continuous polyline.
    2. Closing a triangle/polygon back onto the starting endpoint does NOT close the path (`Z` / `ClosePath`), so it cannot be Flood-Filled as a closed polygon!
    3. Drawing a bridge segment between two separate open paths creates a 3rd disconnected `<path>` instead of joining them into a single path.
    4. No visual endpoint snap indicator circle (`drawHitPoint`) is drawn on hover/drag near open endpoints.
- **Reference TurboWarp behavior (`reference/scratch-paint/src/containers/line-mode.jsx:21-23, 106-120, 147-245`):**
  - `SNAP_TOLERANCE = 6` (`6.0 / zoom` in artboard units).
  - **MouseMove / MouseDrag hover guide:** Draws a small highlight circle (`drawHitPoint`) at the snapped open endpoint whenever within `SNAP_TOLERANCE` of an open path's `firstSegment` or `lastSegment` (and during drag, also allows closing onto `this.path.firstSegment` when `!closed && segments.len() >= 3`; when `Shift` is held, rejects snaps whose normalized direction differs from the 45°-constrained vector by `> 1e-2`, `line-mode.jsx:186-192`).
  - **MouseDown (`line-mode.jsx:106-120`):** If starting within `SNAP_TOLERANCE` of an open path `P`:
    - Continue editing `P` in-place (updating its stroke color/width to current style).
    - If snapped to `P.firstSegment`, **reverse `P`** so the snapped point becomes `P.lastSegment`!
    - Clear `P.lastSegment.handleOut = null` so the new straight segment isn't curved, and append the dragged endpoint.
  - **MouseUp (`line-mode.jsx:212-245`):**
    - Discard zero-length / accidental clicks (`dist < SNAP_TOLERANCE` without a snap hit).
    - If snapped to `this.path.firstSegment` (self-close, when `>= 3` segments): clear `firstSegment.handleIn = null` and set `closed = true` (`PathEl::ClosePath`), producing 1 fillable closed polygon!
    - If snapped to another open path `Q` (`Q != P`): if snapped to `Q`'s **last** segment (`!hit.isFirst`), reverse `Q` first; clear `Q.firstSegment.handleIn = null`; append `Q`'s segments onto `P` (transforming `Q` into `P`'s local coordinate space), and remove `Q` from `vector.items`!
- **Proposed fix:**
  1. Replace `Vector::snap_endpoint` (`vector.rs:1030-1048`) with:
     ```rust
     pub struct EndpointHit {
         pub item: usize,
         pub is_first: bool,
         pub point: Point, // artboard space
     }
     pub fn snap_endpoint(&self, point: Point, tolerance: f64, exclude_item: Option<usize>) -> Option<EndpointHit>
     ```
     Iterating top-to-bottom over open, single-subpath `<path>`/`<line>`/`<polyline>` items (supporting `exclude_item` during drag while explicitly checking `active_item`'s own `first` point when it has `>= 2` existing segments!).
  2. Add `geometry::reverse_path(path: &BezPath) -> BezPath` (reversing `MoveTo`/`LineTo`/`QuadTo`/`CurveTo` order and swapping cubic control points `(c1, c2)`), `geometry::append_line_segment(path: &mut BezPath, end: Point)`, `geometry::close_line_path(path: &mut BezPath)`, and `geometry::join_open_paths(first: &BezPath, second: &BezPath) -> BezPath` (joining `first`'s last point to `second`'s first point with a straight `LineTo`, clearing end handles on the joining vertices).
  3. Store `line_start_hit: Option<EndpointHit>` in `GestureKind::Paint` (or dedicated `LineState`) and `hover_endpoint: Option<Point>` on `Editor` (rendered by `canvas.rs` as a `3.5px` stroke-colored snap ring on hover/drag in `Mode::Line`).
  4. In `Editor::apply_draw` (`editor.rs:1529-1588`):
     - If `line_start_hit` is `Some(hit)`: transform `end` into `hit.item`'s local space (`(item.transform * node.affine()).inverse()`), reverse if `hit.is_first`, append `LineTo(local_end)`.
     - On `finished == true`:
       - If `end_hit` matches `active_item` && `is_first` && `seg_count >= 3`: close the path (`ClosePath`) instead of duplicating `firstSegment`!
       - Else if `end_hit` matches another open item `other != active_item`: map `other`'s BezPath into `active_item`'s local space (reversing `other` if `!end_hit.is_first`), join onto `active_item`, and remove `other` from `vector.items`!
     - Discard accidental short clicks `< SNAP_TOLERANCE` with no snap hit.
- **Verification:**
  - Draw 3 chained lines A→B, B→C, C→A in Vector Line mode -> exports **1** single closed `<path d="M... L... L... Z" fill="none" ...>` (NOT 3 separate paths!), and clicking inside the triangle with Vector Fill fills the interior cleanly.
  - Draw two separate open lines A→B and C→D, then draw B→C -> exports **1** single 4-vertex open polyline A→B→C→D.

---

### 1.12 Drawing a Line Overwrites `self.fill` with `None` + Unwanted Selection Box

- **Current buggy behavior (`crates/rw-paint/src/editor.rs:1491, 1611-1616`, verified in `w3-paint-vector-tools-deep/suite1_line.json`):**
  ```rust
  if finished
      && matches!(self.mode, Mode::Oval | Mode::Rectangle | Mode::Line)
      && let Some(index) = item
  {
      self.selection = Selection::Vector(vec![index]);
  }
  ```
  When finishing a Vector Line, `editor.rs:1612` auto-selects the newly drawn line (drawing an unwanted blue bounding box around it in Line mode!), and immediately afterward `end_gesture` (`editor.rs:1491`) calls `self.refresh_styles()`. Because a Line has `fill="none"`, `refresh_styles()` **overwrites `self.fill = Paint::solid(None)`**! When the user next switches to Rectangle, Circle, or Brush, `self.fill` has been wiped to `None`, so shapes draw hollow or invisible!
- **Reference TurboWarp behavior (`reference/scratch-paint/src/containers/line-mode.jsx:209-258`):**
  - Line Mode **NEVER** selects the finished line (`onMouseUp` calls `this.props.onUpdateImage()` only — no `setSelectedItems`, no bounding box, and `fillColor` in Redux is completely untouched!).
  - Only `RectTool` (`rect-tool.js:130-131`) and `OvalTool` (`oval-tool.js`) auto-select their newly created shape on mouseup.
- **Proposed fix:**
  1. In `crates/rw-paint/src/editor.rs:1611-1616`: remove `Mode::Line` from the post-draw auto-select check:
     ```rust
     if finished
         && matches!(self.mode, Mode::Oval | Mode::Rectangle)
         && let Some(index) = item
     {
         self.selection = Selection::Vector(vec![index]);
     }
     ```
  2. In `end_gesture` (`editor.rs:1491`): only call `self.refresh_styles()` when `!self.selection.is_empty()` (or never let `Mode::Line` overwrite `self.fill`!).
- **Verification:**
  - Set Fill = `#ff0000`, draw a Line -> no selection bounding box appears around the line AND Fill swatch remains `#ff0000`; immediately switch to Rectangle and draw -> rectangle is filled `#ff0000` (not hollow).

---

### 1.13 Select Tool Marquee Partial Intersection (Instead of Full Containment)

- **Current buggy behavior (`crates/rw-paint/src/editor.rs:1461-1468`, verified in `w3-paint-vector-tools-deep/suite4_select.json`):**
  ```rust
  indices.extend((0..vector.items.len()).filter(|&i| {
      vector::bounds(tree, i).is_some_and(|bounds| {
          rect.contains(bounds.origin())
              && rect.contains(Point::new(bounds.x1, bounds.y1))
      })
  }));
  ```
  The Select tool marquee requires the entire item bounding box to be **100% inside** the marquee rectangle (`full containment`). Dragging a marquee across the corner/edge of a shape or line selects **nothing**, contradicting Scratch/TurboWarp muscle memory!
- **Reference TurboWarp behavior (`reference/scratch-paint/src/helper/selection.js:305-384`):**
  - `_handleRectangularSelectionItems` selects any top-level root item (recursing into `<g>` groups and compound paths!) if **any** leaf child satisfies ANY of:
    1. Any path segment anchor point `seg.point` lies inside `marquee_rect` (`selection.js:310-329`); OR
    2. Any curve/edge of the path **intersects** the boundary of `marquee_rect` (`item.getIntersections(rect).length > 0`, `selection.js:332-361`); OR
    3. For bounds items (`<text>`, `<image>`): the item's bounding box intersects `marquee_rect` (`_checkBoundsItem`, `selection.js:364-368`).
    *(Note: a marquee completely inside the empty fill interior of a huge hollow shape that touches NO segment or edge does NOT select it unless it's a `<text>`/`<image>` — matching Paper.js `getIntersections`!)*
  - With `Shift` held (`extend`): toggles selection state of hit items (`shift && selected` deselects, `shift && !selected` selects).
- **Proposed fix:**
  1. Add `geometry::path_intersects_rect(path: &BezPath, rect: Rect) -> bool` in `crates/rw-paint/src/geometry.rs`:
     - Fast reject: if `!path.bounding_box().intersect(rect).area().is_normal()` and neither overlaps (use `path_bbox.x1 < rect.x0 || path_bbox.x0 > rect.x1 || path_bbox.y1 < rect.y0 || path_bbox.y0 > rect.y1`), return `false`.
     - Check 1: any `PathEl` endpoint lies inside `rect` -> `true`.
     - Check 2: for each `PathSeg` (`path.segments()`, including implicit closing line): test intersection against the 4 boundary `Line` edges of `rect` (via `seg.intersect_line(edge)` in `kurbo` — `kurbo::PathSeg::intersect_line` is built-in and exact for `Line`, `QuadBez`, and `CubicBez`!) -> if any hit has `t ∈ [0, 1]` and lies on the rect edge segment, return `true`.
  2. Add `Vector::item_intersects_marquee(&self, tree: &usvg::Tree, index: usize, rect: Rect) -> bool` in `crates/rw-paint/src/vector.rs`:
     - Walk leaf descendants of `self.items[index]` accumulating `world_affine`:
       - For shape/path leaves (`bezier()` is `Some(bez)`): apply `world_affine` to `bez` and call `geometry::path_intersects_rect(&world_bez, rect)`.
       - For `<text>` / `<image>` leaves: test `bounds(tree, index)` intersects `rect` (`!(b.x1 < r.x0 || b.x0 > r.x1 || b.y1 < r.y0 || b.y0 > r.y1)`).
  3. Update `GestureKind::Marquee` in `editor.rs:1455-1472` to call `vector.item_intersects_marquee(tree, i, rect)` and support `Shift`-toggle semantics!
- **Verification:**
  - Drag a marquee that overlaps only the left 20% of a `100×100` rectangle (or crosses the middle of a diagonal line without enclosing either endpoint) -> item IS selected!
  - Drag a small marquee strictly inside the open interior of a giant `300×300` rectangle without touching any edge or corner -> rectangle is NOT falsely selected.

---

### 1.14 WASM Panic Safety — Document-Replace Reset, `Vector::group` Underflow & `Bitmap::brush` Guards

- **Current buggy behavior (verified in `scratch/w3-rust-panic-safety-audit/report.md`):**
  1. **Stale indices panic on incoming `CostumeAsset` (`crates/rw-paint/src/editor.rs:649-658`, `vector.rs:884, 892, 901, 973, 1061`):**
     When `self.awaiting_asset` resolves in `editor.rs:650`, `self.document = document;` replaces the document **without clearing `self.selection`, `self.anchor` (`anchors`), `self.text`, `self.floating`, `self.gesture`, `self.font_preview`, or `self.color_preview`**! If the incoming costume has fewer items than the stale selection/anchor/text indices, the very next frame panics with index out-of-bounds in `vector.is_group(i)` (`vector.rs:901`), `set_outline_width` (`vector.rs:884`), `group` (`vector.rs:892`), `order` (`vector.rs:973`), `copy` (`vector.rs:1061`), `Action::Order` (`editor.rs:905` `usize` underflow when `items.len() < selection.len()`!), `transform()`, or `commit_text()`!
  2. **`Action::Group` underflow after `commit_text()` (`crates/rw-paint/src/editor.rs:928-932, 1068`, `vector.rs:889-898`):**
     `Editor::action()` calls `if !self.can(action) { return; }` (`editor.rs:928`) **before** calling `self.commit_text()` (`editor.rs:931`). If an empty text edit was active, `commit_text()` removes the text item and clears `self.selection` to `Selection::None` — then `Action::Group` calls `vector.group(&[])`, where `vector.rs:894` executes `selection[selection.len() - 1]` -> **`0usize - 1` panic**!
  3. **Unchecked `points[0]` in `Bitmap::brush` (`crates/rw-paint/src/bitmap.rs:181`):**
     `let first = points[0];` panics immediately if `points` is empty.
- **Proposed fix:**
  1. In `crates/rw-paint/src/editor.rs:649-658`: whenever `self.document = document;` is assigned on incoming `CostumeAsset`, clear transient state (`self.clear_selection(); self.anchors.clear(); self.text = None; self.gesture = None; self.font_preview = None; self.color_preview = None; self.snap_guides.clear();`).
  2. In `crates/rw-paint/src/editor.rs:928-932`: call `self.commit_text();` **before** checking `if !self.can(action) { return; }` (or re-check `if !self.can(action) { return; }` immediately after `self.commit_text()`!).
  3. Bounds-check ALL index accesses in `crates/rw-paint/src/vector.rs`:
     - `set_outline_width` (`884`): `let Some(item) = self.items.get_mut(index) else { continue; };`
     - `group` (`889-898`): filter valid sorted deduped `indices: Vec<usize>` (`i < self.items.len()`); if `indices.len() < 2 { return indices; }`, and compute `at = indices.last().unwrap() + 1 - indices.len()` safely.
     - `is_group` (`901`): `self.items.get(index).is_some_and(|item| item.node.tag == "g")`.
     - `order` (`973`) & `Action::Order` (`editor.rs:905`): guard `items.len() <= vector.items.len()` and use `.saturating_sub(...)` + `.get(index)`.
     - `copy` (`1061`): `.filter_map(|&index| self.items.get(index).cloned())`.
     - `transform` (`editor.rs:1118`): `if let Some(item) = vector.items.get_mut(index)`.
  4. In `crates/rw-paint/src/bitmap.rs:181`: guard `let Some(&first) = points.first() else { return; };`.
- **Verification:**
  - Unit tests: `Vector::group(&[])`, `Vector::group(&[999])`, `Vector::is_group(999)`, `Vector::copy(&[999])`, `Vector::set_outline_width(&[999], 2.0)`, `Bitmap::brush(&[], 4.0, Some(Color32::RED), false)`, and replacing `Editor::document` mid-selection/mid-text all succeed without panicking.

---

## 2. P1 — Performance & Hot-Loop Fixes

### 2.1 HSB Slider Preview / Commit + In-Place Gradient Reuse

- **Current buggy behavior (verified in `w3-perf-hotloops/03b-paint-hsb-group.json:87-94` and `verify_batches.mjs:3422-3552`):**
  - `crates/rw-paint/src/toolbar.rs:1417-1419` calls `editor.style(field, paint)` on EVERY frame during a slider drag.
  - `crates/rw-paint/src/editor.rs:784-796` (`style`) clones the entire `Document`, calls `vector.apply_paint(...)` -> `vector.paint(paint)` which unconditionally allocates a brand-new `<linearGradient id="rw_Paint_Gradient_N">` in `vector.resources` (never removing the old one!), calls `self.record(before)` (pushing 50 undo entries and **wiping the entire 40-step undo stack**!), and sets `self.dirty = true` -> `flush()` executes 50 full SVG exports (`raw:updateSvg`) + 50 PNG thumbnail renders!
  - In `verify_batches.mjs:3495`, dragging Hue 20 steps creates 20 `<linearGradient>` defs and requires 20 Undos instead of 1.
- **Reference TurboWarp behavior (`reference/scratch-paint/src/containers/color-indicator.jsx:31-39, 69-88`):**
  - Live-updates the selected shape's color/gradient in canvas memory during slider drag WITHOUT calling `onUpdateImage` (no VM export, no undo snapshot) until slider release or color picker close (`commit`).
  - Updates/prunes unused gradient `<defs>` so only actively referenced `<linearGradient>`/`<radialGradient>` definitions exist in the exported SVG.
- **Proposed fix:**
  1. Add `color_preview: Option<Document>` to `Editor` (`editor.rs:256`).
  2. Split `editor.style(field, paint)` into:
     - `pub(crate) fn preview_style(&mut self, field: ColorField, paint: Paint)`: captures `self.color_preview.get_or_insert_with(|| self.document.clone())`, updates `self.fill`/`self.stroke`, applies paint to selected items (or floating bitmap shape/text), calls `self.invalidate()`, and does **NOT** call `self.record(...)` and does **NOT** set `self.dirty = true`!
     - `pub(crate) fn commit_style(&mut self)`: takes `self.color_preview.take()`, prunes unreferenced `<defs>` gradients from `vector.resources`, and if `before != self.document`, calls `self.record(before)` (which pushes **1** undo entry and sets `self.dirty = true` once!).
     - Keep `pub(crate) fn style(&mut self, field: ColorField, paint: Paint)` for discrete clicks (gradient type buttons, Swap, Transparent, Eyedropper) — calls `preview_style` + `commit_style`.
  3. In `Vector::apply_paint` (`vector.rs:845-875`) and `Vector::export` (`vector.rs:691-735`):
     - Add `Vector::prune_unused_resources(&mut self)`: collect all `url(#id)` references across `self.items` (walking children & `fill`/`stroke` attrs and `style`), and retain only referenced elements in `self.resources`! Call it on `apply_paint` (or reuse the existing `url(#id)` gradient in-place when modifying a single item's gradient) AND before `export()`.
  4. In `toolbar.rs:1410-1430` (HSB sliders + opacity slider):
     - While `slider_response.dragged()` (or `changed()` during drag): call `editor.preview_style(field, paint)`.
     - On `slider_response.drag_stopped()` (or single click on slider track where `changed() && !dragged()`): call `editor.commit_style()`.
     - When the color picker popup closes (`!popup_open` while `editor.color_preview.is_some()`), call `editor.commit_style()`.
     - Also clear `self.color_preview = None` in `reset_document` and commit in `hide()`.
- **Verification:**
  - Passes **`b7_paint_viewbox_double_g_and_gradient_undo` Part B**: 20-step Hue drag produces `linearGradientCount === 1`, 1 `updateSvg` export on release, and 1 Undo reverts the entire drag cleanly.

---

### 2.2 GPU Tiled Checkerboard + Overscan Vector Pan Cache (`33.3 FPS → 60 FPS`)

- **Current buggy behavior (verified in `w3-perf-hotloops/03-paint-bench.json:98-143`):**
  - `crates/rw-paint/src/canvas.rs:747-796` (`Checkerboard::show`): on EVERY pan frame, allocates a `width × height` `ColorImage`, runs a CPU nested pixel loop over the entire paint canvas, and uploads a new GPU texture via `ctx.load_texture(...)` -> **394 `webgpuCreateTexture` calls** during a 40-frame pan, dropping frame rate to **33.3 FPS**!
  - `crates/rw-paint/src/canvas.rs:902-956` (`Artwork::show`): re-runs `vector::render` (`resvg` full scene rasterization) + uploads a new GPU texture on EVERY pan frame even when only `view.pan` changed!
- **Proposed fix:**
  1. **GPU Tiled Checkerboard (`canvas.rs:747-796`):**
     - Upload a tiny `2×2` pixel RGBA tile texture (`[light, dark; dark, light]`, `TextureOptions { magnification: NEAREST, minification: NEAREST, wrap_mode: TextureWrapMode::Repeat, mipmap_mode: None }`) ONCE per `(dark_mode, theme_colors)`!
     - Draw the outer workspace background with `painter.rect_filled(canvas_rect, 0.0, workspace_bg)`.
     - Compute the artboard screen rect `art_screen = artboard_to_screen(editor.board)`.
     - Compute exact UV coordinates `uv = Rect::from_min_max(pos2(u0, v0), pos2(u1, v1))` where `cell_px = (8.0 * zoom).max(4.0)` (matching Scratch Paint's `8×8` artboard checker cell, 2 cells per tile period = `2.0 * cell_px`), and draw with `painter.image(tile.id(), art_screen.intersect(canvas_rect), uv, Color32::WHITE)`.
     - Result: **0 CPU pixel loops, 0 texture allocations during pan/zoom!**
  2. **Overscan Vector Pan Cache (`canvas.rs:902-956`):**
     - Store `cached_world_rect: kurbo::Rect`, `cached_zoom: f64`, `cached_dpr: f32`, `cached_generation: u64` alongside `Artwork::texture`.
     - When rasterizing Vector artwork, rasterize an overscanned world region expanded by `margin = 0.35 * visible_world_size` on each side (capped to max GPU texture dim `2048px`).
     - During pan: if `generation`, `zoom`, and `dpr` match AND the current `visible_world_rect` is completely contained inside `cached_world_rect`, **skip `resvg` and `upload` completely**! Simply compute the sub-UV rect into `Artwork::texture` and draw!
     - Only re-rasterize when `generation` changes, `zoom`/`dpr` changes, or pan reaches the edge of `cached_world_rect`.
- **Verification:**
  - `paintCanvasPan40` benchmark: `0` `webgpuCreateTexture` calls during pan (down from `394`), frame time drops to `< 4ms` (`60 FPS` sustained).

---

### 2.3 `set_partial` Texture Reuse (Eliminate VRAM Churn)

- **Current buggy behavior (`w3-perf-hotloops/03-paint-bench.json:168,218`):**
  - `crates/rw-paint/src/canvas.rs:948-952`: calls `texture.handle.set(image, options)` on every stroke update. Because the vector artwork's viewport-cropped size (`465×393`) or full `ColorImage` replacement triggers texture reallocation in `egui-wgpu`, a 100-point brush stroke fires **289 `webgpuCreateTexture` calls** (Vector) and **278 `webgpuCreateTexture` calls** (Bitmap).
- **Proposed fix:**
  1. For **Bitmap** mode: keep a single persistent `960×720` (matching `editor.board`) `TextureHandle` allocated ONCE on bitmap load (`TextureOptions::NEAREST`).
     - Track `dirty_rect: Option<kurbo::Rect>` on `Bitmap` / `Editor` (accumulating modified pixel bounds on brush stamps, shapes, fills, floating moves).
     - When `dirty_rect` is `Some(r)` and texture dimensions match `960×720`: extract ONLY the `[x0..x1, y0..y1]` sub-region into a tiny `ColorImage` and upload via `handle.set_partial([x0, y0], sub_image, TextureOptions::NEAREST)`! (In `egui-wgpu`, `set_partial` uses `queue.write_texture` directly with **0** `createTexture` calls!)
  2. For **Vector** mode: keep the `TextureHandle` at the current padded viewport dimensions `(tex_w, tex_h)` and ONLY call `ctx.load_texture` when `(tex_w, tex_h)` actually changes; when re-rasterizing at the same `(tex_w, tex_h)`, call `handle.set_partial([0, 0], image, TextureOptions::LINEAR)` (or dirty sub-rect) so `egui-wgpu` executes `queue.write_texture` into the existing GPU texture instead of reallocating!
- **Verification:**
  - 100-point Bitmap brush stroke and 100-point Vector brush stroke trigger `<= 1` `webgpuCreateTexture` call (down from `278`/`289`).

---

### 2.4 Incremental Bitmap / Vector Brush (`O(N²) → O(N)`)

- **Current buggy behavior (`crates/rw-paint/src/editor.rs:1425-1426`, `w3-perf-hotloops/03-paint-bench.json:168,218`):**
  - During `GestureKind::Paint` (Brush & Eraser), on EVERY pointer-move event:
    ```rust
    self.document = gesture.original.clone();
    self.paint(&points, false);
    ```
    This clones the entire `960×720` bitmap (~2.76 MB) or full `Vector` SVG DOM AND redraws ALL `points[0..N]` from scratch on every mouse move (`O(N²)` total work for an `N`-point stroke!).
- **Proposed fix:**
  1. **Bitmap Brush / Eraser (`O(N)`):**
     - Add `stroke_mask: Option<Vec<u8>>` (1 byte per pixel, `960×720` = 691 KB, allocated once on stroke start and cleared in-place) + `last_point: Point` on `GestureKind::Paint`.
     - On each new point `p_next`: ONLY rasterize the single segment `[last_point, p_next]` into `stroke_mask`, returning the tight segment `dirty_rect`!
     - For **opaque** brush (`alpha == 255`): write pixels directly inside `dirty_rect` onto `bitmap` (keeping `gesture.original` untouched ONLY for Undo/Cancel!).
     - For **semi-transparent** brush (`0 < alpha < 255`) or **gradient**: stamp into `stroke_mask` for `[last_point, p_next]`, then ONLY inside `dirty_rect`, composite `color` ONCE over `gesture.original` pixels wherever `stroke_mask[i] != 0` (simultaneously fixing Section 3.4 Semi-Transparent Stroke Mask AND running in `O(1)` per move!).
     - For **Eraser**: zero pixels directly inside `dirty_rect` on `bitmap`.
     - Accumulate `dirty_rect` into `editor.bitmap_dirty_rect` so Section 2.3's `set_partial` only uploads the tiny brush stamp bounding box!
  2. **Vector Brush (`O(N)`):**
     - During drag, do NOT clone `gesture.original` or rebuild `usvg::Tree` for the entire costume on every mousemove!
     - Maintain a lightweight live stroke overlay (`active_stroke_points: Vec<Point>`) painted directly on the egui `canvas.rs` `Painter` (using `Stroke` / rounded polyline in screen coords at `brush_width * zoom`, or incremental SVG preview path) while the static background `Artwork::texture` remains completely untouched (0 `resvg` calls during drag!).
     - On `pointerup` (`finished == true`): simplify/smooth `points` once via `geometry::brush_stroke(&points, width)`, append the single `<path>` item to `vector.items`, `invalidate()`, and `record(before)`.
     - (For Vector Eraser: show live semi-transparent eraser trail on the `Painter` during drag — matching TurboWarp's white/translucent eraser preview — and execute boolean `vector.erase(...)` once on `pointerup`!)
- **Verification:**
  - 100-point Bitmap & Vector brush stroke benchmark: total drag time scales linearly `O(N)` with `< 2ms/frame` (60 FPS) and zero quadratic slowdown.

---

## 3. P1/P2 — Vector & Bitmap Fidelity Fixes

### 3.1 `Vector::ungroup` Merge Parent `style`

- **Current buggy behavior (`crates/rw-paint/src/vector.rs:915-921`):**
  ```rust
  for (key, value) in &group.attrs {
      if key != "transform" && key != "id" && node.get(key).is_none() {
          node.set(key.clone(), value.clone());
      }
  }
  ```
  If BOTH the parent `<g>` and a child element have a `style="..."` attribute (e.g. `<g style="fill:#ff0000;stroke:#0000ff">` containing `<rect style="stroke-width:4"/>`), `node.get("style").is_none()` is `false` — so the parent `<g>`'s `fill` and `stroke` are **silently lost** on Ungroup!
- **Reference TurboWarp behavior:**
  - Paper.js resolves inherited style properties on each child item before lifting children out of the `<g>`.
- **Proposed fix:**
  1. Add `Element::merge_parent_style(&mut self, parent_style: &str)` in `vector.rs`:
     - Parse `parent_style` into `(k, v)` pairs (`parse_style`).
     - Parse child's existing `style` into a map/vec.
     - For each `(k, v)` in `parent_style`: if `k` is an inheritable presentation property (`fill`, `fill-opacity`, `fill-rule`, `stroke`, `stroke-width`, `stroke-linecap`, `stroke-linejoin`, `stroke-miterlimit`, `stroke-dasharray`, `stroke-dashoffset`, `stroke-opacity`, `opacity`, `font-family`, `font-size`, `font-weight`, `font-style`, `text-anchor`) AND child has NEITHER an XML attribute `k` NOR a `style` entry for `k`, insert `(k, v)` into child (preferring XML attribute per Section 1.2 or merged `style`).
     - For `opacity`: multiply `child_opacity * parent_opacity` (SVG group opacity is multiplicative, not overridden!).
  2. Call `merge_parent_style` inside `Vector::ungroup` (`vector.rs:915-921`) when `key == "style"`.
- **Verification:**
  - Unit test: `<g style="fill:#ff0000;stroke:#0000ff"><rect x="0" y="0" width="50" height="50" style="stroke-width:4"/></g>` -> `ungroup(&[0])` -> child `<rect>` retains `fill:#ff0000`, `stroke:#0000ff`, and `stroke-width:4`.

---

### 3.2 Vector Fill `evenodd` & Compound Hole Fill

- **Current buggy behavior (`crates/rw-paint/src/vector.rs:338-378`):**
  - `vector.rs:373` checks `path.contains(point)` which ALWAYS uses **non-zero winding**, completely ignoring `fill-rule="evenodd"`! Clicking inside the hollow center of an `evenodd` donut (`results_deep_edge_cases.json:40-50`) falsely registers as hitting the donut's fill instead of the hole!
  - Furthermore, `fill_at` has no support for filling an interior hole of a compound path (creating a new filled path for the hole, or removing the hole if filled with the same color).
- **Reference TurboWarp behavior (`reference/scratch-paint/src/helper/tools/fill-tool.js:133-192`):**
  - Respects `fill-rule` (`evenodd` vs `nonzero`) when hit-testing fill.
  - When clicking inside an interior hole of a compound path:
    - If the new fill color equals the compound path's fill color AND the path has no stroke (`stroke == none` or `stroke-width == 0`), **remove the hole subpath** from the compound path (`fill-tool.js:169-178`).
    - Otherwise, **create a new `<path>` item** from the hole subpath (expanded outward by `0.1px` along normals to prevent AA seam gaps, `fill-tool.js:142-149`), give it the new fill color (and `stroke="none"`), and insert it right behind/above the compound path!
- **Proposed fix:**
  1. Add `geometry::contains_with_rule(path: &BezPath, point: Point, even_odd: bool) -> bool`:
     - Compute `w = path.winding(point)`.
     - Return `if even_odd { w.abs() % 2 == 1 } else { w != 0 }`.
  2. Add `geometry::split_subpaths(path: &BezPath) -> Vec<BezPath>` splitting on each `PathEl::MoveTo`.
  3. In `Element::fill_at` (`vector.rs:338-378`):
     - Check `even_odd = self.property("fill-rule").is_some_and(|r| r.eq_ignore_ascii_case("evenodd"))`.
     - If `contains_with_rule(&path, local_pt, even_odd)` is `true` -> fill the shape as usual.
     - Else if `subpaths.len() > 1`: find the smallest-area closed subpath `hole` where `hole.winding(local_pt) != 0` (i.e. click is inside a hollow hole of this compound path!):
       - If `same_solid_fill && no_stroke`: remove `hole` from `subpaths` and update the compound path's `d`.
       - Else: return a `FillOutcome::InsertHole(hole_element)` containing the hole subpath (expanded slightly by `0.1` in local space) filled with `paint` and `stroke="none"`, which `Vector::fill_at` inserts right after the compound item!
- **Verification:**
  - Donut `<path fill="#ff0000" fill-rule="evenodd" d="M140,80 L300,80 L300,240 L140,240 Z M210,150 L270,150 L270,210 L210,210 Z"/>`:
    - Click hole `(240, 180)` with blue fill -> outer ring stays red, hole fills blue as a new path!
    - Click hole `(240, 180)` with red fill -> hole merges into solid red square!

---

### 3.3 Vector Eraser Open Stroke Split

- **Current buggy behavior (`crates/rw-paint/src/vector.rs:418-438`, verified in `w3-paint-fonts-gradients-reshape/report_3_eraser_reshape.json:10`):**
  - When erasing across an open stroked path (`fill="none"`, `stroke != none`, e.g. a Line or open Brush path), `Element::erase` expands the stroke into a filled outline polygon via `geometry::stroke(...)`, performs polygon subtraction, and writes `fill=stroke; stroke="none"`.
  - This destroys the editable open stroke (`2` anchors become `40+` outline polygon vertices and changing Outline width no longer works).
- **Reference TurboWarp behavior (`reference/scratch-paint/src/helper/blob-tools/blob.js:276-299`):**
  - TurboWarp produces two clean open `<path fill="none" stroke="..." stroke-width="..." stroke-linecap="round">` segments split cleanly where the eraser crosses the centerline!
- **Proposed fix:**
  1. In `geometry.rs`, add `pub fn split_open_path_by_polygon(path: &BezPath, eraser: &BezPath) -> Vec<BezPath>`:
     - Flatten/subdivide `eraser` boundary segments into a polyline (or use `kurbo::ParamCurve` intersections) and compute all parameter `t ∈ (0, 1)` intersections between each segment of `path` and the `eraser` boundary.
     - Split `path` at every sorted intersection `t` (using `kurbo::CubicBez::subsegment` / `QuadBez::subsegment` / `Line::subsegment`, preserving exact cubic Bezier curves!).
     - Discard every resulting sub-segment whose midpoint `seg.eval(0.5)` lies inside `eraser` (`eraser.winding(mid) != 0`).
     - Join consecutive surviving contiguous segments back into open `BezPath` chains (starting with `MoveTo`).
  2. In `Element::erase` (`vector.rs:418-438`):
     - When `!has_fill && has_stroke && !is_closed`: call `geometry::split_open_path_by_polygon(&path, &local_eraser)`!
     - If empty -> delete item.
     - If 1 chain -> update `d` in-place, keeping `fill="none"`, `stroke`, `stroke-width`, `stroke-linecap`, `stroke-linejoin` intact!
     - If `N > 1` chains -> emit `N` sibling `<path>` elements (or a `<g>` / top-level items) all preserving `fill="none"`, `stroke`, `stroke-width`, `stroke-linecap`, `stroke-linejoin`!
- **Verification:**
  - Draw a horizontal vector line `stroke-width="2"`; erase across its center -> exports 2 `<path fill="none" stroke-width="2" stroke-linecap="round">` elements, both still editable as 2-anchor open lines in Reshape mode.

---

### 3.4 Bitmap Brush / Eraser Sizes `4`/`5` Squares & Semi-Transparent Stroke Mask

- **Current buggy behavior (verified in `w3-paint-bitmap-deep/01-draw-tools-results.json:161,210,786` & `04-fill-gradients-outlined-alpha-results.json:9-13,410-414`):**
  1. **Sizes 4 & 5:** `crates/rw-paint/src/bitmap.rs:361-380` (`stamp`) uses a circle distance check for all sizes -> size 4 stamps 12px instead of 16px (`4×4` square), size 5 stamps 21px instead of 25px (`5×5` square).
  2. **Semi-transparent double-blending:** `bitmap.rs:178-211, 375` blends `color` directly onto `self.pixels` at every Bresenham step -> overlapping stamps accumulate alpha (`minA=128, maxA=254, distinctAlphas=8` vs TW uniform `minA=128, maxA=128, distinctAlphas=1`).
- **Reference TurboWarp behavior (`reference/scratch-paint/src/helper/bitmap.js:19-43, 248-258`, `bit-tools/brush-tool.js:54-62, 112-115`):**
  - `getBrushMark(size, color)`:
    - For `size <= 5`: stamps a **solid `size × size` square**! Exact pixel range around integer `(cx, cy)`:
      - `start = -(size as i32 / 2)`, `end = start + size as i32` (so size 1: `[0..1]`, size 2: `[-1..1]`, size 3: `[-1..2]`, size 4: `[-2..2]`, size 5: `[-2..3]`).
    - For `size > 5`: filled circle of diameter `size` (`(dx + 0.5)^2 + (dy + 0.5)^2 <= (size/2)^2` for even, `dx^2 + dy^2 <= (size/2)^2` for odd — matching `bitmap.js:250-265`).
  - Semi-transparent brush: stamps into a 1-bit coverage mask across the entire stroke, then composites `color` ONCE over the pre-stroke base pixels (`over(base, color)`) wherever the mask is set!
- **Proposed fix:**
  1. In `crates/rw-paint/src/bitmap.rs:361-380`:
     - Add `stamp_mask(mask: &mut [u8], w: u32, h: u32, center: Point, size: u32) -> Option<Rect>` that marks `mask[idx] = 1` using:
       - If `size <= 5`: solid `size × size` square `x in (cx - half)..(cx - half + size)`, `y in (cy - half)..(cy - half + size)`.
       - Else: existing circular brush equation (`radius = size as f64 / 2.0`).
     - Update `Bitmap::brush` and incremental brush (Section 2.4) to stamp into `mask` for any `color.a() < 255`, then blend `color` ONCE over `base` pixels where `mask[idx] == 1`. (For `erase == true`, clear pixels directly; for opaque `color.a() == 255`, write directly for speed.)
- **Verification:**
  - Single click with Bitmap Brush size 4 -> exact `16` non-zero pixels (`4×4`); size 5 -> exact `25` non-zero pixels (`5×5`).
  - Drag semi-transparent brush (`alpha = 128`) back and forth over itself -> every painted pixel has uniform `alpha = 128` (`minA == 128, maxA == 128, distinctAlphas == 1`).

---

### 3.5 Bitmap Radial Gradient Click Center & Circular Radius

- **Current buggy behavior (`crates/rw-paint/src/bitmap.rs:321-342`, verified in `w3-paint-bitmap-deep/04-fill-gradients-outlined-alpha-results.json:223-286` vs `624-687`):**
  - `paint_at` (`bitmap.rs:333-336`) hardcodes `bounds.center()` as radial origin and uses an **elliptical** radius:
    ```rust
    let d = point - bounds.center();
    (2.0 * (d.x / bounds.width().max(1.0)).hypot(d.y / bounds.height().max(1.0))).clamp(0.0, 1.0)
    ```
  - In Bitmap Flood Fill, clicking off-center inside a wide rectangle ignores the click point AND stretches the radial gradient into an ellipse instead of a circle!
- **Reference TurboWarp behavior (`reference/scratch-paint/src/helper/style-path.js:131-138` & `bit-tools/fill-tool.js:83-88`):**
  - **Origin:** For Bitmap Flood Fill (`bit-tools/fill-tool.js:83`), the radial center is the **click point** (`event.point`), NOT `bounds.center()`. For Bitmap Rect/Oval (`style-path.js:133`), the radial center is `bounds.center()`.
  - **Radius:** Circular! `radius = (bounds.width().max(bounds.height()) / 2.0).max(0.005)` (in `fill-tool.js`, radius = max distance from click point to the 4 corners or `max(w, h) / 2` — specifically `style-path.js:137` uses `Math.max(bounds.width, bounds.height) / 2`!).
  - Also verify why `04-...json:591-656` filled `960×720` in Bitmap Vertical/Radial Rect: in `bitmap.rs:213-230` (`Bitmap::shape`), ensure `paint_at` uses the **shape's** `rect` as `bounds` (not `self.board()`!) and never spills outside `rect`!
- **Proposed fix:**
  1. Add `radial_center: Option<Point>` parameter to `paint_at(paint: Paint, bounds: Rect, radial_center: Option<Point>, point: Point) -> Color32` (`bitmap.rs:321`).
  2. For `Gradient::Radial`:
     ```rust
     let center = radial_center.unwrap_or_else(|| bounds.center());
     let radius = (bounds.width().max(bounds.height()) / 2.0).max(0.005);
     (point.distance(center) / radius).clamp(0.0, 1.0)
     ```
  3. In `Bitmap::fill` (`bitmap.rs:260-319`): pass `Some(start)` (the click point) as `radial_center` and the filled region's tight `Rect` as `bounds`!
  4. In `Bitmap::shape` (`bitmap.rs:213-230`): pass `None` (`bounds.center()`) as `radial_center` and the shape's `rect` as `bounds`.
- **Verification:**
  - Flood-fill a `200×80` white rect with Radial red→blue by clicking at `(x0 + 40, y0 + 40)`: pixel at `(x0 + 40, y0 + 40)` is pure red `[255,0,0,255]`, and pixels at equal circular radius `(x0 + 40 + 40, y0 + 40)` and `(x0 + 40, y0 + 40 + 40)` have identical interpolated color!

---

### 3.6 Vector → Bitmap `crispEdges`

- **Current buggy behavior (`crates/rw-paint/src/editor.rs:1030-1045`, verified in `w3-paint-bitmap-deep/03-conversion-res-zoom-results.json:73-75,696-699` & `04-...json:741`):**
  - Converting Vector → Bitmap uses `self.scene` (rendered with default `usvg::ShapeRendering::GeometricPrecision` anti-aliasing), producing **172 unique colors** & **642 semi-transparent halo pixels** (vs TW's **32 unique colors** and crisp edges) and **414 red fringe pixels** when flood-filling the converted shape.
- **Reference TurboWarp behavior (`reference/scratch-paint/src/helper/bitmap.js:460`):**
  - Sets `shape-rendering="crispEdges"` on the exported SVG before rasterizing onto the bitmap canvas.
- **Proposed fix:**
  1. Add `Vector::tree_with_options(&self, fonts: &[CostumeFont], crisp: bool) -> Result<usvg::Tree, String>` in `crates/rw-paint/src/vector.rs:736`:
     - When `crisp == true`: set `options.shape_rendering = usvg::ShapeRendering::CrispEdges;` AND add `shape-rendering="crispEdges"` to the root `<svg>` element serialized for `usvg`.
  2. In `editor.rs:1030-1045` (`Action::Convert` Vector → Bitmap): call `vector.tree_with_options(&self.project_fonts, true)` and render at `self.board.width() × self.board.height()`!
  3. Also snap/threshold near-zero edge alpha if needed (or rely on `resvg` `CrispEdges`, which disables `tiny-skia` anti-aliasing `anti_alias: false` automatically!).
- **Verification:**
  - Convert a red vector rect/circle to Bitmap -> zero semi-transparent anti-aliased fringe pixels; flood-filling the converted rect with blue leaves `0` red fringe pixels!

---

### 3.7 Outlined Rect Rounded Corners (Brush-Stamped Edges)

- **Current buggy behavior (`crates/rw-paint/src/bitmap.rs:213-230`, verified in `w3-paint-bitmap-deep/04-fill-gradients-outlined-alpha-results.json:28-52` vs `428-452`):**
  - `Bitmap::shape` draws outlined rectangles with `contains(outer, p, false) && !contains(inner, p, false)`, producing sharp 90° outer corners (`tl = [90,60,150,255]`).
- **Reference TurboWarp behavior (`reference/scratch-paint/src/helper/bitmap.js:721-761` `outlineRect`):**
  - TurboWarp draws outlined rectangles by stamping `getBrushMark(thickness)` along the 4 edges (`top`, `right`, `bottom`, `left`) via `forEachLinePoint`! For `thickness > 5`, `getBrushMark` is circular, so the 4 outer corners are **rounded** (`tl = [0,0,0,0]`)!
- **Proposed fix:**
  - In `Bitmap::shape` (`bitmap.rs:213-230`), when `!oval && !filled`:
    - Inset the 4 edge centerline corners by `thickness / 2` (clamped so `inner_min <= inner_max`) OR follow `bitmap.js:721-761` verbatim: stamp the brush mask of diameter `thickness` along the 4 segments `(tl->tr, tr->br, br->bl, bl->tl)` using `stamp_mask` (Section 3.4), then fill every masked pixel ONCE with `paint_at(paint, rect, None, p)`!
    - (This also automatically fixes semi-transparent outlined rectangles and gradient outlined rectangles with zero corner double-blending!)
- **Verification:**
  - Draw an outlined Bitmap rect with `thickness = 10`: the extreme corner pixel `(rect.x0, rect.y0)` is transparent `[0,0,0,0]` (rounded by the circular brush mark), matching TurboWarp.

---

### 3.8 Empty Bitmap `rotCenter [0, 0]`

- **Current buggy behavior (`crates/rw-paint/src/bitmap.rs:125-135`, verified in `01-draw-tools-results.json:616-619`, `02b-select-clean-results.json:186-189`, `04-...json:690-693`):**
  ```rust
  let bounds = self
      .bounds()
      .unwrap_or_else(|| Rect::from_origin_size(Point::ORIGIN, (1.0, 1.0)));
  ...
  let center = self.board().center() - bounds.origin();
  ```
  When the bitmap is empty (`self.bounds() == None`), `bounds.origin()` is `(0, 0)`, so `center` exports as **`(480, 360)`** instead of **`(0, 0)`**!
- **Reference TurboWarp behavior (`reference/scratch-paint/src/helper/bitmap.js:408-415` & `update-image-hoc.jsx:102-117`):**
  - Empty bitmap exports a `1×1` transparent PNG with `rotationCenterX = 0, rotationCenterY = 0` (`Point::ORIGIN`).
- **Proposed fix:**
  - In `Bitmap::export` (`bitmap.rs:125-137`):
    ```rust
    let Some(bounds) = self.bounds() else {
        let empty = RgbaImage::from_pixel(1, 1, Rgba([0, 0, 0, 0]));
        let url = encode_png(&empty)?;
        return Ok((url, Point::ORIGIN, Rect::from_origin_size(self.board().center(), (1.0, 1.0))));
    };
    ```
- **Verification:**
  - Select All + Delete on a bitmap costume -> `rotationCenterX === 0 && rotationCenterY === 0`, `naturalWidth === 1 && naturalHeight === 1`.

---

### 3.9 Copy / Delete / Flip with No Selection

- **Current buggy behavior (verified in `w3-paint-multisel-cross-clipboard/results_clipboard.json:5-10` & `results_deep_edge_cases.json:5-17`):**
  - `editor.rs:914` (`Action::Copy`) & `editor.rs:920` (`Action::Delete`): `can()` returns `!self.selection.is_empty()` -> clicking Copy or Delete (or pressing `Cmd+C` / `Delete`) with nothing selected does **nothing**!
  - `editor.rs:1019-1027` (`Action::Flip`): calls `self.select_all()` when selection is empty and **leaves the selection box active** after flipping (`leftSelectedBox: true` vs TW `false`).
- **Reference TurboWarp behavior (`reference/scratch-paint/src/hocs/copy-paste-hoc.jsx:52-68`, `helper/selection.js:deleteSelection`, `containers/mode-tools.jsx:150-192`):**
  - **Copy with no selection:** Copies all root items (Vector) or trimmed non-empty bitmap (Bitmap) — and triggers `bitmap-copy` system clipboard PNG if enabled — WITHOUT leaving everything selected.
  - **Delete with no selection:** Deletes all items (Vector) or clears the entire bitmap (Bitmap) (and in Reshape mode deletes all items / clears canvas) — leaves `Selection::None`.
  - **Flip H / Flip V with no selection:**
    - **Vector (`mode-tools.jsx:150-174`):** Flips all root items around their combined bounds center and leaves `Selection::None`.
    - **Bitmap (`mode-tools.jsx:175-192`):** Does **NOT** call `select_all()` or flip around tight `bitmap.bounds().center()`! Instead calls `flipBitmapHorizontal(getRaster().canvas)` / `flipBitmapVertical(getRaster().canvas)` — flipping the **entire `960×720` artboard raster** directly across the artboard center (`x = 480` for H / `y = 360` for V) with `Selection::None`! (For example, an off-center shape at `x = 100..200` moves to `x = 760..860`, mirroring across the costume's rotation center!)
- **Proposed fix:**
  1. `editor.rs:914`: `Action::Copy => self.ready() && !self.is_empty_artwork()` (or `self.ready()`).
  2. `editor.rs:920`: `Action::Delete => self.ready() && (!self.selection.is_empty() || !self.is_empty_artwork())`.
  3. In `Action::Copy` (`editor.rs:952-972`):
     - If `self.selection.is_empty()`: for Vector, copy all `(0..vector.items.len())`; for Bitmap, if `let Some(bounds) = bitmap.bounds()`, copy `bitmap.copy(bounds)` with origin `bounds.origin()` (and invoke `bitmap-copy` PNG copy if enabled!).
  4. In `Action::Delete` (`editor.rs:987-1018`):
     - If `self.selection.is_empty()`: for Vector, `vector.items.clear()`; for Bitmap, `bitmap.clear(self.board)`.
  5. In `Action::Flip(horizontal)` (`editor.rs:1019-1027`):
     - **If `self.selection.is_empty()` and `Document::Bitmap(bitmap)`:** flip the full `960×720` bitmap pixel buffer in-place (`Bitmap::flip_canvas(horizontal)` — horizontal mirrors `x <-> width - 1 - x` across `x = 480`; vertical mirrors `y <-> height - 1 - y` across `y = 360`), keeping `self.selection = Selection::None` and `self.floating = None`!
     - **If `self.selection.is_empty()` and `Document::Vector(_)`:** temporarily select all, apply flip transform around `bounds.center()`, then call `self.clear_selection()`!
     - **If `!self.selection.is_empty()`:** flip selected vector items or floating bitmap selection around `selection_bounds.center()` as before.
- **Verification:**
  - With nothing selected in Vector: `Delete` clears the rect (`stillHasRect === false`); `Copy` + `Paste` duplicates the costume; `Flip H` flips with `leftSelectedBox === false`.
  - With nothing selected in Bitmap: draw an off-center rect at `x = 200..260` -> `Flip Horizontal` mirrors it across `x = 480` to `x = 700..760` with `Selection::None` (no selection box!).

---

### 3.10 Cascading `paste_offset` & `disable-paste-offset` in Vector Mode

- **Current buggy behavior (verified in `results_clipboard.json:11-16`, `81-addons-inventory.md:72`, `verify_batches.mjs:3651-3686`):**
  - `crates/rw-paint/src/editor.rs:975`:
    ```rust
    (Some(Clipboard::Vector(copy)), Document::Vector(vector)) => {
        self.selection = Selection::Vector(vector.paste(copy, Vec2::new(10.0, 10.0)));
    }
    ```
    1. Completely ignores `disable-paste-offset` addon in Vector mode (hardcodes `(10.0, 10.0)` while Bitmap at L979 called `settings.paste_offset`).
    2. Never cascades across repeated pastes! Pasting 2× lands paste #2 directly on top of paste #1 (`+10,+10`) instead of `(+20,+20)`.
- **Reference TurboWarp behavior (`reference/scratch-paint/src/reducers/clipboard.js:19-32`, `copy-paste-hoc.jsx:83-86`, `reference/scratch-gui/src/addons/addons/disable-paste-offset/userscript.js:1-22`):**
  - `paste_offset_count: usize`:
    - On `Copy`: set to `1` (unless `disable-paste-offset` is enabled -> `0`).
    - On `Paste`: translate by `offset = 10.0 * paste_offset_count` in BOTH X and Y (in artboard coords; note in 480×360 SVG coords `10px` artboard = `5px` SVG, matching `results_clipboard.json:66-67` where TW shifts `+5` SVG units per paste!), then increment `paste_offset_count += 1` (unless `disable-paste-offset` is enabled -> stays `0`).
    - On **costume switch** (`reset_document`): reset `paste_offset_count = 0`! So pasting into a *different* costume places Paste #1 at the exact original coordinates `(0, 0)` and Paste #2 at `(+10, +10)`!
- **Proposed fix:**
  1. Add `paste_offset_count: usize` to `Editor` (`editor.rs:250`).
  2. Helper `fn next_paste_offset(&mut self) -> Vec2`:
     ```rust
     let disabled = self.addon_settings.as_deref()
         .is_some_and(|s| s.enabled("disable-paste-offset"));
     if disabled {
         return Vec2::ZERO;
     }
     let step = (self.paste_offset_count as f64) * 10.0;
     self.paste_offset_count += 1;
     Vec2::new(step, step)
     ```
  3. On `Action::Copy`: set `self.paste_offset_count = 1;`.
  4. On `reset_document` (costume switch): set `self.paste_offset_count = 0;`.
  5. Use `let offset = self.next_paste_offset();` in ALL 4 arms of `Action::Paste` (Vector→Vector, Bitmap→Bitmap, Vector→Bitmap, Bitmap→Vector)!
- **Verification:**
  - Passes **`b7_paint_addons_and_bitmap_nearest` Part B**: with `disable-paste-offset` enabled, Vector Copy+Paste yields `Math.hypot(dx, dy) < 0.5`.
  - With `disable-paste-offset` disabled: Copy -> Paste 1 (`+10,+10` artboard) -> Paste 2 (`+20,+20` artboard); switch to Costume B -> Paste 1 (`+0,+0`) -> Paste 2 (`+10,+10`).

---

### 3.11 Bitmap `Cmd+A` & Keyboard Shortcuts Parity

- **Current buggy behavior (`crates/rw-paint/src/editor.rs:1819-1895`, `02-text-select-results.json:240-360`):**
  1. `editor.rs:1827`: `let cmd = Modifiers::COMMAND;` only matches exact `COMMAND` (`Cmd` on macOS, `Ctrl` on Win/Linux). Reference `keyboard-shortcuts-hoc.jsx:69` accepts `event.metaKey || event.ctrlKey` on all platforms!
  2. When `Cmd+A` is pressed in Bitmap mode while a floating text/shape (Section 1.9) or font dropdown is open: `select_all()` (`editor.rs:1106-1113`) needs to call `self.cancel_font_preview(); self.commit_floating();` before computing `bitmap.bounds()`, and must NOT let `egui` focus on a toolbar button swallow `Cmd+A`!
  3. On web (`wasm32`), `eframe` converts `Cmd+C`/`Cmd+X`/`Cmd+V` into `egui::Event::Copy`/`Cut`/`Paste` in some browser configurations alongside or instead of `Key::C`/`X`/`V`; handle both `Event::Copy/Cut/Paste` and `consume_key(cmd, Key::C/X/V)` when `!text_edit_focused() && self.text.is_none()`.
- **Proposed fix:**
  1. In `editor.rs:1826-1862`: helper `consume_cmd(input, key, shift)` that matches `(input.modifiers.command || input.modifiers.ctrl) && (input.modifiers.shift == shift)` for `A`, `C`, `V`, `X`, `Z`, `Y`, `G` (matching `keyboard-shortcuts-hoc.jsx:69-104`). Also check `egui::Event::Copy`/`Cut`/`Paste` if `!ui.ctx().text_edit_focused() && self.text.is_none()`.
  2. In `editor.rs:1106-1113` (`select_all`):
     - Call `self.cancel_font_preview(); self.commit_floating();`.
     - If `self.mode == Mode::Reshape` and Vector: select all anchors of all items (`self.anchors = ...`), matching `keyboard-shortcuts-hoc.jsx:132-133`.
     - If Bitmap: select `bitmap.bounds().map_or(Selection::None, Selection::Bitmap)`.
  3. On `reset_document`: clear any lingering egui popup/focus from Font dropdown (`ui.memory_mut(|m| m.close_popup())`) so subsequent keyboard shortcuts in Bitmap mode aren't swallowed.
- **Verification:**
  - Bitmap costume with shapes -> press `Cmd+A` (and `Ctrl+A`) from any tool (e.g. Brush or Text) -> switches to `Mode::Select`, bounding box wraps tight pixel bounds, `Delete` clears to empty (`nonZeroPixels === 0`, `rotCenter === [0, 0]`).

---

### 3.12 Vector Brush `mergeBrush` (Same-Color Overlap Union) & Path Simplification / Crossing Resolution

- **Current buggy behavior (`crates/rw-paint/src/editor.rs:1421, 1586-1588`, `geometry.rs:19-42`, verified in `w3-paint-vector-tools-deep/suite2_brush.json` & `suite2b_brush_loop_merge.json`):**
  1. **No `mergeBrush` on overlapping same-color strokes (`editor.rs:1586-1588`):** Every brush stroke simply pushes a new `<path>` into `vector.items`. Drawing two overlapping brush strokes with a semi-transparent color (e.g. 50% opacity) creates two stacked paths that **double-darken** at the overlap (`alpha = 0.75` instead of uniform `0.50`) and fragments what should be a single unified blob shape!
  2. **3×–6.8× SVG bloat & self-crossing artifacts (`geometry.rs:19-42`, `editor.rs:1421`):** `editor.rs:1421` samples points every `0.25px` (`last.distance(point) > 0.25`) and `geometry::brush` feeds every raw point into `quad_to` + `kurbo::stroke(..., 0.1)` with zero Douglas-Peucker / Schneider curve simplification and no self-intersection union (`unite` / `linesweeper` nonzero fill-rule cleanup). A single self-crossing brush loop produces 3×–6.8× more SVG path bytes than TurboWarp and can exhibit hollow self-crossing artifacts!
- **Reference TurboWarp behavior (`reference/scratch-paint/src/helper/blob-tools/blob.js:195-244`):**
  - **Path simplification & self-crossing cleanup:** Paper.js runs `path.simplify()` on the centerline before/after stroke expansion and resolves self-crossings via boolean union (`linesweeper` nonzero topology union) into a clean simple/compound outline with smooth cubic Beziers.
  - **`mergeBrush(lastPath)` (`blob.js:195-244`):**
    - After finishing a brush stroke `lastPath` (solid fill, no stroke), scan top-level `vector.items` (NOT nested inside `<g>`) from top z-order downward.
    - Find existing top-level paths that:
      - Are mergeable path items (solid fill, no stroke or matching style, `colorMatch(item, lastPath)` — exact same fill RGBA),
      - Geometrically touch/overlap `lastPath` (`bbox` overlap + `linesweeper` intersection/overlap test),
      - Are NOT occluded by an intervening different-colored overlapping item between `mergedPathIndex` and `i` that would visibly change z-order (`blob.js:223-227`).
    - Boolean-unite (`linesweeper` `FillRule::NonZero` union) `mergedPath` with each matching `paths[i]`, keeping the z-index of the topmost intersected match (`insertAbove(paths[i])`), and remove the absorbed item(s)!
- **Proposed fix:**
  1. **Centerline simplification & self-crossing union (`crates/rw-paint/src/geometry.rs:19-42`, `editor.rs:1421`):**
     - Increase raw sample threshold in `editor.rs:1421` to `(1.5 / self.view.zoom).clamp(0.5, 3.0)` (for Vector Brush; keep `0.25` for Bitmap Brush).
     - Before `kurbo::stroke`, run Ramer-Douglas-Peucker simplification (`epsilon = (width * 0.04).clamp(0.4, 1.5)`) on `points`, fit smooth cubic/quadratic splines, run `kurbo::stroke(..., tolerance = 0.25)`, and pass the resulting outline through `linesweeper` `Topology::from_path(..., FillRule::NonZero)` union (which already exists as a dependency in `geometry.rs:5`!) so self-crossing loops resolve into a clean outer+hole boundary with no self-intersections and ~3×–6× smaller SVG `d` strings!
  2. **`Vector::merge_brush` (`crates/rw-paint/src/vector.rs` + `editor.rs:1586-1588`):**
     - Add `pub fn merge_brush(&mut self, new_item_index: usize)` in `vector.rs` implementing `blob.js:195-244`:
       - Walk `i` from `new_item_index - 1` down to `0` over top-level non-`<g>` `<path>` items with `stroke == none` and matching `fill` (solid color, same RGBA including opacity).
       - Check z-order safety (no intervening item `j` between `merged_idx` and `i` whose bounds/geometry overlap `items[i]` with a different color).
       - Transform both paths into artboard space, unite via `geometry::union(&a, &b)` (using `linesweeper` nonzero boolean union), replace the merged item at the first intersected z-index, and remove absorbed items!
     - Call `vector.merge_brush(index)` in `editor.rs:1587` when `finished && self.mode == Mode::Brush`.
- **Verification:**
  - Draw two overlapping 50%-opacity purple vector brush strokes -> exports **1** unified `<path>` with uniform 50% opacity at the overlap (no double-darkening!).
  - Draw a figure-8 / self-crossing brush loop -> single clean path without self-intersection artifacts, and exported SVG byte size is within ~1.5× of TurboWarp (down from 3×–6.8× bloat).

---

### 3.13 `validateColorState()` Guards on Entering Line / Brush / Rect / Circle

- **Current buggy behavior (`crates/rw-paint/src/editor.rs:815-834`, verified in `w3-paint-vector-tools-deep/suite1_line.json` & `suite3_shapes.json`):**
  - `Editor::set_mode` (`editor.rs:815-834`) switches tools without validating `self.fill`, `self.stroke`, or `self.stroke_width`!
  - If `stroke == None` or `stroke_width == 0` when switching to `Mode::Line`, drawing a line creates an **invisible** line!
  - If `fill == None` when switching to `Mode::Brush`, drawing with Brush creates an **invisible** stroke!
  - If BOTH `fill == None` AND (`stroke == None` or `stroke_width == 0`) when switching to `Mode::Rectangle` or `Mode::Oval`, drawing creates an **invisible** shape!
- **Reference TurboWarp behavior (`line-mode.jsx:62-75`, `brush-mode.jsx:60-65`, `rect-mode.jsx:70-114`, `oval-mode.jsx:75-119`):**
  - `DEFAULT_COLOR = #9966ff` (Scratch Purple, `rgb(153, 102, 255)`), `LineMode.DEFAULT_COLOR = #000000` (Black).
  - **`Mode::Line` (`line-mode.jsx:62-75`):**
    - If `stroke_mixed` or `stroke` has no color (`colors[0].is_none() && (gradient == Solid || colors[1].is_none())`): set `stroke = Paint::solid(Some(Color32::BLACK))` (`#000000`) and clear `stroke_mixed`.
    - If `stroke_width <= 0.0`: set `stroke_width = 1.0`.
  - **`Mode::Brush` (`brush-mode.jsx:60-65`):**
    - Clear fill gradient (Vector Brush is solid fill only: `fill.gradient = Gradient::Solid; fill.colors[1] = None;`).
    - If `fill_mixed` or `fill.colors[0].is_none()`: set `fill = Paint::solid(Some(Color32::from_rgb(0x99, 0x66, 0xff)))` (`#9966ff`) and clear `fill_mixed`.
  - **`Mode::Rectangle` / `Mode::Oval` (`rect-mode.jsx:70-114`, `oval-mode.jsx:75-119`):**
    - `fill_missing = fill_mixed || (solid && c0.is_none()) || (!solid && c0.is_none() && c1.is_none())`.
    - `stroke_missing = stroke_mixed || stroke_width <= 0.0 || (solid && s0.is_none()) || (!solid && s0.is_none() && s1.is_none())`.
    - If `fill_missing && stroke_missing`: set `fill = Paint::solid(Some(#9966ff))`, `stroke = Paint::solid(None)` (clear mixed flags).
    - Else if `fill_missing && !stroke_missing`: set `fill = Paint::solid(None)` (clear `fill_mixed`).
    - Else if `!fill_missing && stroke_missing`: set `stroke = Paint::solid(None)` (clear `stroke_mixed`).
- **Proposed fix:**
  - Add `fn validate_color_state(&mut self)` on `Editor` (`crates/rw-paint/src/editor.rs`) implementing the exact rules above (respecting `default-costume-editor-color` defaults if active, otherwise `#9966ff` / `#000000`), and call `self.validate_color_state()` inside `Editor::set_mode` (`editor.rs:815-834`) after `self.mode = mode` and `self.clear_selection()` (when `!self.document.is_bitmap()`, plus Bitmap Brush/Fill/Rect/Oval guard when `fill.colors[0].is_none() && fill.colors[1].is_none()` -> `#9966ff`)!
- **Verification:**
  - Set Outline to transparent (`None`) and width `0`, then click Line tool -> Outline auto-resets to `#000000` width `1` and draws a visible line.
  - Set Fill to transparent (`None`), click Brush -> Fill auto-resets to `#9966ff`.
  - Set both Fill and Outline to transparent, click Rectangle or Circle -> Fill auto-resets to `#9966ff` and Outline stays transparent.

---

### 3.14 Shape Resize Preserving `stroke-width` & Using Geometry-Only Bounds

- **Current buggy behavior (`crates/rw-paint/src/editor.rs:1115-1121`, `crates/rw-paint/src/vector.rs:1212-1220`, verified in `w3-paint-vector-tools-deep/suite3_shapes.json` & `suite4_select.json`):**
  1. **Non-uniform scaling distorts `stroke-width` (`editor.rs:1115-1121`):**
     ```rust
     for &index in indices.iter() {
         vector.items[index].transform = transform * vector.items[index].transform;
     }
     ```
     Multiplying a non-uniform scale `scale(3.0, 1.0)` onto `item.transform` causes SVG/resvg to render a `stroke-width="4"` outline as **12px wide on vertical edges and 4px wide on horizontal edges** (anisotropic stroke distortion)!
  2. **Stroke-inclusive selection bounds (`vector.rs:1212-1220`):**
     `bounds(tree, index)` returns `node.abs_layer_bounding_box()` (which INCLUDES `stroke-width / 2`!). When resizing a `100×100` rect with `stroke-width="10"` (`abs_layer_bounding_box = 110×110`), dragging a corner handle by `+100px` computes `sx = 210 / 110 = 1.909` instead of `200 / 100 = 2.000`, AND the selection box wraps the outer stroke edge instead of the geometric path edge!
- **Reference TurboWarp behavior (`reference/scratch-paint/src/helper/selection-tools/scale-tool.js:128` + Paper.js `Path.scale`):**
  - Paper.js `Path.scale(sx, sy, pivot)` **bakes the transform directly into the path's segment coordinates & handles** (`applyMatrix = true` for paths, NOT wrapping in an anisotropic CSS/SVG `matrix(sx 0 0 sy ...)`!), so `strokeWidth` remains **uniform on all sides** (`stroke-width="4"` stays `4px` on both vertical and horizontal edges after stretching 3× horizontally!).
  - Selection bounding boxes in Scratch Paint use **stroke-free geometry bounds** (`item.bounds` / `node.abs_bounding_box()` in `usvg`, which excludes stroke expansion — whereas `abs_layer_bounding_box()` / `abs_stroke_bounding_box()` is ONLY used for final SVG export `width`/`height`/`viewBox`!).
- **Proposed fix:**
  1. **Split geometry bounds vs visual export bounds (`crates/rw-paint/src/vector.rs:1212-1220`):**
     - `pub(crate) fn geometry_bounds(tree: &usvg::Tree, index: usize) -> Option<Rect>`: uses `svg_node(tree, index)?.abs_bounding_box()` (stroke-free geometric bounds) for selection box drawing, handle hit-testing, resize pivot/ratio math, and `paint-snap` object bounds!
     - `pub(crate) fn visual_bounds(tree: &usvg::Tree, index: usize) -> Option<Rect>`: uses `svg_node(tree, index)?.abs_layer_bounding_box()` (stroke-inclusive visual bounds) for `Vector::export` `width`/`height`/`viewBox` and `artwork_bounds` viewport fitting!
  2. **Bake transforms into path geometry on scale/transform (`crates/rw-paint/src/vector.rs` + `editor.rs:1115-1121`):**
     - Add `Item::apply_transform(&mut self, transform: Affine)` in `vector.rs`:
       - For leaf shapes (`<path>`, `<rect>`, `<ellipse>`, `<circle>`, `<line>`, `<polygon>`, `<polyline>`): convert to `BezPath` (if needed, e.g. when non-uniform scaling or shearing a `<rect>`/`<ellipse>`/`<circle>`), bake `transform * item.transform * node.affine()` directly into all `BezPath` points & control handles, reset `item.transform = Affine::IDENTITY` and clear `node`'s `transform` attr — **keeping `stroke-width` crisp and isotropic!** (If the item has a gradient in `objectBoundingBox` units, it naturally scales with the new geometry!)
       - For `<g>` groups: recursively bake into child path shapes (keeping `<text>` and `<image>` children using `Affine` matrix transforms so text remains editable and rasters transform cleanly).
       - For `<text>` and `<image>`: keep applying `item.transform = transform * item.transform` (matching Paper.js `PointText`/`Raster` behavior).
- **Verification:**
  - Draw a `100×100` rect with `stroke-width="4"`; stretch right-middle handle `+100px` -> rect becomes exact `200×100` (not `191×100`), AND both top/bottom and left/right strokes render at uniform `4px` thickness!

---

### 3.15 Rectangle `stroke-linejoin`/`stroke-linecap` Defaults & Active `BoundingBoxTool` in Rect / Circle Modes

- **Current buggy behavior (`crates/rw-paint/src/editor.rs:1580-1585`, `crates/rw-paint/src/canvas.rs:360-374, 468`, verified in `w3-paint-vector-tools-deep/suite3_shapes.json`):**
  1. **Rounded rectangle corners (`editor.rs:1580-1585`):**
     ```rust
     if self.mode != Mode::Brush && self.stroke_width > 0.0 {
         node.set("stroke", vector.paint(self.stroke));
         node.set("stroke-width", self.stroke_width.to_string());
         node.set("stroke-linejoin", "round");
         node.set("stroke-linecap", "round");
     }
     ```
     Hardcoding `stroke-linejoin="round"` and `stroke-linecap="round"` on `Mode::Rectangle` gives every outlined rectangle **rounded outer corners** instead of sharp 90° miter corners!
  2. **No `BoundingBoxTool` interaction in Rect / Circle modes (`canvas.rs:360-374, 468`):**
     - After drawing a Rect or Circle, `editor.rs:1615` selects it and `canvas.rs` draws the selection box + handles — **HOWEVER**, `canvas.rs:360` checks `if !matches!(editor.mode, Mode::Select | Mode::Reshape)` and immediately calls `editor.clear_selection()` + starts drawing a NEW shape!
     - Clicking or dragging the visible resize handles, rotate handle, or interior of the just-drawn Rect/Circle does **NOT** resize, rotate, or move it — it deletes the selection and draws a second overlapping shape on top!
- **Reference TurboWarp behavior (`reference/scratch-paint/src/helper/tools/rect-tool.js:27-33, 50-122`, `oval-tool.js`):**
  - **Stroke cap/join:**
    - `Rectangle` (`rect-tool.js:103`): default SVG `stroke-linejoin="miter"`, `stroke-linecap="butt"` (sharp 90° corners!).
    - `Oval`: `stroke-linejoin="miter"`, `stroke-linecap="butt"` (no sharp corners anyway).
    - `Line` (`line-mode.jsx:125`): `stroke-linecap="round"`, `stroke-linejoin="round"`.
  - **Active `BoundingBoxTool` (`rect-tool.js:50-92`):**
    - While in `Mode::Rectangle` or `Mode::Oval` and a shape is currently selected:
      - Hovering handles updates the resize/rotate cursor.
      - MouseDown hitting any scale handle, rotate handle, OR the interior/stroke of the **currently selected item** activates `GestureKind::Transform` (move / scale / rotate / `paint-skew` / `paint-snap`!) WITHOUT switching out of Rect/Oval mode!
      - MouseDown anywhere else clears the selection and starts drawing a new Rect/Oval.
- **Proposed fix:**
  1. In `crates/rw-paint/src/editor.rs:1580-1585`:
     - Only emit `stroke-linejoin="round"` and `stroke-linecap="round"` when `self.mode == Mode::Line` (for `Rectangle` and `Oval`, emit `stroke-linejoin="miter"` and `stroke-linecap="butt"`, or omit since SVG defaults are `miter`/`butt`).
  2. In `crates/rw-paint/src/canvas.rs:360-374`:
     - Before starting `GestureKind::Paint` for `Mode::Rectangle | Mode::Oval` (both Vector AND Bitmap floating shapes from Section 1.9!):
       - If `let Some(bounds) = editor.selection_bounds()`:
         - Compute `rect = mapping.rect(bounds)`.
         - If `let Some(handle) = handle_hit(rect, screen)` -> start `GestureKind::Transform { handle, bounds, last: world }` and return!
         - If `rect.contains(screen)` (and hit is on the selected item, or inside floating bitmap bounds) -> start `GestureKind::Transform { handle: Handle::Move, bounds, last: world }` and return!
     - Also enable handle hover cursors in `canvas.rs` when `matches!(editor.mode, Mode::Select | Mode::Rectangle | Mode::Oval)` and `editor.selection_bounds().is_some()`.
- **Verification:**
  - Draw a Vector Rectangle with `stroke-width="10"` -> outer corners are crisp 90° miter corners (not rounded).
  - Immediately (while still in Rectangle tool!) grab the bottom-right handle and drag `+40px`, then grab the center and drag `+30px` -> resizes and moves the SAME rectangle (only `1` `<path>` in SVG, NOT 2!). Repeat for Circle tool.

---

### 3.16 SVG 1.1 `fill="#rrggbb" fill-opacity="..."` (Instead of 8-Digit `#rrggbbaa`)

- **Current buggy behavior (`crates/rw-paint/src/vector.rs:567-574`, verified in `w3-paint-vector-tools-deep/suite2_brush.json` & `suite5_followup.json`):**
  ```rust
  pub(crate) fn color_css(color: Color32) -> String {
      let [r, g, b, alpha] = color.to_srgba_unmultiplied();
      if alpha == 255 {
          color_hex(color)
      } else {
          format!("#{r:02x}{g:02x}{b:02x}{alpha:02x}")
      }
  }
  ```
  `vector.rs:572` emits CSS Color 4 8-digit hex (`fill="#ff000080"`, `stroke="#00ff0080"`, `stop-color="#ff000080"`).
  SVG 1.1 parsers — including Scratch 3.0 / Paper.js (`@turbowarp/paper`), `scratch-svg-renderer`, and older SVG tools — do **NOT** support 8-digit `#rrggbbaa` hex in XML `fill`/`stroke`/`stop-color` attributes (treating it as invalid/black or losing alpha on round-trip into Scratch/TurboWarp)!
- **Reference TurboWarp behavior (`@turbowarp/paper` SVG exporter):**
  - Always emits 6-digit `#rrggbb` in `fill` / `stroke` / `stop-color`, paired with separate `fill-opacity="0.5"` / `stroke-opacity="0.5"` / `stop-opacity="0.5"` attributes whenever `alpha < 255` (and omits `*-opacity` when `alpha == 255`)!
- **Proposed fix:**
  1. In `crates/rw-paint/src/vector.rs`:
     - Keep `color_hex(color)` returning 6-digit `#rrggbb`.
     - Add `pub(crate) fn color_opacity(color: Color32) -> Option<String>`: returns `None` when `alpha == 255`, else `Some(format_num(f64::from(alpha) / 255.0))` (e.g. `"0.50196"`).
     - When applying solid `fill` (`Element::apply_paint` / `editor.rs:1579, 1734`): set `fill="#rrggbb"` and set/remove `fill-opacity` (remove `fill-opacity` when `alpha == 255` or `fill="none"` or gradient `url(#...)`).
     - When applying solid `stroke` (`Element::apply_paint` / `editor.rs:1581`): set `stroke="#rrggbb"` and set/remove `stroke-opacity`.
     - When writing gradient `<stop>` (`Vector::paint`, `vector.rs:780-835`): set `stop-color="#rrggbb"` and `stop-opacity="..."` when `alpha < 255`!
     - On `Vector::import` / `read_paint`: continue reading BOTH `fill-opacity`/`stroke-opacity`/`stop-opacity` AND legacy `#rrggbbaa` / `rgba(...)` so existing files load seamlessly!
- **Verification:**
  - Draw a 50%-opacity red rect and a semi-transparent gradient rect -> exported SVG contains `fill="#ff0000" fill-opacity="0.5..."` and `<stop stop-color="..." stop-opacity="..."/>` with ZERO 8-digit `#rrggbbaa` hex strings; re-importing into both RustWarp and TurboWarp preserves exact alpha.

---

### 3.17 Bitmap Drag-to-Fill & Hide Gradient Row in Bitmap Text Color Picker

- **Current buggy behavior (verified in `w3-paint-bitmap-deep/`):**
  1. **No Bitmap drag-to-fill (`crates/rw-paint/src/canvas.rs:356-359`):**
     ```rust
     if editor.mode == Mode::Fill {
         editor.fill_at(world, modifiers.shift);
         return;
     }
     ```
     Only runs `editor.fill_at` on `pointerdown` (`pressed`). Dragging the Fill bucket across adjacent enclosed regions in Bitmap mode does nothing!
  2. **Gradient selector shown in Bitmap Text color picker (`crates/rw-paint/src/toolbar.rs:1075-1077`):**
     ```rust
     if !matches!(editor.mode, Mode::Brush | Mode::Eraser)
         && !(editor.mode == Mode::Line && editor.document.is_bitmap())
     ```
     Only hides the gradient row for `Brush`, `Eraser`, and Bitmap `Line` — still shows Horizontal/Vertical/Radial gradient buttons in **Bitmap `Mode::Text`** (even though Bitmap Text in Scratch Paint is solid color only!).
- **Reference TurboWarp behavior:**
  - `reference/scratch-paint/src/helper/bit-tools/fill-tool.js:38-43`: both `handleMouseDown(event)` AND `handleMouseDrag(event)` call `this.paint(event)`, allowing users to sweep across multiple cells/regions in Bitmap Fill mode.
  - `reference/scratch-paint/src/components/color-picker/color-picker.jsx` + `color-indicator.jsx`: hides the gradient type selector row (`shouldShowGradientTools = false`) in Bitmap `Mode::Text` (and clears any active fill gradient to solid when entering Bitmap Text).
- **Proposed fix:**
  1. **Bitmap drag-to-fill (`canvas.rs:356-359` & `editor.rs`):**
     - On `pointerdown` in `Mode::Fill` when `editor.document.is_bitmap()`: capture `before = self.document.clone()` into a `GestureKind::BitFill { last_pixel: (i32, i32) }` and run `bitmap.fill(world, self.fill, modifiers.shift)`.
     - On pointer move during `GestureKind::BitFill`: if integer pixel `(world.x as i32, world.y as i32)` differs from `last_pixel` AND pixel color at `world` does not already match target solid color, run `bitmap.fill(world, self.fill, modifiers.shift)` and `self.invalidate()`.
     - On `end_gesture`: call `self.record(gesture.original)` once (1 undo step for the entire drag-fill sweep!).
  2. **Hide Gradient row in Bitmap Text (`toolbar.rs:1075-1077`):**
     - Change condition to:
       ```rust
       if !matches!(editor.mode, Mode::Brush | Mode::Eraser)
           && !(editor.document.is_bitmap() && matches!(editor.mode, Mode::Line | Mode::Text))
       ```
     - Also adjust color picker popover height calculation in `toolbar.rs` using the exact same `show_gradients` boolean so there is no blank gap at the bottom of the popover!
- **Verification:**
  - In Bitmap Fill mode, drag across 3 adjacent bounded white squares with red -> all 3 squares fill red in a single drag, and 1 Undo reverts all 3.
  - In Bitmap Text mode, open Fill color picker -> gradient type row (Solid/Horizontal/Vertical/Radial) is hidden.

---

### 3.18 Text Tool Over Selected Shapes & Color Picker Dismiss on Canvas Drag Start

- **Current buggy behavior (verified in `scratch/w3-real-user-game-e2e/REPORT.md`):**
  1. **Text tool cannot place text on top of an already-selected vector shape (`crates/rw-paint/src/canvas.rs:318-355`, `editor.rs:815-834`):**
     - `canvas.rs:318-352` checks `if editor.text.is_none() && let Some(bounds) = editor.selection_bounds()` without checking whether the selected item is actually a **text** item! Whenever a non-text shape (e.g. a rectangle button background or game obstacle) is selected while in `Mode::Text` (or remains selected via Undo/Paste/mode state), clicking anywhere inside `bounds` is intercepted as `GestureKind::Transform { Move }` instead of starting `editor.begin_text(world)`.
  2. **Fill/Outline color picker stays open and blocks canvas drags (`crates/rw-paint/src/toolbar.rs:1948-1955`):**
     - `popup()` (`toolbar.rs:1948-1955`) sets `PopupCloseBehavior::CloseOnClickOutside` (`keep_open = true` for Fill/Outline color pickers). In `egui 0.37`, `CloseOnClickOutside` only dismisses on pointer **release** (`clicked_elsewhere`), NOT on `pointerdown` (`any_pressed()`). Starting a Rectangle, Oval, Line, or Brush drag on the paint canvas while the Fill/Outline popover is open leaves the popover stuck open and swallows/blocks the drag!
- **Reference TurboWarp behavior:**
  - **`TextMode` / `TextTool` (`reference/scratch-paint/src/containers/text-mode.jsx:73-98`, `helper/tools/text-tool.js:94-133`):**
    - On entering `Mode::Text`: if `selected.length === 1` and it is a `PointText`, begin editing it; otherwise **clear all non-text selection** (`clearSelection()`), clear fill gradient, and validate Text color state (if both fill & stroke missing, force fill `#9966ff` and stroke `null`).
    - In `TextTool`, `boundingBoxTool` is ONLY active for an active `PointText` (or floating Bitmap Text in `SELECT_MODE`), NEVER for non-text shapes! Clicking on top of any non-text shape ALWAYS begins a new text box at `world`.
  - **Color picker popover (`reference/scratch-paint/src/components/dropdown/dropdown.jsx` / `react-popover`):**
    - Closes immediately on `mousedown`/`pointerdown` outside the popover & trigger button, allowing the very same `mousedown` + drag on the paint canvas to immediately start drawing a shape/stroke (while committing any pending HSB preview)!
- **Proposed fix:**
  1. **Text tool selection guard (`crates/rw-paint/src/canvas.rs:318-355` & `editor.rs:815-834`):**
     - Add `pub(crate) fn has_text_selection(&self) -> bool` on `Editor`: returns `true` ONLY when `Selection::Vector(items)` has `items.len() == 1 && self.is_editable_text(items[0])`, OR `Selection::Bitmap(_)` with `matches!(self.floating, Some(FloatingBitmap { kind: FloatingKind::Text { .. }, .. }))`.
     - In `canvas.rs:319-321`: guard the transform block with `if editor.text.is_none() && editor.has_text_selection() && let Some(bounds) = editor.selection_bounds()`. Clicking over any non-text shape falls straight through to `editor.begin_text(world)` (which clears non-text selection and opens the text cursor at `world`)!
     - In `editor.rs:815-834` (`set_mode(Mode::Text)`): always clear non-text selection (`if single_text.is_none() { self.clear_selection(); }`) AND run `validate_color_state()` for Text (`text-mode.jsx:85-98`).
  2. **Immediate dismiss on `pointerdown` outside Fill/Outline popover (`crates/rw-paint/src/toolbar.rs:1935-1955` + `color_indicator`):**
     - Inside the Fill/Outline color picker `popup(...).show(|ui| { ... })` (and right after `show` using the returned popup response rect `popup_rect`):
       - Check `if ui.input(|i| i.pointer.any_pressed())` and `let Some(pos) = ui.input(|i| i.pointer.interact_pos())`:
         - If `!popup_rect.contains(pos) && !trigger_rect.contains(pos)`: call `egui::Popup::close_id(ui.ctx(), popup_id)` AND `editor.commit_style()` immediately on press!
     - Ensure `canvas::show` does NOT ignore `pressed` on the same frame the color picker closes on outside press (only block canvas press when `pos` is inside an open popup rect, not after closing it), so clicking & dragging directly from an open color picker onto the canvas starts drawing a rectangle/brush stroke seamlessly on the first drag!
- **Verification:**
  - Draw a filled rectangle (leaving it selected) -> click Text tool -> click directly on top of the rectangle -> text cursor opens immediately and types text over the rectangle (does NOT drag the rectangle!).
  - Open Fill color picker, pick a color, then immediately press-and-drag on the paint canvas with Rectangle tool -> color picker dismisses on `pointerdown` and the rectangle draws on that very first drag!

---

### 3.19 Color, Fill & Picker Polish (`InheritedStyle`, Outline Width 0↔1 Sync, Smooth Gradient Swatch, `Escape` Priority)

- **Current buggy behavior (verified in `scratch/w3-paint-color-reshape-deep/`):**
  1. **Open paths inside `<g fill="none">` get falsely filled solid (`crates/rw-paint/src/vector.rs:338-378`):**
     `Element::erase` (`vector.rs:380`) already threads `inherited: InheritedStyle<'_>` down `<g>` containers, but `Element::fill_at` (`vector.rs:338-378`) does NOT! So at `vector.rs:373`, `self.property("fill") != Some("none")` evaluates to `true` on an open `<path>` whose `fill="none"` is inherited from a parent `<g fill="none">` (the standard Scratch 3.0 export structure!), allowing Vector Bucket Fill to fill open paths solid! (Similarly, inherited `stroke` and `stroke-width` from parent `<g>` are missed in `fill_at`!)
  2. **Outline No-Fill does not sync `stroke_width` (`crates/rw-paint/src/editor.rs:774-797`):**
     Clicking the transparent/No-Fill button on the Outline color picker leaves `self.stroke_width` unchanged (e.g. `4`), and picking a visible Outline color when `self.stroke_width == 0` leaves `stroke_width == 0` so the outline stays invisible!
  3. **Banded gradient swatch (`crates/rw-paint/src/toolbar.rs:1010-1026`):**
     `swatch_paint` renders Horizontal and Vertical gradient swatches as 24 separate fractional-width `ui.painter().rect_filled(strip, ...)` rectangles, producing visible vertical/horizontal banding and subpixel seam artifacts.
  4. **`Escape` deselects shape while closing color popover (`crates/rw-paint/src/editor.rs:1855-1857`):**
     Pressing `Escape` while the Fill or Outline color picker popover is open closes the popover AND falls through to `editor.rs:1855` `if input.consume_key(Modifiers::NONE, Key::Escape) { self.cancel(); }`, unexpectedly deselecting the active shape!
- **Reference TurboWarp behavior:**
  - `fill-tool.js` resolves inherited `fill` / `stroke` / `stroke-width` from ancestor `<g>` groups so open paths under `<g fill="none">` can only have their stroke colored, never filled solid.
  - `reference/scratch-paint/src/containers/color-indicator.jsx:44-66`:
    - When `isStroke`: if `oldStyleWasNull && !newStyleIsNull` -> set `strokeWidth = 1` (and apply `stroke-width="1"` to selection).
    - If `!oldStyleWasNull && newStyleIsNull` (setting Outline to No-Fill / both gradient stops `None`) -> set `strokeWidth = 0` (and apply `stroke-width="0"` to selection).
  - Swatch uses CSS `linear-gradient(...)` (smooth GPU-interpolated gradient with zero banding).
  - Pressing `Escape` while a popover/dropdown is open closes ONLY the popover and keeps the current selection intact.
- **Proposed fix:**
  1. **`InheritedStyle` in `Element::fill_at` (`vector.rs:338-378`):**
     - Pass `inherited: InheritedStyle<'_>` into `Element::fill_at(&mut self, point, tolerance, color, inherited)`, updating `let next = inherited.with(self);` before recursing into `<g>`/`<a>`/`<svg>`/`<switch>` children (matching `Element::erase` at `vector.rs:380`).
     - Resolve `effective_fill = next.fill`, `effective_stroke = next.stroke`, `effective_width = next.stroke_width` so open paths under `<g fill="none">` have `effective_fill == Some("none")` and are NOT filled solid!
  2. **Outline `stroke_width` 0↔1 sync (`editor.rs:774-797` `preview_style` / `style`):**
     - When `field == ColorField::Stroke`:
       - Compute `old_is_none = paint_is_transparent(old_stroke)` (`solid && c0.is_none()`, or `!solid && c0.is_none() && c1.is_none()`) and `new_is_none = paint_is_transparent(paint)`.
       - If `!old_is_none && new_is_none`: set `self.stroke_width = 0.0` and call `vector.set_outline_width(selection, 0.0)`.
       - Else if `(old_is_none || self.stroke_width <= 0.0) && !new_is_none`: set `self.stroke_width = 1.0` and call `vector.set_outline_width(selection, 1.0)`.
  3. **Vertex-colored `egui::Mesh` in `swatch_paint` (`toolbar.rs:1010-1026`):**
     - Replace the 24-strip loop with a single 4-vertex, 2-triangle `egui::Mesh::default()` with `c0 = color(0)`, `c1 = color(1)`:
       - Horizontal: left vertices (`tl`, `bl`) = `c0`, right vertices (`tr`, `br`) = `c1`.
       - Vertical: top vertices (`tl`, `tr`) = `c0`, bottom vertices (`bl`, `br`) = `c1`.
       - Submit via `ui.painter().add(egui::Shape::mesh(mesh))`!
  4. **`Escape` priority over `self.cancel()` (`editor.rs:1855-1857`, `toolbar.rs`):**
     - Track `popover_open_this_frame: bool` (true whenever Fill picker, Outline picker, or Font dropdown is open at the start of the frame, or `egui::Popup::is_any_open(ui.ctx())`).
     - In `editor.rs:1855`: if `popover_open_this_frame`, pressing `Escape` closes the popup (and calls `self.commit_style()` / `self.cancel_font_preview()`) and consumes `Key::Escape` WITHOUT calling `self.cancel()`!
- **Verification:**
  - Vector Bucket Fill clicking the concave interior of an open `<path>` inside `<g fill="none" stroke="#000">` does NOT fill it solid.
  - Clicking Outline No-Fill sets width input to `0` (`stroke-width="0"`); picking red Outline restores width to `1` (`stroke-width="1"`).
  - Horizontal/Vertical gradient Fill swatch renders smoothly with zero vertical/horizontal banding strips.
  - Select a shape -> open Fill picker -> press `Escape` -> Fill picker closes and the shape stays selected!

---

## 4. P1/P2 — Custom Fonts (`.woff2`/`.woff` + `tw-fonts-modal` + Thumbnails), i18n, Layout & RTL

### 4.1 `.woff2`/`.woff` Custom Font Decompression + `tw-fonts-modal` + `thumbnailPngBytes` `customFonts`

- **Current buggy behavior (verified in `w3-fonts-watermark-drop-media/report_34.json`):**
  1. **`.woff2`/`.woff` silently fail in `rw-paint`:** `crates/rw-paint/src/fonts.rs:89-99` decodes base64 `font.data` and passes raw bytes straight to `db.load_font_source(Source::Binary(...))`. `usvg::fontdb` (`ttf-parser`) ONLY supports raw TTF/OTF/TTC — `.woff2` (`wOF2` magic) and `.woff` (`wOFF` magic) silently fail!
  2. **Missing `tw-fonts-modal`:** No `"Add more fonts"` row at the bottom of the Paint font dropdown (`toolbar.rs:640-700`), no `ModalKind::Fonts` in `crates/rw-core/src/modals.rs`, no Fonts modal UI in `crates/rw-gui/src/modals.rs`, and `web/host.js` does not expose `vm.runtime.fontManager.{addSystemFont, addCustomFont, deleteFont, getUnusedSystemFont, getUnusedCustomFont}`.
  3. **Costume thumbnails miss custom & Scratch fonts:** `web/assets.js:56-123` (`thumbnailPngBytes`) constructs `new Blob([asset.data], { type: 'image/svg+xml' })` directly WITHOUT inlining `@font-face` rules via `inlineSvgFonts(svgText, vm.renderer?.customFonts)` (from `@turbowarp/scratch-svg-renderer/src/font-inliner.js`).
- **Reference TurboWarp behavior:**
  - `reference/scratch-vm/src/engine/tw-font-manager.js`: supports both **System fonts** (`addSystemFont(family, fallback)`) and **Custom font files** (`.ttf`, `.otf`, `.woff`, `.woff2` via `addCustomFont(name, fallback, asset)`), emitting `FONT_MANAGER_CHANGE`.
  - `reference/scratch-paint/src/containers/font-dropdown.jsx:63-66,156`: renders `"Add more fonts"` button at bottom of font dropdown (calls `onManageFonts` -> opens `tw-fonts-modal`).
  - `reference/scratch-gui/src/components/tw-fonts-modal/fonts-modal.jsx`: modal listing installed project fonts (with preview text, fallback, Delete button) + `"Add System Font"` view (font name input, fallback selector, live preview) + `"Add Custom Font"` view (file picker `.ttf,.otf,.woff,.woff2`, font name input, fallback selector).
- **Proposed fix:**
  1. **WOFF2 & WOFF1 decompression in `crates/rw-paint/src/fonts.rs`:**
     - Add `woff2-patched = "0.4"` and `flate2 = "1"` to `crates/rw-paint/Cargo.toml` (both are **already in workspace `Cargo.lock`**!).
     - Add `decode_font_bytes(bytes: &[u8]) -> Option<Vec<u8>>`:
       - If starts with `b"wOF2"`: call `woff2_patched::convert_woff2_to_ttf(&mut std::io::Cursor::new(bytes)).ok()`.
       - If starts with `b"wOFF"`: parse 44-byte WOFF1 header (`flavor`, `numTables`, `totalSfntSize`), sort/read 20-byte table directory entries `(tag, offset, compLength, origLength, origChecksum)`, decompress entries where `compLength < origLength` via `flate2::read::ZlibDecoder`, and assemble a valid big-endian SFNT (12-byte offset table + 16-byte table records + 4-byte-padded table data). (~75 lines of clean, panic-free Rust with bounds checks!)
       - Else (raw TTF/OTF/TTC): return `Some(bytes.to_vec())`.
     - Register every custom `CostumeFont` in BOTH `usvg::fontdb` (decompressed bytes) AND browser `document.fonts` (via `FontFace::new_with_u8_array` on `wasm32`, which natively supports `.woff2`/`.woff`/`.ttf`/`.otf` for Canvas2D text rasterization in Section 1.4!).
     - Also extend `rw_core::CostumeFont` (`crates/rw-core/src/lib.rs:62`) with `#[serde(default)] pub system: bool` and `#[serde(default)] pub fallback: String` so `tw-fonts-modal` can display font type & fallback accurately.
  2. **`tw-fonts-modal` across `rw-core`, `rw-gui`, `rw-paint`, `web/host.js`:**
     - `crates/rw-core/src/modals.rs`: add `Modal::Fonts` (or `ModalKind::Fonts`).
     - `crates/rw-paint/src/toolbar.rs:640-700`: add divider + `"Add more fonts"` (`t("paint.fontDropdown.addMore", "Add more fonts")` / `tw.fonts.manage`) item at bottom of Font dropdown -> sends `Command::Raw { method: "openFontsModal", ... }` or sets `state.modal = Some(Modal::Fonts)`.
     - `crates/rw-gui/src/modals.rs`: render TurboWarp-parity Fonts Modal:
       - Main view: list of `state.costume_fonts` with live font preview, `"System font"` / `"Custom font"` badge, Delete button (`raw:deleteFont`), and `"Add a system font"` / `"Add a custom font"` buttons.
       - Add System Font view: font name text input, fallback dropdown (`sans-serif`, `serif`, `monospace`, `cursive`, `fantasy`), preview box, Cancel/Add (`raw:addSystemFont`).
       - Add Custom Font view: file picker (`.ttf,.otf,.woff,.woff2`), font name input, fallback dropdown, Cancel/Add (`raw:addCustomFont`).
     - `web/host.js`: implement `raw` handlers `addSystemFont`, `addCustomFont` (using `vm.runtime.fontManager.addSystemFont` / `addCustomFont` + `storage.createAsset`), `deleteFont` (`vm.runtime.fontManager.deleteFont(index)`), and include `system` + `fallback` in `CostumeFontsChanged` event payload.
  3. **Inline fonts in `web/assets.js:56-123` (`thumbnailPngBytes`):**
     - Import `inlineSvgFonts` (or `@turbowarp/scratch-svg-renderer`'s `inlineSvgFonts`) in `web/assets.js`.
     - When `fmt === 'svg'`, decode `asset.data` to UTF-8 string, run `svgText = inlineSvgFonts(svgText, customFonts)` (passing `vm.renderer?.customFonts || {}` from `web/host.js`), and create the Blob from the font-inlined SVG string!
- **Verification:**
  - Upload a `.woff2` and a `.woff` custom font via `tw-fonts-modal` -> font appears in Paint dropdown, renders accurately on Paint Canvas, Stage, AND costume list thumbnail!
  - Add a System font via `tw-fonts-modal` -> renders via browser Canvas2D (Section 1.4) and deletes cleanly.

---

### 4.2 Fix 9 Nonexistent `paint.mode.*` i18n IDs + `paint.colorPicker.swap`

- **Current buggy behavior (`crates/rw-paint/src/toolbar.rs:748-756, 1168-1169`, verified in `w3-i18n-audit/REPORT.md:51-59`):**
  - `toolbar.rs:748-756` uses `paint.mode.{select,reshape,brush,eraser,fill,text,line,oval,rect}` — **none of these 9 keys exist** in `gui/keys.bin`, so all 9 paint tool tooltips stay untranslated English in every non-English locale!
  - `toolbar.rs:1168-1169` uses hardcoded `"Swap colors"` instead of `paint.colorPicker.swap`.
- **Proposed fix:**
  - Replace `toolbar.rs:748-756` with the exact bundled Scratch Paint message IDs:
    - `Mode::Select => t("paint.selectMode.select", "Select")`
    - `Mode::Reshape => t("paint.reshapeMode.reshape", "Reshape")`
    - `Mode::Brush => t("paint.brushMode.brush", "Brush")`
    - `Mode::Eraser => t("paint.eraserMode.eraser", "Eraser")`
    - `Mode::Fill => t("paint.fillMode.fill", "Fill")`
    - `Mode::Text => t("paint.textMode.text", "Text")`
    - `Mode::Line => t("paint.lineMode.line", "Line")`
    - `Mode::Oval => t("paint.ovalMode.oval", "Circle")`
    - `Mode::Rectangle => t("paint.rectMode.rect", "Rectangle")`
  - Replace `toolbar.rs:1168-1169` tooltip with `t("paint.colorPicker.swap", "Swap")`.
  - Also audit `toolbar.rs:784-793` zoom/theme tooltips (`paint.paintEditor.zoomOut`, `paint.paintEditor.zoomReset`, `paint.paintEditor.zoomIn`, `tw.paint.theme`).
- **Verification:**
  - Switch locale to Japanese (`ja`) or Arabic (`ar`): all 9 paint tool tooltips and Swap button translate cleanly with zero English fallback leaks.

---

### 4.3 Paint Toolbar `min-width: 524px` (`1024px` `"Flip Vertic"` Clip) & `Convert to Bitmap` `line_height(24.0)`

- **Current buggy behavior:**
  1. **Convert to Bitmap button `line_height`:** `crates/rw-paint/src/toolbar.rs:812` uses `TextStyle::gui(12.0).bold().line_height(20.0)` instead of `24.0` (`reference/scratch-paint/src/components/paint-editor/paint-editor.css:178` specifies `line-height: 1.5rem` = `24.0px`).
  2. **1024px `"Flip Vertic"` clip:** `crates/rw-paint/src/toolbar.rs:91-112, 465-516` lays out row 2 (`Fill`, `Outline`, `Width`, `Copy`, `Paste`, `Delete`, `Flip Horizontal`, `Flip Vertical`) directly inside `editor_rect` clipped to `content` (`body.set_clip_rect(content)`). At `1024px` viewport width (with Large stage `480px` + asset list `72px`), the detail pane is `~470px` wide — narrower than `reference/scratch-paint/src/components/paint-editor/paint-editor.css:29` `.top-align-row { min-width: 524px; }` — so `"Flip Vertical"` gets hard-clipped to `"Flip Vertic"`!
- **Reference TurboWarp behavior (`paint-editor.css:29`, `labeled-icon-button.css:10,13,32`):**
  - `.top-align-row { min-width: 524px; }` (and `mode-tools` uses compact `padding: 4px 5.2px`, `min-width: 48px`, `font-size: 10px` = `0.625rem`).
  - When viewport width <= `1024px`, TurboWarp enforces `min-width: 524px` on the paint editor container (either via `rw-app` detail pane / horizontal scroll container on narrow widths AND/OR matching exact compact `labeled()` button spacing & padding from `labeled-icon-button.css:10`: `padding: 4px 5.2px` and `divider` spacing `8px` in compact mode so all 5 Select buttons fit within `524px`).
- **Proposed fix:**
  1. `toolbar.rs:812`: change `.line_height(20.0)` to `.line_height(24.0)`.
  2. Enforce `const MIN_EDITOR_WIDTH: f32 = 524.0;` (`paint-editor.css:29`):
     - Audit `labeled()` (`toolbar.rs:250-305`) horizontal padding against `labeled-icon-button.css:10` (`5.2px` each side, `min_width = 48.0`, `font_size = 10.0`) and `options()` (`toolbar.rs:436-516`) compact gaps (`wide == false`: tighter `Fill`/`Outline` spacing, `6px` divider margins instead of `16px`).
     - If `content.width() < MIN_EDITOR_WIDTH`: wrap the Paint editor body in a horizontal `egui::ScrollArea::horizontal()` (or allow `editor_rect` width `content.width().max(MIN_EDITOR_WIDTH)` inside a horizontal scroll area matching browser `overflow-x: auto` at `min-width: 524px`), so `"Flip Vertical"` is NEVER clipped mid-word!
- **Verification:**
  - At `1024×768` viewport (both Large and Small stage): `"Flip Vertical"` renders in full without clipping to `"Flip Vertic"`, and `Convert to Bitmap` text uses `24.0px` line-height matching TurboWarp pixeldiff.

---

### 4.4 `font-weight: bold` Support & `<rect rx!=ry>` Elliptical Rounded Corners

- **Current buggy behavior:**
  1. **`font-weight: bold` (`crates/rw-paint/src/fonts.rs:137-161`):** `select_font` ignores `font.weight()`, and `fonts.rs` only loads regular/medium weights; `Element::editable_text` doesn't preserve `font-weight`.
  2. **`<rect rx!=ry>` (`crates/rw-paint/src/vector.rs:277-281`):**
     ```rust
     let radius = num("rx").max(num("ry"));
     kurbo::RoundedRect::new(x, y, x + width, y + height, radius).to_path(0.1)
     ```
     Collapses distinct `rx` and `ry` into a single circular radius `max(rx, ry)`!
- **Reference SVG 1.1 & TurboWarp behavior:**
  - `font-weight`: `"bold"` or numeric `>= 600` renders bold text (browser Canvas2D `font: bold {size}px {family}` + `fontdb` weight matching when bold face available; preserved on `<text font-weight="bold">`).
  - `<rect rx ry>` per SVG 1.1 §9.2:
    - If `rx` is present and `ry` is omitted (or `<= 0`), `ry = rx`; if `ry` is present and `rx` is omitted, `rx = ry`.
    - Clamp `rx = rx.min(width / 2.0).max(0.0)`, `ry = ry.min(height / 2.0).max(0.0)`.
    - If `rx > 0 && ry > 0`, build the 4 elliptical quarter-arcs with cubic Bezier constant `KAPPA = 0.5522847498307936` (`kx = rx * KAPPA`, `ky = ry * KAPPA`)!
- **Proposed fix:**
  1. In `crates/rw-paint/src/text_raster.rs` (Section 1.4): read `font-weight` from `<text>` / `<tspan>` (`"bold"` or numeric `>= 600`) and pass into Canvas2D `ctx.set_font(&format!("{style} {weight} {size}px {css_family}"))`. Preserve `font-weight` XML attribute in `Element::replace_text` (`vector.rs:612-635`).
  2. In `crates/rw-paint/src/vector.rs:272-286` (`Element::bezier` for `"rect"`):
     - Parse `rx_opt = self.get("rx").and_then(parse_num)`, `ry_opt = self.get("ry").and_then(parse_num)`.
     - Resolve `(rx, ry)` per SVG 1.1 rules, clamp to `(width/2, height/2)`.
     - Build exact elliptical rounded-rect `BezPath` with `kx = rx * 0.5522847498307936`, `ky = ry * 0.5522847498307936` and `ClosePath`.
- **Verification:**
  - `<rect x="10" y="10" width="120" height="80" rx="30" ry="10"/>` converts cleanly in Reshape mode with horizontal radius `30` and vertical radius `10` (not `30×30`).
  - `<text font-weight="bold">` renders bold in Paint Canvas and preserves `font-weight="bold"` on edit/export.

---

### 4.5 Paint RTL Mirroring (`rw_i18n::is_rtl()`)

- **Current buggy behavior:**
  - `crates/rw-paint/src/toolbar.rs` and `crates/rw-paint/src/canvas.rs` have **0 calls** to `rw_i18n::is_rtl()`. In RTL locales (`ar`, `he`, `fa`, `ckb`), the entire Paint editor stays LTR instead of mirroring per `paint-editor.css`, `fixed-tools.css`, and `mode-tools.css`.
- **Reference TurboWarp behavior (`paint-editor.css:36-122,185-191`, `fixed-tools.css:14-91,126-135`):**
  - **Row 1 (Fixed tools):** Flows right-to-left: Costume label + Name input on right -> Undo/Redo group (icons horizontally flipped via `scaleX(-1)`, `fixed-tools.css:89-91`!) -> Group/Ungroup -> Forward/Backward -> Front/Back on left; dashed dividers on the left of each group (`border-left`, `padding-left`).
  - **Row 2 (Options):** Flows right-to-left: Fill + Outline + Width on right -> Mode tools (Copy/Paste/Delete/Flip, Font dropdown, Brush size, etc.) flowing leftward.
  - **Tool rail (`modes`):** Placed on the **right** side of the canvas (`paint-editor.css:80-92`); 2-column order mirrors column 0 to the right, column 1 to the left; canvas occupies the left side.
  - **Bottom bar (`canvas_controls` + addon buttons):** Convert to Bitmap/Vector button sits on the **right** (`controls.right()`), while Zoom (`-`, `=`, `+`), Theme moon, `onion-skinning`, and `paint-snap` sit on the **left** (`controls.left()`)!
  - **Button groups (`group()`):** First-of-type gets right-side rounded corners (`CornerRadius { ne: 4, se: 4, nw: 0, sw: 0 }`) and right border; last-of-type gets left-side rounded corners (`fixed-tools.css:56-65`).
  - **Color picker & Font dropdown:** Label/caret/menu-item icon positions mirror horizontally (`fixed-tools.css:132-135`).
- **Proposed fix:**
  - Introduce a tiny layout helper `RtlCursor { row: Rect, x: f32, rtl: bool }` in `crates/rw-paint/src/toolbar.rs`:
    - `place(width) -> Rect`: in LTR returns `[x, x+width]` and advances `x += width`; in RTL returns `[x-width, x]` and retreats `x -= width`.
    - `gap(px)`: advances/retreats `x` by `px`.
  - Apply `RtlCursor` in `fixed()`, `options()`, `modes()`, `canvas_controls()`, `group()`, `color_indicator()`, `font_dropdown()`, and `color_picker()`.
  - Flip Undo/Redo icon UV horizontally (`uv = Rect::from_min_max(pos2(1.0, 0.0), pos2(0.0, 1.0))`) in RTL (`fixed-tools.css:89-91`).
  - Mirror `canvas_rect` vs `modes` rail in `toolbar::show` (`toolbar.rs:120-144`).
- **Verification:**
  - Switch locale to Arabic (`ar`): Tool rail appears on the right, Convert to Bitmap on bottom-right, Zoom/Theme/Snap on bottom-left, Costume name input on top-right, Undo/Redo arrows flipped, zero overlapping rects.

---

### 4.6 Font Dropdown Clipping / Ellipsizing & Custom / CJK Typeface Preview

- **Current buggy behavior (`crates/rw-paint/src/toolbar.rs:650-669, 1899-1921`, verified in `977a1b64` P1-3):**
  1. **Long custom font names overflow the 136px popup (`toolbar.rs:1899-1921`):**
     `font_menu_row` allocates `vec2(136.0, 36.0)` and paints `title` at `pos2(rect.left() + 12.0, rect.center().y)` via `text::paint_aligned(ui.painter(), ...)` with **no clip rect** and **no width truncation**. Long font names like `"CustomKnewaveWOFF"` spill past the right border of the dropdown popup! (Same issue on the closed font dropdown trigger button at `toolbar.rs:1875-1896`, where long selected font names can collide with the dropdown caret!)
  2. **CJK & custom project fonts previewed in generic UI font (`toolbar.rs:650-669`):**
     Lines `652` and `662` pass `TextStyle::gui(16.0)` for every entry in `crate::fonts::CJK_FAMILIES` and `editor.project_fonts.options`, instead of rendering each font row (and the closed dropdown trigger label) in that font's own typeface!
- **Reference TurboWarp behavior (`reference/scratch-paint/src/components/font-dropdown/font-dropdown.css` + `font-dropdown.jsx`):**
  - Each font menu item has `overflow: hidden; text-overflow: ellipsis; white-space: nowrap;` inside the dropdown width (and button label leaves `26px` clear on the caret side so text never touches the caret).
  - Each font item sets `style={{ fontFamily: font }}` so Scratch fonts, CJK fonts (`Noto Sans JP`, `Noto Sans SC`, `Noto Sans KR`, etc.), system fonts, and custom uploaded `.ttf`/`.otf`/`.woff`/`.woff2` fonts all preview in their own actual typeface!
- **Proposed fix:**
  1. **Ellipsize + clip `font_menu_row` (`toolbar.rs:1899-1921`) and closed dropdown button (`toolbar.rs:1875-1896`):**
     - Define available text width `max_w = rect.width() - 24.0` (`112.0px` in `136px` row; and `rect.width() - 34.0` in the closed trigger button to keep clear of the right/RTL-left caret).
     - Truncate `title` with `"…"` using `text::measure(ui.ctx(), candidate, style).x <= max_w` (binary search on char boundary) AND paint with `ui.painter().with_clip_rect(text_clip_rect)` so glyphs with wide overhang/italics NEVER bleed past the popup border!
     - Attach `.on_hover_text(title)` when truncated so the full name is readable on hover.
  2. **Render CJK & custom fonts in their own typeface (`crates/rw-theme/src/text.rs`, `text/web.rs`, `crates/rw-paint/src/toolbar.rs:650-669`):**
     - Extend `rw_theme::text::Font` with a dynamic family variant `Font::Custom(Arc<str>)` (or `TextStyle::custom_family(family, size)`), handled in `rw-theme/src/text/web.rs` by passing the CSS family string directly to Canvas2D `ctx.set_font(...)` (which automatically uses both system/CJK fonts and the `document.fonts` `FontFace` entries registered in §1.4 & §4.1!).
     - Pass `TextStyle::custom_family(family, 16.0)` in `toolbar.rs:650-669` for both `CJK_FAMILIES` and `editor.project_fonts.options` (and in the closed trigger button when a CJK/custom font is active)!
- **Verification:**
  - Add a custom `.woff` font named `"CustomKnewaveWOFF"` -> open Font dropdown -> label clips cleanly with `"…"` inside the 136px border (zero right-edge spillover!) and renders visibly in the Knewave typeface; CJK rows render in their respective CJK typefaces.

---

## 5. P1/P2 — Paint Addons & Tab-Switch Lifecycle

### 5.1 `paint-snap` Addon (UI + Popover + Move/Scale Snapping + Red Guides)

- **Current buggy behavior:**
  - Completely unimplemented (`0` references in `crates/rw-addons` and `crates/rw-paint`).
  - Fails **`b7_paint_addons_and_bitmap_nearest` Part A** (`verify_batches.mjs:3608-3650`), which scans `x: 452..612, y: 642..676` on the bottom Paint bar for the magnet control (`>= 35` non-white pixels).
- **Reference TurboWarp behavior (`reference/scratch-gui/src/addons/addons/paint-snap/{_manifest_entry.js,state.js,ui.js,genSnapPoints.js,updateSelectTool.js,updateScaleTool.js}`):**
  - **Manifest defaults (`_manifest_entry.js` + `state.js`):**
    - `enable-default: true`, `guide-color: "#ff0000"`, `threshold: 10` (range `4..50`),
    - `snapTo`: `pageEdges: true`, `pageCenter: true`, `pageAxes: true`, `pageCorners: false`, `objectEdges: true`, `objectCenters: true`, `objectMidlines: true`, `objectCorners: false`,
    - `snapFrom`: `boxCenter: true`, `boxCorners: false`, `boxEdgeMids: false`.
  - **Bottom bar UI (`ui.js`):**
    - Placed in the bottom Paint bar next to `onion-skinning` / theme moon button (specifically in `toolbar.rs:135-142`, right-aligned to the left of `theme_button` and `onion-skinning` — when `onion-skinning` is disabled and `paint-snap` is enabled, its 2-button group `[Magnet Toggle | Settings Gear]` (`64×32px`) sits directly left of the theme moon button `x ≈ 550..614, y ≈ 644..676`, squarely inside the batch7 verify scan rect `x:452..612, y:642..676`!).
    - Icons: copy `snap.svg` and `settings.svg` (or `snapOn`/`snapOff`) from `reference/scratch-gui/src/addons/addons/paint-snap/icons/` into `crates/rw-addons/assets/paint/`.
    - Toggle button fills with `theme.looks_secondary` (white icon) when `snap_on == true`.
    - Settings button opens an `egui::Popup` above the bar with: Threshold slider/DragValue (`4..=50`), `"Snap to"` checkboxes (8 toggles), and `"Snap from"` checkboxes (3 toggles).
  - **Move snapping (`updateSelectTool.js:133-262`):**
    - Active when `snap_on && !modifiers.shift && mode != Mode::Reshape`.
    - `scaled_threshold = threshold / zoom`.
    - Generates `from_points` on the dragged selection's bounds (`boxCenter`, `boxCorners`, `boxEdgeMids`) and `to_targets` from artboard (`pageCenter`, `pageAxes`, `pageEdges`, `pageCorners`) + every unselected sibling item's bounds (`objectCenters`, `objectMidlines`, `objectEdges`, `objectCorners`).
    - Priority tie-breaking (`updateSelectTool.js:167`): `point > itemSideVert > itemSideHoriz > xcoord > ycoord`, then smallest Euclidean distance within `scaled_threshold`.
    - Snaps selection position by `snap_vector = target - orig_from_point` and stores active `SnapGuide` (point circle `r = 4px` with shadow `r = 5.5px`, or full-height/full-width `1px` guide line in `guide_color`, plus optional hover outline on matched sibling item).
  - **Scale snapping (`updateScaleTool.js:254-500`):**
    - Active when `snap_on && mode == Mode::Select` during handle scale drag.
    - Snaps dragged edge/corner X/Y to artboard & sibling edges/centers/axes and matching widths/heights within `scaled_threshold`, rendering `1px` `guide_color` axis lines and matching-dimension bracket guides.
- **Proposed fix:**
  1. Copy `snap.svg` (and reuse `settings.svg`) into `crates/rw-addons/assets/paint/`.
  2. Add `PaintSnapSettings` + `SnapGuide` structs and `show_snap_controls(&mut self, ui, settings, theme)` + `snap_state(&mut self, settings)` to `crates/rw-addons/src/paint.rs`.
  3. In `crates/rw-paint/src/toolbar.rs:135-143`: render `show_snap_controls` to the left of `onion-skinning` (or left of `theme_button` when onion-skinning is off), using exact `31.2×31.2` button group styling so its rect lands cleanly at `x ≈ 546..610, y ≈ 644..676`!
  4. In `crates/rw-paint/src/editor.rs`:
     - Store `snap_guides: Vec<SnapGuide>` on `Editor` (cleared on mouseup / cancel / `hide()`).
     - In `GestureKind::Move` and `GestureKind::Scale` (`editor.rs:1440-1560`), when `paint-snap` is enabled and `snap_on`, compute snapped `delta` / `(sx, sy)` and populate `self.snap_guides`.
  5. In `crates/rw-paint/src/canvas.rs`: render `editor.snap_guides` above selection box using `guide_color` (`#ff0000` default, `1.0px` stroke width in screen coords, circle dot `r = 4.0px`).
- **Verification:**
  - Passes **`b7_paint_addons_and_bitmap_nearest` Part A** (`scanRegion(452, 642, 160, 34)` >= 35 non-white pixels).
  - Drag a shape near artboard center `(480, 360)` -> snaps cleanly to center and draws red guide dot/line; hold `Shift` -> snapping disabled.

---

### 5.2 `paint-skew` in Bitmap Mode

- **Current buggy behavior (`crates/rw-paint/src/editor.rs:1808-1817`, verified in `verify_batches.mjs:3688-3765`):**
  ```rust
  fn skew(&self, bounds: Rect, x: i8, y: i8, delta: Vec2, modifiers: egui::Modifiers) -> Option<Affine> {
      if self.document.is_bitmap() || x != 0 && y != 0 || !(modifiers.ctrl || modifiers.mac_cmd) {
          return None;
      }
  ```
  Line `1809` explicitly blocks `self.document.is_bitmap()`, even though `FloatingBitmap::transform` (`editor.rs:64-100`) is ALREADY an arbitrary `kurbo::Affine` and `Bitmap::place` (`bitmap.rs:140-176`) ALREADY supports arbitrary invertible `Affine` transforms (including shear)!
- **Reference TurboWarp behavior (`reference/scratch-gui/src/addons/addons/paint-skew/userscript.js`):**
  - Works identically in BOTH Vector and Bitmap modes: holding `Ctrl` / `Cmd` while dragging any of the 4 edge-middle handles (`top`, `bottom`, `left`, `right`) skews the selection along the handle's tangent axis (around the opposite edge by default, or around bounds center when `Alt` is also held).
- **Proposed fix:**
  1. In `crates/rw-paint/src/editor.rs:1809`: remove `self.document.is_bitmap() ||`!
  2. Verify `GestureKind::Scale` (`editor.rs:1485-1530`) in Bitmap mode:
     - On drag start on an edge handle (`x == 0 || y == 0`), if `self.floating.is_none()`, lift `Selection::Bitmap(rect)` into `FloatingBitmap` BEFORE applying the skew `Affine` (just like `transform()` at `editor.rs:1122-1131` does!), and on each move set `floating.transform = skew_affine * initial_floating_transform` and re-compose onto `bitmap` from `floating.base`!
     - Confirm `Bitmap::place` (`bitmap.rs:140-176`) maps all 4 sheared corners to compute the expanded destination bounding box so sheared pixels are NEVER clipped by the original un-sheared rect! (Verify `bitmap.rs:146-152` transforms all 4 corners `(0,0), (w,0), (0,h), (w,h)` — yes, `corners.map(|p| transform * p)`!)
  3. Also ensure cursor feedback in `canvas.rs` shows skew/resize cursor when `Ctrl`/`Cmd` is held over edge handles in Bitmap mode too.
- **Verification:**
  - Passes **`b7_paint_addons_and_bitmap_nearest` Part C**: Convert to Bitmap -> `Cmd+A` -> hold `Control`/`Meta` + drag top-middle handle horizontally `+50px` -> `|afterSkew.signedDelta - beforeSkew.signedDelta| >= 8` px (actually `~25px` shear!).

---

### 5.3 `bitmap-copy`, `onion-skinning`, and `default-costume-editor-color` Polish

1. **`bitmap-copy` (`crates/rw-paint/src/editor.rs:964-968`, `crates/rw-addons/src/platform.rs:406-451`):**
   - **Current gap:** Because `Action::Copy` blocked no-selection (Section 3.9), copying a bitmap costume with no selection never invoked `settings.copy_selected_bitmap(&png)`. Also, in `Action::Copy` when `self.floating` is a `FloatingKind::Shape` or `FloatingKind::Text` (Section 1.9), ensure `floating.render_pixels()` is copied and encoded to PNG for `navigator.clipboard.write`.
   - **Fix:** Wire `bitmap-copy` into both selected-region copy and no-selection full-costume copy; handle `FloatingBitmap` pixel/shape/text uniformly.

2. **`onion-skinning` (`crates/rw-paint/src/onion.rs:131-133`, `crates/rw-addons/src/paint.rs:55-190`, `toolbar.rs:137-142`):**
   - **Current gaps:**
     - `onion.rs:131` calls `vector.tree()` instead of `vector.tree_with_fonts(&project_fonts)` -> onion layers miss custom fonts and lack the Section 1.1 depth guard!
     - `rw-addons/src/paint.rs:64-66` initializes `self.onion` once via `get_or_insert_with` and NEVER syncs if the user changes `onion-skinning` settings (`default`, `previous`, `next`, `opacity`, `opacityStep`, `layering`, `mode`, `beforeTint`, `afterTint`) in the Addon Settings modal!
     - `rw-addons/src/paint.rs:80-140` uses hardcoded English strings instead of `rw_i18n::t` (`onion-skinning/toggle`, `onion-skinning/settings`, `onion-skinning/previous`, `onion-skinning/next`, `onion-skinning/opacity`, `onion-skinning/opacityStep`, `onion-skinning/mode`, etc.).
     - `toolbar.rs:137-142` positions onion controls cleanly alongside `paint-snap` (Section 5.1) and respects RTL (Section 4.5).
   - **Fix:** Pass `&self.project_fonts` into `onions.update(...)` -> `tree_with_fonts`; track a settings revision/snapshot in `PaintAddons` so changes in Addon Settings re-sync `OnionSettings`; localize all labels; coordinate bottom-bar layout with `paint-snap` (stacking leftward from `theme_button` in LTR, rightward in RTL).

3. **`default-costume-editor-color` (`crates/rw-paint/src/editor.rs:431-441`, `crates/rw-addons/src/paint.rs:240-275`):**
   - **Current gaps:**
     - `editor.rs:433-435` resets `fill`/`stroke`/`stroke_width` on costume switch when `!persist_last_colors`, which is great, EXCEPT:
       - If the addon setting has `stroke_width == 0` or transparent color (`alpha == 0`), `Paint::solid(Some(defaults.fill))` wraps transparent `Color32::TRANSPARENT` in `Some(...)` instead of `None` (`Paint::solid(None)` is no-fill/no-stroke!).
       - On switching to a costume with an existing selection cleared, ensure `refresh_styles()` does not immediately clobber `defaults` when `selection.is_empty()`.
   - **Fix:** Convert `defaults.fill` / `defaults.stroke` with `(c.a() > 0).then_some(c)` into `Paint::solid(...)`, and clamp `stroke_width` to `0.0..=100.0`.

---

### 5.4 `rw_paint::Editor::hide()` on Tab Switch

- **Current buggy behavior (`crates/rw-app/src/lib.rs:580-666`):**
  - When `state.tab` switches away from `EditorTab::Costumes` (to `Code` or `Sounds`), `rw-app` simply stops calling `self.paint.show(...)`.
  - Any in-flight `gesture`, active `text` entry, active `eyedropper`, open `font_preview`, open `color_preview`, uncommitted `floating` shape/text, or pending `dirty = true` export is **left dangling** — edits can be lost or stale state (like active eyedropper or font preview) fires when returning to Costumes later!
- **Proposed fix:**
  1. Add `pub fn hide(&mut self, runtime: &mut dyn Runtime)` to `rw_paint::Editor` (`crates/rw-paint/src/editor.rs`):
     - `self.cancel_font_preview();`
     - `self.commit_style();` (flush any open HSB preview)
     - `self.commit_text();` (commit any typed text instead of dropping it)
     - `self.commit_floating();` (commit any floating bitmap text/rect/oval)
     - `self.gesture = None;`
     - `self.eyedropper = None;`
     - `self.snap_guides.clear();`
     - `self.flush(runtime);` (immediately send pending `updateSvg`/`updateBitmap` to VM!)
  2. In `crates/rw-app/src/lib.rs`: track `last_tab: EditorTab` on `App` (or detect `prev_tab == EditorTab::Costumes && state.tab != EditorTab::Costumes`) and call `self.paint.hide(&mut *self.runtime)` immediately on leaving the Costumes tab!
- **Verification:**
  - Start typing text in Costumes tab -> immediately click Code tab -> switch back to Costumes tab (or inspect Stage/VM) -> text is cleanly committed to the costume, eyedropper/font_preview/gesture are inactive.

---

## 6. File Change Map & Recommended Implementation Order

| Order | File | Scope (Sections) |
|---|---|---|
| 1 | `crates/rw-paint/Cargo.toml` | Add `woff2-patched`, `flate2` (4.1) |
| 2 | `crates/rw-paint/src/vector.rs` | `MAX_SVG_DEPTH=128` (1.1), XML `font-family` attr (1.2), scaled `viewBox`/units/double-`<g>`/`viewBox` export (1.10), `EndpointHit` snap & `merge_brush` (1.11, 3.12), `item_intersects_marquee` (1.13), bounds-checked `group`/`is_group`/`copy`/`order`/`set_outline_width` (1.14), `prune_unused_resources` (2.1), `ungroup` merge parent `style` (3.1), `evenodd` + hole fill & `InheritedStyle` in `fill_at` (3.2, 3.19), open stroke split (3.3), `geometry_bounds` vs `visual_bounds` + `Item::apply_transform` path baking (3.14), SVG 1.1 `fill-opacity`/`stroke-opacity`/`stop-opacity` (3.16), `<rect rx!=ry>` (4.4), `NodePath` subselect (1.6), `crisp` option (3.6) |
| 3 | `crates/rw-paint/src/geometry.rs` | Closed-path anchor 0 & `subpath_range`, cyclic `set_curved`, `Pointed` preserve neighbor handles, `reverse_path`/`join_open_paths`, `path_intersects_rect`, RDP brush simplification + `linesweeper` self-crossing union & `union`, `contains_with_rule`, `split_subpaths`, `split_open_path_by_polygon` (1.6, 1.11, 1.13, 3.2, 3.3, 3.12) |
| 4 | `crates/rw-paint/src/bitmap.rs` | Empty-`points` guard in `brush` (1.14), sizes `4`/`5` square stamps, stroke coverage mask, incremental segment stamp + dirty rect, radial gradient click center + circular radius, outlined rect brush-stamped rounded corners, empty bitmap `rotCenter [0,0]`, whole-artboard `flip_canvas` (2.3, 2.4, 3.4, 3.5, 3.7, 3.8, 3.9) |
| 5 | `crates/rw-paint/src/fonts.rs` + `src/text_raster.rs` (new) | WOFF2/WOFF1 decompression, `document.fonts` registration, Canvas2D `<text>` rasterization + CJK/Arabic/bold/system fonts (1.4, 4.1, 4.4) |
| 6 | `crates/rw-addons/src/paint.rs` + `assets/paint/snap.svg` | `paint-snap` settings/UI/snap math, `onion-skinning` settings sync & i18n, `default-costume-editor-color` transparent fix (5.1, 5.3) |
| 7 | `crates/rw-paint/src/onion.rs` | `tree_with_fonts` + depth-safe error skip (1.1, 5.3) |
| 8 | `crates/rw-paint/src/editor.rs` | `FontPreview` fix + `reset_document` clear (1.3), `pick-colors-from-stage` click + loupe state (1.5), multi-anchor + `<g>` subselect (1.6), cross-mode Copy/Paste (1.7), floating Bitmap Text/Rect/Oval (1.9), Line polyline joining/closing & no Line auto-select/`fill` wipe (1.11, 1.12), partial-intersection marquee (1.13), clear transient state on `CostumeAsset` replace & re-check `can()` after `commit_text()` (1.14), HSB `preview_style`/`commit_style` (2.1), incremental brush (2.4), `merge_brush` (3.12), `validate_color_state()` on mode switch incl. Text (3.13, 3.18), `has_text_selection()` (3.18), Outline No-Fill `stroke_width` 0↔1 sync & `Escape` popover guard (3.19), transform baking + geometry bounds (3.14), `miter`/`butt` Rect stroke defaults (3.15), `crispEdges` convert (3.6), Copy/Delete/Flip no-selection (3.9), cascading `paste_offset` + `disable-paste-offset` (3.10), Bitmap `Cmd+A` (3.11), `paint-snap` integration (5.1), `paint-skew` bitmap unlock (5.2), `bitmap-copy` no-selection (5.3), `Editor::hide()` (5.4) |
| 9 | `crates/rw-paint/src/canvas.rs` | Stage eyedropper click & loupe overlay (1.5), Reshape multi-anchor/double-click guard (1.6), Line endpoint hover snap ring (1.11), Bitmap `TextureOptions::NEAREST` (1.8), GPU tiled checkerboard + overscan vector pan cache (2.2), `set_partial` texture reuse (2.3), live vector brush/eraser overlay (2.4), active `BoundingBoxTool` handle/move interaction in Rect & Oval modes (3.15), Bitmap drag-to-fill `GestureKind::BitFill` (3.17), Text tool `has_text_selection()` guard over selected shapes (3.18), `paint-snap` red guides (5.1), RTL canvas/rail (4.5) |
| 10 | `crates/rw-paint/src/toolbar.rs` + `crates/rw-theme/src/text{,/web}.rs` | Font dropdown keep-text-alive & `"Add more fonts"` (1.3, 4.1), HSB drag preview/commit (2.1), hide gradient row in Bitmap Text picker (3.17), Fill/Outline popover dismiss on outside `any_pressed()` (3.18), vertex-colored `egui::Mesh` gradient swatch (3.19), 9 `paint.mode.*` + `paint.colorPicker.swap` i18n IDs (4.2), `min-width: 524px` + `Convert` `line_height(24.0)` (4.3), Font dropdown 136px clip/ellipsize & `Font::Custom` CJK/custom typeface preview (4.6), `paint-snap` bottom-bar controls (5.1), RTL mirroring (4.5) |
| 11 | `crates/rw-core/src/{lib,modals}.rs`, `crates/rw-gui/src/modals.rs`, `crates/rw-app/src/lib.rs` | `CostumeFont` `system`/`fallback`, `Modal::Fonts` + `tw-fonts-modal` UI (4.1), `Editor::hide()` on tab switch + eyedropper stage-click guard (1.5, 5.4) |
| 12 | `web/host.js`, `web/assets.js` | `stageColorPatch` for Stage loupe (1.5), `addSystemFont`/`addCustomFont`/`deleteFont` raw handlers (4.1), `inlineSvgFonts` with `customFonts` in `thumbnailPngBytes` (4.1) |

---

## 7. Final Checklist Before Sign-Off

- [ ] `cargo test --workspace` passes (including new unit tests for `MAX_SVG_DEPTH=128`, XML `font-family`, scaled `viewBox`/units/double-`<g>`, `Vector::ungroup` style merge, `evenodd` hole fill, open stroke split, `<rect rx!=ry>`, closed-path anchor 0 & cyclic `set_curved`, WOFF1/WOFF2 decoding, Bitmap sizes `4`/`5`, radial circular gradient, empty bitmap `[0,0]`).
- [ ] `cargo build --target wasm32-unknown-unknown -p rw-app --lib` and `cargo clippy --workspace --all-targets` pass cleanly.
- [ ] `node scratch/w3-verify-suite/verify_batches.mjs --suite=batch7` passes **100%** (`b7_paint_viewbox_double_g_and_gradient_undo` + `b7_paint_addons_and_bitmap_nearest`).
- [ ] Performance regression check: `paintCanvasPan40` >= `58 FPS` with `0` texture allocs during pan; 100-point brush strokes `<= 1` texture alloc; HSB 20-step drag = `1` SVG export & `1` Undo.
- [ ] Visual spot checks: CJK/Arabic zero tofu in Vector & Bitmap; Stage eyedropper normal click + loupe; 800% Bitmap `NEAREST` crisp grid; `1024px` `"Flip Vertical"` unclipped; RTL (`ar`) mirrored layout; `tw-fonts-modal` `.woff2`/`.woff` upload visible in Canvas, Stage & Thumbnail.
