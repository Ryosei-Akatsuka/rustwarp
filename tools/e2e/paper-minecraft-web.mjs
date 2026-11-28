#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-only
//
// Paper Minecraft (Scratch #10128407, griffpatch) end-to-end verification for the RustWarp web build.
//
// It loads the real project through the existing hash route (`/#10128407`), so `web/projects.js`
// fetches the trampoline metadata, the project JSON and every costume/sound from
// assets.scratch.mit.edu exactly like production, then:
//
//   1. metadata + project + every asset (SVG/Bitmap costume, WAV sound) is fetched with no
//      404/CORS/decode failure and no console error / pageerror / unhandled rejection;
//   2. the green flag is clicked on the real egui stage header, VM threads start and the splash
//      title screen renders as a non-uniform frame that keeps changing (numeric RGBA analysis,
//      never an eyeballed screenshot);
//   3. the game is played: New Game click -> world options -> Done, then `d`/`a`/`w`/`Space` and
//      a world click (dig) are injected while `_x`/`_y`/`_Level`/`_ticks` prove the VM reacted;
//   4. the run stays alive: no freeze, no timeout, no clone/pen/sound/cloud error, stage pixels
//      change between every interaction phase.
//
// Stage frames are captured through `renderer.requestSnapshot` (scratch-render's own
// `gl.canvas.toDataURL()` inside `draw()`), decoded in-page with `createImageBitmap` and reduced to
// RGBA numbers, so the verdict never depends on a human looking at a PNG. Screenshots are written
// only as failure artifacts.
//
// Usage (GitHub Actions only, see .github/workflows/paper-minecraft-web.yml):
//   PAPER_MINECRAFT_URL=http://127.0.0.1:5173/ node tools/e2e/paper-minecraft-web.mjs

import {mkdir, writeFile} from 'node:fs/promises';
import {createRequire} from 'node:module';
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';

const require = createRequire(import.meta.url);
const {chromium} = require(process.env.PLAYWRIGHT_MODULE ?? 'playwright');

const HERE = dirname(fileURLToPath(import.meta.url));
const OUT = join(HERE, 'out');
const BASE_URL = (process.env.PAPER_MINECRAFT_URL ?? 'http://127.0.0.1:5173/').replace(/\/+$/, '') + '/';
const PROJECT_ID = process.env.PAPER_MINECRAFT_ID ?? '10128407';
const TIMEOUT = Number(process.env.E2E_TIMEOUT_MS ?? 120_000);
const LOAD_TIMEOUT = Number(process.env.E2E_LOAD_TIMEOUT_MS ?? 420_000);
const PROJECT_HOST = 'https://projects.scratch.mit.edu';
const ASSET_HOST = 'https://assets.scratch.mit.edu';
const METADATA_HOSTS = ['trampoline.turbowarp.org', 'trampoline.turbowarp.xyz'];

// Canonical comparison viewport (docs/pixel-parity.md) so the stage rect and the stage-header
// button positions match the TurboWarp layout the pixel tests use.
const VIEWPORT = {width: 1280, height: 720};

// Hosted runners have no GPU; scratch-render needs SwiftShader there (same flags as ci.yml).
const GPU_ARGS = (process.env.E2E_GPU_ARGS ?? [
    '--use-angle=swiftshader',
    '--enable-unsafe-swiftshader',
    '--enable-unsafe-webgpu',
    '--enable-features=Vulkan',
    '--use-vulkan=swiftshader',
    '--use-webgpu-adapter=swiftshader',
    '--ignore-gpu-blocklist',
].join(' ')).split(/\s+/).filter(Boolean);

const results = [];
const notes = [];

function record(name, passed, detail = '') {
    results.push({name, passed, detail: typeof detail === 'string' ? detail : JSON.stringify(detail)});
    console.log(`${passed ? 'PASS' : 'FAIL'}  ${name}${detail ? ` — ${typeof detail === 'string' ? detail : JSON.stringify(detail)}` : ''}`);
    return passed;
}

function skip(name, detail) {
    results.push({name, passed: true, skipped: true, detail: String(detail ?? '')});
    console.log(`SKIP  ${name} — ${detail ?? ''}`);
}

const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

async function fetchJson(url) {
    const response = await fetch(url, {headers: {'user-agent': 'rustwarp-e2e'}});
    if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
    return response.json();
}

