# Fix Batch 6 Blueprint — `rw-blocks` Core, Crash/Fuzz Safety, i18n/RTL, Procedures, Variables/Lists/Broadcasts, Extensions, Comments, Fields, Geometry, Hot-Loop Perf & Toolbox/Flyout Parity

- **Target repository:** `/Users/dia/.t3/projects/rustwarp` (audited against current `integration` branch)
- **Primary crate:** `crates/rw-blocks/`
- **Cross-boundary files:** `crates/rw-core/src/lib.rs`, `crates/rw-i18n/src/{lib.rs,table.rs,detect.rs}`, `crates/rw-theme/src/text/web.rs`, `crates/rw-addons/src/blocks.rs`, `crates/rw-app/src/lib.rs`, `crates/rw-gui/src/{menu_bar/settings.rs,target_pane/sprite_list.rs,target_pane/stage_selector.rs}`, `web/{host.js,events.js}`
- **Primary verification harness:** `scratch/w3-verify-suite/verify_batches.mjs --suite=batch6` (`runBatch6`, lines 2760–3290) + `cargo test --workspace` + `cargo clippy --workspace --all-targets` + native & `wasm32-unknown-unknown` builds.

---

## 0. Verification Contract (`verify_batches.mjs --suite=batch6`)

All fixes in this batch MUST satisfy the two automated checks in `verify_batches.mjs:2760-3290` plus the unit & interactive assertions listed per section:

1. **`b6_blocks_i18n_and_define_return` (`verify_batches.mjs:2763-3020`)**
   - **Part A (Blocks i18n):** Boots with `localStorage['tw:language'] = 'ja'` and `?locale=ja`. Intercepts `CanvasRenderingContext2D.prototype.{fillText,measureText}` and asserts that Japanese block text (`歩動かす` / `度回す` / `動かす`) is rendered and English block labels (`steps`, `move`, `degrees`) are NOT rendered.
   - **Part B (Define layout, `procedures_return`, `sensing_of` cross-sprite vars):**
     - Creates `Sprite2` with local variable `s2_secret` (`42`), switches back to `Sprite1`.
     - Calls `window.rustwarpHost.raw('procedures.enableReturn', [])`.
     - Injects `procedures_definition` (`b6_def` + shadow `procedures_prototype` `b6_proto` `"greet"`) stacked above `procedures_return` (`b6_ret` + `"hi"`) at `(40, 40)`, and `sensing_of` (`b6_of` + `b6_of_obj` `"Sprite2"`) at `(40, 220)`.
     - Asserts:
       1. Pink custom-block stack bounding box height in `(315, 95, 360, 175)` is **`55..=108` px** (1-row inline `define [greet]` + `return [hi]` at `0.675` zoom; current 2-row bug is `>= 118` px).
       2. Painted block text includes `"return"` and does NOT include `/procedures[_ ]return/i`.
       3. Clicking `sensing_of`'s `PROPERTY` dropdown, typing `"s2_secret"`, and clicking the first filtered item updates `b6_of.fields.PROPERTY.value === 's2_secret'`.
2. **`b6_extension_buttons_icons_and_script_glow` (`verify_batches.mjs:3022-3287`)**
   - Loads unsandboxed `B6VerifyExt` (`color1: '#2266cc'`, lime `#00ff00` SVG `menuIconURI`, `BUTTON` `onVerifyBtn`, `LOOP` `myLoop`, `COMMAND` `dynCmd` with dynamic function menu `items: 'getDynItems'` returning `['AlphaDyn', 'BetaDyn', 'GammaDyn']`).
   - Asserts:
     1. Category 9 rail icon `(14, 506, 32, 36)` contains **`>= 20` lime pixels** (`g > 200, r < 60, b < 60`).
     2. Clicking the extension `BUTTON` in the flyout increments `window.__b6BtnClicks > 0`.
     3. `b6verify_myLoop` on the workspace contains **`>= 12` white pixels** in the bottom-right footer box `(bbox.x + w - 28, bbox.y + h - 17, 22, 11)` from `media://repeat.svg`.
     4. Clicking `b6verify_dynCmd`'s dropdown, typing `"BetaDyn"`, and clicking the first item updates `b6_dyn_m.fields.dynMenu.value === 'BetaDyn'`.

---

## 1. P0 Fuzz / Panic Safety

### 1.1 Strip XML 1.0 Illegal Control Characters in `model::escape()`
- **Current buggy code (`crates/rw-blocks/src/model.rs:822-833`):**
  ```rust
  pub(crate) fn escape(out: &mut String, text: &str) {
      for ch in text.chars() {
          match ch {
              '&' => out.push_str("&amp;"),
              '<' => out.push_str("&lt;"),
              '>' => out.push_str("&gt;"),
              '"' => out.push_str("&quot;"),
              '\'' => out.push_str("&apos;"),
              _ => out.push(ch),
          }
      }
  }
  ```
  - **Confirmed panic (`fuzz_report_3.json`):** A sprite/costume/sound/target name containing `\u{0001}` (or `\0`, `\u{0008}`, `\u{000B}`, `\u{000C}`, `\u{001F}`, `\u{FFFE}`, `\u{FFFF}`) is emitted verbatim into `Defaults::xml()`, causing `roxmltree::Document::parse(&xml)` to fail with `NonXmlChar('\u{1}', ...)` and panic at `toolbox.rs:136:46`.
- **Reference TurboWarp specification:**
  - `reference/scratch-gui/src/lib/make-toolbox-xml.js` (`xmlEscape`) & XML 1.0 §2.2 `Char` production: valid characters are `#x9 | #xA | #xD | [#x20-#xD7FF] | [#xE000-#xFFFD] | [#x10000-#x10FFFF]`. Browser `DOMParser` / `scratch-vm` strips or replaces illegal XML 1.0 chars before parsing; `roxmltree` strictly rejects them.
- **Proposed fix:**
  - Add a helper in `crates/rw-blocks/src/model.rs`:
    ```rust
    #[inline]
    fn is_valid_xml_char(ch: char) -> bool {
        matches!(
            ch as u32,
            0x09 | 0x0A | 0x0D | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF
        )
    }
    ```
  - In `model::escape(out, text)`, drop any `ch` where `!is_valid_xml_char(ch)` (or skip in the `_ =>` arm: `_ if is_valid_xml_char(ch) => out.push(ch), _ => {}`).
  - Also apply the same filter when wrapping `extensions_xml` in `toolbox.rs:135` (`extensions_xml.chars().filter(|&c| model::is_valid_xml_char(c))`) so a buggy custom extension emitting control chars in `getBlocksXML()` cannot break `Document::parse`.
- **Verification:**
  - Unit test in `rw-blocks`: `model::escape` strips `\0`, `\u{0001}`, `\u{0008}`, `\u{000B}`, `\u{001F}`, `\u{FFFE}`, `\u{FFFF}` while preserving `\t`, `\n`, `\r`, ASCII, emoji, and CJK.
  - Fuzz test: `Flyout::build` with costume/sound/target/variable names containing every byte `0x00..=0x1F` never panics.

### 1.2 Remove `.expect()` and Unchecked Indexing Panics in `toolbox.rs`
- **Current buggy code:**
  - `crates/rw-blocks/src/toolbox.rs:136`: `let builtins = Document::parse(&xml).expect("generated toolbox XML is valid");`
  - `crates/rw-blocks/src/toolbox.rs:242`: `result.workspace.blocks.get_mut(&id).expect("flyout script").at = at;`
  - `crates/rw-blocks/src/toolbox.rs:814`: `let block = &workspace.blocks[id];` inside `monitor_id`.
- **Reference TurboWarp specification:**
  - `reference/scratch-gui/src/containers/blocks.jsx:461-463` catches XML/toolbox build errors gracefully and returns `null` rather than crashing the editor.
- **Proposed fix:**
  - `toolbox.rs:136`: Replace `.expect(...)` with `let Ok(builtins) = Document::parse(&xml) else { return result; };`.
  - `toolbox.rs:242`: Replace `.expect("flyout script")` with `if let Some(block) = result.workspace.blocks.get_mut(&id) { block.at = at; }`.
  - `toolbox.rs:814`: Replace `&workspace.blocks[id]` with `let Some(block) = workspace.blocks.get(id) else { return None; };`.
- **Verification:**
  - Unit test calling `Flyout::build` with malformed `extensions_xml` (`"<category><unclosed"`) and control-char `Defaults` returns a valid `Flyout` with zero panics.

### 1.3 Cycle Guards (`visiting` / `visited` Sets) in `layout.rs`, `model.rs`, and `widgets.rs`
- **Current buggy code:**
  - `crates/rw-blocks/src/layout.rs:258-303`: Iterative measure DFS pushes `(id, false)` then `(id, true)` plus children, checking `if measures.contains_key(id)`. Because `measures` is only populated when `ready == true`, a cyclic graph (`A.next = B`, `B.next = A`, or `A.inputs["X"] = A`) pushes `(A, false) -> (B, false) -> (A, false)...` forever (OOM / infinite loop).
  - `crates/rw-blocks/src/layout.rs:335-512` (`place_stack`): Traverses `next` and `inputs` recursively/iteratively with no visited set; a cycle loops indefinitely.
  - `crates/rw-blocks/src/model.rs:733-819` (`block_xml`): Iterative stack emits `<block>`/`<shadow>` without a `visited` set; a cycle loops indefinitely and exhausts memory.
  - `crates/rw-blocks/src/widgets.rs:2554-2599` (`tab_fields`): Recursive `visit()` follows `inputs` and `next` with no `visited` set (stack overflow on cyclic graphs).
- **Reference TurboWarp specification:**
  - Malformed `.sb3` projects can contain cyclic block pointers; TurboWarp (`scratch-blocks` / `scratch-vm`) breaks cycles rather than hanging or overflowing the stack.
- **Proposed fix:**
  - `layout.rs:258-303`: Add `let mut visiting: FxHashSet<&str> = FxHashSet::default();`. On `ready == false`:
    - If `measures.contains_key(id)` or `!visiting.insert(id)`, `continue`.
    - Push `(id, true)` then push child IDs (only if `!measures.contains_key(child)` and `!visiting.contains(child)`).
    - On `ready == true`: `visiting.remove(id);` then compute and insert `measures`.
  - `layout.rs:335-512` (`place_stack`): Pass `placed_ids: &mut FxHashSet<&str>` (or maintain per-layout `FxHashSet<&str>`). At entry of each block placement, `if !placed_ids.insert(id) { break; }` (for `next` loop) and skip cyclic input children (`if placed_ids.contains(child.as_str()) { continue; }`).
  - `model.rs:733-819` (`block_xml`): Add `let mut visited: BTreeSet<&str> = BTreeSet::new();`. On `Item::Block(id, tag)` (before emitting open tag), `if !visited.insert(id) { continue; }`.
  - `widgets.rs:2554-2599` (`tab_fields`): Add `visited: &mut FxHashSet<&str>` parameter to `visit`; guard with `if !visited.insert(id) { return; }`.
- **Verification:**
  - Unit tests constructing: (a) `A.next = Some(A)`, (b) `A.next = Some(B), B.next = Some(A)`, (c) `A.inputs["SUBSTACK"] = Input { block: Some(A) }` and invoking `Layout::build`, `Workspace::block_xml`, `Workspace::descendants`, and `tab_fields` — all terminate cleanly in `< 5 ms`.

### 1.4 Filter Dangling `roots` in `Workspace::from_binary` & Remove Unchecked Indexing Panics
- **Current buggy code:**
  - `crates/rw-blocks/src/model.rs:374-449` (`Workspace::from_binary`): Reads `roots` array verbatim from binary payload without checking that each root ID exists in `workspace.blocks` or deduplicating.
  - `crates/rw-blocks/src/widgets.rs:1024-1040` (`MenuAction::Cleanup`):
    ```rust
    roots.sort_by(|a, b| old.blocks[a].at.y.total_cmp(&old.blocks[b].at.y)...); // L1027 PANIC
    let block = self.workspace.blocks.get_mut(&id).expect("cleanup block exists"); // L1034 PANIC
    ```
  - Additional unchecked indexing / `.expect()` hazards audited across `rw-blocks`:
    - `model.rs:614, 621, 644, 654, 726` (`&self.blocks[id]` / `.expect()`).
    - `widgets.rs:1047, 1053` (`&self.workspace.blocks[id]`), `widgets.rs:1964`.
    - `connect.rs:82, 88, 204, 218, 274, 281, 314, 332` (`&workspace.blocks[id]` / `.expect()`).
    - `input.rs:160, 567, 601, 684` (`&flyout.blocks[&source]`, etc.).
- **Reference TurboWarp specification:**
  - `reference/scratch-vm/src/serialization/sb3.js` & `scratch-blocks/core/workspace_svg.js:cleanUp` ignore missing/orphan block IDs gracefully.
- **Proposed fix:**
  - `model.rs:445` (end of `Workspace::from_binary`):
    ```rust
    let mut seen_roots = BTreeSet::new();
    workspace.roots.retain(|id| workspace.blocks.contains_key(id) && seen_roots.insert(id.clone()));
    ```
    Also in `Workspace::from_json` (if present) and `Workspace::from_xml`, enforce the same `roots.retain(...)` invariant.
  - `widgets.rs:1024-1040` (`MenuAction::Cleanup`):
    ```rust
    let mut roots: Vec<Id> = self.workspace.roots.iter()
        .filter(|id| old.blocks.contains_key(*id))
        .cloned()
        .collect();
    roots.sort_by(|a, b| {
        let ay = old.blocks.get(a).map_or(0.0, |blk| blk.at.y);
        let by = old.blocks.get(b).map_or(0.0, |blk| blk.at.y);
        ay.total_cmp(&by).then_with(|| a.cmp(b))
    });
    // ...
    let Some(block) = self.workspace.blocks.get_mut(&id) else { continue; };
    ```
  - Replace all unchecked `&blocks[id]` / `.expect(...)` in `model.rs:614-726`, `connect.rs:82-332`, `input.rs:160,567,601,684`, and `widgets.rs:1047,1053,1964` with `let Some(...) = blocks.get(id) else { ... };`.
- **Verification:**
  - Unit test: deserialize a binary workspace with a dangling root `"ghost_id"` and duplicate root IDs, invoke `Cleanup`, `Layout::build`, `connect::*`, and `block_xml` — zero panics.

### 1.5 Additional Audited WASM Panic Hazards (`3c677782`)
1. **[P0] `MenuAction::EditProcedure` unchecked indexing (`crates/rw-blocks/src/widgets.rs:1047, 1053`):**
   - **Current buggy code:**
     ```rust
     Some(MenuAction::EditProcedure(id)) => {
         let block = &self.workspace.blocks[&id]; // L1047 PANIC if block removed by concurrent update
         let mutation = if block.opcode == "procedures_definition" {
             block
                 .inputs
                 .get("custom_block")
                 .and_then(|i| i.visible())
                 .and_then(|id| self.workspace.blocks[id].mutation.as_ref()) // L1053 PANIC on dangling prototype ID
     ```
   - **Proposed fix:** Replace L1047 with `let Some(block) = self.workspace.blocks.get(&id) else { return; };` (or `break` out of the arm), and L1053 with `.and_then(|proto_id| self.workspace.blocks.get(proto_id)).and_then(|b| b.mutation.as_ref())`.
2. **[P1] `cleanup_plus` unchecked root indexing (`crates/rw-blocks/src/addon_hooks.rs:697, 726`):**
   - **Current buggy code:**
     - `L697`: `let root = &self.workspace.blocks[&script.root];` inside `.map(|script| ...)` — panics if `self.layout.scripts` is transiently out of sync with `self.workspace.blocks`.
     - `L726`: `let original = self.workspace.blocks[root].at;` — panics if `root` is absent.
   - **Proposed fix:** Change `.map` at L696 to `.filter_map` with `let root = self.workspace.blocks.get(&script.root)?;`, and guard L726 with `let Some(original) = self.workspace.blocks.get(root).map(|b| b.at) else { continue; };`.
3. **[P1] GPU Text Atlas slice bounds, `write_texture` extents & `i32` ink overflow (`crates/rw-blocks/src/render.rs:1040, 1054, 1069, 1121-1126`):**
   - **Current buggy code:**
     - `L1040`: `&rgba[(first_x0 as usize * 4)..]` — panics if `first_x0 * 4 > rgba.len()`, or `queue.write_texture` panics if `rgba` is shorter than `(first_h - 1) * row_bytes + first_w * 4` or if `first_x0 + first_w > atlas_w` / `y0 + first_h > atlas_h`.
     - `L1054`: `let rel_y = rest_y0 - y0;` — panics on unsigned underflow if `rest_y0 < y0`.
     - `L1069`: `&rgba[start..]` — panics if `start > rgba.len()` or remaining slice is smaller than `write_texture`'s required byte length.
     - `L1121-1126`: `(-ink.ink_left).floor() as i32 - 1` / `right - left` can overflow `i32` on non-finite or extreme font ink metrics, AND `?` on `u32::try_from(...)` aborts the entire atlas upload pass instead of skipping the offending glyph!
   - **Proposed fix:**
     - Before `L1040` and `L1069`, validate `first_x0 + first_w <= atlas_w && y0 + first_h <= atlas_h`, compute `required_bytes = ((h - 1) as usize).saturating_mul(row_bytes as usize).saturating_add((w as usize).saturating_mul(4))`, slice safely via `if let Some(slice) = rgba.get(start..) && slice.len() >= required_bytes { queue.write_texture(..., slice, ...); }`.
     - At `L1054`, guard with `let Some(rel_y) = rest_y0.checked_sub(y0) else { ... };` and `let start = (rel_y as usize).saturating_mul(bw as usize).saturating_mul(4);`.
     - At `L1118-1126`, check `ink.ink_left.is_finite() && ink.ink_right.is_finite() && ink.ink_ascent.is_finite() && ink.ink_descent.is_finite()`, use `.saturating_sub(1)` / `.saturating_add(1)` + `right.checked_sub(left)`, and replace `?` with `let Some(w) = ... else { continue; };` so one malformed glyph never aborts the entire frame's text upload.
4. **[P1] Layout/Workspace desync unchecked `blocks[&id]` (`crates/rw-blocks/src/lib.rs:1080-1118`, `crates/rw-blocks/src/input.rs:160, 567, 601, 684`):**
   - **Current buggy code:**
     - `lib.rs:1080, 1082, 1087-1088, 1108, 1118`: `source.blocks[&id]`, `self.workspace.blocks[*id]`, and `floating.blocks.get_mut(&id).expect("drag root exists")` panic if a stale layout hit references a block removed by a concurrent VM update.
     - `input.rs:160` (`self.flyout.workspace.blocks[&block.id].shadow`), `input.rs:567` (`self.workspace.blocks[&id].attrs`), `input.rs:601` (`model.blocks[&block.id].fields`), `input.rs:684` (`&flyout.blocks[&source].fields`) panic on layout/model desync.
   - **Proposed fix:**
     - At entry of drag start (`lib.rs:1071`), extract `let Some(drag_block) = source.blocks.get(&id) else { return; };`; copy descendants via `.filter_map(|d| self.workspace.blocks.get(*d).map(|b| ((*d).to_owned(), b.clone())))`; replace `.expect("drag root exists")` with `if let Some(b) = floating.blocks.get_mut(&id) { b.at = Pos2::ZERO; } else { return; }`.
     - In `input.rs`: replace `L160` with `self.flyout.workspace.blocks.get(&block.id).is_some_and(|b| b.shadow)`, `L567` with `self.workspace.blocks.get(&id)?.attrs...`, `L601` with `let Some(model_block) = model.blocks.get(&block.id) else { return; };`, and `L684` with `if let Some(src_block) = flyout.blocks.get(&source)`.
- **Verification:**
  - Unit tests: (a) `EditProcedure` on a `procedures_definition` with a missing `custom_block` prototype ID; (b) `cleanup_plus` when `layout.scripts` contains an ID absent from `workspace.blocks`; (c) atlas glyph measurement with `f32::INFINITY`/`f32::NAN` and extreme `1e9` ink bounds; (d) `start_drag`/`click_block` with stale block ID — zero panics.

---

## 2. i18n & Full `rw-blocks` RTL Mirroring

### 2.1 Preserve `%{BKY_*}` Keys in `definitions.json` & Expand via `rw_i18n::block_msg`
- **Root-cause discovery (`crates/rw-blocks/tools/generate.mjs:15,32` & `data/definitions.json`):**
  - `generate.mjs` currently loads `reference/scratch-blocks/msg/js/en.js` into `Blockly.Msg` BEFORE evaluating `blocks_vertical/*.js`. When blocks call `jsonInit({ message0: Blockly.Msg.MOTION_MOVESTEPS })`, English text (`"move %1 steps"`) is baked directly into `data/definitions.json`, leaving **0 `%{BKY_*}` tokens** in `definitions.json`!
  - Worse, `PROCEDURES_RETURN` lives in `reference/scratch-blocks/msg/messages.js` (not `en.js`), so `Blockly.Msg.PROCEDURES_RETURN` was `undefined` during generation and `procedures_return` has **no `message0`** in `definitions.json`, rendering as raw `"procedures_return"`!
  - `crates/rw-blocks/src/definitions.rs:267-272`:
    ```rust
    pub fn message(text: &str) -> &str {
        text.strip_prefix("%{BKY_")
            .and_then(|rest| rest.strip_suffix('}'))
            .and_then(|id| MESSAGES.get(id).copied())
            .unwrap_or(text)
    }
    ```
    Never queries `rw_i18n::block_msg()`, only matches whole-string tokens (failing embedded tokens like `"%{BKY_EVENT_WHENFLAGCLICKED}"` or `"%1 %{BKY_...}"`), and returns `&str` instead of `Cow<'_, str>` / `String`.
