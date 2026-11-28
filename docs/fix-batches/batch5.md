# Batch 5 Architectural Spec & Exact-Diff Blueprint

Scope: Stage Overlays, Monitors, Modal/Popup Input Isolation, `editorDragStyle` / `playerOnly` / `setCloudEnabled`, `window.blur` Stuck-Drag Synthesis, Off-Stage Mouse Clamping & Stage Context Menu, Stage Geometry/Seams, and Stage Addons.

All line numbers verified against current HEAD of `/Users/dia/.t3/projects/rustwarp` and upstream reference `/Users/dia/.t3/projects/rustwarp/reference/scratch-gui/src` + `reference/scratch-vm/src`.

---

## 0. Cross-Boundary & Verification Notes (Read First)

1. **Additive cross-boundary changes (keep backward-compatible with native `NullRuntime` & tests):**
   - `crates/rw-core/src/lib.rs`:
     - Change `StageSizeMode` `#[default]` from `Large` to `Full` (line 25–28).
     - Add `Event::DismissPopups` variant (line 145+).
   - `crates/rw-bridge/src/lib.rs` & `crates/rw-bridge/src/web.rs`:
     - Add default no-op trait method `fn set_stage_input_blocked(&mut self, _modal_open: bool, _popup_open: bool, _popup_rects: &[[f32; 4]]) {}` on `Runtime` (line 14), implemented in `WebRuntime` with change-detection caching.
   - `crates/rw-theme/src/preferences.rs`:
     - Sync CSS custom properties (`--looks-secondary`, `--looks-transparent`, `--ui-modal-*`, `--input-background`, `--ui-black-transparent`, `--text-primary`, `--text-primary-transparent`, `--ui-white`) and `dir` attribute onto `document.documentElement` inside `apply_document(theme)` (line 222–251).
   - `crates/rw-blocks/src/layout.rs`:
     - Detect addon custom blocks (`procedures_call` whose `proccode` starts with `"\u{200B}\u{200B}"` or equals `"sa-pause"`) at line 929 to use the `"addons"` palette (`#29beb8` / `#3aa8a4`, already present in `crates/rw-blocks/data/palettes.json:69-74`), and strip `'\u{200B}'` when displaying `Token::Label` (lines 685, 710).
2. **Verification script color discrepancy alert (`verify_batches.mjs:2646-2652`):**
   - Upstream TurboWarp (`reference/scratch-gui/src/lib/themes/blocks/three.js:59`, `crates/rw-theme/src/blocks.rs:148`) defines `data_lists.primary = '#FF661A'` (`rgb(255, 102, 26)`).
   - `verify_batches.mjs:2646-2652` currently checks `#fc662c` (`rgb(252, 102, 44)`) with `Math.abs(b - 44) <= 10`, which accepts `b ∈ [34, 54]` and will reject `#FF661A` (`b = 26`). Either widen `verify_batches.mjs:2652` to accept `#FF661A` (`b ∈ [16, 54]`, `r >= 242`, `|g - 102| <= 10`) or confirm `#FF661A` vs `#FC662C` with the verifier suite owner before running `batch5`.
3. **Ask prompt bounding box check (`verify_batches.mjs:2715-2716`):**
   - The test measures `document.getElementById('question').getBoundingClientRect()` directly and asserts `question.top >= stage.top - 1` and `question.height <= stage.h + 1`.
   - Adding `overflow: hidden` ONLY to `#stage-overlays` clips visually but does **NOT** shrink `#question.getBoundingClientRect()`! `#question` itself MUST have `box-sizing: border-box; max-height: calc(100% - 1rem); display: flex; flex-direction: column; overflow: hidden;` with `#question label { overflow-y: auto; flex: 0 1 auto; min-height: 0; overflow-wrap: break-word; }` so its layout box stays strictly inside `#stage`.

---

## Workstream A: Modal & Popup Input Isolation + Foreground Popup Rect Blocking

### A1. Rust: Track Foreground Popups & Dismiss Signal
- **`crates/rw-core/src/lib.rs`**
  - Line 146 (`enum Event`): add `DismissPopups`.
- **`crates/rw-theme/src/lib.rs`** (or a tiny `popups` helper module in `crates/rw-theme/src/lib.rs`, since every UI crate `rw-gui`, `rw-blocks`, `rw-addons`, `rw-app` already depends on `rw-theme`):
  - Add 4 tiny functions backed by `egui::Context::data`:
    - `pub fn begin_frame_popups(ctx: &egui::Context, dismiss: bool)`: resets temp `Vec<egui::Rect>` at `Id::unique("rw_fg_popup_rects")` and sets `bool` at `Id::unique("rw_dismiss_popups") = dismiss`.
    - `pub fn register_foreground_popup(ctx: &egui::Context, rect: egui::Rect)`: pushes `rect` to `rw_fg_popup_rects`.
    - `pub fn foreground_popups(ctx: &egui::Context) -> Vec<[f32; 4]>`: reads `rw_fg_popup_rects` as `[r.min.x, r.min.y, r.width(), r.height()]`.
    - `pub fn popups_dismissed(ctx: &egui::Context) -> bool`: reads `rw_dismiss_popups`.
- **Popup registration & dismissal hook points (exact file:lines):**
  1. `crates/rw-gui/src/menu_bar.rs`:
     - Line 202 (before rendering): if `rw_theme::popups_dismissed(&ctx) { ms.close(); }`.
     - Lines 658 & 712: call `rw_theme::register_foreground_popup(&ctx, layout.rect)` and `rw_theme::register_foreground_popup(&ctx, sub_layout.rect)` when open.
  2. `crates/rw-gui/src/target_pane/sprite_info.rs`:
     - Line 526 (in `popover()`): if `rw_theme::popups_dismissed(&ctx) { close = true; }`.
     - Line 607 (after `area`): when `!close`, call `rw_theme::register_foreground_popup(&ctx, area.response.rect)` (blocks stage pointerdown/drag AND drops `#stage-overlays` behind the Direction Dial when the dial overlaps the stage!).
  3. `crates/rw-gui/src/target_pane/widgets.rs`:
     - Line 569 (in `show_context_menu()`): also close if `rw_theme::popups_dismissed(&ctx)`; when open, call `rw_theme::register_foreground_popup(&ctx, menu_rect)`.
  4. `crates/rw-blocks/src/widgets.rs`:
     - Line 1315 (field dropdown/editor `Area`) and block/workspace context menu `Area`: register `area.response.rect` via `rw_theme::register_foreground_popup`, and close if `rw_theme::popups_dismissed(ui.ctx())`.
  5. `crates/rw-addons/src/blocks.rs`:
     - Lines 643 (`find-bar` results) & 963 (middle-click insert popup): register `result.response.rect`, close if `rw_theme::popups_dismissed(ctx)`.
  6. `crates/rw-addons/src/stage.rs`:
     - Lines 475 & 546 (`Debugger` and `Gamepad settings` `egui::Window`s): call `rw_theme::register_foreground_popup(ctx, resp.response.rect)` on the returned `InnerResponse` so dragging Debugger/Gamepad over the stage never bleeds clicks to sprites or loses z-order to monitors.
- **`crates/rw-bridge/src/lib.rs` & `crates/rw-bridge/src/web.rs`**:
  - `crates/rw-bridge/src/lib.rs:14`: add `fn set_stage_input_blocked(&mut self, _modal_open: bool, _popup_open: bool, _popup_rects: &[[f32; 4]]) {}`.
  - `crates/rw-bridge/src/web.rs`:
    - Add `set_stage_input_blocked_fn: Option<js_sys::Function>` and `last_input_blocked: Option<(bool, bool, Vec<[i32; 4]>)>` on `WebRuntime` (lines 13–20, cached in `connect()` via `get_fn("setStageInputBlocked")`).
    - Implement `set_stage_input_blocked`: round rects to integer px for dedupe cache; only when `(modal_open, popup_open, rounded_rects)` changes, call `setStageInputBlocked.call3(&self.host, &JsValue::from_bool(modal_open), &JsValue::from_bool(popup_open), &JsValue::from_str(&rects_json))`.
- **`crates/rw-app/src/lib.rs`**:
  - In `RustWarpApp::pump_events()` (line 180): track `dismiss_popups: bool` when `Event::DismissPopups` arrives.
  - At start of `RustWarpApp::ui()` (after `pump_events`, line 485): call `rw_theme::begin_frame_popups(&ctx, dismiss_popups)`.
  - At end of `RustWarpApp::ui()` (right after `rw_gui::modals::show(...)` and `rt.set_stage_rect(...)`, line 755):
    ```rust
    let modal_open = state.modals.any_modal_open()
        || state.modals.loader.visible
        || self.addons.settings_visible(&ctx);
    let popup_rects = rw_theme::foreground_popups(&ctx);
    let popup_open = !popup_rects.is_empty();
    rt.set_stage_input_blocked(modal_open, popup_open, &popup_rects);
    ```

### A2. JS & CSS: Stage Overlay Z-Order, Input Suppression & Double-Popup Prevention
- **`web/host.js:522-566`**:
  - Add `setStageInputBlocked(modalOpen, popupOpen, popupRectsJson = '[]')` on `window.rustwarpHost`, parsing `popupRectsJson` (or accepting an array) and forwarding to `stage.setInputBlocked(Boolean(modalOpen), Boolean(popupOpen), rects)`.