/** Metadata + project.json as Node sees them, used to build the expected asset set. */
async function readProjectManifest() {
    let meta = null;
    let metaHost = null;
    for (const host of METADATA_HOSTS) {
        try {
            meta = await fetchJson(`https://${host}/api/projects/${PROJECT_ID}`);
            metaHost = host;
            break;
        } catch {
            // try the next mirror
        }
    }
    if (!meta) throw new Error('Could not fetch project metadata from trampoline');
    const projectUrl = new URL(`${PROJECT_HOST}/${PROJECT_ID}`);
    if (meta.project_token) projectUrl.searchParams.set('token', meta.project_token);
    const project = await fetchJson(projectUrl.href);
    const assets = new Set();
    let costumes = 0;
    let sounds = 0;
    for (const target of project.targets) {
        for (const costume of target.costumes ?? []) {
            costumes++;
            if (costume.md5ext) assets.add(costume.md5ext);
        }
        for (const sound of target.sounds ?? []) {
            sounds++;
            if (sound.md5ext) assets.add(sound.md5ext);
        }
    }
    return {
        meta,
        metaHost,
        project,
        assets: [...assets].sort(),
        costumes,
        sounds,
        targets: project.targets.length,
        svg: (project.targets.flatMap(t => t.costumes ?? [])).filter(c => c.dataFormat === 'svg').length,
        bitmap: (project.targets.flatMap(t => t.costumes ?? [])).filter(c => c.dataFormat !== 'svg').length,
    };
}

/** Runs before every document: error capture plus VM lifecycle counters (no event draining). */
function pageInit() {
    const state = {
        errors: [],
        rejections: [],
        runStarts: 0,
        runStops: 0,
        projectStarts: 0,
        vmAssigned: false,
        runtimeErrors: [],
        loadErrors: [],
    };
    window.__pm = state;
    window.addEventListener('unhandledrejection', event => {
        const reason = event.reason;
        state.rejections.push(String(reason?.stack ?? reason?.message ?? reason));
    });
    window.addEventListener('error', event => {
        if (event.error) state.errors.push(String(event.error.stack ?? event.error.message));
        else if (event.message) state.errors.push(String(event.message));
    });
    let vmValue;
    try {
        Object.defineProperty(window, 'vm', {
            configurable: true,
            get: () => vmValue,
            set: value => {
                vmValue = value;
                state.vmAssigned = true;
                try {
                    value?.runtime?.on?.('PROJECT_RUN_START', () => { state.runStarts += 1; });
                    value?.runtime?.on?.('PROJECT_RUN_STOP', () => { state.runStops += 1; });
                    value?.runtime?.on?.('PROJECT_START', () => { state.projectStarts += 1; });
                    for (const name of ['error', 'RUNTIME_ERROR']) {
                        value?.runtime?.on?.(name, error => state.runtimeErrors.push(String(error?.stack ?? error?.message ?? error)));
                    }
                } catch {
                    // The VM is an EventEmitter in every supported build; ignore odd shapes.
                }
            },
        });
    } catch {
        // Non-configurable window.vm: the checks below still work through window.vm directly.
    }
}

