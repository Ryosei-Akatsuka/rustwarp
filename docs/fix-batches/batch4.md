# RustWarp Wave 3 — Batch 4 Architectural Spec & Parity Blueprint
**Addons:** `folders`, `drag-drop`, `reorder-custom-inputs`  
**Target Verification:** `verify_batches.mjs --suite=batch4` (100% PASS) + full TurboWarp parity (native + wasm32)

---

## 0. Verification Contract (`verify_batches.mjs --suite=batch4`)

### Check 1: `b4_folders_addon` (`verify_batches.mjs:1793-1973`)
1. Boots editor with `tw:addons = { folders: { enabled: true } }`.
2. Renames via `window.vm`:
   - Sprite1 → `"Hero//Cat"`, duplicates & renames → `"Hero//Dog"`, reselects `"Hero//Cat"`.
   - Costume 0 → `"Poses//Walk"`, duplicates & renames → `"Poses//Jump"`.
   - Sound 0 → `"SFX//Meow"`.
3. **Sprites pane assertions:**
   - Painted `fillTexts` contains `"Hero"` (or `"Hero ("*`), NEVER `"Hero//"`.
   - Click `(826, 616)` (Tile 0 in `list_rect`: `x=799..869.4`, `y=572..636`) toggles expand/collapse → `diffRegion({x:790, y:560, w:410, h:155}) >= 250 px`, and `"Cat"` or `"Dog"` appears in painted text.
   - Click `(826, 616)` again toggles back → `diffRegion >= 250 px`.
   - Right-click `(826, 616)` opens context menu containing text matching `/folder/i` (`"rename folder"`, `"remove folder"`).
4. **Costumes tab assertions:** click `(125, 72)` → painted `fillTexts` contains `"Poses"`, NEVER `"Poses//"`.
5. **Sounds tab assertions:** click `(205, 72)` → painted `fillTexts` contains `"SFX"`, NEVER `"SFX//"`.
6. Zero `pageErrors`.

### Check 2: `b4_drag_drop_and_reorder_inputs` (`verify_batches.mjs:1979-2177`)
1. Boots editor with `tw:addons = { 'drag-drop': { enabled: true }, 'reorder-custom-inputs': { enabled: true } }`.
2. Opens My Blocks (`30, 483`) → clicks Make a Block (`145, 150`).
3. Clicks Card 0 (`425, 390`), types `"firstArg"`; clicks Card 1 (`640, 390`), types `"secondBool"`. Part 2 (`"secondBool"`) is now focused.
4. Locates `focusedPill` (white box inside rightmost 55% of pink `#FF6680` preview block) and scans:
   - `aboveLeftZone = { x: pillCx - 54, y: pill.top - 40, w: 38, h: 32 }` (i.e. `x ∈ [pillCx - 54, pillCx - 16]`, `y ∈ [pill.top - 40, pill.top - 8]`) for `>= 14` non-`ui_primary` (`|r-233|+|g-241|+|b-252| > 45`) pixels.
5. Clicks the center of the detected `<` arrow bbox → requires `diffRegion({x:300, y:120, w:680, h:160}) >= 80 px`.
6. Clicks OK (`920, 528`) → inspects `vm.editingTarget.blocks._blocks`:
   - `procedures_prototype.mutation.proccode` contains `%b` BEFORE `%s` (`proccode.indexOf('%b') < proccode.indexOf('%s')`).
7. Zero `pageErrors`.

---

## 1. `folders` Addon Blueprint

### Current Gaps Identified
- `crates/rw-addons/src/folders.rs:1-71`: Only defines `split_name`, `rename_into_folder`, and `SettingsStore::asset_rows` (using a global `HashMap`, not contiguous runs). **Zero callers in the entire workspace.**
- Missing: Java `String.hashCode` + `mulberry32` deterministic HSLA tint color (`hsla(hue, 100%, 85%, 0.5)` and raised `hsla(hue, 100%, 77%, 1.0)`), `folder.svg` asset, 2×2 collage thumbnail preview on collapsed folder tiles, per-pane open/closed state + auto-open on selection change, click-to-toggle, folder-only vs item context menus + Create/Rename folder prompt modals, `abstractReorder` drag-and-drop across/into/out of folders, `move-to-top-bottom` display-index routing, `search-sprites` folder filtering, backpack folder drop confirm, and VM hooks (`currentSpriteFolder`/`currentAssetFolder` + `fixOrderOfItemsInFolders`).

### File-by-File Implementation Spec

#### 1.1 Asset: `crates/rw-addons/assets/icons/folder.svg` (NEW)
- Copy verbatim from `reference/scratch-gui/src/addons/addons/folders/folder.svg`:
  ```xml
  <svg xmlns="http://www.w3.org/2000/svg" height="24" width="24"><path d="M0 0h24v24H0z" fill="none"/><path d="M10 4H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z"/></svg>
  ```

#### 1.2 Core Logic: `crates/rw-addons/src/folders.rs` (EXPAND)
Preserve existing `split_name`, `rename_into_folder`, `AssetRow`, `SettingsStore::asset_rows` for backward compatibility, and add:

1. **Name & validation helpers** (matching `reference/.../folders/userscript.js:1-50`):
   - `pub fn is_valid_folder_name(name: &str) -> bool`: `!name.contains(DIVIDER) && !name.ends_with('/')` (note: `""` is valid — means remove folder).
   - `pub fn ensure_not_reserved(name: &str) -> String`: `""` → `"2"`; `RESERVED.contains(&name)` → `format!("{name}2")`; else `name.to_owned()`.
   - `pub fn set_folder_of_name(name: &str, folder: Option<&str>) -> String`: strips existing folder via `split_name(name).1`; if `folder.filter(|f| !f.is_empty())` returns `format!("{f}//{base}")`, else `base.to_owned()`.
   - `pub fn set_folder_of_sprite_name(name: &str, folder: Option<&str>) -> String`: `ensure_not_reserved(&set_folder_of_name(name, folder))`.
2. **Deterministic folder tint color** (exact port of `userscript.js:160-207`):
   - `hash_code(s: &str) -> i32`: iterate `s.encode_utf16()`, `hash = hash.wrapping_mul(31).wrapping_add(unit as i32)`.
   - `mulberry32_next(a: &mut u32) -> f64`:
     ```rust
     *a = a.wrapping_add(0x6d2b_79f5);
     let mut t = *a;
     t = (t ^ (t >> 15)).wrapping_mul(t | 1);
     t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
     f64::from(t ^ (t >> 14)) / 4294967296.0
     ```
   - `folder_hue(folder_name: &str) -> f32`: seed `hash_code(folder_name) as u32`, discard 4 calls to `mulberry32_next`, return `(5th_call * 360.0) as f32`.
   - `pub fn folder_color(folder_name: &str) -> egui::Color32`: exact `hsla(hue, 100%, 85%, 0.5)` converted to unmultiplied RGBA (`a = 128`).
   - `pub fn folder_raised_color(folder_name: &str) -> egui::Color32`: exact `hsla(hue, 100%, 77%, 1.0)` (`a = 255`).
   - `pub fn folder_icon() -> egui::ImageSource<'static>`: `ImageSource::Bytes { uri: "bytes://addon-folders/folder.svg".into(), bytes: Bytes::Static(include_bytes!("../assets/icons/folder.svg")) }`.