- **`web/stage.js`**:
  - Maintain `let modalBlocked = false; let popupBlocked = false; let popupRects = [];`.
  - Helper `pointInPopupRects(clientX, clientY)`: returns `true` if any `[x, y, w, h]` in `popupRects` contains `(clientX, clientY)`.
  - Helper `anyPopupIntersectsStage()`: returns `true` if `rect` exists and any `[px, py, pw, ph]` in `popupRects` overlaps `[rect[0], rect[1], rect[2], rect[3]]`.
  - Helper `releaseAllKeys()`: flushes every entry in `pressedKeys` with `vm.postIOData('keyboard', {...key, isDown: false})` and clears `pressedKeys`.
  - Method `setInputBlocked(modalOpen, popupOpen, rects = [])`:
    - Track transition `const becameModal = modalOpen && !modalBlocked;` and `const becamePopup = popupOpen && !popupBlocked;`.
    - Update `modalBlocked`, `popupBlocked`, `popupRects`.
    - `overlays.classList.toggle('modal-blocked', modalBlocked);`
    - `overlays.classList.toggle('popup-over-stage', !modalBlocked && anyPopupIntersectsStage());`
    - If `becameModal`: `finishPress(press?.point, true)`, `releaseAllKeys()`, `monitors.closeMenu()`, `closeStageMenu()`, and if `eyedropper` call `setEyedropper(false)`.
    - If `becamePopup`: `monitors.closeMenu()`, `closeStageMenu()` (prevents double-popups!).
  - Also re-evaluate `overlays.classList.toggle('popup-over-stage', ...)` inside `setRect()` (line 281).
  - Gate all stage listeners in `web/stage.js`:
    - `pointerdown` (line 132): if `modalBlocked` return; if `popupBlocked` (either inside a popup rect OR clicking stage to dismiss an open egui popup) return! (So clicking outside a menu/dial closes the egui popup WITHOUT firing `when this sprite clicked` or dragging a sprite!)
    - `pointermove` (line 151): if `modalBlocked` return; if `!press && pointInPopupRects(event.clientX, event.clientY)` return.
    - `dblclick` (line 174): if `modalBlocked || popupBlocked` return.
    - `wheel` (line 180): if `modalBlocked || popupBlocked || pointInPopupRects(event.clientX, event.clientY)` return.
    - `contextmenu` (line 185): if `modalBlocked || popupBlocked` return.
    - `keydown` (line 191): if `modalBlocked` return! (Prevents Space / arrow / letter keys inside Advanced Settings, Libraries, Prompts, etc. from leaking to `scratch-vm`!)
  - DOM overlay click -> dismiss egui popups:
    - Pass `dismissPopups = () => emit('dismissPopups')` into `connectMonitors(...)` and call it on `#question` `pointerdown` and in `monitors.js` on `.monitor` `pointerdown` and `contextmenu` (only when `popupBlocked` or unconditionally — emitting `dismissPopups` when `popupBlocked` is zero-cost when idle!).
- **`web/style.css:39-44`**:
  - Add rules:
    ```css
    #stage-overlays.modal-blocked,
    #stage-overlays.popup-over-stage {
        z-index: 0;
        pointer-events: none;
    }
    #stage-overlays.modal-blocked *,
    #stage-overlays.popup-over-stage * {
        pointer-events: none !important;
    }
    ```
  - Result: When any modal is open, `#stage-overlays` drops below `#rustwarp-canvas` (`z-index: 1`), so opaque modal boxes cleanly cover monitors, `elementFromPoint` hits `#rustwarp-canvas`, monitors cannot be hovered/dragged, and translucent modal backdrops still tint the stage cleanly. When a foreground popup (like Direction Dial or Debugger window) overlaps the stage, it sits cleanly ABOVE monitors and receives pointer events directly.

---

## Workstream B: `editorDragStyle` + `host.playerOnly` + `host.setCloudEnabled` End-to-End

- **`web/editor-actions.js`**:
  - Lines 28, 50, 149–153: add `setCloudEnabled(enabled, persist = false)`:
    ```js
    function setCloudEnabled(enabled, persist = false) {
        cloudEnabled = Boolean(enabled);
        if (!cloudEnabled) vm.setCloudProvider(null);
        if (persist) writePreference(CLOUD_KEY, cloudEnabled);
        emit('cloudVariablesChanged', {enabled: cloudEnabled});
    }
    ```
    Use `setCloudEnabled(!cloudEnabled, true)` in `'tw.toggleCloudVariables'` and return `setCloudEnabled` on the `editorActions(...)` return object (line 125).
- **`web/host.js`**:
  - Line 275–281: also detect initial fullscreen route (`isFullscreenInit` matching `crates/rw-app/src/url_params.rs:64-72`: `/fullscreen`, `/fullscreen.html`, `#fullscreen`, `?fullscreen`).
  - Track `let playerOnly = isPlayerOnly;`.
  - Right after `const stage = connectStage(...)` (line 252 -> move after `isPlayerOnly` computation at line 281, OR call immediately at line 293):
    `stage.setEditorDragStyle(!isPlayerOnly && !isFullscreenInit);`
    (Fixes `?player=1` and `?embed` on frame 0 before WASM even boots!)
  - Line 411 (`raw['tw.setInEditor']`):
    ```js
    'tw.setInEditor': inEditor => {
        const isEditor = Boolean(inEditor);
        playerOnly = !isEditor;
        vm.setInEditor(isEditor);
        window.rustwarpHost.addons?.setEditorMode?.(isEditor);
    },
    ```
  - Line 432 (`raw.setEditorDragStyle`):
    ```js
    setEditorDragStyle: enabled => {
        stage.setEditorDragStyle(Boolean(enabled));
    },
    ```
    (Separates drag style from `addons.setEditorMode`! Fullscreen-from-Editor disables `editorDragStyle` without flipping `playerOnly`.)
  - Line 522 (`window.rustwarpHost`): expose:
    ```js
    get playerOnly() { return playerOnly; },
    setCloudEnabled: enabled => editor.setCloudEnabled(enabled, false),
    ```
    (Note: `editor` is created at line 322 before `window.rustwarpHost` at line 522, so `editor.setCloudEnabled` is in scope and ready before `addons.installAddons` runs in `web/main.js:146`!)
- **`crates/rw-app/src/lib.rs`**:
  - Add fields `last_editor_drag_style: Option<bool>` and `last_in_editor: Option<bool>` to `RustWarpApp` (line 77, init `None` at line 108).
  - In `RustWarpApp::ui()` (right after `rt.set_stage_rect(state.stage_rect);` at line 755):
    ```rust
    let in_editor = !state.player_only && !state.embedded;
    let editor_drag_style = in_editor && !state.fullscreen;
    if self.last_in_editor != Some(in_editor) {
        self.last_in_editor = Some(in_editor);
        rt.send(rw_core::Command::Raw {
            method: "tw.setInEditor".into(),
            args_json: format!("[{in_editor}]"),
        });
    }
    if self.last_editor_drag_style != Some(editor_drag_style) {
        self.last_editor_drag_style = Some(editor_drag_style);
        rt.send(rw_core::Command::Raw {
            method: "setEditorDragStyle".into(),
            args_json: format!("[{editor_drag_style}]"),
        });
    }
    ```
  - Check `crates/rw-gui/src/menu_bar.rs:1063-1066` ("See inside"): already sets `state.player_only = false; state.has_started = true;` and sends `tw.setInEditor [true]`; `RustWarpApp::ui` now automatically follows up with `setEditorDragStyle [true]` (unless `state.fullscreen`)!

---

## Workstream C: Universal Drag-Release Synthesis (`web/main.js`)

- **`web/main.js`**:
  - Add `installDragReleaseGuards(canvas)` and call it next to `installKeyboardGuards(canvas, isAddonsPage)` at line 125.
  - Implementation:
    ```js
    function installDragReleaseGuards(canvas) {
        let downButtons = 0;
        let lastX = 0;
        let lastY = 0;
        let lastPointerId = 1;
        let synthesizing = false;

        const release = () => {
            if (!downButtons || synthesizing) return;
            const prevButtons = downButtons;
            downButtons = 0;
            synthesizing = true;
            try {
                // Release each primary/middle/right button that was held.
                for (const [mask, button] of [[1, 0], [4, 1], [2, 2]]) {
                    if (!(prevButtons & mask)) continue;
                    const common = {
                        bubbles: true,
                        cancelable: true,
                        clientX: lastX,
                        clientY: lastY,
                        button,
                        buttons: 0,
                    };
                    if (typeof PointerEvent === 'function') {
                        canvas.dispatchEvent(new PointerEvent('pointerup', {
                            ...common,
                            pointerId: lastPointerId,
                            isPrimary: true,
                        }));
                    }
                    canvas.dispatchEvent(new MouseEvent('mouseup', common));
                }
                window.rustwarpHost?.notify?.();
            } finally {
                synthesizing = false;
            }
        };

        canvas.addEventListener('pointerdown', e => {
            if (synthesizing) return;
            downButtons |= e.buttons || (1 << (e.button === 1 ? 2 : e.button === 2 ? 1 : 0));
            lastX = e.clientX;
            lastY = e.clientY;
            lastPointerId = e.pointerId;
        }, true);
        canvas.addEventListener('mousedown', e => {
            if (synthesizing) return;
            downButtons |= e.buttons || (1 << (e.button === 1 ? 2 : e.button === 2 ? 1 : 0));
            lastX = e.clientX;
            lastY = e.clientY;
        }, true);
        window.addEventListener('pointermove', e => {
            if (synthesizing) return;
            lastX = e.clientX;
            lastY = e.clientY;
            if (downButtons && e.buttons === 0) release();
        }, true);
        window.addEventListener('mousemove', e => {
            if (synthesizing) return;
            lastX = e.clientX;
            lastY = e.clientY;
            if (downButtons && e.buttons === 0) release();
        }, true);
        window.addEventListener('pointerup', e => {
            if (!synthesizing) downButtons = e.buttons ?? 0;
        }, true);
        window.addEventListener('mouseup', e => {
            if (!synthesizing) downButtons = e.buttons ?? 0;
        }, true);
        window.addEventListener('pointercancel', release, true);
        window.addEventListener('blur', release);
        document.addEventListener('visibilitychange', () => {
            if (document.hidden) release();
        });
    }
    ```
  - Why this works cleanly: dispatching `pointerup` + `mouseup` on `canvas` with `bubbles: true` reaches BOTH `canvas`-scoped and `window`-scoped `eframe` listeners in one pass, uses `synthesizing` to avoid recursion, and wakes `eframe` via `rustwarpHost.notify()`.

