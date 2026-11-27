// SPDX-License-Identifier: GPL-3.0-only
// Fast SVGSkin hydration + background pre-hydration + Blob/data-URI loading for scratch-render.
// Eliminates blank pen.stamp / sequential SVG frame misses and unresolved Promise leaks while
// preserving TurboWarp SVG normalization for complex vector art and custom fonts.

import {loadSvgString, serializeSvgToString} from '@turbowarp/scratch-svg-renderer';

const SVG_OPEN_RE = /<svg\b[^>]*>/i;
const VIEWBOX_RE = /\bviewBox\s*=\s*["']\s*([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)[,\s]+([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)[,\s]+([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)[,\s]+([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)\s*["']/i;
const IMAGE_TAG_RE = /<image\b[^>]*>/gi;
const DATA_HREF_RE = /\b(?:xlink:)?href\s*=\s*["'](data:image\/(?:png|jpeg|jpg|webp|gif);base64,[^"']+)["']/i;
const COMPLEX_SVG_RE = /<(?:text|tspan|textPath|use|style|script|foreignObject|path|rect|circle|ellipse|polygon|polyline|line|filter|clipPath|mask|pattern)\b/i;
const TRANSFORM_RE = /\btransform\s*=/i;
const ATTR_NUM = (tag, name) => {
    const m = new RegExp(`\\b${name}\\s*=\\s*["']\\s*([+-]?(?:\\d+\\.?\\d*|\\.\\d+)(?:[eE][+-]?\\d+)?)(?:px)?\\s*["']`, 'i').exec(tag);
    return m ? Number(m[1]) : null;
};

function fastParseViewBox(svgData) {
    if (typeof svgData !== 'string') return null;
    const head = svgData.length > 4096 ? svgData.slice(0, 4096) : svgData;
    const tagMatch = SVG_OPEN_RE.exec(head);
    if (!tagMatch) return null;
    const vbMatch = VIEWBOX_RE.exec(tagMatch[0]);
    if (!vbMatch) return null;
    const x = Number(vbMatch[1]);
    const y = Number(vbMatch[2]);
    const width = Number(vbMatch[3]);
    const height = Number(vbMatch[4]);
    if (!Number.isFinite(x) || !Number.isFinite(y) ||
        !Number.isFinite(width) || !Number.isFinite(height) ||
        width < 0 || height < 0) {
        return null;
    }
    return {x, y, width, height};
}

// Fast-path detector for SVGs that only wrap a single embedded raster <image xlink:href="data:image/...">
// (e.g. CharFX / video-to-SVG frames). Bypasses synchronous DOMParser + XMLSerializer completely.
function detectSingleImageWrapper(svgData, vb) {
    if (!vb || typeof svgData !== 'string') return null;
    if (COMPLEX_SVG_RE.test(svgData)) return null;
    IMAGE_TAG_RE.lastIndex = 0;
    const first = IMAGE_TAG_RE.exec(svgData);
    if (!first) return null;
    if (IMAGE_TAG_RE.exec(svgData)) return null; // more than one <image>
    const imageTag = first[0];
    const hrefMatch = DATA_HREF_RE.exec(imageTag);
    if (!hrefMatch) return null;

    // Direct raster data-URI decode when there are no transforms and <image> matches the viewBox.
    if (!TRANSFORM_RE.test(svgData)) {
        const ix = ATTR_NUM(imageTag, 'x') ?? 0;
        const iy = ATTR_NUM(imageTag, 'y') ?? 0;
        const iw = ATTR_NUM(imageTag, 'width');
        const ih = ATTR_NUM(imageTag, 'height');
        const xOk = Math.abs(ix - vb.x) < 0.01;
        const yOk = Math.abs(iy - vb.y) < 0.01;
        const wOk = iw === null || Math.abs(iw - vb.width) < 0.01;
        const hOk = ih === null || Math.abs(ih - vb.height) < 0.01;
        if (xOk && yOk && wOk && hOk) {
            return {mode: 'direct-data-uri', dataUri: hrefMatch[1], vb};
        }
    }
    // Otherwise still bypass DOMParser + XMLSerializer by feeding the SVG blob directly.
    return {mode: 'raw-svg-blob', vb};
}

let patchedProto = null;

export function installFastSvgSkin(renderer) {
    const hydrating = new Set();
    const pendingSkins = new Set();
    let attachedVm = null;
    let idleScheduled = false;
    let idleHandle = null;
    let bgQueue = [];
    let bgCursor = 0;
    let bgGen = 0;
    const MAX_IN_FLIGHT = 16;

    const cancelBg = () => {
        bgGen++;
        bgQueue = [];
        bgCursor = 0;
        if (idleHandle !== null) {
            if (typeof cancelIdleCallback === 'function') cancelIdleCallback(idleHandle);
            else clearTimeout(idleHandle);
            idleHandle = null;
        }
        idleScheduled = false;
    };

    const scheduleBgDrain = (urgent = false) => {
        if (idleScheduled) return;
        if (bgCursor >= bgQueue.length && pendingSkins.size === 0) return;
        idleScheduled = true;
        const run = () => {
            idleScheduled = false;
            idleHandle = null;
            drainBgBatch(urgent ? 12 : 6);
        };
        if (urgent) {
            idleHandle = setTimeout(run, 0);
        } else if (typeof requestIdleCallback === 'function') {
            idleHandle = requestIdleCallback(run, {timeout: 40});
        } else {
            idleHandle = setTimeout(run, 8);
        }
    };

    const hydrateSkin = skin => {
        if (!skin || !skin._rwPendingSvg) return false;
        skin._rwHydrate();
        return true;
    };

    const drainBgBatch = batchSize => {
        let started = 0;
        while (started < batchSize && hydrating.size < MAX_IN_FLIGHT && bgCursor < bgQueue.length) {
            const skin = bgQueue[bgCursor++];
            if (skin && skin._rwPendingSvg) {
                hydrateSkin(skin);
                started++;
            }
        }
        if (bgCursor >= bgQueue.length) {
            bgQueue = [];
            bgCursor = 0;
            for (const skin of pendingSkins) {
                if (started >= batchSize || hydrating.size >= MAX_IN_FLIGHT) break;
                if (skin._rwPendingSvg) {
                    hydrateSkin(skin);
                    started++;
                }
            }
        }
        if (bgCursor < bgQueue.length || pendingSkins.size > 0) {
            scheduleBgDrain(false);
        }
    };

    const hydrateNeighbors = skin => {
        if (skin._rwNeighborsQueued) return;
        const meta = skin._rwCostumeMeta;
        if (!meta) return;
        const costumes = meta.target?.sprite?.costumes;
        if (!costumes || costumes.length <= 1) return;
        skin._rwNeighborsQueued = true;
        const len = costumes.length;
        const base = meta.index;
        const toFront = [];
        for (const offset of [1, 2, 3, 4, -1]) {
            const idx = ((base + offset) % len + len) % len;
            const neighborId = costumes[idx]?.skinId;
            if (neighborId == null) continue;
            const neighbor = renderer._allSkins[neighborId];
            if (neighbor && neighbor._rwPendingSvg) {
                toFront.push(neighbor);
            }
        }
        if (toFront.length > 0) {
            // Queue ahead asynchronously instead of running 5 synchronous DOMParses inside getTexture().
            bgQueue = [...toFront, ...bgQueue.slice(bgCursor)];
            bgCursor = 0;
            scheduleBgDrain(true);
        }
    };

    // Discover SVGSkin.prototype cleanly without importing private scratch-render paths.
    if (!patchedProto) {
        const probeId = renderer.createSVGSkin('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"/>', [0, 0]);
        const probeSkin = renderer._allSkins[probeId];
        const proto = probeSkin ? Object.getPrototypeOf(probeSkin) : null;
        renderer.destroySkin(probeId);
        if (!proto || typeof proto.setSVG !== 'function') return;
        patchedProto = proto;

        const origSetSVG = proto.setSVG;
        const origGetTexture = proto.getTexture;
        const origUpdateSilhouette = proto.updateSilhouette;
        const origDispose = proto.dispose;

        const revokeBlob = skin => {
            if (skin._rwBlobUrl) {
                URL.revokeObjectURL(skin._rwBlobUrl);
                skin._rwBlobUrl = null;
            }
        };

        const cancelPendingLoad = skin => {
            skin._rwHydrateGen = (skin._rwHydrateGen || 0) + 1;
            if (skin._svgImage) {
                skin._svgImage.onload = null;
                skin._svgImage.onerror = null;
            }
            revokeBlob(skin);
            if (skin._rwFinishLoad) {
                const finish = skin._rwFinishLoad;
                skin._rwFinishLoad = null;
                finish();
            }
        };

        const hydrateNow = (skin, svgData, rotationCenter) => {
            cancelPendingLoad(skin);
            skin._rwPendingSvg = null;
            skin._renderer?._rwPendingSkins?.delete(skin);
            skin._svgImageLoaded = false;

            const hasCustomFonts = Boolean(
                skin._renderer?.customFonts && Object.keys(skin._renderer.customFonts).length > 0
            );
            const fastVb = !hasCustomFonts ? fastParseViewBox(svgData) : null;
            const wrapper = fastVb ? detectSingleImageWrapper(svgData, fastVb) : null;

            let x;
            let y;
            let width;
            let height;
            let imageSrc;

            if (wrapper && wrapper.mode === 'direct-data-uri') {
                ({x, y, width, height} = wrapper.vb);
                imageSrc = wrapper.dataUri;
            } else if (wrapper && wrapper.mode === 'raw-svg-blob') {
                ({x, y, width, height} = wrapper.vb);
                const blobUrl = URL.createObjectURL(new Blob([svgData], {type: 'image/svg+xml'}));
                skin._rwBlobUrl = blobUrl;
                imageSrc = blobUrl;
            } else {
                const svgTag = loadSvgString(svgData);
                const svgText = serializeSvgToString(svgTag, skin._renderer.customFonts);
                ({x, y, width, height} = svgTag.viewBox.baseVal);
                const blobUrl = URL.createObjectURL(new Blob([svgText], {type: 'image/svg+xml'}));
                skin._rwBlobUrl = blobUrl;
                imageSrc = blobUrl;
            }

            skin._size[0] = width;
            skin._size[1] = height;

            const gen = (skin._rwHydrateGen || 0) + 1;
            skin._rwHydrateGen = gen;

            const tracker = skin._renderer?._rwHydrating;
            let resolved = false;
            let resolveLoad;
            const loadPromise = new Promise(resolve => {
                resolveLoad = resolve;
            });
            const finishLoad = () => {
                if (resolved) return;
                resolved = true;
                tracker?.delete(loadPromise);
                if (skin._rwFinishLoad === finishLoad) skin._rwFinishLoad = null;
                resolveLoad();
                skin._renderer?._rwOnHydrateComplete?.();
            };
            skin._rwFinishLoad = finishLoad;
            skin._rwLoadPromise = loadPromise;
            tracker?.add(loadPromise);

            skin._svgImage.onload = () => {
                if (skin._rwHydrateGen !== gen) {
                    finishLoad();
                    return;
                }
                revokeBlob(skin);
                if (width === 0 || height === 0) {
                    Object.getPrototypeOf(proto).setEmptyImageData.call(skin);
                    finishLoad();
                    return;
                }
                const maxDimension = Math.ceil(Math.max(width, height));
                const rendererMax = skin._renderer.maxTextureDimension;
                let testScale = 2;
                for (; maxDimension * testScale <= rendererMax; testScale *= 2) {
                    skin._maxTextureScale = testScale;
                }
                skin.resetMIPs();
                const rc = typeof rotationCenter === 'undefined' ?
                    skin.calculateRotationCenter() : rotationCenter;
                skin._rotationCenter[0] = rc[0] - x;
                skin._rotationCenter[1] = rc[1] - y;
                skin._svgImageLoaded = true;
                skin.emitWasAltered();
                finishLoad();
            };
            skin._svgImage.onerror = () => {
                if (skin._rwHydrateGen !== gen) {
                    finishLoad();
                    return;
                }
                revokeBlob(skin);
                // If direct/raw fast-path failed on an unusual SVG, fall back to full normalization.
                if (wrapper) {
                    finishLoad();
                    try {
                        origSetSVG.call(skin, svgData, rotationCenter);
                    } catch {
                        // Ignore malformed SVG error after fallback attempt.
                    }
                    return;
                }
                finishLoad();
            };
            skin._svgImage.src = imageSrc;
        };

        proto._rwHydrate = function () {
            const pending = this._rwPendingSvg;
            if (!pending) return;
            try {
                hydrateNow(this, pending.svgData, pending.rotationCenter);
            } catch {
                this._rwPendingSvg = null;
                this._renderer?._rwPendingSkins?.delete(this);
                origSetSVG.call(this, pending.svgData, pending.rotationCenter);
            }
        };

        proto.setSVG = function (svgData, rotationCenter) {
            cancelPendingLoad(this);
            this._rwPendingSvg = null;
            this._rwNeighborsQueued = false;
            this._renderer?._rwPendingSkins?.delete(this);
            this._svgImageLoaded = false;

            const vb = fastParseViewBox(svgData);
            if (vb && !(this._renderer?.customFonts && Object.keys(this._renderer.customFonts).length > 0)) {
                this._size[0] = vb.width;
                this._size[1] = vb.height;
                const rc = typeof rotationCenter === 'undefined' ?
                    [vb.width / 2, vb.height / 2] : rotationCenter;
                this._rotationCenter[0] = rc[0] - vb.x;
                this._rotationCenter[1] = rc[1] - vb.y;
                this._rwPendingSvg = {svgData, rotationCenter};
                this._renderer?._rwPendingSkins?.add(this);
                this._renderer?._rwScheduleBg?.();
                return;
            }
            try {
                hydrateNow(this, svgData, rotationCenter);
            } catch {
                origSetSVG.call(this, svgData, rotationCenter);
            }
        };

        proto.getTexture = function (scale) {
            if (this._rwPendingSvg) this._rwHydrate();
            this._renderer?._rwHydrateNeighbors?.(this);
            return origGetTexture.call(this, scale);
        };

        proto.updateSilhouette = function (scale) {
            if (this._rwPendingSvg) this._rwHydrate();
            return origUpdateSilhouette.call(this, scale);
        };

        proto.dispose = function () {
            cancelPendingLoad(this);
            this._rwPendingSvg = null;
            this._rwCostumeMeta = null;
            this._rwNeighborsQueued = false;
            this._renderer?._rwPendingSkins?.delete(this);
            return origDispose.call(this);
        };
    }

    const indexTargets = vm => {
        if (!vm?.runtime?.targets) return {penSkins: [], priority: [], rest: []};
        const penSkins = [];
        const priority = [];
        const rest = [];
        const seen = new Set();
        const addSkin = (skin, target, index, bucket) => {
            if (!skin) return;
            skin._rwCostumeMeta = {target, index};
            if (!skin._rwPendingSvg || seen.has(skin)) return;
            seen.add(skin);
            bucket.push(skin);
        };

        for (const target of vm.runtime.targets) {
            if (!target.isOriginal) continue;
            const costumes = target.sprite?.costumes || [];
            const blocks = target.blocks?._blocks || {};
            let usesPenStamp = false;
            let usesAnim = false;
            for (const id in blocks) {
                const op = blocks[id]?.opcode;
                if (op === 'pen_stamp') {
                    usesPenStamp = true;
                } else if (op === 'looks_nextcostume' || op === 'looks_switchcostumeto') {
                    usesAnim = true;
                }
            }
            // Always prioritize current costume first.
            const cur = target.currentCostume ?? 0;
            if (costumes[cur]) {
                addSkin(renderer._allSkins[costumes[cur].skinId], target, cur, usesPenStamp ? penSkins : priority);
            }
            const bucket = usesPenStamp ? penSkins : (target.visible || usesAnim) ? priority : rest;
            for (let i = 0; i < costumes.length; i++) {
                if (i === cur) continue;
                addSkin(renderer._allSkins[costumes[i].skinId], target, i, bucket);
            }
        }
        return {penSkins, priority, rest};
    };

    renderer._rwHydrating = hydrating;
    renderer._rwPendingSkins = pendingSkins;
    renderer._rwHydrateNeighbors = hydrateNeighbors;
    renderer._rwScheduleBg = () => scheduleBgDrain(false);
    renderer._rwOnHydrateComplete = () => {
        if (hydrating.size < MAX_IN_FLIGHT && (bgCursor < bgQueue.length || pendingSkins.size > 0)) {
            scheduleBgDrain(false);
        }
    };
    renderer._rwAttachVm = vm => {
        attachedVm = vm;
    };
    renderer._rwResetPrehydrate = () => {
        cancelBg();
        hydrating.clear();
        pendingSkins.clear();
    };
    renderer._rwStartBackgroundPrehydrate = (vm = attachedVm) => {
        cancelBg();
        const {penSkins, priority, rest} = indexTargets(vm);
        bgQueue = [...penSkins, ...priority, ...rest];
        bgCursor = 0;
        if (bgQueue.length > 0 || pendingSkins.size > 0) {
            scheduleBgDrain(false);
        }
    };
    renderer._rwPrioritizeRunSkins = async (vm = attachedVm, maxWaitMs = 250) => {
        const {penSkins, priority, rest} = indexTargets(vm);
        const wave = [];
        // Hydrate all pen_stamp target skins (no 24-skin cap so CharFX / multi-frame stamp
        // animations never stamp blank costumes) plus the first 24 non-pen priority skins.
        for (let i = 0; i < penSkins.length; i++) {
            const skin = penSkins[i];
            if (skin._rwPendingSvg) {
                hydrateSkin(skin);
                if (skin._rwLoadPromise) wave.push(skin._rwLoadPromise);
            }
        }
        const initialPriority = Math.min(priority.length, 24);
        for (let i = 0; i < initialPriority; i++) {
            const skin = priority[i];
            if (skin._rwPendingSvg) {
                hydrateSkin(skin);
                if (skin._rwLoadPromise) wave.push(skin._rwLoadPromise);
            }
        }
        bgQueue = [...priority.slice(initialPriority), ...rest];
        bgCursor = 0;
        if (bgCursor < bgQueue.length || pendingSkins.size > 0) {
            scheduleBgDrain(true);
        }
        if (wave.length > 0 && maxWaitMs > 0) {
            await Promise.race([
                Promise.allSettled(wave),
                new Promise(resolve => setTimeout(resolve, maxWaitMs)),
            ]);
        }
    };
    renderer._rwWaitHydratingSkins = async (timeoutMs = 2000) => {
        if (hydrating.size === 0) return;
        const pending = Promise.allSettled([...hydrating]);
        await Promise.race([
            pending,
            new Promise(resolve => setTimeout(resolve, timeoutMs)),
        ]);
    };
}
