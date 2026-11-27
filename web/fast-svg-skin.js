// SPDX-License-Identifier: GPL-3.0-only
// Lazy SVGSkin hydration + Blob URL loading for scratch-render.
// Avoids synchronous DOMParser + XMLSerializer + encodeURIComponent across hundreds of off-stage
// SVG costumes during .sb3 load while preserving 100% identical TurboWarp SVG normalization
// whenever a costume is actually drawn or queried for silhouette/collisions.

import {loadSvgString, serializeSvgToString} from '@turbowarp/scratch-svg-renderer';

const SVG_OPEN_RE = /<svg\b[^>]*>/i;
const VIEWBOX_RE = /\bviewBox\s*=\s*["']\s*([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)[,\s]+([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)[,\s]+([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)[,\s]+([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)\s*["']/i;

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

let patchedProto = null;

export function installFastSvgSkin(renderer) {
    const hydrating = new Set();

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

        const hydrateNow = (skin, svgData, rotationCenter) => {
            revokeBlob(skin);
            skin._rwPendingSvg = null;
            skin._svgImageLoaded = false;

            const svgTag = loadSvgString(svgData);
            const svgText = serializeSvgToString(svgTag, skin._renderer.customFonts);
            const {x, y, width, height} = svgTag.viewBox.baseVal;
            skin._size[0] = width;
            skin._size[1] = height;

            const blobUrl = URL.createObjectURL(new Blob([svgText], {type: 'image/svg+xml'}));
            skin._rwBlobUrl = blobUrl;

            const tracker = skin._renderer._rwHydrating;
            let resolveLoad;
            const loadPromise = new Promise(resolve => {
                resolveLoad = resolve;
            });
            skin._rwLoadPromise = loadPromise;
            tracker?.add(loadPromise);
            const finishLoad = () => {
                tracker?.delete(loadPromise);
                resolveLoad();
            };

            skin._svgImage.onload = () => {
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
                revokeBlob(skin);
                finishLoad();
            };
            skin._svgImage.src = blobUrl;
        };

        proto._rwHydrate = function () {
            const pending = this._rwPendingSvg;
            if (!pending) return;
            try {
                hydrateNow(this, pending.svgData, pending.rotationCenter);
            } catch {
                this._rwPendingSvg = null;
                origSetSVG.call(this, pending.svgData, pending.rotationCenter);
            }
        };

        proto.setSVG = function (svgData, rotationCenter) {
            revokeBlob(this);
            this._rwPendingSvg = null;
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
            return origGetTexture.call(this, scale);
        };

        proto.updateSilhouette = function (scale) {
            if (this._rwPendingSvg) this._rwHydrate();
            return origUpdateSilhouette.call(this, scale);
        };

        proto.dispose = function () {
            revokeBlob(this);
            this._rwPendingSvg = null;
            return origDispose.call(this);
        };
    }

    renderer._rwHydrating = hydrating;
    renderer._rwWaitHydratingSkins = async (timeoutMs = 2000) => {
        if (hydrating.size === 0) return;
        const pending = Promise.allSettled([...hydrating]);
        await Promise.race([
            pending,
            new Promise(resolve => setTimeout(resolve, timeoutMs)),
        ]);
    };
}
