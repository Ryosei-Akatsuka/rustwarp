// SPDX-License-Identifier: GPL-3.0-only
// Run against the CI Web job's web-dist artifact. See docs/perf.md.
import {readFile, readdir, stat} from 'node:fs/promises';
import {createServer} from 'node:http';
import {createRequire} from 'node:module';
import {join, resolve} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {brotliCompressSync, constants} from 'node:zlib';

const [, , artifact, ...requested] = process.argv;
if (!artifact) {
    throw new Error('Usage: node web/tests/startup-perf.mjs <web-dist> [scenario ...]');
}

const scenarios = {
    gzip: {query: '&wasm=gzip'},
    'raw-late': {query: '&wasm=raw-late'},
    raw: {},
    'http-gzip': {gzip: true},
    'compile-early': {query: '&wasm=compile-early'},
    overlap: {query: '&wasm=compile-early&overlap=1'},
    identity: {identity: true},
    turbo: {reference: 'https://turbowarp.org/editor'},
    'gzip-split': {query: '&wasm=gzip&split=1'},
    'raw-split': {query: '&split=1'},
};
const types = {
    html: 'text/html; charset=utf-8',
    js: 'text/javascript; charset=utf-8',
    css: 'text/css; charset=utf-8',
    svg: 'image/svg+xml',
    ttf: 'font/ttf',
    ico: 'image/x-icon',
    png: 'image/png',
    gif: 'image/gif',
    mp3: 'audio/mpeg',
    wav: 'audio/wav',
    wasm: 'application/wasm',
};
const compressible = new Set(['html', 'js', 'css', 'svg', 'ttf', 'wasm']);

// Approximate the Pages wire format and cache headers without adding compression
// CPU time to a navigation. Leave the legacy .wasm.gz as an opaque download.
async function readArtifact(directory, prefix = '/') {
    const files = new Map();
    for (const entry of await readdir(directory, {withFileTypes: true})) {
        const path = join(directory, entry.name);
        const url = prefix + entry.name;
        if (entry.isDirectory()) {
            for (const [child, file] of await readArtifact(path, url + '/')) files.set(child, file);
        } else if (entry.isFile() && !entry.name.startsWith('_')) {
            const bytes = await readFile(path);
            const extension = entry.name.split('.').at(-1);
            const br = compressible.has(extension)
                ? brotliCompressSync(bytes, {params: {[constants.BROTLI_PARAM_QUALITY]: 5}})
                : null;
            const immutable = /\.[a-f0-9]{8,}\.|^\/[a-f0-9]{16,}\.|^\/static\/fonts\//.test(url);
            files.set(url, {
                bytes, br,
                type: types[extension] || 'application/octet-stream',
                cache: immutable ? 'public, max-age=31536000, immutable' : 'no-cache',
                etag: `"${(await stat(path)).size.toString(16)}-${entry.name}"`,
            });
        }
    }
    return files;
}

async function serve(files, scenario) {
    const server = createServer((request, response) => {
        const pathname = new URL(request.url, 'http://localhost').pathname;
        const file = files.get(pathname) || files.get(pathname + '.html') ||
            (pathname === '/' && files.get('/index.html'));
        if (!file) {
            response.writeHead(404).end();
            return;
        }
        const wasm = file.type === 'application/wasm';
        const gzip = wasm && scenario.gzip && /\bgzip\b/.test(request.headers['accept-encoding'] || '') &&
            [...files].find(([url]) => url.endsWith('.wasm.gz'))?.[1];
        const br = !gzip && file.br && !(scenario.identity && wasm) &&
            /\bbr\b/.test(request.headers['accept-encoding'] || '');
        const body = gzip ? gzip.bytes : br ? file.br : file.bytes;
        const headers = {
            'Content-Type': file.type,
            'Cache-Control': file.cache,
            'Document-Isolation-Policy': 'isolate-and-credentialless',
            'X-Content-Type-Options': 'nosniff',
            'ETag': file.etag,
        };
        if (file.br) headers.Vary = 'Accept-Encoding';
        if (br) headers['Content-Encoding'] = 'br';
        if (gzip) headers['Content-Encoding'] = 'gzip';
        if (request.headers['if-none-match'] === file.etag) {
            response.writeHead(304, headers).end();
        } else {
            response.writeHead(200, {...headers, 'Content-Length': body.length});
            response.end(request.method === 'HEAD' ? undefined : body);
        }
    });
    await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
    return server;
}