---

## Workstream D: Off-Stage Mouse Clamping & Stage Right-Click `"Save image as..."`

- **`web/stage.js:151-166`** (Off-stage clamping):
  - Current line 157:
    `if (!point || (press ? event.pointerId !== press.id : !inside(point))) return;`
  - Replace with:
    ```js
    if (modalBlocked || !point) return;
    if (press && event.pointerId !== press.id) return;
    if (!press && pointInPopupRects(event.clientX, event.clientY)) return;
    ```
  - `vm.postIOData('mouse', point)` now fires even when the pointer moves outside the stage bounds; `scratch-vm/src/io/mouse.js:68-80` clamps `x` to `[-stageWidth/2, stageWidth/2]` (`-240..240`) and `y` to `[-stageHeight/2, stageHeight/2]` (`-180..180`), matching `reference/scratch-gui/src/containers/stage.jsx:202-243`!
- **`web/stage.js:185-189`** (Stage right-click `"Save image as..."`):
  - Create a lightweight context menu element `stageMenu` (`className = 'monitor-menu'`, `role = 'menu'`, `hidden = true`, appended to `document.body`), closed on outside `pointerdown`, `Escape`, `setInputBlocked`, and `setRect(null)`.
  - On `contextmenu`:
    ```js
    document.addEventListener('contextmenu', event => {
        if (modalBlocked || popupBlocked) return;
        const point = coordinates(event);
        if (!inside(point) || event.target !== editorCanvas) return;
        event.preventDefault();
        if (vm.runtime.ioDevices.mouse.usesRightClickDown) return;
        monitors.closeMenu();
        dismissPopups();
        openStageMenu(event.clientX, event.clientY);
    }, true);
    ```
  - `"Save image as..."` item action:
    ```js
    renderer.requestSnapshot(dataUrl => {
        const a = document.createElement('a');
        a.href = dataUrl;
        a.download = 'stage.png';
        a.click();
    });
    ```

---

## Workstream E: Stage Overlays, Monitor Layout, List Monitors, Labels/Colors, Rounding, Slider Range, Ask Prompt

### E1. New Module `web/monitor-layout.js`
Port `reference/scratch-gui/src/reducers/monitor-layout.js` (lines 148–246) cleanly into a stateful helper `createMonitorLayout()`:
- Constants: `PADDING = 5`, `SCREEN_WIDTH = 400`, `SCREEN_HEIGHT = 300`, `SCREEN_EDGE_BUFFER = 40`.
- Methods:
  - `reset()` — called on `vm.runtime.on('PROJECT_LOADED', ...)`.
  - `has(id)` / `add(id, x, y, w, h, savePosition)` / `move(id, x, y)` / `resize(id, w, h)` / `remove(id)`.
  - `getInitialPosition(id, eltWidth, eltHeight)`:
    - Returns `savedMonitorPositions[id]` if previously moved by user.
    - Otherwise builds sorted `endXs = [0, ...Math.ceil(m.lowerEnd.x / 50) * 50]` and `endYs = [0, ...Math.ceil(m.lowerEnd.y)]`, scans column-by-column `(x of endXs, y of endYs)` for first non-intersecting rect within `(SCREEN_WIDTH, SCREEN_HEIGHT)` (with `planB` fallback before `SCREEN_EDGE_BUFFER`, and `planC` random fallback).
- Wire into `web/monitors.js:218-229`:
  - After updating content/size of a newly visible monitor with `x === null || y === null` (so `offsetWidth`/`offsetHeight` are measured accurately!), call `const pos = layout.getInitialPosition(monitor.id, view.element.offsetWidth || 100, view.element.offsetHeight || 24);`, apply `x = pos.upperStart.x; y = pos.upperStart.y;`, `layout.add(monitor.id, x, y, w, h, false)`, and `vm.runtime.requestUpdateMonitor({id: monitor.id, x, y})`.
  - If `x !== null && y !== null` and `!layout.has(monitor.id)`, call `layout.add(monitor.id, x, y, w, h, true)`.
  - On drag end: `layout.move(id, x, y)`. On list resize end: `layout.resize(id, w, h)`. On hide: `layout.remove(id)`.

### E2. 13+ Missing Built-in & Extension Monitor Labels/Colors + 6-Decimal Rounding & `-0` (`web/monitors.js`)
- Replace `COLORS` & `LABELS` (lines 4–24) with full TurboWarp `opcode-labels.js` + `monitor-adapter.js` + `tw-safe-stringify.js` parity:
  - `COLORS`:
    ```js
    const COLORS = {
        motion: '#4C97FF',
        looks: '#9966FF',
        sound: '#CF63CF',
        sensing: '#5CB1D6',
        data: '#FF8C1A',
        list: '#FF661A',      // NOTE: see §0.2 regarding verify_batches.mjs #fc662c check
        extension: '#0FBD8C',
    };
    ```
  - `resolveOpcode(vm, monitor)`:
    1. First check `vm.runtime.getLabelForOpcode?.(monitor.opcode)` -> `{label, category, labelFn}` (handles all extension monitors with `category: 'extension'` and `"<ExtName>: <block text>"`).
    2. Built-in `OPCODE_MAP` matching `reference/scratch-gui/src/lib/opcode-labels.js:157-266`:
       - `motion_xposition` (`motion`, `'x position'`)
       - `motion_yposition` (`motion`, `'y position'`)
       - `motion_direction` (`motion`, `'direction'`)
       - `looks_size` (`looks`, `'size'`)
       - `looks_costumenumbername` (`looks`, `p => p?.NUMBER_NAME === 'number' ? 'costume number' : 'costume name'`)
       - `looks_backdropnumbername` (`looks`, `p => p?.NUMBER_NAME === 'number' ? 'backdrop number' : 'backdrop name'`)
       - `looks_backdropname` (`looks`, `'backdrop name'`)
       - `data_variable` (`data`, `p => p?.VARIABLE ?? ''`)
       - `data_listcontents` (`list`, `p => p?.LIST ?? ''`)
       - `sound_volume` (`sound`, `'volume'`)
       - `sound_tempo` (`sound`, `'tempo'`)
       - `sensing_answer` (`sensing`, `'answer'`)
       - `sensing_mousedown` (`sensing`, `'mouse down?'`)
       - `sensing_mousex` (`sensing`, `'mouse x'`)
       - `sensing_mousey` (`sensing`, `'mouse y'`)
       - `sensing_loudness` (`sensing`, `'loudness'`)
       - `sensing_username` (`sensing`, `'username'`)
       - `sensing_current` (`sensing`, `p => CURRENT_LABELS[String(p?.CURRENTMENU ?? '').toLowerCase()] ?? ''` for `year`, `month`, `date`, `dayofweek` -> `'day of week'`, `hour`, `minute`, `second`)
       - `sensing_timer` (`sensing`, `'timer'`)
       - `sensing_dayssince2000` (`sensing`, `'days since 2000'`)
       - `sensing_online` (`sensing`, `'online?'`)
    3. Fallback: `{category: 'extension', label: monitor.opcode}`.
    4. Set `--monitor-color` from `COLORS[category] ?? COLORS.extension`.
    5. Prefix `${monitor.spriteName}: ${label}` when `monitor.spriteName` is truthy.
  - Value formatting (`safeStringify` + 6-decimal rounding):
    ```js
    function safeStringify(input) {
        if (typeof input === 'object' && input !== null) {
            const seen = new WeakSet();
            return JSON.stringify(input, (_, v) => {
                if (typeof v === 'object' && v !== null) {
                    if (seen.has(v)) return Array.isArray(v) ? '[...]' : '{...}';
                    seen.add(v);
                }
                return v;
            });
        }
        if (Object.is(input, -0)) return '-0';
        return `${input}`;
    }
    function formatMonitorValue(value) {
        if (typeof value === 'number' && !Object.is(value, -0)) {
            value = Number(value.toFixed(6));
        }
        return safeStringify(value);
    }
    ```
    Use `formatMonitorValue(monitor.value)` at line 250! (`1.2999999999999998` -> `"1.3"`, `-0` -> `"-0"`).

