import init, {start, start_addons} from './pkg/rw_app.js';
import wasm from './pkg/rw_app_bg.wasm';
import {createHost} from './host.js';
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

async function main() {
    const stylesheet = document.createElement('style');
    stylesheet.textContent = css;
    document.head.append(stylesheet);

    // Start fetching & streaming-compiling WASM immediately while JS initializes the VM/host.
    const wasmReady = init({module_or_path: wasm});

    const canvas = document.getElementById('rustwarp-canvas');
    canvas.addEventListener('webglcontextlost', event => {
        event.preventDefault();
        console.warn('[RustWarp] UI WebGL context lost');
    }, false);
    canvas.addEventListener('webglcontextrestored', () => {
        console.info('[RustWarp] UI WebGL context restored');
        window.rustwarpHost?.notify?.();
    }, false);
    if (location.pathname.endsWith('/addons.html')) {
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
    const message = document.getElementById('startup-error');
    message.textContent = `Could not start RustWarp: ${String(error)}`;
    message.hidden = false;
});