- **Reference TurboWarp specification:**
  - `reference/scratch-blocks/core/utils.js:replaceMessageReferences(message)` replaces every `/%{BKY_([a-zA-Z0-9_]+)}/g` token by looking up `Blockly.Msg[key]`.
  - `reference/scratch-blocks/msg/messages.js`:
    - `PROCEDURES_RETURN = 'return %1'`
    - `PROCEDURES_TO_REPORTER = 'Change To Reporter'`
    - `PROCEDURES_TO_STATEMENT = 'Change To Stacked Block'`
    - `PROCEDURES_DOCS = 'How to use return'`
    - `PROCEDURE_USED = 'To delete a block definition, first remove all uses of the block'`
    - `DEFAULT_LIST_ITEM = 'thing'`
- **Proposed fix:**
  1. **Update `crates/rw-blocks/tools/generate.mjs` and regenerate `data/definitions.json` + `data/messages.json`:**
     - During block definition capture, bind `Blockly.Msg` to a JS `Proxy({}, { get(_, prop) { return typeof prop === 'string' ? \`%{BKY_${prop}}\` : undefined; } })` so every `Blockly.Msg.FOO` writes `"%{BKY_FOO}"` into `definitions.json` (both `message0..N` and dropdown `options` labels, while leaving canonical option values untouched).
     - Load BOTH `reference/scratch-blocks/msg/messages.js` (baseline defaults, including `PROCEDURES_RETURN`, `PROCEDURES_TO_REPORTER`, `PROCEDURES_TO_STATEMENT`, `PROCEDURES_DOCS`) and `reference/scratch-blocks/msg/js/en.js` (overrides) into `data/messages.json`.
     - Verify `procedures_return` in regenerated `data/definitions.json` has `"message0": "%{BKY_PROCEDURES_RETURN}"` and `"args0": [{"type": "input_value", "name": "VALUE"}]`, and `motion_movesteps` has `"message0": "%{BKY_MOTION_MOVESTEPS}"`.
  2. **Rewrite `definitions::message` (`crates/rw-blocks/src/definitions.rs:267-272`):**
     ```rust
     pub fn block_msg_or<'a>(id: &str, fallback: &'a str) -> Cow<'a, str> {
         if let Some(t) = rw_i18n::block_msg(id) && !t.is_empty() {
             return Cow::Borrowed(t);
         }
         if let Some(t) = MESSAGES.get(id).copied() && !t.is_empty() {
             return Cow::Borrowed(t);
         }
         Cow::Borrowed(fallback)
     }

     pub fn message(text: &str) -> Cow<'_, str> {
         if !text.contains("%{BKY_") {
             return Cow::Borrowed(text);
         }
         let mut out = String::with_capacity(text.len());
         let mut rest = text;
         while let Some(start) = rest.find("%{BKY_") {
             out.push_str(&rest[..start]);
             let after = &rest[start + 6..];
             if let Some(end) = after.find('}') {
                 let key = &after[..end];
                 let resolved = rw_i18n::block_msg(key)
                     .filter(|s| !s.is_empty())
                     .or_else(|| MESSAGES.get(key).copied())
                     .unwrap_or(&rest[start..start + 6 + end + 1]);
                 out.push_str(resolved);
                 rest = &after[end + 1..];
             } else {
                 out.push_str(&rest[start..]);
                 rest = "";
                 break;
             }
         }
         out.push_str(rest);
         Cow::Owned(out)
     }
     ```
  3. **Wire `definitions::message` through every label site:**
     - `crates/rw-blocks/src/layout.rs:725-729`: Call `definitions::message(&row.message)` before parsing `%1..%N` tokens.
     - `crates/rw-blocks/src/definitions.rs:34-50` (`Arg::choices`): Resolve each choice's display label with `definitions::message(&label).into_owned()` while keeping `value` canonical.
     - `crates/rw-blocks/src/layout.rs:820-850` (`resolve_menu_label`): Ensure dropdown display text uses translated choice labels (and fallback for dynamic menus below).
     - `crates/rw-blocks/src/toolbox.rs:756, 772-783` (`dynamic_choices`): Localize display labels while preserving canonical English values for the VM:
       - `"_random_"` → `block_msg_or("MOTION_GOTO_RANDOM", "random position")` (or `MOTION_GLIDETO_RANDOM` / `SENSING_TOUCHINGOBJECT_RANDOM` / etc.)
       - `"_mouse_"` → `block_msg_or("MOTION_GOTO_POINTER", "mouse-pointer")`
       - `"_edge_"` → `block_msg_or("SENSING_TOUCHINGOBJECT_EDGE", "edge")`
       - `"_stage_"` → `block_msg_or("SENSING_OF_STAGE", "Stage")`
       - `"_myself_"` → `block_msg_or("CONTROL_CREATECLONEOF_MYSELF", "myself")`
       - `sensing_of` Stage properties (`backdrop #`, `backdrop name`, `volume`) and Sprite properties (`x position`, `y position`, `direction`, `costume #`, `costume name`, `size`, `volume`) → look up `SENSING_OF_BACKDROPNUMBER`, `SENSING_OF_BACKDROPNAME`, `SENSING_OF_VOLUME`, `SENSING_OF_XPOSITION`, `SENSING_OF_YPOSITION`, `SENSING_OF_DIRECTION`, `SENSING_OF_COSTUMENUMBER`, `SENSING_OF_COSTUMENAME`, `SENSING_OF_SIZE` while preserving canonical English `value`.
       - `sound_sounds_menu` `"record..."` option: use a sentinel value like `"__record__"` (not comparing `label == "record..."` at `widgets.rs:1464,1485`) with localized label `block_msg_or("SOUND_RECORD", "record...")`.
       - `toolbox.rs:496-512`: Replace hardcoded `"thing"` default list item with `block_msg_or("DEFAULT_LIST_ITEM", "thing")`.
     - Localize hardcoded English strings in `widgets.rs`, `widgets/procedure_dialog.rs`, `addon_hooks.rs`, and `special_fields.rs` (`"Duplicate"`, `"Add Comment"`, `"Delete Block"`, `"Delete %1 Blocks"`, `"Undo"`, `"Redo"`, `"Clean up Blocks"`, `"Delete"`, `"Rename variable"`, `"Delete variable"`, `"Make a Block"`, `"OK"`, `"Cancel"`, `"Add an input"`, `"number or text"`, `"boolean"`, `"Add a label"`, `"Run without screen refresh"`, `"For all sprites"`, `"For this sprite only"`, `"Cloud variable (stored on server)"`, `"New variable name:"`, `"New list name:"`, `"New message name:"`, etc.) using `rw_i18n::block_msg` / `rw_i18n::t`.

### 2.2 Invalidate Block Layout & Flyout Caches on Locale Change
- **Current buggy code (`crates/rw-blocks/src/lib.rs:130, 260, 714-752`):**
  - `PaletteSignature` tracks `theme` and block color modes, NOT `rw_i18n::current_locale()`. When the user switches language (or startup applies `?locale=ja`), cached `self.layout`, `self.flyout`, `self.target_cache`, and `self.flyout_fields` retain stale English text.
- **Proposed fix:**
  - Store `last_locale: Option<rw_i18n::Locale>` on `BlocksEditor` (or include `locale: rw_i18n::Locale` inside `PaletteSignature`).
  - In `BlocksEditor::rebuild` (`lib.rs:714-752`):
    ```rust
    let locale = rw_i18n::current_locale();
    if self.last_locale != Some(locale) {
        self.last_locale = Some(locale);
        self.layout_dirty = true;
        self.flyout_dirty = true;
        self.target_cache.clear();
        self.flyout_fields.clear();
    }
    ```
  - **Cross-boundary note (`crates/rw-i18n/src/detect.rs:28-52`):** Ensure `?locale=` / `?lang=` URL query parameters override `localStorage['tw:language']` (and initial `init_locale` does not overwrite URL param), so `verify_batches.mjs` booting with `tw:language='ja'` + `?locale=ja` immediately selects `Locale::Ja`.

### 2.3 Pass `extensionMessages` to `vm.setLocale`
- **Current buggy code:**
  - `web/host.js:247, 410, 478`: `'tw.setLocale'` calls `vm.setLocale(locale, {})` (empty messages object!), so built-in extensions (Pen, Music, Video Sensing, Text to Speech, Translate, Makey Makey, etc.) always render in English even after switching locale.
  - `crates/rw-app/src/lib.rs:100` & `crates/rw-gui/src/menu_bar/settings.rs`: Only pass `[locale.code()]` to `tw.setLocale`.
- **Reference TurboWarp specification:**
  - `reference/scratch-gui/src/reducers/locales.js` & `reference/scratch-vm/src/virtual-machine.js:setLocale(locale, messages)` expects `messages` to be a flat `{ [key]: string }` map of GUI/extension messages for `locale`, which `scratch-vm`'s `format-message` uses to translate extension block names and category names.
  - **Verified data availability:** `crates/rw-i18n/data/gui/keys.bin` already bundles 838 GUI keys across all 80 locales, including **471** extension & `tw.*` keys (`pen.*`, `music.*`, `videoSensing.*`, `text2speech.*`, `translate.*`, `makeymakey.*`, `microbit.*`, `ev3.*`, `boost.*`, `wedo2.*`, `gdxfor.*`, `tw.*`).
- **Proposed fix:**
  1. `crates/rw-i18n/src/table.rs`: Add `pub fn all_messages(&self, locale_index: usize) -> Vec<(&'static str, &'static str)>` iterating all keys in the namespace table and returning non-empty `(key, translated_value)` pairs.
  2. `crates/rw-i18n/src/lib.rs`: Expose `pub fn extension_messages() -> Vec<(&'static str, &'static str)>` reading from the `GUI` namespace for `current_locale()`.
  3. `crates/rw-app/src/lib.rs` (on startup / `ProjectLoaded` / locale init) and `crates/rw-gui/src/menu_bar/settings.rs` (on language change): Build a `serde_json::Map` from `rw_i18n::extension_messages()` and dispatch `Command::Raw { method: "tw.setLocale", args: json!([locale.code(), messages]) }`.
  4. `web/host.js:247, 410, 478`: Update `'tw.setLocale'` handler to accept `(locale, messages)` (both `[locale, messages]` and `{locale, messages}`), call `await vm.setLocale(locale, messages && typeof messages === 'object' ? messages : {})`, and trigger `updateToolbox()` / `emitBlocksInfo()` so extension XML and block JSON immediately refresh in the new locale.
- **Verification:**
  - `b6_blocks_i18n_and_define_return` Part A passes (`?locale=ja` renders Japanese block labels, 0 English labels).
  - Loading the Pen extension in `ja` renders Japanese Pen block text (e.g. `全部消す`, `スタンプ`) and Japanese category label (`ペン`).

### 2.4 Full `rw-blocks` RTL Mirroring (`rw_i18n::is_rtl()`)
- **Current buggy code:**
  - `crates/rw-blocks/src/lib.rs:857-880`: Always places `categories` on the left, `flyout` to its right, `workspace` on the right.
  - `crates/rw-blocks/src/geometry.rs`, `layout.rs`, `connect.rs`, `input.rs`, `widgets.rs`, `widgets/procedure_dialog.rs`: Entirely LTR-only (`x` grows left-to-right, notches/hats/mouths on left, scrollbars & zoom buttons on right, comments open to the right).
