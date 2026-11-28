# User regression coverage

This page maps the bug classes users reported to the checks in `tools/verify/`, and records the
checks added in `tools/verify/extras/verify_user_regressions.mjs` (workflow job `Verify Extras (vreg)`).

Canonical environment for every assertion: 1280×720 CSS px, DPR 1, English unless the check says
otherwise, default red accent, Reference TurboWarp pinned by
`TURBOWARP_REF_COMMIT=28132778f766e97d1cc7553bc5e4f269c6737bb8`. Checks that compare pixels use
that build as the source of truth; checks that do not take exact values from `reference/` with the
source location written next to the assertion.

## Summary table

| Bug class | Existing checks (file :: check id) | What they assert | Gaps found | New check |
| --- | --- | --- | --- | --- |
| (a) Text / number inputs — focus, typing, commit on blur / Enter / Tab, IME, prompts | `tools/verify/verify_batches.mjs` :: `b10_buffered_input_and_small_stage_info` | Sprite-info `x` commits `42` on click-outside blur, `y` commits `-33` on Shift+Tab; Small Stage info card is 90–99px with no `ShowDirection` text overlap | Block text/number fields (`math_number`, `text` shadows) had no typing/commit test; `#answer` had no autofocus/typing/Enter test | `vreg_1_block_field_commit`, `vreg_2_ask_prompt_focus_enter` |
| | `tools/verify/extras/verify_b12_extras.mjs` :: `b12_extra_4_textinput_grapheme_cursor_and_ime_escape` | Sprite name / project title ZWJ + combining + Japanese cursor stepping and single Backspace; IME Escape cancels composition but preserves the existing prefix | — | — |
| | `tools/verify/extras/verify_b12_extras.mjs` :: `b12_extra_5_regression_guard_rtl_question_and_ext_color1` | Arabic RTL `#question` wrapper, button 0–10px from the answer left edge, answer padding, light-blue accent | Layout only, no typing/commit | covered by `vreg_2` |
| | `tools/verify/extras/verify_b5_extras.mjs` :: `b5_extra_5_fullscreen_escape_after_monitor_and_question` | `#answer` accepts text, `QUESTION(null)` hides the prompt and clears stale text, Escape exits fullscreen | — | — |
| | `tools/verify/extras/verify_w4_extras.mjs` :: `w4_project_title_select_all_and_clean_blur` | Project-title select-all and blur commit | — | — |
| (b) Dropdowns — block fields and searchable dropdowns | `tools/verify/verify_batches.mjs` :: `b3_searchable_dropdowns` | Searchable dropdown typed text is dark on white, ArrowDown+Enter selects a filtered option, non-shadow variable dropdown is orange not yellow | Plain `field_dropdown` (addon off) had no anchor / width / height / select check | `vreg_3_block_dropdown_plain` |
| | `tools/verify/verify_batches.mjs` :: `b6_blocks_i18n_and_define_return` | `sensing_of` PROPERTY searchable dropdown filters and selects the sprite-local `s2_secret` | — | — |
| | `tools/verify/extras/verify_b11_extras.mjs` :: `b11x_block_switching` | Block-switching menus show clean localized labels, no `%1` / raw opcodes | — | — |
| | `tools/verify/extras/verify_b9_extras.mjs` :: `g4_restore_points_player_embed_guard_and_dropdown_escape` | Restore-points interval dropdown: first Escape closes the dropdown, second closes the modal | — | — |
| (c) Card colours — sprite / costume / sound tiles, library cards, selected / hover per theme | `tools/verify/extras/verify_b12_extras.mjs` :: `b12_extra_1_light_blue_and_theme_tokens` | Dark selected Sprite1 card: white label text, accent footer/bar; dark Stage selector header white text; theme CSS vars | Only the *selected* sprite card; no hover/unselected or costume/sound tile pixels, no reference capture | `vreg_4_cards_reference_colors` |
| | `tools/verify/extras/verify_b4_extras.mjs` :: `b4_extra_5_folders_deep` | Folder tile tint composited over `$ui-secondary`, 2×2 collage, folder menus | Folder-specific tint only | — |
| | `tools/verify/extras/verify_b10_extras.mjs` :: `b10_extra_5_libraries_and_backpack_parity` | Library list cards, thumbnail strip, dark-mode card body colours | Libraries only, no selected/hover sprite/costume/sound tiles | covered by `vreg_4` for selector tiles |
| (d) Custom block definitions — define hat, arguments, make-a-block dialog | `tools/verify/verify_batches.mjs` :: `b2_custom_block_inputs` | Make-a-Block modal creates a `procedures_definition` + prototype with number + boolean inputs, 2 argument ids, 0 TypeErrors | No rendered pixel check of the define hat with all three argument kinds | `vreg_5_define_args_reference` |
| | `tools/verify/verify_batches.mjs` :: `b6_blocks_i18n_and_define_return` | Inline 1-row define hat (`<=108px`), `return` label localized, no raw opcode | — | — |
| | `tools/verify/extras/verify_b11_extras.mjs` :: `b11x_block_switching` | Custom argument switches per argument | — | — |
| (e) Ctrl/Cmd+F find bar | `tools/verify/verify_batches.mjs` :: `b3_find_bar` | Ctrl/Cmd+F from focused workspace, dropdown ≥200px, tab-scoped results, carousel, two-step Escape | No green-flag result colour, no `min-height: 128px` panel check | `vreg_6_find_bar_flag_green_min_height` |
| | `tools/verify/extras/verify_b11_extras.mjs` :: `b11x_find_bar_scroll_height` | 1st Escape restores full list height; 10 costumes are not clipped | Predates the `min-height: 128px` fix (asserts narrow ≤95px) | superseded by `vreg_6` (b11x kept as-is; it will fail once the min-height fix lands) |
| | `tools/verify/extras/verify_b4_extras.mjs` :: `b4_extra_3_modal_key_guards` | Find bar cannot be focused / hijack Ctrl+F behind a modal | — | — |
| (f) Multiple languages — en/ja, layout, translated labels, live switch | `tools/verify/verify_batches.mjs` :: `b6_blocks_i18n_and_define_return` | `ja` block labels (`動かす` present, English absent), inline define hat | Blocks only; no menu/tab/sprite-info labels, no layout-vs-reference, no live switch | `vreg_7_ja_chrome_layout`, `vreg_8_locale_live_switch` |
| | `tools/verify/extras/verify_b9_extras.mjs` :: `g3_locale_ja_reload_vm_html_no_pollution` | `?locale=ja` / `?locale=ar`, `vm.getLocale()`, `<html lang/dir>`, reload, no `tw:language` pollution | Requires a page load | `vreg_8` covers the in-app switch |
| | `tools/verify/extras/verify_b12_extras.mjs` :: `b12_extra_5_...` | Arabic RTL question input layout | — | — |
| | `tools/verify/extras/verify_b8_extras.mjs` :: `b8_extra_6_multilocale_labels_and_rtl_duration` | Sound editor multi-locale labels and RTL duration order | — | — |
| (g) Zoom rendering — scale with zoom, crisp at max | `tools/verify/verify_zoom_pixeldiff.mjs` (all cases) | 20-case matrix `zmin 0.3 / zdefault 0.675 / z1.0 / z2.0 / zmax 3.0` × light/dark × en/ja against Reference TurboWarp, `>16/255` workspace ceilings 0.72–3.13%, 11-region breakdown | Covered; no gap | — (this file also probes the selected-shape paint stall that broke the b4 extras screenshots) |
| Screenshot reliability (Part 2) | `tools/verify/verify_batches.mjs` :: `b9_settings_modal_dark_and_uploads` | Dark Advanced Settings + sprite uploads | Timed out at `page.screenshot` on `dde28c3` | harness fix in `helpers.mjs` + `vreg_9_selected_shape_screenshot` |

