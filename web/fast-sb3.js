// SPDX-License-Identifier: GPL-3.0-only
// Fast .sb3 loader using a zero-copy ZIP Central Directory parser, native Chromium
// DecompressionStream('deflate-raw') with filename deduplication, and MD5 asset caching.
// Falls back to vm.loadProject(data) for SB1/SB2/JSON/Zip64/non-standard inputs.

const EOCD_SIG = 0x06054b50;
const CD_SIG = 0x02014b50;
const LOCAL_SIG = 0x04034b50;
const MD5_FILENAME_RE = /^([0-9a-f]{32})\.[a-z0-9]+$/i;

const textDecoder = new TextDecoder('utf-8');

function findEocd(view, len) {
    const minPos = Math.max(0, len - 22 - 65535);
    for (let pos = len - 22; pos >= minPos; pos--) {
        if (view.getUint32(pos, true) === EOCD_SIG) {
            const commentLen = view.getUint16(pos + 20, true);
            if (pos + 22 + commentLen === len) return pos;
        }
    }
    return -1;
}

function parseZipEntries(bytes) {
    const len = bytes.byteLength;
    if (len < 22) return null;
    const view = new DataView(bytes.buffer, bytes.byteOffset, len);
    const eocd = findEocd(view, len);
    if (eocd < 0) return null;

    const entryCount = view.getUint16(eocd + 10, true);
    const cdSize = view.getUint32(eocd + 12, true);
    const cdOffset = view.getUint32(eocd + 16, true);
    // Reject Zip64 or truncated central directory -> fall back to JSZip.
    if (entryCount === 0xffff || cdSize === 0xffffffff || cdOffset === 0xffffffff) return null;
    if (cdOffset + cdSize > len) return null;

    const entries = new Map();
    let pos = cdOffset;
    for (let i = 0; i < entryCount; i++) {
        if (pos + 46 > len || view.getUint32(pos, true) !== CD_SIG) return null;
        const method = view.getUint16(pos + 10, true);
        const compSize = view.getUint32(pos + 20, true);
        const uncompSize = view.getUint32(pos + 24, true);
        const nameLen = view.getUint16(pos + 28, true);
        const extraLen = view.getUint16(pos + 30, true);
        const commentLen = view.getUint16(pos + 32, true);
        const localOffset = view.getUint32(pos + 42, true);
        if (compSize === 0xffffffff || uncompSize === 0xffffffff || localOffset === 0xffffffff) {
            return null;
        }
        if (method !== 0 && method !== 8) return null;
        const nameStart = pos + 46;
        const name = textDecoder.decode(bytes.subarray(nameStart, nameStart + nameLen));
        entries.set(name, {name, method, compSize, uncompSize, localOffset});
        pos = nameStart + nameLen + extraLen + commentLen;
    }
    return entries;
}

// Limit concurrent native DecompressionStream pipelines so Chromium spreads zlib
// work across worker threads without exhausting stream buffers on 1,000+ entries.
function createLimiter(maxConcurrent) {
    let active = 0;
    const queue = [];
    const next = () => {
        if (active >= maxConcurrent || queue.length === 0) return;
        active++;
        const {fn, resolve, reject} = queue.shift();
        Promise.resolve().then(fn).then(resolve, reject).finally(() => {
            active--;
            next();
        });
    };
    return fn => new Promise((resolve, reject) => {
        queue.push({fn, resolve, reject});
        next();
    });
}

async function inflateRawNative(compressed, expectedSize) {
    const ds = new DecompressionStream('deflate-raw');
    const writer = ds.writable.getWriter();
    // Do not await write before reading; drain reader concurrently to avoid backpressure deadlock.
    const writePromise = writer.write(compressed).then(() => writer.close());
    const reader = ds.readable.getReader();
    const chunks = [];
    let total = 0;
    for (;;) {
        const {done, value} = await reader.read();
        if (done) break;
        chunks.push(value);
        total += value.byteLength;
    }
    await writePromise;
    if (chunks.length === 1) return chunks[0];
    const out = new Uint8Array(total || expectedSize);
    let offset = 0;
    for (const chunk of chunks) {
        out.set(chunk, offset);
        offset += chunk.byteLength;
    }
    return out;
}