### E3. Full Virtualized Interactive List Monitors (`web/monitors.js` + `web/style.css`)
Replace the `<ol><li>` list monitor implementation (`web/monitors.js:162-181, 234-249` & `web/style.css:108-140`) with virtualized interactive DOM matching `reference/scratch-gui/src/components/monitor/{list-monitor.jsx,list-monitor-scroller.jsx,monitor.css}` and `containers/list-monitor.jsx`:
- **DOM structure** inside `.monitor[data-mode="list"]`:
  - `.monitor-list-header` (label text, white bg, bottom border)
  - `.monitor-list-body` (scrollable viewport, `flex: 1; min-height: 0; overflow-y: auto; overflow-x: hidden; position: relative;`)
    - `.monitor-list-empty` (`(empty)`, shown when `values.length === 0`)
    - `.monitor-list-spacer` (`height: ${values.length * 24}px; position: relative;`) containing ONLY the visible slice `[startIdx..endIdx]` (overscan 4 rows, `ROW_HEIGHT = 24`):
      - `.monitor-list-row` (`position: absolute; left: 0; right: 0; top: ${i * 24}px; height: 24px; display: flex; align-items: center; padding: 2px; box-sizing: border-box;`)
        - `.monitor-list-index` (`${i + 1}`)
        - `.monitor-list-value` (`background: var(--monitor-color, #FF661A); color: #fff; border: 1px solid rgb(0 0 0 / 15%); border-radius: 0.25rem; flex: 1; min-width: 40px; height: 22px; overflow: hidden;`)
          - When not editing: `.monitor-list-value-inner` (`safeStringify(values[i])`, `padding: 3px 5px; white-space: pre; overflow: hidden; text-overflow: ellipsis; user-select: text;`)
          - When `draggable && activeIndex === i`: `.monitor-list-input-wrap` containing `<input class="monitor-list-input no-drag">` + `<button type="button" class="monitor-list-remove no-drag" aria-label="Remove item">✖︎</button>`.
  - `.monitor-footer` (`display: flex; justify-content: space-between; align-items: center;`):
    - `<button type="button" class="monitor-list-add no-drag" aria-label="Add item">+</button>` (hidden/disabled when `!draggable`)
    - `<span class="monitor-list-length">length ${values.length}</span>`
    - `<div class="monitor-list-resize no-drag" aria-label="Resize list">=</div>` (hidden/disabled when `!draggable`)
- **Interactions** (exact `containers/list-monitor.jsx` parity):
  - **Virtual scroll**: `body.addEventListener('scroll', () => renderVisibleRows(view))`; re-render only visible window `[Math.max(0, Math.floor(scrollTop / 24) - 4), Math.min(len, Math.ceil((scrollTop + bodyH) / 24) + 4)]` so 200k-item lists stay 60fps.
  - **Inline edit**: click `.monitor-list-value` (when `draggable`) activates `activeIndex = i`, focuses & selects `<input>`.
    - `blur` commits if changed (`vm.setVariableValue(owner.id, monitor.id, copy)` + `emitProjectChanged()`).
    - `Tab` / `Shift+Tab` / `ArrowUp` / `ArrowDown`: commit and wrap to `(i ± 1 + len) % len`, scrolling into view.
    - `Enter` / `Shift+Enter`: commit and insert `''` below (`+1`) or above (`+0`), activating new row.
    - `✖︎` (`pointerdown` / `mousedown` with `preventDefault` + `stopPropagation` ahead of blur): splice item out, keep `activeIndex = Math.min(newLen - 1, activeIndex)` (or `null` if empty).
  - **`+` button**: appends `''`, scrolls to bottom, activates new last row for immediate typing.
  - **`=` resize handle**: `pointerdown` captures pointer, scales `(dx, dy)` by `nativeWidth / containerRect.width` and `nativeHeight / containerRect.height`, clamps `width ∈ [100, nativeWidth]`, `height ∈ [60, nativeHeight]`, updates `element.style.width/height` + re-renders visible rows live, and on `pointerup`/`lostpointercapture` calls `change(monitor, {width, height})` + `layout.resize(...)`.
  - **Drag exclusion**: `pointerdown` on `.monitor` ignores `event.target.closest('.no-drag, input, button, .monitor-list-body')` (so dragging only works on header/footer background, not inside scrollable body or buttons).

### E4. Slider Range Modal & Slider Step (`web/monitors.js` + `web/style.css` + `crates/rw-theme/src/preferences.rs`)
- **`web/monitors.js:255`**: change `view.slider.step = monitor.isDiscrete ? '1' : 'any';` -> `view.slider.step = monitor.isDiscrete ? '1' : '0.01';`.
- **`web/monitors.js:54-82`** (`sliderRange`):
  - Header with close `×` button:
    ```html
    <header>
      <span class="monitor-range-title">Change slider range</span>
      <button type="button" class="monitor-range-close" aria-label="Close">×</button>
    </header>
    ```
  - Footer buttons: make Cancel `type="button"` (NEVER default submit!) and OK `type="submit" value="ok"` so pressing `Enter` in either `<input>` submits `dialog.returnValue === 'ok'`!
  - Wire Cancel & close `×` buttons to `dialog.close('cancel')`.
  - Allow clicking the dialog backdrop (`event.target === dialog`) to call `dialog.close('cancel')`.
  - Focus & select `min` input on open; call `dismissPopups()` when opening.
- **`crates/rw-theme/src/preferences.rs:222-251`** (`apply_document`):
  - Set CSS custom properties on `document.documentElement.style` for every `Theme::apply`:
    - `--looks-secondary`, `--looks-transparent`, `--ui-modal-overlay`, `--ui-modal-background`, `--ui-modal-foreground`, `--ui-modal-header-background`, `--ui-modal-header-foreground`, `--input-background`, `--ui-black-transparent`, `--text-primary`, `--text-primary-transparent`, `--ui-white`.
  - Also sync `document.documentElement.setAttribute("dir", if rw_i18n::is_rtl() { "rtl" } else { "ltr" })` in `web/host.js` `'tw.setLocale'` (line 410, 478) AND on startup in `crates/rw-app/src/lib.rs` / `crates/rw-gui/src/menu_bar.rs:873` (via a tiny `sync_document_dir()` helper or inside `tw.setLocale` using RTL locale list `['ar','ckb','fa','he']`).
- **`web/style.css:174-221`**: replace hardcoded light/red colors in `.monitor-range` and `.monitor-menu` with theme CSS variables (`var(--ui-modal-background, white)`, `var(--ui-modal-foreground, #575e75)`, `var(--ui-modal-header-background, #ff4c4c)`, `var(--ui-modal-header-foreground, white)`, `var(--ui-modal-overlay, rgb(255 76 76 / 90%))`, `var(--input-background, white)`, `var(--looks-secondary, #ff4c4c)`, `var(--ui-black-transparent, rgb(0 0 0 / 15%))`).

### E5. `#stage-overlays` Overflow Clipping & Ask Prompt Accent + RTL (`web/index.html`, `web/style.css`)
- **`web/index.html:16-22`**: wrap `<input id="answer">` and `<button type="submit">` inside `<div class="question-input">` (matching `reference/scratch-gui/src/components/question/question.jsx` so the submit button stays pinned to the input row even when `<label>` wraps/scrolls!).
- **`web/style.css`**:
  - Line 39 (`#stage-overlays`): add `overflow: hidden; border-radius: 0.5rem;` (and sync `overlays.style.borderRadius` alongside `stage.style.borderRadius` in `web/addons/index.js:163` for `remove-curved-stage-border`!).
  - Lines 222–269 (`#question`, `#answer`, `#question button`):
    ```css
    #question {
        position: absolute;
        inset: auto 0 0;
        box-sizing: border-box;
        max-height: calc(100% - 1rem);
        display: flex;
        flex-direction: column;
        overflow: hidden;
        margin: 0.5rem;
        border: 2px solid rgb(0 0 0 / 15%);
        border-radius: 0.5rem;
        padding: 1rem;
        background: white;
        color: #575e75;
        pointer-events: auto;
    }
    #question label {
        display: block;
        flex: 0 1 auto;
        min-height: 0;
        overflow-y: auto;
        overflow-wrap: break-word;
        font-size: 0.75rem;
        font-weight: bold;
    }
    .question-input {
        position: relative;
        flex-shrink: 0;
        display: flex;
    }
    #answer {
        box-sizing: border-box;
        width: 100%;
        height: 2rem;
        padding: 0 2rem 0 0.75rem;
        border: 1px solid rgb(0 0 0 / 15%);
        border-radius: 1rem;
        background: white;
        color: #575e75;
    }
    [dir="rtl"] #answer { padding: 0 0.75rem 0 2rem; }
    #answer:focus {
        outline: none;
        box-shadow: 0 0 0 3px var(--looks-transparent, rgb(255 77 77 / 35%));
    }
    #question button {
        position: absolute;
        top: 0.25rem;
        right: 0.25rem;
        width: 1.5rem;
        height: 1.5rem;
        border: 0;
        border-radius: 100%;
        color: white;
        background: var(--looks-secondary, #ff4c4c);
        cursor: pointer;
        display: grid;
        place-content: center;
    }
    [dir="rtl"] #question button { right: auto; left: 0.25rem; }
    ```

---

## Workstream F: Stage Geometry, Centering, Fullscreen/DPR Seams & `<1024×640` Scrollability

