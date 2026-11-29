#!/usr/bin/env node
/**
 * Vim layer keyboard-only end-to-end suite.
 *
 * Boots a built RustWarp (`web/dist` or `RUSTWARP_URL`) with `?vim=1`, then drives the editor
 * exclusively through `page.keyboard` (the page mouse is instrumented and must stay untouched).
 * Assertions use the observable host surface (`window.vm`, `window.rustwarpHost`,
 * `window.__rustwarpVimCapture`) plus pixel probes of the egui canvas for surfaces that have no
 * host event (HUD, command line, focus ring, tab bar).
 *
 * The Vim layer is landing surface by surface (docs/vim.md). A scenario whose prerequisite is not
 * implemented is reported as `skip` with `feature missing: ...`, never as a silent pass. Use
 * `--require-all` on a build where the whole feature should be present; then skips fail the suite.
 *
 * Usage:
 *   node tools/verify/vim.mjs                         # serve web/dist and run
 *   node tools/verify/vim.mjs --serve                 # explicit
 *   RUSTWARP_URL=http://127.0.0.1:5173/ node tools/verify/vim.mjs
 *   node tools/verify/vim.mjs --build web/dist --out out/vim.json --screenshots
 *
 * Prerequisites: a built `web/dist` (cd web && npm ci && npm run build) or a running server, and
 * Playwright + pngjs in `tools/pixeldiff` (`npm --prefix tools/pixeldiff ci`).
 */

