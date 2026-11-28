# RustWarp Live Production Verification & Load Performance

This document records reproducible **Pillar 2** live production verification and Cold/Warm load benchmarks against **`https://rustwarp.1zworks.com/`** compared to **`https://turbowarp.org/`**.

## Environment & Deployment Metadata

| Field | Value |
| --- | --- |
| Verification date (UTC) | `2026-11-28T09:19:27Z` |
| Live origin | `https://rustwarp.1zworks.com/` (Cloudflare Pages, NRT PoP) |
| Reference origin | `https://turbowarp.org/` |
| Deployed commit | `49724d6` (post-PR #34 `feat/web-external-assets-slim-wasm`) |
| Live `.wasm.gz` artifact | `https://rustwarp.1zworks.com/rw_app_bg.020670f63ef01d40c691.wasm.gz` |
| Browser & viewport | Playwright headless Chromium, `1280×720`, DPR `1`, `en-US`, sequential 1-page contexts |
| Benchmark methodology | 3 sequential iterations per scenario (fresh `BrowserContext` for Cold → 800 ms settle → Warm reload in same context); median reported |

---

## 1. Slim `.wasm` / `.wasm.gz` Size Breakdown (Post-PR #34)

PR #34 (`49724d6`) externalized non-English `rw-i18n` locale packs and the 7 built-in `rw-paint` costume `.ttf` fonts from the `wasm32` binary into parallel static assets (`static/i18n/<slug>.rwi18n` and `static/fonts/*.ttf`).

| Artifact / Component | Raw / Uncompressed | Compressed / Wire | Notes |
| --- | ---: | ---: | --- |
| Live `rw_app_bg.020670f63ef01d40c691.wasm` | **17,962,697 B** (17.13 MiB) | **6,860,112 B** (6.54 MiB) body / **6,862,023 B** wire | `DecompressionStream('gzip')` + `WebAssembly.instantiateStreaming` succeeded; `0` fallback fetches to `.wasm` |
| Cloudflare Pages static file ceiling | 26,214,400 B (25.00 MiB) | — | **7.87 MiB (31.5%) headroom** on uncompressed `.wasm` |
| Externalized: 79 non-English `rw-i18n` tables | **2,434,668 B** (2.32 MiB) | e.g. `ja.rwi18n`: 73,703 B body / 74,288 B wire (72.5 KiB) | Only `keys.bin` (52,841 B) + `en.bin` (42,969 B) stay embedded in `.wasm`; non-English locales load in 1 request |
| Externalized: 7 `rw-paint` costume `.ttf` fonts | **1,040,176 B** (0.99 MiB) | **516.4 KiB** wire (528,772 B Brotli across 7 files; 550,041 B gzip-9) | Preloaded in background after `start(...)` and cached in `rustwarp-external-assets-v1` |
| **Total externalized from `.wasm` (PR #34)** | **3,474,844 B (3.31 MiB)** | — | Estimated pre-PR #34 `.wasm` ~21.4 MiB → post-PR #34 **17.13 MiB** |

### Built-in Costume Font Breakdown (`crates/rw-paint/assets/fonts/`)

| Font file | Raw bytes | gzip-9 bytes | Live Brotli wire bytes |
| --- | ---: | ---: | ---: |
| `NotoSans-Medium.ttf` | 447,760 B | 239,168 B | 227,082 B |
| `SourceSerifPro-Regular.ttf` | 215,076 B | 122,164 B | 117,576 B |
| `Griffy-Regular.ttf` | 208,464 B | 97,334 B | 91,052 B |
| `ScratchSavers_b2.ttf` | 63,628 B | 38,012 B | 37,690 B |
| `Knewave.ttf` | 44,428 B | 24,781 B | 25,354 B |
| `handlee-regular.ttf` | 38,924 B | 22,744 B | 23,529 B |
| `Grand9K-Pixel.ttf` | 21,896 B | 5,838 B | 6,489 B |
| **Total (7 fonts)** | **1,040,176 B** | **550,041 B** | **528,772 B** |

---

## 2. Cold vs Warm Load Benchmark (`rustwarp.1zworks.com` vs `turbowarp.org`)

All measurements are **3-run medians** collected sequentially via CDP (`Network.loadingFinished` for true wire bytes, distinguishing network bytes from Service Worker Cache Storage hits).

| Scenario | Cache | DCL | First Paint | FCP | Editor / Player Ready | Project Loaded | Network Transfer | `.wasm.gz` Net | SW Cache Served | Warm Speedup | Errors |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **RustWarp `/editor`** | Cold | 462.4 ms | 460.4 ms | 1548.9 ms | 1585.0 ms | — | 7,918.1 KiB | 6,701.2 KiB | 0.0 KiB | — | 0 |
| **RustWarp `/editor`** | Warm | 413.1 ms | 407.5 ms | 1389.0 ms | 1482.3 ms | — | **0.5 KiB** | **0 B** | 6,699.3 KiB | **1.07×** | 0 |
| TurboWarp `/editor` | Cold | 692.7 ms | 271.4 ms | 686.0 ms | 980.3 ms | — | 2,097.3 KiB | — | 0.0 KiB | — | 0 |
| TurboWarp `/editor` | Warm | 673.5 ms | 246.0 ms | 593.4 ms | 845.0 ms | — | 2.2 KiB | — | 0.0 KiB | 1.16× | 0 |
| **RustWarp `#104` (editor)** | Cold | 538.3 ms | 536.0 ms | 1792.4 ms | 2462.9 ms | 3007.6 ms | 9,591.4 KiB | 6,701.1 KiB | 0.0 KiB | — | 0 |
| **RustWarp `#104` (editor)** | Warm | 530.3 ms | 524.2 ms | 1595.2 ms | 1945.9 ms | 2444.2 ms | **5.6 KiB** | **0 B** | 6,699.3 KiB | **1.27× / 1.23×** | 0 |
| TurboWarp `/editor#104` | Cold | 1221.3 ms | 334.1 ms | 1083.5 ms | 1964.9 ms | 1964.9 ms | 2,105.4 KiB | — | 0.0 KiB | — | 0 |
| TurboWarp `/editor#104` | Warm | 964.3 ms | 246.2 ms | 768.6 ms | 1607.0 ms | 1607.0 ms | 8.3 KiB | — | 0.0 KiB | 1.22× / 1.22× | 0 |
| **RustWarp `/?player=1#104`** | Cold | 572.4 ms | 572.9 ms | 1734.0 ms | 1910.7 ms | 2051.4 ms | 9,591.3 KiB | 6,701.1 KiB | 0.0 KiB | — | 0 |
| **RustWarp `/?player=1#104`** | Warm | 532.5 ms | 526.7 ms | 1495.0 ms | 1711.1 ms | 1906.3 ms | **5.9 KiB** | **0 B** | 6,699.3 KiB | **1.12× / 1.08×** | 0 |
| TurboWarp `/#104` (player) | Cold | 633.1 ms | 270.3 ms | 640.8 ms | 1420.2 ms | 1420.2 ms | 1,715.4 KiB | — | 0.0 KiB | — | 0 |
| TurboWarp `/#104` (player) | Warm | 495.3 ms | 243.0 ms | 506.5 ms | 1092.9 ms | 1092.9 ms | 8.3 KiB | — | 0.0 KiB | 1.30× / 1.30× | 0 |

### Key Performance Takeaways

- **DOMContentLoaded is consistently faster on RustWarp** across all three cold scenarios (`462 ms` vs `693 ms` on `/editor`; `538 ms` vs `1221 ms` on `#104` editor; `572 ms` vs `633 ms` on `#104` player) because the HTML shell and preloader scripts are tiny (`~1.9 KiB` HTML + `~2.7 KiB` `early-preload` + `~2.6 KiB` `external-assets`).
- **Warm reload eliminates >99.9% of network traffic**: Service Worker (`/sw.js`) serves the `6,699.3 KiB` `.wasm.gz` and content-hashed bundles from `rustwarp-static-v1` with **`0 B` `.wasm.gz` network transfer**, reducing total warm network transfer to **`0.5 KiB`** (`/editor`) and **`5.6–5.9 KiB`** (`#104`) — lower than TurboWarp's warm transfer (`2.2–8.3 KiB`).
- **Where the remaining ~1.48 s warm `editorReady` budget goes**: Because warm network transfer is already `<6 KiB`, warm startup is now CPU-bound by `DecompressionStream('gzip')` + WASM compilation/instantiation + initial WebGL/egui shader warmup rather than network latency.

---

## 3. Live Production Verification Matrix

### 3A. Entrypoint `<title>` & Security Headers Audit

All 5 HTML entrypoints returned HTTP `200`, initial `<title>RustWarp</title>`, `Document-Isolation-Policy: isolate-and-credentialless`, `X-Content-Type-Options: nosniff`, and `Referrer-Policy: strict-origin-when-cross-origin`.

| Route | Status | Initial `<title>` | `Cache-Control` | DIP | Result |
| --- | :---: | --- | --- | --- | :---: |
| `/` | `200` | `RustWarp` | `no-cache` | `isolate-and-credentialless` | **PASS** |
| `/addons` | `200` | `RustWarp` | `public, max-age=0, must-revalidate` | `isolate-and-credentialless` | **PASS** |
| `/embed` | `200` | `RustWarp` | `public, max-age=0, must-revalidate` | `isolate-and-credentialless` | **PASS** |
| `/editor` | `200` | `RustWarp` | `public, max-age=0, must-revalidate` | `isolate-and-credentialless` | **PASS** |
| `/fullscreen` | `200` | `RustWarp` | `public, max-age=0, must-revalidate` | `isolate-and-credentialless` | **PASS** |

### 3B. Slim WASM, Service Worker, i18n Zero-Flash & Branding Audit

| Check | Observed Result | Console / Page / Panic Errors | Result |
| --- | --- | :---: | :---: |
| Slim `.wasm.gz` streaming (`/`) | `200`, `application/octet-stream`, no `Content-Encoding`, `public, max-age=31536000, immutable`; `DecompressionStream` + `instantiateStreaming` succeeded, no `.wasm` fallback | `0 / 0 / 0` | **PASS** |
| Service Worker (`/sw.js`) & warm cache | Registered & activated (`scope: https://rustwarp.1zworks.com/`); warm reload controlled (`swControlled: true`, `wasmGzFromServiceWorker: true`, `wasmGzNetworkBytes: 0`); caches populated (`rustwarp-static-v1`: 6, `rustwarp-shell-v1`: 2, `rustwarp-external-assets-v1`: 7) | `0 / 0 / 0` | **PASS** |
| Japanese locale via `?lang=ja` | Single `200` fetch to `/static/i18n/ja.rwi18n` (74,288 B wire), `0` other locale fetches; first UI draw (`firstJaIndex: 0`) localized (`設定`, `ファイル`, `編集`, `アドオン`, `高度`, `コード`, `コスチューム`, `音`); **zero English flash** (`enLabelsBeforeJa: []`, `enLabelsAnywhere: []`) | `0 / 0 / 0` | **PASS** |
| Japanese locale via `localStorage['tw:language']='ja'` | Single `200` fetch to `/static/i18n/ja.rwi18n` (74,332 B wire), `0` other locale fetches; `firstJaIndex: 0`, **zero English flash** | `0 / 0 / 0` | **PASS** |
| About modal copy & branding | Live decompressed `.wasm` verified to contain `github.com/rbstxt/rustwarp`, English & Japanese independent non-affiliation disclaimers, GNU GPL v3.0 license notice, and no `"fork"` wording. Live editor menu bar renders `RustWarp GitHub`; live player footer renders `RustWarp is not affiliated with Scratch...`. *(Note: `ModalKind::About` is compiled into the live WASM but currently has no clickable menu-bar trigger on web; only native `RUSTWARP_MODAL=about` opens it directly.)* | `0 / 0 / 0` | **PASS** |

### 3C. URL Parameter Modes & Real `.sb3` Load / Execution Matrix

| Mode / Flow | Live URL / Input | Observed `document.title` | Key Observations | Net Reqs | Console / Page / Panic Errors | Result |
| --- | --- | --- | --- | ---: | :---: | :---: |
| `#104` | `https://rustwarp.1zworks.com/#104` | `Weekend - RustWarp` | Trampoline `200`, Scratch project JSON `200`, 7 targets hydrated, Green Flag ran, stage canvas non-blank | 31 | `0 / 0 / 0` | **PASS** |
| `?project_url=` | `https://rustwarp.1zworks.com/?project_url=https%3A%2F%2Fraw.githubusercontent.com%2FTurboWarp%2Fscratch-vm%2Fdevelop%2Ftest%2Ffixtures%2Fdefault.sb3` | `RustWarp - Run Scratch projects faster` | Real public `.sb3` fetched (`200`, 42,526 B), Stage + Sprite1 loaded, stage non-blank | 24 | `0 / 0 / 0` | **PASS** |
| `?token=` | `https://rustwarp.1zworks.com/?token=<token>#104` | `Weekend - RustWarp` | Token parsed & forwarded verbatim on `projects.scratch.mit.edu/104?token=...` (`200`), 7 targets loaded | 31 | `0 / 0 / 0` | **PASS** |
| `/embed#104` | `https://rustwarp.1zworks.com/embed#104` | `RustWarp` | Embed player stage visible (`891×668` CSS px), non-blank, 7 targets loaded | 31 | `0 / 0 / 0` | **PASS** |
| `/?player=1#104` | `https://rustwarp.1zworks.com/?player=1#104` | `Weekend - RustWarp` | Player UI (`See inside`), project metadata (`Weekend` / `andresmh` / `Notes and Credits`), footer disclaimer, and non-blank stage all rendered | 32 | `0 / 0 / 0` | **PASS** |
| Local `.sb3` upload + Green Flag | Synthesized valid `.sb3` (5,607 B: Stage + `Runner` sprite + 5 blocks + 22.05 kHz WAV sound) via `#project-file` | `live-verify-runner - RustWarp` | Loaded `Runner` (7 VM blocks incl. 2 shadows, 1 WAV sound); Green Flag moved `Runner.x: 0 → 42` and updated `score: 0 → 7`; stage non-blank | 27 | `0 / 0 / 0` | **PASS** |

---

## 4. Remaining Live HTTP Header & Packaging Optimization Opportunities

1. **`/sw.js` `Cache-Control`**: Currently served with `Cache-Control: max-age=14400` because Cloudflare Pages' default TTL overrides the un-prefixed `Cache-Control: no-cache` rule in `web/_headers`. Adding `! Cache-Control` before `Cache-Control: no-cache` (Wave A) will ensure instant Service Worker updates.
2. **`/external-assets.<hash>.js` `Cache-Control`**: Currently served with `public, max-age=14400, must-revalidate` because `web/_headers` only lists `/main.*.js` and `/early-preload.*.js` as `immutable`. Adding `/external-assets.*.js` with `public, max-age=31536000, immutable` enables full CDN/browser immutability.
3. **`/static/i18n/<slug>.rwi18n` compression & caching**: Currently served uncompressed (`Content-Encoding: null`, `72.5 KiB` wire vs `23.3 KiB` gzip-9 — ~68% potential wire savings) and with `Cache-Control: public, max-age=0, must-revalidate` (`cf-cache-status: DYNAMIC`). Pre-compressing (`.rwi18n.gz` via `DecompressionStream`) or serving with edge caching + compression would cut non-English cold loads by ~49 KiB.
4. **`/static/fonts/*.ttf` `Cache-Control`**: Already Brotli-compressed by Cloudflare (`516.4 KiB` wire across 7 fonts) and cached in `rustwarp-external-assets-v1`, but served with `public, max-age=14400, must-revalidate` on first fetch; longer TTL or content-hashed filenames would improve CDN cache hit ratios.
5. **About modal web UI trigger**: `ModalKind::About` is compiled into the live WASM with the updated PR #34 disclaimer and links, but no web menu-bar button currently opens it (the right-hand menu button links directly to `https://github.com/rbstxt/rustwarp`).

---

## 5. How to Reproduce

Run the standalone sequential Playwright audit & benchmark script (also see `tools/perf/bench_load.mjs` for targeted local-build comparisons):

```sh
# Full live production verification + 3-run Cold/Warm benchmark vs turbowarp.org
node tools/perf/verify_live_prod.mjs

# Custom run count and JSON report export
node tools/perf/verify_live_prod.mjs --runs=3 --json=/tmp/live-prod-report.json

# Run Part 1 verification only (no benchmarks)
node tools/perf/verify_live_prod.mjs --skip-bench

# Run Part 2 benchmarks only
node tools/perf/verify_live_prod.mjs --skip-verify --runs=3
```