- **`crates/rw-core/src/lib.rs:23-31`**:
  - Move `#[default]` from `StageSizeMode::Large` to `StageSizeMode::Full` (matches `reference/scratch-gui/src/reducers/stage-size.js:6`).
- **`crates/rw-app/src/lib.rs`**:
  1. **Narrow custom stage horizontal centering (`360×360`)** (lines 311–318 & `show_player` line 907):
     - In `Layout::new_with_options`:
       ```rust
       let frame_w = stage_width + STAGE_BORDER * 2.0;
       let stage_offset_x = ((stage_wrapper.width() - frame_w) / 2.0).max(0.0).floor();
       let stage_frame = Rect::from_min_size(
           pos2(stage_wrapper.min.x + stage_offset_x, stage_header.max.y),
           vec2(frame_w, stage_height + STAGE_BORDER * 2.0),
       );
       ```
     - In `show_player` (line 907):
       ```rust
       let frame_w = width + 2.0;
       let frame_x = (menu.min.x + (menu.width() - frame_w) / 2.0).floor();
       let frame = Rect::from_min_size(pos2(frame_x, menu.bottom()), vec2(frame_w, height + 2.0));
       ```
     - Add unit test `layout_narrow_custom_stage_centers_horizontally` for `360×360` at `1280×720` (`stage_wrapper.width() == 482`, `stage_frame.width() == 362`, `stage_offset_x == 60.0`).
  2. **Fullscreen / Embed / Player `.floor()` `.5px` seam fix** (lines 842, 851, 902, 1109, 1121):
     - In `show_fullscreen` (lines 1108–1128) and `show_embed` (lines 841–858):
       ```rust
       let frame_w = stage_width + STAGE_BORDER * 2.0;
       let frame_x = ((viewport.width() - frame_w) / 2.0).floor();
       let menu_rect = Rect::from_min_size(
           pos2(frame_x + STAGE_BORDER, viewport.min.y),
           vec2(stage_width, HEADER_HEIGHT),
       );
       let frame = Rect::from_min_size(
           pos2(frame_x, wrapper.min.y + FULLSCREEN_STAGE_PADDING),
           vec2(frame_w, stage_height + STAGE_BORDER * 2.0),
       );
       ```
     - In `show_player` (line 902): `((viewport.width() - stage_col_w) / 2.0).floor()`.
  3. **Fractional DPR 1.25 / 1.5 `paint_stage_ring` seam fix** (lines 1172–1309):
     - Root cause: `painter.rect_filled(strip, 0.0, color)` snaps to physical pixels while `paint_stage_ring` and `paint_rounded_corner_masks` build raw `Mesh` vertices at unsnapped logical coordinates, creating 1-device-pixel transparent seams at DPR 1.25 / 1.5.
     - Fix in `paint_stage_surround` (line 1172):
       - Compute `let ppp = ui.ctx().pixels_per_point();` and `let fractional = (ppp - ppp.round()).abs() > 1e-3;`.
       - Expand the outer boundary of `paint_rounded_corner_masks` and `paint_stage_ring` by `let bleed = if fractional { 1.0 / ppp } else { 0.0 };` into the opaque `strips` (same opaque `color`, so zero visual change at DPR 1.0 and 2.0, and complete seam elimination at DPR 1.25 / 1.5!).
       - In `paint_stage_ring`, take `outer_bleed: f32` and `inner_bleed: f32`:
         - Shift outer straight edges outward by `outer_bleed` (clamped inside `area`) and outer corner arc radii by `+outer_bleed` (or overlap strips inward by `0.5 / ppp` only outside corners — shifting the 4 straight quads & corner mask outer corners by `outer_bleed` is exact and never encroaches on the stage interior!).
         - For the inner edge against `#stage` at fractional DPR (`inner_bleed = if fractional { 0.5 / ppp } else { 0.0 }`), expand `width` to `STAGE_BORDER + inner_bleed` so no subpixel gap opens between the ring and the browser-composited `#stage` canvas.
  4. **`<1024×640` scrollability** (lines 550–718):
     - Compute `min_w = PAGE_MIN_WIDTH + (custom.width - FIXED_WIDTH).max(0.0)` and `min_h = PAGE_MIN_HEIGHT + (custom.height - metrics::STAGE_HEIGHT).max(0.0)`.
     - When `viewport.width() >= min_w && viewport.height() >= min_h`: keep the exact zero-overhead direct layout path (preserves 1280×720 pixel parity!).
     - When `viewport.width() < min_w || viewport.height() < min_h`: wrap editor rendering in `egui::ScrollArea::both().id_salt("rw_page_scroll").auto_shrink([false, false]).show(ui, |ui| { ... })` allocating exact content size `vec2(page_w, page_h)` and constructing `Layout::new_with_options(content_rect, ...)`:
       - `layout.stage_rect` is automatically in screen coordinates (egui shifts `content_rect.min` by `-scroll_offset`), so `state.stage_rect = Some(rect_to_array(layout.stage_rect))` moves the DOM `#stage` in lockstep!
       - Clip `stage_rect` visibility if scrolled completely off-screen (`layout.stage_rect.intersects(viewport)`).

---

## Workstream G: Stage Addons

### G1. `disable-stage-drag-select`
- **`web/addons/index.js`**:
  - Register `scripts.set("disable-stage-drag-select", ({ addon }) => { ... })` mirroring `reference/scratch-gui/src/addons/addons/disable-stage-drag-select/userscript.js`:
    - Track `let shiftPressed = false;` on `document.addEventListener("pointerdown", e => { shiftPressed = e.shiftKey; }, true)`.
    - Track `let vmRunning = false;` via `vm.on("PROJECT_RUN_START", () => { vmRunning = true; })`, `vm.on("PROJECT_RUN_STOP", () => { vmRunning = false; })`, `vm.runtime.on("PROJECT_LOADED", () => { vmRunning = false; })`.
    - Helper `allowDrag = () => addon.self.disabled || shiftPressed || (addon.settings.get("drag_while_stopped") && !vmRunning)`.
    - Wrap `vm.stopDrag`: when `!allowDrag()`, temporarily stub `this.setEditingTarget = () => {}` around `oldStopDrag.call(this, ...args)` (restoring in `finally`).
    - Wrap `vm.getTargetIdForDrawableId`: when `!allowDrag()`, if `target && !target.draggable` return `null`.

### G2. `hide-stage` (Unhide on Size Click + Toggle Group + Clear Hidden on Disable)
- **`crates/rw-addons/src/lib.rs:235-245`**:
  - In `before_frame`, after syncing `self.active`: `if !self.active.enabled("hide-stage") { self.stage.hide = false; }` (make `hide` `pub(crate)` on `StageAddons`).
- **`crates/rw-gui/src/stage_header.rs:301-398`**:
  - When `addons.active().enabled("hide-stage")` is true, include the Hide Stage button **INSIDE** the `stage-size-toggle-group` at index `0` (before Small, Large, Full — matching `reference/scratch-gui/src/addons/addons/hide-stage/userscript.js:81`):
    - Total buttons in `group_rect`: `[Hide (optional), Small, Large (optional), Full]`, sharing one `ui_white` rounded `group_rect` with outer `RADIUS = 4` corners on `visual_index == 0` and `visual_index + 1 == count`.
    - Hide button state: `selected = stage_hidden`; clicking toggles `addons.set_stage_hidden(!stage_hidden)`.
    - Small / Large / Full button state: `selected = !stage_hidden && state.stage_size == *mode`; clicking sets `state.stage_size = *mode` **AND** calls `addons.set_stage_hidden(false)`!
    - Hide button icon uses `Filter::Accent` when `stage_hidden` else `Filter::Gray` (recolor `hide-stage.svg` `#855cd6` -> `theme.looks_secondary`, or add `Icon::HideStage` in `stage_header/icons.rs`, flipping with `flip_toggle_icons` for `editor-stage-left` / RTL!).
  - Remove `hide_width` and `addons.show_stage_hide_button(...)` from the separate `tools` row at lines 379–397.

### G3. `mouse-pos` & `clones` in Fullscreen-from-Editor
- **`crates/rw-gui/src/stage_header.rs:197-203`**:
  - Change:
    ```rust
    let mode = if layout.embedded {
        ProjectMode::Embedded
    } else if state.player_only {
        ProjectMode::Player
    } else {
        ProjectMode::Editor
    };
    ```
  - Now Fullscreen entered from Editor passes `ProjectMode::Editor`, so both `mouse-pos` and `clones` (even with `projectpage: false`) render in the fullscreen header, while Fullscreen entered from `?player=1` passes `ProjectMode::Player`.

### G4. `debugger` (10-Point Full Parity)
- **`web/addons/upstream/addons/debugger/module.js`**:
  - Guard null `audioEngine` in all 4 places:
    - Line 114: `return vm.runtime.audioEngine?.audioContext?.suspend?.();`
    - Line 131: `return vm.runtime.audioEngine?.audioContext?.resume?.();`
    - Line 336: `const audioContext = vm.runtime.audioEngine?.audioContext; if (audioContext) { ... }`
    - Line 444: `if (audioEngine?.audioContext) audioEngine.audioContext.resume = newResume;`