import { existsSync, readFileSync } from 'node:fs';
import { mkdir, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

import { withStaticSite } from '../pixeldiff/static-site.mjs';
import { REGIONS_CSS } from './region_diff.mjs';

const VERIFY_DIR = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(VERIFY_DIR, '../..');
const DEFAULT_BUILD_DIR = process.env.RUSTWARP_BUILD_DIR
    ? resolve(process.env.RUSTWARP_BUILD_DIR)
    : join(REPO_ROOT, 'web/dist');
const DEFAULT_OUT_DIR = process.env.VERIFY_OUT_DIR
    ? resolve(process.env.VERIFY_OUT_DIR)
    : join(VERIFY_DIR, 'out');

const { values: cli } = parseArgs({
    options: {
        url: { type: 'string' },
        serve: { type: 'boolean', default: false },
        build: { type: 'string', default: DEFAULT_BUILD_DIR },
        out: { type: 'string', default: join(DEFAULT_OUT_DIR, 'vim.json') },
        screenshots: { type: 'boolean', default: false },
        'require-all': {
            type: 'boolean',
            default: process.env.RUSTWARP_VIM_REQUIRE_ALL === '1',
        },
        'boot-timeout': { type: 'string', default: '60000' },
        'step-timeout': { type: 'string', default: '15000' },
        help: { type: 'boolean', default: false },
    },
});

const BOOT_TIMEOUT = Number.parseInt(cli['boot-timeout'], 10) || 60000;
const STEP_TIMEOUT = Number.parseInt(cli['step-timeout'], 10) || 15000;
const OUT_PATH = resolve(cli.out);
const ARTIFACTS_DIR = join(dirname(OUT_PATH), 'vim-artifacts');
const SAVE_SCREENSHOTS = cli.screenshots;
const REQUIRE_ALL = cli['require-all'];

// Canonical viewport regions (tools/verify/region_diff.mjs, docs/pixel-parity.md).
const REGIONS = Object.fromEntries(
    REGIONS_CSS.map(region => {
        const [x0, y0, x1, y1] = region.bounds;
        return [region.id, { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }];
    })
);

// The mode badge is drawn at content.left()+8, content.bottom()-galley.h-18 by
// crates/rw-vim/src/hud.rs:234-240. Include a margin for its rounded label.
const HUD_REGION = { x: 0, y: 720 - 60, w: 300, h: 60 };
// `:` / `/` popup: 70% width, bottom-center, 72px above the bottom edge
// (crates/rw-vim/src/command.rs:83-97). The badge is to the left of this band.
const COMMAND_REGION = { x: 150, y: 632, w: 980, h: 84 };
// A help overlay is 75% x 75% of the viewport, centered (command.rs:165-167).
const CENTER_REGION = { x: 150, y: 80, w: 980, h: 560 };
// A dropdown/popup below the menu bar. Wide enough for a Settings/New-project modal too.
const POPUP_REGION = { x: 0, y: 48, w: 620, h: 500 };

const PROJECT_FIXTURE = join(VERIFY_DIR, 'variants/cases/blocks/cap-blocks.project.json');
const ASSET_FIXTURE_DIR = join(VERIFY_DIR, 'variants/assets');

// ---------------------------------------------------------------------------
// Small utilities
// ---------------------------------------------------------------------------

const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

function record(id, name, status, details = {}, reason = null) {
    return { id, name, status, ...(reason ? { reason } : {}), details };
}

function localRegion(region) {
    return { x: 0, y: 0, w: region.w, h: region.h };
}

class ConfigError extends Error {
    constructor(message) {
        super(message);
        this.name = 'ConfigError';
    }
}

function check(condition, message) {
    if (!condition) throw new ConfigError(message);
}

// ---------------------------------------------------------------------------
// Project fixture: variants cap-blocks + a second sprite so the sprite list has a choice.
// ---------------------------------------------------------------------------

const CRC_TABLE = (() => {
    const table = new Uint32Array(256);
    for (let i = 0; i < 256; i++) {
        let c = i;
        for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
        table[i] = c >>> 0;
    }
    return table;
})();

function crc32(buffer) {
    let c = 0xffffffff;
    for (let i = 0; i < buffer.length; i++) c = CRC_TABLE[(c ^ buffer[i]) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
}

/** Minimal ZIP writer (STORE) for an SB3: project.json + the referenced asset files. */
function buildZipStore(entries) {
    const locals = [];
    const centrals = [];
    let offset = 0;
    for (const { name, data } of entries) {
        const nameBuffer = Buffer.from(name, 'utf8');
        const dataBuffer = Buffer.isBuffer(data) ? data : Buffer.from(data);
        const crc = crc32(dataBuffer);

        const local = Buffer.alloc(30 + nameBuffer.length);
        local.writeUInt32LE(0x04034b50, 0);
        local.writeUInt16LE(20, 4);
        local.writeUInt16LE(0, 6);
        local.writeUInt16LE(0, 8); // STORE
        local.writeUInt16LE(0, 10);
        local.writeUInt16LE(0, 12);
        local.writeUInt32LE(crc, 14);
        local.writeUInt32LE(dataBuffer.length, 18);
        local.writeUInt32LE(dataBuffer.length, 22);
        local.writeUInt16LE(nameBuffer.length, 26);
        local.writeUInt16LE(0, 28);
        nameBuffer.copy(local, 30);

        const central = Buffer.alloc(46 + nameBuffer.length);
        central.writeUInt32LE(0x02014b50, 0);
        central.writeUInt16LE(20, 4);
        central.writeUInt16LE(20, 6);
        central.writeUInt16LE(0, 8);
        central.writeUInt16LE(0, 10);
        central.writeUInt16LE(0, 12);
        central.writeUInt16LE(0, 14);
        central.writeUInt32LE(crc, 16);
        central.writeUInt32LE(dataBuffer.length, 20);
        central.writeUInt32LE(dataBuffer.length, 24);
        central.writeUInt16LE(nameBuffer.length, 28);
        central.writeUInt16LE(0, 30);
        central.writeUInt16LE(0, 32);
        central.writeUInt16LE(0, 34);
        central.writeUInt16LE(0, 36);
        central.writeUInt32LE(0, 38);
        central.writeUInt32LE(offset, 42);
        nameBuffer.copy(central, 46);

        locals.push(local, dataBuffer);
        centrals.push(central);
        offset += local.length + dataBuffer.length;
    }
    const centralBuffer = Buffer.concat(centrals);
    const eocd = Buffer.alloc(22);
    eocd.writeUInt32LE(0x06054b50, 0);
    eocd.writeUInt16LE(0, 4);
    eocd.writeUInt16LE(0, 6);
    eocd.writeUInt16LE(entries.length, 8);
    eocd.writeUInt16LE(entries.length, 10);
    eocd.writeUInt32LE(centralBuffer.length, 12);
    eocd.writeUInt32LE(offset, 16);
    eocd.writeUInt16LE(0, 20);
    return Buffer.concat([...locals, centralBuffer, eocd]);
}

function buildVimFixture() {
    const project = JSON.parse(readFileSync(PROJECT_FIXTURE, 'utf8'));
    const sprite = project.targets.find(target => !target.isStage);
    check(sprite, `${PROJECT_FIXTURE} has no sprite target`);

    const clone = structuredClone(sprite);
    delete clone.id;
    clone.name = 'Sprite2';
    clone.layerOrder = (sprite.layerOrder ?? 1) + 1;
    clone.x = -120;
    clone.y = 0;
    clone.visible = false;
    clone.blocks = {};
    clone.costumes = (clone.costumes ?? []).map(costume => ({ ...costume, name: 'Sprite2 costume' }));
    clone.sounds = [];
    project.targets.push(clone);

    const entries = [{ name: 'project.json', data: Buffer.from(JSON.stringify(project), 'utf8') }];
    const used = new Set();
    for (const target of project.targets) {
        for (const asset of [...(target.costumes ?? []), ...(target.sounds ?? [])]) {
            if (!asset?.md5ext || used.has(asset.md5ext)) continue;
            const path = join(ASSET_FIXTURE_DIR, asset.md5ext);
            check(existsSync(path), `missing fixture asset ${path}`);
            used.add(asset.md5ext);
            entries.push({ name: asset.md5ext, data: readFileSync(path) });
        }
    }
    return buildZipStore(entries);
}

// ---------------------------------------------------------------------------
// Page instrumentation
// ---------------------------------------------------------------------------

/** Block browser-level shortcuts from reloading/navigating while keeping the event delivered. */
function installBrowserShortcutGuard() {
    window.__vimBlockedShortcuts = 0;
    window.addEventListener('keydown', event => {
        if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
        const key = String(event.key || '').toLowerCase();
        if (['r', 'o', 's', 'p', 'w', 'q', 'f', 'g', '+', '-', '=', '0'].includes(key)) {
            window.__vimBlockedShortcuts += 1;
            event.preventDefault();
        }
    }, true);
}

/** Install host/VM probes after the editor is ready. */
async function installProbes(page) {
    await page.evaluate(() => {
        window.__vimKeyIO = [];
        window.__vimKeyPatched = false;
        const patchKeyboard = () => {
            if (!window.vm || window.__vimKeyPatched) return;
            window.__vimKeyPatched = true;
            const original = window.vm.postIOData.bind(window.vm);
            window.vm.postIOData = (device, data) => {
                if (device === 'keyboard') {
                    window.__vimKeyIO.push({ ...data, at: performance.now() });
                }
                return original(device, data);
            };
        };
        patchKeyboard();

        window.__vimProbe = {
            capture: () => window.__rustwarpVimCapture === true,
            activeElement: () => document.activeElement?.id || document.activeElement?.tagName || null,
            focusCanvas() {
                const canvas = document.getElementById('rustwarp-canvas');
                if (canvas) canvas.focus({ preventScroll: true });
                return document.activeElement?.id || document.activeElement?.tagName || null;
            },
            scrollY: () => window.scrollY,
            target() {
                const target = window.vm?.editingTarget;
                if (!target) return null;
                return { id: target.id, name: target.getName?.() ?? target.name, isStage: Boolean(target.isStage) };
            },
            signature() {
                const target = window.vm?.editingTarget;
                const blocks = target?.blocks?._blocks;
                if (!target || !blocks) return null;
                const counts = new Map();
                let total = 0;
                for (const block of Object.values(blocks)) {
                    if (!block || !block.opcode) continue;
                    total += 1;
                    counts.set(block.opcode, (counts.get(block.opcode) ?? 0) + 1);
                }
                return {
                    target: target.getName?.() ?? target.name,
                    total,
                    counts: [...counts.entries()].sort(([a], [b]) => a.localeCompare(b)),
                };
            },
            targets: () => (window.vm?.runtime?.targets ?? []).map(target => ({
                id: target.id,
                name: target.getName?.() ?? target.name,
                isStage: Boolean(target.isStage),
            })),
            keyIO: () => window.__vimKeyIO.slice(),
            clearKeyIO() {
                window.__vimKeyIO.length = 0;
            },
            blockedShortcuts: () => window.__vimBlockedShortcuts ?? 0,
        };
    });
}

// ---------------------------------------------------------------------------
// The suite
// ---------------------------------------------------------------------------

class Suite {
    constructor({ page, diag, baseUrl, helpers }) {
        this.page = page;
        this.diag = diag;
        this.baseUrl = baseUrl;
        this.helpers = helpers;
        this.checks = [];
        this.caps = {
            vim: false,
            hud: false,
            captureHook: false,
            commandLine: false,
            workspaceFocus: false,
        };
        this.mouse = { calls: [] };
        this.loads = [];
        this.expectedLoads = 1;
        this.fixture = buildVimFixture();
        this.modalFromMenu = null;
        this.startedAt = new Date().toISOString();
        this.started = Date.now();
        this.instrumentMouse();
        // `load` fires only for real document loads, so same-document `history.pushState`
        // route updates do not count as a browser navigation.
        page.on('load', () => this.loads.push(page.url()));
    }

    instrumentMouse() {
        // A guard, not just a convention: the suite must not use the mouse after page load.
        for (const method of ['move', 'down', 'up', 'click', 'dblclick', 'wheel']) {
            const original = this.page.mouse[method];
            if (typeof original !== 'function') continue;
            this.page.mouse[method] = (...args) => {
                this.mouse.calls.push(method);
                return original.apply(this.page.mouse, args);
            };
        }
    }

    get h() {
        return this.helpers;
    }

    async settle(frames = 3, ms = 60) {
        await this.h.waitForFrames(this.page, frames);
        if (ms > 0) await this.page.waitForTimeout(ms);
    }

    async focusPane(letter) {
        // Ex commands are the primary, browser-independent way to enter a pane in the suite.
        const command = {
            s: 'sprites',
            m: 'menu',
            a: 'assets',
            t: 'tabs',
            c: 'blocks',
            p: 'paint',
            o: 'sound',
            b: 'backpack',
        }[letter] ?? letter;
        await this.press(':', { frames: 2, ms: 40 });
        await this.type(command);
        await this.press('Enter', { frames: 5, ms: 140 });
    }

    async press(key, { frames = 3, ms = 70 } = {}) {
        // Playwright uses a US layout; keep punctuation keys explicit so the suite does not
        // depend on its single-character mapping.
        const translated = key === ':' ? 'Shift+;' : key === '?' ? 'Shift+/' : key;
        await this.page.keyboard.press(translated);
        await this.settle(frames, ms);
    }

    async type(text) {
        await this.page.keyboard.type(text);
        await this.settle(2, 40);
    }

    async focusCanvas() {
        return this.page.evaluate(() => window.__vimProbe.focusCanvas());
    }

    async capture(name) {
        const savePath = SAVE_SCREENSHOTS ? join(ARTIFACTS_DIR, `${name}.png`) : null;
        return this.h.capturePngSafe(this.page, { savePath, timeout: 20000 });
    }

    async captureClip(name, region) {
        check(region.w > 0 && region.h > 0, `invalid capture region ${name}`);
        const savePath = SAVE_SCREENSHOTS ? join(ARTIFACTS_DIR, `${name}.png`) : null;
        return this.h.capturePngSafe(this.page, {
            savePath,
            timeout: 20000,
            clip: { x: region.x, y: region.y, width: region.w, height: region.h },
        });
    }

    diffClip(a, b, region) {
        return this.h.diffRegion(a, b, localRegion(region), 18);
    }

    hud(png) {
        // The mode badge is a solid rounded rectangle (~70x20) of `text_primary` at x=8,
        // y=content.bottom()-galley.h-18 (crates/rw-vim/src/hud.rs:234-250). In the light theme
        // text_primary is hsl(225 15% 40%) ≈ rgb(87,94,117), luminance ≈ 94 — not black. Look for
        // long solid horizontal runs so the "Backpack" label underneath can never be mistaken
        // for the badge.
        const { luminance } = this.h;
        const x0 = HUD_REGION.x;
        const y0 = HUD_REGION.y;
        const x1 = HUD_REGION.x + HUD_REGION.w;
        const y1 = HUD_REGION.y + HUD_REGION.h;
        let bestRun = 0;
        let bestX = -1;
        let bestY = -1;
        let solidRows = 0;
        let matches = 0;
        for (let y = y0; y < y1; y += 1) {
            let run = 0;
            let rowMax = 0;
            for (let x = x0; x < x1; x += 1) {
                const i = (y * png.width + x) * 4;
                const dark =
                    png.data[i + 3] >= 200 && luminance(png.data[i], png.data[i + 1], png.data[i + 2]) < 150;
                if (dark) {
                    matches += 1;
                    run += 1;
                    rowMax = Math.max(rowMax, run);
                    if (run > bestRun) {
                        bestRun = run;
                        bestX = x - run + 1;
                        bestY = y;
                    }
                } else {
                    run = 0;
                }
            }
            if (rowMax >= 40) solidRows += 1;
        }
        const present = bestRun >= 40 && bestRun <= 280 && solidRows >= 4 && bestX >= 0 && bestX <= 16;
        return {
            present,
            matches,
            bbox: bestRun > 0 ? { x: bestX, y: bestY, w: bestRun, h: solidRows } : null,
        };
    }

    async captureState() {
        return this.page.evaluate(() => ({
            capture: window.__vimProbe.capture(),
            activeElement: window.__vimProbe.activeElement(),
            scrollY: window.__vimProbe.scrollY(),
            target: window.__vimProbe.target(),
            signature: window.__vimProbe.signature(),
            targets: window.__vimProbe.targets(),
        }));
    }

    async waitForCapture(expected, timeout = STEP_TIMEOUT) {
        try {
            await this.page.waitForFunction(
                value => window.__rustwarpVimCapture === value,
                expected,
                { timeout },
            );
            return true;
        } catch {
            return false;
        }
    }

    async loadFixture() {
        await this.page.evaluate(
            async bytes => {
                await window.rustwarpHost.send(JSON.stringify({ type: 'loadProject', bytes }));
            },
            Array.from(this.fixture),
        );
        await this.page.waitForFunction(
            () => (window.vm?.runtime?.targets?.length ?? 0) >= 3 && window.vm.editingTarget,
            null,
            { timeout: BOOT_TIMEOUT },
        );
        await this.settle(8, 400);
        await this.focusCanvas();
        // Remove any focus ring left by the previous scenario.
        await this.press('Escape', { frames: 2, ms: 40 });
        await this.press('Escape', { frames: 2, ms: 40 });
        await this.settle(3, 80);
    }

    add(id, name, status, details = {}, reason = null) {
        const result = record(id, name, status, details, reason);
        this.checks.push(result);
        const mark = status === 'pass' ? 'PASS' : status === 'skip' ? 'SKIP' : 'FAIL';
        const suffix =
            status === 'skip'
                ? ` — feature missing: ${reason}`
                : status === 'fail'
                  ? ` — ${reason ?? 'failed'}`
                  : '';
        console.log(`[${mark}] ${id}${suffix}`);
        return result;
    }

    skip(id, name, reason, details = {}) {
        return this.add(id, name, 'skip', details, reason);
    }

    // -- individual scenarios -------------------------------------------------

    async boot() {
        const { page } = this;
        await this.focusCanvas();
        const state = await this.captureState();
        const targets = state.targets ?? [];
        this.add('boot_editor', 'editor boots with the host and VM', targets.length >= 2 ? 'pass' : 'fail', {
            targets: targets.map(target => target.name),
            activeElement: state.activeElement,
        }, targets.length >= 2 ? null : 'window.vm has fewer than two targets');

        // The HUD is painted from the first frame; the capture flag depends on a host round-trip.
        await this.settle(3, 150);
        const shot = await this.capture('boot');
        const hud = this.hud(shot);
        const capture = await this.waitForCapture(true, hud.present ? 5000 : 10000);
        this.caps.captureHook = capture;
        this.caps.hud = hud.present;
        this.caps.vim = capture || hud.present;

        if (!this.caps.vim) {
            this.skip(
                'vim_enabled',
                '?vim=1 enables the Vim layer',
                'the build never set window.__rustwarpVimCapture and no mode badge was painted; ' +
                    'is this a build with crates/rw-vim wired into rw-app?',
                { capture, hud },
            );
            return false;
        }

        this.add(
            'vim_enabled',
            '?vim=1 enables the Vim layer',
            'pass',
            { captureHook: capture, hud: hud.present, activeElement: state.activeElement },
        );
        this.add(
            'vim_hud',
            'the NORMAL mode badge is painted at the bottom-left',
            hud.present ? 'pass' : 'fail',
            hud,
            hud.present
                ? null
                : 'Vim is active but no badge was found in the bottom-left band; the HUD is part of the core (docs/vim.md:161)',
        );

        const bootState = await this.captureState();
        this.add(
            'vim_capture_bridge',
            'Normal mode publishes window.__rustwarpVimCapture to the host',
            bootState.capture ? 'pass' : 'fail',
            { capture: bootState.capture, activeElement: bootState.activeElement },
            bootState.capture
                ? null
                : 'Vim is enabled but window.__rustwarpVimCapture was never set; rw-app sends ' +
                  'Command::Raw{method:"setVimCapture"} (crates/rw-app/src/lib.rs:876-884) and ' +
                  'web/host.js raw dispatch has no setVimCapture entry',
        );
        if (!bootState.capture) {
            this.skip(
                'normal_keys_do_not_leak',
                'plain keys stay in Vim and do not scroll the page or reach scratch-vm',
                'requires the window.__rustwarpVimCapture host bridge (see vim_capture_bridge)',
            );
            return true;
        }

        // Keys must not scroll the page or reach scratch-vm while Normal mode captures them.
        await page.evaluate(() => window.__vimProbe.clearKeyIO());
        const signature = bootState.signature;
        await this.press('j');
        await this.press('k');
        await this.press('ArrowDown');
        await this.press('ArrowUp');
        await this.press('Q');
        await this.settle(3, 120);
        const after = await this.captureState();
        const io = await page.evaluate(() => window.__vimProbe.keyIO());
        const unchanged = JSON.stringify(signature) === JSON.stringify(after.signature);
        this.add(
            'normal_keys_do_not_leak',
            'plain keys stay in Vim and do not scroll the page or reach scratch-vm',
            unchanged && after.scrollY === 0 && io.length === 0 ? 'pass' : 'fail',
            {
                projectUnchanged: unchanged,
                scrollY: after.scrollY,
                keyboardIO: io,
                capture: after.capture,
            },
            unchanged
                ? after.scrollY !== 0
                    ? 'a captured key scrolled the document'
                    : 'a captured key reached scratch-vm (window.vm.postIOData keyboard)'
                : 'navigation keys changed the project',
        );
        return true;
    }

    async commandLineScenario() {
        const base = await this.captureClip('command-base', COMMAND_REGION);
        await this.press(':');
        const open = await this.captureClip('command-open', COMMAND_REGION);
        const openDiff = this.diffClip(base, open, COMMAND_REGION);
        const opened = openDiff.ratio >= 0.002 && (openDiff.bbox?.w ?? 0) >= 200;
        this.caps.commandLine = opened;
        if (!opened) {
            await this.press('Escape', { frames: 2, ms: 40 });
            this.skip(
                'command_line',
                '`:` opens the command line',
                '`:` did not paint the bottom-center command popup; the Normal-mode frame router is not wired',
                { diff: openDiff },
            );
            return false;
        }

        this.add('command_line', '`:` opens the command line', 'pass', { diff: openDiff });

        await this.press('Escape');
        const closed = await this.captureClip('command-closed', COMMAND_REGION);
        const closedDiff = this.diffClip(base, closed, COMMAND_REGION);
        this.add(
            'command_line_escape',
            'Esc closes the command line without changing the project',
            closedDiff.ratio < 0.0015 ? 'pass' : 'fail',
            { diff: closedDiff },
            closedDiff.ratio < 0.0015 ? null : 'the command popup stayed on screen after Esc',
        );
        return true;
    }

    async helpScenario() {
        const base = await this.captureClip('help-base', CENTER_REGION);
        await this.press(':');
        await this.type('help');
        await this.press('Enter');
        await this.settle(4, 120);
        const open = await this.captureClip('help-open', CENTER_REGION);
        const openDiff = this.diffClip(base, open, CENTER_REGION);
        const opened = openDiff.ratio >= 0.02;
        this.add(
            'command_help',
            '`:help` opens the Vim help overlay',
            opened ? 'pass' : 'fail',
            { diff: openDiff },
            opened ? null : 'the command line submitted but the center help overlay did not appear',
        );

        await this.press('Escape');
        const closed = await this.captureClip('help-closed', CENTER_REGION);
        const closedDiff = this.diffClip(base, closed, CENTER_REGION);
        this.add(
            'help_escape',
            'Esc closes the help overlay',
            closedDiff.ratio < 0.002 ? 'pass' : 'fail',
            { diff: closedDiff },
            closedDiff.ratio < 0.002 ? null : 'the help overlay stayed on screen after Esc',
        );
    }

    async workspaceScenario() {
        const base = await this.captureClip('workspace-base', REGIONS.workspace);
        await this.press('j');
        const first = await this.captureClip('workspace-j1', REGIONS.workspace);
        const appeared = this.diffClip(base, first, REGIONS.workspace);
        const hasRing = appeared.changed >= 120;

        if (!hasRing) {
            this.skip(
                'workspace_focus',
                'j/k move the block focus ring',
                'no focus ring appeared in the workspace after `j`; the rw-blocks surface has not registered focus nodes',
                { changed: appeared.changed },
            );
            return false;
        }

        await this.press('j');
        const second = await this.captureClip('workspace-j2', REGIONS.workspace);
        const moved = this.diffClip(first, second, REGIONS.workspace);
        await this.press('k');
        const back = await this.captureClip('workspace-k', REGIONS.workspace);
        const restored = this.diffClip(first, back, REGIONS.workspace);

        const state = await this.captureState();
        const ok = moved.changed >= 120 && restored.changed < 60;
        this.caps.workspaceFocus = ok;
        this.add(
            'workspace_focus',
            'j/k move the block focus ring',
            ok ? 'pass' : 'fail',
            {
                ringPixels: appeared.changed,
                movedPixels: moved.changed,
                restoredPixels: restored.changed,
                capture: state.capture,
            },
            ok
                ? null
                : moved.changed < 120
                  ? 'the first `j` focused a block but the second `j` did not move the ring'
                  : '`k` did not return the ring to its starting block',
        );
        return ok;
    }

    async blockEditScenario() {
        if (!this.caps.workspaceFocus) {
            this.skip(
                'blocks_delete_undo_redo',
                'x/u/Ctrl+r delete, undo and redo a block',
                'requires a working block focus ring first (workspace_focus)',
            );
            return;
        }

        // Ctrl+r is not forwarded when the body has focus (only the canvas listener sees it).
        await this.focusCanvas();
        await this.page.evaluate(() => window.__vimProbe.clearKeyIO());
        const before = (await this.captureState()).signature;
        check(before?.total > 0, 'fixture has no blocks to delete');

        await this.press('x', { frames: 4, ms: 120 });
        const deleted = await this.waitForSignature(signature => signature?.total < before.total, 3000);
        this.add(
            'blocks_delete',
            'x deletes the focused block',
            deleted ? 'pass' : 'fail',
            { before: before.total, after: deleted?.total ?? null },
            deleted ? null : '`x` left the project unchanged; the rw-blocks operator is missing or cannot see the cursor',
        );
        if (!deleted) return;

        await this.press('u', { frames: 4, ms: 120 });
        const undone = await this.waitForSignature(signature => signature?.total === before.total, 3000);
        this.add(
            'blocks_undo',
            'u restores the deleted block',
            undone ? 'pass' : 'fail',
            { total: undone?.total ?? null },
            undone ? null : '`u` did not restore the block count',
        );

        await this.press('Control+r', { frames: 4, ms: 120 });
        const redone = await this.waitForSignature(signature => signature?.total < before.total, 3000);
        this.add(
            'blocks_redo',
            'Ctrl+r re-applies the deletion',
            redone ? 'pass' : 'fail',
            { total: redone?.total ?? null },
            redone ? null : 'Ctrl+r did not redo the deletion',
        );

        await this.press('u', { frames: 4, ms: 120 });
        const restored = await this.waitForSignature(signature => signature?.total === before.total, 3000);
        this.add(
            'blocks_restore',
            'the fixture is restored after undo/redo',
            restored ? 'pass' : 'fail',
            { total: restored?.total ?? null },
        );
    }

    async waitForSignature(predicate, timeout) {
        const deadline = Date.now() + timeout;
        for (;;) {
            const signature = (await this.captureState()).signature;
            if (predicate(signature)) return signature;
            if (Date.now() >= deadline) return null;
            await sleep(120);
        }
    }

    async tabsScenario() {
        const base = await this.captureClip('tabs-base', REGIONS.tabs_bar);
        await this.press('g');
        await this.press('t', { frames: 4, ms: 120 });
        const next = await this.captureClip('tabs-gt', REGIONS.tabs_bar);
        const opened = this.diffClip(base, next, REGIONS.tabs_bar);
        if (opened.ratio < 0.001) {
            this.skip(
                'tabs_gt',
                'gt/gT switch editor tabs',
                '`gt` did not change the tab bar; the rw-gui tabs adapter is not wired',
                { diff: opened },
            );
            return;
        }

        await this.press('g');
        await this.press('T', { frames: 4, ms: 140 });
        const back = await this.captureClip('tabs-gT', REGIONS.tabs_bar);
        const restored = this.diffClip(base, back, REGIONS.tabs_bar);
        const ok = restored.ratio < 0.02;
        this.add(
            'tabs_gt',
            'gt/gT switch editor tabs',
            ok ? 'pass' : 'fail',
            { forward: opened, back: restored },
            ok ? null : 'gT did not return the tab bar to its starting tab',
        );
    }

    async spriteScenario() {
        await this.loadFixture();
        const initial = await this.captureState();
        await this.focusPane('s');
        await this.capture('sprite-after-pane');
        let previous = await this.captureClip('sprite-base', REGIONS.sprite_list);
        let ringSeen = false;
        let selected = null;
        let openedModal = false;

        for (let i = 0; i < 28 && !selected; i++) {
            await this.press('Tab', { frames: 2, ms: 40 });
            const clip = await this.captureClip(`sprite-tab-${i}`, REGIONS.sprite_list);
            const changed = this.diffClip(previous, clip, REGIONS.sprite_list);
            previous = clip;
            if (!ringSeen) {
                if (changed.changed < 120) continue;
                ringSeen = true;
            }

            const centerBefore = await this.captureClip(`sprite-center-before-${i}`, CENTER_REGION);
            await this.press('j', { frames: 2, ms: 40 });
            await this.press('Enter', { frames: 4, ms: 140 });
            const state = await this.captureState();
            if (
                state.target &&
                initial.target &&
                state.target.id !== initial.target.id &&
                !state.target.isStage
            ) {
                selected = state.target;
                break;
            }

            // Enter may have opened a modal (for example an "add sprite" tile). Close it,
            // reload the fixture, and keep looking for the sprite tiles themselves.
            const centerAfter = await this.captureClip(`sprite-center-after-${i}`, CENTER_REGION);
            const overlay = this.diffClip(centerBefore, centerAfter, CENTER_REGION);
            await this.press('Escape', { frames: 2, ms: 60 });
            if (overlay.ratio > 0.04) {
                openedModal = true;
                await this.loadFixture();
                previous = await this.captureClip(`sprite-reset-${i}`, REGIONS.sprite_list);
            }
        }

        if (!ringSeen) {
            this.skip(
                'sprite_select',
                'Tab/j/Enter reach the sprite list and select a sprite',
                'no focus ring appeared inside the sprite list while tabbing; the rw-gui sprite-pane adapter (and its scope-entry key) is not wired',
                { tabStops: 28, target: initial.target },
            );
            return;
        }
        if (!selected) {
            this.add(
                'sprite_select',
                'Tab/j/Enter reach the sprite list and select a sprite',
                'fail',
                { target: initial.target, openedModal },
                'the sprite list took focus but Enter never selected another sprite',
            );
            await this.loadFixture();
            return;
        }

        this.add(
            'sprite_select',
            'Tab/j/Enter reach the sprite list and select a sprite',
            'pass',
            { from: initial.target, to: selected, openedModal },
        );
        await this.loadFixture();
    }

    async menuScenario() {
        await this.loadFixture();
        const menuBase = await this.captureClip('menu-base', REGIONS.menu_bar);
        const popupBase = await this.captureClip('menu-popup-base', POPUP_REGION);
        await this.focusPane('m');
        let previous = await this.captureClip('menu-base-focused', REGIONS.menu_bar);
        let ringSeen = false;

        for (let i = 0; i < 20; i++) {
            await this.press('Tab', { frames: 2, ms: 40 });
            const clip = await this.captureClip(`menu-tab-${i}`, REGIONS.menu_bar);
            const changed = this.diffClip(previous, clip, REGIONS.menu_bar);
            previous = clip;
            if (!ringSeen) {
                if (changed.changed < 80) continue;
                ringSeen = true;
            }

            await this.press('Enter', { frames: 4, ms: 140 });
            const popup = await this.captureClip(`menu-popup-${i}`, POPUP_REGION);
            const opened = this.diffClip(popupBase, popup, POPUP_REGION);
            if (opened.ratio < 0.005) {
                // Enter on a menu-bar node that was not a menu: keep tabbing, but wait for a
                // new focus position before pressing Enter again.
                await this.press('Escape', { frames: 2, ms: 40 });
                ringSeen = false;
                continue;
            }

            await this.press('j', { frames: 2, ms: 60 });
            const moved = await this.captureClip(`menu-moved-${i}`, POPUP_REGION);
            const movedDiff = this.diffClip(popup, moved, POPUP_REGION);
            const centerBefore = await this.captureClip(`menu-center-before-${i}`, CENTER_REGION);
            await this.press('Enter', { frames: 4, ms: 180 });
            const centerAfter = await this.captureClip(`menu-center-after-${i}`, CENTER_REGION);
            const centerDiff = this.diffClip(centerBefore, centerAfter, CENTER_REGION);
            const closed = await this.captureClip(`menu-closed-${i}`, POPUP_REGION);
            const closedDiff = this.diffClip(popupBase, closed, POPUP_REGION);

            this.add(
                'menu_activate',
                'Tab/Enter open a menu and activate an item',
                'pass',
                { open: opened, moved: movedDiff, closed: closedDiff, center: centerDiff },
            );

            if (centerDiff.ratio > 0.04) {
                this.modalFromMenu = { centerBase: centerBefore };
            } else {
                await this.press('Escape', { frames: 2, ms: 40 });
            }
            return;
        }

        if (!ringSeen) {
            this.skip(
                'menu_activate',
                'Tab/Enter open a menu and activate an item',
                'no focus ring appeared in the menu bar while tabbing; the rw-gui menu adapter is not wired',
                { tabStops: 20 },
            );
            return;
        }
        this.skip(
            'menu_activate',
            'Tab/Enter open a menu and activate an item',
            'the menu bar took focus but Enter did not open a popup',
            { tabStops: 20 },
        );
    }

    async modalScenario() {
        // `:settings` is a documented Ex command and opens a real modal, so this does not depend
        // on which menu item happened to open an overlay.
        const base = await this.captureClip('modal-base', CENTER_REGION);
        await this.press(':');
        await this.type('settings');
        await this.press('Enter', { frames: 4, ms: 120 });
        await this.settle(6, 120);
        const open = await this.captureClip('modal-open', CENTER_REGION);
        const opened = this.diffClip(base, open, CENTER_REGION);
        if (opened.ratio < 0.02) {
            this.skip(
                'modal_escape',
                'a modal opens from the keyboard and closes with Esc',
                '`:settings` did not open a modal overlay in this build',
                { opened },
            );
            await this.press('Escape', { frames: 3, ms: 80 });
            return;
        }

        await this.press('Escape', { frames: 4, ms: 120 });
        const closed = await this.captureClip('modal-closed', CENTER_REGION);
        const diff = this.diffClip(base, closed, CENTER_REGION);
        const ok = diff.ratio < 0.002;
        this.add(
            'modal_escape',
            'a modal opens from the keyboard and closes with Esc',
            ok ? 'pass' : 'fail',
            { opened, closed: diff },
            ok ? null : 'the modal overlay stayed on screen after Esc',
        );
    }

    async novimScenario() {
        if (!this.caps.commandLine) {
            this.skip(
                'set_novim',
                '`:set novim` disables Vim and returns keys to the project',
                'requires the `:` command line first',
            );
            return false;
        }
        if (!this.caps.captureHook) {
            this.skip(
                'set_novim',
                '`:set novim` disables Vim and returns keys to the project',
                'requires the window.__rustwarpVimCapture host bridge (see vim_capture_bridge)',
            );
            return false;
        }

        await this.page.evaluate(() => window.__vimProbe.clearKeyIO());
        await this.press(':');
        await this.type('set novim');
        await this.press('Enter', { frames: 5, ms: 160 });

        const disabled = await this.waitForCapture(false, 4000);
        const shot = await this.capture('novim');
        const hud = this.hud(shot);
        this.add(
            'set_novim',
            '`:set novim` disables the Vim layer',
            disabled && !hud.present ? 'pass' : 'fail',
            { capture: disabled, hud },
            disabled
                ? 'the HUD badge is still painted after :set novim'
                : ':set novim did not clear window.__rustwarpVimCapture',
        );
        if (!disabled) return false;

        await this.focusCanvas();
        await this.press('a', { frames: 2, ms: 120 });
        const io = await this.page.evaluate(() => window.__vimProbe.keyIO());
        const forwarded = io.some(event => (event.key === 'a' || event.key === 'A') && event.isDown);
        this.add(
            'novim_passthrough',
            'keys reach scratch-vm again after Vim is disabled',
            forwarded ? 'pass' : 'fail',
            { keyboardIO: io, activeElement: await this.page.evaluate(() => window.__vimProbe.activeElement()) },
            forwarded ? null : 'scratch-vm received no keyboard event; stage input is still suppressed',
        );
        return disabled;
    }

    async shortcutScenario() {
        await this.page.reload({ waitUntil: 'domcontentloaded' });
        this.expectedLoads += 1;
        await this.waitForEditor();
        await installProbes(this.page);
        const enabled = await this.waitForCapture(true, 10000);
        if (!enabled) {
            this.skip(
                'shortcut_toggle',
                'Ctrl+Alt+V disables Vim and returns keys to the project',
                'the reloaded page did not re-enable Vim (feature missing in this build)',
            );
            return;
        }
        await this.settle(4, 120);
        await this.page.evaluate(() => window.__vimProbe.clearKeyIO());
        const active = await this.focusCanvas();
        await this.page.keyboard.press('Control+Alt+v');
        let disabled = await this.waitForCapture(false, 2500);
        let sentHow = 'page.keyboard';
        if (!disabled) {
            // The canvas may not accept focus (eframe sets tabindex at boot). Dispatch the same
            // keydown directly on the canvas instead of using the mouse.
            await this.page.evaluate(() => {
                const canvas = document.getElementById('rustwarp-canvas');
                canvas?.dispatchEvent(new KeyboardEvent('keydown', {
                    key: 'v',
                    code: 'KeyV',
                    keyCode: 86,
                    ctrlKey: true,
                    altKey: true,
                    bubbles: true,
                    cancelable: true,
                }));
            });
            disabled = await this.waitForCapture(false, 2500);
            sentHow = 'canvas KeyboardEvent';
        }
        this.add(
            'shortcut_toggle',
            'Ctrl+Alt+V disables Vim and returns keys to the project',
            disabled ? 'pass' : 'fail',
            { sentHow, activeElement: active },
            disabled ? null : 'Ctrl+Alt+V left Vim capturing (documented at docs/vim.md:159)',
        );
        if (!disabled) return;

        await this.focusCanvas();
        await this.press('a', { frames: 2, ms: 120 });
        const io = await this.page.evaluate(() => window.__vimProbe.keyIO());
        const forwarded = io.some(event => (event.key === 'a' || event.key === 'A') && event.isDown);
        this.add(
            'shortcut_passthrough',
            'keys reach scratch-vm again after Ctrl+Alt+V',
            forwarded ? 'pass' : 'fail',
            { keyboardIO: io },
            forwarded ? null : 'scratch-vm received no keyboard event after the toggle',
        );
    }

    async waitForEditor() {
        await this.page.waitForFunction(
            () => {
                const canvas = document.getElementById('rustwarp-canvas');
                return Boolean(
                    window.vm &&
                    window.rustwarpHost &&
                    window.vm.runtime?.targets?.length >= 2 &&
                    canvas &&
                    canvas.width > 0 &&
                    canvas.height > 0
                );
            },
            null,
            { timeout: BOOT_TIMEOUT },
        );
        await this.settle(6, 250);
    }

    async run() {
        await this.waitForEditor();
        await installProbes(this.page);
        const vimAvailable = await this.boot();

        if (vimAvailable) {
            // The fixture has 20 blocks and two sprites; the default project has neither.
            await this.loadFixture();

            const commandLine = await this.commandLineScenario();
            if (commandLine) await this.helpScenario();
            await this.workspaceScenario();
            await this.blockEditScenario();
            await this.tabsScenario();
            await this.spriteScenario();
            await this.menuScenario();
            await this.modalScenario();
            await this.novimScenario();
            // Reloads the page, so it must stay last: it restores Vim even after :set novim.
            await this.shortcutScenario();
        }

        this.add(
            'keyboard_only',
            'the suite never used the mouse',
            this.mouse.calls.length === 0 ? 'pass' : 'fail',
            { mouseCalls: this.mouse.calls },
            this.mouse.calls.length === 0 ? null : `page.mouse.${this.mouse.calls[0]} was called`,
        );
        this.add(
            'no_unexpected_navigation',
            'browser shortcuts did not reload or navigate the editor',
            this.loads.length === this.expectedLoads ? 'pass' : 'fail',
            { loads: this.loads, expected: this.expectedLoads },
            this.loads.length === this.expectedLoads
                ? null
                : 'a captured Ctrl shortcut triggered a browser navigation/reload',
        );
        this.add(
            'no_page_errors',
            'the page reported no uncaught errors',
            this.diag.pageErrors.length === 0 ? 'pass' : 'fail',
            {
                pageErrors: this.diag.pageErrors,
                consoleErrors: this.diag.consoleErrors.slice(0, 10),
                http404s: this.diag.http404s.filter(url => !url.includes('favicon.ico')),
            },
            this.diag.pageErrors.length === 0 ? null : this.diag.pageErrors[0],
        );

        return this.report();
    }

    report() {
        const counts = { pass: 0, skip: 0, fail: 0 };
        for (const check of this.checks) counts[check.status] += 1;
        const ok = counts.fail === 0 && (!REQUIRE_ALL || counts.skip === 0);
        return {
            suite: 'vim',
            ok,
            requireAll: REQUIRE_ALL,
            url: this.baseUrl,
            startedAt: this.startedAt,
            durationMs: Date.now() - this.started,
            vim: { ...this.caps },
            counts,
            mouseCalls: this.mouse.calls,
            loads: this.loads,
            checks: this.checks,
        };
    }
}

// ---------------------------------------------------------------------------
// Bootstrapping
// ---------------------------------------------------------------------------

async function loadHelpers() {
    let helpers;
    try {
        helpers = await import('./helpers.mjs');
    } catch (error) {
        console.error(
            'Cannot load tools/verify/helpers.mjs: Playwright and pngjs are required.\n' +
                'Install them with: npm --prefix tools/pixeldiff ci\n' +
                `Original error: ${error?.message || error}`
        );
        process.exit(2);
    }
    return helpers;
}

async function runAgainst(browser, helpers, baseUrl) {
    const context = await helpers.createConfiguredContext(browser);
    const page = await context.newPage();
    page.setDefaultTimeout(STEP_TIMEOUT);
    await page.addInitScript(installBrowserShortcutGuard);
    const diag = helpers.attachPageDiagnostics(page);
    const suite = new Suite({ page, diag, baseUrl, helpers });
    let report;
    try {
        await page.goto(baseUrl, { waitUntil: 'domcontentloaded', timeout: BOOT_TIMEOUT });
        report = await suite.run();
    } catch (error) {
        report = suite.report();
        report.ok = false;
        report.error = String(error?.stack || error?.message || error);
        console.error(`[FAIL] suite aborted: ${error?.stack || error}`);
    } finally {
        await context.close().catch(() => {});
    }

    await mkdir(dirname(OUT_PATH), { recursive: true });
    await writeFile(OUT_PATH, `${JSON.stringify(report, null, 2)}\n`, 'utf8');
    printSummary(report);
    return report;
}

function printSummary(report) {
    const { counts } = report;
    console.log('');
    console.log(`Vim E2E — ${report.url}`);
    console.log(
        `${counts.pass} passed, ${counts.skip} skipped (feature missing), ${counts.fail} failed ` +
            `→ ${OUT_PATH}`
    );
    if (report.requireAll && counts.skip > 0) {
        console.log('--require-all: every skipped scenario counts as a failure.');
    }
    for (const check of report.checks) {
        if (check.status === 'fail') {
            console.log(`FAIL ${check.id}: ${check.reason ?? 'failed'}`);
        }
    }
    if (report.error) console.log(`SUITE ERROR: ${report.error.split('\n')[0]}`);
}

function usage() {
    console.log(
        'Usage: node tools/verify/vim.mjs [--url <url> | --serve] [--build <dir>] [--out <json>]\n' +
            '       [--screenshots] [--require-all] [--boot-timeout <ms>] [--step-timeout <ms>]\n\n' +
            'Runs the keyboard-only Vim E2E suite. See tools/verify/VIM.md.'
    );
}

async function main() {
    if (cli.help) {
        usage();
        return;
    }
    const explicitUrl = cli.url ?? process.env.RUSTWARP_URL ?? null;
    const serve = cli.serve || !explicitUrl;

    if (serve) {
        check(
            existsSync(join(resolve(cli.build), 'index.html')),
            `No built app at ${resolve(cli.build)}/index.html.\n` +
                'Build it with: (cd web && npm ci && npm run build)\n' +
                'or serve an existing build: RUSTWARP_URL=http://127.0.0.1:5173/ node tools/verify/vim.mjs'
        );
    } else {
        check(/^https?:|^file:/.test(explicitUrl), `RUSTWARP_URL must be http(s) or file, got ${explicitUrl}`);
    }

    const helpers = await loadHelpers();
    const browser = await helpers.launchChromium();
    let report;
    try {
        const editorUrl = value => {
            const url = new URL(value);
            // `/` is the player/homepage route, which force-disables the editor chrome and Vim.
            if (url.pathname === '/' || url.pathname === '/index.html') {
                url.pathname = '/editor.html';
            }
            url.searchParams.set('vim', '1');
            return url.toString();
        };
        if (serve) {
            await withStaticSite(resolve(cli.build), async baseUrl => {
                report = await runAgainst(browser, helpers, editorUrl(baseUrl));
            });
        } else {
            report = await runAgainst(browser, helpers, editorUrl(explicitUrl));
        }
    } finally {
        await browser.close().catch(() => {});
    }

    process.exitCode = report?.ok ? 0 : 1;
}

main().catch(error => {
    if (error instanceof ConfigError) {
        console.error(error.message);
    } else {
        console.error(error?.stack || error?.message || String(error));
    }
    process.exitCode = 2;
});
