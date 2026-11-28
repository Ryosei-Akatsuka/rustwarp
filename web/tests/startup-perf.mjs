// SPDX-License-Identifier: GPL-3.0-only
// Run against the CI Web job's web-dist artifact. See docs/perf.md.
import {mkdtemp, readFile, readdir, rm} from 'node:fs/promises';
import {createServer} from 'node:http';
import {createRequire} from 'node:module';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {brotliCompressSync, constants} from 'node:zlib';

const [, , artifact, ...requested] = process.argv;
if (!artifact) {
    throw new Error('Usage: node web/tests/startup-perf.mjs <web-dist> [scenario ...]');
}

const scenarios = {
    gzip: {query: '&wasm=gzip'},
    optimized: {},
    'raw-late': {query: '&wasm=raw-late'},
    'raw-late-overlap': {query: '&wasm=raw-late&overlap=1'},
    raw: {query: '&wasm=raw-early'},
    'raw-overlap': {query: '&wasm=raw-early&overlap=1'},
    'http-gzip': {gzip: true, query: '&wasm=raw-late'},
    'compile-early': {query: '&wasm=compile-early'},
    overlap: {query: '&wasm=compile-early&overlap=1'},
    'gzip-overlap': {query: '&wasm=gzip&overlap=1'},
    identity: {identity: true, query: '&wasm=raw-late'},
    turbo: {reference: 'https://turbowarp.org/editor'},
    'gzip-split': {query: '&wasm=gzip&split=1'},
    'raw-split': {query: '&wasm=raw-late&split=1'},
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
                ? brotliCompressSync(bytes, {params: {[constants.BROTLI_PARAM_QUALITY]: 3}})
                : null;
            const immutable = /\.[a-f0-9]{8,}\.|^\/[a-f0-9]{16,}\.|^\/static\/fonts\//.test(url);
            files.set(url, {
                bytes, br,
                type: types[extension] || 'application/octet-stream',
                cache: immutable ? 'public, max-age=31536000, immutable' : 'no-cache',
                etag: `"${bytes.length.toString(16)}-${entry.name}"`,
            });
        }
    }
    return files;
}

