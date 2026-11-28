// SPDX-License-Identifier: GPL-3.0-only
// RustWarp Service Worker:
// - Cache-First for content-hashed immutable bundles and legacy .wasm.gz assets
// - Browser HTTP cache for .wasm so it can retain compiled code alongside the response
// - Network-First (with cache fallback) for the HTML app shell at every router route
// - Shared MD5 asset Cache Storage (`rustwarp-md5-assets-v1`) for assets.scratch.mit.edu
//
// URLs are matched against `location.pathname`, so the content-hashed bundles
// resolve identically whether the document came from `/`, `/10128407/editor`
// or `/10128407/embed` (`output.publicPath: '/'` in webpack.config.cjs).

const CACHE_VERSION = 'v2';
const STATIC_CACHE = `rustwarp-static-${CACHE_VERSION}`;
const SHELL_CACHE = `rustwarp-shell-${CACHE_VERSION}`;
const MD5_ASSET_CACHE = 'rustwarp-md5-assets-v1';
const KEEP_CACHES = new Set([STATIC_CACHE, SHELL_CACHE, MD5_ASSET_CACHE]);

const HASHED_ASSET_RE = /\/(?:(?:main|early-preload|external-assets|rw_app_bg)\.[0-9a-f]{8,}\.(?:js|css|wasm\.gz|wasm)|[0-9a-f]{16,}\.(?:wasm|png|svg|gif|mp3|wav|woff2?))$/i;
// `SHELL_PATH_RE` also covers the router's page-type routes. Cloudflare Pages
// answers `/10128407/editor` with `index.html`, so every route is the same app
// shell and must be cached network-first under its own URL.
const SHELL_PATH_RE = /^\/(?:|index\.html|addons(?:\.html)?|embed(?:\.html)?|editor(?:\.html)?|fullscreen(?:\.html)?|player(?:\.html)?|favicon\.ico|og-card\.png|\d+(?:\/(?:embed|editor|fullscreen|player))?)\/?$/i;
const SCRATCH_MD5_ASSET_RE = /^https:\/\/assets\.scratch\.mit\.edu\/internalapi\/asset\/[0-9a-f]{32}\.[a-z0-9]+\/get\/$/i;

self.addEventListener('install', event => {
    event.waitUntil(self.skipWaiting());
});

self.addEventListener('activate', event => {
    event.waitUntil(
        caches.keys()
            .then(names => Promise.all(
                names.filter(name => !KEEP_CACHES.has(name)).map(name => caches.delete(name)),
            ))
            .then(() => self.clients.claim()),
    );
});

async function cacheFirst(request, cacheName) {
    const cache = await caches.open(cacheName);
    const cached = await cache.match(request);
    if (cached) return cached;
    const response = await fetch(request);
    if (response && response.ok && (response.type === 'basic' || response.type === 'cors')) {
        cache.put(request, response.clone()).catch(() => {});
    }
    return response;
}

async function networkFirst(request, cacheName) {
    const cache = await caches.open(cacheName);
    try {
        const response = await fetch(request);
        if (response && response.ok && response.type === 'basic') {
            cache.put(request, response.clone()).catch(() => {});
        }
        return response;
    } catch (error) {
        const cached = await cache.match(request);
        if (cached) return cached;
        throw error;
    }
}

self.addEventListener('fetch', event => {
    const {request} = event;
    if (request.method !== 'GET') return;

    const url = new URL(request.url);

    // Cache immutable Scratch MD5 assets shared with early-preload.js & scratch-storage.
    if (SCRATCH_MD5_ASSET_RE.test(url.href)) {
        event.respondWith(cacheFirst(request, MD5_ASSET_CACHE));
        return;
    }

    if (url.origin !== self.location.origin) return;

    if (url.pathname === '/sw.js' || url.pathname.endsWith('.wasm')) return;

    if (HASHED_ASSET_RE.test(url.pathname)) {
        event.respondWith(cacheFirst(request, STATIC_CACHE));
        return;
    }

    if (request.mode === 'navigate' || SHELL_PATH_RE.test(url.pathname)) {
        event.respondWith(networkFirst(request, SHELL_CACHE));
    }
});