- **`web/addons/runtime.js`**:
  - Line 23 (`runtime.on("PROJECT_LOADED", ...)`):
    - Unpause if paused: `if (pauseReady && pause.isPaused()) pause.setPaused(false);`
    - Clear `logs.length = 0`, `timers = Object.create(null)`, `lastTimerLabel = null`, reset perf samples, call `host?.notify?.()`.
  - Add `TimingManager` logic (ported from `reference/scratch-gui/src/addons/addons/debugger/timing/TimingManager.js`) respecting `addon.settings.get("auto_stop_timing")`.
  - In `enableDebugger(addon)` (lines 312–349):
    - Helper `pushLog(kind, message, thread, internal = false)`:
      - Resolve clone -> original target: `const target = thread?.target; const original = target && !target.isOriginal ? target.sprite?.clones?.[0] : target;`
      - `targetId = original?.id || target?.id || ""`, `targetName = target ? (target.isOriginal ? target.getName() : \`Clone of ${target.getName()}\`) : ""`, `block = thread?.peekStack?.() || ""`.
      - Stringify preserving `-0`: `const msg = Object.is(message, -0) ? "-0" : String(message ?? "");`.
      - Coalesce consecutive identical logs (`prev.kind === kind && prev.message === msg && prev.target === targetId && prev.block === block && prev.internal === internal` -> `prev.count++`), else push `{kind, message: msg, target: targetId, targetName, block, internal, count: 1}` (capped at 1000).
      - Call `host?.notify?.()`.
    - Register all 7 addon blocks: `sa-pause` (hidden), `\u200B\u200Bbreakpoint\u200B\u200B`, `\u200B\u200Blog\u200B\u200B %s`, `\u200B\u200Bwarn\u200B\u200B %s`, `\u200B\u200Berror\u200B\u200B %s`, `\u200B\u200Bstart timer\u200B\u200B %s` (default `"timer"`), `\u200B\u200Bstop timer\u200B\u200B %s` (default `"timer"`).
    - Wire all 10 manifest settings:
      1. `log_clear_greenflag` & 2. `log_greenflag` + clear timers in `vm.runtime.greenFlag` wrapper.
      3. `log_clone_create` & 4. `log_failed_clone_creation` in `vm.runtime.targets[0].constructor.prototype.makeClone` wrapper.
      5. `log_broadcasts` in `vm.runtime.startHats` wrapper (`hat === "event_whenbroadcastreceived"`).
      6. `log_max_list_length` in `vm.runtime._primitives.data_addtolist` & `data_insertatlist` wrappers (`list.value.length >= 200000`).
      7. `log_invalid_cloud_data` in `vm.runtime._primitives.data_setvariableto` wrapper (`variable.isCloud && (isNaN(val) || val.length > 256)`).
      8. `fancy_graphs` -> read in Rust Performance tab.
      9. `auto_stop_timing` -> read in `startTimer`.
      10. `show_ratio_time` -> read in Rust Timing tab.
    - Performance & Threads telemetry in `runtime._step` wrapper (active when `!addon.self.disabled`):
      - Maintain `renderTimes` and 20-point `perfFps` / `perfClones` ring buffers (updated every 1s while not paused, with `onPauseChanged` pause-duration compensation matching `performance.js:218-229`).
      - Snapshot active non-monitor threads in `buildStatePayload()`: `{id, target, targetName, isCompiled, running, stack: [{block, label}]}`.
      - Snapshot `timers` sorted by `idx`: `{label, totalTime, callCount, isActive, target, targetName, block}`.
      - Include `compilerEnabled: Boolean(runtime.compilerOptions?.enabled)` in `debuggerState`.
    - Add `invoke` handlers: `"clearDebugger"` (clears logs + `host?.notify?.()`), `"clearDebuggerTimers"` (clears timers + `host?.notify?.()`), `"exportDebuggerLogs"` (downloads `logs.txt`).
- **`crates/rw-blocks/src/layout.rs`**:
  - Line 929: detect `is_addon_block` (`block.opcode == "procedures_call"` and `proccode` starts with `"\u{200B}\u{200B}"` or equals `"sa-pause"`). Use `let category = if is_addon_block { "addons" } else { &def.category };` and `let mut colors = if is_addon_block { palette.category("addons") } else { palette.block(def) };`!
  - Lines 685 & 710: strip `'\u{200B}'` from `Token::Label` text so zero-width spaces never render missing-glyph boxes.
- **`crates/rw-addons/src/runtime.rs` & `crates/rw-addons/src/stage.rs`**:
  - Extend `DebuggerEntry` with `#[serde(default)] pub target_name: String`, `#[serde(default = "one")] pub count: u32`, `#[serde(default)] pub internal: bool`.
  - Add `DebuggerState { compiler_enabled, threads, perf_fps, perf_clones, max_fps, timers }` on `RuntimeState`.
  - In `StageAddons`: add `debugger_tab: DebuggerTab` (`Logs | Threads | Performance | Timing`).
  - Update `show_stage_dialogs(&mut self, ctx: &egui::Context, state: &mut AppState, theme: &Theme) -> Option<Location>`:
    - If `state.fullscreen || state.player_only`: set `self.stage.debugger = false;` immediately!
    - `egui::Window::new("Debugger").default_pos(pos2(100.0, 96.0)).default_size(vec2(520.0, 380.0)).resizable(true).open(&mut open)`:
      - Register window rect via `rw_theme::register_foreground_popup(ctx, resp.response.rect)`.
      - Header tab strip (`Logs`, `Threads`, `Performance`, `Timing`).
      - **Compiler warning banner**: shown when `self.runtime.debugger_state.compiler_enabled && self.stage.debugger_tab != DebuggerTab::Timing`; clicking opens `state.modals.open(rw_core::ModalKind::Settings)`.
      - **Step button icon**: `icon!("step").tint(theme.text_primary).fit_to_exact_size(vec2(16.0, 16.0))` (fixes invisible white-on-white icon in light mode!).
      - Render active tab:
        - `Logs`: Pause/Resume, Step, Export, Clear; rows with warn/error tint, repeat badge (`×N`), message text, clickable `target_name` jumping to `Location::Block { target, block }`.
        - `Threads`: Pause/Resume, Step; list of threads (`target_name` + `#id`, stack frames clickable to jump, or `"Compiled threads can't be stepped and have no stack information."`, highlight active stepping thread).
        - `Performance`: two egui `Painter` line charts (`Frames per second`, `Clones`) with `#29beb8` line (and translucent `#29beb844` area fill when `fancy_graphs` is enabled).
        - `Timing`: Clear Timers button + table (`Label | Calls | Total (ms) | Avg (ms) | %` or `Ratio` when `show_ratio_time` is enabled), clickable target link.

### G5. `gamepad`
- **`web/addons/gamepad.js`**:
  - Line 61: guard `KEY_OPTION`:
    ```js
    const rawKey = block.fields?.KEY_OPTION?.value;
    if (typeof rawKey !== "string" || !rawKey) continue;
    const key = rawKey.toLowerCase();
    ```
  - Line 94 (`active`):
    ```js
    const active = () => !addon.self.disabled &&
        Boolean(runtime.frameLoop ? runtime.frameLoop.running : runtime._steppingInterval !== null);
    ```
- **`web/addons/runtime.js`**:
  - Lines 238–239:
    ```js
    setGamepadConnected(value) { connected = value; lastPollSig = null; host?.notify?.(); },
    setCursor(value) { cursor = value; host?.notify?.(); },
    ```
  - Also call `lastPollSig = null; host?.notify?.();` in `invoke` for `resetGamepad`, `clearGamepad`, `setGamepadMapping`, `storeGamepad`.
- **`crates/rw-gui/src/stage_header.rs`**:
  - Lines 125–126 & 227–266 (`show_overlay_buttons`): accept `addons: Option<&mut Addons>` (in fullscreen and embed-with-addons); if `addons.show_gamepad_button()`, draw the Gamepad button beside Fullscreen/Settings (`show_gamepad_button_ui`), toggling `stage.gamepad`!
  - Lines 156–187 (`show_player_inner`): also render the Gamepad button beside the Fullscreen button when `addons.show_gamepad_button()`!
- **`crates/rw-addons/src/stage.rs`**:
  - Add `capturing_gamepad_key: Option<(bool, usize, bool)>` to `StageAddons` (line 46).
  - Add `pub fn show_gamepad_tool(&mut self, ui: &mut Ui, theme: &Theme)` (and `gamepad_button_width(&self) -> f32`) so `show_overlay_buttons` / `show_player_inner` can render just the Gamepad button without the editor-only Debugger button.
  - Replace `mapping_key` (lines 717–728) with click-to-capture UI:
    - Clicking button arms `capturing_gamepad_key = Some((axis, index, is_high))` and shows `"Press any key..."`.
    - When armed, read `ui.input(|i| ...)` for `egui::Event::Key { key, pressed: true, .. }` / `egui::Event::Text`:
      - `Escape` -> cancel capture; `Backspace`/`Delete` -> set `*slot = None` & commit;
      - Map `ArrowUp/Down/Left/Right`, `Space` -> `" "`, `Enter`, `Tab`, letters/digits -> JS `KeyboardEvent.key` string, commit, and disarm.
  - Add `.default_pos(pos2(120.0, 96.0))` and register `egui::Window::new("Gamepad settings")` rect via `rw_theme::register_foreground_popup`.

