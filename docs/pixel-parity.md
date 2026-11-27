# Pixel parity

Run these commands in `tools/pixeldiff/`. The runner requires Node.js 22 or newer, Playwright Chromium, and the fonts listed below.

```sh
npm ci
npx playwright install chromium
./build-reference.sh
npm run capture-reference
npm run capture-rustwarp
npm run diff
```

`build-reference.sh` archives scratch-gui commit `28132778f766e97d1cc7553bc5e4f269c6737bb8`, package version `3.2.37`, and runs upstream `npm ci` and `npm run build` there. It leaves the read-only checkout alone. Set `TURBOWARP_CHECKOUT` if the checkout is outside the default path in the script. The capture command starts a loopback server for the compiled files and shuts it down on completion. Set `REFERENCE_BUILD` to reuse an already prepared directory containing `build/editor.html` and the recorded commit pin.

If the local build is unavailable, set `REFERENCE_URL=https://turbowarp.org/editor` and `REFERENCE_VERSION` to the observed deployed version. The runner records that version and writes those captures to `out/hosted-reference/`. Set `REFERENCE_SOURCE=hosted` for a diff against those captures.

## Scenarios and output

The scenario list defines 91 stable names, upstream browser steps, and overrides. The menu cases cover the menus exposed by this web build, including the conditional compiler-error menu. The April Fools Mode menu and the desktop About menu depend on special entry-point props. [Scenario list](../tools/pixeldiff/scenarios.json)

Every capture starts with a fresh browser context at 1280×720 CSS pixels. The canonical profile uses English and DPR 1. The `dpr2` profile uses English and DPR 2, and `ja` uses Japanese and DPR 1. All start in light mode with the red accent. The runner disables the pinned revision's enabled-by-default addons, with the override for `addon-pause` in the scenario list.

Run `npm run capture-reference -- --profile canonical` to regenerate only the committed set. Each command accepts `--profile canonical|dpr2|ja|all` and repeatable `--state <name>` arguments. Reference capture defaults to all profiles, while RustWarp capture and diff default to canonical.

- `reference/<state>/reference.png` and its neighboring `layout.json` are the committed canonical captures. `reference/capture.json` records the browser and platform.
- `out/reference/{dpr2,ja}/<state>/` contains the secondary captures and layout dumps.
- `out/<profile>/<state>/` contains the comparison inputs, `diff.png` and `result.json`. Open `out/index.html` to browse the report. `out/results.json` contains the same counts in machine-readable form.

The diff compares RGBA bytes at device resolution. It counts a pixel once if any channel differs and divides that count by the unmasked pixel count. The JSON also records how many pixels differ by more than 16 in at least one channel and the corresponding percentage. Red marks mismatches, blue marks the mask, and gray shows the reference where the two images agree. The command exits with status 1 on a mismatch or a comparison error. Missing captures appear in the report as missing. Two captures of the default editor in separate Chromium sessions differed by 66 pixels along rounded edges on this host. The runner includes those pixels in the exact count.

The layout dump uses CSS pixels. Each element has an `[x, y, width, height]` rectangle and a `style` index into the shared `styles` table. `styleProperties` gives the column names for that table. `clippedRect` records the intersection with the viewport and scrolling ancestor bounds when it differs from the original rectangle. Text, focus, classes, and field values help identify controls. A canvas is represented by its element rectangle. The image contains its rendered pixels.

The runner pauses CSS animations, disables CSS transitions, and hides the native cursor and caret. It preserves pointer position for the sound effect hovers and Settings submenus. It waits for library thumbnails, which load from Scratch's CDN by content hash. `sounds`, the sound-effect hovers, and `context-sound` import a one-second mono PCM fixture at 22,050 Hz. The loading scenario holds the file reader after the normal project upload starts and freezes the three blocks at 1,499 ms of their 1,500 ms animation. Alert and compiler-error scenarios use the pinned editor's Redux actions so their timing and content are repeatable. The fixed large stage button appears with a wider project, so `stage-large` uses the upstream `size=640x360` setting. [Pixel tone.wav](<../tools/pixeldiff/fixtures/Pixel tone.wav>)

The only mask is the running project canvas in `stage-running`. The runner records its CSS rectangle in the layout dump. The diff rounds the outer edges out to device pixels and applies the same rectangle to both images. The surrounding stage chrome and controls still count toward the diff.

## Font files