- **Reference TurboWarp specification:**
  - `reference/scratch-blocks/core/block_render_svg_vertical.js` (`this.RTL`), `workspace_svg.js`, `flyout_vertical.js`, `toolbox.js`, `scrollbar.js`, `zoom_controls.js`, `scratch_bubble.js`:
    - **Editor layout:** `workspace` on left (`rect.left()..flyout.left()`), `flyout` to its right (`categories.left() - FLYOUT_WIDTH..categories.left()`), `categories` rail on far right (`rect.right() - CATEGORY_WIDTH..rect.right()`). Outer workspace rounded corners mirror to top-left / bottom-left (`nw = 8, sw = 8`). Flyout border line is on `flyout.left()`. Lock icon (`addon_hooks.rs`) mirrors to left side of flyout.
    - **Block geometry & inline layout:**
      - Add `rtl: bool` to `Layout::build` and `Outline`.
      - All block outlines mirror horizontally across `x = size.x / 2.0` (`p.x = size.x - p.x` with polygon winding reversed so earcut / stroke normals remain outward/CCW!).
      - Notches, hat curve (`0..96 wu` from right edge), C-block spine (right side, mouth opens to the left), and reporter/boolean pills mirror automatically once `Outline::mirror_x(width)` is applied to every `Contour`.
      - Row content layout (`layout.rs`): Lay out tokens left-to-right in logical coordinate space `lx ∈ [0, width]`, then mirror every placed item's local X coordinate in RTL: `placed_x = width - (lx + item_w)` for rects/inputs/fields/icons and `text_x = width - lx` with `Align::Right` (or left-edge `width - (lx + text_w)`).
      - Child block attachment offsets (`next`, `inputs`, `ports` in `layout.rs` & `connect.rs`): In RTL, blocks anchor by their **top-right corner** (matching Blockly's `xy` origin in RTL) or keep top-left `at` while computing `port.point.x = block.at.x + block.size.x - local_port_x` and aligning snapped children so right edges align (`child.at.x = parent_port.x - child_port_offset_from_left`). Keeping top-left `block.bounds` in Rust and mirroring every local port X (`size.x - lx`) keeps hit-testing, culling, and `Rect` math invariant while matching Blockly pixel-for-pixel!
      - Icons with `flip_rtl` (`repeat.svg`, `rotate-left.svg`, `rotate-right.svg`): Flip horizontal UVs (`u: 1.0 -> 0.0`) when `rtl == true`.
    - **Chrome & Widgets (`input.rs`, `widgets.rs`, `procedure_dialog.rs`):**
      - Workspace vertical scrollbar sits on the **left** edge of `workspace`; flyout scrollbar sits on the **left** edge of `flyout`.
      - Zoom controls (`zoom_buttons`) sit at bottom-left of `workspace`.
      - Flyout block alignment: right-align blocks inside flyout (`x = flyout_w - FLYOUT_MARGIN - block.size.x`, checkboxes to the right of reporter blocks at `x = flyout_w - CHECKBOX_MARGIN`).
      - Comments: collapse/delete icons swap left/right in header; newly attached comments spawn to the **left** of the block (`block.at.x - comment.size.x - 40.0`).
      - Context menus & dropdowns right-align text (`Align2::RIGHT_CENTER`) and anchor on the right edge when appropriate.
      - `procedure_dialog.rs`: Mirror preview block, input pill order, and button row (`OK` / `Cancel`).
- **Verification:**
  - Boot with `?locale=ar` or `?locale=he`: verify categories rail is on right (`x > 1200`), flyout is left of rail, blocks have notches/hats on right edge, `repeat.svg` is mirrored, zoom buttons are bottom-left, and dragging a block from flyout to workspace snaps cleanly without offset drift.

---

## 3. Geometry, Overlays & Visual Fidelity

### 3.1 `procedures_definition` 1-Row Inline `custom_block`
- **Current buggy code (`crates/rw-blocks/src/layout.rs:754-768, 987-1028`, `geometry.rs:52-62, 160-163, 522-525`):**
  - `layout.rs:754-768` treats `custom_block` (`InputKind::Statement` in `definitions.json`) as a normal C-block mouth row, splitting `"define %1"` into **2 stacked rows**: a 48 wu label row `"define"` on top of a `proto.height + 16` statement row (`112 wu` total; `> 118 px` with `procedures_return` at `0.675` zoom — causing 59% visual diff and overlapping/bloated height that fails `verify_batches.mjs` `55..=108 px`).
- **Reference TurboWarp specification (`reference/scratch-blocks/core/block_render_svg_vertical.js:154-166, 802-880, 1344-1370, 1597-1640`):**
  - Constants (`GRID_UNIT = 4.0`):
    - `DEFINE_HAT_CORNER_RADIUS = 20.0` (top rounded corners rise `-20.0 wu` above `y = 0`).
    - `DEFINE_BLOCK_PADDING_RIGHT = 8.0` (`2 * GRID_UNIT`).
    - `MIN_STATEMENT_INPUT_HEIGHT = 24.0` (`6 * GRID_UNIT`), `SEP_SPACE_X = 8.0`, `EDGE_SHAPE_WIDTH = 8.0`.
  - `procedures_definition` renders `"define"`, the `custom_block` (`procedures_prototype`), and any trailing localized label (e.g. Japanese `"%1 を定義"`) on a **single inline row** inside a `DefineHat` body (NO C-block mouth cutout!):
    1. Top outline: left arc `(0, 0)` rising to `(20, -20)` (`DefineHat` top curve), horizontal top edge at `y = -20` to `(width - 20, -20)`, right arc down to `(width, 0)`. (For `Outline::bounds()`, `min.y = -20.0`.)
    2. Row contents at `y = 0..body_h`:
       - Leading label `"define"` (if non-empty): `x = PADDING` (`8.0`), vertically centered at `cy = body_h * 0.5`.
       - `statement_edge = if has_leading_label { PADDING + leading_w + SEP_SPACE_X } else { PADDING }`.
       - `procedures_prototype` child placed at `vec2(statement_edge, proto_y)` where `proto_y = ((body_h - proto_vis_h) * 0.5).max(8.0)` — specifically in Blockly (`renderDefineBlock_`), the prototype starts at `y = 0` relative to the define row's inner top (`y = 0` after the `-20` hat top!), with `proto_h = proto.stack_height` (note: prototype has NO bottom notch in visual height; its pill height is `48 wu` with `4 wu` top/bottom padding → `body_h = proto.body_height.max(48.0) + 16.0` or `proto.body_height + 12.0` so visual total height from `-20` to `body_h` is `~76 wu`, i.e., `~51 px` at `0.675` zoom!).
       - Let's verify exact Blockly math (`block_render_svg_vertical.js:1348-1365, 1605-1635`):
         - `row.height` for a `Statement` row containing `procedures_prototype` (height `48 wu` including its `8 wu` bottom notch, or `40 wu` body): `statement_h = proto.stack_height - NOTCH_HEIGHT` (`= 40 wu`), `renderDefineBlock_` adds `3 * GRID_UNIT` (`12 wu`) at bottom + `1 * GRID_UNIT` (`4 wu`) top offset = `56 wu` body height (`y = 0..56`), plus `-20 wu` hat top = **`76 wu` total visual height**.
         - Stacked with `procedures_return` (`48 wu` body): `76 + 48 = 124 wu` × `0.675` zoom = **`83.7 px`** (right in the middle of `verify_batches.mjs`'s `55..=108 px` assertion!).
       - Trailing label (for locales like Japanese `"%1 を定義"`): placed at `x = statement_edge + proto.stack_width + SEP_SPACE_X`, vertically centered at `cy = body_h * 0.5`.
       - Total width: `statement_edge + proto.stack_width + (if has_trailing { SEP_SPACE_X + trailing_w } else { 0.0 }) + DEFINE_BLOCK_PADDING_RIGHT`.
    3. Bottom edge at `y = body_h`: standard stack bottom notch (`NOTCH_OFFSET_LEFT`, `NOTCH_HEIGHT = 8.0`) where the next block attaches at `y = body_h`.
    4. Prototype child (`procedures_prototype`) renders with `Shape::Reporter` / `DefinePrototype` rounded pill (`corner_radius = 4.0` or `20.0` matching `block_render_svg_vertical.js` — specifically `procedures_prototype` has `outputShape = OUTPUT_SHAPE_ROUND` / `CornerRadius = 4` with `colourPrimary = #FF6680`, `colourTertiary = #FF3355`, `next = None`, `previous = None`).
- **Proposed fix:**
  - In `crates/rw-blocks/src/layout.rs`: Add a dedicated branch in `measure_block` / `layout_rows` when `block.opcode == "procedures_definition"`. Parse `definitions::message(&def.rows[0].message)` around `%1` into `(leading_text, trailing_text)` (handling RTL and locales like Japanese where `%1` comes first). Measure `custom_block` child once, compute single-row `body_h` and `width` as above, record `Shape::DefineHat` with `mouths: Vec::new()`, and place `custom_block` at `vec2(statement_edge, 4.0)`.
  - In `crates/rw-blocks/src/geometry.rs:52-62, 160-163`: Verify `Shape::DefineHat` top arc uses `DEFINE_HAT_CORNER_RADIUS = 20.0`, `Outline::bounds()` returns `min.y = -20.0`, and `next` notch sits cleanly at `y = body_h` with zero mouth cutout.
- **Verification:**
  - `b6_blocks_i18n_and_define_return` Part B asserts pink stack height in `55..=108 px` and zero overlap between `"define"` and prototype pill.
  - Unit test for both English `"define %1"` and Japanese `"%1 を定義"`.

### 3.2 `VISUAL_REPORT` Multiline, Wrap, `min_width 50`, Caret, Shadow & Flyout Support
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:296-324`):**
  - Truncates text at 120 chars with `'…'` (`L300-304`).
  - Hardcodes single-line height `24.0`, no `min-width: 50`, no wrapping, no caret arrow, no drop shadow.
  - Only looks up `self.layout.block(id)` (`L297`) and paints into `wp` (clipped to `workspace`), so clicking a reporter in the flyout NEVER shows a value bubble!
- **Reference TurboWarp specification (`reference/scratch-blocks/core/workspace_svg.js:1092-1109`, `dropdowndiv.js:140-260`, `css.js:239-247, 346-354`):**
  - `.blocklyDropDownContent` / `.valueReportBox`:
    - `min-width: 50px`, `max-width: 300px`, `max-height: 200px`, `padding: 4px 8px` (or `5px 8px`), `border-radius: 4px`, `font-size: 12px`, `white-space: pre-wrap`, `word-wrap: break-word`, `text-align: center`, scrollable vertically if content exceeds `200px`.
    - Caret (`DropDownDiv.ARROW_SIZE = 16`, rotated 45° square overlapping the box edge by `1px`, filled `valueReportBackground` with `1px` `valueReportBorder` on the two outer edges).
    - Drop shadow: `0 0 8px 1px dropDownShadow` (`rgba(0,0,0,0.3)`), approximated cleanly with 3 concentric rounded-rect shadow passes.
    - Vertical offset `PADDING_Y = 12..20px` below the block; flips above the block if `box.bottom() > outer.bottom() - 8.0`, and clamps `box.x` inside `outer.x_range().shrink(8.0)` while keeping the caret pointed at `anchor.x`.
- **Proposed fix:**
  - Move `VISUAL_REPORT` painting **after** both workspace and flyout passes, painting on `painter` (clipped to `outer`, NOT `wp`).
  - Look up `id` in `self.layout.block(id)` using workspace `view`, OR fallback to `self.flyout.layout.block(id)` using `self.flyout_view(flyout)`!
  - Remove the 120-character truncation. Wrap text with `rw_theme::text::layout(ui.ctx(), text, TextStyle::gui(12.0), Overflow::Wrap(284.0))` (supporting explicit `\n` and long unbroken words).
  - Compute `box_w = (galley.size().x + 16.0).clamp(50.0, 300.0)` and `box_h = (galley.size().y + 10.0).clamp(24.0, 200.0)`. If `galley.size().y + 10.0 > 200.0`, clip and render inside an interactive `egui::ScrollArea::vertical()` overlay.
  - Paint drop shadow, rounded box (`4.0`), 16px rotated caret pointing to `anchor`, and centered text.
- **Verification:**
  - Click a short reporter (`"0"`): bubble width is `>= 50px` with caret and shadow.
  - Click a 400-char reporter with newlines: wraps up to `300px` wide without `'…'` truncation, capped at `200px` tall.
  - Click a reporter directly in the flyout (e.g., `x position` or `my variable`): bubble appears cleanly over the flyout!

### 3.3 `ScriptGlow` vs `BlockGlow` (`colourSecondary`)
- **Current buggy code (`crates/rw-blocks/src/lib.rs:288, 555-557`, `widgets.rs:210-227`):**
  - `Event::ScriptGlow` and `Event::BlockGlow` BOTH mutate the same `self.highlights: BTreeSet<Id>`, and `widgets.rs:210-227` draws the exact same yellow `4.0` stroke around ONLY the single block `id` — so:
    1. `ScriptGlow` only outlines the top hat/block instead of glowing the entire running stack.
    2. `BlockGlow` draws a yellow outline instead of flashing the block's `colourSecondary` fill.
- **Reference TurboWarp specification (`reference/scratch-blocks/core/block_svg.js:225-244`, `block_render_svg_vertical.js:525-535`, `inject.js:133-147`):**
  - `glowStack(isGlowingStack)`: Applies SVG filter `#blocklyStackGlowFilter` (`feMorphology dilate radius=4`, `feFlood flood-color="#FFF200"`, `feGaussianBlur stdDeviation=1`) to the **entire root `<g>` stack** (every block in `descendants(id)`).
  - `glowBlock(isGlowingBlock)`: Sets `isGlowingBlock_` and updates `svgPath_` fill to `this.getColourSecondary()` (`measure.colors[1]`), NOT a yellow border!
- **Proposed fix:**
  - Replace `highlights: BTreeSet<Id>` in `BlocksEditor` (`lib.rs:288`) with:
    - `script_glows: BTreeSet<Id>` (updated by `Event::ScriptGlow { id, active }`).
    - `block_glows: BTreeSet<Id>` (updated by `Event::BlockGlow { id, active }`).
    - Clear both on `Event::ProjectLoaded` and target switch.
  - **`ScriptGlow` rendering (`widgets.rs:210-227`):**
    - For each `root_id` in `self.script_glows`, iterate `self.workspace.descendants(root_id)`.
    - Draw the glow **behind** the workspace blocks (or as a dedicated pre-pass before `render::draw` / behind each glowing stack): for every block in `descendants(root_id)`, draw two soft expanded filled/stroked passes of its outline in `palette.get("stackGlow")` (`#FFF200`): outer `8.0 * zoom` at alpha `0.35`, inner `4.0 * zoom` at alpha `0.85` (using outer-only hull or painting BEFORE the block fills so internal seams between stacked blocks are completely covered by the blocks' own fills!).
  - **`BlockGlow` rendering:**
    - Pass `&self.block_glows` into `render::draw` (or paint an overlay pass): for any block `id` in `block_glows`, override its fill color with `measure.colors[1]` (`colourSecondary`) — either via a dynamic tiny `OverlayBatch` or a per-block color override / re-painting the single block's solid fill mesh with `colors[1]` before Pass 3 text. (Zero full-layout rebuild needed!)
- **Verification:**
  - Start a multi-block script with `forever { wait 1 secs }`: yellow `#FFF200` halo surrounds the ENTIRE stack, not just the hat block, with no yellow stripes between internal blocks.
  - Trigger `BLOCK_GLOW_ON` on a single block: only that block fills with its `colourSecondary` without yellow halo.

### 3.4 Analytic 1px Stroke AA / Sub-Pixel Border Clamp
- **Current buggy code (`crates/rw-blocks/src/geometry.rs:253-280, 699-760`, `blocks.wgsl:38-45`):**
  - `triangulate_stroke_ring` builds fixed `1.0 wu` stroke quads in world coordinates. At default `0.675` zoom (`dpr = 1`), `1.0 wu` is `0.675` physical pixels wide — without MSAA, horizontal/vertical/curved borders drop out or shimmer.
- **Reference TurboWarp specification:**
  - Browser SVG `stroke-width: 1px` with `shape-rendering: auto` anti-aliases every border smoothly and never drops out below 1px.
- **Proposed fix:**
  - Expand `SolidVertex` in `blocks.wgsl` and `render.rs` (or add a dedicated `StrokeVertex` in the same pipeline with `extrude: [f32; 2]` and `aa_dist: f32`):
    - Each stroke segment emits 3 parallel strips along the mitered normal `n` (inner AA fringe `[-half - aa, -half]` alpha `0 -> a`, core `[-half, +half]` alpha `a`, outer AA fringe `[+half, +half + aa]` alpha `a -> 0`).
    - Pass `view.ppp` (`pixels_per_point`) in the uniform buffer (`blocks.wgsl:1-14`) and compute in `vs_main`:
      ```wgsl
      let px_per_wu = view.zoom * view.ppp;
      let world_half = max(0.5, 0.5 / px_per_wu);
      let world_aa = 0.75 / px_per_wu;
      ```
      Displace stroke vertices along `in.normal` by `in.core_sign * world_half + in.aa_sign * world_aa`.
    - Because expansion happens in the vertex shader, **zero CPU mesh rebuild** is needed on zoom changes, and every border stays crisp, anti-aliased, and at least 1 physical pixel wide at every zoom level (`0.3x..3.0x`) and DPR (`1x`/`2x`).
- **Verification:**
  - Visual screenshot diff at `zoom = 0.675` (`dpr = 1`) and `zoom = 0.3`: zero broken/missing border segments on rounded reporters, booleans, hats, and stack blocks.

### 3.5 Extension Separator (`40/36 wu`) & `+4 wu` Icon Clearance
- **Current buggy code (`crates/rw-blocks/src/layout.rs:1134-1148`):**
  - Hardcodes vertical separator height to `24.0 wu` and color to `colors[2]` (`colourTertiary`).
  - Does not shift the first `field_image` down `+4.0 wu` on extension blocks with a top notch (`shape.previous()`).
- **Reference TurboWarp specification (`reference/scratch-blocks/core/block_render_svg_vertical.js:149, 726-739`, `field_vertical_separator.js:81`):**
  - `ICON_SEPARATOR_HEIGHT = 10 * GRID_UNIT = 40.0 wu`.
  - On extension **hat** blocks (`!shape.previous() && shape.next()`), bottom of separator moves up by `1 * GRID_UNIT` → `height = 36.0 wu` (spanning `cy - 20.0 .. cy + 16.0`).
  - Separator stroke color is `this.sourceBlock_.getColourSecondary()` (`colors[1]`), stroke width `1.0 wu`.
  - On extension blocks with a top notch (`shape.previous()`), the extension icon (`field_image` at index 0) is shifted down by `+4.0 wu` (`1 * GRID_UNIT`) so it clears the notch dip (`y = cy - size.y * 0.5 + 4.0`).
- **Proposed fix:**
  - Update `layout.rs:1134-1148`:
    - Separator height: `if is_hat { 36.0 } else { 40.0 }` (top at `cy - 20.0`, bottom at `cy + if is_hat { 16.0 } else { 20.0 }`).
    - Separator color: `measure.colors[1]` (`colourSecondary`).
    - First `field_image` when `def.extension && shape.previous()`: offset `y += 4.0`.
- **Verification:**
  - Load Pen/Music extension: compare extension icon + vertical separator line against TurboWarp reference screenshot at `1280×720` (`40 wu` on stack blocks, `36 wu` on hat blocks, `colourSecondary` color, no notch-icon overlap).

### 3.6 Soft Unified Drag Shadow
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:499-513`):**
  - Iterates every block in `drag.layout` and paints `painter.add(Shape::closed_line(..., Stroke::new(5.0, Color32::from_black_alpha(52))))`, producing harsh dark double-seams between stacked blocks and inside embedded reporters.
- **Reference TurboWarp specification (`reference/scratch-blocks/core/inject.js:107-124`):**
  - `#blocklyDragShadowFilter`: `feGaussianBlur stdDeviation=2.5`, `feOffset dx=2 dy=4`, `feFlood flood-color=#000000 flood-opacity=0.18` applied once to the composite `<g class="blocklyDragging">` group.
- **Proposed fix:**
  - Replace the per-block `closed_line` loop in `widgets.rs:499-513` with a soft unified filled shadow pass behind `drag.layout`:
    - Render `drag.layout`'s solid block fills (no strokes) into a shadow pass offset by `(2.0, 4.0)` in screen px using 3 feathered offset taps (or shader shadow color override on the existing `drag` GPU draw call: offset `(2,4) + (-2,-2), (+2,-2), (0,+2)` at `alpha = 0.06` each, total `~0.18`, or render `drag.layout` silhouettes at `offset + (2.0, 4.0)` with `Color32::from_black_alpha(18)` across a 3-tap soft offset before `render::draw` paints the real blocks on top). Because blocks paint opaque on top, internal stacked seams are hidden under the stack itself!
- **Verification:**
  - Drag a 3-block stack with nested reporters: smooth soft drop shadow appears beneath the outer silhouette with zero dark seams between blocks.

### 3.7 Hat `Outline::bounds()` `-16.5`
- **Current buggy code (`crates/rw-blocks/src/geometry.rs:52-62`):**
  - `Outline::bounds()` uses `-HAT_HEIGHT` (`-16.0`), whereas the cubic Bézier `c 25,-22 71,-22 96,0` peaks at `y = -16.5` (already asserted in unit test `geometry.rs:918`), clipping the top `0.5 wu` of every hat block's top stroke and causing frustum-cull / bounding-box under-estimation.
- **Proposed fix:**
  - Add `pub const HAT_PEAK: f32 = 16.5;` in `geometry.rs` and use `-HAT_PEAK` in `Outline::bounds()` for `Shape::Hat`.
- **Verification:**
  - Unit test in `geometry.rs` asserts `outline.bounds().min.y <= actual_min_vertex_y` for every `Shape` variant (`Hat`, `DefineHat`, `Stack`, `Reporter`, `Boolean`, `Cap`, `EventHat`).

### 3.8 Physical-Size SVG Block Icons & Text Baseline Calibration
- **Current buggy code:**
  - `crates/rw-blocks/src/render.rs:1505-1519` (`paint_media`): Calls `load_for_size(ctx, rect.size())` using CSS logical pixels instead of physical pixels, producing blurry block SVGs (`green-flag.svg`, `repeat.svg`, extension icons) on Retina/DPR=2 displays and zoomed-in workspaces.
  - `crates/rw-blocks/src/render.rs:1181-1191` & `blocks.wgsl:122-125`: Computes vertical text placement using DOM box `height * 0.5` and asymmetric shader snap `floor(px + vec2(0.25, 0.5001))`, shifting text `~0.5–1.5 px` vertically relative to Chromium SVG `dominant-baseline="central"`.
- **Reference TurboWarp specification:**
  - `reference/scratch-blocks/core/block_render_svg_vertical.js`: SVG `<text dominant-baseline="central" y="0">` centers on `(actualBoundingBoxAscent - actualBoundingBoxDescent) * 0.5` (middle of glyph ink/cap-height), rendered crisp at native device DPR.
- **Proposed fix:**
  - `render.rs:1510`: Pass physical pixel size `let phys = (rect.size() * painter.pixels_per_point()).ceil().max(Vec2::splat(1.0));` via `egui::SizeHint::Size(phys.x as u32, phys.y as u32)` (or `load_for_size` with `phys`).
  - `render.rs:1181-1191` & `crates/rw-theme/src/text/web.rs`: Measure and return font ascent/descent (or `actualBoundingBoxAscent`/`actualBoundingBoxDescent` / `fontBoundingBoxAscent`) from `CanvasRenderingContext2D::measureText`, set `ctx.set_text_baseline("middle")` (matching SVG `dominant-baseline="central"` within `< 0.25 px`), and replace asymmetric `floor(px + vec2(0.25, 0.5001))` in `blocks.wgsl:124` with symmetric `round(px)`.
- **Verification:**
  - Pixel-diff against TurboWarp `1280×720` baseline shows tighter vertical alignment on block labels and sharp `green-flag.svg` / `repeat.svg` at `dpr = 1` and `dpr = 2`.

---

## 4. GPU Text Atlas & Hot-Loop Performance

### 4.1 Tile / Chunk Strings Wider Than `atlas_w - 4`
- **Current buggy code (`crates/rw-blocks/src/render.rs:1127-1129`):**
  ```rust
  if w > atlas_w - 4 || h > atlas_h - 4 {
      continue;
  }
  ```
  Any text field or label wider than `2044` physical pixels (e.g., long string literal in `say [...]` or zoomed-in text) is **silently dropped and rendered completely blank**!
- **Proposed fix:**
  - Introduce `chunk_label_for_atlas(text, style, scale, max_w)`:
    - If measured physical width `<= atlas_w - 16`, emit a single `TextChunk { text, x_offset_wu: 0.0 }`.
    - Otherwise split `text` along Unicode grapheme / char boundaries into maximal chunks whose measured physical width is `<= atlas_w - 16`, tracking cumulative `x_offset_wu` from each chunk's advance width.
  - Pack each chunk independently in the atlas and emit adjacent textured quads `(world_pos.x + chunk.x_offset_wu, world_pos.y)` into the same script's text index range.
  - Clamp `h` safely (if a giant single-line font ever exceeds `atlas_h - 4`, downscale its raster scale `raster_scale = (atlas_h - 8) / unscaled_h` and scale the quad back up instead of dropping it).
- **Verification:**
  - Unit + Playwright test: inject `looks_say` with a 500-character string and zoom to `2.0x` — entire string renders continuously without disappearing.

### 4.2 Restart Full `needed` Allocation on `atlas.reset()`
- **Current buggy code (`crates/rw-blocks/src/render.rs:1153-1165`):**
  ```rust
  let Some((x, y)) = atlas.alloc(w, h) else {
      atlas.reset();
      atlas.alloc(w, h)
  };
  ```
  When the atlas fills up mid-loop while packing `needed`, calling `atlas.reset()` wipes out all entries already packed earlier in the same `needed` batch! Those earlier labels point to overwritten/blank atlas UVs.
- **Proposed fix:**
  - Wrap the `needed` packing loop in a retry loop:
    ```rust
    let mut did_reset = false;
    'pack: loop {
        pending.clear();
        for key in &needed {
            let Some((x, y)) = atlas.alloc(key.w, key.h) else {
                if did_reset {
                    // Truly more unique strings in one frame than fit in a single 2048x2048 atlas;
                    // flush current page or skip overflow safely without corrupting packed entries.
                    break 'pack;
                }
                atlas.reset();
                did_reset = true;
                continue 'pack;
            };
            pending.push((key, x, y));
        }
        break 'pack;
    }
    ```
  - Also invalidate any other `TextBatch` referencing the same `atlas` generation (`atlas_gen: u64` incremented on `atlas.reset()`) so stale workspace/flyout batches rebuild their UVs on the next frame instead of displaying garbled glyphs.
- **Verification:**
  - Unit test: pack enough distinct long labels to trigger `atlas.reset()` mid-batch and assert every `needed` key resolves to its own non-overlapping rect in the final atlas.

### 4.3 Frustum-Cull Pass 3 Text
- **Current buggy code (`crates/rw-blocks/src/render.rs:735-764`):**
  - Pass 1 (solid fills) and Pass 2 (borders) frustum-cull scripts using `visible_script_ids`, but Pass 3 (text) unconditionally calls `rpass.draw_indexed(0..tbatch.index_count, 0, 0..1)`, submitting all 25,000+ text quads on huge projects even when only 5 scripts are on screen!
- **Proposed fix:**
  - Record `script_index_ranges: Vec<Range<u32>>` in `TextBatch` alongside `SolidBatch::script_index_ranges` during batch upload (preserving script order `0..layout.scripts.len()`).
  - In `PaintWorkspace` (`render.rs:735-764`), compute coalesced `visible_text_ranges: Vec<Range<u32>>` from `visible_script_ids` (skipping `skip_script`!), merging contiguous ranges so adjacent visible scripts issue a single draw call.
  - In Pass 3, iterate `for range in &visible_text_ranges { rpass.draw_indexed(range.clone(), 0, 0..1); }`.
- **Verification:**
  - Benchmark on large workspace (`02-blocks-bench` / 15k blocks): Pass 3 index count scales with visible scripts, not total project size.

### 4.4 Debounce Atlas Re-Raster During Wheel Zoom + `copy_external_image_to_texture`
- **Current buggy code:**
  - `crates/rw-blocks/src/render.rs:534-566`: Immediately re-rasterizes the text atlas whenever `zoom * ppp` changes by more than a small threshold, causing repeated multi-millisecond `Canvas2D` + `getImageData` stalls on every wheel-zoom tick.
  - `crates/rw-theme/src/text/web.rs:266-332`: Reads back pixels via `ctx.get_image_data(...)` (CPU-GPU stall) and copies them back to WebGPU via `queue.write_texture(...)`.
- **Proposed fix:**
  1. **Zoom debounce (`render.rs:534-566`):**
     - Track `last_requested_scale: f32` and `scale_changed_at: f64` (`ctx.input(|i| i.time)`) on `TextBatch`.
     - If an existing `TextBatch` is valid for the current `layout_revision`, keep drawing it (linear filtering scales cleanly during the gesture!) while `now - scale_changed_at < 0.12` (120 ms) UNLESS `scale_ratio > 2.0 || scale_ratio < 0.5`.
     - Request a repaint after `120 ms` (`ctx.request_repaint_after(Duration::from_millis(125))`) so once wheel zoom stops, the crisp native-resolution atlas rasterizes once.
  2. **Zero-readback GPU upload (`crates/rw-theme/src/text/web.rs` & `render.rs`):**
     - Add `pub fn rasterize_atlas_canvas(width: u32, height: u32, draws: &[AtlasDraw]) -> Option<web_sys::HtmlCanvasElement>` in `crates/rw-theme/src/text/web.rs` reusing the scratch 2D canvas without calling `get_image_data`.
     - On `wasm32`, when uploading to `wgpu::Texture` on WebGPU backend (not downlevel/WebGL2 where `copy_external_image_to_texture` may be unsupported, or check `adapter.get_info().backend == wgpu::Backend::BrowserWebGpu`), call:
       ```rust
       queue.copy_external_image_to_texture(
           &wgpu::CopyExternalImageSourceInfo {
               source: wgpu::ExternalImageSource::HTMLCanvasElement(canvas),
               origin: wgpu::Origin2d::ZERO,
               flip_y: false,
           },
           wgpu::CopyExternalImageDestInfo {
               texture: &atlas.texture,
               mip_level: 0,
               origin: wgpu::Origin3d { x: region_x, y: region_y, z: 0 },
               aspect: wgpu::TextureAspect::All,
               color_space: wgpu::PredefinedColorSpace::Srgb,
               premultiplied_alpha: true,
           },
           wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
       );
       ```
     - Keep `get_image_data` + `queue.write_texture` as the fallback path for WebGL2 / native builds.
- **Verification:**
  - Wheel-zoom smoothly 10 ticks in 200 ms: at most 1 atlas re-raster fires after settling, and WebGPU trace shows zero `getImageData` calls on the hot path.

### 4.5 Stop 10 Hz Flyout Rebuild During `state.running`
- **Current buggy code (`crates/rw-blocks/src/toolbox.rs:76-96`, `crates/rw-blocks/src/lib.rs:726-751`):**
  - `Defaults::new` reads `target.costumes.get(target.current_costume)`, so any running project animating costumes mutates `Defaults` every 100 ms (`targets` event cadence), triggering a full `Flyout::build` + GPU re-upload at 10 Hz!
  - In addition, Motion `(x, y)` updates should not trigger a full `Flyout::build` (see §6.6).
- **Proposed fix:**
  1. Fix `Defaults::new` (`toolbox.rs:78-94`) to use `.last()` instead of `current_costume` / `.first()` (see §9.4 — matches TurboWarp `blocks.jsx:448-459` AND eliminates costume-animation churn!).
  2. In `BlocksEditor::rebuild` (`lib.rs:726-751`): Only mark `flyout_dirty` on structural changes (target change, costume/sound list add/remove/rename, variable/list/procedure add/remove/rename, extension XML change, locale/palette/theme change, `procedure_returns_enabled` change). During `state.running`, NEVER rebuild the full flyout solely for runtime sprite `x`/`y`/costume-index ticks; update Motion `(x, y)` shadow fields in-place when idle or throttled (see §6.6).
- **Verification:**
  - Run a project with `forever { next costume; move 1 steps }`: `Flyout::build` invocation counter stays `0` during playback.

### 4.6 `skip_script` + `translate_script` on Drag (Zero-Rebuild Dragging)
- **Current buggy code (`crates/rw-blocks/src/lib.rs:1101-1122`, `input.rs:256-269, 495-546`):**
  - Picking up a root script removes it from `self.workspace` and sets `self.layout_dirty = true`, triggering a full `Layout::build` of all scripts (e.g. 15,936 blocks!) on drag start AND again on open-workspace drop.
- **Proposed fix:**
  - Add `hidden_script: Option<usize>` to `Drag` (`lib.rs:119-128`).
  - **On root-script drag start (`parent_of(&id).is_none() && !single`):**
    - Look up `script_idx = self.layout.script_index_of(&id)`.
    - Build `drag.layout` for ONLY the dragged script (takes `< 0.1 ms`), store `drag.hidden_script = script_idx`, and DO NOT mark `self.layout_dirty = true`!
    - Pass `skip_script = self.drag.as_ref().and_then(|d| d.hidden_script)` to `render::draw` (both Solid Pass 1/2 and Text Pass 3 skip that `script_idx`).
  - **On open-workspace drop (`snap.is_none()` and `drag.hidden_script == Some(idx)`):**
    - Update `self.workspace.blocks[&drag.root].at = final_at`, call `self.layout.translate_script(idx, delta)` (updating block bounds, ports, script bbox, and spatial index in `O(script_len)` — plus translating that script's vertex/uniform or updating `self.layout_dirty` ONLY if GPU buffer cannot translate per-script, OR storing per-script translation offset / fast surgical buffer patch for `script_idx`'s vertex slice!).
    - Even simpler GPU fast-path: `SolidBatch` and `TextBatch` already store vertex ranges per script; add `render::translate_script_vertices(queue, batch, script_idx, delta)` (or `queue.write_buffer` on just that script's slice, `< 0.05 ms`!) so dragging a root script on a 15k-block workspace does **zero** full `Layout::build` and **zero** full GPU rebuild on both pickup and drop!
  - Fall back to `self.layout_dirty = true` only when detaching a child block (`parent.is_some()`), detaching a single block (`single`), deleting, or snapping onto another block (`snap.is_some()`).
- **Verification:**
  - Dragging a 5-block root script in a 10,000-block project runs in `< 2 ms` on both pickup and open-workspace drop (`Layout::build` count = 0).

---

## 5. Procedures (My Blocks)

### 5.1 Hide `Duplicate` on `procedures_definition`
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:830-832`):**
  - Only excludes `"procedures_prototype"` from showing `"Duplicate"`, allowing users to duplicate `procedures_definition` (creating illegal duplicate definitions with the same `proccode`).
- **Reference TurboWarp specification (`reference/scratch-blocks/blocks_vertical/vertical_extensions.js:186-190`):**
  - `procedures_definition` and `procedures_prototype` are both non-duplicable (`contextMenu` omits `"Duplicate"`).
- **Proposed fix:**
  - Update `widgets.rs:830-832`: exclude both `"procedures_prototype"` and `"procedures_definition"` from the `"Duplicate"` menu item (and guard `Ctrl+C` / `Cmd+C` copy or ignore pasting a `procedures_definition` onto a workspace that already has the same `proccode` or match Blockly where `procedures_definition` isn't duplicated).
- **Verification:**
  - Right-click `procedures_definition`: `"Duplicate"` is absent; `"Edit"`, `"Add Comment"`, `"Delete Block"` are present.

### 5.2 Update `argument_reporter_*` in `define` Body on Argument Rename
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:2283-2427`):**
  - Editing a custom block's argument names updates `procedures_prototype` and `procedures_call` mutations, but leaves `argument_reporter_string_number` / `argument_reporter_boolean` blocks inside the `procedures_definition` stack with stale `VALUE` names!
- **Reference TurboWarp specification (`reference/scratch-blocks/blocks_vertical/procedures.js:784-825`):**
  - Before mutating the prototype, record `old_args: Vec<(arg_id, old_name)>`.
  - After editing, build `renames: Vec<(old_name, new_name)>` for every `arg_id` still present whose name changed.
  - Walk all non-shadow descendants of the enclosing `procedures_definition` whose opcode is `"argument_reporter_string_number"` or `"argument_reporter_boolean"`.
  - Use **two-phase replacement** (first match each reporter's current `VALUE` against `old_name` and record `(block_id, new_name)`, then apply all updates) so swapping two argument names `a <-> b` does not collide!
  - Emit VM `change` events (`element: "field", name: "VALUE"`) for each renamed reporter block.
- **Proposed fix:**
  - Implement the two-phase rename in `widgets.rs:2283-2427` right after applying the prototype mutation, emitting the diff through the normal `commit` / `diff` pipeline so undo/redo also restores the old reporter names atomically.
- **Verification:**
  - Create `define foo (a) (b)` with `say (a)` and `think (b)` inside; edit to rename `a -> b`, `b -> a` (swap); verify `say (b)` and `think (a)` both updated cleanly and undo restores `a` and `b`.

### 5.3 Emit `move` for Removed Shadows on Mutation
- **Current buggy code (`crates/rw-blocks/src/model.rs:864-875`):**
  - When a `procedures_prototype` or `procedures_call` mutation removes an argument input (deleting its shadow block while the parent block remains in `after.blocks`), `diff()` suppresses or omits the unplug `move` event for the removed shadow before `delete`, leaving a dangling input reference in `scratch-vm`'s `blocks._blocks[parentId].inputs`.
- **Reference TurboWarp specification (`reference/scratch-vm/src/engine/blocks.js:deleteBlock` / `moveBlock`):**
  - Before deleting a child/shadow block whose parent still exists in `after.blocks`, unplugging it (or ensuring `change` mutation precedes/accompanies input cleanup) keeps `parent.inputs` consistent in `scratch-vm`.
- **Proposed fix:**
  - In `crates/rw-blocks/src/model.rs:864-875`: When a block `id` is deleted (`!after.blocks.contains_key(id)`) AND its old parent `old_parent` STILL exists in `after.blocks` AND `after.blocks[old_parent]` no longer references `id` (or its shadow slot was removed), emit an unplug `move` event (`{"type":"move","blockId":id,"oldParentId":old_parent,"oldInputName":old_input}`) BEFORE the `delete` event (removing the `!old_block.shadow` skip when the parent input itself was removed).
- **Verification:**
  - Unit test: edit a procedure removing an argument from a `procedures_call` that has a default shadow input → diff emits unplug `move` before `delete`, and VM `target.blocks._blocks[callId].inputs` no longer contains the deleted arg ID.

### 5.4 Fix Recursive `define` Delete (`heal` Mismatch) & Alert on Blocked Delete
- **Current buggy code:**
  - `crates/rw-blocks/src/widgets.rs:843`: Checks `self.can_delete_stack(&id, false)` (`allow_recursive = false` / whole-stack delete).
  - `crates/rw-blocks/src/widgets.rs:1002`: Actually calls `self.remove_block(&id, true, rt)` (`heal = true`!), which leaves the body blocks (including recursive `procedures_call`!) behind, causing `can_delete_stack` inside `remove_block` to see the recursive call as an external caller and **silently refuse to delete a recursive custom block!**
  - `crates/rw-blocks/src/lib.rs:1218-1221` & `input.rs:482-490`: When deletion IS legitimately blocked by an external caller, deletion silently fails with no user feedback.
- **Reference TurboWarp specification (`reference/scratch-blocks/core/procedures.js:641-661`, `blocks_vertical/vertical_extensions.js:180-182`, `core/block_dragger.js:291`):**
  - Deleting `procedures_definition` ALWAYS deletes the **entire stack** (`heal = false`) and checks `getCallers(proccode, workspace, defRoot, /*allowRecursive=*/false)` — callers inside the definition's own stack do NOT block deletion.
  - When an external caller exists: `"Delete Block"` remains clickable in the context menu; attempting to delete (via context menu, `Delete`/`Backspace` key, or dragging to toolbox) aborts deletion (returning block to original position on drag) and shows an alert with `Blockly.Msg.PROCEDURE_USED` (`"To delete a block definition, first remove all uses of the block"`).
- **Proposed fix:**
  - In `lib.rs:1168-1229` (`remove_block`), `widgets.rs:843, 1002`, and `input.rs:482-490`:
    1. Force `let heal = if block.opcode == "procedures_definition" { false } else { heal };`.
    2. Compute `deleted_ids` for the stack (`heal == false` includes all descendants of `procedures_definition`). Check whether any remaining `procedures_call` NOT in `deleted_ids` has the same `proccode`.
    3. If blocked, return `DeleteOutcome::ProcedureInUse` (do not disable the context menu item!), restore pre-drag position if triggered by drag-to-toolbox, and emit `state.modals.alert(Alert::warn(definitions::block_msg_or("PROCEDURE_USED", "To delete a block definition, first remove all uses of the block").into_owned()))` (or store pending alert on `BlocksEditor` applied to `state.modals` in `ui()`).
- **Verification:**
  - Create recursive `define rec` calling `rec` inside itself → right-click `"Delete Block"` and `Delete` key both succeed and remove the whole stack.
  - Place a separate `rec` call outside `define rec` → right-click `"Delete Block"`, `Delete` key, and drag-to-toolbox all refuse deletion and display the `"To delete a block definition, first remove all uses of the block"` alert.

### 5.5 Escape `\%s` / `\%b` / `\%n` in `proccode`
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:60-131`, `layout.rs:675-711`, `toolbox.rs:549-564`):**
  - Splits `proccode` naïvely on `%s`, `%b`, `%n` without escaping literal `%` characters in label segments or recognizing `\%s` / `\%b` / `\%n`. A custom block labeled `"100%s test"` breaks argument parsing and corrupts `proccode` round-tripping.
- **Reference TurboWarp specification (`reference/scratch-blocks/blocks_vertical/procedures.js:244, 274`):**
  - When constructing `proccode` from label parts, escape `%` preceding `s`/`b`/`n` (or all `%` followed by `n`/`b`/`s` as `\%`, matching `label.replace(/%(?=[nbs])/g, '\\%')` or `replace(/%/g, '\\%')` — specifically `procedures.js:244` escapes `%` in labels via `displayText.replace(/%(?=[nbs])/g, '\\%')` / `\\` handling, and parses with `/(^|[^\\])%[nbs]/` and unescapes `\%` → `%` for display).
- **Proposed fix:**
  - Add a shared parser/formatter in `crates/rw-blocks/src/model.rs` (used by `layout.rs`, `toolbox.rs`, and `widgets/procedure_dialog.rs`):
    - `pub fn parse_proccode(proccode: &str) -> Vec<ProcPart>` (where `ProcPart::Label(String)` has `\%` unescaped to `%`, and `ProcPart::Arg(char)` only triggers on unescaped `%s`/`%b`/`%n` where the number of preceding `\` is even).
    - `pub fn format_proccode(parts: &[ProcPart]) -> String`: escapes `%(?=[nbs])` in labels to `\%`.
- **Verification:**
  - Unit test: label `"save 50%s"` + string arg `x` round-trips `format_proccode` → `"save 50\\%s %s"` → `parse_proccode` → `[Label("save 50%s "), Arg('s')]`.

### 5.6 Complete `procedures_return` Support
- **Current buggy code:**
  - `data/definitions.json`: `procedures_return` has no `message0` (renders raw `"procedures_return"`).
  - `crates/rw-blocks/src/toolbox.rs:304-316, 519-595`: Always emits `procedures_call` as a stack block even when its definition contains `procedures_return`; does not show `"How to use return"` docs button above `procedures_return`.
  - `crates/rw-blocks/src/widgets.rs:871-883`: Missing `"Change To Reporter"` / `"Change To Stacked Block"` context menu action on `procedures_call`.
  - `crates/rw-blocks/src/lib.rs` & `crates/rw-core/src/lib.rs:326`: `Event::ProcedureReturnsEnabled` does not mark `flyout_dirty = true` immediately in some paths; `state.procedure_returns_enabled` is NOT reset to `false` on `Event::ProjectLoaded` (`rw-core/src/lib.rs:326`), and loading a project containing `procedures_return` or a returning `procedures_call` does not auto-enable it.
- **Reference TurboWarp specification (`reference/scratch-blocks/core/procedures.js:556-590`, `blocks_vertical/procedures.js:110-160`, `reference/scratch-gui/src/containers/blocks.jsx`):**
  1. `procedures_return`: `message0: "%{BKY_PROCEDURES_RETURN}"` (`"return %1"`), `args0: [{ type: "input_value", name: "VALUE" }]`, cap block (`previousStatement: null`, no `nextStatement`), color `more` (`#FF6680`).
  2. Flyout (`My Blocks` category):
     - If `defaults.procedure_returns` is true, emit button `message("%{BKY_PROCEDURES_DOCS}")` (`"How to use return"`) with `FlyoutAction::OpenUrl("https://docs.turbowarp.org/return")`, followed by the `procedures_return` block (with text shadow `""` on `VALUE`).
     - For each `procedures_definition` in the sprite, inspect its descendants: if any descendant has `opcode == "procedures_return"`, emit its flyout `procedures_call` with `mutation.return = Some("1")` (reporter shape `Shape::Reporter`, `OUTPUT_SHAPE_ROUND`); otherwise emit a normal stack `procedures_call`.
  3. Context menu on `procedures_call` (`widgets.rs:871-883`):
     - When `state.procedure_returns_enabled` is true (or block already has `mutation.return`), add `"Change To Reporter"` (`PROCEDURES_TO_REPORTER`) if stack, or `"Change To Stacked Block"` (`PROCEDURES_TO_STATEMENT`) if reporter.
     - Clicking toggles `mutation.return` between `Some("1")` and `None`, detaches incompatible connections (unplugs `previous`/`next` when becoming reporter; unplugs parent value input when becoming statement), places block cleanly at its current position, and commits `change` + `move` events to the VM.
  4. State lifecycle:
     - `rw-core/src/lib.rs:326` (`Event::ProjectLoaded`): Reset `self.procedure_returns_enabled = false;`.
     - `rw-blocks/src/lib.rs`: On `Event::ProcedureReturnsEnabled`, set `self.flyout_dirty = true`. Also on `WorkspaceUpdate`, if any block has `opcode == "procedures_return"` or `opcode == "procedures_call" && block.mutation.return.is_some()`, set `state.procedure_returns_enabled = true` (or trigger `raw("procedures.enableReturn", [])`) and `self.flyout_dirty = true`.
- **Verification:**
  - `b6_blocks_i18n_and_define_return` Part B asserts painted text contains `"return"` and NOT `/procedures[_ ]return/i`.
  - Enabling return shows `"How to use return"` button + `return [ ]` block in My Blocks; adding `return` inside `define greet` turns `greet` in flyout into a round reporter; right-click toggles statement ↔ reporter cleanly.

---

## 6. Variables, Lists & Broadcasts

### 6.1 Variable / List / Broadcast Name Validation & Cross-Sprite `Target.variables`
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:2137-2212`, `crates/rw-core/src/lib.rs:79-93`, `web/events.js:27-43`):**
  1. Checks duplicate variable names **before** prepending `"☁ "` for cloud variables, so creating cloud var `"score"` fails if `"score"` exists, or allows duplicates of `"☁ score"`.
  2. Compares variable & list names case-insensitively (`to_lowercase()`), rejecting `"Score"` when `"score"` exists (Scratch/TurboWarp variables & lists are **case-sensitive**; only broadcasts are case-insensitive!).
  3. Only checks `self.workspace.variables` (current sprite + stage), missing local variables in OTHER sprites when creating/renaming a global variable — AND `sensing_of` (`toolbox.rs:791-800`) only reads `self.workspace.variables`, so `sensing_of` CANNOT list Sprite2's local variables (`s2_secret`) while editing Sprite1!
  4. Duplicate rejection silently disables OK or fails without TurboWarp's alert message.
- **Reference TurboWarp specification (`reference/scratch-blocks/core/variables.js:451-470`, `variable_map.js:320`, `reference/scratch-gui/src/containers/blocks.jsx`):**
  - Cloud prefix `"\u{2601} "` (`"☁ "`) is prepended BEFORE checking uniqueness (`variables.js:451-454`).
  - Variables (`""`) and Lists (`"list"`): exact **case-sensitive** match (`variable.name === name`).
  - Broadcasts (`"broadcast_msg"`): **case-insensitive** match (`variable.name.toLowerCase() === name.toLowerCase()`).
  - Global (`!local`) variable/list creation or rename checks `getAllVarNamesOfType` across **ALL targets** (stage + every sprite). Local (`local`) creation/rename checks current target + stage (globals).
  - On conflict: show alert `VARIABLE_ALREADY_EXISTS` (`"A variable named \"%1\" already exists."`) or `LIST_ALREADY_EXISTS` (`"A list named \"%1\" already exists."`).
- **Proposed fix:**
  1. **Cross-boundary `rw-core` + `web/events.js`:**
     - Add `pub struct TargetVariable { pub id: String, pub name: String, pub kind: String, pub is_cloud: bool }` and `#[serde(default)] pub variables: Vec<TargetVariable>` to `rw_core::Target` (`crates/rw-core/src/lib.rs:79-93`).
     - In `web/events.js:27-43` (`targetInfo(target)`): populate `variables: Object.values(target.variables).map(v => ({ id: v.id, name: v.name, kind: v.type || '', is_cloud: Boolean(v.isCloud) }))`.
     - Include variables in `targetsSignature` (`web/events.js`) so creating/renaming/deleting a variable in another sprite refreshes `state.targets`.
  2. **Fix `sensing_of` PROPERTY dropdown (`crates/rw-blocks/src/toolbox.rs:791-800`):**
     - When `target_name == "_stage_"`, list Stage's `variables` (`kind.is_empty()`).
     - When `target_name` matches a sprite `t` in `state.targets`, list `t.variables` where `v.kind.is_empty()` (that sprite's local variables, e.g. `s2_secret`!) — NOT `self.workspace.variables`!
  3. **Fix validation in `widgets.rs:2137-2212`:**
     - Trim `name`. If `cloud && !name.starts_with("☁ ")`, prepend `"☁ "` FIRST.
     - For `kind == ""` or `kind == "list"`:
       - If `!local`: check exact `v.name == full_name` across ALL `t.variables` in `state.targets` (matching `v.kind == kind`) AND `self.workspace.variables`.
       - If `local`: check exact `v.name == full_name` in `self.workspace.variables` (which contains Stage globals + current sprite locals).
       - On conflict, display `state.modals.alert(Alert::warn(...))` with formatted `VARIABLE_ALREADY_EXISTS` / `LIST_ALREADY_EXISTS` and keep dialog open (or cancel cleanly per TurboWarp).
- **Verification:**
  - `b6_blocks_i18n_and_define_return` Part B: `sensing_of` with `OBJECT = Sprite2` lists `"s2_secret"` and selecting it sets `b6_of.fields.PROPERTY.value === 's2_secret'`.
  - Creating `"Score"` when `"score"` exists succeeds; creating `"☁ score"` when `"score"` exists succeeds; creating global `"s2_secret"` from Sprite1 is blocked with alert because Sprite2 owns local `"s2_secret"`.

### 6.2 Flyout Variable/List Right-Click, Workspace Switcher, Usage-Count Delete Modal & Fix `"Delete Variable"` Title on List
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:752-775, 848-870, 2013, 2026-2029, 2213-2244`):**
  - Right-clicking `data_variable` / `data_listcontents` in the flyout does not open the Rename/Delete context menu.
  - Right-clicking `data_variable` / `data_listcontents` on the workspace omits the variable/list switcher entries (other variables/lists of the same kind).
  - Deleting a variable or list ALWAYS opens a confirmation modal even when it has `0` or `1` uses — and the delete confirmation modal hardcodes `"Delete Variable"` even when deleting a **List** (`widgets.rs:2013, 2026-2029`)!
- **Reference TurboWarp specification (`reference/scratch-blocks/blocks_vertical/data.js:46-115`, `core/variable_map.js:259-273`):**
  - Flyout `data_variable` / `data_listcontents` right-click shows: `"Rename variable"` / `"Delete the \"%1\" variable"` (or list equivalents).
  - Workspace `data_variable` / `data_listcontents` right-click shows: standard block actions (`Duplicate`, `Add Comment`, `Delete Block`), separator, **every other variable/list of the same kind** (clicking switches the block's `VARIABLE`/`LIST` field directly), separator, `"Rename variable"` and `"Delete the \"%1\" variable"` (or list equivalents).
  - `deleteVariableById`: counts all block field uses of `var_id` across the workspace (`uses`).
    - If `uses <= 1`: delete immediately with **NO modal**.
    - If `uses > 1`: show confirmation modal with localized title (`"Delete Variable"` vs `"Delete List"`) and body `DELETE_VARIABLE_CONFIRMATION` (`"Delete %1 uses of the '%2' variable?"`) / list equivalent (`"Delete %1 uses of the '%2' list?"`).
- **Proposed fix:**
  - Enable right-click hit-testing on flyout `data_variable` / `data_listcontents` blocks in `input.rs` → opens flyout variable/list context menu (`Rename`, `Delete`).
  - In `widgets.rs:848-870`, when right-clicking workspace `data_variable` / `data_listcontents`, append sorted switcher items for every other variable/list of the same kind (`MenuAction::SwitchVariable { block_id, field_name, var_id, var_name }`).
  - In `widgets.rs:2213-2244`, compute exact `uses` across `self.workspace.blocks` (for global vars, count across all sprites if needed or current workspace per `variable_map.js:259`); if `uses <= 1`, execute deletion immediately; otherwise open `Dialog::ConfirmDeleteVariable { id, name, kind, uses }` with `kind == "list"` choosing `"Delete List"` and list confirmation wording.
- **Verification:**
  - Right-click `my variable` in flyout → `"Rename variable"` and `"Delete the \"my variable\" variable"` appear and work.
  - Right-click `data_variable` on workspace → lists other variables to switch to.
  - Create unused list `"L1"` and delete it → deletes immediately with no modal.
  - Place 2 blocks referencing `"L1"` and delete it → modal title says `"Delete List"` and body reports `2` uses.

### 6.3 Auto-Show New Variable / List Monitor (Gated by `hide-new-variables`)
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:2188-2211`):**
  - Creating a new variable or list emits `var_create`, leaving its stage monitor hidden until manually checked in the flyout.
- **Reference TurboWarp specification (`reference/scratch-blocks/core/variables.js:333-335`, `reference/scratch-gui/src/addons/addons/hide-new-variables/userscript.js`):**
  - On creating a new variable or list, Scratch/TurboWarp automatically shows its monitor by firing a flyout checkbox `change` event (`newValue: true`) — UNLESS the `hide-new-variables` addon is enabled!
- **Proposed fix:**
  - In `widgets.rs:2188-2211`, after emitting `var_create` for `kind == ""` or `kind == "list"`:
    - Check `!state.addons.is_enabled("hide-new-variables")`.
    - If not hidden by addon, create the flyout monitor block (`listener: "flyout"`, `blockId: id`, `type: "data_variable"` or `"data_listcontents"`) and emit `{"type":"change","listener":"flyout","blockId":id,"element":"checkbox","newValue":true}`, and insert `id` into `self.monitors`.
- **Verification:**
  - Default settings: creating variable `"score"` immediately checks its flyout checkbox and displays its Stage monitor.
  - With `hide-new-variables` enabled: creating variable `"hidden_var"` keeps its checkbox unchecked and monitor hidden.

### 6.4 Variable / List Sorting in Flyout (Cloud First, Strictly by Name — No Global/Local Split)
- **Current buggy code (`crates/rw-blocks/src/toolbox.rs:458`):**
  ```rust
  vars.sort_by_key(|(_, v)| (v.local, v.name.to_lowercase()));
  ```
  1. Incorrectly groups all global variables before all local variables (`v.local` primary key).
  2. Uses Rust UTF-8 codepoint comparison where `'☁'` (`U+2601`) sorts AFTER `'z'` (`U+007A`), putting cloud variables at the bottom instead of the top.
- **Reference TurboWarp specification (`reference/scratch-blocks/core/data_category.js:45,67`, `core/variable_model.js:114-116`, `core/scratch_blocks_utils.js:compareStrings`):**
  - `DataCategory` sorts all variables of a type together using `VariableModel.compareByName` (`compareStrings` → `localeCompare(..., {numeric: true, sensitivity: 'base'})`), which does **NOT** group globals before locals and naturally places `"☁ ..."` (`\u{2601}` symbol) BEFORE alphanumeric names!
- **Proposed fix:**
  - Replace `toolbox.rs:458` (and variable dropdown sorting in `toolbox.rs` / `widgets.rs`) with a `compare_var_names(a, b)` comparator:
    1. Primary key: `!a.cloud` vs `!b.cloud` (or `a.name.starts_with('☁')` first — cloud variables always sort first, matching `localeCompare` symbol-before-letter ordering).
    2. Secondary key: case-insensitive natural/numeric comparison of `name` (comparing digit runs numerically, letters case-insensitively, tie-breaking case-sensitively by `name` then `id`).
    3. Do **NOT** sort by `v.local`.
- **Verification:**
  - With global `"zeta"`, local `"alpha"`, and cloud `"☁ score"`: flyout order is `["☁ score", "alpha", "zeta"]`.

### 6.5 `New message` Selects Existing Broadcast
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:2150-2166`):**
  - When opening `"New message"` from a broadcast dropdown and entering an already-existing broadcast name, creation fails / stays blocked instead of selecting the existing broadcast.
- **Reference TurboWarp specification (`reference/scratch-blocks/core/variables.js:405-426`):**
  - If a broadcast with that name (case-insensitive) already exists, `Variables.createVariable` does NOT alert an error; it selects the existing broadcast's ID in the triggering dropdown field and closes the modal.
- **Proposed fix:**
  - In `widgets.rs:2150-2166`: When `kind == "broadcast_msg"`, look up an existing broadcast matching `name.eq_ignore_ascii_case(...)` (Unicode lowercase compare). If found `(existing_id, existing_name)`, update `target_block`'s field to `(existing_id, existing_name)` via normal field commit and return `true` (close modal).
- **Verification:**
  - Click `"New message"` on `broadcast [message1]`, type `"message1"` (or `"MESSAGE1"`), click OK → modal closes cleanly and selects `message1` with no duplicate created and no error alert.

### 6.6 Motion Flyout Live `(x, y)` Sync
- **Current buggy code (`crates/rw-blocks/src/toolbox.rs`, `crates/rw-blocks/src/lib.rs`):**
  - Motion flyout blocks (`go to x: (0) y: (0)`, `glide (1) secs to x: (0) y: (0)`, `set x to (0)`, `set y to (0)`) stay stuck at `0, 0` regardless of the selected sprite's live coordinates.
- **Reference TurboWarp specification (`reference/scratch-gui/src/containers/blocks.jsx:388-407`):**
  - `updateToolboxBlockValue` updates the 6 shadow field values in the flyout whenever the editing sprite moves (when not running, or on `TARGETS_UPDATE`):
    - `motion_gotoxy`: `X` → `Math.round(x)`, `Y` → `Math.round(y)`
    - `motion_glidesecstoxy`: `X` → `Math.round(x)`, `Y` → `Math.round(y)`
    - `motion_setx`: `X` → `Math.round(x)`
    - `motion_sety`: `Y` → `Math.round(y)`
- **Proposed fix:**
  - Track `last_motion_xy: Option<(i32, i32)>` on `BlocksEditor`.
  - When `!state.running` and `editing_target` is a sprite (not Stage) and `(x.round() as i32, y.round() as i32) != last_motion_xy`:
    - Mutate the 6 `math_number` shadow `NUM` fields inside `self.flyout.workspace` directly (`movex`, `movey`, `glidex`, `glidey`, `setx`, `sety` — matching the IDs in `data/toolbox-sprite.xml`!), and re-layout only the flyout (or dirty `flyout.layout` without re-parsing XML) — AND initialize those shadow fields with `(x.round(), y.round())` inside `Flyout::build`!
- **Verification:**
  - Move Sprite1 to `(77, -42)` → Motion flyout shows `go to x: (77) y: (-42)`, `glide (1) secs to x: (77) y: (-42)`, `set x to (77)`, `set y to (-42)`.

---

## 7. Extensions & Cross-Sprite Operations

### 7.1 `BUTTON` Reads `callbackData` & `OPEN_EXTENSION_DOCS` Opens URL
- **Current buggy code (`crates/rw-blocks/src/toolbox.rs:330-340`, `input.rs:656-658`):**
  - `toolbox.rs:333` only reads `callbackKey` (e.g. `"EXTENSION_CALLBACK"` or `"OPEN_EXTENSION_DOCS"`), ignoring `callbackData` (which carries the actual extension callback ID `"onVerifyBtn"` or docs URL `"https://..."`)!
  - `input.rs:656-658` sends `raw(rt, "handleExtensionButtonPress", json!([key]))` with the literal string `"EXTENSION_CALLBACK"` instead of `callbackData`, so **no extension button ever fires its handler**!
- **Reference TurboWarp specification (`reference/scratch-vm/src/engine/runtime.js:1400-1425`, `reference/scratch-gui/src/containers/blocks.jsx:178-192`):**
  - VM emits `<button text="..." callbackKey="EXTENSION_CALLBACK" callbackData="onVerifyBtn"/>` for `BlockType.BUTTON`, and `<button text="..." callbackKey="OPEN_EXTENSION_DOCS" callbackData="https://..."/>` for extension documentation links.
  - `blocks.jsx` handles:
    - `MAKE_A_VARIABLE` → variable dialog
    - `MAKE_A_LIST` → list dialog
    - `MAKE_A_PROCEDURE` → procedure dialog
    - `EXTENSION_CALLBACK` → `vm.runtime.handleExtensionButtonPress(button.callbackData)`
    - `OPEN_EXTENSION_DOCS` → `window.open(button.callbackData, '_blank', 'noopener,noreferrer')`
    - `OPEN_RETURN_DOCS` → `window.open('https://docs.turbowarp.org/return', '_blank', 'noopener,noreferrer')`
- **Proposed fix:**
  - Change `FlyoutAction::Extension(String)` in `toolbox.rs` to `FlyoutAction::Extension { key: String, data: String }` (and `FlyoutAction::OpenUrl(String)`).
  - In `toolbox.rs:330-340`, parse `callbackKey` AND `callbackData`:
    - `"MAKE_A_VARIABLE"` → `FlyoutAction::Variable(String::new())`
    - `"MAKE_A_LIST"` → `FlyoutAction::Variable("list".into())`
    - `"MAKE_A_PROCEDURE"` → `FlyoutAction::Procedure`
    - `"OPEN_EXTENSION_DOCS"` → `FlyoutAction::OpenUrl(callback_data)`
    - `"OPEN_RETURN_DOCS"` → `FlyoutAction::OpenUrl("https://docs.turbowarp.org/return".into())`
    - `"EXTENSION_CALLBACK"` (or any other key) → `FlyoutAction::Extension { key, data: callback_data }`
  - In `input.rs:656-658`:
    - `FlyoutAction::Extension { key, data }` → send `raw(rt, "handleExtensionButtonPress", json!([if data.is_empty() { key } else { data }]))` (note: also verify `web/host.js` forwards `handleExtensionButtonPress` to `vm.runtime.handleExtensionButtonPress(data)`!).
    - `FlyoutAction::OpenUrl(url)` → send `raw(rt, "openURL", json!([url]))` (and in `web/host.js`, handle `'openURL'` via `window.open(url, '_blank', 'noopener,noreferrer')` after validating `http:`/`https:` scheme).
- **Verification:**
  - `b6_extension_buttons_icons_and_script_glow`: clicking `BUTTON` in `B6VerifyExt` increments `window.__b6BtnClicks > 0`.

### 7.2 Dynamic Function Menus RPC
- **Current buggy code (`web/events.js:49-59, 210-215`, `web/host.js:401-471`, `crates/rw-blocks/src/definitions.rs`):**
  - In `reference/scratch-vm/src/engine/runtime.js:1240-1255`, extension menus defined as JS functions (`items: 'getDynItems'`) attach a JS function `arg.options = () => [...]` onto the Scratch-Blocks JSON definition!
  - `web/events.js:55` runs `JSON.stringify(blocksInfo)` — **`JSON.stringify` silently strips function-valued `options`!** As a result, dynamic function menus arrive in Rust with empty `options: []` and cannot ever show live items (`['AlphaDyn', 'BetaDyn', 'GammaDyn']`).
- **Reference TurboWarp specification (`reference/scratch-vm/src/engine/runtime.js:1240-1255`, `reference/scratch-blocks/core/field_dropdown.js:153-163`):**
  - `FieldDropdown.getOptions()` invokes `this.menuGenerator_()` dynamically every time the dropdown opens (and once on block init for the default display label), accepting either `string[]` or `{text, value}[]` or `[text, value][]`!
- **Proposed fix:**
  1. **`web/events.js` (function menu registry & serialization):**
     - Maintain `const extensionMenuFns = new Map();` (keyed by `${opcode}\0${fieldName}`, cleared on `PROJECT_LOADED`).
     - Before `JSON.stringify` in `emitBlocksInfo()` / `EXTENSION_ADDED` / `BLOCKSINFO_UPDATE`: walk each block's `args0..argsN`. Whenever `typeof arg.options === 'function'`:
       - Store `extensionMenuFns.set(`${block.type}\0${arg.name}`, arg.options)`.
       - Invoke `arg.options()` safely inside `try { ... } catch { [] }` to normalize initial fallback options `[[text, value], ...]` into `arg.options` (so initial block rendering shows the first item's text!).
       - Attach `arg.dynamicMenu = `${block.type}\0${arg.name}`` so Rust knows this dropdown must fetch fresh options when opened.
     - Export `evaluateExtensionMenu(opcode, fieldName)` that calls the stored function, normalizes every entry (`[String(x), String(x)]`, `[String(x.text), String(x.value)]`, or `[String(x[0]), String(x[1])]`), and returns the array.
  2. **`web/host.js`:**
     - Expose synchronous `window.rustwarpHost.getExtensionMenu(opcode, fieldName)` (returns JSON string of `[[label, value], ...]`) AND async `raw` handler `'getExtensionMenu'` emitting `Event::ExtensionMenuOptions { opcode, field, options }` (for non-blocking fallback).
  3. **`crates/rw-bridge` + `crates/rw-blocks`:**
     - Add `pub dynamic_menu: Option<String>` to `Arg` in `definitions.rs`.
     - Add `fn extension_menu_options(&self, opcode: &str, field: &str) -> Option<Vec<(String, String)>>` to `Runtime` trait in `rw-bridge` (implemented in `WebRuntime` by calling `window.rustwarpHost.getExtensionMenu(opcode, field)` synchronously on `wasm32`, returning `None` on `NullRuntime`).
     - In `toolbox::dynamic_choices` (called when opening dropdown in `widgets.rs` & resolving labels): if `arg.dynamic_menu.is_some()`, query `rt.extension_menu_options(&block.opcode, field_name)` and cache into `edit.cached_options` while the dropdown is open!
- **Verification:**
  - `b6_extension_buttons_icons_and_script_glow`: clicking `b6verify_dynCmd` dropdown returns `['AlphaDyn', 'BetaDyn', 'GammaDyn']`, typing `"BetaDyn"` and clicking selects `b6_dyn_m.fields.dynMenu.value === 'BetaDyn'`.
  - Mutating the extension's dynamic array at runtime immediately reflects on the next dropdown open.

### 7.3 `menuIconURI` & Wrapped Category Labels
- **Current buggy code (`crates/rw-blocks/src/toolbox.rs:33-39, 283-377`, `widgets.rs:562-600`):**
  - `Category` struct does not parse `iconURI` from `<category iconURI="data:image/svg+xml,...">` XML (nor `menuIconURI` from `BLOCKSINFO_UPDATE`).
  - `widgets.rs:574-595` always draws a plain colored circle (`r = 10`) for every category and renders category names on a single un-wrapped line that clips/overflows the 60 px rail!
- **Reference TurboWarp specification (`reference/scratch-blocks/core/toolbox.js:766-795`, `core/css.js:815-845`):**
  - If `<category iconURI="...">` is non-empty, render a `20 × 20` px icon centered at `(row.center().x, row.top() + 16.0)` instead of the colored bubble.
  - Category label sits below the icon (`y = row.top() + 30.0`), font `10.4px` (`0.65rem`), `max-width: 56px`, centered horizontally, **wrapping to 2 lines** (`word-wrap: break-word`) when long (e.g. `"Video Sensing"`, `"Text to Speech"`).
- **Proposed fix:**
  - Add `pub icon_uri: Option<String>` to `toolbox::Category` (`toolbox.rs:33-39`), parsed from `node.attribute("iconURI")` (stripping empty strings).
  - In `widgets.rs:574-598`:
    - If `let Some(uri) = &category.icon_uri`, paint a `20 × 20` rect centered at `center` using `render::paint_media` (which handles `data:image/svg+xml;base64,...`, `data:image/svg+xml;utf8,...`, `data:image/png;base64,...`, and `media://`).
    - Otherwise paint the `r = 10` colored circle + 1px `colourTertiary` stroke.
    - Layout category label with `rw_theme::text::layout(ui.ctx(), &category.name, TextStyle::gui(10.4), Overflow::Wrap(56.0))`, centering each line horizontally inside `row` (`Align::Center`).
- **Verification:**
  - `b6_extension_buttons_icons_and_script_glow`: Category 9 rail icon `(14, 506, 32, 36)` has `>= 20` lime (`#00ff00`) pixels.
  - Long extension category names (`"Video Sensing"`, `"Text to Speech"`) wrap cleanly within the 60 px rail without clipping.

### 7.4 `"media://"` Prefix Strip (`LOOP` Repeat Icon)
- **Current buggy code (`crates/rw-blocks/src/render.rs:316, 1505`):**
  - `scratch-vm` emits `"media://repeat.svg"` for `BlockType.LOOP` extension blocks (and `"media://..."` for built-in media icons), while `render::media()` only looks up bare filenames (`"repeat.svg"`) or `data:`/`http:` URIs — so `LOOP` blocks miss their bottom-right white repeat arrow!
- **Proposed fix:**
  - In `render::media()` (`render.rs:316`) and `render::paint_media` (`render.rs:1505`): `let normalized = uri.strip_prefix("media://").unwrap_or(uri);` before matching bundled assets in `assets/blocks/media/` (or `gui_asset!`).
- **Verification:**
  - `b6_extension_buttons_icons_and_script_glow`: `b6verify_myLoop` bottom-right footer box `(bbox.x + w - 28, bbox.y + h - 17, 22, 11)` has `>= 12` white pixels.

### 7.5 `$textField` Lookup (`note` Pill Color & Foreground)
- **Current buggy code (`crates/rw-blocks/src/definitions.rs:149-159, 328-343`, `layout.rs:927`):**
  - `Palette::block` only recognizes `$category.key` (requiring a `.`), so `"$textField"` on the `note` shadow block falls back to black/default instead of `palette.get("textField")` (`#FFFFFF`).
  - `layout.rs:927` (`input_text`) checks for text/number opcodes to apply `textFieldText` foreground color, omitting `"note"`, causing white-on-white or wrong text color on `note` pills.
- **Proposed fix:**
  - In `definitions.rs:328-343` (`Palette::resolve_color`): When a color token starts with `'$'` and has NO `'.'`, look up `self.get(&token[1..])` (resolving `"$textField"` → `palette.get("textField")`, `"$textFieldText"` → `palette.get("textFieldText")`).
  - In `layout.rs:927`: Include `block.opcode == "note"` alongside `math_number`/`text`/etc. so `note` uses `palette.get("textFieldText")` foreground color.
- **Verification:**
  - Music extension `play note (60) for (0.25) beats`: the `60` pill renders white (`#FFFFFF`) fill with dark readable `60` text in light mode (and dark-blocks `textField`/`textFieldText` in dark mode).

### 7.6 Cross-Sprite Drag-and-Drop (`shareBlocksToTarget`) & Cross-Sprite Paste
- **Current buggy code:**
  - `crates/rw-gui/src/target_pane/{sprite_list.rs, stage_selector.rs}` & `crates/rw-app/src/lib.rs`: No drop-target registration when dragging a block script over sprite/stage tiles, so dragging a script onto another sprite drops it back onto the current workspace or deletes it!
  - `web/host.js:450`: `shareBlocksToTarget` raw bridge passes raw args directly to `vm.shareBlocksToTarget(blocks, targetId, optFromTargetId)`, which expects an **array of VM block objects** (`Object.values(sourceTarget.blocks._blocks)` subset), NOT block ID strings.
  - `crates/rw-blocks/src/lib.rs:1147-1166` (paste): Pasting blocks copied from Sprite1 into Sprite2 does NOT create missing local variables/lists referenced by the copied blocks, and does not guard Stage-incompatible Motion blocks cleanly.
- **Reference TurboWarp specification (`reference/scratch-gui/src/containers/blocks.jsx:620-645`, `reference/scratch-vm/src/virtual-machine.js:shareBlocksToTarget`):**
  - Dragging a script onto any target tile (other sprite or Stage) highlights that tile (wiggle/blue border) and on release calls `vm.shareBlocksToTarget(blocks, destTargetId, sourceTargetId)`, which clones the blocks with fresh IDs into `destTargetId` AND copies any referenced local variables/lists into `destTargetId` (while keeping the original stack intact in `sourceTargetId`!).
  - Cross-sprite paste (`Ctrl+V` / `Cmd+V`): creates any missing referenced local variables/lists in the destination target (`var_create`) before creating the pasted blocks. When pasting onto the Stage, Motion blocks that are Stage-incompatible (or all Motion blocks, matching TurboWarp's Stage behavior — note: Scratch/TurboWarp actually allows pasting blocks onto Stage without crashing, OR if `shareBlocksToTarget` is used VM accepts them; guard against missing Motion toolbox definitions so Stage renders pasted Motion blocks safely without panic, and skip/warn only if target is Stage and user pasted `motion_*` if desired, or verify `definitions.json` has all `motion_*` defs available on Stage too — let's ensure `definitions` ALWAYS has all `motion_*` definitions AND check if Stage paste creates local vars cleanly without crashing!).
- **Proposed fix:**
  1. **Cross-boundary drop-target handshake (`crates/rw-core/src/lib.rs`, `rw-gui`, `rw-app`, `rw-blocks`):**
     - Add transient UI drag state on `rw_core::UiOverlay` / `AppState` (or pass `&[(String, Rect)]` target-tile rects from `rw-gui` via `rw-app` into `BlocksEditor`):
       - `state.dragging_block: bool` (set by `rw-blocks` while `self.drag.is_some()`).
       - `state.block_drop_targets: Vec<(String, [f32; 4])>` (populated each frame by `sprite_list.rs` & `stage_selector.rs` with `(target.id, [min.x, min.y, max.x, max.y])`; highlight hovered tile with `2px` `looks-secondary` / blue border while `state.dragging_block` is true!).
     - In `rw-blocks/src/input.rs` (on drag release, BEFORE delete-to-toolbox check):
       - Check if `pointer` hits any `(dest_target_id, rect)` in `state.block_drop_targets` where `dest_target_id != current_target_id`.
       - If hit: collect all `block_ids` in the dragged stack (`self.workspace.descendants(&drag.root)` or `drag.workspace.blocks.keys()`), cancel the local move (restoring `before` untouched on `source_target`), and call `raw(rt, "shareBlocksToTarget", json!([block_ids, dest_target_id, source_target_id]))`!
  2. **`web/host.js:450` (`shareBlocksToTarget`):**
     - Accept `(blockIdsOrObjs, targetId, fromTargetId)`:
       - Look up `sourceTarget = vm.runtime.getTargetById(fromTargetId) || vm.editingTarget`.
       - If elements of `blockIdsOrObjs` are strings, map each ID to `sourceTarget.blocks.getBlock(id)` (filtering nulls).
       - Call `await vm.shareBlocksToTarget(blocks, targetId, sourceTarget.id)` and `vm.emitWorkspaceUpdate()`.
  3. **Cross-sprite paste (`crates/rw-blocks/src/lib.rs:1147-1166`):**
     - Store referenced `variables: BTreeMap<Id, Variable>` alongside copied blocks in `self.clipboard`.
     - On paste: for each referenced variable in `clipboard.variables`, if neither `self.workspace.variables` (by ID or exact name+kind) nor Stage globals has it, emit `var_create` (`isLocal: !is_stage`, `isCloud: false`) before creating the pasted blocks, remapping field IDs if a variable of the same name+kind already exists in the destination target.
     - Guard Stage paste: if destination `target.is_stage`, filter out Stage-incompatible `motion_*` root blocks (or verify none crash layout/VM) and show a subtle non-blocking toast if skipped, ensuring `self.workspace` never receives broken blocks.
- **Verification:**
  - Drag a script referencing local var `my_local` from `Sprite1` onto `Sprite2`'s tile → `Sprite1` keeps its script; switching to `Sprite2` shows the cloned script AND `my_local` created in `Sprite2`.
  - Copy a script referencing `my_local` in `Sprite1`, switch to `Sprite2`, press `Ctrl+V` → script pastes and `my_local` exists in `Sprite2`.

### 7.7 Clear `extension_definitions` on `ProjectLoaded`
- **Current buggy code (`crates/rw-blocks/src/lib.rs:476-504`):**
  - `Event::ProjectLoaded` clears `self.target_cache` and resets workspace state, but does NOT clear `self.extension_definitions`, `self.last_blocks_json`, `self.extension_xml`, or `self.toolbox_target` — causing extensions from a previously loaded project to leak into a newly loaded project!
- **Proposed fix:**
  - In `BlocksEditor::handle_event` for `Event::ProjectLoaded` (`lib.rs:476-504`):
    ```rust
    self.extension_definitions.clear();
    self.definitions = definitions::builtins().clone();
    self.last_blocks_json.clear();
    self.extension_xml.clear();
    self.toolbox_target = None;
    self.monitor_specs.clear();
    self.script_glows.clear();
    self.block_glows.clear();
    self.flyout_dirty = true;
    self.layout_dirty = true;
    ```
- **Verification:**
  - Load project A with Pen extension, then File → New (or load empty project B) → Pen category and Pen block definitions are completely gone.

---

## 8. Comments, Field Widgets & Workspace Navigation

### 8.1 Fix Child-Block Drag Double-Offset Comment Teleport
- **Current buggy code (`crates/rw-blocks/src/lib.rs:119-128, 1061`, `input.rs:500-508`):**
  - When a user detaches and drags a **child** block that has an attached comment, `before.blocks[&drag.root].at` is `Pos2::ZERO` (child blocks only have relative layout positions, not workspace `at` coordinates!). Computing `delta = final_at - before.blocks[&drag.root].at` adds the full `final_at` vector onto `comment.at`, teleporting the comment to `2x` the coordinates!
- **Proposed fix:**
  - Add `origin_at: Pos2` to `Drag` (`lib.rs:119-128`), initialized on drag start from `self.layout.block(&id).map(|b| b.at).unwrap_or(block.at)` (the block's actual world position before pickup!).
  - In `input.rs:500-508`: compute `let delta = final_at - drag.origin_at;` when shifting comments attached to `drag.root` or its descendants.
- **Verification:**
  - Attach a comment to the 2nd block in a stack at `(200, 200)`, drag that child block `+50 px` right to `(250, 200)` → attached comment moves exactly `+50 px` right (not `+250 px`!).

### 8.2 `Clean up Blocks` Moves Attached Comments + Top Margin
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:1024-1040`):**
  - `MenuAction::Cleanup` moves root blocks to `(x, y)` without moving attached comments (leaving comments stranded far from their blocks), and starts `y` without accounting for hat blocks' `-16.5` / `-20.0` top protrusion (causing the top hat to clip/overlap above `y = 0`).
- **Reference TurboWarp specification (`reference/scratch-blocks/core/workspace_svg.js:1580-1610`):**
  - `cleanUp()` starts `cursorY = 0` (with top margin `>= 20 wu` for hat peaks), stacks roots vertically with `40 wu` spacing (matching `GRID_UNIT * 10`), and moves every block via `block.moveBy(dx, dy)` which automatically translates all comments attached to any block in the script by `(dx, dy)`!
- **Proposed fix:**
  - In `widgets.rs:1024-1040`:
    - For each root `id`, read `bounds = self.layout.script_bounds(&id)` (whose `min.y` is negative for hats: `-16.5` or `-20.0`).
    - Set `new_at = pos2(cursor_x, cursor_y - bounds.min.y)` (ensuring the visual top of every hat sits cleanly at `cursor_y` with zero overlap!).
    - Compute `delta = new_at - old_at`.
    - For every comment attached to any block in `self.workspace.descendants(&id)`, update `comment.at += delta` and emit `comment_move`.
    - Advance `cursor_y += bounds.height() + 40.0`.
- **Verification:**
  - Place a hat stack with an attached comment at `(500, 400)` and another hat stack at `(100, 100)`, run `"Clean up Blocks"` → both stacks align vertically with non-overlapping hat peaks and the comment moves by the exact same `(dx, dy)` as its block.

### 8.3 Inline Comment Editing & Prevent Pan on Comment Body Drag
- **Current buggy code (`crates/rw-blocks/src/input.rs:181-218, 431-446`, `widgets.rs:632-739`):**
  - Clicking a comment body opens a modal `Dialog::Comment` instead of editing inline.
  - Dragging inside a comment body misses the comment header hit-test and falls through to `Press::Pan`, panning the entire workspace underneath the comment!
- **Reference TurboWarp specification (`reference/scratch-blocks/core/scratch_block_comment.js`, `scratch_bubble.js`):**
  - Comment header bar drags the comment; comment body `<textarea>` edits inline and captures pointer events (never panning the workspace); bottom-right resize handle resizes the comment (`min 120×70 wu`).
- **Proposed fix:**
  - Add `editing_comment: Option<Id>` to `BlocksEditor`.
  - In `input.rs:181-218` (mousedown hit-test order):
    1. Comment resize handle (`!c.minimized`) → `Press::CommentResize`.
    2. Comment header collapse / delete buttons → toggle / delete.
    3. Comment header bar → `Press::CommentDrag`.
    4. **Comment body (`!c.minimized && comment_body_rect(c).contains(world_pt)`)** → set `self.editing_comment = Some(c.id.clone())` and return immediately (do NOT fall through to `Press::Pan`!).
    5. Clicking outside clears `self.editing_comment = None` and commits `comment_change` if text changed.
  - In `widgets.rs:632-739`: When `self.editing_comment.as_deref() == Some(c.id.as_str())`, render an inline multiline **`rw_theme::TextInput::unframed(&mut c.text, body_rect, TextStyle::gui(16.0 * view.zoom), Color32::BLACK).multiline_rows(...)`** (NOT raw `egui::TextEdit::multiline`, see §8.3a!) with `ui.memory_mut(|m| m.request_focus(edit_id))` and localized placeholder (`"Say something..."`). Remove modal `Dialog::Comment` opening on comment click.
- **Verification:**
  - Click inside an expanded comment → cursor focuses inline inside the yellow box without any modal; typing updates comment text live; dragging inside the comment body selects text and does NOT pan the workspace.

### 8.3a [P0] Workspace Comments Reverse Mixed Bidi Text & Break Arabic Shaping
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:686-694, 720-726, 2036`):**
  - `widgets.rs:686-694` (minimized comment header preview): paints via raw `painter.with_clip_rect(...).text(header.center(), Align2::CENTER_CENTER, label, FontId::proportional(16.0 * view.zoom), Color32::BLACK)`.
  - `widgets.rs:720-726` (expanded comment body): paints via raw `painter.layout(body_text.to_owned(), FontId::proportional(16.0 * view.zoom), text_color, body.width().max(1.0))` + `body_painter.galley(...)`.
  - `widgets.rs:2036` (legacy modal comment editor `Dialog::Comment`): uses raw `egui::TextEdit::multiline(value)`.
  - **Root cause (`scratch/w3-fonts-typography-bidi/`):** `epaint` lacks UAX #9 Bidirectional reordering and Arabic contextual shaping! Mixed Bidi strings such as `"مرحبا Sprite1 123 عالم"` render reversed character-by-character (`"321 1etirpS"`) with disconnected isolated Arabic glyphs!
- **Reference TurboWarp specification (`reference/scratch-blocks/core/scratch_block_comment.js`):**
  - Comment headers (SVG `<text>`) and comment bodies (`<textarea>`) use the browser's full HarfBuzz/ICU UAX #9 Bidi reordering and Arabic/Indic/CJK shaping.
- **Proposed fix:**
  - **Minimized comment header (`widgets.rs:686-694`):** Replace `painter.text(...)` with `rw_theme::text`:
    ```rust
    let style = TextStyle::gui(16.0 * view.zoom);
    let max_w = (header.width() - 64.0 * view.zoom).max(1.0);
    let shaped = rw_theme::text::layout(ui.ctx(), &label, style, Overflow::Ellipsis(max_w));
    let pos = pos2(
        header.center().x - shaped.size.x * 0.5,
        header.center().y - shaped.size.y * 0.5,
    );
    shaped.paint(&painter.with_clip_rect(header.shrink2(vec2(32.0, 0.0) * view.zoom)), pos, Color32::BLACK);
    ```
  - **Expanded non-editing comment body (`widgets.rs:720-726`):** Replace `painter.layout(...)` + `body_painter.galley(...)` with `rw_theme::text::layout(ui.ctx(), body_text, TextStyle::gui(16.0 * view.zoom), Overflow::Wrap(body.width().max(1.0)))` and `shaped.paint(&body_painter, body.min, text_color)` (aligning to `body.right()` in RTL when `rw_i18n::is_rtl()`).
  - **Editing comment body (`widgets.rs:711-727` inline edit from §8.3, and `widgets.rs:2036` if `Dialog::Comment` remains as fallback):** Use `rw_theme::TextInput::unframed(&mut comment.text, body, TextStyle::gui(16.0 * view.zoom), Color32::BLACK).multiline_rows(...)` (or `rw_theme::TextInput::multiline(&mut value, theme).rows(4)` in `Dialog::Comment`), which delegates visual shaping to `rw_theme::text` (Canvas2D-backed browser shaping/Bidi on wasm32, HarfRust on native)!
- **Verification:**
  - Create a workspace comment containing `"مرحبا Sprite1 123 عالم"`, inspect both expanded, minimized, and inline-editing states: `"Sprite1"` and `"123"` read left-to-right (never `"321 1etirpS"`), Arabic letters join cleanly in proper contextual forms, and RTL layout aligns correctly.

### 8.4 `field_angle` Protractor Dial (`120×120`, 15° Snap, Live Sync, `180` Normalization)
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:1227-1266, 1730-1753, 2491-2510`):**
  - Renders `field_angle` as a plain text input without the protractor dial `DropDownDiv`.
  - Normalization (`widgets.rs:2505`) uses `rem_euclid(360.0)` with `> 180.0` vs `>= 180.0` bug that maps `180` to `-180` instead of keeping `180` and mapping `-180` to `180`!
- **Reference TurboWarp specification (`reference/scratch-blocks/core/field_angle.js:40-360`):**
  - `DropDownDiv` content: `120 × 120` px (`HALF = 60`, `RADIUS = 47`, `HANDLE_RADIUS = 10`, `ARROW_WIDTH = 12`).
  - Visuals:
    - Circle centered `(60, 60)`, radius `47`, fill `colourSecondary`, `1px` stroke `colourTertiary`.
    - Swept wedge gauge from `0°` (12 o'clock, clockwise positive!) to current angle in `rgba(255,255,255,0.2)` with `1px` white edge.
    - 24 tick marks around circumference at every `15°` (major ticks at `0°/90°/180°/-90°` longer: `6px` vs `3px`).
    - Dashed `0°` vertical reference line from center to top; solid moving radius line to handle; center dot `r = 2`.
    - Draggable white circular handle `r = 10` at `(60 + 47*sin(rad), 60 - 47*cos(rad))` with `3px` `rgba(0,0,0,0.15)` glow and rotated direction arrow in `colourPrimary`.
  - Interaction:
    - Inline `TextEdit` positioned over `edit.anchor` stays active while the protractor `DropDownDiv` is open below/above; typing updates the dial live, and dragging/clicking the dial updates the text input & block live!
    - Dial click/drag computes clockwise angle from 12 o'clock (`atan2(dx, -dy).to_degrees()`) and snaps to `15°` increments (`(deg / 15.0).round() * 15.0`).
  - Normalization (`field_angle.js:244-275`, `WRAP_ROUND = 180`):
    ```rust
    fn normalize_angle(mut n: f64) -> f64 {
        n %= 360.0;
        if n < 0.0 { n += 360.0; }
        if n > 180.0 { n -= 360.0; }
        if n == -180.0 || n == -0.0 { n = if n == -180.0 { 180.0 } else { 0.0 }; }
        n
    }
    ```
    (`180` stays `180`, `-180` becomes `180`, `270` becomes `-90`, `-90` stays `-90`.)
- **Verification:**
  - Click `point in direction (90)` → `120×120` protractor opens with inline input at `90`; dragging to 6 o'clock snaps to `180` (NOT `-180`); typing `-180` normalizes to `180`; typing `45` rotates handle to 1:30 live.

### 8.5 `field_note` Piano Widget (Decimal `60.5`, Glissando, Octave 10, `displayed_octave`, `"C (60)"`, Inline Input)
- **Current buggy code (`crates/rw-blocks/src/special_fields.rs:69-164`, `widgets.rs:1613-1626, 1796-1801`):**
  - Parses note as integer (`i32`), truncating decimals like `60.5`!
  - Click-only keys (no glissando drag across keys).
  - Derives displayed octave from `note / 12` on every frame, so clicking octave `>` / `<` either breaks or cannot reach octave 10 (`120..=130`), and doesn't play the shifted note.
  - Label format misses `"C (60)"` (`"{name} ({floor(note)})"`) and C key labels `"C({low})"` / `"C({low+12})"`.
  - No inline text input over `edit.anchor` synchronized with the piano.
- **Reference TurboWarp specification (`reference/scratch-blocks/core/field_note.js:50-560`):**
  - Valid range: `0.0..=130.0` (accepts decimals like `60.5`!). Piano highlights `floor(note) as i32`.
  - Add `displayed_octave: Option<i32>` (`0..=10`) and `last_glissando_pitch: Option<i32>` to `FieldEdit`.
  - Octave `0..=10`: keys span `low = octave * 12 ..= (low + 12).min(130)` (so octave 10 shows C(120)..A#(130), disabling keys `> 130`).
  - Clicking `<` / `>` decrements/increments `displayed_octave` (clamped `0..=10`), shifts `note` by `±12` clamped to `0..=130`, updates text & block live, and triggers `playNote` preview!
  - Glissando: allocate piano area with `Sense::click_and_drag()`; while pointer is down, hit-test black keys first then white keys; whenever hovered pitch `!= last_glissando_pitch`, update `note`, `edit.text`, `last_glissando_pitch`, and play note preview.
  - Header label: `format!("{} ({})", note_name(pitch), pitch)` (e.g. `"C (60)"`); bottom of lowest & highest C white keys show `"C(60)"` / `"C(72)"` (matching `low` / `low + 12`).
  - Inline `TextEdit` positioned over `edit.anchor` stays synchronized bidirectionally with the piano.
- **Verification:**
  - Open `play note (60)`: header reads `"C (60)"`, C keys read `"C(60)"` and `"C(72)"`; typing `60.5` commits `60.5` (not `60`); dragging horizontally across white keys plays glissando; clicking `>` reaches octave 10 (`120..130`).

### 8.6 `field_number` Raw String Preservation (`""`, `"1e5"`, `"-0"`)
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:1794-1796, 2491-2510`):**
  - Parses numeric input to `f64` and formats back with `n.to_string()`, clobbering `""` → `"0"`, `"1e5"` → `"100000"`, and `"-0"` → `"0"`.
- **Reference TurboWarp specification (`reference/scratch-blocks/core/field_number.js:240-290`):**
  - `field_number` accepts empty string `""`, scientific notation `"1e5"` / `"1.5e-3"`, and `"-0"` verbatim; it only strips invalid non-numeric characters while keeping the user's valid numeric string representation intact (and respects `min`/`max`/`precision` constraints when specified, e.g. `math_positive_number` / `math_whole_number`).
- **Proposed fix:**
  - In `widgets.rs:2491-2510` (`validate_number`):
    - If `text.is_empty()` and `min.is_none()` → return `""` verbatim!
    - If `text.parse::<f64>().is_ok()` and `n.is_finite()` and satisfies `min`/`max`/`precision` (i.e. `min.is_none_or(|m| n >= m)` and `max.is_none_or(|m| n <= m)` and `(precision != Some(1.0) || n.fract() == 0.0)`): return `text.trim().to_owned()` **verbatim** without reformatting through `f64::to_string()`!
- **Verification:**
  - Enter `""`, `"1e5"`, and `"-0"` into `move (10) steps` → block field stores exact `""`, `"1e5"`, `"-0"` respectively.

### 8.7 `field_colour` Exact Styling (`166px`, Rounded Tracks, Thumb Padding, Hex Swatch, `+20px` Flip Gap)
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:1252-1263, 1627-1677, 2430-2489`, `crates/rw-addons/src/blocks.rs:1456-1485`):**
  - Content width differs from `166px`; slider tracks are sharp rectangles instead of `border-radius: 11px` pills; thumbs lack proper `26×26` sizing, `4px rgba(0,0,0,0.15)` shadow, and `20px` bottom padding; `color-picker` addon hex input lacks its preview swatch; `DropDownDiv` vertical flip gap `PADDING_Y` is `12.0` instead of `20.0`.
- **Reference TurboWarp specification (`reference/scratch-blocks/core/field_colour_slider.js:60-240`, `core/css.js:355-430`, `core/dropdowndiv.js:89`):**
  - `DropDownDiv.PADDING_Y = 20.0` (used for both below/above placement gap).
  - Content width = `166px` (`150px` slider track width + `8px` left/right margin; `22px` track height with `11px` corner radius; `1px` `rgba(0,0,0,0.15)` track border).
  - Slider thumb: `26 × 26` px white circle (`r = 13`) with `4px` `rgba(0,0,0,0.15)` halo shadow, centered vertically on the `22px` track, with `20px` spacing between sliders and bottom padding so the thumb never clips against the popup edge.
  - Live updates on every slider drag frame (`on_change` commits live preview to block).
  - `color-picker` addon (`crates/rw-addons/src/blocks.rs:1456-1485`): Render a `20 × 20` px rounded (`4px`) color preview swatch (showing current `#RRGGBB` fill + `1px` border) directly beside the hex `TextEdit`.
- **Verification:**
  - Open `touching color [#...]` picker: verify `166px` inner width, rounded `11px` tracks, unclipped `26×26` thumbs, live color update on drag, hex swatch when `color-picker` addon is active, and `20px` gap when flipped above a bottom-of-screen block.

### 8.8 Middle-Mouse Workspace Pan & `Shift + Wheel` Horizontal Scroll
- **Current buggy code (`crates/rw-blocks/src/input.rs:17-91, 179-220, 272-275`):**
  - `Shift + Wheel` scrolls vertically instead of horizontally.
  - Middle-mouse drag on the workspace does not pan the canvas.
- **Reference TurboWarp specification (`reference/scratch-blocks/core/workspace_svg.js:1765-1790`, `gesture.js`):**
  - `Shift + Wheel` (when `wheel.x == 0.0 && wheel.y != 0.0`): pans horizontally (`self.pan.x += wheel.y`).
  - Middle-mouse drag on workspace (`PointerButton::Middle`, displacement `>= 3.0 px`): pans the workspace (`Press::Pan`), while a clean middle-click (`< 3.0 px` movement) still triggers `middle-click-popup` / `jump-to-def` addons!
- **Proposed fix:**
  - `input.rs:17-91` (wheel handling):
    ```rust
    if !modifiers.ctrl && !modifiers.command {
        if modifiers.shift && wheel.x == 0.0 && wheel.y != 0.0 {
            self.pan.x += wheel.y;
        } else {
            self.pan += wheel;
        }
    }
    ```
  - `input.rs:179-220, 272-275`: On `PointerButton::Middle` press inside `workspace`: record `Press::MiddleCandidate { start: pointer, orig_pan: self.pan }`. Once `pointer.distance(start) >= 3.0`, promote to `Press::Pan`; if released before `3.0 px`, invoke the existing middle-click addon hook (`middle-click-popup` / `jump-to-def`).
- **Verification:**
  - `Shift + Wheel` over workspace scrolls horizontally (`pan.x` changes, `pan.y` unchanged).
  - Middle-mouse drag pans the workspace; stationary middle-click still opens `middle-click-popup` when enabled.

---

## 9. Toolbox & Flyout Practical Parity (9 Findings from `e6901073`)

### 9.1 [P0] Clicking Stack & Reporter Blocks Directly in the Flyout + Visual Report Over Flyout
- **Current buggy code:**
  - `crates/rw-blocks/src/input.rs:623-629`:
    ```rust
    } else if !from_flyout {
        self.selected_block = Some(block.id.clone());
        send(
            rt,
            json!({"type":"ui","element":"stackclick","blockId":block.id}),
        );
    }
    ```
    Completely blocks clicking stack or reporter blocks inside the flyout!
  - Even if `!from_flyout` were removed, `self.flyout.workspace` blocks are never registered in `vm.runtime.flyoutBlocks` unless a checkbox was toggled, so `vm.runtime.flyoutBlocks.blocklyListen({type:'ui', element:'stackclick', blockId})` would find no block in `flyoutBlocks`!
  - `crates/rw-blocks/src/widgets.rs:296-324`: Only resolves `self.report` in `self.layout.block(id)` and paints clipped to `wp` (workspace), so a `VISUAL_REPORT` emitted for a clicked flyout reporter is invisible!
- **Reference TurboWarp specification (`reference/scratch-blocks/core/gesture.js:615-640`, `reference/scratch-vm/src/engine/runtime.js:flyoutBlockListener`):**
  - Clicking a block (stack or reporter) in the flyout fires `Blockly.Events.Ui(block, 'stackclick', undefined, undefined)` on the **flyout workspace**, which `vm.flyoutBlockListener` (`listener: "flyout"`) receives and executes against `vm.runtime.flyoutBlocks`!
  - Executing a stack block (e.g. `move (10) steps`) moves the sprite immediately; executing a reporter block (e.g. `x position`, `my variable`, `pick random 1 to 10`) emits `VISUAL_REPORT` with `{id: flyoutBlockId, value}` and displays the value bubble anchored to that flyout block!
- **Proposed fix:**
  1. **Register flyout block in `vm.runtime.flyoutBlocks` on click (`input.rs:623-629`):**
     - Factor out a helper `ensure_flyout_block_registered(&mut self, source: &Id, target_id: &Id, rt: &mut dyn Runtime)` (shared between checkbox click at `L669-692` and flyout block click!).
     - When `from_flyout == true` and a block is clicked (not a field edit, button, or checkbox):
       - Compute its canonical flyout block ID (`monitor_id` if checkboxed, else `block.id.clone()` — using the root block of the flyout script!).
       - Call `ensure_flyout_block_registered(&root_id, &flyout_vm_id, rt)` (which emits `{"type":"create","listener":"flyout","blockId":flyout_vm_id,"ids":ids,"xml":...}` plus field updates if its XML changed since `self.flyout_registered_specs`).
       - Emit `{"type":"ui","listener":"flyout","element":"stackclick","blockId":flyout_vm_id}`!
       - Also ensure `web/host.js`'s `blocksEvent` handler routes `event.listener === 'flyout'` to `vm.flyoutBlockListener(event)` (verified: `host.js` already routes `listener === 'flyout'` for `create`/`change`; verify `ui` + `stackclick` also routes to `vm.flyoutBlockListener`!).
     - Record `self.flyout_report_map: HashMap<Id, Id>` (`flyout_vm_id -> local_flyout_block_id`) so `Event::VisualReport { id, value }` always finds the right block in `self.flyout.layout` even when `flyout_vm_id` is a variable ID or canonical opcode!
  2. **Paint `VISUAL_REPORT` over flyout (`widgets.rs:296-324`):**
     - Covered in §3.2: paint `self.report` AFTER the flyout pass, clipped to `outer`, looking up `id` in `self.layout.block(id)` first, then `self.flyout.layout.block(mapped_id)` using `self.flyout_view(flyout)`!
- **Verification:**
  - Click `move (10) steps` directly in the Motion flyout → Sprite1 `x` increases by `10`.
  - Click `x position` or `my variable` directly in the flyout → value bubble pops up over the flyout showing the current value!

### 9.2 [P0] Five Global Sensing Monitors Must Use Canonical Opcode IDs (Not Target-Prefixed IDs)
- **Current buggy code (`crates/rw-blocks/src/toolbox.rs:808-825`):**
  ```rust
  match block.opcode.as_str() {
      "data_variable" => block.fields.get("VARIABLE")?.id.clone(),
      "data_listcontents" => block.fields.get("LIST")?.id.clone(),
      _ if !id.starts_with('@') => Some(id.clone()),
      _ if defaults.target.is_empty() => Some(block.opcode.clone()),
      _ => Some(format!("{}_{}", defaults.target, block.opcode)),
  }
  ```
  - In `data/toolbox-sprite.xml` & `data/toolbox-stage.xml`, target-scoped monitors (`xposition`, `yposition`, `direction`, `costumenumbername`, `size`, `volume`) already have explicit `id="@TARGET@_..."` attributes, whereas the **five global Sensing monitors** (`sensing_mousedown`, `sensing_mousex`, `sensing_mousey`, `sensing_dayssince2000`, `sensing_username`, plus any global extension monitor with no explicit `id` attribute!) get synthetic `@...` IDs during XML parsing and fall into `_ => Some(format!("{}_{}", defaults.target, block.opcode))`!
  - **Confirmed bug (`edge-cases.json`):** Checking `username` on Sprite1 creates `,93]]R9L..._sensing_username`, then switching to Stage leaves the checkbox unchecked and creates a DUPLICATE `R~cCV:GA..._sensing_username` monitor, breaking `.sb3` monitor sync!
- **Reference TurboWarp specification (`reference/scratch-blocks/core/flyout_base.js:65-68`):**
  ```js
  this.workspace_.newBlock = function(type, id) {
    // Use `type` if `id` isn't passed. `this` will be workspace.
    return newBlock.call(this, type, id || type);
  };
  ```
  Any flyout block WITHOUT an explicit XML `id` attribute uses its `opcode` (`type`) verbatim as its block/monitor ID (e.g. `"sensing_username"`, `"sensing_mousedown"`, `"sensing_mousex"`, `"sensing_mousey"`, `"sensing_dayssince2000"`, `"sensing_timer"`, `"sensing_loudness"`, `"sensing_answer"`, `"sensing_current"`).
- **Proposed fix:**
  - Simplify `toolbox.rs:818-824` to:
    ```rust
    match block.opcode.as_str() {
        "data_variable" => block.fields.get("VARIABLE")?.id.clone(),
        "data_listcontents" => block.fields.get("LIST")?.id.clone(),
        _ if !id.starts_with('@') => Some(id.clone()),
        _ => Some(block.opcode.clone()),
    }
    ```
  - Verify `toolbox-sprite.xml` and `toolbox-stage.xml`: all per-target monitors (`motion_xposition`, `motion_yposition`, `motion_direction`, `looks_costumenumbername`, `looks_size`, `sound_volume`) already specify `id="@TARGET@_..."` so `!id.starts_with('@')` returns their target-prefixed ID, while all global monitors (`sensing_username`, `sensing_mousex`, `sensing_mousey`, `sensing_mousedown`, `sensing_dayssince2000`, etc.) have no `id` attribute and now cleanly return `block.opcode.clone()`!
- **Verification:**
  - Check `username` on Sprite1 → monitor ID is `"sensing_username"` (no target prefix).
  - Switch to Stage → `username` checkbox is ALREADY checked, and unchecking it hides the exact same `"sensing_username"` monitor with zero duplicates!

### 9.3 [P0] Hiding Monitor From Stage Breaks Flyout Checkbox Sync (Cross-Reference Batch 5)
- **Current buggy code (`web/events.js:231-242`):**
  - `vm.on('MONITORS_UPDATE', ...)` emits `monitorsUpdate` to Rust, but never updates `vm.runtime.monitorBlocks.getBlock(monitor.id).isMonitored = Boolean(monitor.visible)`.
  - When a user right-clicks a monitor on the Stage and clicks `"hide"`, `monitorBlocks.getBlock(id).isMonitored` stays `true`, causing the VM to reject the next checkbox click or desync when switching sprites!
- **Reference TurboWarp specification (`reference/scratch-gui/src/containers/blocks.jsx:516-527`):**
  ```js
  for (const monitor of monitors.values()) {
      const blockId = monitor.get('id');
      const isVisible = monitor.get('visible');
      flyout.setCheckboxState(blockId, isVisible);
      const block = this.props.vm.runtime.monitorBlocks.getBlock(blockId);
      if (block) {
          block.isMonitored = isVisible;
      }
  }
  ```
- **Proposed fix (cross-referenced with Batch 5):**
  - Inside `vm.on('MONITORS_UPDATE', ...)` in `web/events.js:231-242`, sync `monitorBlocks` on every monitor update:
    ```js
    for (const monitor of monitors) {
        const block = runtime.monitorBlocks.getBlock(monitor.id);
        if (block) {
            block.isMonitored = Boolean(monitor.visible);
        }
    }
    ```
  - Also verify in `crates/rw-blocks/src/lib.rs` that `Event::MonitorsUpdate` replaces `self.monitors` completely from the visible monitor IDs (so hiding a monitor from Stage immediately unchecks the flyout checkbox!).
- **Verification:**
  - Show `my variable` monitor, right-click monitor on Stage → `"hide"` → flyout checkbox immediately unchecks, `vm.runtime.monitorBlocks.getBlock(id).isMonitored === false`, and clicking the flyout checkbox once shows it again cleanly.

### 9.4 [P1] Default Costume / Backdrop / Sound Shadow in Flyout Picks `.last()`
- **Current buggy code (`crates/rw-blocks/src/toolbox.rs:78-94`):**
  - `Defaults::new` uses `t.costumes.get(t.current_costume)` for costume/backdrop and `t.sounds.first()` for sound.
- **Reference TurboWarp specification (`reference/scratch-gui/src/containers/blocks.jsx:448-459`):**
  ```js
  targetCostumes[targetCostumes.length - 1].name,
  stageCostumes[stageCostumes.length - 1].name,
  targetSounds.length > 0 ? targetSounds[targetSounds.length - 1].name : '',
  ```
  TurboWarp always fills flyout costume, backdrop, and sound shadow defaults with the **last** item (`.last()`).
- **Proposed fix:**
  - Update `toolbox.rs:78-94`:
    ```rust
    let last_costume = |target: Option<&Target>| {
        target
            .and_then(|t| t.costumes.last())
            .map(|c| c.name.clone())
            .unwrap_or_default()
    };
    // ...
    costume: last_costume(target),
    backdrop: last_costume(state.targets.iter().find(|t| t.is_stage)),
    sound: target
        .and_then(|t| t.sounds.last())
        .map(|s| s.name.clone())
        .unwrap_or_default(),
    ```
  - Bonus performance benefit: eliminates `current_costume` churn during animation playback (§4.5)!
- **Verification:**
  - On default Cat sprite (`costume1`, `costume2`, `currentCostume = 0`), Looks flyout `switch costume to [...]` displays `"costume2"`.

### 9.5 [P2] Category Rail Highlight Flickers During Click-to-Jump
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:555-560`):**
  ```rust
  let selected = self
      .flyout
      .categories
      .iter()
      .rposition(|c| c.y * START_SCALE <= self.flyout_scroll + 1.0)
      .unwrap_or(0);
  ```
  Ignores `self.flyout_scroll_target` during smooth scroll animation, causing intermediate categories to flash highlighted as the flyout scrolls past them!
- **Reference TurboWarp specification (`reference/scratch-blocks/core/toolbox.js`):**
  - Clicking a category immediately highlights the target category and holds it steady throughout the scroll animation.
- **Proposed fix:**
  - In `widgets.rs:555-560`:
    ```rust
    let effective_scroll = self.flyout_scroll_target.unwrap_or(self.flyout_scroll);
    let selected = self
        .flyout
        .categories
        .iter()
        .rposition(|c| c.y * START_SCALE <= effective_scroll + 1.0)
        .unwrap_or(0);
    ```
- **Verification:**
  - Click `"My Blocks"` from `"Motion"` → `"My Blocks"` highlights immediately and remains highlighted without flashing intermediate categories during the scroll animation.

### 9.6 [P2] Variable / List Ordering in Flyout
- Covered in full in **§6.4** (`toolbox.rs:458`): remove `v.local` primary sort key and sort cloud variables first, then case-insensitive natural name order (matching `variable_model.js:114-116` `Blockly.scratchBlocksUtils.compareStrings`).

### 9.7 [P2] Dragging Block to Far-Left Viewport Edge (`x = 0`) Cancels Instead of Deleting
- **Current buggy code (`crates/rw-blocks/src/lib.rs:856`, `input.rs:480-489`):**
  - `let rect = outer.translate(Vec2::splat(1.0));` shifts `categories.left()` to `outer.left() + 1.0` (`x = 1.0`). When a user drags a block all the way to the left viewport edge (`pointer.x == 0.0`), `categories.contains(pos2(0.0, y)) || flyout.contains(pos2(0.0, y))` evaluates to **`false`**, cancelling the drag instead of deleting the block!
- **Reference TurboWarp specification (`reference/scratch-blocks/core/flyout_vertical.js:getClientRect`):**
  - Blockly extends the flyout delete area to `-BIG_NUM` on the left in LTR (and `+BIG_NUM` on the right in RTL) so dragging anywhere past the toolbox/flyout edge deletes the block cleanly.
- **Proposed fix:**
  - In `input.rs:480-489` (delete-zone test on drag release and cursor feedback during drag):
    - In LTR: `let in_delete_zone = pointer.x <= flyout.right() && pointer.y >= outer.top() && pointer.y <= outer.bottom();` (when flyout is hidden, use `categories.right()`).
    - In RTL: `let in_delete_zone = pointer.x >= flyout.left() && pointer.y >= outer.top() && pointer.y <= outer.bottom();` (when flyout is hidden, use `categories.left()`).
- **Verification:**
  - Drag a workspace block to `pos2(0.0, 300.0)` and release → block is deleted cleanly (and in RTL, dragging to `pos2(1279.0, 300.0)` deletes cleanly).

### 9.8 [P2] Core Extension Category Override IDs (`events` / `variables` / `myBlocks`)
- **Current buggy code (`crates/rw-blocks/src/toolbox.rs:159`):**
  ```rust
  let extension_id = if id == "myBlocks" { "procedures" } else { id };
  ```
  Only maps `"myBlocks" -> "procedures"`, missing `"events" -> "event"` and `"variables" -> "data"`!
- **Reference TurboWarp specification (`reference/scratch-gui/src/lib/make-toolbox-xml.js`):**
  - Core category XML IDs vs VM extension IDs:
    - `"events"` ↔ `"event"`
    - `"variables"` ↔ `"data"`
    - `"myBlocks"` ↔ `"procedures"`
- **Proposed fix:**
  - Update `toolbox.rs:159`:
    ```rust
    let extension_id = match id {
        "myBlocks" => "procedures",
        "events" => "event",
        "variables" => "data",
        other => other,
    };
    ```
- **Verification:**
  - Unit test: extension XML with `<category id="event">` or `<category id="data">` replaces the built-in Events / Variables category rather than duplicating it at the bottom of the category rail.

### 9.9 [P2] Flyout Checkbox Hit-Target & Immediate Mousedown Interaction
- **Current buggy code (`crates/rw-blocks/src/input.rs:156-179, 660-702`):**
  - Checkbox hit-target only expands by `.expand(3.0)` (`input.rs:664`) and is only handled on release inside `click_flyout`, so slight pointer movement during a click enters `Press::FlyoutScroll` and drops the checkbox toggle!
- **Reference TurboWarp specification (`reference/scratch-blocks/core/flyout_vertical.js:96, 611`):**
  - `CHECKBOX_TOUCH_PADDING = 12` (12 wu touch/click hit slop around the 25×25 checkbox) and mousedown on a checkbox toggles immediately without starting a flyout scroll drag.
- **Proposed fix:**
  - In `input.rs:156-179` (flyout mousedown): check `self.flyout.checkboxes.iter().find(|c| c.rect.expand(12.0).contains(point))` BEFORE block hit-testing and BEFORE falling through to `Press::FlyoutScroll`.
  - Toggle the checkbox immediately on mousedown (or capture `Press::Checkbox(id)` so small jitter never scrolls the flyout and toggles cleanly on press/release) with `.expand(12.0)` hit slop (clamped so adjacent checkboxes don't overlap vertically — `min(12.0, gap * 0.5)`).
- **Verification:**
  - Clicking `8 wu` outside the visual checkbox edge or clicking with `4 px` micro-drag reliably toggles the monitor checkbox without scrolling the flyout.

---

## 10. Context Menu & Duplicate/Delete Parity (6 P1 + P2 Findings from `6a010680`)

### 10.1 [P1-1] `"Delete Block"` Instead of `"Delete N Blocks"` & `can_delete_stack` Consistency
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:842-846, 1002`):**
  ```rust
  entry(
      self.can_delete_stack(&self.workspace, id, false),
      "Delete Block",
      MenuAction::Delete(id.clone()),
  );
  // ...
  Some(MenuAction::Delete(id)) => self.remove_block(&id, true, rt),
  ```
  1. Hardcodes `"Delete Block"` even when deleting a C-block / block with nested inputs that removes `N > 1` non-shadow blocks!
  2. Checks `can_delete_stack(&self.workspace, id, false)` (`heal = false`) at menu construction while executing `remove_block(&id, true, rt)` (`heal = true`) on click — mismatched semantics (note: for `procedures_definition`, §5.4 forces `heal = false` and keeps the menu entry enabled with `PROCEDURE_USED` alert on blocked delete!).
- **Reference TurboWarp specification (`reference/scratch-blocks/core/contextmenu.js:231-244`):**
  ```js
  var descendantCount = block.getDescendants(false, true).length; // ignore shadows
  var nextBlock = block.getNextBlock();
  if (nextBlock) {
    descendantCount -= nextBlock.getDescendants(false, true).length;
  }
  text: descendantCount == 1
      ? Blockly.Msg.DELETE_BLOCK
      : Blockly.Msg.DELETE_X_BLOCKS.replace('%1', String(descendantCount))
  ```
- **Proposed fix:**
  - Add a helper `Workspace::delete_count(&self, id: &Id, heal: bool) -> usize` (ignoring `shadow` blocks; when `heal == true`, subtracting non-shadow descendants of `block.next` so blocks lower in the stack that survive deletion are not counted; when `block.opcode == "procedures_definition"`, `heal = false` per §5.4).
  - In `widgets.rs:842-846`:
    - Let `heal = block.opcode != "procedures_definition"`.
    - Compute `let count = self.workspace.delete_count(id, heal).max(1);`.
    - Format label: if `count == 1` → `definitions::block_msg_or("DELETE_BLOCK", "Delete Block")`, else `definitions::block_msg_or("DELETE_X_BLOCKS", "Delete %1 Blocks").replace("%1", &count.to_string())`.
    - Unify the enabled/guard check with `heal` (`can_delete_stack(&self.workspace, id, heal)` — keeping `procedures_definition` enabled so clicking shows the `PROCEDURE_USED` alert per §5.4).
- **Verification:**
  - Right-click a `repeat (10) { move (10) steps; turn right (15) }` C-block with another block stacked below it → menu reads `"Delete 3 Blocks"` (ignores shadow `10`/`15` and excludes the surviving block below).
  - Right-click a single `move (10) steps` block → menu reads `"Delete Block"`.

### 10.2 [P1-2] Workspace `Delete Block` (1 Block) Opens Confirmation Modal & `Delete Blocks` Modal Ignores `Enter`
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:1043, 2018-2050`):**
  - `Some(MenuAction::DeleteAll) => self.dialog = Some(Dialog::DeleteAll),` (`L1043`): ALWAYS opens `"Delete all 1 blocks?"` modal even when `self.block_count() == 1`.
  - `Dialog::DeleteAll` (`L2019-2050`): renders raw unstyled egui buttons and never binds `Key::Enter` to `accepted = true` (only `Escape` via `result.should_close()` works).
- **Reference TurboWarp specification (`reference/scratch-blocks/core/workspace_svg.js:1617-1627`):**
  ```js
  if (deleteCount < 2) {
    deleteNext();
  } else {
    Blockly.confirm(Blockly.Msg.DELETE_ALL_BLOCKS.replace('%1', String(deleteCount)), ...);
  }
  ```
- **Proposed fix:**
  - In `widgets.rs:1043`:
    ```rust
    Some(MenuAction::DeleteAll) => {
        if self.block_count() < 2 {
            self.submit_dialog(&Dialog::DeleteAll, state, rt);
        } else {
            self.dialog = Some(Dialog::DeleteAll);
        }
    }
    ```
  - In `widgets.rs:2015-2050`:
    - Handle `Key::Enter` (`ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter))`) to set `accepted = true` for `Dialog::DeleteAll` and `Dialog::DeleteVariable` (not multiline comment dialogs).
    - Localize the prompt with `DELETE_ALL_BLOCKS` (`"Delete all %1 blocks?"`) and style `Dialog::DeleteAll` / `Dialog::DeleteVariable` with TurboWarp's standard modal chrome (colored header bar `theme.looks_primary`, rounded corners `0.5rem`, primary/accent OK button, right-aligned `Cancel` / `OK` button row matching `procedure_dialog.rs` / `rw-gui` modals).
- **Verification:**
  - With 1 block on workspace, right-click workspace → `"Delete Block"` deletes immediately with no modal.
  - With 3 blocks on workspace, right-click workspace → `"Delete 3 Blocks"` opens TurboWarp-styled `"Delete all 3 blocks?"` modal; pressing `Enter` confirms and deletes all 3 blocks.

### 10.3 [P1-3] Duplicate `"Clean up Blocks"` + `"Clean up Blocks +"` (and Enabled on Empty Workspace)
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:887-891, 919-928`, `crates/rw-addons/src/blocks.rs:223-225`):**
  - `widgets.rs:887-891` always adds `"Clean up Blocks"` (`enabled: self.workspace.roots.len() > 1`), AND `rw-addons/src/blocks.rs:223-225` appends a second `"Clean up Blocks +"` (`BlockAction::CleanUpPlus`, unconditionally `enabled: true` even when `block_count == 0`!) whenever `editor-devtools` + `enableCleanUpPlus` is enabled.