### G6. `editor-buttons-reverse-order` Internal Order
- **`crates/rw-gui/src/stage_header/controls.rs:73-152`**:
  - Upstream `editor-buttons-reverse-order/userstyle.css:22-32` sets `green-flag { order: -1 }`, `pause-btn { order: -2 }`, `stop-all { order: -3 }` inside `flex-direction: row-reverse`, placing `Stop` at the outer edge, `Pause` in the middle, and `GreenFlag` toward the indicators (reading left-to-right on the right edge: `[indicators...] [GreenFlag] [Pause] [Stop]`).
  - When `reverse` is `true`, allocate the three control rects in `flow_rtl` order as `[StopAll, Pause (if enabled), GreenFlag]` instead of `[GreenFlag, Pause, StopAll]`.
- **`crates/rw-gui/src/stage_header.rs:331`**:
  - Inside the stage-size toggle group, change `let visual_index = if flow_rtl { count - 1 - index } else { index };` -> `let visual_index = if rtl { count - 1 - index } else { index };` so `editor-buttons-reverse-order` moves the toggle group as a unit WITHOUT reversing `[Hide, Small, Large, Full]` internally!

### G7. `editor-stage-left` Target Pane Flip + `hide-stage` Controls
- **`crates/rw-gui/src/target_pane.rs:90-112`**:
  - Compute:
    ```rust
    let rtl = rw_i18n::is_rtl();
    let stage_on_left = rw_addons::Addons::settings_for(ui.ctx())
        .is_some_and(|s| s.stage_on_left());
    let stage_first = rtl ^ stage_on_left;
    ```
  - Swap `selector_rect` and `stage_rect` using `stage_first` (matching `editor-stage-left/stageleft.css:7-25`), while keeping text/action-menu alignment governed by `rtl`.
- **`crates/rw-app/src/lib.rs:344-365, 558-562`**:
  - Change `Layout::hide_stage(&mut self, rtl: bool, stage_on_left: bool)`:
    - When `stage_on_left` is `true` (matching `editor-stage-left/stageleft.css:66-80`):
      - Keep `stage_header` on the stage side (`242.0` wide, inset by `metrics::SPACE = 8.0`):
        - LTR: `stage_header = [body.left() + 8, body.top(), body.left() + 250, tab_list.bottom()]`; shift `tab_list` right by `258.0` (`240 + 18`).
        - RTL: `stage_header = [body.right() - 250, body.top(), body.right() - 8, tab_list.bottom()]`; shift `tab_list` left by `258.0`.
    - When `stage_on_left` is `false`: keep existing right-edge (LTR) / left-edge (RTL) placement.
  - Pass `stage_on_left` cleanly so `show_editor_buttons` right-aligns (LTR) / left-aligns (RTL) inside that `242px` `stage_header` slot (which is already what `flow_rtl = rtl ^ false` does!).

### G8. Stage Header Kitchen-Sink Collision Handling
- **`crates/rw-gui/src/stage_header.rs:109-133, 268-399` & `crates/rw-gui/src/stage_header/controls.rs:46-253`**:
  - Compute `right_cluster_w` in `show_inner` BEFORE calling `show_controls`:
    - Editor mode: `Fullscreen (34) + TOGGLE_GAP (3.2) + toggle_group (34 * n) + (if tools_w > 0 { TOGGLE_GAP + tools_w } else { 0 })`.
    - Overlay / Player mode: `Fullscreen (34) + (if settings { TOGGLE_GAP + 34 } else { 0 }) + (if gamepad { TOGGLE_GAP + 32 } else { 0 })`.
  - Compute `controls_rect` = `layout.menu_rect` shrunk on the right-cluster side by `(right_cluster_w + 4.0)` (leaving at least `0.0` width).
  - Pass `controls_rect` into `controls::show_with_addons`:
    - Wrap indicator rendering in a clipped child `Ui` bounded by `controls_rect` (`child.set_clip_rect(controls_rect.intersect(child.clip_rect()))`), AND before drawing each optional secondary indicator (`mouse-pos`, `clones`, `Turbo Mode`, `FPS`, `Interpolation`), check `remaining_w >= needed_w` so partial clipped glyphs never collide with the right-hand buttons!
    - On Small Stage (`242px`) when `primary_controls_w (up to 96px) + right_cluster_w > menu_rect.width()` (e.g., `hide-stage` + `Small/Full` + `Fullscreen` + `debugger` + `gamepad` = `206px`, total `302px > 242px`): compact the `debugger`/`gamepad` tool buttons or shift `right_cluster` only after primary controls (`GreenFlag/Pause/Stop`) using a tight `24px` button width fallback when `overflow > 0` so zero buttons overlap!

---

## Suggested Dispatch Order (Parallel-Safe Waves)

1. **Wave 1 (Core contracts — small, sequential or 1 agent):**
   - `crates/rw-core/src/lib.rs` (`StageSizeMode::Full` default, `Event::DismissPopups`)
   - `crates/rw-bridge/src/{lib,web}.rs` (`set_stage_input_blocked`)
   - `crates/rw-theme/src/{lib,preferences}.rs` (foreground popup registry + CSS theme vars sync)
2. **Wave 2 (Parallelizable across JS vs Rust):**
   - **JS Track**: `web/main.js` (drag-release guards), `web/host.js` + `web/editor-actions.js` (`editorDragStyle`, `playerOnly`, `setCloudEnabled`, `setStageInputBlocked`, RTL `dir`), `web/stage.js` (blocking, off-stage clamping, Save image as...), `web/monitor-layout.js` (new), `web/monitors.js` + `web/style.css` + `web/index.html` (virtualized list monitor, 13+ opcode labels/colors, rounding/`-0`, slider range modal, ask prompt clip/accent/RTL), `web/addons/{index,runtime,gamepad}.js` + `web/addons/upstream/addons/debugger/module.js`.
   - **Rust Track**: `crates/rw-app/src/lib.rs` (centering, `.floor()` seams, fractional DPR seam, `<1024×640` scrollability, `editorDragStyle`/`inEditor` sync, `set_stage_input_blocked`, `hide_stage` + `editor-stage-left`), `crates/rw-gui/src/{stage_header.rs,stage_header/controls.rs,stage_header/icons.rs,target_pane.rs,target_pane/sprite_info.rs,target_pane/widgets.rs,menu_bar.rs}`, `crates/rw-addons/src/{lib,runtime,stage,blocks}.rs`, `crates/rw-blocks/src/{layout,widgets}.rs`.
3. **Wave 3 (Verification):**
   - `cargo build && cargo build --target wasm32-unknown-unknown -p rw-app --lib && cargo test --workspace && cargo clippy --workspace --all-targets`
   - Rebuild `web/` bundle & run `verify_batches.mjs --suite=batch5` (checking the `#FF661A` vs `#FC662C` note in §0.2).

---

## Empirical Refinements (Post-Audit Additions)

Added from live verification audits (`6c034229`, `f09bbeed`, `165aa986`):

### R1. Player / Fullscreen Green Flag Overlay Z-Index (`6c034229` P0-1)
- **File**: `crates/rw-app/src/lib.rs:755` (where `modal_open` is computed for `rt.set_stage_input_blocked(...)`):
  - Compute:
    ```rust
    let green_flag_overlay_visible = !state.has_started
        && !state.running
        && (state.player_only || state.embedded || (state.fullscreen && state.player_only));
    // Note: draw_green_flag_overlay is shown in show_embed, show_player, and show_fullscreen when state.player_only;
    // guarding on (state.player_only || state.embedded || state.fullscreen) matches all unstarted overlay states safely.
    let overlay_blocking = state.modals.any_modal_open()
        || state.modals.loader.visible
        || self.addons.settings_visible(&ctx)
        || (!state.has_started
            && !state.running
            && (state.player_only || state.embedded || state.fullscreen));
    ```
  - Pass `overlay_blocking` as `modal_open` to `rt.set_stage_input_blocked(overlay_blocking, popup_open, &popup_rects)`.
  - Effect: `#stage-overlays` drops to `z-index: 0; pointer-events: none` behind the translucent Green Flag play overlay on `#rustwarp-canvas` (`z-index: 1`), matching Reference TurboWarp (`sbs-04-player-mode.png`) where monitors sit behind the play overlay and clicking anywhere on the stage starts the project rather than hitting a monitor.
  - Note on Direction Dial z-order: Keep Direction Dial in `popup_rects` (dropping `#stage-overlays` behind the dial when overlapping the stage, matching TurboWarp where `.Popover` sits above `z-index-monitor: 48`).

### R2. `touchcancel` Stuck-Drag Guard (`165aa986` P0-1)
- **File**: `web/main.js` (`installDragReleaseGuards(canvas)` in Workstream C):
  - Track touch state alongside mouse/pointer buttons (`let activeTouch = false;` set on `canvas` capture-phase `touchstart`, cleared on `window` capture-phase `touchend` / `touchcancel`).
  - Listen to `touchcancel` on BOTH `window` and `canvas` (capture phase), alongside `window.blur`, `pointercancel`, `visibilitychange`, and `pointermove`/`mousemove` with `buttons === 0`:
    ```js
    canvas.addEventListener('touchstart', e => {
        if (synthesizing) return;
        activeTouch = true;
        downButtons |= 1;
        const t = e.touches?.[0];
        if (t) { lastX = t.clientX; lastY = t.clientY; }
    }, {capture: true, passive: true});
    window.addEventListener('touchend', e => {
        if (!synthesizing && (!e.touches || e.touches.length === 0)) {
            activeTouch = false;
            downButtons = 0;
        }
    }, {capture: true, passive: true});
    const onTouchCancel = () => {
        activeTouch = false;
        release();
    };
    canvas.addEventListener('touchcancel', onTouchCancel, true);
    window.addEventListener('touchcancel', onTouchCancel, true);
    ```
  - Inside `release()`, if `activeTouch` was true (or always on `touchcancel`), also synthesize a bubbling `TouchEvent('touchend', { bubbles: true, cancelable: true })` (guarded by `typeof TouchEvent === 'function'` in `try/catch`) before `pointerup` + `mouseup` so CDP/mobile `touchcancel` mid-drag never leaves Blocks/Paint/Sound permanently stuck.