3. **Contiguous Display Model** (exact port of `processItems`, `userscript.js:451-575`):
   ```rust
   #[derive(Clone, Debug, PartialEq, Eq)]
   pub enum DisplayItem {
       Folder {
           name: String,
           occurrence: usize,
           open: bool,
           /// Real 0-based indices into the underlying sprites/costumes/sounds slice.
           members: Vec<usize>,
       },
       Item {
           real_index: usize,
           label: String,
           in_folder: Option<String>,
       },
   }
   ```
   - `SettingsStore::folder_display_items<'a>(&self, names: &[&'a str], open_folders: &HashSet<String>) -> Vec<DisplayItem>`:
     - When `!self.enabled("folders")`: emits flat `DisplayItem::Item { real_index: i, label: name.to_owned(), in_folder: None }`.
     - When enabled: groups **contiguous runs** sharing the same `split_name(name).0 == Some(folder)` (tracking `occurrence` per folder name), pushes `DisplayItem::Folder { name, occurrence, open, members }`, and if `open`, immediately pushes each member as `DisplayItem::Item { real_index, label, in_folder: Some(folder) }`.
   - `pub fn all_folder_names(display: &[DisplayItem]) -> Vec<String>`: unique folder names in order of appearance (`userscript.js:672-687`).
4. **Abstract Drag-and-Drop Reorder Planner** (exact port of `abstractReorder`, `userscript.js:1025-1144`):
   ```rust
   #[derive(Clone, Debug, PartialEq, Eq)]
   pub struct ReorderPlan {
       /// Real 0-based indices being moved (1 item, or all members of a dragged folder).
       pub moving_indices: Vec<usize>,
       /// 0-based insertion index into the array AFTER removing `moving_indices`.
       pub insert_index: usize,
       /// Target folder for non-folder items (`None` = root). Ignored if `!update_folder`.
       pub new_folder: Option<String>,
       /// True only when a non-folder item moved into/out of/between folders.
       pub update_folder: bool,
   }
   ```
   - `pub fn plan_reorder(display: &[DisplayItem], total_real: usize, from_display: usize, to_display: usize) -> Option<ReorderPlan>`:
     - Clamp `from_display`, `to_display` to `0..display.len()`. Return `None` if `from == to`.
     - `is_folder = matches!(display[from], DisplayItem::Folder { .. })`.
     - `moving_indices`: `members` if folder, else `vec![real_index]`.
     - Reject if `display[to]` is `Item { real_index, .. }` and `moving_indices.contains(&real_index)` (dragging folder into own member).
     - Compute `remaining: Vec<usize> = (0..total_real).filter(|i| !moving_indices.contains(i)).collect()`.
     - Position & `new_folder` rules (exact mirror of `userscript.js:1065-1114`):
       - `to == 0`: `insert_index = 0`, `new_folder = None`.
       - `to == display.len() - 1`: `insert_index = remaining.len()`, `new_folder = None`.
       - `display[to]` is `Item { real_index, in_folder, .. }`:
         - `new_folder = in_folder.clone()`.
         - `pos = remaining.iter().position(|&r| r == *real_index)?`.
         - `insert_index = if to > from { pos + 1 } else { pos }`.
       - `display[to]` is `Folder { name, open, members, .. }`:
         - If `to < from`: anchor = `members[0]`, `offset = 0`, `new_folder = None`.
         - Else if `*open`: anchor = `members[0]`, `offset = 0`, `new_folder = Some(name.clone())`.
         - Else (closed folder): anchor = `*members.last()?`, `offset = 1`, `new_folder = None`.
         - Look up `anchor` in `remaining`; if found → `pos + offset`; else edge case (`userscript.js:1104-1113`: dragging first member onto its own folder tile) → `anchor + offset`.
     - Reject if `is_folder && new_folder.is_some()` (cannot nest folders, `userscript.js:1119-1122`).
     - `update_folder = !is_folder && orig_in_folder != new_folder`.
     - Return `Some(ReorderPlan { moving_indices, insert_index, new_folder, update_folder })`.
5. **Unit tests in `folders.rs`**:
   - Exact hue parity test for `"Hero"`, `"Poses"`, `"SFX"` vs JS `hashCode`/`mulberry32`.
   - `plan_reorder` tests: item into open folder, item before closed folder, item after closed folder, first item onto own folder tile (unwraps), folder moved before/after item, folder-into-folder rejected, folder-into-self rejected.

#### 1.3 Tile Rendering: `crates/rw-gui/src/target_pane/selector_item.rs` (LINES 14-164)
1. Extend `ItemOptions<'a>` (`selector_item.rs:14-23`):
   ```rust
   pub struct ItemOptions<'a> {
       pub name: &'a str,
       pub details: Option<&'a str>,
       pub number: Option<usize>,
       pub selected: bool,
       pub show_delete: bool,
       pub thumbnail: Option<ImageSource<'static>>,
       pub placeholder: Option<ImageSource<'static>>,
       /// Folder / member tile background tint (`hsla(hue, 100%, 85%, 0.5)`).
       pub background_tint: Option<Color32>,
       /// Optional 2x2 collage thumbnails for collapsed folder tiles (up to 4 items).
       pub collage: Option<[Option<ImageSource<'static>>; 4]>,
   }
   ```
   (Update existing callers in `sprite_list.rs:101`, `asset_list.rs:286`, `backpack.rs:414` with `background_tint: None, collage: None`.)
2. Background paint (`selector_item.rs:66-76`):
   - Paint base `fill` (`theme.ui_white` if `selected || hovered`, else `TRANSPARENT`), then if `let Some(tint) = options.background_tint`, paint `painter.rect_filled(rect, 8.0, tint)` — matching CSS `.sa-folders-color-N { background-color: hsla(hue, 100%, 85%, 0.5) !important; }` (in light and dark mode alike, pastel tint sits cleanly over the container; when `selected`, the bottom `.sprite-info` bar at lines 111-126 still paints `theme.looks_secondary` on top, matching TurboWarp).
3. 2×2 Collage rendering (`selector_item.rs:88-108`):
   - If `let Some(collage) = &options.collage`:
     - Compute centered square `s = image_rect.width().min(image_rect.height())`, `grid = Rect::from_center_size(image_area.center(), Vec2::splat(s))`, half `h = s * 0.5`.
     - Quadrant offsets: `[(0.0, 0.0), (h, 0.0), (0.0, h), (h, h)]`.
     - For each `(slot, (dx, dy))` in `collage.iter().zip(offsets)`:
       - `quad = Rect::from_min_size(grid.min + Vec2::new(dx, dy), Vec2::splat(h))`.
       - If `Some(src) = slot`: `widgets::paint_image_contained_in(painter, quad, src.clone())`.
   - Else fall through to existing `thumbnail` / `placeholder` / gray placeholder box.
4. RTL & Dark Mode:
   - Existing `rtl` handling for `number` badge (lines 164-174) and delete button (lines 178-207) already works.
   - `folder.svg` uses black path fill; on `hsla(hue, 100%, 85%, 0.5)` over light `#f9f9f9` or dark `#1e1e1e`, contrast is high and identical to upstream `<img src="folder.svg">`.