The reference was recorded on arm64 macOS 27.2.1 with Chromium 159.0.8154.6. CDP `CSS.getPlatformFontsForNode` identified `HelveticaNeue-Bold` for the Settings and File labels and the Motion flyout heading, and `HelveticaNeue-Medium` for the Code tab. Core Text's `kCTFontURLAttribute` resolves both faces and regular `HelveticaNeue` to `/System/Library/Fonts/HelveticaNeue.ttc`. The Japanese samples used `HiraKakuProN-W3` and `HiraKakuProN-W6` for the translated labels. Core Text maps those faces to the W3 and W6 Hiragino Kaku Gothic collections under `/System/Library/Fonts/`. The raw CDP records are in the default Code layout dump for each profile.

## RustWarp test hook

Build the production site with `npm run build` in `web/`. Then run `npm run capture-rustwarp` and `npm run diff` in `tools/pixeldiff/`. The capture serves `web/dist/` on loopback for the duration of the run. Use `RUSTWARP_BUILD` for another production directory or `RUSTWARP_URL` for a running server. If the production directory is absent, the runner tries the dev server at `http://127.0.0.1:5173/`.

The runner adds `?pixeltest=1` and calls this hook after the canvas starts.

```ts
window.rustwarpTest.goto(
    stateName: string,
    options: {
        profile: "canonical" | "dpr2" | "ja";
        viewport: { width: number; height: number };
        locale: "en" | "ja";
        devicePixelRatio: 1 | 2;
    }
): Promise<boolean>;
```

The UI should register the hook only in test mode. Match the named scenario's project, locale, theme, addon settings, focus, and hover. Keep any canvas-drawn cursor or caret hidden and hold editor animations in the captured state. Resolve `true` after the target UI and stage have rendered and needed assets have loaded. Resolve `false` for an unimplemented state. A rejection fails capture. The runner skips an unavailable server or hook gracefully.