## What the new checks assert

- **`vreg_1_block_field_commit`** — injects `move (10) steps`, clicks the white number pill, types
  `42` + Enter → VM field `NUM` is `42` and `42` is painted; types `7` + click-outside → `7`; types
  `9` + Tab → `9`; typing after focus is lost must not mutate the field.
- **`vreg_2_ask_prompt_focus_enter`** — `QUESTION` focuses `#answer`, typing without a click reaches
  it, Enter emits `ANSWER` with the typed text and hides the prompt.
- **`vreg_3_block_dropdown_plain`** — with `editor-searchable-dropdowns` off, clicking the
  `KEY_OPTION` pill opens a menu horizontally anchored to the pill, below it, ≥60px tall, and
  clicking the second row changes `KEY_OPTION`.
- **`vreg_4_cards_reference_colors`** — for light and dark, compares RustWarp and Reference
  TurboWarp pixel counts for the sprite tile selected/hover (fill `$ui-white`, accent `#ff4c4c`),
  unselected (`$ui-secondary` background), plus selected costume and sound tile fill/border.
- **`vreg_5_define_args_reference`** — creates `define do %s with %n and %b` with text/number/boolean
  arguments in both editors; compares the pink My-Blocks bounding box (anchor ≤8px, size ≤8×6px) and
  requires all three argument labels painted.
- **`vreg_6_find_bar_flag_green_min_height`** — find bar query `flag`: ≥8 pixels of `#4cbf56`
  (`find-bar/userstyle.css:108-109`) and a ≥150px panel for one match (`min-height: 128px` at
  `userstyle.css:78` plus the input card).