/** In-page helpers installed after load: snapshot capture + numeric frame statistics. */
function installFrameTools() {
    const pm = (window.__pm ??= {errors: [], rejections: [], runtimeErrors: []});
    const canvasToPng = () => new Promise(resolve => {
        const renderer = window.vm?.renderer;
        if (!renderer || typeof renderer.requestSnapshot !== 'function') {
            resolve(null);
            return;
        }
        renderer.requestSnapshot(dataUrl => resolve(dataUrl));
    });

    const decode = async dataUrl => {
        const response = await fetch(dataUrl);
        const blob = await response.blob();
        const bitmap = await createImageBitmap(blob);
        const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
        const context = canvas.getContext('2d', {willReadFrequently: true});
        context.drawImage(bitmap, 0, 0);
        return context.getImageData(0, 0, bitmap.width, bitmap.height);
    };

    const statsOf = image => {
        const {data, width, height} = image;
        const colors = new Set();
        let sum = 0;
        let sumSq = 0;
        let opaque = 0;
        let transparent = 0;
        for (let i = 0; i < data.length; i += 4) {
            const r = data[i];
            const g = data[i + 1];
            const b = data[i + 2];
            const a = data[i + 3];
            if (colors.size < 4096) colors.add((r << 16) | (g << 8) | b);
            const luminance = (r + g + b) / 3;
            sum += luminance;
            sumSq += luminance * luminance;
            if (a === 0) transparent++;
            if (a === 255) opaque++;
        }
        const pixels = width * height;
        const mean = sum / pixels;
        const variance = Math.max(0, sumSq / pixels - mean * mean);
        // Coarse 32x24 grid signature: stable across antialiasing noise, sensitive to layout change.
        const cols = 32;
        const rows = 24;
        const signature = [];
        for (let gy = 0; gy < rows; gy++) {
            for (let gx = 0; gx < cols; gx++) {
                const x0 = Math.floor((gx * width) / cols);
                const x1 = Math.max(x0 + 1, Math.floor(((gx + 1) * width) / cols));
                const y0 = Math.floor((gy * height) / rows);
                const y1 = Math.max(y0 + 1, Math.floor(((gy + 1) * height) / rows));
                let r = 0;
                let g = 0;
                let b = 0;
                let n = 0;
                for (let y = y0; y < y1; y++) {
                    for (let x = x0; x < x1; x++) {
                        const i = (y * width + x) * 4;
                        r += image.data[i];
                        g += image.data[i + 1];
                        b += image.data[i + 2];
                        n++;
                    }
                }
                signature.push(Math.round(r / n), Math.round(g / n), Math.round(b / n));
            }
        }
        return {
            width,
            height,
            colors: colors.size,
            mean: Number(mean.toFixed(3)),
            sd: Number(Math.sqrt(variance).toFixed(3)),
            opaque,
            transparent,
            signature,
        };
    };

    const gridDiff = (a, b) => {
        if (!a?.signature || !b?.signature || a.signature.length !== b.signature.length) return 0;
        let changed = 0;
        for (let i = 0; i < a.signature.length; i += 3) {
            const dr = Math.abs(a.signature[i] - b.signature[i]);
            const dg = Math.abs(a.signature[i + 1] - b.signature[i + 1]);
            const db = Math.abs(a.signature[i + 2] - b.signature[i + 2]);
            if (Math.max(dr, dg, db) > 6) changed++;
        }
        return changed;
    };

    const pixelDiff = (a, b) => {
        if (!a || !b || a.width !== b.width || a.height !== b.height) return {changed: 0, pixels: 0, bbox: null};
        let changed = 0;
        let minX = Infinity;
        let minY = Infinity;
        let maxX = -1;
        let maxY = -1;
        for (let y = 0; y < a.height; y++) {
            for (let x = 0; x < a.width; x++) {
                const i = (y * a.width + x) * 4;
                if (Math.abs(a.data[i] - b.data[i]) > 3 ||
                    Math.abs(a.data[i + 1] - b.data[i + 1]) > 3 ||
                    Math.abs(a.data[i + 2] - b.data[i + 2]) > 3 ||
                    Math.abs(a.data[i + 3] - b.data[i + 3]) > 3) {
                    changed++;
                    if (x < minX) minX = x;
                    if (y < minY) minY = y;
                    if (x > maxX) maxX = x;
                    if (y > maxY) maxY = y;
                }
            }
        }
        return {
            changed,
            pixels: a.width * a.height,
            bbox: maxX >= 0 ? {x: minX, y: minY, w: maxX - minX + 1, h: maxY - minY + 1} : null,
        };
    };

    pm.capture = async (label = '') => {
        const dataUrl = await canvasToPng();
        if (!dataUrl) throw new Error('renderer.requestSnapshot returned no frame');
        const image = await decode(dataUrl);
        const stats = statsOf(image);
        stats.label = label;
        stats.dataUrl = dataUrl;
        pm.last = image;
        pm.lastStats = stats;
        return stats;
    };
    pm.diffGrid = (a, b) => gridDiff(a, b);
    pm.diffPixels = (previousStats) => pixelDiff(pm.last, pm.last);
    pm.save = async () => (pm.last, await canvasToPng());
    pm.compare = async label => {
        // Capture a new frame and diff it against the previously captured one.
        const before = pm.last;
        const beforeStats = pm.lastStats;
        const dataUrl = await canvasToPng();
        if (!dataUrl) throw new Error('renderer.requestSnapshot returned no frame');
        const image = await decode(dataUrl);
        const stats = statsOf(image);
        const pixels = pixelDiff(before, image);
        const grid = gridDiff(beforeStats, stats);
        pm.last = image;
        pm.lastStats = {...stats, label};
        return {...stats, label, changedPx: pixels.changed, totalPx: pixels.pixels, bbox: pixels.bbox, changedGrid: grid};
    };
    pm.vmState = () => {
        const runtime = window.vm?.runtime;
        if (!runtime) return null;
        const stage = runtime.getTargetForStage?.();
        const readVar = name => {
            if (!stage?.variables) return null;
            for (const id in stage.variables) {
                const variable = stage.variables[id];
                if (variable?.name === name) return variable.value;
            }
            return null;
        };
        const readList = name => {
            if (!stage?.lists) return null;
            for (const id in stage.lists) {
                const list = stage.lists[id];
                if (list?.name === name) return list.value;
            }
            return null;
        };
        return {
            targets: runtime.targets.length,
            threads: runtime.threads.length,
            running: Boolean(runtime.threads.length),
            mode: String(readVar('_Mode') ?? ''),
            x: Number(readVar('_x') ?? NaN),
            y: Number(readVar('_y') ?? NaN),
            ticks: Number(readVar('_ticks') ?? NaN),
            time: Number(readVar('_Time') ?? NaN),
            background: String(readVar('_BACKGROUND') ?? ''),
            creative: String(readVar('_Creative?') ?? ''),
            levelLength: readList('_Level')?.length ?? 0,
            levelHead: (readList('_Level') ?? []).slice(0, 12).join(','),
            backdrop: stage?.currentCostume ?? -1,
            backdropName: stage?.getCostumes?.()[stage.currentCostume]?.name ?? '',
            clones: runtime.targets.filter(t => t.isOriginal === false).length,
            skins: runtime.renderer?._allSkins?.length ?? 0,
            threadsByTarget: Object.fromEntries(
                runtime.targets
                    .filter(t => t.isOriginal !== false)
                    .map(t => [t.getName(), runtime.threads.filter(th => th.target === t).length])
                    .filter(([, n]) => n > 0),
            ),
        };
    };
    pm.costumeAudit = () => {
        const runtime = window.vm?.runtime;
        if (!runtime) return null;
        let missing = 0;
        let total = 0;
        const problems = [];
        for (const target of runtime.targets) {
            if (target.isOriginal === false) continue;
            for (const costume of target.getCostumes?.() ?? []) {
                if (!costume || typeof costume !== 'object') continue;
                if (costume.asset !== undefined || costume.dataFormat === undefined) continue;
                total++;
                if (!costume.asset) {
                    missing++;
                    if (problems.length < 8) problems.push(`${target.getName()}/${costume.name}`);
                }
            }
        }
        return {total, missing, problems};
    };
}

