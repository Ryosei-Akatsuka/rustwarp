import init, {restart_addons, restart_ui, start, start_addons} from './pkg/rw_app.js';
import wasm from './pkg/rw_app_bg.wasm';
import {createHost} from './host.js';
import {
    checkInvalidEmbed,
    probeEnvironment,
    showBrowserModal,
    showCrashMessage,
    showWebGlModal,
} from './env-support.js';
import * as addons from 'rustwarp-addons';
import css from './style.css?raw';
import enterIcon from '../assets/gui/components/question/icon--enter.svg?url';

function enableCanvasAlpha(canvas) {
    const getContext = canvas.getContext.bind(canvas);
    const configured = new WeakSet();
    canvas.getContext = (type, options) => {
        const context = getContext(type, options);
        // eframe 0.37 exposes no web surface alpha option. Its upstream
        // wgpu default is Opaque for WebGPU. Scope the override to this canvas.
        if (type === 'webgpu' && context && !configured.has(context)) {
            const configure = context.configure.bind(context);
            context.configure = settings => configure({...settings, alphaMode: 'premultiplied'});
            configured.add(context);
        }
        return context;
    };
}

function installKeyboardGuards(canvas, isAddonsPage) {
    let findBarEnabled = true;
    const syncFindBarFromStorage = () => {
        if (isAddonsPage) {
            findBarEnabled = true;
            return;
        }
        try {
            const raw = localStorage.getItem('tw:addons');
            if (raw) {
                const parsed = JSON.parse(raw);
                if (parsed && typeof parsed['find-bar'] === 'object' && parsed['find-bar'] !== null) {
                    if (typeof parsed['find-bar'].enabled === 'boolean') {
                        findBarEnabled = parsed['find-bar'].enabled;
                        return;
                    }
                }
            }
        } catch {
            // Fall back to TurboWarp default (find-bar is enabledByDefault).
        }
        findBarEnabled = true;
    };
    syncFindBarFromStorage();
    window.addEventListener('rustwarp:addon-settings', event => {
        try {
            const detail = typeof event.detail === 'string' ? JSON.parse(event.detail) : event.detail;
            if (detail && typeof detail['find-bar'] === 'object' && detail['find-bar'] !== null) {
                if (typeof detail['find-bar'].enabled === 'boolean') {
                    findBarEnabled = detail['find-bar'].enabled;
                }
            }
        } catch {
            // ignore
        }
    });
    window.addEventListener('storage', event => {
        if (event.key === 'tw:addons') syncFindBarFromStorage();
    });

    const isEframeTextAgent = el =>
        Boolean(el && el.tagName === 'INPUT' && el.previousElementSibling === canvas && el.style.pointerEvents === 'none');
    const isRealDomInput = el => {
        if (!el || el === document.body || el === document.documentElement || el === canvas) return false;
        if (isEframeTextAgent(el)) return false;
        return el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.isContentEditable;
    };

    document.addEventListener('keydown', event => {
        const active = document.activeElement;
        if (isRealDomInput(active)) return;

        const mod = event.ctrlKey || event.metaKey;
        const key = (event.key || '').toLowerCase();
        const bodyOrCanvas = !active
            || active === document.body
            || active === document.documentElement
            || active === canvas;

        const forwardToCanvas = () => {
            if (active === document.body || active === document.documentElement || !active) {
                canvas.focus({preventScroll: true});
                if (event.target !== canvas) {
                    // eframe attaches keydown directly to #rustwarp-canvas, so a keydown
                    // targeting document.body never reaches canvas unless forwarded.
                    canvas.dispatchEvent(new KeyboardEvent('keydown', {
                        key: event.key,
                        code: event.code,
                        keyCode: event.keyCode,
                        which: event.which,
                        ctrlKey: event.ctrlKey,
                        metaKey: event.metaKey,
                        shiftKey: event.shiftKey,
                        altKey: event.altKey,
                        repeat: event.repeat,
                        bubbles: false,
                        cancelable: true,
                    }));
                }
            }
        };

        if (mod && !event.altKey) {
            const isFind = key === 'f' && !event.shiftKey && (isAddonsPage || findBarEnabled);
            const isSaveOrOpen = !isAddonsPage && !event.shiftKey && (key === 's' || key === 'o');
            if (isSaveOrOpen || isFind) {
                event.preventDefault();
                forwardToCanvas();
                return;
            }
            if ((bodyOrCanvas || isEframeTextAgent(active)) && (key === 'z' || key === 'y' || key === 'a' || key === 'g')) {
                event.preventDefault();
                forwardToCanvas();
                return;
            }
            if (bodyOrCanvas && !isAddonsPage && (key === 'arrowleft' || key === 'arrowright' || key === ' ')) {
                event.preventDefault();
                forwardToCanvas();
                return;
            }
        }

        if (!mod && !event.altKey && (bodyOrCanvas || isEframeTextAgent(active)) && (event.key === 'Delete' || (bodyOrCanvas && event.key === 'Backspace'))) {
            event.preventDefault();
            forwardToCanvas();
        }
    }, {capture: true});

    // eframe 0.37's web dragover/drop listeners do not emit PointerMoved, leaving egui's
    // hover_pos/latest_pos stale during OS file drags. Record live CSS-px canvas coordinates
    // in capture phase so RustWarpApp::raw_input_hook injects PointerMoved before UI layout.
    if (!isAddonsPage) {
        window.__rwDragPointer = {active: false, x: 0, y: 0};
        const updateDragPos = (event, active) => {
            const rect = canvas.getBoundingClientRect();
            window.__rwDragPointer = {
                active,
                x: event.clientX - rect.left,
                y: event.clientY - rect.top,
            };
        };
        canvas.addEventListener('dragover', event => {
            if (event.dataTransfer?.types?.includes('Files')) {
                updateDragPos(event, true);
                event.dataTransfer.dropEffect = 'copy';
            }
        }, {capture: true});
        canvas.addEventListener('dragleave', () => {
            window.__rwDragPointer.active = false;
        }, {capture: true});
        canvas.addEventListener('drop', event => {
            updateDragPos(event, true);
        }, {capture: true});
    }
}