- **Reference TurboWarp specification (`reference/scratch-gui/src/addons/addons/editor-devtools/DevTools.js:41-56`):**
  - `editor-devtools` **replaces** Blockly's built-in `CLEAN_UP` label (`blockly.Msg.CLEAN_UP = this.m("clean-plus")`) and overrides `WorkspaceSvg.prototype.cleanUp` in-place — there is ONLY ONE Clean Up entry!
  - Built-in `workspace_svg.js` enables Clean Up when `topBlocks.length > 0` (or `block_count > 0`; never enabled on an empty workspace!).
- **Proposed fix:**
  - In `crates/rw-blocks/src/widgets.rs:887-891`:
    ```rust
    let clean_up_plus = settings.as_deref().is_some_and(|s| {
        s.enabled("editor-devtools") && s.bool_setting("editor-devtools", "enableCleanUpPlus")
    });
    let clean_label = if clean_up_plus {
        rw_i18n::t("editor-devtools.clean-plus", "Clean up Blocks +")
    } else {
        definitions::block_msg_or("CLEAN_UP", "Clean up Blocks")
    };
    let clean_action = if clean_up_plus {
        MenuAction::BlockAddon(BlockAction::CleanUpPlus)
    } else {
        MenuAction::Cleanup
    };
    entry(self.block_count() > 0, &clean_label, clean_action);
    ```
  - In `crates/rw-addons/src/blocks.rs:223-225`: Remove `actions.push(BlockAction::CleanUpPlus)` from `block_menu(Menu::Workspace { .. })` (since `widgets.rs` now replaces the built-in entry directly, avoiding duplication!).