function createFastZip(bytes, entries, knownMd5ByBuffer) {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    const limit = createLimiter(24);
    const cache = new Map();
    const fileWrappers = new Map();

    const extractEntry = entry => {
        let promise = cache.get(entry.name);
        if (promise) return promise;
        promise = (async () => {
            const off = entry.localOffset;
            if (off + 30 > bytes.byteLength || view.getUint32(off, true) !== LOCAL_SIG) {
                throw new Error(`Invalid ZIP local header for ${entry.name}`);
            }
            const nameLen = view.getUint16(off + 26, true);
            const extraLen = view.getUint16(off + 28, true);
            const dataStart = off + 30 + nameLen + extraLen;
            const dataEnd = dataStart + entry.compSize;
            if (dataEnd > bytes.byteLength) {
                throw new Error(`Truncated ZIP entry ${entry.name}`);
            }
            const slice = bytes.subarray(dataStart, dataEnd);
            let raw;
            if (entry.method === 0) {
                raw = slice.slice();
            } else {
                raw = await limit(() => inflateRawNative(slice, entry.uncompSize));
            }
            const stem = entry.name.split('/').pop();
            const match = MD5_FILENAME_RE.exec(stem);
            if (match) knownMd5ByBuffer.set(raw, match[1].toLowerCase());
            return raw;
        })();
        cache.set(entry.name, promise);
        return promise;
    };

    const wrap = entry => {
        let wrapped = fileWrappers.get(entry.name);
        if (wrapped) return wrapped;
        wrapped = {
            name: entry.name,
            dir: entry.name.endsWith('/'),
            async(type) {
                return extractEntry(entry).then(u8 => {
                    switch (type) {
                    case 'uint8array':
                        return u8;
                    case 'string':
                    case 'text':
                        return textDecoder.decode(u8);
                    case 'arraybuffer':
                        return u8.buffer.slice(u8.byteOffset, u8.byteOffset + u8.byteLength);
                    default:
                        throw new Error(`Unsupported FastZip output type: ${type}`);
                    }
                });
            },
        };
        fileWrappers.set(entry.name, wrapped);
        return wrapped;
    };

    const files = Object.create(null);
    for (const entry of entries.values()) {
        files[entry.name] = wrap(entry);
    }

    return {
        files,
        file(query) {
            if (query instanceof RegExp) {
                const matched = [];
                for (const entry of entries.values()) {
                    if (query.test(entry.name)) matched.push(wrap(entry));
                }
                return matched;
            }
            const entry = entries.get(query);
            return entry ? wrap(entry) : null;
        },
    };
}

/**
 * Fast-path loader for binary .sb3 archives.
 * Returns `true` if loaded via the fast path, or `false` if the caller should fall back to `vm.loadProject(data)`.
 */
export async function tryFastLoadSb3(vm, data) {
    if (typeof DecompressionStream !== 'function') return false;
    let bytes;
    if (data instanceof ArrayBuffer) {
        bytes = new Uint8Array(data);
    } else if (ArrayBuffer.isView(data)) {
        bytes = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
    } else {
        return false;
    }
    // Check ZIP magic ("PK\x03\x04" or "PK\x05\x06").
    if (bytes.byteLength < 22 || bytes[0] !== 0x50 || bytes[1] !== 0x4b) return false;

    const entries = parseZipEntries(bytes);
    if (!entries) return false;

    let projectEntry = entries.get('project.json');
    if (!projectEntry) {
        for (const entry of entries.values()) {
            if (/^([^/]*\/)?project\.json$/.test(entry.name)) {
                projectEntry = entry;
                break;
            }
        }
    }
    if (!projectEntry) return false;

    const knownMd5ByBuffer = new WeakMap();
    const fastZip = createFastZip(bytes, entries, knownMd5ByBuffer);
    let projectJson;
    try {
        const text = await fastZip.file(projectEntry.name).async('string');
        projectJson = JSON.parse(text);
    } catch {
        return false;
    }

    // Only handle Scratch 3 projects on the fast path; let scratch-vm handle SB1/SB2.
    if (!projectJson || !Array.isArray(projectJson.targets)) return false;
    const semver = projectJson.meta?.semver;
    if (typeof semver !== 'string' || !semver.startsWith('3.')) {
        if (projectJson.projectVersion !== 3) return false;
    }
    projectJson.projectVersion = 3;

    // During fast SB3 deserialization, reuse exact Asset instances for duplicate costumes and
    // skip redundant pure-JS MD5 computation when the zip entry filename is already a 32-hex MD5.
    const storage = vm.runtime.storage;
    const origCreateAsset = storage?.createAsset;
    const assetCache = new Map();
    if (storage && origCreateAsset) {
        storage.createAsset = function fastCreateAsset(assetType, dataFormat, assetData, assetId, generateId) {
            if (generateId && !assetId && assetData instanceof Uint8Array) {
                const knownMd5 = knownMd5ByBuffer.get(assetData);
                if (knownMd5) {
                    const key = `${assetType?.name ?? ''}:${dataFormat}:${knownMd5}`;
                    let cached = assetCache.get(key);
                    if (!cached) {
                        cached = origCreateAsset.call(this, assetType, dataFormat, assetData, knownMd5, false);
                        assetCache.set(key, cached);
                    }
                    return cached;
                }
            }
            return origCreateAsset.call(this, assetType, dataFormat, assetData, assetId, generateId);
        };
    }

    try {
        await vm.deserializeProject(projectJson, fastZip);
        vm.runtime.handleProjectLoaded();
        return true;
    } finally {
        if (storage && origCreateAsset) {
            storage.createAsset = origCreateAsset;
        }
    }
}