async function visit(page, url, warm, reference) {
    const options = {waitUntil: 'domcontentloaded', timeout: 60_000};
    if (warm) await page.reload(options);
    else await page.goto(url, options);
    await page.waitForFunction(isReference => {
        if (isReference) {
            return Boolean(document.querySelector('canvas')?.offsetWidth &&
                !document.querySelector('[class*="loader_background"]'));
        }
        const ui = document.getElementById('rustwarp-canvas');
        const stage = document.getElementById('stage-canvas');
        return Boolean(ui?.width > 0 && ui.height > 0 && window.rustwarpHost &&
            window.vm?.runtime?.targets?.length >= 1 &&
            stage?.width > 0 && stage.height > 0 && stage.offsetWidth > 0);
    }, reference, {timeout: 60_000});
    const ready = await page.evaluate(() => new Promise(resolve => {
        requestAnimationFrame(() => requestAnimationFrame(() => resolve(performance.now())));
    }));
    if (!reference) {
        await page.waitForFunction(() => performance.getEntriesByName('rustwarp:paint-font-preload').length, null, {timeout: 60_000});
    }
    return page.evaluate(externalReady => ({
        ready: externalReady,
        dcl: performance.getEntriesByType('navigation')[0].domContentLoadedEventEnd,
        phases: Object.fromEntries(performance.getEntriesByType('measure')
            .filter(entry => entry.name.startsWith('rustwarp:'))
            .map(entry => [entry.name.slice('rustwarp:'.length), entry.duration])),
        wasm: performance.getEntriesByType('resource')
            .filter(entry => /\.wasm(?:\.gz)?$/.test(entry.name))
            .map(({name, startTime, responseEnd, transferSize, encodedBodySize, decodedBodySize, workerStart}) => ({
                name, startTime, responseEnd, transferSize, encodedBodySize, decodedBodySize, workerStart,
            })),
    }), ready);
}

function median(values) {
    const sorted = values.toSorted((a, b) => a - b);
    const middle = Math.floor(sorted.length / 2);
    return sorted.length % 2 === 1 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

function summarize(visits) {
    const phases = new Set(visits.flatMap(visit => Object.keys(visit.phases)));
    return {
        ready: median(visits.map(visit => visit.ready)),
        dcl: median(visits.map(visit => visit.dcl)),
        phases: Object.fromEntries([...phases].map(phase => [
            phase, median(visits.map(visit => visit.phases[phase]).filter(Number.isFinite)),
        ])),
    };
}

const require = createRequire(new URL('../../tools/pixeldiff/package.json', import.meta.url));
const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const files = await readArtifact(resolve(artifact));
const browser = await chromium.launch({
    channel: 'chromium',
    executablePath: process.env.CHROMIUM_PATH,
    headless: true,
    args: ['--enable-unsafe-swiftshader', '--enable-unsafe-webgpu'],
});
try {
    const result = {chromium: browser.version(), scenarios: {}};
    for (const name of requested.length ? requested : Object.keys(scenarios)) {
        const scenario = scenarios[name];
        if (!scenario) throw new Error(`Unknown scenario: ${name}`);
        const server = scenario.reference ? null : await serve(files, scenario);
        const url = scenario.reference || `http://localhost:${server.address().port}/editor?perf=1${scenario.query || ''}`;
        const cold = [];
        const warm = [];
        try {
            for (let i = 0; i < 5; i++) {
                const context = await browser.newContext({
                    viewport: {width: 1280, height: 720}, deviceScaleFactor: 1, locale: 'en-US',
                });
                try {
                    const page = await context.newPage();
                    page.on('pageerror', error => console.error(error));
                    const reference = Boolean(scenario.reference);
                    cold.push(await visit(page, url, false, reference));
                    await delay(800);
                    warm.push(await visit(page, url, true, reference));
                } finally {
                    await context.close();
                }
            }
            result.scenarios[name] = {cold: summarize(cold), warm: summarize(warm), samples: {cold, warm}};
            console.error(`${name}: ${result.scenarios[name].cold.ready.toFixed(1)} ms cold, ${result.scenarios[name].warm.ready.toFixed(1)} ms warm`);
        } finally {
            server?.close();
        }
    }
    console.log(JSON.stringify(result, null, 2));
} finally {
    await browser.close();
}
