# Fix Batch 9 — Implementation Blueprint

**Scope**: Security Manager, File I/O, `fast-sb3`, WebGL Resilience, Modals, Storage/Restore Points, Video Provider, URLs/Entrypoints, Locale/System Theme, Embed/DOM Hygiene, VM Compiler Dropdown & Menu Bar Parity.

**Base Commit**: `integration` (`084bf07`)
**Reference Sources**: `/Users/dia/.t3/projects/rustwarp/reference/scratch-gui/src/` (TurboWarp upstream GPL-3.0)
**Verification Contract**: `scratch/w3-verify-suite/verify_batches.mjs --suite=batch9` (lines 4096–4482)

---

## Section 0: Verification Contract (`verify_batches.mjs --suite=batch9`)

Every fix in this blueprint must preserve or satisfy the exact assertions in `verify_batches.mjs`:

1. **`b9_security_manager_error_and_dirty_confirm`** (`verify_batches.mjs:4104-4284`):
   - **Subcheck D (Locale URL + no `tw:language` pollution)**: Fresh browser context (`localStorage` empty) at `/?locale=ja`:
     - Painted canvas text includes Japanese (`設定` / `ファイル` / `編集`).
     - `localStorage.getItem('tw:language') === null`.
   - **Subcheck A (`tw-security-manager`)**:
     - `await window.vm.securityManager.canFetch('javascript:alert(1)') === false`.
   - **Subcheck B (`Event::Error` -> `InvalidProject`)**:
     - `loadProject([80, 75, 3, 4, 0, 0, 255, 255, 1, 2, 3, 4])` opens `ModalKind::InvalidProject` (red backdrop `r > 220, g < 130, b < 130` in `{x: 20, y: 120, w: 120, h: 120}` >= 2000px; modal diff >= 2000px; text matches `/could not load|invalid|error|project/i`).
   - **Subcheck C (Dirty confirm on `File > New`)**:
     - Rename Sprite1 to `DirtySprite`, add a block, call `vm.emitProjectChanged()`, click File (`116, 24`) -> New (`116, 64`).
     - `ModalKind::Confirm` opens (red backdrop >= 2000px; text matches `/replace|discard|unsaved|new project|confirm/i`).
     - `DirtySprite` remains in `vm.runtime.targets` until confirmed.
   - **Subcheck E (`See Project Page` -> Player mode)**:
     - Click `See Project Page` (`595, 24`) -> switches to `player_only = true` (`See inside` text appears or `#stage` bbox shifts/resizes > 40px).

2. **`b9_settings_modal_dark_and_uploads`** (`verify_batches.mjs:4290-4479`):
   - **Dark Mode `?` Help Icon Visibility**:
     - Set `tw:theme = {"gui":"dark"}`, reload, open Advanced Settings (`335, 24` or `420, 24`).
     - Row 0 (`{x: 506, y: 221, w: 26, h: 26}`) or Row 1 (`{x: 443, y: 273, w: 26, h: 26}`) `?` icon must have `>= 18` pixels with `luminance >= 120`.
   - **`{customFramerate}` Placeholder Expansion**:
     - Click row 0 `?` help (`518, 233`) -> expanded help text includes `/runs scripts 60 times/i` and does **NOT** contain literal `"{customFramerate}"`.
   - **Custom Framerate `0` Acceptance**:
     - Click custom framerate link (`385, 314`) -> prompt opens -> type `0` + press `Enter` -> `window.vm.runtime.frameLoop.framerate === 0`.
   - **Sprite Upload (`.png` & animated `.gif`)**:
     - `uploadSprite` with `png_hero.png` creates a sprite with `>= 1` costume.
     - `uploadSprite` with animated `gif_anim.gif` creates a sprite with `>= 2` costumes (multi-frame GIF decoding).

---

## Section 1: `tw-security-manager` (All 12 Hooks, `ModalKind::SecurityManager`, `.sb3` Pre-Check)

### Root Cause
`web/editor-actions.js:29-34` only stubs `getSandboxMode` and `canLoadExtensionFromProject` (auto-returning `isTrusted` without prompting). The other 10 hooks (`canFetch`, `canOpenWindow`, `canRedirect`, `canRecordAudio`, `canRecordVideo`, `canReadClipboard`, `canNotify`, `canGeolocate`, `canEmbed`, `canDownload`) fall through to `scratch-vm`'s stub `SecurityManager`, which approves unsafe schemes like `javascript:alert(1)`. Furthermore, `vm.loadProject()` calls `vm.clear()` before `vm.extensionManager.loadExtensionURL()`, wiping the user's current project even if they deny an untrusted `.sb3` custom extension.

### Reference
- `reference/scratch-gui/src/containers/tw-security-manager.jsx`
- `reference/scratch-gui/src/lib/tw-security-manager-constants.js`
- `reference/scratch-gui/src/lib/tw-persisted-unsandboxed.js`
- `reference/scratch-gui/src/components/tw-security-manager-modal/{security-manager-modal,load-extension,fetch,download,open-window,redirect,record-audio,record-video,read-clipboard,notify,geolocate,embed}.jsx`

### Surgical Changes

#### 1.1 New File: `web/security-manager.js`
Implement `installSecurityManager(vm, emit, isEmbedded)` attaching all 12 methods to `vm.extensionManager.securityManager` (which is aliased as `vm.securityManager`):

- **Constants**:
  - `FETCHABLE_PROTOCOLS = ['http:', 'https:', 'data:', 'blob:', 'ws:', 'wss:']`
  - `VISITABLE_PROTOCOLS = ['http:', 'https:', 'data:', 'blob:', 'mailto:', 'steam:', 'calculator:']`
  - `TRUSTED_EXTENSION_PREFIXES = ['https://extensions.turbowarp.org/', 'http://localhost:8000/']`
  - `PERSISTED_UNSANDBOXED_KEY = 'tw:persisted_unsandboxed'` (matches `tw-persisted-unsandboxed.js`: stores boolean for `data:` URLs only; wrap `localStorage` access in `try/catch`).
- **URL helpers**:
  - `parseURL(url, protocols)`: `new URL(url, location.href)`; returns `null` if invalid or `!protocols.includes(parsed.protocol)`.
  - `isUntrustedPath(parsed)`: `/^\/+cdn-cgi\//i.test(parsed.pathname)` -> ALWAYS reject (`false`).
  - `isTrustedExtension(url)`: `TRUSTED_EXTENSION_PREFIXES.some(p => url.startsWith(p))` or `extensionsTrustedByUser.has(url)`.
  - `isAlwaysTrustedForFetching(parsed)`:
    - `isTrustedExtension(parsed.href)`
    - `parsed.origin === 'https://turbowarp.org'` or `parsed.hostname.endsWith('.turbowarp.org')` or `parsed.hostname.endsWith('.turbowarp.xyz')`
    - `['raw.githubusercontent.com', 'gist.githubusercontent.com', 'api.github.com', 'gitlab.com', 'api.gamejolt.com'].includes(parsed.hostname)` or `parsed.hostname.endsWith('.srht.site')`
    - Never trust `isUntrustedPath(parsed)`.
- **Per-project permission cache & reset**:
  - Track sets: `extensionsTrustedByUser`, `projectApprovedExtensions` (one-shot approvals from `.sb3` pre-check), `fetchAllowedOrigins`, `fetchDeniedOrigins`, `embedAllowedUrls`, `embedDeniedUrls`, plus booleans `audioAllowed`, `videoAllowed`, `clipboardAllowed`, `notifyAllowed`, `geolocateAllowed`.
  - Listen to `vm.runtime.on('RUNTIME_DISPOSED', resetPermissions)`: clear all per-project caches, increment `generation++`, and if a modal prompt is currently open, reject/resolve `false` and emit `securityManagerClose`.
- **Serialized Modal Lock**:
  - Maintain `modalQueue = Promise.resolve()` and `activePrompt = null` (`{id, resolve}`).
  - `showSecurityPrompt(payload)` chains onto `modalQueue`, allocates `id = ++nextPromptId`, emits `emit('securityManagerPrompt', { id, kind, url, name, unsandboxed, can_change_unsandboxed })`, and awaits resolution from `respond(id, allowed, unsandboxed)`.
  - Export `respond(id, allowed, unsandboxed)` wired to `raw['tw.securityManagerResponse']`.