async function main() {
    const stylesheet = document.createElement('style');
    stylesheet.textContent = css;
    document.head.append(stylesheet);

    window.rustwarpShowCrash = showCrashMessage;
    window.rustwarpShowWebGlModal = showWebGlModal;
    window.addEventListener('error', event => {
        const err = event.error;
        const msg = String(err?.message || event.message || '');
        if (err instanceof WebAssembly.RuntimeError || /\bpanicked at\b|\bunreachable\b/i.test(msg)) {
            showCrashMessage(err?.stack || msg);
        }
    });

    const isAddonsPage = location.pathname.endsWith('/addons.html');
    if (!isAddonsPage && checkInvalidEmbed()) {
        return;
    }
    const envProbe = probeEnvironment({requireRenderer: !isAddonsPage});
    if (!envProbe.ok) {
        showBrowserModal(envProbe);
        return;
    }

    // Start fetching & streaming-compiling WASM immediately while JS initializes the VM/host.
    const wasmReady = init({module_or_path: wasm});

    const canvas = document.getElementById('rustwarp-canvas');
    installKeyboardGuards(canvas, isAddonsPage);
    canvas.addEventListener('webglcontextlost', event => {
        event.preventDefault();
        console.warn('[RustWarp] UI WebGL context lost');
    }, false);
    let restartingUi = false;
    canvas.addEventListener('webglcontextrestored', async () => {
        console.info('[RustWarp] UI WebGL context restored');
        if (restartingUi) return;
        restartingUi = true;
        try {
            await wasmReady;
            if (isAddonsPage) {
                await restart_addons(canvas.id);
            } else {
                await restart_ui(canvas.id);
                window.rustwarpHost?.resyncState?.();
            }
        } catch (error) {
            console.error('[RustWarp] UI WebGL restart failed', error);
            window.rustwarpHost?.notify?.();
        } finally {
            restartingUi = false;
        }
    }, false);
    if (isAddonsPage) {
        document.title = 'Addon Settings - TurboWarp';
        await wasmReady;
        await start_addons(canvas.id);
        return;
    }

    document.querySelector('#question button img').src = enterIcon;
    enableCanvasAlpha(canvas);
    const host = createHost(canvas);
    window.vm = host.vm;

    addons.installAddons?.(host.vm, window.rustwarpHost);

    await wasmReady;
    await start(canvas.id);
    await host.start();
}

main().catch(error => {
    console.error('[RustWarp] Startup failed', error);
    showCrashMessage(error?.stack || error?.message || String(error));
});