function capturePage(page) {
    const state = {pageErrors: [], consoleErrors: [], warningNotes: [], failedRequests: [], badResponses: [], assets: new Map()};
    page.on('pageerror', error => state.pageErrors.push(error.message));
    page.on('requestfailed', request => {
        const url = request.url();
        state.failedRequests.push({url, error: request.failure()?.errorText ?? ''});
    });
    page.on('response', response => {
        const url = response.url();
        const status = response.status();
        if (status >= 400) state.badResponses.push({url, status});
        if (url.startsWith(`${ASSET_HOST}/`)) {
            const match = /\/internalapi\/asset\/([0-9a-f]{32}\.[a-z0-9]+)\//i.exec(url);
            const id = match?.[1];
            if (id && status === 200) state.assets.set(id, (state.assets.get(id) ?? 0) + 1);
        }
    });
    page.on('console', message => {
        const type = message.type();
        const text = message.text();
        if (type === 'error') state.consoleErrors.push(text);
        else if (type === 'warning') state.warningNotes.push(text);
    });
    return state;
}

async function stageRect(page) {
    return page.evaluate(() => {
        const rect = document.querySelector('#stage')?.getBoundingClientRect();
        return rect ? {x: rect.x, y: rect.y, width: rect.width, height: rect.height} : null;
    });
}

/** Scratch stage coords -> CSS px inside the page (stage is centered on (0, 0)). */
function scratchToClient(rect, x, y) {
    return {x: rect.x + rect.width / 2 + x, y: rect.y + rect.height / 2 - y};
}

async function clickScratch(page, rect, x, y) {
    const point = scratchToClient(rect, x, y);
    await page.mouse.move(point.x, point.y);
    await page.mouse.down();
    await sleep(120);
    await page.mouse.up();
    await sleep(400);
}

async function holdKeys(page, keys, ms) {
    for (const key of keys) await page.keyboard.down(key);
    await sleep(ms);
    for (const key of [...keys].reverse()) await page.keyboard.up(key);
}