- **Verification:**
  - With `editor-devtools` enabled on an empty workspace: exactly ONE `"Clean up Blocks +"` entry appears, and it is **disabled**.
  - With blocks on workspace: clicking `"Clean up Blocks +"` runs the DevTools column cleanup. With `enableCleanUpPlus = false`, exactly ONE `"Clean up Blocks"` entry appears.

### 10.4 [P1-4] `block-switching` Raw Opcode `"motion xposition"` for Noop Options
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:907-917`):**
  ```rust
  let label = rule.msg.clone().unwrap_or_else(|| {
      rule.opcode
          .as_deref()
          .and_then(|opcode| definitions::definition(&self.definitions, opcode))
          .and_then(|definition| definition.rows.first())
          .map(|(label, _, _)| label.clone())
          .unwrap_or_else(|| block.opcode.replace('_', " "))
  });
  ```
  - When a `block-switching` rule is a noop entry (e.g., switching between `motion_xposition` / `motion_yposition` where the current block's own entry has `rule.opcode == None` and `rule.msg == None`), `rule.opcode.as_deref()` is `None`, falling straight through to `block.opcode.replace('_', " ")` → raw `"motion xposition"` (and even for non-noop rules, `definition.rows.first()` wasn't passed through `definitions::message()` after §2.1!).
- **Reference TurboWarp specification (`reference/scratch-gui/src/addons/addons/block-switching/userscript.js`):**
  - Every `block-switching` option displays the localized human-readable block label (e.g. `"x position"`, `"y position"`), never a raw opcode string.
- **Proposed fix:**
  - In `widgets.rs:907-917`:
    ```rust
    let target_opcode = rule.opcode.as_deref().unwrap_or(block.opcode.as_str());
    let label = rule.msg.clone().unwrap_or_else(|| {
        definitions::definition(&self.definitions, target_opcode)
            .and_then(|def| def.rows.first())
            .map(|(row_msg, _, _)| definitions::message(row_msg).into_owned())
            .unwrap_or_else(|| target_opcode.replace('_', " "))
    });
    ```
    (Strip placeholder tokens like `%1` if a block-switching fallback row ever contains arguments, or match `block-switching` message templates.)
- **Verification:**
  - Right-click `x position` with `block-switching` enabled: menu shows `"x position"` / `"y position"` (localized in active locale), NEVER `"motion xposition"`.

### 10.5 [P1-5] Inverted `Make Space` Visibility (`!at_root`)
- **Current buggy code (`crates/rw-addons/src/blocks.rs:236-240`):**
  ```rust
  if devtools {
      if !at_root {
          actions.push(BlockAction::MakeSpace);
      }
  ```
  - Only shows `"Make Space"` on child blocks (`!at_root`), hiding it on top-level/root blocks where users most often right-click to open space above/below a script!
- **Reference TurboWarp specification (`reference/scratch-gui/src/addons/addons/editor-devtools/DevTools.js:85-96, 196`):**
  - `createBlockContextMenu(..., { blocks: true })` unconditionally shows `"Make Space"` on EVERY non-shadow block (root or child), and `doCleanUp(block)` resolves `let makeSpaceForBlock = block && block.getRootBlock();` (`L196`).
- **Proposed fix:**
  - In `crates/rw-addons/src/blocks.rs:236-240`: Remove the `if !at_root` guard so `BlockAction::MakeSpace` is always pushed for `Menu::Block { is_shadow: false, .. }` when `devtools` is enabled.
  - Ensure `MakeSpace` handler in `rw-blocks` walks up to the root block of `id` (`workspace.root_of(&id)`) just like `DevTools.js:196`.
- **Verification:**
  - Right-click a top-level hat block (e.g. `when green flag clicked`) with `editor-devtools` enabled → `"Make Space"` appears and shifts overlapping stacks down cleanly.

### 10.6 [P1-6] Right-Click `Duplicate` Must Attach Cloned Stack to Pointer as Active Drag
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:997-1001`, `crates/rw-blocks/src/lib.rs:1147-1166`):**
  ```rust
  Some(MenuAction::Duplicate(id)) => {
      if let Some(block) = self.layout.block(&id) {
          self.paste_blocks(&self.workspace.clone(), &id, block.at, rt);
      }
  }
  ```
  - Drops the duplicated stack statically at a fixed offset instead of picking it up on the cursor! Users expecting to place a duplicated block directly into an input or stack have to click and drag it a second time.