#### 1.4 Context Menu Extensions: `crates/rw-gui/src/target_pane/widgets.rs` (LINES 444-575)
1. Currently `ContextMenuItem` only stores `command: Command` and `show_context_menu` sends it directly.
2. Add optional local action tag so folder actions (which open `PromptRequest` modals or run multi-item JS host calls) work cleanly alongside existing `Command` items:
   ```rust
   #[derive(Clone)]
   pub struct ContextMenuItem {
       pub label: String,
       pub dangerous: bool,
       pub bordered: bool,
       pub command: Command,
       /// If `Some`, `show_context_menu` returns this tag without sending `command`.
       pub local_action: Option<String>,
   }
   ```
   - Or introduce `pub enum MenuResult { Command(Command), Local(String) }` returned by `show_context_menu_ext(...)`, while keeping `show_context_menu(...) -> Option<Command>` as a wrapper for backward compatibility.
3. Enforce upstream `style.css:1-5` (`.sa-folders-contextmenu-item { max-width: 250px; overflow: hidden; text-overflow: ellipsis; }`):
   - Cap `width` at `(text_width + 24.0).clamp(130.0, 250.0)` and paint menu labels with `text::layout(..., Overflow::Ellipsis(width - 24.0))` (respecting RTL alignment: `Align2::RIGHT_CENTER` at `rect.right() - 12.0` when `rw_i18n::is_rtl()`!).