- **`vreg_7_ja_chrome_layout`** — menu/tab/sprite-info/toolbox labels translated in ja and
  `tabs_bar`/`sprite_info`/`sprite_list` region diffs vs Reference TurboWarp ≤4%/5%/5%.
- **`vreg_8_locale_live_switch`** — Settings → Language → 日本語 updates blocks (`歩動かす`), menu
  (`ファイル`) and tabs (`コード`) without a reload, and persists `tw:language=ja`.
- **`vreg_9_selected_shape_screenshot`** — reproduces the b4 check-3a stall (Costumes tab, selected
  shape, select all): the rAF loop must stay ≥5fps with max gap ≤1s, and a clipped 540×540 capture
  must complete in 8s. Full-surface timing and frame/canvas diagnostics are reported in `details`.

## Screenshot timeout (integration `dde28c3`, run 46147554222)

`Verify Extras (b4)` died fatally with `page.screenshot: Timeout 30000ms exceeded` at
`verify_b4_extras.mjs` check 3a (`c3a_costumes_selected_before_modal`), and
`b9_settings_modal_dark_and_uploads` failed the same way. The b4 failure is deterministic: runs
46145461120, 46145697964 and 46146574926 all stopped at the same capture after selecting a shape in
the costume editor. Because b4's `runPlan` had no per-check `try/catch`, one stalled capture aborted
checks 3–5 and produced no report. `helpers.mjs` now:

1. captures with `animations: 'disabled'`, `caret: 'hide'` and a 15s timeout;
2. retries once through CDP `Page.captureScreenshot` with the same clip;
3. collects rAF/canvas/frame diagnostics and throws `ScreenshotTimeoutError`.

`verify_b4_extras.mjs` catches that per check, captures the paint region clipped to 540×540, and
`vreg_9` records the idle cadence and clipped/full-surface timings so the product-side evidence
survives in the report artifact.

## Running

```sh
node tools/verify/extras/verify_user_regressions.mjs \
  --build-dir=web/dist \
  --ref-build-dir=tools/pixeldiff/out/scratch-gui/build \
  --out=tools/verify/out/extras/vreg.json [--shots] [--check=vreg_1_block_field_commit]
```

In CI: workflow `Verify`, job `Verify Extras (vreg)` (`.github/workflows/verify.yml`).

## Past fixes and where they are checked

| Fix commit | Bug | Check |
| --- | --- | --- |
| `af13cb6` | Inline block field input (focus, caret, commit) | `b10_buffered_input_and_small_stage_info` + `vreg_1_block_field_commit` |
| `b95214a` | Block geometry / input field geometry | `b6_blocks_i18n_and_define_return` + `vreg_5_define_args_reference` |
| `22d44c0` | Dropdown anchors tied to menu geometry | `vreg_3_block_dropdown_plain` |
| `fba4421` / `23865fd` | Searchable dropdown UI (blank search, width, dark checkmark) | `b3_searchable_dropdowns` |
| `9c96e62` | Filtered `sensing_of` dropdown commit via ArrowDown + Enter | `b6_blocks_i18n_and_define_return` |
| `40e61be` | Dark-mode sprite card drop-shadow / drag tint | `b12_extra_1_light_blue_and_theme_tokens` (selected card) + `vreg_4_cards_reference_colors` (selected/hover/unselected, light/dark) |
| `1f72bf2` | Selector item delete/card layout, pixel-snapped block text | `vreg_4_cards_reference_colors` + `verify_zoom_pixeldiff` |
| `d193b2e` | Sprite-info buffered input blur/Escape, dynamic columns | `b10_buffered_input_and_small_stage_info` |
| `2af2379` | Grapheme-cluster cursor / IME cancel | `b12_extra_4_textinput_grapheme_cursor_and_ime_escape` |
| `0ab5776` | Live locale refresh of procedure blocks / toolbox | `vreg_8_locale_live_switch` |
| `698151b` / `4d72184` | Find-bar UI and Escape routing | `b3_find_bar` (two-step Escape) |
| `5a3c833` | Find-bar dynamic sizing / empty collapse | `b11x_find_bar_scroll_height` |
| `eaaa557` | Find-bar fixtures match indexed items | `b11x_find_bar_scroll_height` |
| `9df613d` (unmerged on `dde28c3`) | Green-flag find result colour + 128px min height | `vreg_6_find_bar_flag_green_min_height` (fails on `dde28c3`) |
| `35b889b` / `ac1b098` | Zoom-scaled strokes, atlas text, dropdown pill at zoom | `verify_zoom_pixeldiff.mjs` (20-case matrix) |
| `381d2a5` | Same-frame modifier races, text focus leaks | `b4_extra_4_canvas_mod_shift_f` + `b3_find_bar` |
