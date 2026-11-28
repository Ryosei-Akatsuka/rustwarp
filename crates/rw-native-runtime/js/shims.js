// Minimal browser-shim globals for running TurboWarp's scratch-vm inside embedded V8.
// Licensed under GPL-3.0-only (RustWarp).
(function installNativeShims(g) {
    'use strict';

    g.globalThis = g;
    g.self = g;
    g.window = g;

    // -------------------------------------------------------------------------
    // performance.now()
    // -------------------------------------------------------------------------
    const timeOrigin = Date.now();
    g.performance = {
        timeOrigin,
        now() {
            return g.__rw_now_ms();
        },
        mark() {},
        measure() {},
        clearMarks() {},
        clearMeasures() {},
    };

    // -------------------------------------------------------------------------
    // console
    // -------------------------------------------------------------------------
    function formatArg(v) {
        if (typeof v === 'string') return v;
        if (v instanceof Error) return v.stack || `${v.name}: ${v.message}`;
        try {
            return JSON.stringify(v);
        } catch {
            return String(v);
        }
    }
    function logAt(level, args) {
        const parts = new Array(args.length);
        for (let i = 0; i < args.length; i++) parts[i] = formatArg(args[i]);
        g.__rw_console(level, parts.join(' '));
    }
    const timersMap = new Map();
    g.console = {
        debug(...args) { logAt(0, args); },
        log(...args) { logAt(1, args); },
        info(...args) { logAt(1, args); },
        warn(...args) { logAt(2, args); },
        error(...args) { logAt(3, args); },
        assert(cond, ...args) {
            if (!cond) logAt(3, ['Assertion failed:', ...args]);
        },
        time(label = 'default') { timersMap.set(label, g.__rw_now_ms()); },
        timeEnd(label = 'default') {
            const start = timersMap.get(label);
            timersMap.delete(label);
            if (start !== undefined) logAt(1, [`${label}: ${(g.__rw_now_ms() - start).toFixed(2)}ms`]);
        },
    };

    // -------------------------------------------------------------------------
    // Timers: setTimeout / setInterval / requestAnimationFrame / queueMicrotask
    // -------------------------------------------------------------------------
    const timerCallbacks = new Map();

    function scheduleTimer(callback, delayMs, args, repeat) {
        if (typeof callback !== 'function') {
            throw new TypeError('Timer callback must be a function');
        }
        const ms = Number.isFinite(Number(delayMs)) ? Math.max(0, Number(delayMs)) : 0;
        const id = g.__rw_set_timer(ms, Boolean(repeat));
        timerCallbacks.set(id, {callback, args, repeat: Boolean(repeat)});
        return id;
    }

    function cancelTimer(id) {
        const num = Number(id);
        if (!Number.isFinite(num)) return;
        timerCallbacks.delete(num);
        g.__rw_clear_timer(num);
    }

    g.__rw_fire_timer = function __rw_fire_timer(id) {
        const entry = timerCallbacks.get(id);
        if (!entry) return;
        if (!entry.repeat) {
            timerCallbacks.delete(id);
        }
        entry.callback.apply(g, entry.args);
    };

    g.setTimeout = function setTimeout(callback, delay = 0, ...args) {
        return scheduleTimer(callback, delay, args, false);
    };
    g.clearTimeout = cancelTimer;
    g.setInterval = function setInterval(callback, delay = 0, ...args) {
        return scheduleTimer(callback, Math.max(1, Number(delay) || 0), args, true);
    };
    g.clearInterval = cancelTimer;
    g.requestAnimationFrame = function requestAnimationFrame(callback) {
        return scheduleTimer(() => callback(g.__rw_now_ms()), 16, [], false);
    };
    g.cancelAnimationFrame = cancelTimer;
    if (typeof g.queueMicrotask !== 'function') {
        g.queueMicrotask = function queueMicrotask(fn) {
            Promise.resolve().then(fn);
        };
    }

    // -------------------------------------------------------------------------
    // TextEncoder / TextDecoder (Rust UTF-8 backed)
    // -------------------------------------------------------------------------
    class TextEncoder {
        get encoding() { return 'utf-8'; }
        encode(input = '') {
            return g.__rw_utf8_encode(String(input));
        }
        encodeInto(source, destination) {
            const encoded = this.encode(source);
            const len = Math.min(encoded.length, destination.length);
            destination.set(encoded.subarray(0, len));
            return {read: source.length, written: len};
        }
    }

    class TextDecoder {
        constructor(label = 'utf-8', options = {}) {
            this.encoding = String(label || 'utf-8').toLowerCase();
            this.fatal = Boolean(options.fatal);
            this.ignoreBOM = Boolean(options.ignoreBOM);
        }
        decode(input) {
            if (input === undefined || input === null) return '';
            let bytes;
            if (input instanceof Uint8Array) {
                bytes = input;
            } else if (ArrayBuffer.isView(input)) {
                bytes = new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
            } else if (input instanceof ArrayBuffer) {
                bytes = new Uint8Array(input);
            } else {
                throw new TypeError('TextDecoder.decode expects an ArrayBuffer or ArrayBufferView');
            }
            return g.__rw_utf8_decode(bytes);
        }
    }
    g.TextEncoder = TextEncoder;
    g.TextDecoder = TextDecoder;

    // -------------------------------------------------------------------------
    // atob / btoa (Rust base64 backed)
    // -------------------------------------------------------------------------
    g.btoa = function btoa(str) {
        return g.__rw_b64_encode(String(str));
    };
    g.atob = function atob(b64) {
        return g.__rw_b64_decode(String(b64));
    };

    // -------------------------------------------------------------------------
    // crypto.getRandomValues / crypto.randomUUID
    // -------------------------------------------------------------------------
    g.crypto = {
        getRandomValues(typedArray) {
            if (!ArrayBuffer.isView(typedArray)) {
                throw new TypeError('Expected an ArrayBufferView');
            }
            const view = new Uint8Array(
                typedArray.buffer,
                typedArray.byteOffset,
                typedArray.byteLength,
            );
            g.__rw_random_bytes(view);
            return typedArray;
        },
        randomUUID() {
            const bytes = new Uint8Array(16);
            g.__rw_random_bytes(bytes);
            bytes[6] = (bytes[6] & 0x0f) | 0x40;
            bytes[8] = (bytes[8] & 0x3f) | 0x80;
            const hex = Array.from(bytes, b => b.toString(16).padStart(2, '0')).join('');
            return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
        },
    };

    // -------------------------------------------------------------------------
    // Event / CustomEvent / EventTarget
    // -------------------------------------------------------------------------
    class Event {
        constructor(type, init = {}) {
            this.type = String(type);
            this.bubbles = Boolean(init.bubbles);
            this.cancelable = Boolean(init.cancelable);
            this.defaultPrevented = false;
            this.target = null;
            this.currentTarget = null;
            this.timeStamp = g.__rw_now_ms();
        }
        preventDefault() { if (this.cancelable) this.defaultPrevented = true; }
        stopPropagation() {}
        stopImmediatePropagation() {}
    }

    class CustomEvent extends Event {
        constructor(type, init = {}) {
            super(type, init);
            this.detail = init.detail !== undefined ? init.detail : null;
        }
    }

    class EventTarget {
        constructor() {
            this._listeners = new Map();
        }
        addEventListener(type, listener) {
            if (typeof listener !== 'function' && !(listener && typeof listener.handleEvent === 'function')) {
                return;
            }
            let set = this._listeners.get(type);
            if (!set) {
                set = new Set();
                this._listeners.set(type, set);
            }
            set.add(listener);
        }
        removeEventListener(type, listener) {
            const set = this._listeners.get(type);
            if (set) set.delete(listener);
        }
        dispatchEvent(event) {
            const set = this._listeners.get(event.type);
            if (!set) return true;
            event.target = this;
            event.currentTarget = this;
            for (const listener of Array.from(set)) {
                if (typeof listener === 'function') listener.call(this, event);
                else listener.handleEvent(event);
            }
            return !event.defaultPrevented;
        }
    }
    g.Event = Event;
    g.CustomEvent = CustomEvent;
    g.EventTarget = EventTarget;

    // -------------------------------------------------------------------------
    // URL / URLSearchParams
    // -------------------------------------------------------------------------
    class URLSearchParams {
        constructor(init = '') {
            this._pairs = [];
            if (typeof init === 'string') {
                const s = init.startsWith('?') ? init.slice(1) : init;
                if (s.length > 0) {
                    for (const part of s.split('&')) {
                        const eq = part.indexOf('=');
                        if (eq === -1) {
                            this._pairs.push([decodeURIComponent(part.replace(/\+/g, ' ')), '']);
                        } else {
                            this._pairs.push([
                                decodeURIComponent(part.slice(0, eq).replace(/\+/g, ' ')),
                                decodeURIComponent(part.slice(eq + 1).replace(/\+/g, ' ')),
                            ]);
                        }
                    }
                }
            } else if (Array.isArray(init)) {
                for (const pair of init) this._pairs.push([String(pair[0]), String(pair[1])]);
            } else if (init && typeof init === 'object') {
                for (const key of Object.keys(init)) this._pairs.push([key, String(init[key])]);
            }
        }
        append(k, v) { this._pairs.push([String(k), String(v)]); }
        delete(k) { this._pairs = this._pairs.filter(([key]) => key !== String(k)); }
        get(k) {
            const found = this._pairs.find(([key]) => key === String(k));
            return found ? found[1] : null;
        }
        getAll(k) { return this._pairs.filter(([key]) => key === String(k)).map(([, v]) => v); }
        has(k) { return this._pairs.some(([key]) => key === String(k)); }
        set(k, v) {
            this.delete(k);
            this._pairs.push([String(k), String(v)]);
        }
        toString() {
            return this._pairs
                .map(([k, v]) => `${encodeURIComponent(k)}=${encodeURIComponent(v)}`)
                .join('&');
        }
        [Symbol.iterator]() { return this._pairs[Symbol.iterator](); }
    }

    const blobUrls = new Map();
    let nextBlobId = 1;
    class URL {
        constructor(input, base) {
            let raw = String(input);
            if (base !== undefined && !/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(raw)) {
                const b = new URL(String(base));
                if (raw.startsWith('/')) {
                    raw = `${b.origin}${raw}`;
                } else {
                    const dir = b.pathname.slice(0, b.pathname.lastIndexOf('/') + 1);
                    raw = `${b.origin}${dir}${raw}`;
                }
            }
            const m = /^([a-zA-Z][a-zA-Z0-9+.-]*:)(?:\/\/([^/?#]*))?([^?#]*)(\?[^#]*)?(#.*)?$/.exec(raw);
            if (!m) throw new TypeError(`Invalid URL: ${input}`);
            this.protocol = m[1].toLowerCase();
            this.host = m[2] || '';
            const colon = this.host.lastIndexOf(':');
            if (colon !== -1) {
                this.hostname = this.host.slice(0, colon);
                this.port = this.host.slice(colon + 1);
            } else {
                this.hostname = this.host;
                this.port = '';
            }
            this.pathname = m[3] || '/';
            this.search = m[4] || '';
            this.hash = m[5] || '';
            this.searchParams = new URLSearchParams(this.search);
            this.origin = this.host ? `${this.protocol}//${this.host}` : 'null';
        }
        get href() {
            const q = this.searchParams.toString();
            const search = q ? `?${q}` : '';
            const authority = this.host ? `//${this.host}` : '';
            return `${this.protocol}${authority}${this.pathname}${search}${this.hash}`;
        }
        toString() { return this.href; }
        static createObjectURL(blob) {
            const url = `blob:rustwarp/${nextBlobId++}`;
            blobUrls.set(url, blob);
            return url;
        }
        static revokeObjectURL(url) { blobUrls.delete(url); }
    }
    g.URL = URL;
    g.URLSearchParams = URLSearchParams;

    // -------------------------------------------------------------------------
    // Minimal DOM / navigator / location stubs
    // -------------------------------------------------------------------------
    g.navigator = {
        userAgent: 'RustWarp-Native/0.1 (V8)',
        language: 'en-US',
        languages: ['en-US', 'en'],
        hardwareConcurrency: 4,
    };
    g.location = {
        href: 'https://rustwarp.local/',
        origin: 'https://rustwarp.local',
        protocol: 'https:',
        host: 'rustwarp.local',
        hostname: 'rustwarp.local',
        port: '',
        pathname: '/',
        search: '',
        hash: '',
    };

    const docEvents = new EventTarget();
    g.document = {
        hidden: false,
        visibilityState: 'visible',
        documentElement: {lang: 'en', dir: 'ltr', style: {}},
        body: {appendChild() {}, removeChild() {}, style: {}},
        addEventListener: docEvents.addEventListener.bind(docEvents),
        removeEventListener: docEvents.removeEventListener.bind(docEvents),
        dispatchEvent: docEvents.dispatchEvent.bind(docEvents),
        createElement(tag) {
            return {
                tagName: String(tag).toUpperCase(),
                style: {},
                width: 480,
                height: 360,
                getContext() { return null; },
                addEventListener() {},
                removeEventListener() {},
                setAttribute() {},
                getBoundingClientRect() { return {left: 0, top: 0, width: 480, height: 360}; },
            };
        },
        createElementNS(_ns, tag) { return this.createElement(tag); },
    };

    const winEvents = new EventTarget();
    g.addEventListener = winEvents.addEventListener.bind(winEvents);
    g.removeEventListener = winEvents.removeEventListener.bind(winEvents);
    g.dispatchEvent = winEvents.dispatchEvent.bind(winEvents);

    // -------------------------------------------------------------------------
    // Headless RenderWebGL stub (Stage 1 — replaced by rw-stage-render in Stage 2)
    // -------------------------------------------------------------------------
    class HeadlessRenderer {
        constructor() {
            this._nextDrawableId = 1;
            this._nextSkinId = 1;
            this._drawables = new Map();
            this._skins = new Map();
            this._listeners = new Map();
            this._nativeSize = [480, 360];
            this.useHighQualityRender = false;
            this.canvas = {width: 480, height: 360};
        }
        on(event, fn) {
            let set = this._listeners.get(event);
            if (!set) { set = new Set(); this._listeners.set(event, set); }
            set.add(fn);
        }
        off(event, fn) { this._listeners.get(event)?.delete(fn); }
        emit(event, ...args) {
            const set = this._listeners.get(event);
            if (!set) return;
            for (const fn of set) fn(...args);
        }
        setLayerGroupOrdering() {}
        setPrivateSkinAccess() {}
        setUseHighQualityRender(enabled) {
            this.useHighQualityRender = Boolean(enabled);
            this.emit('UseHighQualityRenderChanged', this.useHighQualityRender);
        }
        setStageSize(xLeft, xRight, yBottom, yTop) {
            this._nativeSize = [xRight - xLeft, yTop - yBottom];
        }
        getNativeSize() { return this._nativeSize; }
        resize(w, h) { this.canvas.width = w; this.canvas.height = h; }
        draw() {}
        createDrawable(group) {
            const id = this._nextDrawableId++;
            this._drawables.set(id, {
                id,
                group,
                position: [0, 0],
                direction: 90,
                scale: [100, 100],
                visible: true,
                skinId: null,
                effects: {},
            });
            return id;
        }
        destroyDrawable(id) { this._drawables.delete(id); }
        updateDrawableProperties(id, props) {
            const d = this._drawables.get(id);
            if (!d || !props) return;
            if (props.position) d.position = props.position;
            if (props.direction !== undefined) d.direction = props.direction;
            if (props.scale) d.scale = props.scale;
            if (props.visible !== undefined) d.visible = props.visible;
            if (props.skinId !== undefined) d.skinId = props.skinId;
        }
        updateDrawableSkinId(id, skinId) {
            const d = this._drawables.get(id);
            if (d) d.skinId = skinId;
        }
        updateDrawablePosition(id, position) {
            const d = this._drawables.get(id);
            if (d) d.position = position;
        }
        updateDrawableDirectionScale(id, direction, scale) {
            const d = this._drawables.get(id);
            if (d) { d.direction = direction; d.scale = scale; }
        }
        updateDrawableVisible(id, visible) {
            const d = this._drawables.get(id);
            if (d) d.visible = visible;
        }
        updateDrawableEffect(id, effectName, value) {
            const d = this._drawables.get(id);
            if (d) d.effects[effectName] = value;
        }
        updateDrawableOrder() { return 0; }
        setDrawableOrder() { return 0; }
        getDrawableOrder() { return 0; }
        createSVGSkin(_svg, rotationCenter = [0, 0]) {
            const id = this._nextSkinId++;
            this._skins.set(id, {size: [100, 100], rotationCenter});
            return id;
        }
        updateSVGSkin(id, _svg, rotationCenter) {
            const s = this._skins.get(id);
            if (s && rotationCenter) s.rotationCenter = rotationCenter;
        }
        createBitmapSkin(_imageData, _bitmapResolution = 1, rotationCenter = [0, 0]) {
            const id = this._nextSkinId++;
            this._skins.set(id, {size: [100, 100], rotationCenter});
            return id;
        }
        updateBitmapSkin(id, _imageData, _bitmapResolution, rotationCenter) {
            const s = this._skins.get(id);
            if (s && rotationCenter) s.rotationCenter = rotationCenter;
        }
        createTextSkin() {
            const id = this._nextSkinId++;
            this._skins.set(id, {size: [100, 32], rotationCenter: [50, 16]});
            return id;
        }
        updateTextSkin() {}
        createPenSkin() {
            const id = this._nextSkinId++;
            this._skins.set(id, {size: this._nativeSize.slice(), rotationCenter: [this._nativeSize[0] / 2, this._nativeSize[1] / 2]});
            return id;
        }
        destroySkin(id) { this._skins.delete(id); }
        getSkinSize(id) { return this._skins.get(id)?.size ?? [0, 0]; }
        getSkinRotationCenter(id) { return this._skins.get(id)?.rotationCenter ?? [0, 0]; }
        getBounds(id) {
            const d = this._drawables.get(id);
            const [x, y] = d ? d.position : [0, 0];
            return {left: x - 1, right: x + 1, top: y + 1, bottom: y - 1};
        }
        getBoundsForBubble(id) { return this.getBounds(id); }
        getTightBoundingBox(id) { return this.getBounds(id); }
        getFencedPositionOfDrawable(_id, position) {
            const halfW = this._nativeSize[0] / 2;
            const halfH = this._nativeSize[1] / 2;
            return [
                Math.max(-halfW, Math.min(halfW, position[0])),
                Math.max(-halfH, Math.min(halfH, position[1])),
            ];
        }
        isTouchingDrawables() { return false; }
        isTouchingColor() { return false; }
        colorTouchingColor() { return false; }
        pick() { return -1; }
        penClear() {}
        penPoint() {}
        penLine() {}
        penStamp() {}
    }

    // -------------------------------------------------------------------------
    // Headless AudioEngine stub (Stage 1 — replaced by cpal/symphonia in Stage 3)
    // -------------------------------------------------------------------------
    class HeadlessSoundBank {
        constructor() { this._players = new Map(); }
        addSoundPlayer(player) { if (player) this._players.set(player.id, player); }
        getSoundPlayer(id) { return this._players.get(id) || null; }
        playSound() { return Promise.resolve(); }
        stop() {}
        stopAllSounds() {}
        dispose() { this._players.clear(); }
        setEffects() {}
    }

    class HeadlessAudioEngine {
        constructor() {
            this.audioContext = null;
            this.inputNode = null;
        }
        createBank() { return new HeadlessSoundBank(); }
        decodeSoundPlayer(sound) {
            return Promise.resolve({
                id: sound?.soundId ?? sound?.assetId ?? 'stub',
                buffer: {sampleRate: 44100, length: 0, numberOfChannels: 1, getChannelData() { return new Float32Array(0); }},
                play() {},
                stop() {},
                connect() {},
                addListener() {},
                removeListener() {},
                on() {},
                off() {},
                finished() { return Promise.resolve(); },
                copy() { return this; },
            });
        }
        createEffectChain() {
            return {
                set() {},
                clear() {},
                clone() { return this; },
                dispose() {},
            };
        }
        getLoudness() { return -1; }
    }

    class HeadlessBitmapAdapter {
        importBitmap(dataUrl) { return Promise.resolve(dataUrl); }
        convertResolution1To2(data) { return Promise.resolve(data); }
    }

    g.__rw_HeadlessRenderer = HeadlessRenderer;
    g.__rw_HeadlessAudioEngine = HeadlessAudioEngine;
    g.__rw_HeadlessBitmapAdapter = HeadlessBitmapAdapter;
})(globalThis);