#### 1.5 Shared Folder State & Actions Helper: `crates/rw-gui/src/target_pane/folders_ui.rs` (NEW internal module in `rw-gui`)
To avoid duplicating folder state/prompt/menu logic across `sprite_list.rs` and `asset_list.rs`:
- `FolderPaneState` (stored in `egui` temp memory per pane key `"sprites"` / `("costumes", target_id)` / `("sounds", target_id)`):
  - `project_gen: u64` (clears `open_folders` whenever `state.thumbnail_project_gen` changes on project load!)
  - `open_folders: HashSet<String>`
  - `prev_selected: Option<String>` (sprite ID for sprites; asset name for costumes/sounds — auto-opens the selected item's folder on initial mount OR whenever selection changes, matching `userscript.js:588-650`!)
  - `pending_prompt: Option<PendingFolderPrompt>` where `PendingFolderPrompt` holds `{ request_id: u64, mode: Create { target_kind, item_key } | Rename { target_kind, old_folder: String } }`.
- `sync_current_folder(pane_kind, open_folders, selected_folder)`: invokes `window.rustwarpHost.addons.invoke("setCurrentFolder", ...)` whenever the active open folder changes so newly added sprites/costumes/sounds automatically land inside the open folder (`userscript.js:52-68, 982-1023`).
- `poll_folder_prompt(state: &mut AppState, pane_state: &mut FolderPaneState, rt: &mut dyn Runtime)`:
  - Checks `state.modals.take_prompt_result_matching(req_id)`.
  - Validates with `rw_addons::folders::is_valid_folder_name(&outcome.value)`.
  - If invalid → `state.modals.alert(Alert::warn(rw_i18n::addon_msg_or("folders/name-not-allowed", "Invalid folder name")))`.
  - If valid:
    - `Create`: sends `raw("setItemFolder", [kind, target_id, item_id_or_index, new_folder])` (empty string → `null`), auto-opens `new_folder` if item is currently selected.
    - `Rename`: transfers open state from `old_folder` to `new_folder` (if `new_folder` non-empty), sends `raw("renameFolder", [kind, target_id, old_folder, new_folder])`.
- `open_folder_context_menu(...)` (on a folder tile — ONLY `"rename folder"` and `"remove folder"`, hiding duplicate/export/delete per `style.css:7-9`!):
  - `"rename folder"` (`rw_i18n::addon_msg_or("folders/rename-folder", "rename folder")`) → `local_action: Some("folder:rename:{name}")`
  - `"remove folder"` (`rw_i18n::addon_msg_or("folders/remove-folder", "remove folder")`) → `local_action: Some("folder:remove:{name}")`
- `append_asset_folder_menu_items(items, current_folder, all_folders)` (appended after Delete on non-folder tiles, `userscript.js:834-868`):
  - `"create folder"` (`rw_i18n::addon_msg_or("folders/create-folder", "create folder")`, `bordered: true`) → `local_action: Some("folder:create")`
  - If `current_folder.is_some()`: `"remove from folder"` (`rw_i18n::addon_msg_or("folders/remove-from-folder", "remove from folder")`, `bordered: false`) → `local_action: Some("folder:set:")`
  - For each `f` in `all_folders` where `Some(f.as_str()) != current_folder`:
    - Label: `rw_i18n::addon_msg_args("folders/add-to-folder", &[("folder", f)])` (fallback `format!("add to folder: {f}")`) → `local_action: Some(format!("folder:set:{f}"))`

#### 1.6 Sprite List Integration: `crates/rw-gui/src/target_pane/sprite_list.rs` + `target_pane.rs`
- Change `sprite_list::show` signature (`sprite_list.rs:31-39`) to take `state: &mut AppState` (in `target_pane.rs:81,145`, collect sprite IDs/metadata or split `state.modals` borrow before calling `sprite_list::show`).
- Build `display_items = settings.folder_display_items(&sprite_names, &pane.open_folders)`.
- `search-sprites` filter (`sprite_list.rs:51-53`):
  - When `query` is non-empty, keep `DisplayItem::Item` if `label.to_lowercase().contains(&query)`, keep `DisplayItem::Folder` if `name.to_lowercase().contains(&query)` or `details.to_lowercase().contains(&query)` (exact match to `search-sprites/userscript.js:26-34`).
- Render each visible `DisplayItem`:
  - **`DisplayItem::Folder { name, open, members, .. }`**:
    - `details = Some(if open { addon_msg_or("folders/open-folder", "Opened") } else { addon_msg_or("folders/closed-folder", "Folder") })`.
    - `selected = false`, `show_delete = false`, `number = None`.
    - `background_tint = Some(rw_addons::folders::folder_color(&name))`.
    - If `open`: `thumbnail = Some(rw_addons::folders::folder_icon())`, `collage = None`.
    - If `!open`: `thumbnail = None`, `collage = Some([0..4].map(|k| members.get(k).and_then(|&idx| thumbnails::source(state, &sprites[idx].id, sprites[idx].current_costume))))`.
    - Left click (`clicked() && !dragged()`): toggle `name` in `pane.open_folders` + `ui.ctx().request_repaint()`.
    - Right click: `open_folder_context_menu(...)` (ONLY `"rename folder"` and `"remove folder"`).
    - Drag start: set `DragState { from_display, active: true, ... }`; if dragged onto Backpack, store folder member sprite IDs payload so Backpack drop opens `ConfirmRequest` (`"Save entire folder to backpack?"`, `userscript.js:1275`) and saves all members!
  - **`DisplayItem::Item { real_index, label, in_folder }`**:
    - `name = &label` (NEVER raw `sprite.name` with `//`!).
    - `background_tint = in_folder.as_deref().map(rw_addons::folders::folder_color)`.
    - Right click: existing `duplicate`, `export`, `delete`, plus `append_asset_folder_menu_items(...)`.
    - Drag stop: if `folders_enabled`, compute `plan_reorder(&display_items, sprites.len(), drag.from_display, target_display)` and send `raw("applyFolderReorder", json!({"kind": "sprite", ...}))`; else existing `reorderTarget`.
    - Drag floating tile: when dragging a folder tile, draw folder color tint + `folder_icon()` or collage.

#### 1.7 Costume & Sound List Integration: `crates/rw-gui/src/asset_list.rs`
- Build `display_items = settings.folder_display_items(&asset_names, &pane.open_folders)`.
- **CRITICAL thumbnail prefetch fix (`asset_list.rs:233-239`)**:
  - Iterate visible `display_items[first_visible..last_visible]`:
    - For `DisplayItem::Item { real_index, .. }` → `thumbnails::request(state, rt, &target, *real_index)`.
    - For `DisplayItem::Folder { open: false, members, .. }` → prefetch first 4 members `for &m in members.iter().take(4) { thumbnails::request(state, rt, &target, m); }` so collapsed costume folder 2×2 collages always populate!
- Render each visible `DisplayItem`:
  - **`DisplayItem::Folder { name, open, members, .. }`**:
    - `details = Some("Opened" | "Folder")`, `number = None`, `selected = false`, `show_delete = false`.
    - `background_tint = Some(folder_color(&name))`.
    - If `open`: `thumbnail = Some(folder_icon())`.
    - If `!open`:
      - Costumes: 2×2 collage of first 4 `thumbnails::source(state, &target.id, member_real_index)`.
      - Sounds: up to `members.len().min(4)` copies of `icon--sound.svg` (or `icon--sound-rtl.svg`).
    - Left click: toggle `pane.open_folders`.
    - Right click: `open_folder_context_menu(...)` (ONLY `"rename folder"` / `"remove folder"`).
  - **`DisplayItem::Item { real_index, label, in_folder }`**:
    - `name = &label`, `number = Some(real_index + 1)` (1-indexed VM index, `userscript.js:951-954`), `selected = (real_index == selected)`.
    - `background_tint = in_folder.as_deref().map(folder_color)`.
    - Click selects `real_index` (`setCostume` for costumes).
    - Delete / Duplicate / Export use `real_index` (NOT display index!).
    - **`move-to-top-bottom` interaction (`asset_list.rs:506-521`)**:
      - Condition for `"Move to top"`: `display_index != 0` (moves via `plan_reorder(display_items, count, display_index, 0)` when `folders` enabled, else `reorderCostume`/`reorderSound` to `0`).
      - Condition for `"Move to bottom"`: `display_index != display_items.len() - 1` (moves via `plan_reorder(display_items, count, display_index, display_items.len() - 1)` when `folders` enabled, else to `count - 1`).
    - Append `"create folder"`, `"remove from folder"` (if `in_folder.is_some()`), and `"add to folder: {f}"` items.
    - Drag-and-drop reorder: when `folders` enabled, route through `plan_reorder(&display_items, count, drag.from_display, target_display)` → `raw("applyFolderReorder", ...)`.
- `content_h` (`asset_list.rs:194`) uses `display_items.len()` (NOT raw `count`)!

#### 1.8 JS VM Host Support: `web/host.js`, `web/addons/runtime.js`, `web/addons/index.js`
Add atomic folder operations & VM hooks (exact port of `userscript.js:209-256, 720-816, 979-1024, 1129-1219`):
1. `fixOrderOfItemsInFolders(items)` helper in `web/addons/runtime.js` (also called from `web/host.js` raw commands):
   - Groups items sharing the same `getFolderFromName(name)` contiguously at the first occurrence of each folder, preserving relative order.
2. Expose raw commands in `web/host.js` (`raw` table, lines 401-471):
   - `applyFolderReorder(spec)` where `spec = { kind, targetId, movingIndices, insertIndex, newFolder, updateFolder }`:
     - For `kind === 'sprite'`: operates on `vm.runtime.targets` with `+1` stage offset (`movingIndices` are 0-based sprite indices → `idx + 1` in `targets`; `insertIndex` → `insertIndex + 1`). Extracts moving targets, splices at `insertIndex + 1`, sets `vm.runtime.targets`, renames each if `updateFolder` using `ensureNotReserved(setFolderOfName(...))`, calls `vm.emitTargetsUpdate()` + `vm.emitWorkspaceUpdate()` + `vm.runtime.emitProjectChanged()`.
     - For `kind === 'costume'` / `'sound'`: operates on `target.sprite.costumes` / `target.sprite.sounds`, updates `target.currentCostume` to keep the same costume selected, renames if `updateFolder`, calls `vm.emitTargetsUpdate()` + `vm.runtime.emitProjectChanged()`.
   - `renameFolder(kind, targetId, oldFolder, newFolder)`:
     - Renames all original sprites (or all costumes/sounds on `targetId`) whose folder equals `oldFolder` to `newFolder` (`null` removes folder), calls `fixOrderOfItemsInFolders`, emits `vm.emitTargetsUpdate()` (+ `vm.emitWorkspaceUpdate()` for sprites) + `vm.runtime.emitProjectChanged()`.
   - `setItemFolder(kind, targetId, itemIdOrIndex, newFolder)`:
     - Renames the single sprite/costume/sound to `newFolder` (`null` removes folder), calls `fixOrderOfItemsInFolders`, emits updates.
3. Register `"folders"` userscript in `web/addons/index.js:72-93`:
   - Maintains `currentSpriteFolder` / `currentAssetFolder` (updated via `runtime.invoke("setCurrentFolder", { kind, folder })`).
   - Patches `vm.installTargets`, `vm.duplicateSprite`, `RenderedTarget.prototype.addCostume`, `RenderedTarget.prototype.addSound` (exact port of `userscript.js:979-1023`):
     - Automatically prefixes newly added non-project sprites with `currentSpriteFolder` and newly added costumes/sounds with `currentAssetFolder` (if they don't already have a folder prefix), then runs `fixOrderOfItemsInFolders`.

---

## 2. `drag-drop` Addon Blueprint

### Current Gaps Identified
- `crates/rw-addons/src/stage.rs:39-43, 83-114`: `FileDrop` and `SettingsStore::file_drop` are dead code (zero callers), `.sprite2`/`.sprite3` are misclassified as `Image`, and `.sb`/`.sb2`/`.sb3` are missing.
- `crates/rw-app/src/lib.rs`: Never reads `ctx.input(|i| i.raw.dropped_files)` or `hovered_files`.
- **CRITICAL `eframe 0.37` WASM BUG (`eframe-0.37.0/src/web/events.rs:939-998`)**:
  - `install_drag_and_drop` attaches `dragover`, `dragleave`, `drop` to `#rustwarp-canvas`, calls `stop_propagation()` + `prevent_default()`, populates `hovered_files` / `dropped_files`, **but NEVER emits `egui::Event::PointerMoved`!**
  - Because browsers suppress `mousemove`/`pointermove` during native file drags, `ctx.input(|i| i.pointer.hover_pos())` and `latest_pos()` are **STALE** on wasm32 during `dragover` and `drop`!
- `web/asset-actions.js` only supports file-picker `<input>` uploads — no direct dropped-file handler, no image-as-sprite creation, no `.gif` multi-frame decoding, no HD SVG wrapping (`use-hd-upload` when `better-img-uploads` is enabled), and `uploadSound` re-encodes `.mp3`/`.wav` instead of passing native bytes through.
- `web/monitors.js` and `web/stage.js` have zero drag-and-drop handlers for DOM List Monitors (`.monitor[data-mode="list"]`) and Ask-and-Wait `#answer`.

### File-by-File Implementation Spec

#### 2.1 Fix WASM Drag Pointer Tracking: `web/main.js` + `crates/rw-app/src/lib.rs`
1. In `web/main.js` (alongside `installKeyboardGuards` on `#rustwarp-canvas`, lines 123-126):
   - Attach **capture-phase** listeners on `canvas` for `dragover`, `dragleave`, `drop`:
     ```js
     window.__rwDragPointer = { active: false, x: 0, y: 0 };
     const updateDragPos = (event, active) => {
         const rect = canvas.getBoundingClientRect();
         window.__rwDragPointer = {
             active,
             x: event.clientX - rect.left,
             y: event.clientY - rect.top,
         };
     };
     canvas.addEventListener('dragover', e => {
         if (e.dataTransfer?.types?.includes('Files')) {
             updateDragPos(e, true);
             e.dataTransfer.dropEffect = 'copy';
         }
     }, { capture: true });
     canvas.addEventListener('dragleave', () => {
         window.__rwDragPointer.active = false;
     }, { capture: true });
     canvas.addEventListener('drop', e => {
         updateDragPos(e, true);
     }, { capture: true });
     ```
2. In `crates/rw-app/src/lib.rs:447-468` (`RustWarpApp::raw_input_hook`):
   - When `!input.hovered_files.is_empty() || !input.dropped_files.is_empty()`, read `window.__rwDragPointer` via `js_sys::Reflect::get`; if present, compute `pos = pos2(x / ctx.zoom_factor(), y / ctx.zoom_factor())` and push `egui::Event::PointerMoved(pos)` into `input.events`!
   - On `drop`, clear `window.__rwDragPointer.active = false` after pushing `PointerMoved`.
   - Result: `ctx.input(|i| i.pointer.latest_pos())` and `hover_pos()` are 100% live and accurate on BOTH native (winit) AND wasm32 during every `dragover` and `drop` frame!

#### 2.2 Extend File Classification: `crates/rw-addons/src/stage.rs` (LINES 38-44, 83-115)
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileDrop {
    Project,
    Sprite,
    Image { high_resolution: bool, is_gif: bool },
    Sound,
    Text,
}
```
Update `SettingsStore::file_drop(&self, name: &str, mime: &str) -> Option<FileDrop>`:
- `.sb` | `.sb2` | `.sb3` → `Some(FileDrop::Project)` (even when checking editor root; note: check `self.enabled("drag-drop")` for asset drops, and allow `Project` when `drag-drop` is enabled).
- `.sprite` | `.sprite2` | `.sprite3` | `application/x-scratch*-sprite` | `application/x.scratch*.sprite` → `Some(FileDrop::Sprite)`.
- `mime.starts_with("image/")` or `.svg | .png | .jpeg | .jpg | .bmp | .gif | .webp` → `Some(FileDrop::Image { high_resolution: self.enabled("better-img-uploads") && self.bool_setting("drag-drop", "use-hd-upload"), is_gif: extension == "gif" || mime == "image/gif" })`.
- `mime.starts_with("audio/")` or `.wav | .mp3 | .ogg | .flac | .m4a | .aac` → `Some(FileDrop::Sound)`.
- `mime.starts_with("text/")` or `.txt | .csv | .tsv` → `Some(FileDrop::Text)`.
- Also add `pub fn hd_upload_fitting(&self) -> &str`: returns `self.string_setting("better-img-uploads", "fitting")` (default `"fit"`).

#### 2.3 Drop Zone Registry & Animated Highlight: `crates/rw-gui/src/drop_zones.rs` (NEW)
Create a lightweight per-frame drop-zone registry stored in `egui::Context` temp data (`Id::unique("rw_file_drop_zones")`):
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropZone {
    SpriteList,
    StageSelector,
    CostumesList,
    SoundsList,
    EditorRoot,
}

#[derive(Clone, Default)]
pub struct DropZones {
    pub sprite_selector: Option<Rect>,
    pub stage_selector: Option<Rect>,
    pub costumes_list: Option<Rect>,
    pub sounds_list: Option<Rect>,
    pub editor_root: Option<Rect>,
}
```
1. **Registration every frame**:
   - `crates/rw-app/src/lib.rs`: clear `DropZones` at start of editor frame (line ~550), register `editor_root = Some(viewport)`.
   - `crates/rw-gui/src/target_pane.rs:103-112`: register `sprite_selector = Some(selector_rect)` (covers `sprite_info` + `sprite_list`, matching `userscript.js:60, 143`) and `stage_selector = Some(stage_rect)` (covers header + body, matching `userscript.js:61, 142`).
   - `crates/rw-gui/src/app/lib.rs:632-635` (or `crates/rw-gui/src/asset_list.rs:145`): register `costumes_list = Some(rect)` when `kind == AssetKind::Costumes` and `sounds_list = Some(rect)` when `kind == AssetKind::Sounds`.
2. **Zone hit-testing (`DropZones::hit(pos: Pos2) -> Option<(DropZone, Rect)>`)**:
   - Check specific zones in priority order: `sprite_selector` → `stage_selector` → `costumes_list` → `sounds_list` → fallback `editor_root`.
3. **Animated 250ms Drop Highlight** (matching `userscript.js:16-42, 139-148`):
   - While `settings.enabled("drag-drop") && !state.modals.any_modal_open() && !ctx.input(|i| i.raw.hovered_files.is_empty())`:
     - Hit-test `pointer = ctx.input(|i| i.pointer.latest_pos())`.
     - For each specific zone (`SpriteList`, `StageSelector`, `CostumesList`, `SoundsList`), animate a 0.0..=1.0 ease progress with `ctx.animate_value_with_time(id, target, 0.25)`.
     - Paint highlight fill on an overlay painter over the zone rect:
       - Base highlight color: `Color32::from_rgb(0xFF, 0x8A, 0x8A)` (`hsla(0, 100%, 77%, 1)` / `theme.drop_highlight`) at `alpha = (0.45 * t)` + crisp `2.0px` inner stroke `theme.looks_secondary` so the underlying list stays readable while clearly matching TurboWarp's pink/red drop glow.
4. **Drop Dispatch (`crates/rw-app/src/lib.rs`, after UI render, ONLY when `!state.modals.any_modal_open()` so `custom_extension.rs:48` keeps `.js` drops!)**:
   - Read `dropped = ctx.input(|i| i.raw.dropped_files.clone())`.
   - If `!dropped.is_empty() && self.addons.active().enabled("drag-drop")`:
     - Determine `zone` from `zones.hit(pointer)` (default `DropZone::EditorRoot`).
     - **Priority check for `.sb`/`.sb2`/`.sb3`**: if ANY dropped file is `FileDrop::Project` (regardless of zone, or on `EditorRoot`), load the first project file:
       - WASM: pass `web_file` directly to `window.rustwarpHost.dropFiles("project", [web_file], {})`.
       - Native: `file.bytes()` → `rt.send(Command::LoadProject { bytes })`.
     - **Otherwise route by `zone`**:
       - `DropZone::SpriteList`: filter files matching `FileDrop::Sprite | FileDrop::Image { .. }` → call `dropFiles("sprite", matched, { hd, hdFitting })`.
       - `DropZone::StageSelector`: filter files matching `FileDrop::Image { .. }` → call `dropFiles("stage", matched, { hd, hdFitting })`.
       - `DropZone::CostumesList`: filter files matching `FileDrop::Image { .. }` → call `dropFiles("costume", matched, { hd, hdFitting })`.
       - `DropZone::SoundsList`: filter files matching `FileDrop::Sound` → call `dropFiles("sound", matched, {})`.
       - `DropZone::EditorRoot`: only `FileDrop::Project` handled above (ignore stray non-project files dropped on blocks/menu bar, matching TurboWarp!).
   - **Zero-copy WASM handoff**: uses `eframe 0.37`'s `egui::DroppedFile::web_file(&self) -> Option<&web_sys::File>` (`eframe-0.37.0/src/web/dropped_file.rs:47`) to pass the native JS `File` objects directly to `window.rustwarpHost.dropFiles(zone, filesArray, options)` with ZERO Rust-side copying or base64 overhead!

#### 2.4 Host File Importer: `web/asset-actions.js` & `web/host.js`
Add `dropFiles(zone, files, options)` on `window.rustwarpHost` (`web/host.js:522-566`), delegating to `assetActions` (`web/asset-actions.js`):
1. **`zone === 'project'`**:
   - `enqueue(async () => loadProject(await file.arrayBuffer(), file.name.replace(/\.sb[23]?$/i, '')), 'Drop project file')`.
2. **Helper `decodeGifFrames(arrayBuffer)`** (no new npm dependency required in modern Chromium):
   - Use WebCodecs `ImageDecoder` (`typeof ImageDecoder !== 'undefined'`): iterate `0..track.frameCount`, draw each `VideoFrame` onto canvas, encode PNG bytes, close frame, return `[{ bytes, width, height }]`.
   - Fallback if `ImageDecoder` unavailable: single-frame `createImageBitmap(blob)` → PNG.
3. **Helper `wrapHdSvg(file, fitting)`** (exact port of `better-img-uploads/userscript.js:112-238`):
   - Only for `.png`/`.jpg`/`.jpeg`/`.bmp` when `options.hd === true`.
   - Draw bitmap onto canvas (strips EXIF + guarantees PNG `dataURL`), compute fitted `(dim.width, dim.height)` for `fitting === 'fit' | 'fill' | 'original'` against `480×360`, return SVG bytes wrapping `<image width=... height=... transform="scale(...)" xlink:href="${dataURL}"/>` with `dataFormat: 'svg'`.
4. **Helper `importImageAsCostumes(file, name, format, options)`**:
   - If `format === 'svg'`: raw bytes, `dataFormat: 'svg'`, `bitmapResolution: 1`.
   - If `format === 'gif'`: decode frames → array of PNG costumes named `${name}`, `${name}2`, `${name}3`, ... (`file-uploader.js:148-159, 259-261`).
   - If `options.hd && /^(png|jpe?g|bmp)$/i.test(format)`: `wrapHdSvg(file, options.hdFitting)`.
   - Else: `createImageBitmap` → canvas → PNG bytes, `bitmapResolution: 1`, `rotationCenterX: w/2, rotationCenterY: h/2`.
5. **`zone === 'sprite'`**:
   - For `.sprite`/`.sprite2`/`.sprite3`: `await vm.addSprite(await file.arrayBuffer())`.
   - For images / `.gif`: call `importImageAsCostumes(...)`, create storage assets (`storage.createAsset` + `storage.cache`), build sprite JSON `{ name, isStage: false, visible: true, size: 100, direction: 90, draggable: false, rotationStyle: 'all around', currentCostume: 0, blocks: {}, variables: {}, lists: {}, broadcasts: {}, comments: {}, sounds: [], costumes }`, call `addSprite(sprite)` (randomizes x/y per `asset-actions.js:19`).
6. **`zone === 'stage'`**:
   - Call `importImageAsCostumes(...)`, add each to Stage via `assets.addBackdrop(...)` (passing `vm.runtime.getTargetForStage().id` so it works even when a sprite is currently selected!).
7. **`zone === 'costume'`**:
   - Call `importImageAsCostumes(...)`, add each to `vm.editingTarget.id` via `addImage(editingTarget.isStage ? 'Backdrop' : 'Costume', ...)` (also automatically picked up by `folders` VM hook on `addCostume`!).
8. **`zone === 'sound'`**:
   - If `format === 'mp3'` or `format === 'wav'` (and decodes cleanly): pass raw bytes directly to `assets.addSound({ name, dataFormat: format, bytes }, target)` (matches `file-uploader.js:205-236` — avoids unnecessary re-encoding of `.mp3`!).
   - Otherwise (`.ogg`, `.flac`, `.m4a`, `.aac`, etc.): decode with `vm.runtime.audioEngine.audioContext.decodeAudioData(buf)` and pass `{ name, sampleRate, channels }` to `assets.addSound(...)` (auto-encodes WAV via `wav-encoder`!).

#### 2.5 DOM List Monitor & `#answer` File Drop: `web/monitor-list.js`, `web/monitors.js`, `web/stage.js`, `web/addons/index.js`
Remember: `#stage-overlays` sits at `z-index: 2` (`web/style.css:39-44`), ABOVE `#rustwarp-canvas` (`z-index: 1`), and `.monitor` + `#question` have `pointer-events: auto`. Therefore OS file drops onto a List Monitor or `#answer` hit DOM directly without touching eframe!
1. **`web/monitor-list.js`**:
   - Extract `export function parseListText(text, onValues, reportError)` from lines 11-19 (shared PapaParse CSV/TSV/TXT + multi-column `window.prompt` logic).
   - Keep `importList(onValues, reportError)` calling `parseListText(await input.files[0].text(), ...)`.
2. **`web/addons/index.js`**:
   - Expose `host.addons.isEnabled(id)` (returns `Boolean(records.get(id)?.enabled)`).
3. **Shared DOM highlight animator** (in `web/monitors.js` / `web/stage.js` or a tiny `web/dom-drop.js` helper, exact port of `drag-drop/userscript.js:16-42`):
   - `animateDrop(elements, forward)`: uses Web Animations API `el.animate([{}, { backgroundColor: 'hsla(0, 100%, 77%, 1)' }], { duration: 250, fill: 'forwards', easing: 'ease' })` with `playbackRate = forward ? 1 : -1`.
4. **List Monitor drop (`web/monitors.js:159-198`, inside `create(monitor)` when `monitor.mode === 'list'`)**:
   - On `dragover`: if `!window.rustwarpHost?.addons?.isEnabled?.('drag-drop')` or `!e.dataTransfer?.types?.includes('Files')` return; `e.preventDefault(); e.stopPropagation(); e.dataTransfer.dropEffect = 'copy';` animate `[element, value]` forward.
   - On `dragleave`: only reverse when `!element.contains(e.relatedTarget)` (prevents flicker crossing child `<li>`!).
   - On `drop`: `e.preventDefault(); e.stopPropagation();` reverse animation; read `e.dataTransfer.files[0].text()` and call `parseListText(text, values => { const owner = target(view.monitor); if (owner && vm.setVariableValue(owner.id, view.monitor.id, values)) vm.runtime.emitProjectChanged(); }, reportError)`.
5. **Ask-and-Wait `#answer` drop (`web/stage.js:222-235`)**:
   - On `answer` (`#answer`):
     - `dragover`: if `drag-drop` enabled and `e.dataTransfer?.types?.includes('Files')` → `e.preventDefault(); e.stopPropagation(); e.dataTransfer.dropEffect = 'copy';` animate `[answer]` forward.
     - `dragleave`: reverse animation.
     - `drop`: `e.preventDefault(); e.stopPropagation();` reverse animation; read all dropped files as text, normalize trailing newlines and interior newlines to spaces (`replace(/[\r\n]+$/, '').replace(/\r?\n|\r/g, ' ')`), insert at `[selectionStart, selectionEnd]`, update selection range to `[start, start + text.length]`, dispatch `input` event (`userscript.js:117-126`).

---

## 3. `reorder-custom-inputs` Addon Blueprint

### Current Gaps Identified
- `crates/rw-addons/src/blocks.rs:305-316`: `SettingsStore::update_procedure_order` exists, **never called anywhere**. No helper for `InsertInputsAfter`.
- `crates/rw-blocks/src/widgets.rs:37-44`: `Procedure` only has `focus_part: Option<usize>` which is consumed on frame 1 (`.take()`), with NO persistent `selected_part: Option<usize>`.
- `crates/rw-blocks/src/widgets/procedure_dialog.rs`:
  - Lines 170-180: Card 0/1/2 always `.push(...)` to end; ignores `InsertInputsAfter`.
  - Lines 436-448: No `<` / `>` shift arrows rendered; AND `if part_count > 1 || focused` **wrongly shows the trash icon when `part_count == 1`**!
  - **CRITICAL egui focus trap**: When a `TextEdit` (`part_id`) has focus and the user presses `mousedown` on a sibling `<` / `>` button, `egui::TextEdit` surrenders focus on `mousedown` BEFORE `mouseup` (`clicked()`). If `<` / `>` visibility were gated solely on `ui.memory(|m| m.has_focus(part_id))`, the button would vanish mid-click and `clicked()` would NEVER fire!

### File-by-File Implementation Spec

#### 3.1 Addon Helpers: `crates/rw-addons/src/blocks.rs` (AROUND LINES 304-316)
Keep `update_procedure_order<T>` unchanged and add right next to it:
```rust
pub fn reorder_custom_inputs(&self) -> bool {
    self.enabled("reorder-custom-inputs")
}

pub fn insert_custom_inputs_after(&self) -> bool {
    self.enabled("reorder-custom-inputs")
        && self.bool_setting("reorder-custom-inputs", "InsertInputsAfter")
}
```

#### 3.2 Persistent Selection Tracking: `crates/rw-blocks/src/widgets.rs` (LINES 37-100)
Add `selected_part: Option<usize>` to `Procedure`:
```rust
pub(super) struct Procedure {
    parts: Vec<Part>,
    warp: bool,
    pub(super) editing: Option<String>,
    return_kind: Option<String>,
    focus_part: Option<usize>,
    /// Tracks the currently/last-focused part across pointer-down on `<`, `>`, or Add cards.
    selected_part: Option<usize>,
    pan: Vec2,
}
```
- `Procedure::default()` (`widgets.rs:46-57`): `focus_part: Some(0)`, `selected_part: Some(0)`.
- `Procedure::from_mutation()` (`widgets.rs:91-99`): `let focus_part = parts.len().checked_sub(1);`, `selected_part: focus_part`.
- Note: `Procedure::mutation()` (`widgets.rs:102-131`) and `Editor::save_procedure()` (`widgets.rs:2272-2415`) ALREADY emit `proccode`, `argumentids`, `argumentnames`, `argumentdefaults` in exact `procedure.parts` order and preserve existing call-site connections keyed by argument UUID! No changes needed in `mutation()` or `save_procedure()`.

#### 3.3 Procedure Dialog UI & Reorder Wiring: `crates/rw-blocks/src/widgets/procedure_dialog.rs`

1. **`InsertInputsAfter` on Card Click (`procedure_dialog.rs:170-180`)**:
   ```rust
   if response.clicked() {
       let new_part = match i {
           0 | 1 => Part::Input {
               kind: if i == 0 { 's' } else { 'b' },
               name: rw_i18n::t(detail_id, detail),
               id: self.new_id(),
           },
           _ => Part::Label("label text".into()),
       };
       let insert_after = self
           .addon_settings
           .as_deref()
           .is_some_and(rw_addons::SettingsStore::insert_custom_inputs_after);
       let insert_at = if insert_after {
           procedure
               .selected_part
               .map_or(procedure.parts.len(), |sel| (sel + 1).min(procedure.parts.len()))
       } else {
           procedure.parts.len()
       };
       procedure.parts.insert(insert_at, new_part);
       procedure.focus_part = Some(insert_at);
       procedure.selected_part = Some(insert_at);
   }
   ```

2. **Selection Tracking, Trash Visibility, & `<` / `>` Arrow Rendering (`procedure_dialog.rs:344-454`)**:
   - Before the part loop:
     ```rust
     let reorder_enabled = self
         .addon_settings
         .as_deref()
         .is_some_and(rw_addons::SettingsStore::reorder_custom_inputs);
     let mut remove = None;
     let mut shift: Option<(usize, usize)> = None;
     ```
   - Inside the loop for `(index, (part, width))`:
     - Compute `let has_edit_focus = focus_part == Some(index) || ui.memory(|m| m.has_focus(part_id));`.
     - If `has_edit_focus` → `procedure.selected_part = Some(index);`.
     - `let active = has_edit_focus || procedure.selected_part == Some(index);`.
     - Use `has_edit_focus` (or `active` while pointer is down on arrows) for white pill highlight so the pill stays crisp. (Note: `has_edit_focus` is already true in `verify_batches.mjs` right after typing `"secondBool"` before clicking `<`!)
     - **Trash Icon (`delete` rect, lines 436-448)** — **HIDE WHEN `part_count == 1`**:
       ```rust
       let controls_y = field.top() - 24.75;
       let delete = Rect::from_center_size(
           pos2(field.center().x, controls_y),
           Vec2::splat(24.0 * scale),
       );
       if part_count > 1 {
           let button = ui
               .interact(delete, id.with(("remove", index)), Sense::click())
               .on_hover_cursor(egui::CursorIcon::PointingHand);
           if active || button.hovered() || hover.is_some_and(|point| field.contains(point)) {
               render::paint_media(&painter, "icons/remove.svg", delete);
           }
           if button.clicked() {
               remove = Some(index);
           }
       }
       ```
     - **`<` and `>` Reorder Arrows flanking trash icon (`reorder_enabled && part_count > 1 && active`)**:
       - Exact geometry (matches upstream `arrows.css` + `userscript.js:5-14` AND guarantees 100% hit inside `verify_batches.mjs:2066-2071` `aboveLeftZone = [pillCx - 54, pillCx - 16] × [pill.top - 40, pill.top - 8]`):
         - `let arrow_dx = 28.0;` (trash icon half-width = `10.8px`, arrow rect half-width = `12.0px`, clean `5.2px` gap; left center at `pillCx - 28.0`, right center at `pillCx + 28.0`).
         - `let arrow_size = vec2(24.0, 28.0);`
           - Left `<` rect: `x ∈ [pillCx - 40, pillCx - 16]`, `y ∈ [field.top() - 38.75, field.top() - 10.75]`.
           - Right `>` rect: `x ∈ [pillCx + 16, pillCx + 40]`, `y ∈ [field.top() - 38.75, field.top() - 10.75]`.
         - Chevron polyline (matches upstream `M 17 13 L 9 21 L 17 30` / `M 9 13 L 17 21 L 9 30` in `20×40` SVG):
           - Color: `#FF661A` (`Color32::from_rgb(0xFF, 0x66, 0x1A)`), dimmed to `gamma_multiply(0.35)` when at boundary (`index == 0` for `<`, `index + 1 == part_count` for `>`).
           - Stroke: `Stroke::new(2.0, arrow_color)`.
           - Left `<` points around `c = left_rect.center()`: `[c + vec2(4.0, -8.5), c + vec2(-4.0, -0.5), c + vec2(4.0, 8.5)]` (strictly inside `x ∈ [pillCx - 33, pillCx - 23] ⊂ [pillCx - 54, pillCx - 16]` and `y ∈ [pill.top - 34, pill.top - 16] ⊂ [pill.top - 40, pill.top - 8]`, yielding ~45+ orange pixels, well above the `>= 14` threshold!).
           - Right `>` points around `c = right_rect.center()`: `[c + vec2(-4.0, -8.5), c + vec2(4.0, -0.5), c + vec2(-4.0, 8.5)]`.
         - Interaction:
           - Left `<` `ui.interact(left_rect, id.with(("shift-left", index)), Sense::click())`: if `clicked() && index > 0` → `shift = Some((index, index - 1))`.
           - Right `>` `ui.interact(right_rect, id.with(("shift-right", index)), Sense::click())`: if `clicked() && index + 1 < part_count` → `shift = Some((index, index + 1))`.
   - **After the part loop (`procedure_dialog.rs:450-453`)**:
     ```rust
     if let Some(index) = remove {
         procedure.parts.remove(index);
         procedure.selected_part = None;
         procedure.focus_part = None;
     } else if let Some((from, to)) = shift
         && let Some(settings) = self.addon_settings.as_deref()
         && settings.update_procedure_order(&mut procedure.parts, from, to)
     {
         procedure.focus_part = Some(to);
         procedure.selected_part = Some(to);
         ui.ctx().request_repaint();
     }
     ```
   - Note on `egui::TextEdit` focus handoff when `shift` occurs:
     - Because `procedure.focus_part = Some(to)` is set, on the next frame lines 421-433 (`if focus_part == Some(index)`) automatically focus `id.with(("part", to))` and select all characters of the moved part's text — identical to upstream `focusOnInput(procedureBlock.inputList[newPosition])` (`userscript.js:112-123`)!

---

## 4. Cross-Boundary Edits Summary

| Crate / Path | Scope | Changes |
|---|---|---|
| `crates/rw-addons/assets/icons/folder.svg` | `rw-addons` | Copy upstream `folder.svg` |
| `crates/rw-addons/src/folders.rs` | `rw-addons` | `hash_code`, `mulberry32`, `folder_color`, `folder_raised_color`, `folder_icon`, `DisplayItem`, `folder_display_items`, `plan_reorder`, `is_valid_folder_name`, `set_folder_of_*`, tests |
| `crates/rw-addons/src/stage.rs` | `rw-addons` | Extend `FileDrop` (`Project`, `Sprite`, `Image { high_resolution, is_gif }`, `Sound`, `Text`), add `hd_upload_fitting()` |
| `crates/rw-addons/src/blocks.rs` | `rw-addons` | Add `reorder_custom_inputs()` and `insert_custom_inputs_after()` |
| `crates/rw-gui/src/drop_zones.rs` | `rw-gui` | New per-frame drop-zone rect registry + 250ms animated highlight overlay |
| `crates/rw-gui/src/target_pane/folders_ui.rs` | `rw-gui` | New shared folder open-state, prompt polling, and context menu helper |
| `crates/rw-gui/src/target_pane/selector_item.rs` | `rw-gui` | Add `background_tint` and 2×2 `collage` to `ItemOptions` |
| `crates/rw-gui/src/target_pane/widgets.rs` | `rw-gui` | Local-action support on `ContextMenuItem`, 250px max-width ellipsis + RTL alignment |
| `crates/rw-gui/src/target_pane/sprite_list.rs` | `rw-gui` | Folder display rows, toggle, 2×2 collage, folder menus/prompts, `plan_reorder`, `search-sprites` + backpack folder drag |
| `crates/rw-gui/src/target_pane.rs` | `rw-gui` | Register `sprite_selector` + `stage_selector` drop zones; pass `&mut AppState` to `sprite_list::show` |
| `crates/rw-gui/src/asset_list.rs` | `rw-gui` | Folder display rows for Costumes & Sounds, collapsed collage prefetch, 1-indexed badges, `move-to-top-bottom` via `plan_reorder`, register drop zones |
| `crates/rw-gui/src/backpack.rs` | `rw-gui` | Default `background_tint: None, collage: None`; accept dragged folder payload with `ConfirmRequest` |
| `crates/rw-blocks/src/widgets.rs` | `rw-blocks` | Add `selected_part: Option<usize>` on `Procedure` |
| `crates/rw-blocks/src/widgets/procedure_dialog.rs` | `rw-blocks` | `<` / `>` arrows at `±28px` above focused part, hide trash when `part_count == 1`, `InsertInputsAfter`, keep focus on shifted part |
| `crates/rw-app/src/lib.rs` | `rw-app` | Inject `PointerMoved` during wasm `dragover`/`drop` in `raw_input_hook`; paint drop highlight & route `dropped_files` via zero-copy `web_file()` to `window.rustwarpHost.dropFiles` (yielding when any modal is open) |
| `web/main.js` | `web/` | Capture-phase `dragover`/`dragleave`/`drop` on `#rustwarp-canvas` tracking `window.__rwDragPointer` |
| `web/host.js` & `web/asset-actions.js` | `web/` | Add `dropFiles(zone, files, options)` (`.sb3`, `.sprite3`, images, `.gif` frames, HD SVG wrap, audio) + atomic folder raw commands (`applyFolderReorder`, `renameFolder`, `setItemFolder`) |
| `web/addons/runtime.js` & `web/addons/index.js` | `web/` | `folders` VM hooks (`installTargets`, `duplicateSprite`, `addCostume`, `addSound`, `fixOrderOfItemsInFolders`, `setCurrentFolder`), expose `host.addons.isEnabled(id)` |
| `web/monitor-list.js`, `web/monitors.js`, `web/stage.js` | `web/` | Extract `parseListText`; add DOM `dragover`/`dragleave`/`drop` + 250ms `hsla(0,100%,77%,1)` highlight on `.monitor[data-mode="list"]` and `#answer` |

---

## 5. Verification & Edge-Case Checklist
1. `cargo test --workspace && cargo clippy --workspace --all-targets && cargo build && cargo build --target wasm32-unknown-unknown -p rw-app --lib`
2. Rebuild web bundle (`cd web && npm run build`) and run `node .../verify_batches.mjs --suite=batch4`.
3. Edge cases to double-check during implementation:
   - **Folders**: clicking Tile 0 at `(826, 616)` toggles open/closed with `>= 250px` diff both directions; right-click on folder shows ONLY `"rename folder"` & `"remove folder"` (no duplicate/export/delete); raw `"//"` never painted on any tile; `open_folders` resets on `ProjectLoaded`; collapsed costume folder prefetches first 4 member thumbnails.
   - **Drag-Drop**: dropping `.js` while Custom Extension modal is open still goes ONLY to `custom_extension.rs` (not intercepted by `rw-app`); dropping `.png`/`.gif`/`.sprite3` on Sprite Selector works even when mouse didn't move over canvas beforehand (verified via `raw_input_hook` `PointerMoved`); dropping `.txt`/`.csv` onto a List Monitor or `#answer` works without leaking to `#rustwarp-canvas`; disabling `drag-drop` addon dynamically suppresses all asset/monitor/`#answer` drops.
   - **Reorder Custom Inputs**: `<` arrow stays clickable even when `TextEdit` surrenders focus on `mousedown` (solved by `Procedure.selected_part`); trash icon hidden when `part_count == 1`; `<` arrow orange chevron lies strictly inside `[pillCx - 54, pillCx - 16] × [pill.top - 40, pill.top - 8]`; `InsertInputsAfter: true` inserts immediately after `selected_part`; OK commits swapped `%b` / `%s` order to VM `procedures_prototype`.