### R3. Live DPR Change Without CSS Resize (`165aa986` P1-4)
- **File**: `web/stage.js:236-246`:
  - Replace/augment the `window.addEventListener('resize', syncDpr)` hook with a self-rearming `matchMedia` DPR observer so dragging the browser window between 1× and 2× displays updates `#stage-canvas`'s backing store immediately even when CSS dimensions do not change:
    ```js
    let dprMedia = null;
    const watchDpr = () => {
        dprMedia?.removeEventListener?.('change', onDprChange);
        const dpr = window.devicePixelRatio || 1;
        if (typeof window.matchMedia === 'function') {
            dprMedia = window.matchMedia(`(resolution: ${dpr}dppx)`);
            dprMedia.addEventListener?.('change', onDprChange, {once: true});
        }
    };
    const onDprChange = () => {
        syncDpr();
        watchDpr();
    };
    window.addEventListener('resize', syncDpr);
    watchDpr();
    ```

### R4. Dismiss Context Menus on Viewport Resize & `<dialog>` Tab Focus-Trap (`f09bbeed` P2-1 & P0-2)
- **DOM `.monitor-menu` & stage menu resize dismissal (`web/monitors.js:36-42`, `web/stage.js`)**:
  - Add `window.addEventListener('resize', closeMenu);` in `web/monitors.js` (and `window.addEventListener('resize', closeStageMenu);` in `web/stage.js`) so open DOM context menus never remain orphaned after viewport resize.
- **egui context menu resize dismissal (`crates/rw-app/src/lib.rs`, `crates/rw-gui/src/target_pane/widgets.rs:553`, `crates/rw-blocks/src/widgets.rs:804`)**:
  - In `RustWarpApp` (`crates/rw-app/src/lib.rs`), track `last_viewport_size: Option<egui::Vec2>`. At the start of `ui()`, compare `ctx.content_rect().size()` with `last_viewport_size`; if changed (non-first frame), fold `resized = true` into `dismiss_popups` passed to `rw_theme::begin_frame_popups(&ctx, dismiss_popups || resized)` AND call `egui::Popup::close_all(&ctx)`!
  - Because `target_pane/widgets.rs:553` (`show_context_menu`), `menu_bar.rs`, `sprite_info.rs`, and `rw-blocks/widgets.rs:804` (`egui::Popup::context_menu(response)`) all respect `popups_dismissed(&ctx)` / `egui::Popup::close_all(&ctx)`, every egui context menu and popup dismisses automatically on viewport resize with zero detached ghost popups.
- **Slider Range `<dialog>` `Tab` focus-trap (`web/monitors.js:55-82`, `f09bbeed` P0-2)**:
  - Attach a `keydown` listener on `dialog` for `event.key === 'Tab'`:
    ```js
    dialog.addEventListener('keydown', event => {
        if (event.key !== 'Tab') return;
        const focusables = [...dialog.querySelectorAll(
            'button:not([disabled]), input:not([disabled]), [tabindex]:not([tabindex="-1"])'
        )];
        if (focusables.length === 0) return;
        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        if (event.shiftKey && (document.activeElement === first || !dialog.contains(document.activeElement))) {
            event.preventDefault();
            last.focus();
        } else if (!event.shiftKey && document.activeElement === last) {
            event.preventDefault();
            first.focus();
        }
    });
    ```
  - Guarantees `Tab` / `Shift+Tab` wraps cleanly between close `×`, `min`, `max`, `Cancel`, and `OK` without leaking focus behind the modal dialog.

### R5. Simultaneous Left + Right Mouse Buttons (`2b370b34` P1 — `web/stage.js:143-173`)
- **Root cause**: `web/stage.js:143` has `if (press || event.target !== editorCanvas || !inside(point)) return;`, so pressing a second button (e.g. right-click `button: 2`) while left button (`button: 0`) is held gets dropped and `tw_getButtonIsDown(2)` stays `false`! Furthermore, under W3C Pointer Events, real browsers deliver chorded mouse button presses/releases as `pointermove` with updated `event.buttons` bitmask (no second `pointerdown`/`pointerup`), whereas synthetic/CDP calls may fire separate `pointerdown`/`pointerup`.
- **Fix (`web/stage.js:132-173`, matching `reference/scratch-gui/src/containers/stage.jsx:294-312`)**:
  - Track `const downButtons = new Set();` (storing Scratch/DOM button indices `0`, `1`, `2`).
  - Helper `syncChordedButtons(event, point)`: for mouse pointers when `downButtons.size > 0`, compare `event.buttons` bitmask (`[[1, 0], [4, 1], [2, 2]]`) against `downButtons` and post `vm.postIOData('mouse', {...point, isDown: true/false, button})` for any newly pressed or released chorded button.
  - On `pointerdown` (`web/stage.js:143`):
    - Remove `press ||` from the top guard: `if (modalBlocked || popupBlocked || event.target !== editorCanvas || !inside(point)) return;`.
    - Only set drag `press` for primary button (`if (!press && event.button === 0) { press = {point, id: event.pointerId, button: 0}; press.timer = setTimeout(() => beginDrag(point), DRAG_DELAY); }`).
    - Always add `downButtons.add(event.button)` and post `vm.postIOData('mouse', {...point, isDown: true, button: event.button})`.
  - On `pointermove`: call `syncChordedButtons(event, point)` when `event.pointerType === 'mouse' && downButtons.size > 0`.
  - On `pointerup` / `pointercancel`:
    - If `press?.id === event.pointerId && (event.button === 0 || event.type === 'pointercancel')`, call `finishPress(point, event.type === 'pointercancel')` (deleting `0` from `downButtons`).
    - Otherwise if `downButtons.has(event.button)` (e.g. releasing right button `2` while left button `0` stays held!), delete `event.button` from `downButtons` and post `vm.postIOData('mouse', {...point, isDown: false, button: event.button, wasDragged: false})`.
  - On `window.blur` / `modalBlocked` / `setRect(null)` / `StopAll`: flush every remaining button in `downButtons` with `isDown: false` and clear `downButtons`.

### R6. Fullscreen `Escape` After Interacting with `.monitor` / `#question` (`2b370b34` P1 — `web/main.js:72-113`)
- **Root cause**: Clicking a DOM `.monitor` (e.g. slider/list) or cancelling `#question` leaves `document.activeElement` on `document.body`, `document.documentElement`, or a monitor element rather than `#rustwarp-canvas`, so `eframe` on `#rustwarp-canvas` misses `Escape` and fails to exit Fullscreen.
- **Fix (`web/main.js:106-113` inside `installKeyboardGuards`)**:
  - Guard against re-entrancy with `let forwardingEscape = false;`.
  - In the capture-phase `keydown` listener, when `!forwardingEscape && event.key === 'Escape' && !isRealDomInput(active)` (and no native `<dialog open>` or `.monitor-menu:not([hidden])` is open):
    - If `active !== canvas` (`bodyOrCanvas` or focus on a non-input DOM overlay), focus `canvas` (`canvas.focus({preventScroll: true})`) and if `event.target !== canvas`, dispatch a bubbling synthetic `KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', keyCode: 27, bubbles: true, cancelable: true })` onto `canvas` inside `forwardingEscape = true/finally { forwardingEscape = false }` + call `window.rustwarpHost?.notify?.()`.
  - Never intercepts `Escape` while typing inside a real DOM `<input>` / `<textarea>` (`isRealDomInput(active)` returns early at line 74).

### R7. Clear Stale `#answer` Text on `#question` Hide (`2b370b34` P2 — `web/stage.js:222-229`)
- **File**: `web/stage.js:222-229`:
  ```js
  vm.runtime.on('QUESTION', text => {
      question.hidden = text === null;
      answer.value = '';
      if (text !== null) {
          question.querySelector('label').textContent = text;
          if (rect) answer.focus();
      } else if (document.activeElement === answer) {
          answer.blur();
          editorCanvas.focus({preventScroll: true});
      }
  });
  ```
- Also clear `answer.value = ''` in the `question` `submit` handler (`web/stage.js:230-234`) and return focus to `editorCanvas` so neither hidden DOM retains stale text nor keyboard focus gets stranded.

### R8. Safe `JSON.parse` in Addons Runtime `invoke` (`3c677782` P1 — `web/addons/runtime.js:83-85`)
- **File**: `web/addons/runtime.js:83-85`:
  - Replace bare `const args = JSON.parse(json);` with:
    ```js
    let args = {};
    if (typeof json === "string" && json.length > 0) {
        try {
            args = JSON.parse(json) ?? {};
        } catch (error) {
            console.error(`[RustWarp] Invalid addon invoke payload for ${method}:`, error);
            return false;
        }
    }
    ```
  - Prevents malformed/empty JSON strings across the WASM↔JS boundary from throwing an uncaught `SyntaxError` into `wasm_bindgen`.