- **All 12 Hooks**:
  1. `getSandboxMode(url)`: returns `'unsandboxed'` if `isTrustedExtension(url)` or `unsandboxedByUrl.get(url) === true`; else `'iframe'`.
  2. `canLoadExtensionFromProject(url)`:
     - If `isTrustedExtension(url)` or `projectApprovedExtensions.has(url)` -> `true`.
     - If `isEmbedded` -> `false` (embeds cannot load untrusted extensions unless pre-trusted).
     - Prompt `kind: 'loadExtension'`, `url`, `unsandboxed: getPersistedUnsandboxed(url)`, `can_change_unsandboxed: true`. If allowed: record `extensionsTrustedByUser.add(url)` (if `!unsandboxed`? Wait: if allowed, record `unsandboxedByUrl.set(url, unsandboxed)` and `extensionsTrustedByUser.add(url)` so `getSandboxMode` sees the user's choice, and persist `unsandboxed` when `url.startsWith('data:')`).
  3. `canFetch(url)`:
     - `const parsed = parseURL(url, FETCHABLE_PROTOCOLS); if (!parsed || isUntrustedPath(parsed)) return false;`
     - `if (isAlwaysTrustedForFetching(parsed)) return true;`
     - Cache key `parsed.origin !== 'null' ? parsed.origin : parsed.href`: check `fetchAllowedOrigins` / `fetchDeniedOrigins`.
     - Prompt `kind: 'fetch'`, `url: parsed.href`. Cache result by origin/href.
  4. `canOpenWindow(url)`:
     - `const parsed = parseURL(url, VISITABLE_PROTOCOLS); if (!parsed) return false;`
     - Prompt `kind: 'openWindow'`, `url: parsed.href`.
  5. `canRedirect(url)`:
     - `const parsed = parseURL(url, VISITABLE_PROTOCOLS); if (!parsed) return false;`
     - Prompt `kind: 'redirect'`, `url: parsed.href`.
  6. `canRecordAudio()`: cached `audioAllowed`; else prompt `kind: 'recordAudio'`.
  7. `canRecordVideo()`: cached `videoAllowed`; else prompt `kind: 'recordVideo'`.
  8. `canReadClipboard()`: cached `clipboardAllowed`; else prompt `kind: 'readClipboard'`.
  9. `canNotify()`: cached `notifyAllowed`; else prompt `kind: 'notify'`.
  10. `canGeolocate()`: cached `geolocateAllowed`; else prompt `kind: 'geolocate'`.
  11. `canEmbed(url)`:
      - `const parsed = parseURL(url, ['http:', 'https:', 'data:', 'blob:']); if (!parsed) return false;`
      - Cache in `embedAllowedUrls` / `embedDeniedUrls`; else prompt `kind: 'embed'`, `url: parsed.href`.
  12. `canDownload(url, name)`:
      - `const parsed = parseURL(url, FETCHABLE_PROTOCOLS); if (!parsed) return false;`
      - Prompt `kind: 'download'`, `url: parsed.href`, `name: String(name || '')`.
- **Custom Extension Modal Trust Helper**:
  - Export `trustCustomExtension(url, unsandboxed)` so loading via `ModalKind::CustomExtension` marks `unsandboxedByUrl.set(url, unsandboxed)` and `extensionsTrustedByUser.add(url)` without double-prompting.

#### 1.2 Remove Stubs in `web/editor-actions.js:29-34` & Wire in `web/host.js`
- **`web/editor-actions.js:29-34`**: Remove `vm.extensionManager.securityManager.getSandboxMode = ...` and `canLoadExtensionFromProject = ...`.
- **`web/host.js:322-330`**: Call `const security = installSecurityManager(vm, emit, isEmbedded);`.
- **`web/host.js:401-471`**: Add `'tw.securityManagerResponse': (id, allowed, unsandboxed) => security.respond(id, Boolean(allowed), Boolean(unsandboxed))` and update `loadExtensionURL` / `'extensionManager.loadExtensionURL'` to accept optional `(value, unsandboxed)` and call `security.trustCustomExtension(value, unsandboxed)` when invoked from the Custom Extension modal.

#### 1.3 `.sb3` Custom Extension Pre-Check Without Wiping Targets (`web/host.js:334-369` & `web/fast-sb3.js`)
- Before `vm.loadProject(data)` or `loadFastSb3(vm, data)` calls `vm.clear()` / `vm.deserializeProject()`:
  - Write helper `precheckProjectExtensions(data, security)`:
    - If `data` is a `Uint8Array`/`ArrayBuffer` starting with ZIP magic `PK\x03\x04`, extract `project.json` entry (reusing `fast-sb3.js`'s central directory parser) and parse `extensionURLs`. If `data` is a string or plain object, read `extensionURLs` directly.
    - For each `[extId, url]` in `Object.entries(json.extensionURLs || {})`:
      - If `!security.isTrustedExtension(url)`:
        - Call `const ok = await security.canLoadExtensionFromProject(url);`
        - If `!ok`: return `false` (abort project load cleanly — **do NOT call `vm.clear()` or wipe targets**, and do NOT show `InvalidProject` modal; simply hide Loader and keep the existing project intact!).
        - If `ok`: add `url` to `security.projectApprovedExtensions` so the actual VM load does not prompt a second time.
  - Note: in `fast-sb3.js` and `vm.loadProject`, clear `projectApprovedExtensions` once `loadProject` completes or fails.

#### 1.4 Bridge & Core State (`crates/rw-core/src/lib.rs`, `crates/rw-core/src/modals.rs`)
- **`crates/rw-core/src/modals.rs`**:
  - Add `SecurityManager` variant to `ModalKind` (around line 50).
  - Add `SecurityPromptKind` enum (`LoadExtension`, `Fetch`, `OpenWindow`, `Redirect`, `RecordAudio`, `RecordVideo`, `ReadClipboard`, `Notify`, `Geolocate`, `Embed`, `Download`) with `#[serde(rename_all = "camelCase")]`.
  - Add `SecurityManagerState { id: u64, kind: SecurityPromptKind, url: String, name: String, unsandboxed: bool, can_change_unsandboxed: bool, opened_at: Option<f64> }` to `Modals` (`pub security_manager: Option<SecurityManagerState>`).
  - Add `Modals::show_security_manager(...)` and `Modals::close_security_manager(id: u64)` (clearing only if matching `id`).
- **`crates/rw-core/src/lib.rs`**:
  - Add `Event::SecurityManagerPrompt { id: u64, kind: SecurityPromptKind, #[serde(default)] url: String, #[serde(default)] name: String, #[serde(default)] unsandboxed: bool, #[serde(default)] can_change_unsandboxed: bool }` and `Event::SecurityManagerClose { id: u64 }`.
  - In `AppState::apply`: handle both events, opening/closing `ModalKind::SecurityManager`.

#### 1.5 UI Modal (`crates/rw-gui/src/modals/security_manager.rs` + `crates/rw-gui/src/modals.rs:146`)
- Create `crates/rw-gui/src/modals/security_manager.rs` and dispatch `ModalKind::SecurityManager` in `crates/rw-gui/src/modals.rs:146-180`.
- **Layout** (matching `reference/scratch-gui/src/components/tw-security-manager-modal/security-manager-modal.css` and `.jsx`):
  - Width: `500.0` (`ModalSpec::new(title, 500.0).with_top(100.0)`), title `rw_i18n::t("tw.securityManager.title", "Extension Security")`.
  - **750ms Button Enable Delay** (`security-manager-modal.jsx:42-55`): on first frame (`opened_at == None`), store `opened_at = Some(ui.ctx().input(|i| i.time))` and request repaint after `0.75s`. Disable Allow/Deny buttons (0.5 opacity, non-clickable) until `now - opened_at >= 0.75`!
  - Render per-kind body with URL box (monospace / break-all `URLBox`, `background: theme.ui_secondary`, border `1px solid theme.ui_black_transparent`, `border-radius: 4px`, `padding: 8px`):
    - `LoadExtension`: `tw.loadExtension.title`, URL box, if `can_change_unsandboxed` show `"Run without sandbox"` checkbox (`tw.loadExtension.unsandboxed`), warning text (`tw.loadExtension.unsandboxedWarning` vs `tw.loadExtension.sandboxed`).
    - `Fetch`: `tw.fetch.title`, URL box, `tw.fetch.help`.
    - `OpenWindow` / `Redirect`: `tw.openWindow.title` / `tw.redirect.title`, URL box, `tw.openWindow.dangerous` / `tw.redirect.dangerous`.
    - `Download`: `tw.download.title`, filename + URL box; check `DEFINITELY_EXECUTABLE` extensions (`.exe`, `.msi`, `.bat`, `.cmd`, `.com`, `.scr`, `.vbs`, `.vbe`, `.js`, `.jse`, `.wsf`, `.wsh`, `.ps1`, `.sh`, `.app`, `.dmg`, `.pkg`, `.deb`, `.rpm`, `.apk`, `.jar`, `.hta`, `.lnk`, `.reg`, `.dll`, `.so`, `.dylib`) -> render red `tw.download.executable` warning box!
    - `RecordAudio` / `RecordVideo` / `ReadClipboard` / `Notify` / `Geolocate` / `Embed`: localized title/body per `tw.{kind}.*` keys.
  - Buttons: Deny (`tw.securityManager.deny`, secondary style) and Allow (`tw.securityManager.allow`, primary accent `theme.looks_secondary` with `Color32::WHITE` text).
  - Closing via `×`, backdrop click, or `Escape` sends Deny: `Command::Raw { method: "tw.securityManagerResponse", args_json: format!("[{id},false,false]") }`.
  - Clicking Allow sends `format!("[{id},true,{unsandboxed}]")`.

---

## Section 2: `Event::Error` -> `InvalidProject`, `COMPILE_ERROR` Dropdown, `Loader`, & Custom Extension Modal

### 2.1 `Event::Error` -> `InvalidProject` Modal & Operation Routing
- **Root Cause**: `crates/rw-core/src/lib.rs:460` drops `Event::Error` in `_ => {}`!
- **Files**:
  - **`web/host.js:176-180` (`reportError`)**:
    - Include `operation` in the emitted event: `emit('error', { message: msg, operation: context })`.
    - In `loadProject` (`web/host.js:334-369`): catch errors and emit `emit('projectLoadError', { message: String(err?.message || err) })` (after clearing loader), so corrupt `.sb3` bytes ALWAYS trigger `InvalidProject` modal (`verify_batches.mjs:4174-4203`)!
    - In `loadExtensionURL` / `'extensionManager.loadExtensionURL'` (`web/host.js:447-448`): catch errors and emit `emit('extensionLoadError', { message: String(err?.message || err) })` (showing a dismissible warning Alert rather than `InvalidProject` or silent drop!).
  - **`crates/rw-core/src/lib.rs`**:
    - Add `#[serde(default)] operation: Option<String>` to `Event::Error`.
    - Add `Event::ProjectLoadError { message: String }` and `Event::ExtensionLoadError { message: String }`.
    - In `AppState::apply`:
      - `Event::ProjectLoadError { message }` -> `self.modals.hide_loader(); self.modals.show_invalid_project(message);`
      - `Event::ExtensionLoadError { message }` -> push `Alert::warn(rw_i18n::t_args("tw.alerts.extensionError", "Could not load extension: {error}", &[("error", &message)]))`.
      - `Event::Error { message, operation }` -> if `operation` matches project-load contexts (`loadProject`, `loadProjectUrl`, `loadProjectId`, `Load project file`, `Load initial project`, `restorePoints.load`), open `show_invalid_project(message)`; otherwise push `Alert::warn(message)`.
  - **`crates/rw-gui/src/modals/dialogs.rs:188-205` (`show_invalid_project`)**:
    - Fix raw `{usingSb3fix}` and `{reportIt}` placeholders using `rw_i18n::t_args` (substituting the localized link labels `"using sb3fix"` / `"report it"` or rendering clickable links to `https://turbowarp.github.io/sb3fix/` and `https://github.com/TurboWarp/scratch-gui/issues`).

### 2.2 `COMPILE_ERROR` Menu Bar Dropdown (P0 from `ee9f2409`)
- **Root Cause**: `web/events.js:253-257` only calls `reportError(...)` (silently dropped), and `crates/rw-gui/src/menu_bar.rs:271-276, 608-616` is a pixeltest stub hardcoded to `"Sprite1: Example compiler error"`!
- **Reference**: `reference/scratch-gui/src/lib/vm-listener-hoc.jsx:75-76`, `reference/scratch-gui/src/components/menu-bar/menu-bar.jsx:507-512`, `reference/scratch-gui/src/components/menu-bar/tw-compiler-errors-menu.jsx`.
- **Surgical Changes**:
  - **`web/events.js:253-257`**:
    ```js
    vm.on('COMPILE_ERROR', (target, error) => {
        const msg = String(error);
        if (msg.includes('Script explicitly disables compilation')) return;
        emit('compileError', {sprite: target.getName(), error: msg});
    });
    runtime.on('RUNTIME_STARTED', () => emit('clearCompileErrors'));
    ```
  - **`crates/rw-core/src/lib.rs`**:
    - Add `#[derive(Debug, Clone, PartialEq, Eq)] pub struct CompileError { pub sprite: String, pub error: String }`.
    - Add `pub compile_errors: Vec<CompileError>` to `AppState`.
    - Add `Event::CompileError { sprite: String, error: String }` and `Event::ClearCompileErrors`.
    - In `AppState::apply`:
      - `Event::CompileError { sprite, error }`: deduplicate if identical `(sprite, error)` already exists, push up to 100 entries.
      - `Event::ClearCompileErrors` and `Event::ProjectLoaded { .. }`: `self.compile_errors.clear()`.
  - **`crates/rw-gui/src/menu_bar.rs:271-276`**:
    - Replace `let show_compiler_errors = is_pixel_state("menu-compiler-errors");` with:
      `let show_compiler_errors = !state.compile_errors.is_empty() || is_pixel_state("menu-compiler-errors");`
    - Set `has_caret = true` on `BarKind::Compiler` button (matching `menu-bar.jsx:507-512` warning icon + caret!).
  - **`crates/rw-gui/src/menu_bar.rs:608-616`** (`compiler_errors_menu`):
    - Render localized `tw.menuBar.reportError1` ("Some scripts could not be compiled.") and clickable `tw.menuBar.reportError2` ("This is a bug. Please report it.") opening `FEEDBACK_URL` (`https://github.com/TurboWarp/scratch-gui/issues`).
    - Render every real entry in `state.compile_errors` formatted via `rw_i18n::t_args("tw.menuBar.compileError", "{sprite}: {error}", &[("sprite", &e.sprite), ("error", &e.error)])` (fallback to `"Sprite1: Example compiler error"` ONLY when `state.compile_errors.is_empty() && is_pixel_state("menu-compiler-errors")`).

### 2.3 `Loader` Wiring (`crates/rw-gui/src/modals/loader.rs`, `web/host.js`, `web/events.js`)
- **`web/host.js:334-369`**: On non-pixeltest `loadProject` calls, emit `emit('projectLoadStart', { creating: data === defaultProject })` before starting deserialization. On `loadProject` completion (`projectLoaded`) or error (`projectLoadError`) or extension pre-check abort, emit `projectLoadEnd` (or close on `projectLoaded` / `projectLoadError`).
- **`web/events.js`**: Wire `vm.runtime.on('ASSET_PROGRESS', (finished, total) => emit('assetProgress', { loaded: finished, total }))` (throttled to <= 15Hz or on `finished === total`).
- **`crates/rw-core/src/lib.rs` & `crates/rw-core/src/modals.rs`**:
  - Add `Event::ProjectLoadStart { creating: bool }`, `Event::ProjectLoadEnd`, `Event::AssetProgress { loaded: usize, total: usize }`.
  - In `AppState::apply`:
    - `ProjectLoadStart { creating }` -> `self.modals.show_loader(creating)` (skip during `?pixeltest` mode).
    - `AssetProgress { loaded, total }` -> update `self.modals.loader.loaded` / `total`.
    - `ProjectLoaded` / `ProjectLoadError` / `ProjectLoadEnd` -> `self.modals.hide_loader()`.

### 2.4 Custom Extension Modal Fixes (`crates/rw-gui/src/modals/custom_extension.rs`)
- **Trusted URL Notice (`L169-173`)**: When tab is `Url` and `ext.url.starts_with("https://extensions.turbowarp.org/") || ext.url.starts_with("http://localhost:8000/")`, render green/info notice box (`tw.customExtensionModal.trusted`: `"This extension is trusted and will run without a sandbox."`) using `warning_box(..., false)` and hide/disable the manual sandbox toggle (matching `custom-extension-modal.jsx:199-215`).
- **Enter Submit (`L165-166`)**: When URL `TextInput` has focus and `ui.input(|i| i.key_pressed(egui::Key::Enter))` and `has_valid_input(ext)`, set `load_clicked = true`.
- **Label Click Toggles Unsandboxed (`L375-394`)**: Expand `checkbox_resp` hit rect to cover both the checkbox AND the `"Run without sandbox"` label text (`Rect::from_min_max(box_rect.min, pos2(label_end_x, row_bottom))`) with `CursorIcon::PointingHand`.
- **Flexible `Load` Button Width (`L274-277`)**: Compute `let load_w = (text::measure(ui.ctx(), &load_label, TextStyle::gui(14.0).bold()).x + 32.0).max(60.0);` instead of hardcoded `60.0` (fixes clipped JA/DE/FR button labels).
- **Fix Nonexistent i18n Key (`L204`)**: Replace `tw.customExtensionModal.drop` with `tw.fileInput.none` (`"No file selected."`) when empty and `tw.fileInput.selected` (`"Selected: {file}"`) when a file is chosen.
- **Dark-Mode Fixes (`L161, 198, 247, 299`)**: Use `theme.input_background` for text inputs/dropzone instead of `pal.ui_white`, and `Color32::WHITE` for Load button text.
- **Pass `unsandboxed` Flag on Load**: Send `Command::Raw { method: "extensionManager.loadExtensionURL", args_json: serde_json::to_string(&(&url, ext.unsandboxed)) }` so `web/security-manager.js` records the user's sandbox choice without re-prompting.

---

## Section 3: File I/O, Dirty Confirm, File System Access API, `TWSaveStatus`, `document.title`, Player/Username/Cloud & Uploads

### 3.1 `beforeunload` & Dirty Confirm (`File > New` / `File > Load`)
- **`web/host.js`**:
  - Track `let projectChanged = false;` (`true` on `vm.on('PROJECT_CHANGED', ...)`, `false` on `projectLoaded`, `saveProject`, `tw.saveToHandle`, `tw.saveAsNew`).
  - Register `window.addEventListener('beforeunload', event => { if (projectChanged && !isEmbedded) { event.preventDefault(); event.returnValue = ''; } });`.
- **`crates/rw-gui/src/menu_bar.rs:50-70, 232-235, 836-837`**:
  - Add `#[derive(Clone, Copy)] enum PendingFileAction { NewProject, LoadFromComputer }` and `pending_file_confirm: Option<(u64, PendingFileAction)>` on `MenuBarState`.
  - On each frame, poll `state.modals.take_confirm_result(id)`:
    - If `Some(true)`: execute `PendingFileAction::NewProject` -> `raw(rt, "tw.newProject", "[]")`; or `PendingFileAction::LoadFromComputer` -> `file_load::pick_and_load(rt)`.
  - On `File > New` (L836) and `File > Load from your computer` (L837) and `Cmd/Ctrl+O` (L234):
    - If `state.project_changed`: call `let id = state.modals.show_confirm(rw_i18n::t("gui.sharedMessages.replaceProjectWarning", "Replace contents of the current project?"));` and store `menu_state.pending_file_confirm = Some((id, action));` — do **NOT** execute immediately!
    - Else: execute immediately.
  - Matches `verify_batches.mjs:4210-4251` (`DirtySprite` stays alive until confirmed).

### 3.2 `file_load.rs` -> `loadProjectFile` (Restores `.sb`/`.sb2` & Title)
- **`crates/rw-gui/src/menu_bar/file_load.rs:39-78`**:
  - On `wasm32`: delete the dead `<input accept=".sb3">` + `PENDING` queue implementation. `pick_and_load(rt)` simply dispatches `rt.send(Command::Raw { method: "loadProjectFile".into(), args_json: "[]".into() })`. `poll_pending` becomes a no-op on `wasm32`.
  - On native (`L10-20`): update file dialog extension filter to `&["sb3", "sb2", "sb"]`.
- **`web/host.js:257-263, 406`**:
  - `#project-file` already has `accept=".sb,.sb2,.sb3"` and extracts project title from filename (`file.name.replace(/\.(sb3?|sb2)$/i, '')`)!
  - When File System Access API (`showOpenFilePicker`) is available, `loadProjectFile` can use `showOpenFilePicker({ types: [{ description: 'Scratch Project', accept: { 'application/x.scratch.sb3': ['.sb3', '.sb2', '.sb'] } }], excludeAcceptAllOption: true })`, capturing `fileHandle` (if `.sb3`) and reading `await handle.getFile()`, falling back to `file.click()` on `NotAllowedError` / unavailability (and ignoring `AbortError`).

### 3.3 File System Access API (`Save to {file}` / `Save as...` / `Save to separate file...`)
- **Reference**: `reference/scratch-gui/src/lib/tw-file-system-access.js`, `reference/scratch-gui/src/containers/sb3-downloader.jsx`.
- **`web/host.js`**:
  - Port `isFileSystemAccessSupported()`: `typeof window.showSaveFilePicker === 'function' && window.self === window.top` (note: cross-origin iframes throw `SecurityError` on `showSaveFilePicker`).
  - Track `let fileHandle = null;`. Clear `fileHandle = null` on `tw.newProject`, loading a URL/ID project, loading a `.sb`/`.sb2` file, or loading a restore point.
  - Emit `emit('fileSystemAccessChanged', { available: isFileSystemAccessSupported(), handle_name: fileHandle?.name ?? null })` on boot and whenever `fileHandle` changes.
  - Implement:
    - `writeProjectToHandle(handle)`: `const writable = await handle.createWritable(); const blob = await vm.saveProjectSb3(); await writable.write(blob); await writable.close(); projectChanged = false; emit('projectSaved');`
    - `'tw.saveToHandle'`: if `fileHandle`, write to it; else fall back to `'tw.saveAsNew'`.
    - `'tw.saveAsNew'`: call `showSaveFilePicker({ suggestedName: `${title || 'Project'}.sb3`, types: [{ description: 'Scratch 3 Project', accept: { 'application/x.scratch.sb3': ['.sb3'] } }], excludeAcceptAllOption: true })` (ignore `AbortError`), set `fileHandle`, update `title` from `handle.name`, emit `fileSystemAccessChanged`, call `writeProjectToHandle(handle)`.
    - `'tw.smartSave'`: if `isFileSystemAccessSupported()` -> `fileHandle ? tw.saveToHandle() : tw.saveAsNew()`; else `saveProject()` (legacy download).
  - **CRITICAL (`web/host.js:481-484`)**: Add `'tw.saveToHandle'`, `'tw.saveAsNew'`, `'tw.smartSave'`, `'saveProject'` to the `immediate` Set so `showSaveFilePicker()` runs synchronously inside the user gesture!
- **`crates/rw-core/src/lib.rs`**:
  - Add `pub fs_access_available: bool`, `pub fs_handle_name: Option<String>` to `AppState`.
  - Add `Event::FileSystemAccessChanged { available: bool, handle_name: Option<String> }` and `Event::ProjectSaved`.
  - In `AppState::apply`: `Event::ProjectSaved` sets `self.project_changed = false`.
- **`crates/rw-gui/src/menu_bar.rs:230-232, 755-781`**:
  - `Cmd/Ctrl+S` calls `raw(rt, "tw.smartSave", "[]")`.
  - File menu save section:
    - If `state.fs_access_available`:
      - If `let Some(name) = &state.fs_handle_name`: `Entry::item(rw_i18n::t_args("tw.saveTo", "Save to {file}", &[("file", name)]))` -> `tw.saveToHandle`.
      - `Entry::item(rw_i18n::t("tw.saveAs", "Save as..."))` -> `tw.saveAsNew`.
      - `Entry::item(rw_i18n::t("tw.oldDownload", "Save to separate file..."))` -> `saveProject`.
    - Else:
      - `Entry::item(rw_i18n::t("gui.menuBar.downloadToComputer", "Save to your computer"))` -> `saveProject`.

### 3.4 `TWSaveStatus` on Menu Bar Right
- **Reference**: `reference/scratch-gui/src/components/menu-bar/tw-save-status.jsx`, `save-status.css`.
- **`crates/rw-gui/src/menu_bar.rs:543-600`**:
  - When `!player && state.project_changed && !has_inline_alert`:
    - Label: if `state.fs_access_available` and `let Some(name) = &state.fs_handle_name`, `rw_i18n::t_args("tw.menuBar.saveAs", "Save as {file}", &[("file", name)])`; else `rw_i18n::t("gui.menuBar.downloadToComputer", "Save to your computer")`.
    - Paint right-aligned (left-aligned in RTL), positioned before any right-side addon widget (`block-count`) with `8.0` px horizontal padding, full `48.0` px height, `12.0` px bold `theme.menu_bar_foreground` text, hover background `theme.ui_black_transparent`, `CursorIcon::PointingHand`.
    - Click dispatches `raw(rt, "tw.smartSave", "[]")`.

### 3.5 `document.title` Sync & Localized Default Project Title (includes `41250b9b` P1-2)
- **Reference**: `reference/scratch-gui/src/lib/titled-hoc.jsx`, `reference/scratch-gui/src/playground/render-interface.jsx`, `reference/scratch-gui/src/playground/embed.jsx`, `reference/scratch-gui/src/playground/addon-settings.jsx`.
- **`crates/rw-app/src/lib.rs:110` & `crates/rw-core/src/lib.rs`**:
  - Track `is_default_title: bool` (initialized `true` unless `?project_title=` was specified or `Event::ProjectMetadata` supplied a custom title).
  - Initialize `state.project_title` to `?project_title=` if present, else `rw_i18n::t("tw.gui.defaultProjectTitle", "Project")` (e.g. `"プロジェクト"` in JA).
  - On locale change: if `is_default_title`, update `state.project_title = rw_i18n::t("tw.gui.defaultProjectTitle", "Project")`!
  - Add helper `sync_document_title(state: &AppState, is_addons_page: bool)` on `wasm32`:
    - If `is_addons_page`: `format!("{} - TurboWarp", rw_i18n::t("tw.addons.settings.title", "Addon Settings"))` (gives `"アドオン設定 - TurboWarp"` in JA — fixes `41250b9b` P1-2!).
    - Else if `state.embedded`: `format!("{} - TurboWarp", rw_i18n::t("tw.embed.title", "Embedded Project"))` (`"Embedded Project - TurboWarp"` — fixes `41250b9b` P1-2!).
    - Else if `state.project_title.trim().is_empty() || state.is_default_title`: `format!("TurboWarp - {}", rw_i18n::t("tw.guiDefaultTitle", "Run Scratch projects faster"))`.
    - Else: `format!("{} - TurboWarp", state.project_title)`.
    - Only write `document.set_title(&next)` when the computed title changes.
- **`web/main.js:151-155`**: Remove the hardcoded `document.title = 'Addon Settings - TurboWarp';` (or keep as initial pre-WASM fallback that `AddonsPageApp::new` immediately overwrites with localized `sync_document_title`!).

### 3.6 `See Project Page` & Player -> "See inside" `warpTimer` Fix (includes `ee9f2409` P1)
- **`crates/rw-gui/src/menu_bar.rs:1061-1070`**:
  - On clicking `See Project Page` button: set `state.player_only = true;` and send `raw(rt, "tw.setInEditor", "[false]")` (replacing the dead `tw.openProjectPage` call).
  - Matches `verify_batches.mjs:4260-4278`.
- **`web/host.js:411`**:
  - Replace `'tw.setInEditor': inEditor => vm.setInEditor(Boolean(inEditor)),` with:
    ```js
    'tw.setInEditor': inEditor => {
        const ed = Boolean(inEditor);
        vm.setInEditor(ed);
        // Matches reference/scratch-gui/src/containers/blocks.jsx:215-217:
        // editor enables warpTimer to prevent infinite-loop hangs while editing;
        // player mode keeps warpTimer off (unless ?stuck).
        vm.setCompilerOptions({warpTimer: ed || Boolean(params.has('stuck'))});
        if (ed) {
            editor.markEnteredEditor();
            cloud.onEnteredEditor();
        }
    },
    ```
  - Fixes `ee9f2409` P1 (`warpTimer: false` editor hang hazard after Player -> See inside) AND unlocks auto-save restore points AND disables cloud variables upon entering editor!

### 3.7 Player Footer & URL Input Sync (`crates/rw-app/src/lib.rs:888-1075`)
- **`crates/rw-app/src/lib.rs:951-959`**: Sync `self.player_url_input` whenever `state.project_id` changes externally (track `last_synced_project_id: Option<String>`).
- **`crates/rw-app/src/lib.rs:888-1075` (`show_player`)**:
  - Wrap the below-stage player content in `egui::ScrollArea::vertical()` (taking available height below the stage card) so narrow/short viewports never clip player links or footer.
  - Render TurboWarp Footer (`reference/scratch-gui/src/components/tw-footer/footer.jsx`):
    - Disclaimer text (`tw.footer.disclaimer`, `tw.footer.scratchDisclaimer` with clickable `https://scratch.org/`).
    - 3 link columns:
      1. `Credits` (opens `ModalKind::About` or `https://turbowarp.org/credits.html`)
      2. `TurboWarp Desktop`, `TurboWarp Packager`, `Embedding`, `URL Parameters`, `Documentation`
      3. `Feedback & Bugs`, `Source Code`, `Privacy Policy`

### 3.8 `ModalKind::Username` (20-Char Regex + Reset)
- **Reference**: `reference/scratch-gui/src/containers/tw-username-modal.jsx`, `components/tw-username-modal/username-modal.jsx`.
- **`crates/rw-core/src/modals.rs`**:
  - Add `ModalKind::Username` and `pub username_modal: UsernameModalState { pub value: String, pub must_change: bool }`.
  - Add `Modals::show_username(&mut self, current: &str, must_change: bool)`.
- **`crates/rw-gui/src/menu_bar.rs:859-865`**: Replace `state.modals.show_prompt(...)` for `Edit > Change Username` with `state.modals.show_username(&state.username, false)`.
- **`crates/rw-gui/src/modals/dialogs.rs` + `crates/rw-gui/src/modals.rs`**:
  - Implement `show_username_modal`:
    - Width `450.0`, title `rw_i18n::t("tw.usernameModal.title", "Change Username")`.
    - Validation: `value.len() <= 20 && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')` (matches `/^[a-zA-Z0-9_-]{0,20}$/`).
    - When `must_change`, render `tw.usernameModal.mustChange` + `tw.usernameModal.mustChange.resetIt`.
    - Text input (max 20 chars, auto-focused on open; Enter submits if valid).
    - Help paragraphs: `tw.usernameModal.help` and `tw.usernameModal.help2`.
    - Buttons: `Reset` (`tw.usernameModal.reset` -> generates `format!("player{}", rng_1000_9999)` or dispatches `tw.resetUsername` and closes), `Cancel`, `OK` (disabled when invalid).
    - On submit: sets `state.username`, persists to `localStorage['tw:username']` (via `tw.setUsername`), sends `Command::Raw { method: "tw.setUsername", args_json }`.

### 3.9 `?cloud_host=` + `CloudProvider` + `Edit > Cloud Variables are not Available`
- **Reference**: `reference/scratch-gui/src/lib/cloud-provider.js`, `lib/cloud-manager-hoc.jsx`, `containers/tw-cloud-toggler.jsx`.
- **New File: `web/cloud-provider.js`**:
  - Port `CloudProvider` (WebSocket client with `handshake` `{ method: 'handshake', user, project_id }`, `set` messages throttled at 50ms via inline throttle timer, exponential backoff reconnect up to 30s, incoming newline-delimited JSON `set` -> `vm.postIOData('cloud', { varUpdate: { name, value } })`, `requestCloseConnection()`).
- **`web/host.js`**:
  - Read `const cloudHost = params.get('cloud_host') || null;` (also accept default TW cloud host `wss://clouddata.turbowarp.org` ONLY when `projectId` is present and `cloud_host` is not explicitly empty; if `?cloud_host=` is empty string, disable cloud).
  - Track `cloudEnabled = Boolean(cloudHost)`, `hasCloudData = false`, `hasEverEnteredEditor = !isPlayerOnly`.
  - Compute `canUseCloudVariables = Boolean(cloudHost) && !hasEverEnteredEditor`.
  - Manage `CloudProvider` connect/disconnect on `vm.runtime.on('HAS_CLOUD_DATA_UPDATE', ...)`, `projectLoaded`, `tw.setUsername`, `tw.toggleCloudVariables`, `onEnteredEditor()`.
  - Emit `emit('cloudVariablesChanged', { enabled: cloudEnabled && canUseCloudVariables, available: canUseCloudVariables })`.
  - Expose on `window.rustwarpHost`: `get playerOnly() { return !inEditor; }` and `setCloudEnabled(enabled)` (fixing `web/addons/index.js:68, 89-92`).
- **`crates/rw-core/src/lib.rs`**:
  - Add `pub can_use_cloud_variables: bool` to `AppState` (default `false`).
  - Update `Event::CloudVariablesChanged { enabled: bool, #[serde(default)] available: Option<bool> }` so `AppState::apply` updates `self.cloud_variables_enabled = enabled` and `if let Some(avail) = available { self.can_use_cloud_variables = avail; }`.
- **`crates/rw-gui/src/menu_bar.rs:812-819`**:
  - When `!state.can_use_cloud_variables`: render `Entry::item(rw_i18n::t("tw.menuBar.cloudUnavailable", "Cloud Variables are not Available")).disabled()`.
  - Else: render toggleable `tw.menuBar.cloudDisable` / `tw.menuBar.cloudEnable` dispatching `tw.toggleCloudVariables`.

### 3.10 `ModalKind::Confirm` Enter Key & Dark Mode (`crates/rw-gui/src/modals/dialogs.rs:36-142`)
- Add `if ui.ctx().input(|i| i.key_pressed(egui::Key::Enter)) { confirmed = Some(true); }` inside `show_confirm`.
- Fix dark-mode button styling: OK button text `Color32::WHITE`, Cancel button fill `theme.input_background` (instead of `pal.ui_white`).

### 3.11 `uploadSprite` Accepts `.png` / Images & Animated `.gif` (`web/asset-actions.js:93-96`)
- **Required by**: `verify_batches.mjs:4421-4479` (`png_hero.png` >= 1 costume, `gif_anim.gif` >= 2 costumes!).
- **Reference**: `reference/scratch-gui/src/lib/file-uploader.js`, `reference/scratch-gui/src/lib/gif-decoder.js`.
- **`web/asset-actions.js:93-96`**:
  - Change `uploadSprite` file picker accept to `'.svg,.png,.bmp,.jpg,.jpeg,.jfif,.webp,.gif,.sprite,.sprite2,.sprite3'`.
  - If filename ends with `.sprite`, `.sprite2`, `.sprite3` (or bytes start with ZIP `PK\x03\x04` or JSON `{`): call `vm.addSprite(bytes)`.
  - Otherwise (image file: `.png`, `.jpg`, `.jpeg`, `.jfif`, `.bmp`, `.webp`, `.svg`, `.gif`):
    - Decode into 1+ costumes using `decodeImageFileToCostumes(file, bytes, vm)`:
      - **Animated GIF (`.gif` or `image/gif`)**:
        - Primary path: `if (typeof ImageDecoder === 'function')`: `new ImageDecoder({ data: bytes, type: 'image/gif' })`, `await decoder.tracks.ready`, loop `i = 0 .. decoder.tracks.selectedTrack.frameCount - 1`, `const { image } = await decoder.decode({ frameIndex: i })`, draw onto 2D canvas, export PNG `Uint8Array`, `image.close()`, store via `vm.runtime.storage.createAsset(ImageBitmap, PNG, pngBytes, null, true)` -> costume entry `{ name: frameCount > 1 ? `${baseName}${i + 1}` : baseName, dataFormat: 'png', asset, md5ext: `${asset.assetId}.png`, bitmapResolution: 2, rotationCenterX: w, rotationCenterY: h }` (or `bitmapResolution: 1, rotationCenterX: w / 2, rotationCenterY: h / 2`). Close `decoder`.
        - Fallback (when `ImageDecoder` is absent): tiny pure-JS GIF87a/89a LZW frame splitter (or single bitmap fallback if non-animated).
      - **SVG**: create `ImageVector` / `SVG` asset with `dataFormat: 'svg'`.
      - **Raster (`.png`/`.jpg`/`.bmp`/`.webp`)**: normalize non-PNG/JPG (e.g. `.bmp`/`.webp`) via 2D canvas to PNG; measure natural dimensions via `createImageBitmap`; create `ImageBitmap` asset.
    - Build sprite JSON:
      ```js
      const sprite = {
          isStage: false,
          name: baseName,
          variables: {}, lists: {}, broadcasts: {}, blocks: {}, comments: {},
          currentCostume: 0,
          costumes: costumes.map(({asset, ...c}) => ({...c, assetId: asset.assetId})),
          sounds: [],
          volume: 100, visible: true, x: 0, y: 0, size: 100, direction: 90,
          draggable: false, rotationStyle: 'all around',
      };
      // Pre-populate storage asset cache so vm.addSprite finds every costume asset immediately
      for (const c of costumes) vm.runtime.storage.cache(c.asset); // or pass assets via storage
      await vm.addSprite(JSON.stringify(sprite));
      ```
      *(Verify how `vm.addSprite` loads assets from `vm.runtime.storage` — `loadCostume` fetches via `storage.get(assetId)` or `vm.addCostume` after creating sprite! To guarantee `vm.addSprite` resolves every asset without network fetch, either build an in-memory JSZip `.sprite3` archive containing `sprite.json` + `<md5ext>` buffers and pass `await zip.generateAsync({type:'uint8array'})` to `vm.addSprite(zipBytes)`, OR call `vm.addSprite` with the first costume's `.sprite3` and add remaining costumes via `vm.addCostume`. Creating a minimal uncompressed ZIP buffer using JSZip — already in `scratch-vm`'s dependencies — is 15 lines and 100% bulletproof across all `scratch-vm` versions!)*
  - Wire the same `decodeImageFileToCostumes` into `uploadCostume` and `uploadBackdrop` so animated GIFs also split into multiple costumes/backdrops.

---

## Section 4: `web/fast-sb3.js` Fixes

### Root Causes (from `w3-web-js-bridge-audit` T9 & `w3-sb2-formats-uploads`)
1. `inflateRawNative` (`L81-96`) does not catch `writePromise` rejection on corrupt deflate streams -> unhandled Promise rejection.
2. `projectJson` (`L223-237`) calls raw `JSON.parse` without stripping `\b` (`\u0008`) and without running `scratch-parser`'s AJV validator / `@turbowarp/sb3fix` -> 0-costume sprites, null comments, and repairable `.sb3` files crash inside `vm.deserializeProject`.
3. `knownMd5ByBuffer` (`L239-260`) trusts the ZIP entry filename as the asset's MD5 -> `mismatched-hash.sb3` fails or corrupts asset deduplication.

### Surgical Changes in `web/fast-sb3.js`
- **`L81-96` (`inflateRawNative`)**:
  - Attach `writePromise.catch(() => {})` immediately before reading from `reader` (and `await writePromise` inside the `finally` or `try` after closing so corrupt streams reject cleanly through the function's returned Promise instead of emitting `unhandledrejection`).
- **`L223-237` (Parse, `\b` Strip & Validate via `scratch-parser`/`@turbowarp/sb3fix`)**:
  - Import `validate` from `scratch-parser/lib/validate` (already installed in `web/node_modules/scratch-parser/lib/validate.js` — runs AJV schema validation and automatically invokes `@turbowarp/sb3fix` on validation failure!).
  - Strip `\b` / `\u0008` using the exact odd-backslash loop from `web/node_modules/scratch-parser/lib/parse.js:21-35` before `JSON.parse`:
    ```js
    const stripped = rawText.replace(/\\*[\b\u0008]/g, match => {
        const backslashes = match.length - 1;
        return backslashes % 2 === 1 ? match : match.slice(0, backslashes);
    });
    ```
  - Validate before deserializing:
    ```js
    const validated = await new Promise((resolve, reject) => {
        validate(true, projectJson, (err, res) => (err ? reject(err) : resolve(res)));
    });
    if (!validated || validated.projectVersion !== 3) return false; // fall back to vm.loadProject
    ```
  - If `validate` throws (or repairs fail), return `false` so `web/host.js` falls back to `vm.loadProject(data)` (which either handles SB2/SB1 or surfaces a clean `ProjectLoadError`).
- **`L239-260` (True MD5 via `storage.md5`)**:
  - Remove `knownMd5ByBuffer` filename-trusting shortcut.
  - Compute true MD5 using `storage.md5(assetData)` (`@turbowarp/scratch-storage/src/ScratchStorage.js:35`), memoized per `Uint8Array` via `const md5ByBuffer = new WeakMap();` and cached in `assetCache` keyed by `${assetType?.name}:${dataFormat}:${realMd5}`.
- **`L262-270` (`deserializeProject` & `.sb3` extension pre-check)**:
  - Run `precheckProjectExtensions(projectJson, security)` BEFORE `vm.deserializeProject(projectJson, fastZip)`. If the user denies an untrusted extension, return `'aborted'` (handled in `web/host.js` without wiping targets and without calling `vm.loadProject`!).

---

## Section 5: `web/restore-points.js`, `web/editor-actions.js`, & Restore Points UI

### Root Causes (from `w3-persistence-multitab` & `w3-stress-leaks-post-b2`)
1. Auto-save runs in `?player` / `?embed` modes because `editor-actions.js` does not gate on `hasEverEnteredEditor`.
2. In `web/restore-points.js`, `openDB` returns `null` when IndexedDB throws/is unavailable and transactions lack `onabort` handlers, AND `generateThumbnail` errors are uncaught inside `createRestorePoint` -> permanently deadlocks the serialized `operations` queue!
3. Opening/deleting/closing Restore Points leaks `6.91 MB` of GPU/VRAM textures because `bytes://restore-point-thumb/{id}.png` images are never evicted with `ctx.forget_image`.
4. Relative timestamps are hardcoded English instead of localized `Intl.RelativeTimeFormat`, and pressing `Escape` closes the whole modal instead of the open interval dropdown.

### Surgical Changes

#### 5.1 Gate Auto-Save on `hasEverEnteredEditor` (`web/editor-actions.js:22-28, 94-106`, `web/host.js:322-326`)
- Pass `isPlayerOnly` (true when `?player`, `?embed`, or `/fullscreen.html` / player mode) into `editorActions(vm, ..., { isPlayerOnly })`.
- Maintain `let hasEverEnteredEditor = !isPlayerOnly;`.
- Expose `markEnteredEditor()` which sets `hasEverEnteredEditor = true` and schedules auto-save if `interval > 0` and project is dirty.
- In `scheduleRestore()` and `vm.on('PROJECT_CHANGED', ...)`: `if (!hasEverEnteredEditor) return;`.

#### 5.2 Fix `operations` Queue Deadlock & `transaction.onabort` (`web/restore-points.js`)
- **`L38-72` (`openDB`)**:
  - Wrap `typeof indexedDB` and `indexedDB.open(...)` in `try/catch` (handles `SecurityError` in sandboxed/private iframes).
  - On failure/missing IDB, reject with `new Error('IndexedDB is not available')` (never resolve `null`!).
- **Every IDB transaction (`L167, 317, 404, 421, 454, 474, 495, 556, 600, 679`)**:
  - Attach `transaction.onabort = event => reject(new Error(\`Transaction aborted: ${transaction.error || event.target?.error || 'unknown'}\`));` alongside `transaction.onerror`.
- **`L277-295` (`generateThumbnail`)**:
  - Wrap `vm.renderer.requestSnapshot(...)` in `try/catch` and race with a `5000ms` timeout that rejects (or resolves fallback empty thumbnail) so a lost WebGL context never hangs the queue forever.
- **`L303-397` (`createRestorePoint`)**:
  - Attach `.catch(err => reject(err))` to `generateThumbnail(vm)`!
  - Fix `deleteUnknownKeys` (`L110-128`) and `writeMissingAssets` (`L334-348`) so request `onerror` rejects the inner Promise instead of leaving it unsettled.
- **`operations` queue wrapper**: ensure `.then(fn, fn)` always recovers the chain tail even if a queued operation rejects, so one failed call never permanently bricks subsequent calls.

#### 5.3 Evict Thumbnail Textures (`ctx.forget_image`) (`crates/rw-gui/src/modals/dialogs.rs:258-303, 643-660, 987-990`)
- Track loaded thumbnail URIs (`Vec<String>` or `HashSet<String>` of `"bytes://restore-point-thumb/{id}.png"`) inside `RestorePointsState` (in `crates/rw-core/src/modals.rs`).
- Whenever a point's thumbnail is rendered (`dialogs.rs:987-990`), record its URI in `rp.loaded_thumb_uris`.
- When:
  1. A point is deleted (`Delete` button or `Delete all`),
  2. `Event::RestorePointsUpdated` removes old IDs (evict any tracked URI whose ID is no longer in `rp.points`), or
  3. `ModalKind::RestorePoints` closes (via `×`, backdrop, `Escape`, or `Load`):
  call `for uri in rp.loaded_thumb_uris.drain(..) { ctx.forget_image(&uri); }`!

#### 5.4 Localized Timestamps, Duplicate `{error}` Fix, & `Escape` for Interval Dropdown (`crates/rw-gui/src/modals/dialogs.rs`)
- **`L1089-1114` (`format_relative_time`)**:
  - On `wasm32`, format relative timestamps using `Intl.RelativeTimeFormat(rw_i18n::locale_code(), { numeric: 'auto' })` via `js_sys::Reflect` (matching `reference/scratch-gui/src/components/tw-restore-point-modal/restore-point.jsx:13, 114`), falling back to localized/English text on native.
- **`L507-520`**: Fix duplicate `{error}` interpolation when formatting restore point error banner.
- **`L317-320, 832-835, 914-924`**: Before calling `frame::show(...)` (or using a `close_on_escape: !rp.dropdown_open` flag on `ModalSpec`), check:
  ```rust
  if rp.dropdown_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
      rp.dropdown_open = false;
      // Do NOT close the modal on this Escape press
  }
  ```

---

## Section 6: `web/video-provider.js`

### Root Causes (from `w3-web-js-bridge-audit` T8)
1. `enableVideo()` (`L10-32`) crashes with `TypeError` when `navigator.mediaDevices` is undefined (insecure origin / restricted iframe) or leaves unhandled rejections when `getUserMedia` / `video.play()` fails.
2. Missing `get videoReady()` getter expected by `scratch-vm`'s video sensing extension (`T8_video_provider_missing_videoReady`).

### Surgical Changes in `web/video-provider.js`
- **`L10-32` (`enableVideo`)**:
  ```js
  enableVideo () {
      this.enabled = true;
      if (this.video.srcObject) return Promise.resolve();
      if (!navigator.mediaDevices || typeof navigator.mediaDevices.getUserMedia !== 'function') {
          this.enabled = false;
          return Promise.resolve();
      }
      if (!this.pending) {
          this.pending = navigator.mediaDevices.getUserMedia({
              video: {width: {ideal: 480}, height: {ideal: 360}},
              audio: false,
          }).then(async stream => {
              if (!this.enabled) {
                  for (const track of stream.getTracks()) track.stop();
                  return;
              }
              this.video.srcObject = stream;
              await this.video.play();
          }).catch(() => {
              this.disableVideo();
          }).finally(() => {
              this.pending = null;
          });
      }
      return this.pending;
  }
  ```
- **Add `videoReady` getter**:
  ```js
  get videoReady () {
      return Boolean(
          this.enabled &&
          this.video &&
          this.video.srcObject &&
          this.video.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA
      );
  }
  ```

---

## Section 7: WebGL Resilience (`max_texture_dimension_2d` Clamp, Real `webglcontextrestored`, `willReadFrequently`)

### 7.1 Clamp `max_texture_dimension_2d` to `adapter.limits()` (`crates/rw-app/src/lib.rs:1633, 1700`)
- **Root Cause**: `egui-wgpu` defaults to requesting `max_texture_dimension_2d = 8192` or `downlevel_webgl2_defaults()`, which crashes startup on GPUs/WebGL2 drivers advertising `max_texture_dimension_2d` of `4096` or `2048` (`w3-webgl2-fallback-e2e`).
- **Surgical Change**:
  - In `crates/rw-app/src/lib.rs`, create `fn web_options() -> eframe::WebOptions`:
    ```rust
    #[cfg(target_arch = "wasm32")]
    fn web_options() -> eframe::WebOptions {
        let mut options = eframe::WebOptions::default();
        if let eframe::egui_wgpu::WgpuSetup::CreateNew(ref mut create_new) = options.wgpu_options.wgpu_setup {
            create_new.device_descriptor = std::sync::Arc::new(|adapter| {
                let adapter_limits = adapter.limits();
                let mut required_limits = if adapter.get_info().backend == wgpu::Backend::Gl {
                    wgpu::Limits::downlevel_webgl2_defaults()
                } else {
                    wgpu::Limits::default()
                };
                required_limits.max_texture_dimension_2d =
                    8192.min(adapter_limits.max_texture_dimension_2d);
                wgpu::DeviceDescriptor {
                    label: Some("egui wgpu device"),
                    required_features: wgpu::Features::default(),
                    required_limits,
                    memory_hints: wgpu::MemoryHints::default(),
                    trace: wgpu::Trace::Off,
                    experimental_features: wgpu::ExperimentalFeatures::disabled(),
                }
            });
        }
        options
    }
    ```
  - Use `web_options()` in both `start()` (`L1633`) and `start_addons()` (`L1700`).

### 7.2 Real `webglcontextrestored` Recovery for `#stage-canvas` & `#rustwarp-canvas`
- **Root Cause (`w3-webgl2-fallback-e2e`)**:
  - `#stage-canvas` (`web/host.js:192-210`) only calls `renderer.draw()` on `webglcontextrestored`, which fails because all WebGL shaders/buffers/textures on the old `RenderWebGL` instance belong to the dead GL context (`INVALID_OPERATION` spam + blank stage).
  - `#rustwarp-canvas` (`web/main.js:147-150`) only calls `notify()`, leaving `wgpu` bound to the lost GL context (permanent black screen / `INVALID_OPERATION` flood).
- **Surgical Changes**:
  - **`#stage-canvas` (`web/host.js:192-210`, `web/stage.js`)**:
    - On `webglcontextrestored` for `stageCanvas`:
      1. Capture current stage size `[w, h] = [vm.runtime.stageWidth, vm.runtime.stageHeight]`, `hq = renderer.useHighQualityRender`, and `customFonts` map.
      2. Construct fresh `const nextRenderer = new Renderer(stageCanvas, -w / 2, w / 2, -h / 2, h / 2);`.
      3. Re-install `installFastSvgSkin(nextRenderer)`, `nextRenderer._rwAttachVm(vm)`, `nextRenderer.setUseHighQualityRender(hq)`, re-attach `nextRenderer.overlayContainer` into `#stage-overlays`.
      4. Call `vm.attachRenderer(nextRenderer)` and update the mutable `renderer` binding in `host.js` AND `stage.setRenderer(nextRenderer)` in `web/stage.js`.
      5. Rebuild drawables & costume skins for every target in `vm.runtime.targets`:
         - Create new drawable with `nextRenderer.createDrawable(target.isStage ? 'background' : 'sprite')`, assign `target.drawableID`.
         - For each costume in `target.sprite.costumes`: clear stale `costume.skinId = null` and reload skin via `loadCostume` / `vm.runtime.targets` costume re-application (`target.setCostume(target.currentCostume)` + `target.updateAllDrawableProperties()`), and restore pen skin if `vm.runtime.ext_pen` had `_penSkinId` (`nextRenderer.createPenSkin()` + `nextRenderer.createDrawable('pen')`).
      6. Re-sync stage dimensions & call `nextRenderer.draw()`.
  - **`#rustwarp-canvas` (`crates/rw-app/src/lib.rs:1620-1704`, `web/main.js:143-150`, `web/host.js`)**:
    - In `crates/rw-app/src/lib.rs`: store the active `eframe::WebRunner` in a `thread_local! { static RUNNER: RefCell<Option<eframe::WebRunner>> = RefCell::new(None); }`.
    - Export `#[wasm_bindgen] pub async fn restart_ui(canvas_id: String) -> Result<(), JsValue>` (and `restart_addons`):
      - Take existing runner from `RUNNER`, call `runner.destroy()`, create fresh `eframe::WebRunner::new()`, call `.start(...)` with `web_options()`, store new runner in `RUNNER`.
    - In `web/host.js`: expose `host.resyncState()` which re-emits `projectMetadata`, `targetsUpdate`, `emitWorkspaceUpdate`, `runtimeOptions`, `compilerOptions`, `fileSystemAccessChanged`, `cloudVariablesChanged`, and `monitorsUpdate` so the restarted UI immediately reflects live VM state.
    - In `web/main.js:147-150`: on `webglcontextrestored` of `#rustwarp-canvas`, debounce/guard with `let restartingUi = false;`, call `await (isAddonsPage ? restart_addons(canvas.id) : restart_ui(canvas.id))`, then `host?.resyncState?.()`.

### 7.3 `willReadFrequently: true` (`41250b9b` P2-4)
- **`web/assets.js:17`**: Change `sharedThumbCanvas.getContext('2d')` to `sharedThumbCanvas.getContext('2d', {willReadFrequently: true})` (eliminates Chromium readback warning spam during thumbnail generation).

---

## Section 8: Modals Parity (`settings.rs`, `frame.rs`, `prompt.rs`, `data.rs`, `library.rs`)

### 8.1 Advanced Settings Modal (`crates/rw-gui/src/modals/settings.rs`)
- **Localize all 9 labels & helps (`L290-375`)**:
  - Change `texts()` from `&'static str` table to returning `Vec<SettingText>` (or `[SettingText; 9]` with owned `String`s) using `rw_i18n::t(...)` for:
    1. `tw.settingsModal.fps` / `tw.settingsModal.fpsHelp`
    2. `tw.settingsModal.interpolation` / `tw.settingsModal.interpolationHelp`
    3. `tw.settingsModal.highQualityPen` / `tw.settingsModal.highQualityPenHelp`
    4. `tw.settingsModal.warpTimer` / `tw.settingsModal.warpTimerHelp`
    5. `tw.settingsModal.infiniteClones` / `tw.settingsModal.infiniteClonesHelp`
    6. `tw.settingsModal.removeFencing` / `tw.settingsModal.removeFencingHelp`
    7. `tw.settingsModal.removeMiscLimits` / `tw.settingsModal.removeMiscLimitsHelp`
    8. `tw.settingsModal.customStageSize` / `tw.settingsModal.customStageSizeHelp`
    9. `tw.settingsModal.disableCompiler` / `tw.settingsModal.disableCompilerHelp`
  - Also localize tooltip `tw.settingsModal.help` (`L447`) and `tw.settingsModal.largeStageWarning` (`L663`).
- **Fix `{customFramerate}` in Row 0 Help (`verify_batches.mjs:4388-4402`)**:
  - In row 0 (`fpsHelp`), TurboWarp's string is `"Runs scripts 60 times per second instead of 30. {customFramerate}"`.
  - Render the prose with `rw_i18n::t_args("tw.settingsModal.fpsHelp", "Runs scripts 60 times per second instead of 30. {customFramerate}", &[("customFramerate", "")])` (trimming trailing space), so literal `"{customFramerate}"` NEVER appears!
  - Immediately below (or inline clickable link at the existing clickable rect `{x: ~385, y: ~314}` — keep the clickable link geometry aligned with `verify_batches.mjs:4405`!), render clickable `rw_i18n::t("tw.settingsModal.fpsHelp.customFramerate", "Click to use a framerate other than 30 or 60")` which opens the Custom Framerate prompt!
- **Tint `?` Help Icon for Dark Mode (`L433-437, L607-611`, `verify_batches.mjs:4329-4386`)**:
  - `assets/gui/components/tw-settings-modal/help-icon.svg` has no `fill` (defaults to black `#000000`, invisible on `#111111`!).
  - Apply `.tint(pal.text_primary)` (which is light `#eeeeee` in Dark Mode and `#575e75` in Light Mode — guarantees `luminance >= 120` on >= 18 pixels in Dark Mode!).
- **Fix 3-Line Large Stage Warning Height (`L527-531`)**:
  - Measure the actual localized `tw.settingsModal.largeStageWarning` text wrapped to `width - 64.0` + `16.0` vertical padding instead of measuring literal `"warning"`.
  - Paint dark text `Color32::from_rgb(87, 94, 117)` on the yellow warning background `Color32::from_rgb(233, 233, 53)` (readable in both Light and Dark themes).
- **Accept `0` FPS (`ee9f2409` P1 & `verify_batches.mjs:4406-4418`)**:
  - `crates/rw-gui/src/modals/settings.rs:83`: change `if fps > 0.0 && fps.is_finite()` to `if fps >= 0.0 && fps.is_finite()`.
  - `web/host.js:421-424`: change `if (!Number.isFinite(fps) || fps <= 0)` to `if (!Number.isFinite(fps) || fps < 0)`.
- **Auto-Expand Help on Enable**:
  - Whenever a boolean setting transitions `false -> true` (or Custom Stage Size becomes active), set `settings.help_open[index] = true`.
- **RTL Mirroring & Dark-Mode Inputs**:
  - Mirror checkbox/label/`?` icon/inputs in `header`, `boolean_setting`, `custom_stage_size`, `store_project_options` when `rw_i18n::is_rtl()`.
  - Use `theme.input_background` for stage width/height inputs (`L682`) and `Color32::WHITE` for primary button text (`L721`).

### 8.2 Modal Frame (`crates/rw-gui/src/modals/frame.rs`)
- **Clamp Width to Viewport (`L140-144`)**:
  - Change modal box width calculation to `(spec.width.unwrap_or(750.0) + BORDER * 2.0).min(screen.width())` (fixes clipping inside `482×412` embed iframes!).
  - When `screen.height() <= 600.0`, clamp `top = spec.top.min(40.0)` and clamp modal height to `screen.height() - top * 2.0` so short embeds never push buttons off-screen.
- **Single-Circle Close Button (`L338-363`)**:
  - Paint ONE circle (`radius = size / 2.0`, fill `theme.ui_black_transparent` on hover / subtle shadow ring) instead of double-stacked concentric translucent circles.
  - Draw `12×12` `×` (`half = 6.0`, stroke `2.0`) in `Color32::WHITE` (not `pal.ui_white`, which turned dark in Dark Mode).
- **Checkbox (`L378-409`)**:
  - Unchecked fill `theme.input_background` (not `pal.ui_white`), checkmark `Color32::WHITE`.
- **Optional `close_on_escape: bool`** on `ModalSpec` (default `true`): allows `RestorePoints` modal to intercept `Escape` to close its dropdown first.

### 8.3 Prompt Modal (`crates/rw-gui/src/modals/prompt.rs`)
- **Wrap Radio Labels (`L117-162`)**:
  - Compute per-column width `(content.width() - 16.0) / 2.0 - 22.0`; lay out each radio label with `text::layout(..., Overflow::Wrap(col_w))`; advance `y` by `row_max_height + 12.0` (fixes JA `"すべてのスプライト用"` / `"このスプライトのみ"` overlap!).
- **Enter Submits After Radio/Checkbox**:
  - Check `ui.input(|i| i.key_pressed(egui::Key::Enter))` whenever `!cancel_resp.has_focus()` and `!prompt.value.trim().is_empty()` (even if focus moved to radio buttons or cloud checkbox).
- **Tab Order `input -> radios -> cloud checkbox -> Cancel -> OK` (`L249-258`)**:
  - Allocate/interact `cancel_resp` BEFORE `ok_resp` so Tab navigates `Cancel -> OK` (matching DOM order).
- **Focus Rings & `Space`/`Enter` Keyboard Activation**:
  - Paint `Stroke::new(2.0, Color32::from_rgb(0, 95, 204))` focus ring on focused radio, cloud checkbox, Cancel, and OK buttons; support `Space` on radios/checkbox and `Space`/`Enter` on Cancel/OK.
- **Fix Raw Placeholders (`L212, L223`)**:
  - `L212`: use `rw_i18n::t_args(..., &[("number", "10")])` instead of raw `{number}`.
  - `L223`: use `rw_i18n::t_args(..., &[("packager", "TurboWarp Packager")])` instead of raw `{packager}`.
- **RTL Support**: Mirror radio order, checkbox alignment, and button alignment when `rw_i18n::is_rtl()`.

### 8.4 `ellipsize` UTF-8 Safety (`crates/rw-gui/src/modals/data.rs:804-813`) & Library Key Fix (`library.rs:188-189`)
- **`crates/rw-gui/src/modals/data.rs:804-813`**: Replace byte-slice `&text[..max_bytes]` with `let end = text.floor_char_boundary(max_bytes); format!("{}…", &text[..end])` (prevents panic on multi-byte JA/emoji strings!).
- **`crates/rw-gui/src/modals/library.rs:188-189`**: Fix duplicate `tw.confirmIncompatibleExtension` key used for both title and body; use distinct title/body messages matching TurboWarp.

---

## Section 9: Locale Startup/URL/Persistence, `icu.rs`, Live `prefers-color-scheme`, & Embed/DOM Hygiene

### 9.1 Locale Detection Order & No Fresh `tw:language` Pollution (`verify_batches.mjs:4110-4136`)
- **`crates/rw-i18n/src/detect.rs:17-55`**:
  - Enforce exact TurboWarp priority (`reference/scratch-gui/src/lib/detect-locale.js`):
    1. `localStorage['tw:language']` (explicit user choice) — wait: verify `?locale=`/`?lang=` vs `tw:language`! In `detect-locale.js` and `verify_batches.mjs`, `?locale=`/`?lang=` MUST take precedence over `navigator.languages` (and if `?locale=`/`?lang=` is present in URL, it overrides `tw:language` too, just like `detect-locale.js:5-19` checks `window.location.search` BEFORE `navigator.languages`!).
    2. Priority order: **URL `?locale=` / `?lang=`** (resolved via `match_browser_locale` so `?locale=ja-JP` -> `ja`) -> **`localStorage['tw:language']`** -> **`navigator.languages` / `navigator.language`** -> **`Locale::En`**.
- **`crates/rw-i18n/src/lib.rs:126-148`**:
  - Add `pub fn init_locale(locale: Locale)` which updates `CURRENT` and syncs `<html lang="..." dir="...">` (`41250b9b` P1-3) **WITHOUT** writing to `localStorage['tw:language']`.
  - Keep `pub fn set_locale(locale: Locale)` persisting to `localStorage['tw:language']` ONLY when explicitly invoked by user menu selection (`menu_bar/settings.rs` / addon UI).
  - Call `rw_i18n::init_locale(rw_i18n::detect_locale())` in:
    - `crates/rw-app/src/lib.rs:100` (`RustWarpApp::new`)
    - `crates/rw-app/src/lib.rs:1655` (`AddonsPageApp::new`)
    - `crates/rw-app/src/pixel_test.rs:188`

### 9.2 Sync `vm.setLocale` on Boot & Reload + `<html lang dir>` (`41250b9b` P1-3)
- **`crates/rw-i18n/src/lib.rs`**:
  - Add `pub fn sync_document_lang_dir(locale: Locale)` (`wasm32`): sets `document.documentElement().set_attribute("lang", locale.code())` and `set_attribute("dir", if locale.is_rtl() { "rtl" } else { "ltr" })`. Call from both `init_locale` and `set_locale`.
  - Add `pub fn vm_locale_messages_json(locale: Locale) -> String` (serializing the current locale's message map — or extension/block messages — as JSON object so VM extensions/blocks receive real localized strings instead of `{}`).
- **`crates/rw-app/src/lib.rs:100-115`**: On boot (after `init_locale`), dispatch `Command::Raw { method: "tw.setLocale", args_json: format!("[{:?},{}]", locale.code(), vm_locale_messages_json(locale)) }` so `vm.setLocale` is synced on boot and page reload!
- **`crates/rw-gui/src/menu_bar/settings.rs`**: When user picks a language, pass `[locale.code(), vm_locale_messages_json(locale)]` to `tw.setLocale` and call `sync_document_title`.
- **`web/host.js:410, 478`**:
  ```js
  'tw.setLocale': (locale, messages = {}) => {
      document.documentElement.lang = locale;
      document.documentElement.dir = /^(ar|fa|he|ckb|ug|ur)(-|$)/i.test(locale) ? 'rtl' : 'ltr';
      return vm.setLocale(locale, messages || {});
  },
  ```
  and mirror in `rawObjects['tw.setLocale']`.

### 9.3 Regional Fallbacks, `icu.rs` Fixes & `t_args` `{APP_NAME}`
- **`crates/rw-i18n/src/table.rs:141-147` (and `data.rs`)**:
  - Add regional fallback chain before falling back to `Locale::En`:
    - `ZhTw -> ZhCn`
    - `JaHira -> Ja`
    - `Nn -> Nb`
    - `PtBr -> Pt`
    - `Es419 -> Es`
- **`crates/rw-i18n/src/icu.rs`**:
  - `L38, L85, L119`: Only start an ICU single-quote escape for `'#` when `plural.is_some()` (otherwise `'#` is literal text).
  - `L39, L86, L120`: Handle doubled `''` inside quoted literals as a single literal `'` and treat unclosed trailing quotes gracefully instead of returning `None`!
  - `L338`: Split `sr` and `hr` out of `Rules::Slavic` into `Rules::SerboCroatian` (returns `"other"` instead of `"many"`).
  - `L480` (`he`): Fix `many` rule to `n > 10 && n % 10 == 0` (was missing `n > 10`).
  - `L494` (`fil`): Fix CLDR Filipino rule (`i == 1 || i == 2 || i == 3 || (i % 10 != 4 && i % 10 != 6 && i % 10 != 9)`).
- **`crates/rw-i18n/src/lib.rs:179-182, 215-218`**:
  - In `t_args()` and `addon_msg_args()`: if `args` does not already contain `"APP_NAME"`, automatically append `("APP_NAME", "TurboWarp")` before ICU formatting.

### 9.4 Live `prefers-color-scheme` / `prefers-contrast` (`SystemPreferenceListener`)
- **`crates/rw-app/src/lib.rs:77-140` (`RustWarpApp`) & `L1646-1681` (`AddonsPageApp`)**:
  - Add `system_pref_listener: Option<rw_theme::SystemPreferenceListener>` and `pending_system_prefs: Rc<Cell<Option<rw_theme::Preferences>>>` fields to both `RustWarpApp` and `AddonsPageApp`.
  - On `wasm32` (and when `!url_config.embedded`): construct `SystemPreferenceListener::new(...)` whose callback writes updated `Preferences` into `pending_system_prefs` and calls `ctx.request_repaint()`.
  - At the top of `eframe::App::ui`, if `let Some(prefs) = self.pending_system_prefs.take()`, re-resolve `self.theme` from `prefs` (respecting `Gui::System` / `Accent` / `Blocks` stored in `tw:theme`).

### 9.5 Embed & Web Hygiene (`41250b9b` P1-1, P2-1, P2-2, P2-3 & `/editor.html`, `/fullscreen.html`)
- **Pre-paint Dark Background Script + `notranslate` (`web/index.html`)** (`41250b9b` P2-1 & P2-3):
  - Add `<meta name="google" value="notranslate">` in `<head>`.
  - Add tiny synchronous inline `<script>` in `<head>` (after `<meta>`, before `<body>`):
    ```html
    <script>
    (function(){try{
      if (location.pathname.endsWith('/embed.html') || /[?&]embed(?:=|&|$)/.test(location.search)) return;
      var raw = localStorage.getItem('tw:theme');
      var gui = raw ? JSON.parse(raw).gui : null;
      var dark = gui === 'dark' || ((!gui || gui === 'system') && matchMedia('(prefers-color-scheme: dark)').matches);
      if (dark) document.documentElement.style.background = '#111111';
    }catch(e){}})();
    </script>
    ```
    And in `web/style.css:1-8`, keep `body { background: inherit; }` (or set `document.documentElement.dataset.theme = 'dark'` with `html[data-theme="dark"], html[data-theme="dark"] body { background: #111111; }`) so there is ZERO `#e5f0ff` flash on Dark Mode or `addons.html`!
- **Disable Text Selection on Canvases (`web/style.css:21-24`)** (`41250b9b` P2-2):
  - Add `user-select: none; -webkit-user-select: none;` to `#stage-canvas, #rustwarp-canvas`.
- **Entrypoints & `/favicon.ico` (`web/webpack.config.cjs:29-35`)** (`41250b9b` P2-3 & `w3-shell-modes-geometry`):
  - Add `new HtmlWebpackPlugin({template: 'index.html', filename: 'editor.html'})` and `new HtmlWebpackPlugin({template: 'index.html', filename: 'fullscreen.html'})`.
  - Copy `reference/scratch-gui/static/favicon.ico` to `web/favicon.ico` (or `assets/favicon.ico`) and emit `/favicon.ico` into `web/dist/favicon.ico` via a zero-dependency inline webpack plugin in `web/webpack.config.cjs` (using `compiler.hooks.thisCompilation` -> `compilation.emitAsset('favicon.ico', new RawSource(fs.readFileSync(...)))`) AND add `<link rel="icon" href="favicon.ico">` fallback in `web/index.html`.
  - In `crates/rw-app/src/url_params.rs`: recognize `/editor.html` -> `player_only = false`, `/fullscreen.html` -> `player_only = true, fullscreen = true` (matching TurboWarp routes!).

---

## Section 10: Menu Bar Parity (`eff64db5`), `?fps=`/`?clones=` Guards, & `?embed` Fullscreen Fixes

### 10.1 Menu Bar Parity (`crates/rw-gui/src/menu_bar.rs`, `menu_bar/dropdown.rs`, `rw-theme`, `rw-addons`)
1. **`<= 1124px` Icon-Only Collapse (`menu_bar.rs:241-245`, `crates/rw-addons/src/theme.rs:80-90`)**:
   - Match `reference/scratch-gui/src/components/menu-bar/menu-bar.css:222`: when `bar_rect.width() <= 1124.0`, collapse menu bar labels (`show_labels = false`) unless the `custom-menu-bar` addon explicitly overrides icon-only mode.
2. **Language Submenu Scrollbar + Drag Thumb (`menu_bar/dropdown.rs:255-315`)**:
   - When `layout.scrollable`, reserve a `10.0` px right-hand (left-hand in RTL) scrollbar track inside the popup rect.
   - Paint rounded thumb (`4px` radius, `theme.ui_black_transparent` / hover highlight) proportional to `visible_h / content_h`.
   - Handle pointer press/drag on thumb and click on track to update `scroll_y`; intercept clicks inside track rect so they do NOT trigger menu item selection or close the submenu.
3. **Language Submenu Checkmark Alignment (`menu_bar/dropdown.rs:403, 420`)**:
   - Change checkmark `y` from `item.top() + 9.0` to `center_y - 6.0` (matching `MenuStyle::Themed`).
4. **Submenu `.fade_in(false)` (`menu_bar/dropdown.rs:228-232`)**:
   - Chain `.fade_in(false)` on `egui::Area::new(id)` for both primary dropdowns and nested submenus (eliminates 1-frame translucent flash on open).
5. **RTL Project Title `.right_aligned(rtl)` on Focus (`menu_bar.rs:950-985`)**:
   - Pass `.right_aligned(rtl)` to `TextInput::unframed(...)` so the active cursor and text remain right-aligned in RTL locales.
6. **Project Title `Escape` Keeps Focus & Text (`menu_bar.rs:975-1000`)**:
   - Before/around `TextInput` handling: when title input is focused and `Escape` is pressed, consume the `Escape` key (or immediately `resp.request_focus()`), skip the `lost_focus()` commit branch, and keep the current draft text unchanged (matching TurboWarp's HTML `<input>` behavior).
7. **Project Title Italic Placeholder, `33px` Height, & UTF-16 `100`-Unit Limit**:
   - **`crates/rw-theme/src/text.rs:33-92` & `crates/rw-theme/src/text/web.rs:14-31, 63, 118`**:
     - Add `pub italic: bool` (default `false`) and `pub fn italic(mut self) -> Self` to `TextStyle`.
     - Include `italic` in `RunKey` (`Hash`/`Eq`) and `last_font` cache check.
     - In `canvas_font()` (`text/web.rs:118`), prefix `"italic "` when `style.italic` is true.
   - **`crates/rw-gui/src/menu_bar.rs:899-902`**: Change `input_rect` vertical offset/height to `y = item_rect.top() + 7.5`, `height = 33.0` (matches `project-title-input.css:15` `height: 33px`).
   - **`crates/rw-gui/src/menu_bar.rs:955`**: Paint empty placeholder (`gui.menuBar.projectTitlePlaceholder`) using `TextStyle::gui(TITLE_FONT_SIZE).italic()`.
   - **`crates/rw-gui/src/menu_bar.rs:983, 992`**: Truncate `state.project_title` to **100 UTF-16 code units** (matching HTML `<input maxlength="100">`):
     ```rust
     fn truncate_utf16(s: &str, max_units: usize) -> &str {
         let mut units = 0;
         for (idx, ch) in s.char_indices() {
             let u = ch.len_utf16();
             if units + u > max_units {
                 return &s[..idx];
             }
             units += u;
         }
         s
     }
     ```
8. **Dark Mode `theme.ui_black_transparent` Instead of Hardcoded `BLACK_15`**:
   - Replace hardcoded `BLACK_15` (`rgba(0,0,0,0.15)`) with `theme.ui_black_transparent` in `menu_bar.rs:45, 331, 928, 1017` and `dropdown.rs:31, 251, 281`.
   - Use `theme.input_background` for the focused project title input fill (`menu_bar.rs:908`).

### 10.2 `?fps=` / `?clones=` Empty & `Infinity` Guards (`web/host.js:303-317`)
- **`web/host.js:303-317`**:
  - Guard `?fps=`:
    ```js
    if (params.has('fps')) {
        const rawFps = params.get('fps');
        const fps = Number(rawFps);
        if (rawFps !== null && rawFps.trim() !== '' && Number.isFinite(fps) && fps >= 0) {
            vm.setFramerate(fps);
        } else {
            emit('error', {message: `Invalid fps parameter: ${rawFps}`, operation: 'urlParam'});
        }
    }
    ```
  - Guard `?clones=`:
    - Accept `'Infinity'` (case-insensitive) -> `Infinity`; otherwise require `rawClones.trim() !== '' && Number.isFinite(n) && n >= 0` (reject empty string `""` which previously became `Number("") === 0`!).
  - Guard `?size=` / `?stage_size=`: reject NaN / non-positive dimensions cleanly.

### 10.3 `?embed` Forced Light, Fullscreen Desync, Synchronous Gesture, & `!document.fullscreenEnabled` (`41250b9b` P1-1)
- **Forced Light Theme in Embed (`crates/rw-app/src/lib.rs:101-106`)**:
  - When `url_config.embedded`, force `Theme::default()` (Light, red accent) ignoring `localStorage['tw:theme']` and `prefers-color-scheme` (matching `reference/scratch-gui/src/playground/embed.jsx:66`).
- **Synchronous `requestFullscreen()` Gesture (`web/host.js:481-484`)**:
  - Add `'tw.setWindowFullscreen'` to the `immediate` Set so `document.documentElement.requestFullscreen()` runs synchronously inside the user click gesture!
- **Browser `fullscreenchange` Desync Fix (`web/host.js:412-420`)**:
  - Register `document.addEventListener('fullscreenchange', () => emit('windowFullscreenChanged', { fullscreen: Boolean(document.fullscreenElement) }));` (plus `webkitfullscreenchange`).
  - In `crates/rw-core/src/lib.rs`: add `Event::WindowFullscreenChanged { fullscreen: bool }`. In `AppState::apply`: set `self.fullscreen = fullscreen;` (and in `crates/rw-app/src/lib.rs:524`, update `self.last_embedded_fullscreen = fullscreen` so it doesn't re-trigger `tw.setWindowFullscreen` in a loop!).
- **Hide Fullscreen Button When `!document.fullscreenEnabled` (`crates/rw-gui/src/stage_header.rs:239-252`)**:
  - Add helper `fn is_fullscreen_enabled() -> bool` (`#[cfg(target_arch = "wasm32")]`: reads `web_sys::window().and_then(|w| w.document()).map(|d| d.fullscreen_enabled()).unwrap_or(true)`; native returns `true`).
  - In `show_overlay_buttons` (`stage_header.rs:239-265`):
    - If `layout.embedded && !is_fullscreen_enabled()`: do NOT render the fullscreen button (`fsBtnCount: 0` in iframes without `allowfullscreen`), and position `?settings-button` at `fs_x` (the outer edge) instead of shifted inward!

### 10.4 Optional P2: Live Runtime Options URL Sync (`ee9f2409` P2)
- **Reference**: `reference/scratch-gui/src/lib/tw-state-manager-hoc.jsx:401-481`.
- Optional low-risk enhancement in `web/host.js` (skipped when `isEmbedded` or `?pixeltest`): when `setFramerate`, `setRuntimeOptions`, `setCompilerOptions`, or `setStageSize` change values away from defaults (or back to defaults), update `window.history.replaceState(null, '', nextUrl)` for `fps`, `clones`, `offscreen`, `limitless`, `stuck`, `nocompile`, `size`, `turbo`, `hqpen`, `interpolate`.

### 10.5 Additional Resilience & URL Parity Fixes (`08652ba9` & `3c677782`)

1. **P1 — `?size=` Clamping & Separator Parity (`web/host.js:296-303`)**:
   - Reference: `reference/scratch-gui/src/lib/tw-stage-size.js` / `custom-stage-size.js:14, 25-26`.
   - Change regex from `/^(\d+)x(\d+)$/i` to `/^(\d+)[^\d]+(\d+)$/` so `?size=640,360` and `?size=640x360` both parse cleanly.
   - Clamp width and height to `1..=4096` (or `0..=4096`, `Math.max(1, Math.min(4096, Number(...)))`) so extreme values like `?size=99999x99999` cannot break stage/canvas layout or exceed GPU limits:
     ```js
     if (urlParams.has('size')) {
         const match = /^(\d+)[^\d]+(\d+)$/.exec((urlParams.get('size') || '').trim());
         if (match) {
             const w = Math.max(1, Math.min(4096, Number(match[1])));
             const h = Math.max(1, Math.min(4096, Number(match[2])));
             if (Number.isFinite(w) && Number.isFinite(h)) vm.setStageSize(w, h);
         }
     }
     ```
2. **P1 — `?fullscreen` / `/fullscreen` Boots as Player Mode (`warpTimer: false`) (`web/host.js:276-290`)**:
   - Include fullscreen routes/params in `isPlayerOnly`:
     ```js
     const isFullscreenRoute =
         pathLower.endsWith('/fullscreen') || pathLower.endsWith('/fullscreen.html') ||
         hashLower === 'fullscreen' || hashLower.startsWith('fullscreen/') || hashLower.endsWith('/fullscreen') ||
         truthyParam('fullscreen');
     const isPlayerOnly = !isPixelTest && (
         isEmbedded ||
         isFullscreenRoute ||
         pathLower.endsWith('/player') || pathLower.endsWith('/player.html') ||
         hashLower === 'player' || hashLower.startsWith('player/') || hashLower.endsWith('/player') ||
         truthyParam('player')
     );
     ```
   - Because `L290` sets `vm.setCompilerOptions({enabled: true, warpTimer: !isPlayerOnly})` and `L313` overrides to `true` if `?stuck` / `?warp_timer` is present, `?fullscreen` and `/fullscreen.html` now boot with `warpTimer: false` (unless `?stuck` is set), and transitioning to "See inside" enables `warpTimer: true` per Section 3.6.
3. **P1 — Offline Asset Library Fetch Failures Emit User-Visible Warning Alert (`web/host.js:177-186` + `crates/rw-core/src/lib.rs`)**:
   - Currently `enqueue()` (`web/host.js:183-186`) routes failed library fetches (`addSprite`, `addCostumeFromLibrary`, `addSound`) to `reportError(error, name)`, which emitted `Event::Error` that `AppState::apply` silently dropped!
   - Ensure `reportError(error, operation)` always emits `{ message, operation }` AND `AppState::apply` (`crates/rw-core/src/lib.rs`, Section 2.1) maps non-project-load failures (including `addSprite`, `addCostumeFromLibrary`, `addSound`, `addBackdrop`) into a visible dismissible warning alert (`Alert::warn(...)`) so offline library fetch failures visibly inform the user instead of failing silently!
4. **P1 — Defensive JS Guards (`web/host.js:696-701` & `web/assets.js:14-26, 170-182`)**:
   - **`web/host.js:696-701` (`setStageRect`)**: Wrap `JSON.parse(json)` in `try { ... } catch (error) { reportError(error, 'setStageRect'); return; }` so malformed payloads never throw uncaught exceptions across the WASM boundary.
   - **`web/assets.js:14-26` (`getThumbCanvas`)**: Guard `if (!sharedThumbCtx) throw new Error('2D canvas context unavailable');` (in addition to `{willReadFrequently: true}`).
   - **`web/assets.js:170-182` (`imageData`)**:
     - Guard null 2D context: `const context = canvas.getContext('2d', {willReadFrequently: true}); if (!context) throw new Error('2D canvas context unavailable');`.
     - Guard 0×0 dimensions before `getImageData` (prevents DOM `IndexSizeError`):
       `if (!canvas.width || !canvas.height) throw new Error('Empty image dimensions');` (also guard `bitmap.width <= 0 || bitmap.height <= 0` in the non-string branch at `L171-173`).
5. **P2 — Full CSS Named / Browser-Parsed Colors for `?fullscreen-background=` (`crates/rw-app/src/url_params.rs:198-220`)**:
   - Extend `parse_css_color` (`url_params.rs:198-220`) beyond the 19 hardcoded keywords to support all 148 standard CSS Color Level 4 named colors (including `cornflowerblue` -> `[100, 149, 237, 255]`, `rebeccapurple`, etc.) AND on `wasm32` fall back to browser CSS color parsing (e.g., via a detached element's `style.color` / `getComputedStyle` or 2D canvas `fillStyle` normalization) so any valid CSS color syntax (e.g. `hsl(...)`, `oklch(...)`, named colors) works identically to TurboWarp.

---

## Section 11: Ownership, Implementation Order & Verification Checklist

### Cross-Boundary Summary (per `docs/ownership.md`)
| Crate / Path | Key Changes |
|---|---|
| `crates/rw-core` | Additive `Event` variants (`SecurityManagerPrompt`, `SecurityManagerClose`, `ProjectLoadError`, `ExtensionLoadError`, `CompileError`, `ClearCompileErrors`, `ProjectLoadStart`, `ProjectLoadEnd`, `AssetProgress`, `FileSystemAccessChanged`, `ProjectSaved`, `CloudVariablesChanged.available`, `WindowFullscreenChanged`), `AppState` fields (`compile_errors`, `fs_access_available`, `fs_handle_name`, `can_use_cloud_variables`, `is_default_title`), `ModalKind::{SecurityManager, Username}`, `SecurityManagerState`, `UsernameModalState`, `RestorePointsState.loaded_thumb_uris`. |
| `crates/rw-theme` | `TextStyle.italic` + `text/web.rs` `"italic "` font string + `RunKey`/`last_font` update. |
| `crates/rw-i18n` | `detect.rs` URL-first order, `init_locale` (no `tw:language` write), `sync_document_lang_dir`, `vm_locale_messages_json`, regional fallbacks in `table.rs`/`data.rs`, `icu.rs` quote & plural rules (`he`/`fil`/`sr`/`hr`), `t_args` `{APP_NAME}`. |
| `crates/rw-gui` | New `modals/security_manager.rs`; updates to `modals/{mod,frame,settings,prompt,custom_extension,dialogs,data,library}.rs`, `menu_bar.rs`, `menu_bar/{dropdown,file_load,settings}.rs`, `stage_header.rs`. |
| `crates/rw-addons` | `theme.rs` `<= 1124px` icon-only breakpoint alignment. |
| `crates/rw-app` | `web_options()` `max_texture_dimension_2d` clamp, `restart_ui`/`restart_addons` `WebRunner` cell, `SystemPreferenceListener`, `init_locale` + boot `tw.setLocale`, `sync_document_title`, forced light in embed, player footer + scroll + URL sync, `/editor.html` & `/fullscreen.html` in `url_params.rs`. |
| `web/` | New `security-manager.js`, `cloud-provider.js`, `favicon.ico`; updates to `host.js`, `events.js`, `fast-sb3.js`, `restore-points.js`, `editor-actions.js`, `video-provider.js`, `asset-actions.js`, `assets.js`, `stage.js`, `main.js`, `index.html`, `style.css`, `webpack.config.cjs`. |

### Recommended Implementation Order
1. **`rw-core` + `rw-theme` + `rw-i18n`**: additive events/state/modals, `TextStyle::italic`, locale detection/fallbacks/`icu.rs`/`<html lang dir>`.
2. **`web/` core runtime modules**: `security-manager.js`, `cloud-provider.js`, `fast-sb3.js`, `restore-points.js`, `editor-actions.js`, `video-provider.js`, `asset-actions.js`, `assets.js`, `events.js`, `stage.js`, `host.js`, `main.js`, `index.html`, `style.css`, `webpack.config.cjs`.
3. **`rw-gui` + `rw-addons` + `rw-app`**: `security_manager.rs`, `dialogs.rs` (`Username`, `Confirm` Enter, `RestorePoints` `forget_image`/`Intl`/Escape, `InvalidProject`), `settings.rs`, `frame.rs`, `prompt.rs`, `custom_extension.rs`, `data.rs`, `library.rs`, `menu_bar.rs`, `dropdown.rs`, `file_load.rs`, `stage_header.rs`, `rw-app/src/{lib,url_params}.rs`.
4. **Build & Verify**:
   - `cargo build`
   - `cargo build --target wasm32-unknown-unknown -p rw-app --lib`
   - `cargo clippy --workspace --all-targets`
   - `cargo test --workspace`
   - Rebuild web bundle (`npm run build` in `web/`) and run `node .../scratch/w3-verify-suite/verify_batches.mjs --suite=batch9`!
