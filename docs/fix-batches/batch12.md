# Fix Batch 12 — Implementation Blueprint & Technical Specification

**Scope:** Theme/Color Tokens, Dark Mode, High-Contrast Icons, Hover Cursors, Tooltips, Micro-Animations, Pixel-Exact Chrome Polish, DPR=2 Text Baseline, `pixeltest` Gating & 15-Scenario Pixeldiff Sweep  
**Baseline Verified Against:** `integration` branch HEAD (`084bf07`) in `/Users/dia/.t3/projects/rustwarp`  
**Upstream Source of Truth:** `/Users/dia/.t3/projects/rustwarp/reference/{scratch-gui,scratch-paint,scratch-blocks}`  
**Automated Gate:** `scratch/w3-verify-suite/verify_batches.mjs --suite=batch12` + `tools/pixeldiff` + 15-scenario `w3-pixeldiff-matrix`

---

## 0. Executive Summary & Dependency Order

Batch 12 closes **all 74 static audit items** (`20 P0`, `34 P1`, `20 P2` from `w3-assets-colors-audit/AUDIT_REPORT.md`), **2 typography/grapheme/DOM-reflow findings** (`1 P1`, `1 P2` from `w3-fonts-typography-bidi/`), **all chrome/theme/tab/RTL parity findings** from `w3-menubar-theme-lang-tabs`, `w3-gui-chrome-parity`, `w3-pixeldiff-matrix`, `w3-pixeldiff-hotspots`, and `w3-responsive-hidpi-seams`, and every check in `verify_batches.mjs` (`b12_theme_blue_dark_tooltips_and_cursors`).

### Implementation Wave Order (Minimizes Merge Churn & Keeps Crate Boundaries Clean)
1. **Wave A — `rw-theme` Foundation:** `hsl()` rounding fix (`#4C97FF`), `Theme::apply` global tooltip/popup frame styling, `preferences.rs::apply_document` CSS variable & stage block palette export, DPR=2 `-0.5px` baseline snap fix in `rw-theme/src/text/`, `TextInput` grapheme-cluster cursor/geometry fix (`input.rs`), and Arabic/Hebrew/Emoji script bucketing in `line_metrics` (`text/web.rs`).
2. **Wave B — Web Host Overlays (`web/style.css`, `web/monitors.js`):** Replace hardcoded light/red/purple styles with CSS vars exported by Wave A, add High-Contrast stage monitor palette + missing `data_lists` / `pen` colors, add `[dir="rtl"]` `#question button` placement.
3. **Wave C — `rw-gui` P0/P1/P2 Colors, Dark-Mode Filters, Chrome Polish, Tooltips, Cursors, RTL Icons:** All `ui_white` foreground fixes, Stage Header `tw-recolor` + `Filter::IconGray` (`brightness(1.7)`), single 1px toggle border + `:active`/`:focus`, disabled Stop All 7.5% hover tint, Arabic RTL `"60 FPS"` + `flow_rtl`, Sprite tile drop-shadow, Stage thumbnail inset shadow, Menu Bar `BLACK_15` -> `ui_black_transparent`, Backpack border-box fill, all modal/alert fixes, all cursors/tooltips/RTL icon mirrors.
4. **Wave D — `rw-blocks`, `rw-paint`, `rw-sound`, `rw-addons`:** Wire all 17 HC SVGs (`media_override` + `extension_icon`) & HC black dropdown arrow, toolbox category `PointingHand` & flyout/workspace block `Grab`/`Grabbing` cursors, Dark Mode icon filters across paint/addons/blocks, hardcoded color fixes, remaining cursors & i18n tooltips, paint RTL undo/redo.
5. **Wave E — `rw-app` Integration, Live System Theme Listener & Safe `pixeltest` Gating:** Tab Bar 100% opaque inactive text + `PointingHand`, `SystemPreferenceListener` wiring, micro-animations, Cargo feature gating for `pixeltest` preserving `tools/pixeldiff`.
6. **Wave F — Full Verification & 15-Scenario Pixeldiff Sweep.**

---

## 1. Alignment with `verify_batches.mjs` Batch 12 (`b12_theme_blue_dark_tooltips_and_cursors`)

Every sub-assertion in `scratch/w3-verify-suite/verify_batches.mjs:5157-5335` MUST pass:

| Sub-Check | Exact Assertion in `verify_batches.mjs` | Fixing Section in Blueprint |
|---|---|---|
| `blue.exactBlue` | With `tw:theme = {"gui":"light","accent":"blue"}`, pixel `(1250, 24)` == `rgb(76, 151, 255)` (`#4C97FF`) | §2.1 (`rw-theme/src/theme.rs:469-484`) |
| `darkSpriteText.darkSelectedSpriteTextIsWhite` | With `tw:theme = {"gui":"dark"}`, the selected `Sprite1` accent footer band (`.sprite-info`, located from the accent bbox bottom by `helpers.mjs:measureSelectedTileLabel`) has `lightPx >= 40` (all channels `>= 150`) and `darkPx < 15` | §4.1 (`P0-08`, `selector_item.rs` `label_background`) |
| `darkMonitorMenu.monitorMenuIsDark` | In Dark mode, right-clicking a stage `.monitor` opens `.monitor-menu` with `getComputedStyle(menu).backgroundColor` having `r,g,b < 90` | §2.2 (`P0-18`) + §3.1 (`P0-19`) |
| `cursors.tabCursor` | Hovering Costumes tab `(125, 72)` -> `getComputedStyle(#rustwarp-canvas).cursor === 'pointer'` | §8.1 (`P1-18`, `rw-app/src/lib.rs:1423-1427`) |
| `cursors.categoryCursor` | Hovering Looks toolbox category `(30, 160)` -> `cursor === 'pointer'` | §6.2 (`rw-blocks/src/widgets.rs:570`) |
| `cursors.flyoutBlockCursor` | Hovering `"move 10 steps"` flyout block `(145, 145)` -> `cursor === 'grab'` | §6.2 (`rw-blocks/src/input.rs` / `lib.rs:854`) |

> **Critical Audit Finding:** `w3-assets-colors-audit` logged `rw-blocks/src/lib.rs:854` as P2, but `verify_batches.mjs:5280-5285` explicitly gates Batch 12 on BOTH `categoryCursor === 'pointer'` (`rw-blocks/src/widgets.rs:570`) AND `flyoutBlockCursor === 'grab'` (`rw-blocks/src/input.rs`). Both are elevated to mandatory Batch 12 P0/P1 implementation items in §6.2.

---

## 2. `rw-theme` — Tokens, HSL Rounding, Web Bridge, Tooltip Frame & DPR=2 Text Baseline