The hook handles all 91 scenarios, including the 12 `sounds` / `sounds-*` scenarios and `context-sound` (which load the `Pixel tone.wav` fixture through the VM's `addSound` / `getSoundBuffer` bridge path) as well as `library-sound`. The browser context supplies the viewport and DPR, and the hook checks them against the selected profile. Subsequent calls on the same page reload the default project before applying the next scenario.


## GUI integration measurements

The table compares production captures at 1280×720, DPR 1 and English. The before column uses the first build that could navigate the full scenario list (for the 13 sound scenarios, the initial build with the `test_state` sound hook and shared typography before the sound-editor pixel fixes). Both passes use the same committed reference images and the existing `stage-running` mask. The greater-than-16 columns count pixels where the largest RGBA channel difference exceeds 16.

The remaining Code and Costume differences include the Backpack strip on the separate addon integration branch and the block and costume renderers. In the costume editor specifically, the paint toolbar, tool column, and color picker now sit at ~0.12%–3.6% >16 mismatch (`0.12%–0.45%` on the tool column, `0.75%–2.82%` on the top row, `1.18%–3.65%` on the options row, and `0.06%–0.77%` on color-picker slider tracks); the remaining ~11–12% full-viewport >16 mismatch in `costumes-*` and `context-costume` is dominated by the absent 35 px Backpack strip (which makes the paint canvas 35 px taller, shifting the bottom controls down 35 px and changing zoom-to-fit from ~1.125× to ~1.225× and the checkerboard/artwork pitch), plus `rw-gui`'s menu bar (`Save to your computer` indicator in bitmap states) and asset/sprite panes, and minor subpixel Canvas2D/WebGPU glyph and shadow anti-aliasing. The Make a Block dialog, color pickers, and addon settings retain visible layout differences. The player capture omits the live featured-project feed. Library thumbnails come from the Scratch CDN. Exact comparison also counts small differences from Canvas2D glyph rasterization, fractional placement, texture sampling, shadows, and WebGPU alpha blending.

In the block editor (`rw-blocks`), matching Scratch Blocks field padding (`EDITABLE_FIELD_PADDING`), `INPUT_AND_FIELD_MIN_X`, right-aligned loop icons, Data category flyout gaps, category circle inner stroke, flyout borders, opaque pre-blended flyout background, and viewport-clamped block shader projection reduced `editor-code` from 5.62% to 3.71% (>16) and `modal-make-a-block` from 24.67% to 1.26% (>16). Remaining residue in `editor-code` (3.71% >16) comes from non-`rw-blocks` areas or cross-branch omissions: the 32 px Backpack strip (1.19%) and the resulting 32 px vertical shift of the extension button (0.25%), workspace zoom controls, and scrollbars plus the workspace sprite watermark (0.67%), the stage and sprite pane (0.50%), the menu bar and tabs (0.21%), and 1 px stroke/glyph anti-aliasing across the category rail (0.07%) and flyout blocks (0.81%). In `code-sensing`, the three `colour_picker` shadows use random colors in reference TurboWarp. In `modal-variable`, `modal-list`, and `modal-make-a-block`, the reference captures shift the page behind the modal overlay by (-2, -7) px and use sRGB overlay compositing vs WebGPU linear blending.

In the 13 sound scenarios, the sound editor detail pane itself accounts for only 1,796 `>16` pixels (0.19% of the 1280×720 viewport), all from irreducible `resvg` vs Skia anti-aliasing along the 1px curved SVG waveform stroke and toolbar/effect icons, plus minor Canvas2D glyph rasterization differences; the remaining ~2.65% comes from the missing Backpack strip (1.20%, on the separate addon integration branch) and shared outer chrome (`asset_list`, `menu_bar`, `stage`/`target_pane`).

Two scenarios were also checked against the existing DPR 2 and Japanese references. The DPR 2 backing-buffer fix reduced `editor-code` from 37.88% to 5.58% and `menu-settings-language` from 60.84% to 5.17% at the greater-than-16 threshold. The Japanese captures measured 10.51% and 9.43%, respectively.

| Scenario | Before >16 | After >16 | Before exact | After exact |
| --- | ---: | ---: | ---: | ---: |
| `editor-code` | 8.05% | 3.71% | 12.84% | 7.53% |
| `code-motion` | 8.12% | 3.63% | 12.96% | 7.43% |
| `code-looks` | 8.60% | 3.84% | 13.23% | 7.18% |
| `code-sound` | 8.44% | 3.66% | 13.29% | 7.03% |
| `code-events` | 8.11% | 3.53% | 13.01% | 7.20% |
| `code-control` | 7.43% | 3.33% | 12.31% | 6.81% |
| `code-sensing` | 8.14% | 3.47% | 13.22% | 7.35% |
| `code-operators` | 7.86% | 3.61% | 12.78% | 6.93% |
| `code-variables` | 8.89% | 3.36% | 14.34% | 7.16% |
| `code-my-blocks` | 6.29% | 2.78% | 12.12% | 6.09% |
| `costumes-vector` | 17.07% | 12.31% | 21.19% | 19.18% |
| `costumes-bitmap` | 17.45% | 12.59% | 21.61% | 19.51% |
| `costumes-vector-select` | 17.07% | 12.31% | 21.19% | 19.18% |
| `costumes-vector-reshape` | 16.91% | 12.26% | 21.01% | 19.12% |
| `costumes-vector-brush` | 16.77% | 12.23% | 20.91% | 19.08% |
| `costumes-vector-eraser` | 16.90% | 12.23% | 21.00% | 19.08% |
| `costumes-vector-fill` | 16.67% | 12.22% | 20.80% | 19.04% |
| `costumes-vector-text` | 16.80% | 12.22% | 20.95% | 19.06% |
| `costumes-vector-line` | 16.80% | 12.22% | 20.88% | 19.04% |
| `costumes-vector-circle` | 16.73% | 12.22% | 20.80% | 19.03% |
| `costumes-vector-rectangle` | 16.73% | 12.22% | 20.80% | 19.03% |
| `costumes-vector-fill-picker` | 21.44% | 12.43% | 26.70% | 21.00% |
| `costumes-bitmap-brush` | 17.11% | 12.50% | 21.26% | 19.39% |
| `costumes-bitmap-line` | 17.10% | 12.50% | 21.26% | 19.39% |
| `costumes-bitmap-circle` | 17.32% | 12.52% | 21.47% | 19.40% |
| `costumes-bitmap-rectangle` | 17.33% | 12.53% | 21.48% | 19.41% |
| `costumes-bitmap-text` | 17.15% | 12.50% | 21.30% | 19.37% |
| `costumes-bitmap-fill` | 17.02% | 12.50% | 21.15% | 19.35% |
| `costumes-bitmap-eraser` | 17.17% | 12.50% | 21.34% | 19.39% |
| `costumes-bitmap-select` | 17.42% | 12.59% | 21.62% | 19.51% |
| `costumes-bitmap-fill-picker` | 20.57% | 12.71% | 25.69% | 21.36% |
| `costumes-vector-outline-picker` | 19.06% | 11.15% | 23.58% | 18.08% |
| `sounds-empty` | 2.46% | 2.46% | 3.42% | 3.42% |
| `sounds` | 2.88% | 2.84% | 4.57% | 4.38% |
| `sounds-hover-faster` | 2.88% | 2.84% | 4.57% | 4.38% |
| `sounds-hover-slower` | 2.88% | 2.84% | 4.57% | 4.38% |
| `sounds-hover-louder` | 2.88% | 2.84% | 4.57% | 4.38% |
| `sounds-hover-softer` | 2.88% | 2.84% | 4.57% | 4.38% |
| `sounds-hover-mute` | 2.88% | 2.84% | 4.57% | 4.38% |
| `sounds-hover-fade-in` | 2.88% | 2.84% | 4.57% | 4.38% |
| `sounds-hover-fade-out` | 2.88% | 2.84% | 4.57% | 4.38% |
| `sounds-hover-reverse` | 2.88% | 2.84% | 4.57% | 4.38% |
| `sounds-hover-robot` | 2.88% | 2.84% | 4.57% | 4.38% |
| `sounds-hover-echo` | 2.88% | 2.84% | 4.57% | 4.38% |
| `menu-settings` | 7.88% | 5.43% | 12.89% | 10.62% |
| `menu-settings-language` | 8.37% | 4.82% | 12.05% | 8.98% |
| `menu-settings-block-colors` | 8.59% | 5.84% | 13.45% | 10.98% |
| `menu-settings-accent` | 8.08% | 5.59% | 12.94% | 10.64% |
| `menu-file` | 9.16% | 6.60% | 13.75% | 11.43% |
| `menu-edit` | 8.99% | 5.78% | 13.98% | 11.13% |
| `menu-compiler-errors` | 8.52% | 6.28% | 13.50% | 11.46% |
| `modal-advanced-settings` | 9.54% | 9.23% | 31.96% | 30.76% |
| `addon-settings` | 18.74% | 18.74% | 31.94% | 31.94% |
| `library-sprite` | 18.86% | 3.30% | 23.51% | 9.79% |
| `library-backdrop` | 17.67% | 5.31% | 31.81% | 23.90% |
| `library-costume` | 18.63% | 4.07% | 24.47% | 11.88% |
| `library-sound` | 8.75% | 3.36% | 13.71% | 8.58% |
| `library-extension` | 16.43% | 2.90% | 26.06% | 13.74% |
| `sprite-info-focus-name` | 8.29% | 5.62% | 13.09% | 10.59% |
| `sprite-info-focus-x` | 8.17% | 5.62% | 12.96% | 10.59% |
| `sprite-info-focus-y` | 8.16% | 5.62% | 12.96% | 10.59% |
| `sprite-info-focus-size` | 8.19% | 5.62% | 12.99% | 10.59% |
| `sprite-info-focus-direction` | 9.49% | 6.71% | 14.97% | 12.42% |
| `sprite-info-focus-show` | 8.13% | 5.71% | 12.93% | 10.67% |
| `sprite-info-focus-hide` | 8.12% | 5.70% | 12.93% | 10.67% |
| `stage-small` | 8.02% | 6.64% | 13.38% | 12.01% |
| `stage-full` | 8.01% | 5.58% | 12.78% | 10.52% |
| `stage-large` | 8.09% | 5.65% | 12.94% | 10.63% |
| `stage-fullscreen` | 0.16% | 0.16% | 0.19% | 0.19% |
| `stage-player` | 93.39% | 6.08% | 93.79% | 7.01% |
| `stage-running` | 9.97% | 6.99% | 15.83% | 13.04% |
| `context-sprite` | 8.29% | 5.63% | 13.28% | 10.86% |
| `context-costume` | 17.11% | 12.35% | 21.45% | 19.44% |
| `context-sound` | 2.97% | 2.93% | 4.92% | 4.74% |
| `context-workspace` | 8.34% | 3.70% | 14.75% | 7.52% |
| `context-block` | 8.74% | 3.83% | 13.96% | 7.71% |
| `modal-variable` | 94.26% | 2.55% | 94.37% | 34.65% |
| `modal-list` | 96.36% | 2.52% | 96.40% | 35.34% |
| `modal-make-a-block` | 83.87% | 1.26% | 84.00% | 24.07% |
| `loading-project` | 2.73% | 0.01% | 3.08% | 0.49% |
| `alert-saving` | 8.12% | 5.71% | 12.93% | 10.69% |
| `alert-saved` | 8.14% | 5.72% | 12.95% | 10.70% |
| `alert-warning` | 12.58% | 6.03% | 17.33% | 11.08% |
| `alert-success` | 11.92% | 5.64% | 16.85% | 10.64% |
| `alert-importing` | 11.96% | 5.76% | 16.87% | 10.74% |
| `theme-dark` | 7.84% | 3.46% | 12.19% | 7.95% |
| `accent-red` | 8.05% | 3.71% | 12.84% | 7.53% |
| `accent-purple` | 8.04% | 3.70% | 13.18% | 7.96% |
| `accent-blue` | 8.05% | 3.73% | 18.57% | 13.71% |
| `accent-rainbow` | 13.48% | 3.70% | 18.21% | 11.37% |
| `addon-pause` | 7.99% | 5.57% | 12.79% | 10.52% |