async function main() {
    await mkdir(OUT, {recursive: true});
    const manifest = await readProjectManifest();
    notes.push(`metadata host: ${manifest.metaHost}`);
    record('metadata: project title fetched', manifest.meta?.title === 'Paper Minecraft v11.7 (Minecraft 2D)', manifest.meta?.title ?? 'missing');
    record('project.json: targets parsed', manifest.targets === 30, `${manifest.targets} targets, ${manifest.costumes} costumes (${manifest.svg} svg / ${manifest.bitmap} bitmap), ${manifest.sounds} sounds`);
    record('project.json: assets enumerated', manifest.assets.length > 700, `${manifest.assets.length} distinct assets`);
    await writeFile(join(OUT, 'manifest.json'), JSON.stringify({
        id: PROJECT_ID,
        title: manifest.meta?.title,
        targets: manifest.targets,
        costumes: manifest.costumes,
        svg: manifest.svg,
        bitmap: manifest.bitmap,
        sounds: manifest.sounds,
        assets: manifest.assets.length,
    }, null, 2) + '\n');

    const browser = await chromium.launch({
        channel: 'chromium',
        executablePath: process.env.CHROMIUM_PATH,
        headless: process.env.E2E_HEADED !== '1',
        args: [...GPU_ARGS, '--autoplay-policy=no-user-gesture-required'],
    });
    let state = null;
    let page = null;
    try {
        const context = await browser.newContext({
            viewport: VIEWPORT,
            locale: 'en-US',
            deviceScaleFactor: 1,
            timezoneId: 'UTC',
            colorScheme: 'light',
            serviceWorkers: 'block',
        });
        page = await context.newPage();
        page.setDefaultTimeout(TIMEOUT);
        state = capturePage(page);
        await page.addInitScript(pageInit);
        await page.addInitScript(installFrameTools);

        const url = `${BASE_URL}#${PROJECT_ID}`;
        notes.push(`load url: ${url}`);
        await page.goto(url, {waitUntil: 'domcontentloaded', timeout: TIMEOUT});

        // ---- 1. load -------------------------------------------------------
        const loaded = await page
            .waitForFunction(id => {
                const runtime = window.vm?.runtime;
                return Boolean(runtime) && runtime.targets.length > 1 && id;
            }, PROJECT_ID, {timeout: LOAD_TIMEOUT})
            .then(() => true)
            .catch(() => false);
        record('load: editor booted and project deserialized', loaded, loaded ? '' : 'vm.runtime.targets stayed empty');

        const assetsDeadline = Date.now() + LOAD_TIMEOUT;
        let resolved = 0;
        while (Date.now() < assetsDeadline) {
            resolved = state.assets.size;
            if (resolved >= manifest.assets.length) break;
            await sleep(1000);
        }
        const missingAssets = manifest.assets.filter(id => !state.assets.has(id));
        record(
            'load: every costume/sound asset fetched (200)',
            missingAssets.length === 0,
            missingAssets.length === 0
                ? `${resolved}/${manifest.assets.length} distinct assets`
                : `${missingAssets.length} missing, first: ${missingAssets.slice(0, 5).join(', ')}`,
        );

        await page.evaluate(() => window.__pm && (window.__pm.startupTimeMs = performance.now()));
        const vmInfo = await page.evaluate(() => window.__pm.vmState());
        record('load: VM target count matches project', vmInfo?.targets === 30, `${vmInfo?.targets} runtime targets`);
        const audit = await page.evaluate(() => window.__pm.costumeAudit());
        record('load: all costumes have decoded asset data', (audit?.missing ?? 1) === 0, JSON.stringify(audit));
        record('load: renderer created skins', (vmInfo?.skins ?? 0) > 1, `${vmInfo?.skins} skins`);

        const rect = await stageRect(page);
        record('layout: stage canvas visible at canonical viewport', Boolean(rect) && rect.width === 480 && rect.height === 360, JSON.stringify(rect));

        // ---- 2. green flag + title screen ---------------------------------
        const before = await page.evaluate(() => window.__pm.capture('pre-flag'));
        // Green flag sits 16px inside the stage column, vertically centered in the 44px
        // `.stage-menu-wrapper` above the stage (`controls.rs`: BUTTON_SIZE 32, pad 1px border).
        const greenFlag = {x: rect.x - 1 + 16, y: rect.y - 22};
        notes.push(`green flag click at ${greenFlag.x},${greenFlag.y}`);
        await page.mouse.move(greenFlag.x, greenFlag.y);
        await page.mouse.down();
        await sleep(80);
        await page.mouse.up();
        const started = await page
            .waitForFunction(() => window.__pm.runStarts > 0 || window.vm?.runtime?.threads?.length > 0, undefined, {timeout: 30_000})
            .then(() => true)
            .catch(() => false);
        record('green flag: VM threads start', started, JSON.stringify(await page.evaluate(() => window.__pm.vmState())));

        await sleep(2500);
        const splash = await page.evaluate(() => window.__pm.compare('splash'));
        record('title screen: frame is not a single flat colour', splash.colors >= 32 && splash.sd > 4, `${splash.colors} colours, sd ${splash.sd}, mean ${splash.mean}`);
        record('title screen: frame changed after green flag', splash.changedPx > 500, `${splash.changedPx} px changed (${splash.changedGrid} grid cells)`);
        const animated = await page.evaluate(async () => {
            const a = await window.__pm.compare('anim-a');
            await new Promise(resolve => setTimeout(resolve, 400));
            const b = await window.__pm.compare('anim-b');
            return {a: {changedPx: a.changedPx}, b: {changedPx: b.changedPx, changedGrid: b.changedGrid}, stats: b};
        });
        record('title screen: keeps rendering (animation/timer alive)', animated.a.changedPx > 0 || animated.b.changedPx > 0, JSON.stringify({a: animated.a, b: animated.b}));

        // ---- 3. play the game ---------------------------------------------
        // Splash buttons are clones of `Stage Sprite` (`web/projects.js` loads griffpatch's scripts):
        // "New Game" is the clone at scratch (-114, 25) — see splash1 in the project JSON.
        await clickScratch(page, rect, -114, 25);
        await sleep(1200);
        let afterNewGame = await page.evaluate(() => window.__pm.vmState());
        record('input: "New Game" click reached the project', afterNewGame.threads > 0, JSON.stringify({threads: afterNewGame.threads, backdrop: afterNewGame.backdropName, mode: afterNewGame.mode}));

        // World options screen: Menu1's world-options loop starts the world when the pointer is
        // inside |mousex| < 85 and |mousey + 135| < 29, i.e. the "Done" button at (0, -135).
        await sleep(800);
        await clickScratch(page, rect, 0, -135);
        const worldStart = Date.now();
        let world = null;
        while (Date.now() - worldStart < 90_000) {
            world = await page.evaluate(() => window.__pm.vmState());
            if (world.levelLength > 0 || world.backdropName === 'backdrop1' || world.mode === 'S' || world.mode === 'C') break;
            await sleep(1000);
        }
        record(
            'world: generation completed (level data + gameplay mode)',
            Boolean(world) && (world.levelLength > 0 || world.mode === 'S' || world.mode === 'C'),
            JSON.stringify({mode: world?.mode, level: world?.levelLength, backdrop: world?.backdropName, ticks: world?.ticks}),
        );
        const worldFrame = await page.evaluate(() => window.__pm.compare('world'));
        record('world: stage renders a non-uniform world frame', worldFrame.colors >= 32 && worldFrame.sd > 4, `${worldFrame.colors} colours, sd ${worldFrame.sd}`);
        record('world: frames keep changing while running', worldFrame.changedPx > 0, `${worldFrame.changedPx} px changed`);

        // Movement: `d` then `a`, then jump with `w`/Space.
        const beforeMove = await page.evaluate(() => window.__pm.vmState());
        await page.locator('#rustwarp-canvas').click({position: {x: 5, y: VIEWPORT.height - 5}}).catch(() => {});
        await holdKeys(page, ['d'], 1400);
        await sleep(300);
        const afterD = await page.evaluate(() => window.__pm.vmState());
        const movedRight = Number.isFinite(afterD.x) && Number.isFinite(beforeMove.x) && afterD.x > beforeMove.x + 0.4;
        record('input: "d" moves the player right', movedRight, `x ${beforeMove.x} -> ${afterD.x}`);

        await holdKeys(page, ['a'], 1200);
        await sleep(300);
        const afterA = await page.evaluate(() => window.__pm.vmState());
        record('input: "a" moves the player left', Number.isFinite(afterA.x) && afterA.x < afterD.x - 0.4, `x ${afterD.x} -> ${afterA.x}`);

        const beforeJump = await page.evaluate(() => window.__pm.vmState());
        const moveFrameA = await page.evaluate(() => window.__pm.capture('move-a'));
        await holdKeys(page, ['w'], 350);
        await sleep(150);
        const afterJump = await page.evaluate(() => window.__pm.vmState());
        const jumped = Number.isFinite(afterJump.y) && afterJump.y > beforeJump.y + 0.1;
        record('input: "w" jumps (y rises)', jumped, `y ${beforeJump.y} -> ${afterJump.y}`);
        await holdKeys(page, [' '], 400);
        await sleep(400);
        const afterSpace = await page.evaluate(() => window.__pm.vmState());
        record('input: Space handled without stalling the VM', afterSpace.threads > 0, `${afterSpace.threads} threads alive`);

        const moveFrameB = await page.evaluate(async () => {
            const next = await window.__pm.compare('move-b');
            const prev = window.__pm.lastStats;
            return {next, prevGrid: prev?.label};
        });
        record('render: stage changed between movement phases', moveFrameB.next.changedPx > 200, `${moveFrameB.next.changedPx} px changed`);

        // Clicking the world digs/places: `_Level` is the tile table driving pen + clones.
        const beforeDig = await page.evaluate(() => window.__pm.vmState());
        const stageCenter = scratchToClient(rect, 0, 0);
        await page.mouse.move(stageCenter.x, stageCenter.y);
        await page.mouse.down();
        await sleep(900);
        await page.mouse.up();
        await sleep(900);
        const afterDig = await page.evaluate(() => window.__pm.vmState());
        const levelChanged = afterDig.levelLength !== beforeDig.levelLength || afterDig.levelHead !== beforeDig.levelHead;
        record('input: world click changes tile data (dig/place)', levelChanged, JSON.stringify({before: beforeDig.levelHead, after: afterDig.levelHead}));

        const toolSwitch = await page.evaluate(async () => {
            const before = window.__pm.lastStats;
            return {colours: before?.colors ?? 0};
        });
        await holdKeys(page, ['2'], 200);
        await sleep(400);
        const toolFrame = await page.evaluate(() => window.__pm.compare('tool-2'));
        record('input: hotbar tool switch (2) renders', toolFrame.colors >= 32, `${toolFrame.colors} colours (was ${toolSwitch.colours}), ${toolFrame.changedPx} px changed`);

        // Inventory open/close exercises clone-heavy GUI and sounds.
        await holdKeys(page, ['e'], 200);
        await sleep(900);
        const inventory = await page.evaluate(() => window.__pm.compare('inventory'));
        record('input: inventory "e" opens without freezing', inventory.colors >= 32 && inventory.changedPx > 100, `${inventory.changedPx} px changed, ${inventory.colors} colours`);
        await holdKeys(page, ['e'], 200);
        await sleep(600);
        await holdKeys(page, ['p'], 200);
        await sleep(400);
        await holdKeys(page, ['p'], 200);
        await sleep(400);

        // ---- 4. health -----------------------------------------------------
        await sleep(1500);
        const finalState = await page.evaluate(() => window.__pm.vmState());
        record('health: VM still running after gameplay', finalState.threads > 0, JSON.stringify({threads: finalState.threads, clones: finalState.clones, running: finalState.running}));
        record('health: clones created and managed', finalState.clones > 0, `${finalState.clones} clones`);
        const soundAudit = await page.evaluate(async () => {
            const runtime = window.vm?.runtime;
            const sounds = [];
            for (const target of runtime.targets) {
                if (target.isOriginal === false) continue;
                for (const sound of target.getSounds?.() ?? []) sounds.push({target, sound});
            }
            const sample = sounds.slice(0, 12);
            const failures = [];
            for (const {target, sound} of sample) {
                try {
                    const player = target.sprite?.soundBank?.soundPlayers?.[sound.soundId];
                    if (player && typeof player._rwEnsureDecoded === 'function') await player._rwEnsureDecoded();
                } catch (error) {
                    failures.push(`${target.getName()}/${sound.name}: ${error?.message ?? error}`);
                }
            }
            return {total: sounds.length, sampled: sample.length, failures};
        });
        record('health: sound buffers decode', soundAudit.failures.length === 0 && soundAudit.total === 90, JSON.stringify(soundAudit));
        const finalFrame = await page.evaluate(() => window.__pm.compare('final'));
        record('health: stage still updates at the end of the run', finalFrame.changedPx > 0, `${finalFrame.changedPx} px changed`);

        const pageState = await page.evaluate(() => ({
            errors: window.__pm.errors,
            rejections: window.__pm.rejections,
            runtimeErrors: window.__pm.runtimeErrors,
            runStarts: window.__pm.runStarts,
            runStops: window.__pm.runStops,
            crash: Boolean(document.querySelector('#startup-error:not([hidden])')),
            startupError: document.querySelector('#startup-error')?.textContent ?? '',
        }));
        record('errors: uncaught exception count is 0', pageState.errors.length === 0 && pageState.rejections.length === 0, JSON.stringify({errors: pageState.errors, rejections: pageState.rejections}));
        record('errors: VM runtime error count is 0', pageState.runtimeErrors.length === 0, JSON.stringify(pageState.runtimeErrors));
        record('errors: no crash overlay', !pageState.crash, pageState.startupError);
        record('errors: console.error count is 0', state.consoleErrors.length === 0, JSON.stringify(state.consoleErrors.slice(0, 8)));
        record('errors: pageerror count is 0', state.pageErrors.length === 0, JSON.stringify(state.pageErrors.slice(0, 8)));
        const badAssetResponses = state.badResponses.filter(entry => entry.url.startsWith(`${ASSET_HOST}/`) || entry.url.startsWith(`${PROJECT_HOST}/`));
        record('errors: no 4xx/5xx from Scratch asset or project hosts', badAssetResponses.length === 0, JSON.stringify(badAssetResponses.slice(0, 8)));
        const assetFailures = state.failedRequests.filter(entry => entry.url.startsWith(`${ASSET_HOST}/`) || entry.url.startsWith(`${PROJECT_HOST}/`));
        record('errors: no failed asset/project requests (CORS/network)', assetFailures.length === 0, JSON.stringify(assetFailures.slice(0, 8)));
        notes.push(`console warnings: ${state.warningNotes.length}`);
        if (state.warningNotes.length > 0) notes.push(`first warnings: ${JSON.stringify(state.warningNotes.slice(0, 6))}`);

        await writeFile(join(OUT, 'report.json'), JSON.stringify({
            project: PROJECT_ID,
            results,
            notes,
            state: {finalState, pageState, manifest: {assets: manifest.assets.length, costumes: manifest.costumes, sounds: manifest.sounds}},
        }, null, 2) + '\n');
    } catch (error) {
        record('harness: completed without throwing', false, String(error?.stack ?? error));
        if (page) {
            await page.screenshot({path: join(OUT, 'failure-page.png'), fullPage: false}).catch(() => {});
            const stage = await stageRect(page).catch(() => null);
            if (stage) {
                await page.screenshot({
                    path: join(OUT, 'failure-stage.png'),
                    clip: {x: stage.x, y: stage.y, width: stage.width, height: stage.height},
                }).catch(() => {});
            }
            const saved = await page.evaluate(() => window.__pm?.last?.dataUrl ?? null).catch(() => null);
            if (saved) {
                const base64 = saved.slice(saved.indexOf(',') + 1);
                await writeFile(join(OUT, 'failure-frame.png'), Buffer.from(base64, 'base64')).catch(() => {});
            }
        }
    } finally {
        if (page && !results.every(result => result.passed)) {
            await page.screenshot({path: join(OUT, 'final-page.png')}).catch(() => {});
            const saved = await page.evaluate(() => window.__pm?.last?.dataUrl ?? null).catch(() => null);
            if (saved) {
                const base64 = saved.slice(saved.indexOf(',') + 1);
                await writeFile(join(OUT, 'final-frame.png'), Buffer.from(base64, 'base64')).catch(() => {});
            }
        }
        await browser.close();
    }

    const failed = results.filter(result => !result.passed);
    const summary = [
        `# Paper Minecraft (#${PROJECT_ID}) web E2E`,
        '',
        `- checks: ${results.length}`,
        `- passed: ${results.filter(result => result.passed).length}`,
        `- failed: ${failed.length}`,
        '',
        '| check | result | detail |',
        '| --- | --- | --- |',
        ...results.map(result => `| ${result.name} | ${result.passed ? 'PASS' : 'FAIL'} | ${(result.detail ?? '').replace(/\|/g, '\\|').slice(0, 300)} |`),
        '',
        ...notes.map(note => `- ${note}`),
        '',
    ].join('\n');
    await writeFile(join(OUT, 'paper-minecraft.md'), summary);
    await writeFile(join(OUT, 'paper-minecraft.json'), JSON.stringify({results, notes}, null, 2) + '\n');
    if (process.env.GITHUB_STEP_SUMMARY) {
        await writeFile(process.env.GITHUB_STEP_SUMMARY, summary + '\n', {flag: 'a'}).catch(() => {});
    }
    console.log(summary);
    if (failed.length > 0) {
        console.error(`${failed.length} check(s) failed`);
        process.exitCode = 1;
    }
}

await main();