### 2.1 Exact CSS Color 4 / Chromium `hsl()` Rounding (`#4C97FF`)
- **File:** `crates/rw-theme/src/theme.rs:201, 215, 469-484`
- **Bug:** `hsl(215.0, 100, 65, 1.0)` computes `R = 0.3 * 255.0 = 76.5`. Rust's `(76.5_f64).round()` rounds half-away-from-zero to `77` (`#4D97FF`), whereas Chromium's CSS `hsla(215, 100%, 65%, 1)` renders `rgb(76, 151, 255)` (`#4C97FF`, matching the upstream comment `/* #4C97FF */` in `reference/scratch-gui/src/lib/themes/gui/light.js:24` and `accent/blue.js:2`). This causes **86.83% exact pixel diff** on `menu_bar` and **10.38% exact diff** full-viewport in `light-blue`.
- **Exact Fix (`crates/rw-theme/src/theme.rs:469-484`):**
  1. Verify why Chromium yields `76`: Blink's `Color::FromHSLA` converts HSL -> float `[0,1]` in `f32`, where `0.3_f32 * 255.0_f32` or `static_cast<int>(clamp(v) * 255.0f + 0.5f)` / `round_ties_even` (`76.5 -> 76` IEEE half-to-even!) yields `76`!
  2. Replace `(value * 255.0).round() as u8` at `theme.rs:476` with `(value * 255.0).round_ties_even() as u8` (and check all `hsl(...)` call sites in `theme.rs:158-283` via unit test):
     - `hsl(215.0, 100, 65, 1.0)` -> `R = 76.5 -> 76`, `G = 150.875 -> 151`, `B = 255.0 -> 255` = **`#4C97FF` = `(76, 151, 255)`**!
     - `hsl(260.0, 60, 60, 1.0)` -> `(133, 92, 214)` (`#855CD6`, unchanged).
     - `hsl(215.0, 100, 95, 1.0)` -> `(229.5 -> 230? WAIT: check!)` — **CRITICAL CHECK**:
       - `light = 0.95, sat = 1.0 -> a = 0.05`. For `R`: `0.95 - 0.05 = 0.90`. `0.90 * 255.0 = 229.5`.
       - In `light.js`, `$ui-primary` is `hsla(215, 100%, 95%, 1) /* #E5F0FF */` -> `0xE5 = 229`! Wait: `229.5.round_ties_even() = 230 (0xE6)` whereas Chromium `#E5F0FF` is `229`!
       - Check `229.5` vs `76.5`: BOTH `76.5 -> 76` AND `229.5 -> 229` are **floor/truncation or `(v * 255.0 - eps).round()`** OR `f32` arithmetic where `light = 0.65_f32, a = 0.35_f32`, `0.65_f32 - 0.35_f32 = 0.29999998_f32`, `0.29999998_f32 * 255.0_f32 = 76.499992_f32 -> .round() = 76`! AND for `0.95_f32 - 0.05_f32 = 0.899999976_f32`, `* 255.0_f32 = 229.49998_f32 -> .round() = 229` (`#E5F0FF`)!
  3. **Exact Blink-matching formula (`theme.rs:469-484`):** Use `f32` (matching Blink's `float` HSL conversion) or explicit `hex(0x4C97FF)` / `f32` `hsl()` + unit test asserting:
     - `Theme::new(Mode::Light, Accent::Blue, BlockTheme::Three).looks_secondary == Color32::from_rgb(76, 151, 255)` (`#4C97FF`)
     - `Theme::new(Mode::Light, Accent::Blue, BlockTheme::Three).motion_primary == Color32::from_rgb(76, 151, 255)` (`#4C97FF`)
     - `Theme::new(Mode::Light, Accent::Red, BlockTheme::Three).ui_primary == Color32::from_rgb(0xE5, 0xF0, 0xFF)` (`#E5F0FF`)
     - `Theme::new(Mode::Light, Accent::Purple, BlockTheme::Three).looks_secondary == Color32::from_rgb(0x85, 0x5C, 0xD6)` (`#855CD6`)
     - Note: Also check `looks_transparent` / `looks_light_transparent` / `motion_primary_transparent` in `Accent::Blue` (`theme.rs:206, 220, 225`) — switching `hsl()` to `f32` (with `(value * 255.0_f32).round() as u8`) fixes all `Accent::Blue` derived tokens simultaneously (`#4C97FF` at 90%, 35%, 15%) AND preserves `#E5F0FF` (`229, 240, 255`).

### 2.2 Export Theme CSS Custom Properties & Stage Block Palette to DOM (`P0-18`)
- **File:** `crates/rw-theme/src/preferences.rs:222-251` (`apply_document(theme: &Theme)`)
- **Bug:** Only sets `root.style().set_property("color-scheme", scheme)` and `meta[name=theme-color]`. Never writes CSS custom properties for `web/style.css` or stage block colors for `web/monitors.js`.
- **Exact Fix:** In `apply_document(theme: &Theme)`, format every color as CSS `#rrggbb` or `rgba(r, g, b, a)` helper `css_color(c: Color32) -> String` and write to `root.style()` (`document.documentElement.style`):
  - `--ui-primary`: `theme.ui_primary` (`#e5f0ff` / `#111111`)
  - `--ui-secondary`: `theme.ui_secondary` (`#e9f1fc` / `#1e1e1e`)
  - `--ui-tertiary`: `theme.ui_tertiary` (`#d9e3f2` / `#2e2e2e`)
  - `--ui-white`: `theme.ui_white` (`#ffffff` / `#111111`)
  - `--ui-modal-background`: `theme.ui_modal_background` (`#ffffff` / `#111111`)
  - `--ui-modal-foreground`: `theme.ui_modal_foreground` (`#575e75` / `#eeeeee`)
  - `--ui-modal-header-background`: `theme.ui_modal_header_background` (accent / `#333333`)
  - `--ui-modal-header-foreground`: `theme.ui_modal_header_foreground` (`#ffffff`)
  - `--ui-modal-overlay`: `theme.ui_modal_overlay` (`rgba(255,76,76,0.9)` / `rgba(51,51,51,0.67)`)
  - `--ui-black-transparent`: `theme.ui_black_transparent` (`rgba(0,0,0,0.15)` / `rgba(255,255,255,0.15)`)
  - `--text-primary`: `theme.text_primary` (`#575e75` / `#eeeeee`)
  - `--input-background`: `theme.input_background` (`#ffffff` / `#1e1e1e`)
  - `--popover-background`: `theme.popover_background` (`#ffffff` / `#1e1e1e`)
  - `--shadow`: `theme.shadow` (`rgba(0,0,0,0.15)`)
  - `--looks-secondary`: `theme.looks_secondary` (active accent)
  - `--looks-transparent`: `theme.looks_transparent` (active accent 35%)
  - `--looks-light-transparent`: `theme.looks_light_transparent` (active accent 15%)
  - **Stage Block Palette variables** from `let stage = theme.stage_block_palette();` (`crates/rw-theme/src/blocks.rs:547-552`):
    - `--stage-block-text`: `stage.text` (`#ffffff` in Three/Dark, `#000000` in HighContrast)
    - `--stage-block-motion`: `stage.motion.primary` (`#4c97ff` / HC `#80b5ff`)
    - `--stage-block-looks`: `stage.looks.primary` (`#9966ff` / HC `#ccb3ff`)
    - `--stage-block-sounds`: `stage.sounds.primary` (`#cf63cf` / HC `#e19de1`)
    - `--stage-block-control`: `stage.control.primary` (`#ffab19` / HC `#ffbe4c`)
    - `--stage-block-event`: `stage.event.primary` (`#ffbf00` / HC `#ffd966`)
    - `--stage-block-sensing`: `stage.sensing.primary` (`#5cb1d6` / HC `#85c4e0`)
    - `--stage-block-pen`: `stage.pen.primary` (`#0fbd8c` / HC `#13ecaf`)
    - `--stage-block-operators`: `stage.operators.primary` (`#59c059` / HC `#7ece7e`)
    - `--stage-block-data`: `stage.data.primary` (`#ff8c1a` / HC `#ffa54c`)
    - `--stage-block-data-lists`: `stage.data_lists.primary` (`#ff661a` / HC `#ff9966`)
    - `--stage-block-more`: `stage.more.primary` (`#ff6680` / HC `#ff99aa`)
  - Also set `root.set_attribute("data-theme-mode", scheme)` and `root.set_attribute("data-blocks-theme", ...)` for clean CSS/diagnostic inspection.
  - Also sync `document.documentElement.dir = if rw_i18n::is_rtl() { "rtl" } else { "ltr" }` whenever locale changes (verify `web/host.js` or `rw-app/src/lib.rs` sets `dir` on `documentElement` so `[dir="rtl"] #question button` activates!).

### 2.3 Global egui 0.37 Tooltip & Popup Frame Styling
- **File:** `crates/rw-theme/src/style.rs:85-101`
- **Bug:** Lines 85-92 set `visuals.window_corner_radius = CornerRadius::ZERO`, `visuals.window_stroke = Stroke::NONE`, `visuals.menu_corner_radius = CornerRadius::ZERO`, `visuals.popup_shadow = Shadow::NONE`. Because egui 0.37's `.on_hover_text(...)` uses `Frame::popup(style)` (verified in `egui-0.37.0/src/containers/frame.rs:214-221`), every native tooltip currently draws with **zero border, zero shadow, zero corner radius, and `#111111` modal background instead of `#1E1E1E` popover surface**.
- **Exact Fix (`crates/rw-theme/src/style.rs:85-101`):**
  - Keep `window_corner_radius = CornerRadius::ZERO` / `window_shadow = Shadow::NONE` ONLY if other raw `egui::Window` usages rely on it — wait: check `style.spacing.tooltip_width` and `Frame::popup`:
    - `visuals.window_fill = self.popover_background;` (`#FFFFFF` in Light, `#1E1E1E` in Dark — matches modal background in Light and popover surface in Dark; custom modals paint their own `Frame::NONE.fill(pal.ui_modal_background)` so they are unaffected).
    - `visuals.window_stroke = Stroke::new(1.0, self.ui_black_transparent);`
    - `visuals.menu_corner_radius = CornerRadius::same(4);`
    - `visuals.popup_shadow = Shadow { offset: [0, 2], blur: 6, spread: 0, color: self.shadow };`
    - `style.spacing.menu_margin = egui::Margin::symmetric(8, 4);`
    - `style.interaction.tooltip_delay = 0.4;` (matches native browser `title` attribute tooltip cadence, preventing intrusive instant flicker while moving across Stage Header buttons).
    - Verify in `rw-app/src/pixel_test.rs:304-308`: `pixeltest` captures do not hover controls unless requested, and custom egui `Window`s in `rw-addons/src/stage.rs` (Debugger/Gamepad) gain clean 1px themed borders instead of borderless floating rects.

### 2.4 DPR=2 `-0.5px` Vertical Text Baseline Shift Fix
- **Files:** `crates/rw-theme/src/text.rs:406-417` and `crates/rw-theme/src/text/web.rs:228-232, 341-343`
- **Root Cause (Verified Against `w3-pixeldiff-matrix/audit-report.md:85-87`):**
  - For `12px bold Helvetica Neue` in the 48px Menu Bar (`anchor.y = 24.0`), `web::line_metrics` returns `line_height = 15.0px` (odd integer) and `baseline = 12.0px`.
  - `Align2::LEFT_CENTER.anchor_size(pos2(x, 24.0), vec2(w, 15.0)).min.y` produces `16.5`, so `baseline.y = 16.5 + 12.0 = 28.5`.
  - In Chromium Flexbox (`align-items: center`), Blink rounds the child line-box `top` to CSS integer pixels (`floor(16.5 + 0.5) = 17.0`), placing the baseline at `29.0 CSS px` (`58.0` device px at DPR=2; ink at `y=20.00..31.00`).
  - In RustWarp at DPR=1, `pixel_phase(28.5 * 1.0)` rasterizes at `y = 28.5`, which CoreText/Skia snaps to `29` (accidentally matching TW!). At DPR=2, `pixel_phase(28.5 * 2.0)` rasterizes at `57` device px = `28.50 CSS px` (ink at `y=19.50..30.50` — **exactly `-0.5 CSS px` / `-1 device px` too high**), blowing `menu_bar` DPR=2 diff from `1.28%` to `3.30%` and `tabs` from `1.25%` to `1.90%`.
- **Exact Fix:**
  1. In `crates/rw-theme/src/text.rs:414-416` (`paint_aligned`):
     ```rust
     let layout = layout(painter.ctx(), value.as_ref(), style, Overflow::Visible);
     let mut position = align.anchor_size(anchor, layout.size).min;
     if align.y() == egui::Align::Center {
         // Match Blink Flexbox `align-items: center` CSS-pixel rounding (`16.5 -> 17.0`).
         // Avoids a -0.5 CSS px (-1 device px) baseline shift at DPR=2 for odd line heights.
         position.y = position.y.round();
     }
     layout.paint(painter, position, color);
     ```
  2. In `crates/rw-theme/src/text/web.rs:228-232`: Verify `rect.height()` and `baseline` at DPR=2 — if `marker.get_bounding_client_rect().top() - rect.top()` itself contains a `.5` subpixel fraction from DPR=2 `getBoundingClientRect()`, round `baseline` to CSS integer (`(baseline as f32).round()`) only if it matches Chromium's `baseline = 12.0` at DPR=2 (validate with `default-light-red` at BOTH DPR=1 and DPR=2 to ensure DPR=1 stays `<= 1.28%` while DPR=2 `menu_bar` drops from `3.30%` to `<= 1.3%` and `tabs` drops from `1.90%` to `<= 1.2%`).

### 2.5 Helper for `filter_icon_gray` / `filter_icon_black` Color Transforms in `rw-theme`
- **File:** `crates/rw-theme/src/theme.rs` (additive helper methods on `Theme` so `rw-gui`, `rw-paint`, `rw-addons`, `rw-blocks` share one single mathematically exact Rec.709 CSS filter implementation!)
- Add to `impl Theme`:
  - `pub fn apply_filter_icon_gray(&self, color: Color32) -> Color32`:
    - Rec.709 luminance: `let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;`
    - If `self.mode == Mode::Dark`: `l = (l * 1.7).min(255.0);` (matches `grayscale(100%) brightness(1.7)`)
    - Return `Color32::from_rgba_unmultiplied(v, v, v, color.a())`.
  - `pub fn apply_paint_filter_icon_gray(&self, color: Color32) -> Color32`:
    - If `self.mode == Mode::Dark`: multiply `r, g, b` by `1.7` clamped to `255` (matches `brightness(1.7)`).
    - Else: `color`.
  - `pub fn apply_filter_icon_black(&self, color: Color32) -> Color32`:
    - If `self.mode == Mode::Dark`: `Color32::from_rgba_unmultiplied(255 - r, 255 - g, 255 - b, a)` (matches `invert(100%)`).
    - Else: `color`.
  - `pub fn css_grayscale(color: Color32) -> Color32`: pure Rec.709 `grayscale(100%)` without dark brightness (for unselected Code/Costumes/Sounds tabs per `gui.css:139`).

### 2.6 `rw_theme::TextInput` Grapheme-Cluster Geometry & Cursor Snapping (P1 — `w3-fonts-typography-bidi/`)
- **File:** `crates/rw-theme/src/input.rs:352-406` (`set_web_geometry`) & `TextInput` cursor/key handling (`input.rs`)
- **Bug:** `set_web_geometry` (`:388-394`) iterates `line.char_indices().zip(&mut row.glyphs)` by Unicode scalar value rather than extended grapheme clusters (`unicode_segmentation::UnicodeSegmentation::grapheme_indices(true)`). Multi-scalar Emoji ZWJ sequences (e.g. `👨‍👩‍👧‍👦`, 7 scalars) and combining accent sequences (`e\u0301`, 2 scalars) receive intermediate `pos.x` and nonzero per-scalar `advance_width` stops, splitting clusters on pointer click and `ArrowRight` and breaking Bidi `End`+`Backspace` (deleting only the trailing scalar instead of the full cluster).
- **Exact Fix:**
  1. In `set_web_geometry` (`crates/rw-theme/src/input.rs:387-395`), import `unicode_segmentation::UnicodeSegmentation as _` (already a direct dependency of `rw-theme`) and iterate `line.grapheme_indices(true)`:
     - Measure the full cluster advance once: `let cluster_end = width_of(&line[..byte + grapheme.len()]);` and `let cluster_width = (cluster_end - previous).max(0.0);`.
     - For the `grapheme.chars().count()` glyphs corresponding to this cluster in `row.glyphs`:
       - Assign the leading glyph `pos = pos2(previous, baseline)`, `advance_width = cluster_width`, `line_height = line_height`.
       - Assign all trailing scalar glyphs in the same grapheme cluster `pos = pos2(cluster_end, baseline)`, `advance_width = 0.0`, `line_height = line_height` so click hit-testing snaps cleanly to either side of the cluster and never lands inside it.
     - Advance `previous = cluster_end;`.
  2. In `TextInput` cursor/selection/key handling (`crates/rw-theme/src/input.rs`): snap `CCursor` indices (on click, `ArrowLeft`/`ArrowRight`, and `Backspace`/`Delete` including Bidi `End`+`Backspace`) to grapheme-cluster boundaries (`grapheme_indices(true)`) so keyboard navigation steps over an entire ZWJ emoji / combining mark in one press and `Backspace` removes the complete grapheme cluster rather than leaving orphaned ZWJ/combining scalars.
  3. Add unit tests in `rw-theme` covering `👨‍👩‍👧‍👦`, `e\u0301`, and mixed Arabic+Latin Bidi strings for grapheme boundary snapping.

### 2.7 Arabic / Hebrew / Emoji Script Bucketing in `web::line_metrics` (P2 — `w3-fonts-typography-bidi/`)
- **File:** `crates/rw-theme/src/text/web.rs:180-242` (`line_metrics`)
- **Bug:** Lines `188-200` bucket pure ASCII (`"Mg"`) and ASCII+CJK/Japanese (`"Mgあ"`), but fall through to `value` verbatim for Arabic, Hebrew, and Emoji strings. Every unique Arabic/Hebrew/Emoji string misses `LINE_METRICS` and appends, measures (`get_bounding_client_rect`), and removes a hidden `<div>` in `document.body`, triggering repeated synchronous DOM reflows.
- **Exact Fix (`crates/rw-theme/src/text/web.rs:188-201`):**
  - Bucket Arabic, Hebrew, and Emoji script classes identically to CJK (constructing a compact deterministic representative probe key so even mixed-script strings hit a single cached probe instead of reflowing per unique string):
    - Pure ASCII -> `"Mg"`
    - CJK / Japanese (`0x3000..=0x30FF | 0x4E00..=0x9FFF | 0xFF00..=0xFFEF`) -> `"Mgあ"`
    - Arabic (`0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF`) -> `"Mgع"`
    - Hebrew (`0x0590..=0x05FF | 0xFB1D..=0xFB4F`) -> `"Mgא"`
    - Emoji (`0x1F300..=0x1FAFF | 0x2600..=0x27BF | 0xFE0F | 0x200D`) -> `"Mg😀"`
    - For strings combining multiple known script classes (e.g. Arabic + Emoji or CJK + Emoji), build the canonical probe `"Mg"` + each present class marker (`あ`, `ع`, `א`, `😀`) in fixed order; fall back to `value` only if an unclassified non-ASCII script is present.

---

## 3. Web Host Overlays (`web/style.css`, `web/monitors.js`)

### 3.1 `web/style.css` — Theme CSS Variable Consumption & RTL Question Button (`P0-19`)
Replace every hardcoded light/red/purple color at exact lines:
- `web/style.css:6` (`html, body`):
  - `background: #e5f0ff;` -> `background: var(--ui-primary, #e5f0ff);`
- `web/style.css:94` (`.monitor-value`):
  - `color: white;` -> `color: var(--stage-block-text, white);`
- `web/style.css:144-173` (`.monitor-menu`):
  - `:150` `border: 1px solid var(--ui-black-transparent, rgb(0 0 0 / 15%));`
  - `:152` `box-shadow: 0 0 5px 1px var(--shadow, rgb(0 0 0 / 15%));`
  - `:154` `background: var(--ui-white, white);`
  - `:155` `color: var(--text-primary, #575e75);`
  - `:171` `.monitor-menu button:hover { background: var(--looks-secondary, #ff4c4c); color: white; }`
  - `:172` `.monitor-menu button.bordered { border-top: 1px solid var(--ui-black-transparent, rgb(0 0 0 / 15%)); }`
- `web/style.css:174-220` (`.monitor-range` slider range modal):
  - `:183` `background: var(--ui-modal-background, white);`
  - `:185` `color: var(--ui-modal-foreground, #575e75);`
  - `:187` `.monitor-range::backdrop { background: var(--ui-modal-overlay, rgb(255 76 76 / 90%)); }`
  - `:192` `.monitor-range header { background: var(--ui-modal-header-background, #ff4c4c); color: var(--ui-modal-header-foreground, white); }`
  - `:203-206` `.monitor-range input`: add `background: var(--input-background, white);`, change border to `var(--ui-black-transparent, rgb(0 0 0 / 15%))`, change color to `var(--text-primary, #575e75);`
  - `:213` `.monitor-range button`: border `1px solid var(--ui-black-transparent, rgb(0 0 0 / 15%))` (keep `background: white; color: black;` on Cancel button per upstream `slider-prompt.css`).
  - `:220` `.monitor-range button[value=ok] { background: var(--looks-secondary, #ff4c4c); border-color: var(--looks-secondary, #ff4c4c); color: white; }`
- `web/style.css:245-266` (`#question`, `#answer`, `#question button`):
  - `:251` `#answer:focus { outline: 3px solid var(--looks-transparent, rgb(255 77 77 / 35%)); }`
  - `:262` `#question button { background: var(--looks-secondary, #ff4c4c); }`
  - Add `[dir="rtl"]` positioning rules (matching `reference/scratch-gui/src/components/question/question.css:45`):
    ```css
    [dir="rtl"] #answer { padding: 0 0.75rem 0 2rem; }
    [dir="rtl"] #question button { right: auto; left: 1.25rem; }
    ```
- *(Verified non-issues preserved untouched: `.monitor` `#e5f0ff` / `#575e75` at `:67-68` and `#question` `background: white` at `:229` intentionally stay light over the stage per upstream `monitor.css:7` and `question.css:11`.)*

### 3.2 `web/monitors.js` — Theme-Driven Stage Block Colors + `data_lists` + `pen`/Extension (`P0-20`)
- **File:** `web/monitors.js:4-10, 167-168`
- **Bug:** `COLORS` hardcodes Three-theme hex strings, misses `data_lists` (`#ff661a`) and `pen`/extension (`#0fbd8c`), and never reacts when the user switches to High-Contrast Blocks.
- **Exact Fix:** Map category keys directly to CSS custom properties exported by `preferences.rs::apply_document`:
  ```js
  const COLOR_VARS = {
      motion: 'var(--stage-block-motion, #4c97ff)',
      looks: 'var(--stage-block-looks, #9966ff)',
      sound: 'var(--stage-block-sounds, #cf63cf)',
      control: 'var(--stage-block-control, #ffab19)',
      event: 'var(--stage-block-event, #ffbf00)',
      sensing: 'var(--stage-block-sensing, #5cb1d6)',
      operators: 'var(--stage-block-operators, #59c059)',
      data: 'var(--stage-block-data, #ff8c1a)',
      list: 'var(--stage-block-data-lists, #ff661a)',
      pen: 'var(--stage-block-pen, #0fbd8c)',
      procedures: 'var(--stage-block-more, #ff6680)',
  };
  ```
  - At `web/monitors.js:167-168`: resolve `const category = monitor.opcode === 'data_listcontents' ? 'list' : (monitor.opcode?.split('_')[0] ?? '');` and `const color = COLOR_VARS[category] ?? COLOR_VARS.pen;` (upstream `monitor.jsx:35-41` falls back to `pen` for extension monitors!).
  - Because `COLOR_VARS` uses CSS `var(--stage-block-*, ...)`, switching between `Three`, `Dark`, and `HighContrast` block themes live updates **all existing open monitors immediately** with zero JS re-render needed!

---

## 4. `rw-gui` — All P0/P1/P2 Colors, Dark Mode Filters, Chrome Parity, Cursors, Tooltips & RTL

### 4.1 All 11 `theme.ui_white` Foreground Bugs (`P0-01` .. `P0-11`)
In Dark Mode `theme.ui_white` is `#111111` (surface), NOT white ink. Replace with `Color32::WHITE` (or `pal.header_foreground`):

| ID | Verified `file:line` | Current Code | Replacement | Upstream Reference |
|---|---|---|---|---|
| `P0-01` | `crates/rw-gui/src/modals/frame.rs:357` | `Stroke::new(2.0, pal.ui_white)` | `Stroke::new(2.0, pal.header_foreground)` (or `Color32::WHITE`) | `close-button.css` |
| `P0-02` | `crates/rw-gui/src/modals/frame.rs:408` | `Stroke::new(2.0, pal.ui_white)` | `Stroke::new(2.0, Color32::WHITE)` | `tw-fancy-checkbox/checkbox.svg` (`#FFFFFF`) |
| `P0-03` | `crates/rw-gui/src/modals/custom_extension.rs:299` | `pal.ui_white,` | `Color32::WHITE,` | `custom-extension-modal.css:99` |
| `P0-04` | `crates/rw-gui/src/modals/dialogs.rs:96` | `pal.ui_white,` | `Color32::WHITE,` | `confirm` primary button |
| `P0-05` | `crates/rw-gui/src/modals/dialogs.rs:226` | `pal.ui_white,` | `Color32::WHITE,` | `tw-invalid-project-modal.css` |
| `P0-06` | `crates/rw-gui/src/modals/library.rs:527` | `pal.ui_white,` | `Color32::WHITE,` | `tag-button.css:8` |
| `P0-07` | `crates/rw-gui/src/modals/settings.rs:721` | `pal.ui_white,` | `Color32::WHITE,` | `settings-modal.css:112` |
| `P0-08` | `crates/rw-gui/src/target_pane/selector_item.rs:130, 150` | `theme.ui_white` (both lines) | `Color32::WHITE` (both lines) | `sprite-selector-item.css:92` (`#ffffff`) |
| `P0-09` | `crates/rw-gui/src/target_pane/stage_selector.rs:100` | `theme.ui_white` | `Color32::WHITE` | `stage-selector.css:67` (`#ffffff`) |
| `P0-10` | `crates/rw-gui/src/target_pane/widgets.rs:534` | `theme.ui_white` | `Color32::WHITE` | `context-menu.css:29` |
| `P0-11` | `crates/rw-gui/src/target_pane/widgets.rs:635` | `layout.paint(&painter, body.min + padding, theme.ui_white);` | `layout.paint(&painter, body.min + padding, Color32::WHITE);` | `action-menu` tooltip |

### 4.2 Stage Header Parity (`stage_header/icons.rs`, `stage_header/controls.rs`, `stage_header.rs`)
1. **`Filter::Gray` Accent + Dark Mode `brightness(1.7)` (`P1-02` + `w3-gui-chrome-parity` 2.2x dark icon bug):**
   - **File:** `crates/rw-gui/src/stage_header/icons.rs:76-83, 127-163`
   - **Root Cause (2 compounded bugs):**
     1. In `transform()` (`icons.rs:142-148`), `Filter::Gray` grayscales raw `#855cd6` purple (`luma = 110 / #6e6e6e`) WITHOUT first applying `tw-recolor` (`#855cd6 -> accent`)! In `light-blue`, TW recolors `#855cd6 -> #4c97ff` THEN grayscales -> `#8f8f8f` (`luma 143`); RW stayed `#6e6e6e` (`luma 110`).
     2. `Filter::Gray` never applies Dark Mode `brightness(1.7)` (`$filter-icon-gray = grayscale(100%) brightness(1.7)`). In `dark-blue`, TW reaches `#f2f2f2` (`luma 242`) and in `dark-red` `#c2c2c2` (`luma 194`), while RW stayed `#6e6e6e` (`luma 110` — **2.2× too dark**!). Same for Fullscreen button (`#a0a0a0` TW vs `#5e5e5e` RW).
   - **Exact Fix:**
     - Split `Filter` into:
       - `Filter::None`
       - `Filter::Accent` (`#855cd6 -> accent`)
       - `Filter::Gray` (apply `tw-recolor` `#855cd6 -> accent`, then pure Rec.709 `grayscale(100%)` — **used ONLY by unselected Code/Costumes/Sounds tabs** in `rw-app/src/lib.rs:1478` per `gui.css:139`!)
       - `Filter::IconGray { dark: bool }` (apply `tw-recolor` `#855cd6 -> accent`, then Rec.709 `grayscale(100%)`, then if `dark` multiply by `1.7` clamped to `255` — **used by Stage size toggles** at `stage_header.rs:364` and **Fullscreen/Unfullscreen/Settings stage buttons** at `stage_header.rs:436, 438` per `stage-header.css:83` & `toggle-buttons.css:29`).
     - Include `accent` hex AND `dark` flag in the `bytes://icon/...` cache URI (`icons.rs:154-160`) so theme/accent switches never return stale cached textures!
2. **Stage Size Toggle Single 1px Shared Divider + `:active` + `:focus::before` (`w3-gui-chrome-parity`):**
   - **File:** `crates/rw-gui/src/stage_header.rs:328-375`
   - **Reference:** `reference/scratch-gui/src/components/toggle-buttons/toggle-buttons.css:10-81`
   - **Bugs:**
     1. Lines 355-360 stroke all 4 sides of EVERY button with `StrokeKind::Inside`, creating a **2px double internal divider** (`x=1200 #d9d9d9` + `x=1201 #d9c2c2`) instead of CSS `.button:not(:last-child) { border-right: none; }` (single 1px divider at `x=1201 #d8c1c1`!).
     2. Missing `.button:active { background-color: $looks-transparent }` (`#ffc1c1` on white) when `response.is_pointer_button_down_on()`.
     3. Missing `.button:focus::before { inset: -1px; border: 1px solid $looks-secondary; }` keyboard focus ring when `response.has_focus()`.
   - **Exact Fix (`stage_header.rs:328-375`):**
     - Paint button fill: if `response.is_pointer_button_down_on()` -> `theme.looks_transparent`, else if `selected` -> `theme.looks_light_transparent`.
     - Replace per-button `rect_stroke` (`:355-360`) with:
       - One outer border `ui.painter().rect_stroke(group_rect, CornerRadius::same(RADIUS), Stroke::new(1.0, theme.ui_black_transparent), StrokeKind::Inside);`
       - Single 1px vertical dividers between adjacent buttons: for `i in 1..count`, draw line at `x = group_left + BUTTON_SIZE * i as f32 + 0.5` from `y + 1.0` to `y + BUTTON_SIZE - 1.0` with `Stroke::new(1.0, theme.ui_black_transparent)` (drawn AFTER button fills so it composites over the right button's selected tint, matching `#d8c1c1` at `x=1201`!).
     - If `response.has_focus()`, stroke `rect` with `CornerRadius` `corners` and `Stroke::new(1.0, theme.looks_secondary)` (`StrokeKind::Inside`).
   - **Also apply the exact same `:active` & `:focus::before` states** to `crates/rw-gui/src/target_pane/widgets.rs:380-438` (`toggle_buttons`, which already draws a single outer border + 1px internal dividers at `:392-399`, just needs `is_pointer_button_down_on() -> looks_transparent`, `has_focus() -> 1px looks_secondary`, and `.on_hover_text(&button.title)`!).
3. **Disabled Stop All 7.5% Hover Tint (`w3-gui-chrome-parity`):**
   - **File:** `crates/rw-gui/src/stage_header/controls.rs:133-149`
   - **Reference:** `reference/scratch-gui/src/components/stop-all/stop-all.css:12-22`: `.stop-all { opacity: 0.5 }` applies to the **entire element including its `:hover` background** `$looks-light-transparent` (`15% * 0.5 = 7.5%` alpha -> `#e7e4f2` over `#e5f0ff`, NOT 15% `#e8d7e4`!).
   - **Exact Fix (`controls.rs:133-139`):**
     ```rust
     if response.hovered() {
         let hover_bg = if state.running {
             theme.looks_light_transparent
         } else {
             theme.looks_light_transparent.gamma_multiply(0.5)
         };
         ui.painter().rect_filled(stop_all, CornerRadius::same(4), hover_bg);
     }
     ```
4. **Arabic RTL `"60 FPS"` Bidi & `flow_rtl` Consistency (`w3-gui-chrome-parity`):**
   - **File:** `crates/rw-gui/src/stage_header/controls.rs:196-250`
   - **Bugs:**
     1. Lines `196` and `203` branch on `if rtl` instead of `if flow_rtl`, breaking icon-vs-label order when `reverse_stage_controls` addon is active or in RTL. Change `:196` and `:203` to `if flow_rtl`.
     2. Line `227`: `t_args("tw.fps", "{framerate} FPS", ...)` in Arabic RTL renders `"60 FPS"` in Canvas2D without explicit LTR directional isolate, causing bidi reordering differences vs HTML `<span dir="rtl">60 FPS</span>` (where `60` and `FPS` are both LTR runs -> `"60 FPS"` left-to-right, NOT `"FPS 60"`). Wrap the interpolated FPS label in LTR isolate (`\u{2066}{label}\u{2069}`) or pass explicit Canvas2D `direction` so `"60 FPS"` matches TurboWarp's visual order in `ar`, and respect `if !hide_siblings` around framerate & interpolation indicators (`:222-255`) just like Turbo Mode (`:195`).
5. **Stage Header Tooltips (`P1-29`, `P1-30`):**
   - `crates/rw-gui/src/stage_header/controls.rs:75-77`: Green Flag -> `.on_hover_text(rw_i18n::t("gui.controls.go", "Go"))`
   - `crates/rw-gui/src/stage_header/controls.rs:130-132`: Stop All -> `.on_hover_text(rw_i18n::t("gui.controls.stop", "Stop"))`
   - `crates/rw-gui/src/stage_header.rs:345-347`: Stage size toggle buttons -> `.on_hover_text(...)` using:
     - `StageSizeMode::Small` -> `t("gui.stageHeader.stageSizeSmall", "Switch to small stage")`
     - `StageSizeMode::Large` -> `t("gui.stageHeader.stageSizeLarge", "Switch to large stage")`
     - `StageSizeMode::Full` -> `t("gui.stageHeader.stageSizeFull", "Switch to full stage")` (note: when `!layout.show_fixed_large`, the 2nd button is `stageSizeLarge` per `stage-header.jsx:101,118,133`)
   - `crates/rw-gui/src/stage_header.rs:413-420` (`stage_button`): add tooltip parameter or derive from `icon`:
     - `Icon::Fullscreen` -> `t("gui.stageHeader.stageSizeFull", "Full Screen Control")` / `t("gui.stageHeader.fullscreenControl", "Full Screen Control")` (`stage-header.jsx:220`)
     - `Icon::Unfullscreen` -> `t("gui.stageHeader.stageSizeUnFull", "Exit full screen mode")` (`stage-header.jsx:157`)
     - `Icon::Settings` -> `t("tw.stageHeader.openSettings", "Open Advanced Settings")` (`stage-header.jsx:180`)

### 4.3 Target Pane, Sprite Info, Selector Item, Stage Selector, ActionMenu & Backpack
1. **Sprite Tile Hover/Selected Thumbnail Drop-Shadow (`w3-gui-chrome-parity`):**
   - **File:** `crates/rw-gui/src/target_pane/selector_item.rs:92-101`
   - **Reference:** `reference/scratch-gui/src/components/sprite-selector-item/sprite-selector-item.css:36-38`: `.sprite-selector-item:hover .sprite-image, .is-selected .sprite-image { filter: drop-shadow(0px 0px 2px $ui-black-transparent); }`.
   - **Exact Fix:** When `selected || hovered`, paint a subtle `2px` halo/drop-shadow behind the thumbnail (either via a 4-direction `1px` offset tinted pass using `theme.ui_black_transparent` alpha-masked to the thumbnail texture, or a soft `Shadow { offset: [0,0], blur: 2, spread: 0, color: theme.ui_black_transparent }` if rectangular; 4-offset texture pass at `(±1, 0), (0, ±1)` tinted `theme.ui_black_transparent` preserves sprite alpha silhouettes accurately!).
2. **Stage Thumbnail Inset Shadow (`w3-gui-chrome-parity`):**
   - **File:** `crates/rw-gui/src/target_pane/stage_selector.rs:115-127`
   - **Reference:** `reference/scratch-gui/src/components/stage-selector/stage-selector.css:92`: `box-shadow: inset 0 0 4px $shadow;` (`rgba(0, 0, 0, 0.15)`).
   - **Exact Fix:** After painting the stage thumbnail and inside `thumb_box.shrink(1.0)`, draw 4 thin edge linear gradient strips (top, bottom, left, right, `4px` wide) fading from `theme.shadow` (`rgba(0,0,0,0.15)`) at the inner border to `Color32::TRANSPARENT` at `4px` inward, clipped to `thumb_box` (with `4px` corner radius).
3. **Sprite Info Dark-Mode Icon Filters, Direction Popover & Handle Drag Cursor (`P1-03`, `P1-11`, `P1-28`, `P1-31`):**
   - `crates/rw-gui/src/target_pane/widgets.rs:64-69`: Update `grayscale(color)` to Rec.709 (`0.2126*r + 0.7152*g + 0.0722*b`) and add `icon_gray(color: Color32, theme: &Theme) -> Color32` delegating to `theme.apply_filter_icon_gray(color)`.
   - `crates/rw-gui/src/target_pane/sprite_info.rs:248-258`: Recolor `icon--x.svg` and `icon--y.svg` (`#575E75` / `#855CD6`) via `theme.apply_filter_icon_gray(...)` in Dark Mode (`sprite-info.css:49`).
   - `crates/rw-gui/src/target_pane/sprite_info.rs:335, 555`: Replace `let gray = grayscale(accent);` with `let gray = widgets::icon_gray(accent, theme);` (applies Rec.709 + Dark Mode `1.7x` brightness per `toggle-buttons.css:29`).
   - `crates/rw-gui/src/target_pane/sprite_info.rs:532`: Direction popover `.fill(theme.ui_white)` -> `.fill(theme.popover_background)` (`#1E1E1E` in Dark Mode).
   - `crates/rw-gui/src/target_pane/sprite_info.rs:643`: Dial tick `Color32::from_rgba_unmultiplied(0, 0, 0, 38)` -> `theme.ui_black_transparent` (visible `#FFFFFF26` in Dark Mode).
   - `crates/rw-gui/src/target_pane/sprite_info.rs:675`: Center dot `Color32::from_rgb(0xCC, 0xB3, 0xFF)` -> blended accent tint (e.g. `accent.lerp_to_gamma(Color32::WHITE, 0.55)` or `theme.looks_transparent` over white, matching `tw-recolor` on `#CCB3FF`).
   - `crates/rw-gui/src/target_pane/sprite_info.rs:701-703`:
     ```rust
     if response.dragged() {
         ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
     } else if response.hovered() {
         ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
     }
     ```
   - `crates/rw-gui/src/target_pane/widgets.rs:372-373, 406-435`: Remove `#[allow(dead_code)]` on `ToggleButton.title` and chain `.on_hover_text(&button.title)` on `response` (`P1-31`).
4. **Context Menu Shadow (`P1-12`):**
   - `crates/rw-gui/src/target_pane/widgets.rs:504`: `color: theme.ui_black_transparent` -> `color: theme.shadow` (eliminates white halo `#ffffff26` in Dark Mode).
5. **Drag Ghost / Placeholder Colors (`P1-15`) & Sprite Search Clear Cursor (`P2-13`):**
   - `crates/rw-gui/src/asset_list.rs:374, 382` and `crates/rw-gui/src/target_pane/sprite_list.rs:221, 229`: Replace hardcoded `Color32::from_rgba_unmultiplied(0, 0, 0, 38)` with `theme.ui_black_transparent`, and `Color32::from_white_alpha(230)` with `Color32::from_rgba_unmultiplied(theme.ui_white.r(), theme.ui_white.g(), theme.ui_white.b(), 230)`.
   - `crates/rw-gui/src/target_pane/sprite_list.rs:270`: Add `.on_hover_cursor(CursorIcon::PointingHand)` on sprite search clear `×`.
6. **ActionMenu RTL Main Icon Mirror (`P2-02`):**
   - `crates/rw-gui/src/target_pane/action_menu.rs:206`: When `rw_i18n::is_rtl()`, paint `spec.main_icon` horizontally flipped via `paint_image_flipped` (`action-menu.css:63`).
7. **Backpack Border-Box Fill & Cursors (`w3-pixeldiff-matrix` #6 + `P2-12`):**
   - `crates/rw-gui/src/backpack.rs:266-275`: Paint the `theme.ui_white` fill across the full border-box `header_rect` FIRST, then stroke `Stroke::new(1.0, theme.ui_black_transparent)` with `StrokeKind::Inside` so the 1px border composites over `#FFFFFF` (`#D9D9D9`), NOT over `#E5F0FF` (`#C3CCD9` — eliminates **6.03% >16 diff / 1,564 px** on every light theme!).
   - `crates/rw-gui/src/backpack.rs:472, 495, 496`: Add `.on_hover_cursor(CursorIcon::PointingHand)` to Backpack "More", Cancel, and OK buttons.

### 4.4 Menu Bar & Dropdowns (`P1-10`, `P1-19`)
- `crates/rw-gui/src/menu_bar.rs:331` (vertical dashed divider), `:928` (project title dashed border), `:1017` (See Project Page outer border): Replace hardcoded `BLACK_15` with `theme.ui_black_transparent` (fixes invisible dark-on-dark borders in Dark Mode; `report-2-themes.json` confirmed TW `#515151` vs RW `#2d2d2d`).
- `crates/rw-gui/src/menu_bar/dropdown.rs:251` (dropdown border), `:281` (section divider): Replace `BLACK_15` with `theme.ui_black_transparent`.
- `crates/rw-gui/src/menu_bar/dropdown.rs:288-294` (`P1-19`): Inside `if hovered && !entry.disabled`, call `ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);`.

### 4.5 Modals & Alerts (`P0-13`..`P0-15`, `P0-17`, `P1-07`..`P1-09`, `P1-20`..`P1-25`, `P1-33`, `P1-34`, `P2-03`, `P2-04`, `P2-06`, `P2-11`, `P2-17`)
1. **Alerts (`crates/rw-gui/src/modals/alerts.rs:322, 390, 494, 504-507` — `P0-17`):**
   - `:390`: `let msg_color = if alert.level == AlertLevel::Info { pal.text_primary } else { Color32::from_rgb(0x55, 0x55, 0x55) };` (fixes `#555555` on `#111111` in Dark Mode Info alerts).
   - `:494`: `AlertLevel::Success => pal.extensions_transparent` (replaces hardcoded teal `rgba(15,189,140,51)`, fixing Red/Rainbow accent!).
   - `:504-507`: Rotate `icon--close.svg` by `std::f32::consts::FRAC_PI_4` (`45°`) using `egui::Image::new(close_icon).rotate(std::f32::consts::FRAC_PI_4, vec2(0.5, 0.5)).paint_at(ui, icon_rect)` so the `+` SVG renders as **`×`** (matching `close-button.css`).
2. **Settings Modal (`crates/rw-gui/src/modals/settings.rs` — `P0-13`, `P0-14`, `P1-09`, `P1-22`, `P1-34`):**
   - `:658, 665` (`P0-13`): Large custom stage size yellow warning box (`rgb(233,233,53)`): change text color from `pal.text_primary` to `Color32::from_rgb(0x57, 0x5E, 0x75)` (`$text-primary-default` per `settings-modal.css:130`).
   - `:433-437, 607-611` (`P0-14`): `help-icon.svg` has implicit `#000000` fill. When `theme.mode == Mode::Dark`, recolor/inject `fill="#ffffff"` (or tint inverted SVG) per `settings-modal.css:81` (`filter: $filter-icon-black`).
   - `:438-447, 612-619` (`P1-34`): Add `.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(rw_i18n::t("tw.settingsModal.help", "Click for help"))` (remove the "実装は省略" comment at `:447`).
   - `:467, 642` (`P1-09`): Change help link colors ("Click to use a framerate...", "Learn more.") from `pal.text_primary` to `pal.link_color` (`theme.link_color`, `#2255DD` Light / `#44AAFF` Dark) + underline on hover.
   - `:412, 462, 475, 631, 705` (`P1-22`): Add `.on_hover_cursor(CursorIcon::PointingHand)` to all setting toggle rows, help links, and "Store settings in project" button.
3. **Restore Points & Dialogs (`crates/rw-gui/src/modals/dialogs.rs` — `P0-15`, `P1-08`, `P1-25`):**
   - `:599-618, 1011-1017` (`P0-15`): In `restore_icon_button`, `export.svg` has implicit `#000000` fill and `delete.svg` has `#575e75`. Apply Dark Mode recolor (`#000000 -> #FFFFFF` for implicit/black paths; `#575e75 -> #949cb8` / `brightness(1.7)` gray `#a0a0a0` per `restore-point-modal.css:124`) so both icons are crisp in Dark Mode.
   - `:1234` (`P1-08`): About modal links `Color32::from_rgb(0x22, 0x55, 0xDD)` -> `pal.link_color`.
   - `:83, 99, 219, 1233` (`P1-25`): Add `.on_hover_cursor(CursorIcon::PointingHand)` to Confirm OK/Cancel, Invalid Project "View Restore Points", and About links.
4. **Modal Frame (`crates/rw-gui/src/modals/frame.rs` — `P1-20`):**
   - `:220, 273, 345, 372`: Add `.on_hover_cursor(CursorIcon::PointingHand)` to Back button, Help button, Close `×` button, and Fancy Checkbox.
   - Also expose `link_color: theme.link_color` on `modals::Palette` (if not already present) so `settings.rs` and `dialogs.rs` consume it cleanly.
5. **Library Modal (`crates/rw-gui/src/modals/library.rs`, `data.rs` — `P1-07`, `P1-21`, `P1-33`, `P2-03`, `P2-04`):**
   - `library.rs:650, 1114, 1146` (`P1-07`): Replace `Color32::from_rgba_unmultiplied(87, 94, 117, 191)` with `pal.text_primary.gamma_multiply(0.75)` (matches `library-item.css:156` `$text-primary` at `opacity: 0.75`).
   - `library.rs:443, 513, 735, 798, 938` (`P1-21`): Add `.on_hover_cursor(CursorIcon::PointingHand)` to search clear `×`, tag pills, ordinary cards, sound Play/Stop buttons, and featured/extension cards.
   - `library.rs:849-861, 1212-1226` (`P1-33`): Add `.on_hover_text(if is_fav { t("tw.library.unfavorite", "Unfavorite") } else { t("tw.library.favorite", "Favorite") })` (matching `library-item.jsx:44`).
   - `library.rs:235, 403` (`P2-03`): Flip `draw_filter_icon` horizontally when `rw_i18n::is_rtl()` (`filter.css:34`).
   - `data.rs:505` (`P2-04`): Select `lib-icon--sound-rtl.svg` when `rw_i18n::is_rtl()`, else `lib-icon--sound.svg` (both already exist in `assets/gui/components/library-item/`).
6. **Prompt, Custom Extension, Sound Recorder & Loader (`P1-23`, `P1-24`, `P2-06`, `P2-11`, `P2-17`):**
   - `prompt.rs:142, 152, 184, 249, 258` (`P1-23`): Add `.on_hover_cursor(CursorIcon::PointingHand)` to scope radios, cloud checkbox, OK & Cancel.
   - `prompt.rs:64, 190, 193, 338, 345` (`P2-17`): Replace unchecked `Color32::WHITE` fill with `pal.input_background` (`#1E1E1E` in Dark Mode) and hardcoded blue `rgb(0,117,255)` / `rgb(0,95,204)` with `pal.looks_secondary` (or Dark-adapted accent blue `#44AAFF`).
   - `custom_extension.rs:125, 279` (`P1-24`): Add `.on_hover_cursor(CursorIcon::PointingHand)` to URL/Files/Text tabs and Load button.
   - `sound_recorder.rs:19, 38, 41, 44, 54, 58` (`P2-11`): Add `.on_hover_cursor(CursorIcon::PointingHand)` to all 6 recorder modal buttons.
   - `loader.rs:45-65` (`P2-06`): Flip stacked block SVGs horizontally when `rw_i18n::is_rtl()` (`loader.css:113-160`).

---

## 5. `rw-paint` & `rw-sound` — Dark Mode Filters, Popovers, Cursors, RTL & i18n

### 5.1 `rw-paint` (`crates/rw-paint/src/toolbar.rs` — `P1-01`, `P1-13`, `P2-05`, `P2-15`, `P2-18`, `P2-19`)
1. **Dark-Mode Icon Brightness (`P1-01`, `toolbar.rs:48-78`):**
   - Update `Icon::paint` to accept `dark: bool` (or `theme: &Theme`). When `accent.is_none() && theme.mode == Mode::Dark`, apply `paint_filter_icon_gray` (`brightness(1.7)`) to `#575E75` / `#575e75` fills & strokes in the SVG (maps `#575e75` -> `#94a0c7`, matching CSS `filter: brightness(1.7)` on `tool-select-base.css:32`, `paint-editor.css:108`, `mode-tools.css:15`, `color-picker.css:96`, `labeled-icon-button.css:26`), with URI suffix `-dark` to keep light/dark SVG caches separate.
2. **Color Picker Popover, Arrow, Shadow & Disabled Input (`P1-13`, `toolbar.rs:1053, 1062, 1713, 1935, 1939, 1945`):**
   - Replace `theme.ui_white` on popover frame & arrow (`:1053, 1062, 1935, 1939`) with `theme.paint_popover_background` (`#1E1E1E` in Dark Mode).
   - Replace `theme.ui_black_transparent` on popup shadow (`:1945` and color picker shadow) with `theme.shadow` (eliminates white halo in Dark Mode).
   - Replace `theme.ui_white` on disabled number input (`:1713`) with `theme.paint_input_background`.
3. **Minor Color Polish (`P2-19`, `toolbar.rs:938, 1356`):**
   - `:938` Outline swatch inner stroke `Color32::from_black_alpha(64)` -> `theme.ui_black_transparent`.
   - `:1356` Hex chip border `Color32::from_gray(119)` -> `theme.ui_black_transparent`.
4. **RTL Undo/Redo Icon Flip (`P2-05`, `toolbar.rs:48-78, 310-370`):**
   - Add `Icon::paint_flipped(...)` (UV-flipped quad) and flip Undo & Redo icons when `rw_i18n::is_rtl()` (`fixed-tools.css:89`).
5. **Missing Cursors & i18n Tooltips (`P2-15`, `P2-18`):**
   - `toolbar.rs:1161, 1968`: Add `.on_hover_cursor(CursorIcon::PointingHand)` on color picker swap button & dropdown menu rows.
   - `toolbar.rs:784-793`: Replace hardcoded English tooltips `"Zoom Out"`, `"Zoom Reset"`, `"Zoom In"`, `"Change theme"` with `rw_i18n::t("paint.paintEditor.zoomOut", "Zoom Out")`, `t("paint.paintEditor.zoomReset", "Zoom Reset")`, `t("paint.paintEditor.zoomIn", "Zoom In")`, `t("paint.paintEditor.changeTheme", "Change theme")`.
6. **Convert to Bitmap / Vector Button Line-Height Polish (`w3-pixeldiff-matrix` #12):**
   - `toolbar.rs:812, 831-838`: Change `TextStyle::gui(12.0).bold().line_height(20.0)` to `TextStyle::gui(12.0).bold().line_height(24.0)` (`1.5rem` per `paint-editor.css:173-183`), eliminating the 2px vertical shift (`paint_bottom_bar` 4.41% -> <1%).

### 5.2 `rw-sound` (`crates/rw-sound/src/editor/mod.rs:680-684` — `P1-16`)
- Replace hardcoded `if dark { Color32::WHITE } else { Color32::BLACK }` for Sound editor labels ("Sound", duration, Mono/Stereo) with `theme.text_primary` (`#EEEEEE` Dark / `#575E75` Light).

---

## 6. `rw-blocks` — High-Contrast SVGs, Dark/HC Colors, Cursors, Tooltips & RTL

### 6.1 Wire All 17 High-Contrast SVG Overrides & HC Black Dropdown Chevron (`P1-04` + `w3-pixeldiff-matrix` #5)
- **Files:** `crates/rw-blocks/src/render.rs:316-325`, `crates/rw-blocks/src/geometry.rs:387-432`
- **Root Cause:** `crates/rw-theme/src/blocks.rs:456-504` ALREADY embeds all **17 High-Contrast SVGs** — **12 media overrides** (`comment-arrow-down.svg`, `comment-arrow-up.svg`, `delete-x.svg`, `dropdown-arrow.svg`, `eyedropper.svg`, `icons/arrow_button.svg`, `repeat.svg`, `rotate-left.svg`, `rotate-right.svg`, `zoom-in.svg`, `zoom-out.svg`, `zoom-reset.svg`) and **5 extension icons** (`music`, `pen`, `text2speech`, `translate`, `videoSensing`) — yet `rw-blocks/src/render.rs:316-325` never calls `media_override()` or `extension_icon()`. In addition, `geometry.rs:387-432` (`push_dropdown_arrow`) bakes the dropdown chevron with hardcoded `Color32::WHITE`!
- **Exact Fix:**
  1. Update `pub(crate) fn media(file: &str, theme: BlockTheme) -> Option<egui::ImageSource<'static>>` in `crates/rw-blocks/src/render.rs:316-325`:
     - First check `if let Some(bytes) = theme.media_override(file)` -> return `ImageSource::Bytes { uri: Cow::Owned(format!("bytes://blockly-hc/{file}")), bytes: Bytes::Static(bytes) }`.
     - Map `"extensions/pen-block-icon.svg"` -> `theme.extension_icon("pen")`, `"extensions/music-block-icon.svg"` -> `theme.extension_icon("music")`, plus `"text2speech"`, `"translate"`, `"videoSensing"` -> return `bytes://blockly-hc/ext/{id}.svg` when `Some(bytes)`.
     - Otherwise fall through to existing `media_files!(file; ...)`.
     - Update all callers of `render::media(...)` to pass `theme.blocks` (or `palette.block_theme`).
  2. In `crates/rw-blocks/src/geometry.rs:387-432` (`push_dropdown_arrow`):
     - Pass `high_contrast: bool` (or `arrow_color: Color32`).
     - When `high_contrast` is true (matching `crates/rw-theme/assets/blocks/dropdown-arrow.svg`), use `Color32::BLACK.gamma_multiply(opacity)` (and subtle light/transparent outer halo instead of dark shadow) instead of `Color32::WHITE.gamma_multiply(opacity)`.
     - Expected impact: `light-hc` flyout diff drops from **9.99%** -> **~7%**, `dark-hc` from **9.83%** -> **~7%**.

### 6.2 Mandatory Block Editor Hover Cursors (`verify_batches.mjs` + `P1-26`, `P1-27`, `P2-14`, `P2-16`)
- **Toolbox categories (`crates/rw-blocks/src/widgets.rs:570` — required by `verify_batches.mjs:5280`):**
  - Inside `draw_categories`: when `hover` (`pointer.is_some_and(|p| row.contains(p))`), call `ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);`.
- **Flyout blocks, Workspace blocks & Workspace Panning (`crates/rw-blocks/src/input.rs` / `crates/rw-blocks/src/lib.rs:854` — required by `verify_batches.mjs:5281` & `P2-16`):**
  - In `Editor::input` (`crates/rw-blocks/src/input.rs`, after `inside` / `in_flyout` checks):
    - If `self.drag.is_some()` or `matches!(self.press, Some(Press::Pan { .. } | Press::Block { .. }))`: `ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);`
    - Else if `inside`:
      - If `self.options.show_zoom_controls` and any `zoom_buttons(workspace)` contains `pointer`: `CursorIcon::PointingHand`
      - Else if `in_flyout`:
        - Check `self.flyout.layout.hit(self.flyout_view(flyout).world(pointer))`: if `Some(_)` -> `ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);` (also `PointingHand` on flyout buttons like "Make a Variable" / "Make a Block"!)
      - Else if `workspace.contains(pointer)`:
        - If `self.layout.hit(self.view(workspace).world(pointer)).is_some()` -> `ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);` (matching Scratch Blocks `.blocklyDraggable { cursor: grab }` / `.blocklyDragging { cursor: grabbing }`).
- **Add Extension Tooltip & RTL Icon Mirror (`P1-32`, `P2-01`):**
  - `crates/rw-blocks/src/widgets.rs:615-629`:
    - Flip `icon--extensions.svg` horizontally when `rw_i18n::is_rtl()` (`gui.css:278`).
    - Register an `ui.interact(extension, ui.scope_id().with("add_extension"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(rw_i18n::t("gui.gui.addExtension", "Add Extension"))` (matching `gui.jsx:407`).
- **Block Widgets, Procedure Dialog & Special Fields (`P0-12`, `P1-14`, `P1-26`, `P1-27`, `P2-14`, `P2-17`):**
  - `crates/rw-blocks/src/widgets/procedure_dialog.rs:380, 406` (`P0-12`): Focused custom-block label/input fills `Color32::WHITE` while text uses `theme.text_primary` (`#EEEEEE` in Dark Mode -> invisible white-on-white). Change `:380` fill to `theme.input_background` (or `palette.get("textField")`) and `:406` text to `theme.text_primary` (or `palette.get("textFieldText")`).
  - `crates/rw-blocks/src/widgets/procedure_dialog.rs:50, 116, 194, 263, 267, 441` (`P1-26`): Add `.on_hover_cursor(CursorIcon::PointingHand)` to close button, 3 option cards, warp checkbox, OK/Cancel, and parameter delete icon.
  - `crates/rw-blocks/src/widgets/procedure_dialog.rs:203, 205, 212` (`P2-17`): Replace unchecked `Color32::WHITE` with `theme.input_background`, `rgb(0,117,255)` with `theme.looks_secondary`, and `from_gray(118)` with `theme.ui_black_transparent`.
  - `crates/rw-blocks/src/widgets.rs:1492, 1651, 1732` (`P1-14`):
    - `:1492` Dropdown hover `from_black_alpha(51)` -> `palette.get("menuHover")` (visible on Dark Blocks).
    - `:1651` Eyedropper button hover `from_black_alpha(18)` -> `theme.ui_black_transparent`.
    - `:1732` `field_angle` needle `Color32::WHITE` -> `palette.get("text")` (black in HC, white in Three/Dark) or high-contrast stroke.
  - `crates/rw-blocks/src/widgets.rs:957, 1478, 1643, 1722, 2433` (`P1-27`): Add `PointingHand` to context menu items (`:957`), dropdown rows (`:1478`), eyedropper (`:1643`); add `Grab`/`Grabbing` to angle dial (`:1722`) and color sliders (`:2433`).
  - `crates/rw-blocks/src/special_fields.rs:29, 56, 59, 78, 86, 93, 201` (`P2-14`): Add `.on_hover_cursor(CursorIcon::PointingHand)` to LED matrix grid, Clear/Fill, piano octave arrows/keys, and numeric keypad buttons.
  - `crates/rw-blocks/src/addon_hooks.rs:940-941` (`P1-06`): When `!*locked && theme.mode == Mode::Dark`, brighten `flyout-unlock.svg` (`#575e75` -> `theme.apply_filter_icon_gray` / white tint) so it stays visible on dark `theme.ui_white` (`#111111`).

---

## 7. `rw-addons` — Dark Mode Icons, Palette-Aware Find Bar & Secondary Cursors

- **`crates/rw-addons/src/stage.rs:492-495` (`P0-16`):** Debugger `step.svg` has implicit `#000000` fill -> invisible in Dark Mode. Tint/recolor to `theme.text_primary` (or invert `#000000 -> #FFFFFF` when `theme.mode == Mode::Dark`).
- **`crates/rw-addons/src/stage.rs:180-195, 448-458` (`P1-05`):**
  - `hide-stage.svg` hardcodes Scratch purple `#855cd6`: recolor `#855cd6 -> theme.looks_secondary` (when active) or `theme.apply_filter_icon_gray(theme.looks_secondary)` (when inactive).
  - `gamepad.svg` (`#575e75`): apply `theme.apply_filter_icon_gray` (`brightness(1.7)`) in Dark Mode.
- **`crates/rw-addons/src/blocks.rs:34-41, 679` (`P1-17`):**
  - Replace hardcoded Three-theme category bar RGBs at `:34-41` with lookup from `theme.block_palette()` (respecting Dark / High-Contrast / Custom block themes).
  - Replace hovered result row `Color32::from_black_alpha(18)` at `:679` with `theme.looks_light_transparent` (or `theme.ui_black_transparent`).
- **`crates/rw-addons/src/settings_ui.rs:1272` (`P2-20`):** Off-state toggle switch fill hardcodes `rgb(0x333333)`: adapt on dark cards to `rgb(0x555555)` (or `theme.ui_black_transparent` border + subtle elevated fill) for clear contrast.
- **Secondary Addon Cursors (`P2-07` .. `P2-10`):** Add `.on_hover_cursor(CursorIcon::PointingHand)` at:
  - `crates/rw-addons/src/stage.rs:492, 501, 514, 557, 568, 571, 665, 710, 712, 742` (`stage_icon` + Debugger & Gamepad dialogs)
  - `crates/rw-addons/src/blocks.rs:671, 710, 715, 1028` (Find-bar rows, carousel `◀`/`▶`, middle-click insert-block list)
  - `crates/rw-addons/src/paint.rs:74, 95, 121-127` (Onion skinning toggle, settings gear, Merge/Tint & Front/Behind)
  - `crates/rw-addons/src/settings_ui.rs:430, 534, 549, 849, 858, 1026, 1206, 1256` (Category headers, switches, reset, footer/dialog buttons)

---

## 8. `rw-app` — Tab Bar Opacity & Cursor, Live System Theme Listener, Micro-Animations & `pixeltest` Gating

### 8.1 Tab Bar Inactive 100% Opaque Text & Hover Cursor (`w3-menubar-theme-lang-tabs` + `P1-18`)
- **File:** `crates/rw-app/src/lib.rs:1423-1427, 1487-1492`
- **Bugs (Verified in `report-4-tabbar.json:418-452`):**
  1. `:1423-1427` `draw_tab` omits `.on_hover_cursor(egui::CursorIcon::PointingHand)` (causes `b12` `tabCursor` failure!).
  2. `:1490-1491` multiplies inactive tab text alpha by `191/255` (75%), rendering `#777f94` instead of TW's `#575e75` in Light Mode and `#bebebe` instead of `#eeeeee` in Dark Mode! Upstream `gui.css:113` sets `color: $text-primary` at **100% opacity**.
- **Exact Fix:**
  - Chain `.on_hover_cursor(egui::CursorIcon::PointingHand)` at `lib.rs:1427`.
  - Replace `:1487-1492` with:
    ```rust
    let text_color = if selected {
        theme.looks_secondary
    } else {
        theme.text_primary
    };
    ```
  - Also keep `Filter::Gray` (plain `tw-recolor` + Rec.709 `grayscale(100%)` WITHOUT dark `brightness(1.7)`) at `lib.rs:1478` per `gui.css:139`.

### 8.2 Wire Live `SystemPreferenceListener` (`w3-menubar-theme-lang-tabs/report-2-themes.json:7-22`)
- **Files:** `crates/rw-app/src/lib.rs:77-148`, `crates/rw-theme/src/preferences.rs:186-220`
- **Bug:** `SystemPreferenceListener` is implemented in `rw-theme/src/preferences.rs:186` but never instantiated in `RustWarpApp`, so changing OS `prefers-color-scheme` or `prefers-contrast` live does not update RustWarp (`rwReacted: false` vs TW `twReacted: true`).
- **Exact Fix:**
  - Add `#[cfg(target_arch = "wasm32")] system_theme_rx: Rc<RefCell<Option<Preferences>>>` and `_system_theme_listener: Option<rw_theme::preferences::SystemPreferenceListener>` to `RustWarpApp`.
  - In `RustWarpApp::new`, register `SystemPreferenceListener::new(move |prefs| { *rx.borrow_mut() = Some(prefs); ctx.request_repaint(); })`.
  - At the top of `RustWarpApp::ui` (when `self.pixel_test.is_none()`), poll `system_theme_rx.borrow_mut().take()` and call `self.apply_theme(&ctx, prefs)`.

### 8.3 Micro-Animations Polish (Deterministic under `pixeltest`)
- Respect `ctx.style().animation_time` (`0.0` during `pixeltest` per `pixel_test.rs:305`, default `0.08..0.25` in live use):
  1. **ActionMenu hover scale & ring (`crates/rw-gui/src/target_pane/action_menu.rs:193-206`):** Animate `hover_t = ui.ctx().animate_bool_with_time(id.with("hover"), main_hovered, 0.15)` so `scale = egui::lerp(1.0..=1.1, hover_t)` and `ring = egui::lerp(4.0..=6.0, hover_t)` (matching `action-menu.css` `transition: all 0.15s ease-out`).
  2. **Stage Selector hover/select border & header (`crates/rw-gui/src/target_pane/stage_selector.rs:44-85`):** Animate selection transition (`0.25s` per `stage-selector.css:23,49,59`) via `animate_bool_with_time(id.with("sel"), selected, 0.25)` when `animation_time > 0.0` (instant snap when `animation_time == 0.0`!).
  3. **Toggle button icon press micro-scale (`crates/rw-gui/src/stage_header.rs:366` & `widgets.rs:431`):** Subtle `0.1s` transform matching `toggle-buttons.css:28` (`transition: transform 0.1s`).

### 8.4 Safe Gating of Temporary `pixeltest` Debug Hooks Without Breaking `tools/pixeldiff`
- **Current Unconditional Exposure (Verified via `git grep`):**
  - `crates/rw-app/src/lib.rs:32, 92, 136, 186, 486, 772`
  - `crates/rw-app/src/pixel_test.rs` (embeds `include_str!("../../../tools/pixeldiff/scenarios.json")` — 27 KB into every production `.wasm` bundle! — and mounts `window.rustwarpTest.goto` whenever `?pixeltest=1` is passed)
  - `crates/rw-app/src/url_params.rs:16, 36-37`
  - `web/host.js:266` (`const isPixelTest = urlParams.get('pixeltest') === '1'`)
  - `tools/pixeldiff/capture-rustwarp.mjs:26` (`url.searchParams.set('pixeltest', '1')`)
- **Safe Gating Strategy (Zero Breakage to `tools/pixeldiff` or `verify_batches.mjs`):**
  1. Add a Cargo feature in `crates/rw-app/Cargo.toml`:
     ```toml
     [features]
     default = ["pixeltest"]
     pixeltest = []
     ```
     *(Keeping `pixeltest` in `default` preserves existing `npm run build` and `tools/pixeldiff/capture-rustwarp.mjs` workflows with zero surprises, while enabling production builds to strip the entire `pixel_test` module & 27 KB `scenarios.json` via `--no-default-features`!)*
  2. Guard `mod pixel_test;` and all `self.pixel_test` / `pixel_test::*` calls in `crates/rw-app/src/lib.rs` with `#[cfg(all(target_arch = "wasm32", feature = "pixeltest"))]`.
  3. Add a `--no-pixeltest` flag (or `RUSTWARP_NO_PIXELTEST=1` env var) to `web/build.sh` that appends `--no-default-features` to `cargo build` for clean production bundles.
  4. In `crates/rw-app/src/pixel_test.rs:41-50` & `web/host.js:266`, ALSO restrict `?pixeltest=1` activation to loopback hosts (`localhost`, `127.0.0.1`, `[::1]`) or `file:` so even default builds never expose `window.rustwarpTest` if deployed publicly, while `tools/pixeldiff/static-site.mjs` (which binds `127.0.0.1`) continues working 100% seamlessly.
  5. Confirm `crates/rw-gui/src/modals/library.rs:55` (skipping favorite persistence under `pixeltest`) continues working cleanly via `is_pixeltest` helper gated behind the same loopback check.

---

## 9. Complete 15-Scenario Pixeldiff Verification Matrix & Target Thresholds

Run `scratch/w3-pixeldiff-matrix/run_matrix.mjs` (1280×720 CSS px, TurboWarp ref vs RustWarp) after Batch 12 (and after prior batches 1–11 land). Below are the **current baseline** (`084bf07`) vs **Batch 12 post-fix target thresholds**:

| # | Scenario | Viewport / DPR | Baseline `>16`% | Baseline Exact% | Batch 12 Target `>16`% | Key Improvements Driven by Batch 12 |
|---|---|---|---:|---:|---:|---|
| 1 | `default-light-red` | 1280×720 @ 1x | 1.87% | 3.88% | **≤ 1.35%** | Backpack border-box (`6.03% -> ≤0.5%`), Tab Bar 100% text opacity, Toggle single 1px divider, Sprite drop-shadow, Stage thumb inset shadow |
| 2 | `default-light-red-dpr2` | 1280×720 @ 2x | 1.35% | 2.61% | **≤ 0.85%** | DPR=2 `-0.5px` baseline fix (`menu_bar` `3.30% -> ≤1.3%`, `tabs` `1.90% -> ≤1.2%`), Backpack border-box |
| 3 | `dark-red` (`gui=dark`) | 1280×720 @ 1x | 1.69% | 4.21% | **≤ 1.15%** | Stage Header `Filter::IconGray` (`brightness(1.7)`), Sprite Info dark icons, Menu Bar `ui_black_transparent` dividers, Selected `Sprite1` white text (`P0-08`), Tab Bar 100% text |
| 4 | `dark-red-dark-blocks` | 1280×720 @ 1x | 1.99% | 4.20% | **≤ 1.45%** | Same Dark Mode chrome fixes + Dark Blocks hover/field contrast |
| 5 | `light-blue` (`accent=blue`) | 1280×720 @ 1x | 1.94% | **10.38%** | **≤ 1.35%** (Exact **≤ 4.0%**) | `hsl()` `#4C97FF` exact `(76,151,255)` (`menu_bar` exact `86.83% -> ≤3.5%`!), `tw-recolor` before grayscale in Stage Header |
| 6 | `light-purple` (`accent=purple`) | 1280×720 @ 1x | 1.91% | 4.34% | **≤ 1.35%** | Backpack border-box, Tab Bar 100% text, Toggle single divider |
| 7 | `light-hc` (`blocks=hc`) | 1280×720 @ 1x | 2.40% | 3.94% | **≤ 1.65%** | All 17 HC SVGs wired in `rw-blocks/render.rs` + HC black dropdown chevron (`geometry.rs`), Backpack border-box |
| 8 | `dark-hc` (`gui=dark, blocks=hc`) | 1280×720 @ 1x | 2.19% | 4.26% | **≤ 1.50%** | 17 HC SVGs + HC black chevron + Dark Mode `Filter::IconGray` + Selected `Sprite1` white text |
| 9 | `locale-ja` (`ja`) | 1280×720 @ 1x | 8.70% | 10.57% | **≤ 2.50%*** | *(Joint with i18n/blocks/sprite_info wide-locale batch)* + Tab Bar 100% text & Backpack border-box |
| 10 | `locale-ar` (`ar` RTL) | 1280×720 @ 1x | 14.88% | 22.81% | **≤ 3.50%*** | *(Joint with blocks RTL batch)* + 6 RTL icon mirrors (`P2-01`..`P2-06`), `"60 FPS"` bidi & `flow_rtl`, `[dir="rtl"] #question button` |
| 11 | `costumes-vector` | 1280×720 @ 1x | 1.17% | 6.42% | **≤ 0.85%** | Backpack border-box, Paint bottom-bar `line_height(24.0)` (`4.41% -> ≤1.2%`), Tab Bar 100% text |
| 12 | `costumes-bitmap` | 1280×720 @ 1x | 1.26% | 6.51% | **≤ 0.90%** | Same Paint fixes + Backpack border-box |
| 13 | `sounds` | 1280×720 @ 1x | 0.99% | 2.62% | **≤ 0.70%** | Backpack border-box, Sound editor `theme.text_primary`, Tab Bar 100% text |
| 14 | `stage-small` | 1280×720 @ 1x | 2.59% | 4.52% | **≤ 1.50%*** | *(Joint with small-stage `sprite_info` batch)* + Stage Header `Filter::IconGray` & single toggle divider + Backpack border-box |
| 15 | `stage-fullscreen` | 1280×720 @ 1x | 0.16% | 0.19% | **≤ 0.20%** | Unfullscreen button `Filter::IconGray` (Light & Dark), zero regression |

*\*Note: Scenarios 9 (`locale-ja`), 10 (`locale-ar`), and 14 (`stage-small`) also depend on non-Batch-12 i18n/RTL/small-stage layout fixes from earlier batches; if evaluated on Batch 12 in isolation, verify strict monotonic reduction on `tabs`, `backpack_bar`, `stage_header`, `menu_bar`, and `flyout` (HC).*

---

## 10. Verification & Sign-Off Commands

Once implemented, the Batch 12 implementer MUST run all of the following and verify zero regressions:

```sh
# 1. Native + wasm32 + clippy + unit tests (including new rw-theme hsl() & Filter tests)
cargo test --workspace
cargo clippy --workspace --all-targets
cargo build --target wasm32-unknown-unknown -p rw-app --lib
cargo build --target wasm32-unknown-unknown -p rw-app --lib --no-default-features

# 2. Rebuild web bundle
(cd web && npm run build)

# 3. Run Batch 12 automated verification suite (must pass 100%)
node /Users/dia/.t3/userdata/providers/antigravity/ac0a3dfd6dddb20962cecff6ee5fe65e19d3923be20e52c5ab52ff877f7e4c32/antigravity-acp/brain/23e24d56-666c-4673-a223-9fadcd9ecf4f/scratch/w3-verify-suite/verify_batches.mjs --suite=batch12

# 4. Run full 15-scenario pixeldiff matrix sweep
node /Users/dia/.t3/userdata/providers/antigravity/ac0a3dfd6dddb20962cecff6ee5fe65e19d3923be20e52c5ab52ff877f7e4c32/antigravity-acp/brain/23e24d56-666c-4673-a223-9fadcd9ecf4f/scratch/w3-pixeldiff-matrix/run_matrix.mjs

# 5. Verify tools/pixeldiff still captures cleanly with ?pixeltest=1 on 127.0.0.1
(cd tools/pixeldiff && node capture-rustwarp.mjs)
```

### Cross-Boundary Summary (per `AGENTS.md` / `docs/ownership.md`)
- `rw-theme`: `theme.rs` (`hsl()` `f32` rounding + icon filter helpers), `preferences.rs` (CSS var + stage block palette DOM bridge), `style.rs` (popup/tooltip frame visuals), `text.rs` & `text/web.rs` (DPR=2 baseline snap + Arabic/Hebrew/Emoji `line_metrics` script bucketing), `input.rs` (grapheme-cluster geometry & cursor snapping for ZWJ/combining marks).
- `web/`: `style.css` (CSS vars + RTL `#question button`), `monitors.js` (CSS var stage block palette + `list`/`pen`), `build.sh` (`--no-pixeltest` flag), `host.js` (loopback-only `pixeltest=1` guard).
- `rw-gui`: `stage_header/{icons.rs,controls.rs}`, `stage_header.rs`, `menu_bar.rs`, `menu_bar/dropdown.rs`, `target_pane/{selector_item.rs,stage_selector.rs,sprite_info.rs,sprite_list.rs,action_menu.rs,widgets.rs}`, `asset_list.rs`, `backpack.rs`, `modals/{frame.rs,alerts.rs,settings.rs,dialogs.rs,library.rs,data.rs,prompt.rs,custom_extension.rs,sound_recorder.rs,loader.rs}`.
- `rw-blocks`: `render.rs`, `geometry.rs`, `widgets.rs`, `widgets/procedure_dialog.rs`, `input.rs`, `lib.rs`, `special_fields.rs`, `addon_hooks.rs`.
- `rw-paint`: `toolbar.rs`.
- `rw-sound`: `editor/mod.rs`.
- `rw-addons`: `stage.rs`, `blocks.rs`, `paint.rs`, `settings_ui.rs`.
- `rw-app`: `Cargo.toml` (`pixeltest` feature), `lib.rs` (tab opacity + cursor + `SystemPreferenceListener` + `pixeltest` cfg), `pixel_test.rs` (loopback check).