async function serve(files, scenario) {
    const wasmGzip = [...files].find(([url]) => url.endsWith('.wasm.gz'))?.[1];
    const server = createServer((request, response) => {
        const pathname = new URL(request.url, 'http://localhost').pathname;
        const file = files.get(pathname) || files.get(pathname + '.html') ||
            (pathname === '/' && files.get('/index.html'));
        if (!file) {
            response.writeHead(404).end();
            return;
        }
        const wasm = file.type === 'application/wasm';
        const gzip = wasm && scenario.gzip && /\bgzip\b/.test(request.headers['accept-encoding'] || '') && wasmGzip;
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

async function traceWasm(cdp) {
    await cdp.send('Tracing.start', {
        traceConfig: {includedCategories: ['disabled-by-default-devtools.timeline']},
        transferMode: 'ReturnAsStream',
    });
    return async () => {
        const complete = new Promise(resolve => cdp.once('Tracing.tracingComplete', resolve));
        await cdp.send('Tracing.end');
        const {stream} = await complete;
        const chunks = [];
        try {
            let read;
            do {
                read = await cdp.send('IO.read', {handle: stream});
                chunks.push(read.data);
            } while (!read.eof);
        } finally {
            await cdp.send('IO.close', {handle: stream});
        }
        const counts = {};
        for (const {name} of JSON.parse(chunks.join('')).traceEvents) {
            if (name.startsWith('v8.wasm.') && !name.startsWith('v8.wasm.compileConsume')) {
                counts[name] = (counts[name] || 0) + 1;
            }
        }
        return counts;
    };
}

async function diagnose(context, page) {
    const cdp = await context.newCDPSession(page);
    const wasm = new Map();
    await cdp.send('Network.enable');
    cdp.on('Network.responseReceived', ({requestId, response}) => {
        if (/\.wasm(?:\.gz)?$/.test(response.url)) {
            const {url, fromDiskCache, fromServiceWorker} = response;
            wasm.set(requestId, {url, fromDiskCache, fromServiceWorker});
        }
    });
    cdp.on('Network.loadingFinished', ({requestId, encodedDataLength}) => {
        const response = wasm.get(requestId);
        if (response) response.encodedDataLength = encodedDataLength;
    });
    return async () => {
        wasm.clear();
        const finishTrace = process.env.RUSTWARP_PERF_TRACE === '1' ? await traceWasm(cdp) : null;
        return async sample => Object.assign(sample, {
            responses: [...wasm.values()],
            ...(finishTrace && {trace: await finishTrace()}),
        });
    };
}

async function probeModuleStorage(page) {
    return page.evaluate(async () => {
        const module = await WebAssembly.compile(Uint8Array.of(0, 97, 115, 109, 1, 0, 0, 0));
        const clone = structuredClone(module) instanceof WebAssembly.Module;
        const indexedDBResult = await new Promise((resolve, reject) => {
            const request = indexedDB.open('rustwarp-wasm-perf-probe', 1);
            request.onupgradeneeded = () => request.result.createObjectStore('modules');
            request.onerror = () => reject(request.error);
            request.onsuccess = () => {
                const db = request.result;
                const transaction = db.transaction('modules', 'readwrite');
                let failure;
                try {
                    transaction.objectStore('modules').put(module, 'probe');
                } catch (error) {
                    failure = `${error.name}: ${error.message}`;
                }
                transaction.oncomplete = transaction.onabort = () => {
                    db.close();
                    resolve(failure || transaction.error?.name || 'stored');
                };
            };
        });
        return {clone, indexedDB: indexedDBResult};
    });
}

const require = createRequire(new URL('../../tools/pixeldiff/package.json', import.meta.url));
const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const files = await readArtifact(resolve(artifact));
const launchOptions = {
    channel: 'chromium',
    executablePath: process.env.CHROMIUM_PATH,
    headless: true,
    args: ['--enable-unsafe-swiftshader', '--enable-unsafe-webgpu'],
};
const contextOptions = {
    viewport: {width: 1280, height: 720}, deviceScaleFactor: 1, locale: 'en-US',
};
const persistent = process.env.RUSTWARP_PERF_PERSISTENT === '1';
const browser = persistent ? null : await chromium.launch(launchOptions);
const activeScenarios = [];
try {
    const result = {chromium: browser?.version(), persistent, scenarios: {}};
    for (const name of requested.length ? requested : ['gzip', 'optimized', 'turbo']) {
        const scenario = scenarios[name];
        if (!scenario) throw new Error(`Unknown scenario: ${name}`);
        const server = scenario.reference ? null : await serve(files, scenario);
        const url = scenario.reference || `http://localhost:${server.address().port}/editor?perf=1${scenario.query || ''}`;
        activeScenarios.push({name, server, url, reference: Boolean(scenario.reference), cold: [], warm: []});
    }
    for (let i = 0; i < 5; i++) {
        for (let offset = 0; offset < activeScenarios.length; offset++) {
            // Rotate the starting scenario so a cold browser process does not always
            // affect the same mode.
            const {name, url, reference, cold, warm} = activeScenarios[(i + offset) % activeScenarios.length];
            const directory = persistent && await mkdtemp(join(tmpdir(), 'rustwarp-startup-profile-'));
            let context;
            try {
                context = directory
                    ? await chromium.launchPersistentContext(directory, {...launchOptions, ...contextOptions})
                    : await browser.newContext(contextOptions);
                const page = context.pages()[0] || await context.newPage();
                result.chromium ??= context.browser()?.version() ||
                    await page.evaluate(() => navigator.userAgent.match(/Chrome\/([\d.]+)/)?.[1]);
                page.on('pageerror', error => console.error(error));
                const startDiagnostics = await diagnose(context, page);
                const coldDiagnostics = await startDiagnostics();
                const coldSample = await visit(page, url, false, reference);
                await delay(800);
                cold.push(await coldDiagnostics(coldSample));
                if (!reference && !result.moduleStorage) result.moduleStorage = await probeModuleStorage(page);
                const warmDiagnostics = await startDiagnostics();
                warm.push(await warmDiagnostics(await visit(page, url, true, reference)));
                console.error(`${name} ${i + 1}/5: ${cold.at(-1).ready.toFixed(1)} ms cold, ${warm.at(-1).ready.toFixed(1)} ms warm`);
            } finally {
                await context?.close();
                if (directory) await rm(directory, {recursive: true, force: true});
            }
        }
    }
    for (const {name, cold, warm} of activeScenarios) {
        result.scenarios[name] = {cold: summarize(cold), warm: summarize(warm), samples: {cold, warm}};
    }
    console.log(JSON.stringify(result, null, 2));
} finally {
    for (const {server} of activeScenarios) server?.close();
    await browser?.close();
}
