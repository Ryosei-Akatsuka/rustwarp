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

The diff compares RGBA bytes at device resolution. It counts a pixel once if any channel differs and divides that count by the unmasked pixel count. Red marks mismatches, blue marks the mask, and gray shows the reference where the two images agree. The command exits with status 1 on a mismatch or a comparison error. Missing captures appear in the report as missing. Two captures of the default editor in separate Chromium sessions differed by 66 pixels along rounded edges on this host. The runner includes those pixels in the exact count.

The layout dump uses CSS pixels. Each element has an `[x, y, width, height]` rectangle and a `style` index into the shared `styles` table. `styleProperties` gives the column names for that table. `clippedRect` records the intersection with the viewport and scrolling ancestor bounds when it differs from the original rectangle. Text, focus, classes, and field values help identify controls. A canvas is represented by its element rectangle. The image contains its rendered pixels.

The runner pauses CSS animations, disables CSS transitions, and hides the native cursor and caret. It preserves pointer position for the sound effect hovers and Settings submenus. It waits for library thumbnails, which load from Scratch's CDN by content hash. `sounds`, the sound-effect hovers, and `context-sound` import a one-second mono PCM fixture at 22,050 Hz. The loading scenario holds the file reader after the normal project upload starts and freezes the three blocks at 1,499 ms of their 1,500 ms animation. Alert and compiler-error scenarios use the pinned editor's Redux actions so their timing and content are repeatable. The fixed large stage button appears with a wider project, so `stage-large` uses the upstream `size=640x360` setting. [Pixel tone.wav](<../tools/pixeldiff/fixtures/Pixel tone.wav>)

The only mask is the running project canvas in `stage-running`. The runner records its CSS rectangle in the layout dump. The diff rounds the outer edges out to device pixels and applies the same rectangle to both images. The surrounding stage chrome and controls still count toward the diff.

## Font files

The reference was recorded on arm64 macOS 27.2.1 with Chromium 159.0.8154.6. CDP `CSS.getPlatformFontsForNode` identified `HelveticaNeue-Bold` for the Settings and File labels and the Motion flyout heading, and `HelveticaNeue-Medium` for the Code tab. Core Text's `kCTFontURLAttribute` resolves both faces and regular `HelveticaNeue` to `/System/Library/Fonts/HelveticaNeue.ttc`. The Japanese samples used `HiraKakuProN-W3` and `HiraKakuProN-W6` for the translated labels. Core Text maps those faces to the W3 and W6 Hiragino Kaku Gothic collections under `/System/Library/Fonts/`. The raw CDP records are in the default Code layout dump for each profile.

## RustWarp test hook

With the `web/` dev server running, set `RUSTWARP_URL` if it uses a different address from `http://127.0.0.1:5173/`. The runner adds `?pixeltest=1` and calls this hook after the canvas starts.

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

The UI should register the hook only in test mode. Match the named scenario's project, locale, theme, addon settings, focus, and hover. Keep any canvas-drawn cursor or caret hidden and hold editor animations in the captured state. Resolve `true` after the target UI and stage have rendered and needed assets have loaded. Resolve `false` for an unimplemented state. A rejection fails capture. The runner skips an unavailable dev server or hook gracefully.