- **Reference TurboWarp specification (`reference/scratch-blocks/core/scratch_blocks_utils.js:173-244`):**
  - `duplicateAndDragCallback(oldBlock, event)`: clones `oldBlock` (with fresh IDs including obscured shadow IDs), places it at `oldBlock`'s workspace position, and for mouse interactions immediately starts a drag (`ws.startDragWithFakeEvent(fakeEvent, newBlock)`) attached to the pointer (while touch offsets by `(+/-100, +100)` without active drag). Clicking once on the workspace drops/snaps it; dragging/clicking over the flyout deletes it; pressing `Escape` cancels and deletes the clone!
- **Proposed fix:**
  - Update `paste_blocks` (`lib.rs:1147-1166`) to return `Option<Id>` (the newly created root block's ID).
  - Add `from_duplicate: bool` (or `click_to_drop: bool`) to `Drag` (`lib.rs:119-128`):
    - In `widgets.rs:997-1001` (`MenuAction::Duplicate(id)`):
      - Clone the stack via `let Some(new_root) = self.paste_blocks(&self.workspace.clone(), &id, block.at, rt)` (at `block.at`, zero fixed offset for mouse).
      - Immediately begin an active drag on `new_root` (`self.start_drag(new_root, pointer, block.at, /*click_to_drop=*/true)`):
        - Pointer motion moves the floating stack smoothly with live snap-candidate highlights (`connect::snap`) even while no mouse button is held down!
        - Next primary click (or mousedown/up) drops and snaps the stack in place (or deletes it if over the toolbox/flyout delete zone, or shares it if over another sprite tile per §7.6).
        - Pressing `Escape` cancels and deletes the cloned stack cleanly (restoring pre-duplicate workspace state).
        - On touch input, keep the `(+/-100, +100)` offset drop without pointer-following drag (matching `scratch_blocks_utils.js:214-218`).
- **Verification:**
  - Right-click `move (10) steps` → click `"Duplicate"` → cloned block immediately follows mouse cursor with snap preview; moving to `(300, 200)` and left-clicking drops/snaps it there; pressing `Escape` instead deletes the clone.

### 10.7 [P2] Context Menu Group Dividers & Disabled `Paste` When Clipboard Empty
- **Current buggy code (`crates/rw-blocks/src/widgets.rs:954-995`, `crates/rw-addons/src/blocks.rs:220-222`):**
  - `widgets.rs:954-995` renders all context menu entries in one flat list with zero horizontal separators between core Scratch items, `block-switching` items, and `editor-devtools` items.
  - `crates/rw-addons/src/blocks.rs:220-222`: `if has_clipboard { actions.push(BlockAction::Paste); }` completely hides `"Paste"` when the clipboard is empty instead of showing it disabled.
- **Reference TurboWarp specification (`reference/scratch-gui/src/addons/addons/editor-devtools/DevTools.js:60-64, 88-104, 145-158`, `block-switching/userscript.js`):**
  - `DevTools.js:61`: `{ enabled: Boolean(blockly.clipboardXml_), text: this.m("paste"), separator: true }`.
  - Context menus draw a `1px` horizontal divider (`border-top: 1px solid rgba(0,0,0,0.15)` / `palette.get("contextMenuBorder")`) with `4px` vertical padding between distinct groups:
    1. Core block/workspace actions
    2. Variable/list switcher & rename/delete group (if present)
    3. `block-switching` options (if present)
    4. `editor-devtools` actions (`Make Space`, separator, `Copy All`/`Copy Block`/`Cut Block`; or `Paste` on workspace)
    5. Other addon actions (`blocks2image`, `copy-reporter`, etc.)
- **Proposed fix:**
  - Represent entries in `widgets.rs` with `struct MenuEntry { enabled: bool, label: String, action: MenuAction, separator_before: bool }`.
  - Set `separator_before: true` on the first item of each subsequent group (only painted if a previous item exists). In `widgets.rs:956`, before allocating the row when `entry.separator_before`, allocate `vec2(width, 9.0)` and paint a `1px` horizontal line at `rect.center().y` spanning `rect.left()..rect.right()` in `menu_border` (or `Color32::from_black_alpha(38)`).
  - In `crates/rw-addons/src/blocks.rs:218-226`: Return `(BlockAction, bool /*enabled*/)` (or always emit `BlockAction::Paste` when `devtools` is enabled and let `widgets.rs` pass `enabled = self.clipboard.is_some()` for `BlockAction::Paste`!), matching `DevTools.js:61`.
- **Verification:**
  - Right-click workspace with `editor-devtools` enabled and empty clipboard → `"Paste"` is visible below a horizontal divider and rendered disabled (`contextMenuDisabledForeground`).
  - Right-click a block with `block-switching` and `editor-devtools` enabled → horizontal dividers visually separate Core → `block-switching` → `Make Space` → `Copy All`/`Copy Block`/`Cut Block`.

---

## 11. Cross-Boundary Edits Summary

| File | Owner | Minimal Additive Change |
|---|---|---|
| `crates/rw-core/src/lib.rs` | `rw-core` | Add `TargetVariable` + `Target.variables: Vec<TargetVariable>` (`#[serde(default)]`); reset `procedure_returns_enabled = false` in `Event::ProjectLoaded`; add transient `dragging_block: bool` & `block_drop_targets: Vec<(String, [f32; 4])>` for cross-sprite DnD. |
| `crates/rw-bridge/src/lib.rs` (+ `web.rs`, `null.rs`) | `rw-bridge` | Add `fn extension_menu_options(&self, opcode: &str, field: &str) -> Option<Vec<(String, String)>>` with default `None`. |
| `crates/rw-i18n/src/{lib.rs,table.rs,detect.rs}` | `rw-i18n` | Add `Namespace::all_messages` & `rw_i18n::extension_messages()`; ensure `?locale=`/`?lang=` URL override precedence. |
| `crates/rw-theme/src/text/web.rs` | `rw-theme` | Add `rasterize_atlas_canvas` returning `HtmlCanvasElement` for zero-readback WebGPU upload; expose font ascent/middle baseline alignment. |
| `crates/rw-addons/src/blocks.rs` | `rw-addons` | Add `20×20` rounded color preview swatch beside `color-picker` hex input; in `block_menu` (`L214-260`), remove duplicate `CleanUpPlus` push (§10.3), remove `!at_root` guard on `MakeSpace` (§10.5), and always emit `Paste` (disabled when clipboard empty, §10.7). |
| `crates/rw-gui/src/menu_bar/settings.rs` | `rw-gui` | Pass `rw_i18n::extension_messages()` map as 2nd argument to `tw.setLocale`. |
| `crates/rw-gui/src/target_pane/{sprite_list.rs,stage_selector.rs}` | `rw-gui` | Register tile rects in `state.block_drop_targets` and render blue drop-hover border while `state.dragging_block` is true. |
| `crates/rw-app/src/lib.rs` | `rw-app` | Pass `rw_i18n::extension_messages()` to `tw.setLocale` on startup; clear `state.block_drop_targets` at frame start. |
| `web/host.js` | `web/` | Accept `(locale, messages)` in `tw.setLocale`; add `getExtensionMenu(opcode, field)`, `openURL`, and ID-to-block conversion in `shareBlocksToTarget`; verify `handleExtensionButtonPress` & `flyout` `stackclick` routing. |
| `web/events.js` | `web/` | Emit `target.variables` in `targetInfo`; intercept function `arg.options` into `extensionMenuFns` + emit `dynamicMenu`; update `runtime.monitorBlocks.getBlock(id).isMonitored = Boolean(m.visible)` inside `MONITORS_UPDATE` (cross-ref Batch 5). |

---

## 12. Recommended Implementation Order & Verification Checklist

1. **Phase A — Safety & Data Foundation:** §1.1–1.4 (XML control char strip, remove `.expect()`, cycle guards, dangling roots) + §2.1 (`generate.mjs` + regenerate `definitions.json`/`messages.json` + `definitions::message`) + §6.1 `Target.variables` + §7.7 `ProjectLoaded` cleanup.
2. **Phase B — i18n, Extensions & Toolbox/Flyout Parity:** §2.2–2.3 (`last_locale` invalidation, `extensionMessages`), §7.1–7.5 (`BUTTON` `callbackData`, dynamic function menus RPC, `menuIconURI` + wrap, `"media://"` strip, `$textField`), §9.1–9.9 (flyout click + report, canonical Sensing monitor IDs, `isMonitored` sync, `.last()` defaults, category flicker fix, var sort, `x = 0` delete zone, core override IDs, checkbox hit-target).
3. **Phase C — Geometry, Overlays & RTL:** §3.1–3.8 (`procedures_definition` 1-row inline, `VISUAL_REPORT`, `ScriptGlow` vs `BlockGlow`, analytic 1px stroke AA, extension separator `40/36 wu` + `+4 wu` icon, soft drag shadow, hat `-16.5`, physical SVG size + text baseline) + §2.4 (full RTL mirroring).
4. **Phase D — Procedures, Variables/Lists/Broadcasts, Cross-Sprite, Comments, Fields & Context Menus:** §5.1–5.6, §6.1–6.6, §7.6, §8.1–8.8, §10.1–10.7.
5. **Phase E — GPU Text Atlas & Hot-Loop Performance:** §4.1–4.6 (tile >2044px strings, restart `needed` on `atlas.reset()`, frustum-cull Pass 3 text, debounce zoom + `copy_external_image_to_texture`, stop 10Hz flyout rebuild, `skip_script` + `translate_script` on drag).
6. **Final Verification Gate:**
   - `cargo test --workspace`
   - `cargo clippy --workspace --all-targets`
   - `cargo build` (native) AND `cargo build --target wasm32-unknown-unknown -p rw-app --lib`
   - `node scratch/w3-verify-suite/verify_batches.mjs --suite=batch6` → both `b6_blocks_i18n_and_define_return` and `b6_extension_buttons_icons_and_script_glow` PASS with zero console/WASM errors.
   - Manual / Playwright spot-checks: RTL (`?locale=ar`), flyout click & value report, global Sensing monitors across Sprite/Stage, recursive `define` delete, cross-sprite drag & paste, `field_angle` / `field_note` / `field_colour` / `field_number`, inline comment edit, context menu parity (`Delete N Blocks`, 1-block immediate delete, `Enter` on `DeleteAll`, single `Clean up Blocks +`, `block-switching` noop labels, root `Make Space`, pointer-attached `Duplicate`, dividers & disabled `Paste`), and large-project drag/zoom perf.
