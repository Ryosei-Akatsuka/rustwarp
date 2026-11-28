import VM from 'scratch-vm';
import {Buffer} from 'buffer';
import Renderer from 'scratch-render';
import AudioEngine from 'scratch-audio';
import {BitmapAdapter} from '@turbowarp/scratch-svg-renderer';

import {assetMethods, emitCostumeAsset, emitCostumeThumbnail, emitSoundData, emitSoundSamples, getTarget} from './assets.js';
import {assetActions} from './asset-actions.js';
import {audioMethods, getEditorAudioContext} from './editor-audio.js';
import {editorActions} from './editor-actions.js';
import {download, withExtension} from './download.js';
import {connectEvents} from './events.js';
import {tryFastLoadSb3} from './fast-sb3.js';
import {installFastSvgSkin} from './fast-svg-skin.js';
import {createStorage, defaultProject, extractProjectIdFromLocation, initialProject, loadProjectId, loadProjectUrl, ProjectUnavailableLegalReasons, ProjectUnsharedError} from './projects.js';
import {connectStage} from './stage.js';
import {VideoProvider} from './video-provider.js';
import {concatBinaryFrames, frameProjectSaved} from './workspace-binary.js';
import {fixOrderOfItemsInFolders, getFolderFromName, setFolderOfName} from './addons/runtime.js';

function escapeAttr(s) {
    return String(s).replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

function escapeText(s) {
    return String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

// scratch-vm's adapter.js feeds `block.outerHTML` into htmlparser2 in HTML mode, which
// does not recognize XML self-closing tags like `<mutation .../>` and swallows following
// `<value>` / `<field>` / `<next>` siblings into `mutation.children`. Always emit explicit
// closing tags so HTML-mode parsing matches the browser HTML DOM.
function serializeHtmlCompatible(node) {
    if (node.nodeType === 3) return escapeText(node.nodeValue || '');
    if (node.nodeType !== 1) return '';
    const tag = node.tagName;
    let out = `<${tag}`;
    for (let i = 0; i < node.attributes.length; i++) {
        const attr = node.attributes[i];
        out += ` ${attr.name}="${escapeAttr(attr.value)}"`;
    }
    out += '>';
    for (let child = node.firstChild; child; child = child.nextSibling) {
        out += serializeHtmlCompatible(child);
    }
    out += `</${tag}>`;
    return out;
}

function decodeBlockEvent(event) {
    const data = {...event};
    if (typeof data.xml === 'string') {
        const xml = new DOMParser().parseFromString(data.xml, 'application/xml');
        if (xml.querySelector('parsererror')) throw new Error('Invalid Blockly event XML');
        let root = xml.documentElement;
        // VM's adapter reads a block's outerHTML. Accept the standard Blockly
        // workspace wrapper when it contains the single created root block.
        if (root.localName === 'xml' && root.childElementCount === 1) {
            root = root.firstElementChild;
        }
        const html = serializeHtmlCompatible(root);
        Object.defineProperty(root, 'outerHTML', {
            value: html,
            configurable: true,
        });
        data.xml = root;
    } else if (data.type === 'create' || (data.type === 'endDrag' && data.isOutside)) {
        throw new Error(`Blockly ${data.type} events require an XML string`);
    }
    // Blockly's toJson serializes coordinates as "x, y". The live move event
    // object received by scratch-vm has a coordinate object.
    for (const field of ['oldCoordinate', 'newCoordinate', 'newCoordinate_']) {
        if (typeof data[field] === 'string') {
            const [x, y] = data[field].split(',').map(Number);
            if (Number.isFinite(x) && Number.isFinite(y)) data[field] = {x, y};
            else delete data[field];
        }
    }
    return data;
}

export function createHost(editorCanvas) {
    let events = [];
    let binaryEvents = [];
    let deferredBinary = [];
    let holdingBinary = false;
    let onEvents;
    let operations = Promise.resolve();
    let title = 'Project';
    let projectId = null;
    let projectGen = 0;

    function emit(type, data) {
        const wasEmpty = events.length === 0 && binaryEvents.length === 0;
        events.push({type, ...data});
        if (wasEmpty) onEvents?.();
    }

    function emitBinary(frame) {
        if (!frame) return;
        if (holdingBinary) {
            deferredBinary.push(frame);
            return;
        }
        const wasEmpty = events.length === 0 && binaryEvents.length === 0;
        binaryEvents.push(frame);
        if (wasEmpty) onEvents?.();
    }

    // Dedicated concurrency-limited priority lane for costume thumbnails:
    // deduplicates by (target, index), promotes newest visible requests (LIFO),
    // drops stale animation frames, and emits compact binary TAG_COSTUME_THUMBNAIL frames.
    const thumbQueue = [];
    const thumbByKey = new Map();
    let activeThumbs = 0;
    const scheduleDrainThumbs = () => {
        if (thumbQueue.length === 0) return;
        if (typeof requestAnimationFrame === 'function') {
            requestAnimationFrame(drainThumbs);
        } else {
            setTimeout(drainThumbs, 0);
        }
    };
    const drainThumbs = () => {
        while (activeThumbs < 2 && thumbQueue.length > 0) {
            const job = thumbQueue.pop(); // LIFO: newest visible UI request first
            thumbByKey.delete(job.key);
            if (job.gen !== projectGen) {
                job.resolve();
                continue;
            }
            activeThumbs++;
            Promise.resolve()
                .then(() => {
                    if (job.gen !== projectGen) return;
                    return emitCostumeThumbnail(
                        vm,
                        frame => {
                            if (job.gen === projectGen) emitBinary(frame);
                        },
                        job.command,
                    );
                })
                .catch(error => {
                    if (job.gen === projectGen) reportError(error, 'getCostumeThumbnail');
                })
                .finally(() => {
                    activeThumbs--;
                    job.resolve();
                    scheduleDrainThumbs();
                });
        }
    };
    function enqueueThumbnail(command) {
        return new Promise(resolve => {
            const key = `${command.target ?? ''}:${command.index}`;
            const existing = thumbByKey.get(key);
            if (existing) {
                const idx = thumbQueue.indexOf(existing);
                if (idx !== -1) thumbQueue.splice(idx, 1);
                existing.resolve();
            }
            const job = {key, command, gen: projectGen, resolve};
            thumbByKey.set(key, job);
            thumbQueue.push(job);
            // Cap queued stale thumbnails (e.g. rapid costume switches during playback)
            // by dropping the oldest queued entry when the backlog grows large.
            while (thumbQueue.length > 64) {
                const dropped = thumbQueue.shift();
                thumbByKey.delete(dropped.key);
                dropped.resolve();
            }
            drainThumbs();
        });
    }

    function reportError(error, operation) {
        const message = error?.message ?? String(error ?? 'Operation failed');
        emit('error', {message: operation ? `${operation}: ${message}` : message});
        console.error('[RustWarp]', operation, error);
    }

    function enqueue(operation, name) {
        operations = operations.then(operation).catch(error => reportError(error, name));
        return operations;
    }

    const vm = new VM();
    vm.setCompatibilityMode(true);
    vm.runtime.cloudOptions.limit = Infinity;
    vm.attachStorage(createStorage());

    const canvas = document.getElementById('stage-canvas');
    canvas.addEventListener('webglcontextlost', event => {
        event.preventDefault();
        console.warn('[RustWarp] Stage WebGL context lost');
    }, false);
    canvas.addEventListener('webglcontextrestored', () => {
        console.info('[RustWarp] Stage WebGL context restored');
        try {
            renderer.draw();
        } catch (error) {
            reportError(error, 'Stage WebGL restore');
        }
    }, false);
    const renderer = new Renderer(canvas, -240, 240, -180, 180);
    installFastSvgSkin(renderer);
    renderer._rwAttachVm?.(vm);
    vm.setStageSize(480, 360);
    vm.attachRenderer(renderer);
    vm.attachV2BitmapAdapter(new BitmapAdapter());
    vm.setVideoProvider(new VideoProvider());
    try {
        const audioEngine = new AudioEngine();
        vm.attachAudioEngine(audioEngine);
    } catch (error) {
        console.warn('[RustWarp] Audio initialization failed:', error);
    }
    const editorAudio = getEditorAudioContext();
    const audioSupported = Boolean(vm.runtime.audioEngine && editorAudio);
    emit('audioSupportChanged', {supported: audioSupported});
    if (vm.runtime.audioEngine?.audioContext || editorAudio) {
        // Unlock WebAudio on capture-phase user gestures even when eframe calls stopPropagation.
        const contextsToUnlock = () => [vm.runtime.audioEngine?.audioContext, getEditorAudioContext()].filter(Boolean);
        const detachAudioUnlock = () => {
            window.removeEventListener('pointerdown', unlockAudio, true);
            window.removeEventListener('mousedown', unlockAudio, true);
            window.removeEventListener('keydown', unlockAudio, true);
            window.removeEventListener('touchstart', unlockAudio, true);
        };
        const unlockAudio = () => {
            const list = contextsToUnlock();
            if (list.length === 0) return;
            if (list.every(ctx => ctx.state === 'running')) {
                detachAudioUnlock();
                return;
            }
            for (const ctx of list) {
                if (ctx.state === 'suspended') {
                    Promise.resolve(ctx.resume()).then(() => {
                        if (contextsToUnlock().every(c => c.state === 'running')) detachAudioUnlock();
                    }).catch(() => {});
                }
            }
        };
        window.addEventListener('pointerdown', unlockAudio, {capture: true, passive: true});
        window.addEventListener('mousedown', unlockAudio, {capture: true, passive: true});
        window.addEventListener('keydown', unlockAudio, {capture: true, passive: true});
        window.addEventListener('touchstart', unlockAudio, {capture: true, passive: true});
    }
    for (const font of ['Helvetica Neue', 'Helvetica', 'Arial']) vm.runtime.fontManager.restrictFont(font);
    vm.runtime.fontManager.on('change', () => {
        const fonts = vm.runtime.fontManager.getFonts().map(({name, family, system, fallback, data}) => ({
            name,
            family,
            system: Boolean(system),
            fallback: fallback ?? '',
            data: data ? Buffer.from(data).toString('base64') : null
        }));
        emit('costumeFontsChanged', {fonts});
    });
    vm.setLocale('en', {});
    vm.setInEditor(true);
    vm.initialized = true;
    renderer.draw();

    const stage = connectStage(vm, editorCanvas, emit, reportError);
    const {updateToolbox, invalidateWorkspaceCache, invalidateBlocksJson, evaluateExtensionMenu} = connectEvents(vm, stage, emit, reportError, emitBinary);
    vm.on('PROJECT_RUN_START', () => {
        renderer._rwPrioritizeRunSkins?.(vm, 0);
    });
    const file = document.getElementById('project-file');
    file.addEventListener('change', event => {
        const selected = event.target.files[0];
        file.value = '';
        if (selected) enqueue(async () => loadProject(await selected.arrayBuffer(),
            selected.name.replace(/\.sb[23]?$/i, '')), 'Load project file');
    });

    const urlParams = new URLSearchParams(location.search);
    const isPixelTest = urlParams.get('pixeltest') === '1';
    const pathLower = location.pathname.replace(/\/+$/, '').toLowerCase();
    const hashLower = location.hash.replace(/^#/, '').split('?')[0].toLowerCase();
    const truthyParam = name => urlParams.has(name) && !['0', 'false', 'no', 'off'].includes((urlParams.get(name) || '').toLowerCase());
    const isEmbedded = !isPixelTest && (
        pathLower.endsWith('/embed') || pathLower.endsWith('/embed.html') ||
        hashLower === 'embed' || hashLower.startsWith('embed/') || hashLower.endsWith('/embed') ||
        truthyParam('embed')
    );
    const isPlayerOnly = !isPixelTest && (
        isEmbedded ||
        pathLower.endsWith('/player') || pathLower.endsWith('/player.html') ||
        hashLower === 'player' || hashLower.startsWith('player/') || hashLower.endsWith('/player') ||
        truthyParam('player')
    );
    const isFullscreenInit = !isPixelTest && (
        pathLower.endsWith('/fullscreen') || pathLower.endsWith('/fullscreen.html') ||
        hashLower === 'fullscreen' || hashLower.startsWith('fullscreen/') || hashLower.endsWith('/fullscreen') ||
        truthyParam('fullscreen')
    );
    let playerOnly = isPlayerOnly;
    const RTL_LOCALES = new Set(['ar', 'ckb', 'fa', 'he']);
    const syncDocumentDir = locale => {
        const base = String(locale || 'en').split('-')[0].toLowerCase();
        document.documentElement.setAttribute('dir', RTL_LOCALES.has(base) ? 'rtl' : 'ltr');
    };

    if (isEmbedded) {
        document.documentElement.style.background = 'transparent';
        document.body.style.background = 'transparent';
    }

    vm.setFramerate(30);
    vm.setInterpolation(false);
    vm.setCompilerOptions({enabled: true, warpTimer: !isPlayerOnly});
    vm.setRuntimeOptions({maxClones: 300, miscLimits: true, fencing: true});
    renderer.setUseHighQualityRender(false);
    vm.setInEditor(!isPlayerOnly);
    stage.setEditorDragStyle(!isPlayerOnly && !isFullscreenInit);

    if (!isPixelTest) {
        if (urlParams.has('size')) {
            const match = /^(\d+)x(\d+)$/i.exec(urlParams.get('size') || '');
            if (match) {
                const w = Math.max(1, Number(match[1]));
                const h = Math.max(1, Number(match[2]));
                if (Number.isFinite(w) && Number.isFinite(h)) vm.setStageSize(w, h);
            }
        }
        if (urlParams.has('fps')) {
            const fps = Number(urlParams.get('fps'));
            if (!Number.isNaN(fps) && fps >= 0) vm.setFramerate(fps);
        } else if (urlParams.has('60fps')) {
            vm.setFramerate(60);
        }
        if (urlParams.has('interpolate')) vm.setInterpolation(true);
        if (urlParams.has('hqpen')) renderer.setUseHighQualityRender(true);
        if (urlParams.has('turbo')) vm.setTurboMode(true);
        if (urlParams.has('stuck') || urlParams.has('warp_timer')) vm.setCompilerOptions({warpTimer: true});
        if (urlParams.has('nocompile')) vm.setCompilerOptions({enabled: false});
        if (urlParams.has('clones')) {
            const clones = Number(urlParams.get('clones'));
            if (!Number.isNaN(clones) && clones >= 0) vm.setRuntimeOptions({maxClones: clones});
        }
        if (urlParams.has('offscreen')) vm.setRuntimeOptions({fencing: false});
        if (urlParams.has('limitless')) vm.setRuntimeOptions({miscLimits: false});
    }

    const editor = editorActions(vm, stage, emit, enqueue, {
        loadProject, title: () => title, projectId: () => projectId,
        isEmbedded,
        urlUsername: !isPixelTest && urlParams.has('username') ? urlParams.get('username') : null,
    });

    if (!isPixelTest) {
        for (const extUrl of urlParams.getAll('extension')) {
            enqueue(() => vm.extensionManager.loadExtensionURL(extUrl), 'Load URL extension');
        }
    }

    let precompileTimer = null;
    let startingGreenFlag = false;
    let audio = null;

    async function loadProject(data, nextTitle = 'Project', nextId = null) {
        projectGen++;
        if (precompileTimer !== null) {
            clearTimeout(precompileTimer);
            precompileTimer = null;
        }
        while (thumbQueue.length > 0) thumbQueue.pop().resolve();
        thumbByKey.clear();
        binaryEvents.length = 0;
        deferredBinary.length = 0;
        holdingBinary = true;
        renderer._rwResetPrehydrate?.();
        stage.finishPress();
        audio?.stopSoundPreview();
        audio?.['soundRecorder.cancel']?.();
        vm.quit();
        try {
            const loadedFast = await tryFastLoadSb3(vm, data);
            if (!loadedFast) {
                await vm.loadProject(data);
            }
            title = nextTitle;
            projectId = nextId;
            editor.projectLoaded();
            emit('projectMetadata', {title, project_id: projectId});
            renderer.draw();
            await renderer._rwWaitHydratingSkins?.();
            renderer.draw();
            renderer._rwStartBackgroundPrehydrate?.(vm);
            const loadedGen = projectGen;
            if (vm.runtime.compilerOptions?.enabled && typeof vm.runtime.precompile === 'function') {
                precompileTimer = setTimeout(() => {
                    precompileTimer = null;
                    if (loadedGen === projectGen && !startingGreenFlag && vm.runtime.threads.length === 0) {
                        try {
                            vm.runtime.precompile();
                        } catch {
                            // Ignore compiler errors on malformed projects; runtime will fall back.
                        }
                    }
                }, 50);
            }
            emit('projectLoaded');
            holdingBinary = false;
            if (deferredBinary.length > 0) {
                const pending = deferredBinary;
                deferredBinary = [];
                for (let i = 0; i < pending.length; i++) emitBinary(pending[i]);
                onEvents?.();
            }
        } finally {
            holdingBinary = false;
            if (deferredBinary.length > 0) deferredBinary.length = 0;
            vm.start();
        }
    }

    async function saveProject(filename = title) {
        const blob = await vm.saveProjectSb3();
        download(blob, withExtension(filename || 'Project', '.sb3'));
        emitBinary(frameProjectSaved(new Uint8Array(await blob.arrayBuffer())));
    }

    function dispatchBlock(event, listener = event.listener ?? 'workspace') {
        invalidateWorkspaceCache();
        const data = decodeBlockEvent(event);
        switch (listener) {
        case 'workspace':
            vm.blockListener(data);
            break;
        case 'flyout':
            vm.flyoutBlockListener(data);
            vm.monitorBlockListener(data);
            break;
        case 'variable':
            vm.variableListener(data);
            break;
        case 'monitor':
            vm.monitorBlockListener(data);
            break;
        default:
            throw new Error(`Unknown Blockly listener: ${listener}`);
        }
    }

    const assets = assetMethods(vm);
    const actions = assetActions(vm, assets, enqueue, editor.rememberDeletion);
    audio = audioMethods(vm, emit, assets.addSound);
    const raw = {
        ...assets,
        ...actions,
        ...audio,
        ...editor.raw,
        loadProjectFile: () => file.click(),
        loadDefaultProject: () => loadProject(defaultProject),
        'tw.newProject': () => loadProject(defaultProject),
        'tw.setProjectTitle': title => raw.setProjectTitle(title),
        'tw.setLocale': async (locale, messages) => {
            syncDocumentDir(locale);
            const msgMap = messages && typeof messages === 'object' ? messages : {};
            await vm.setLocale(locale, msgMap);
            invalidateBlocksJson();
            updateToolbox();
        },
        'tw.reload': () => window.location.reload(),
        'tw.setInEditor': inEditor => {
            const isEditor = Boolean(inEditor);
            playerOnly = !isEditor;
            vm.setInEditor(isEditor);
            window.rustwarpHost.addons?.setEditorMode?.(isEditor);
        },
        'tw.setWindowFullscreen': enabled => {
            if (enabled) {
                if (!document.fullscreenElement) {
                    document.documentElement.requestFullscreen?.().catch?.(() => {});
                }
            } else if (document.fullscreenElement) {
                document.exitFullscreen?.().catch?.(() => {});
            }
        },
        setFramerate: fps => {
            if (!Number.isFinite(fps) || fps <= 0) throw new Error('Expected a positive framerate');
            return vm.setFramerate(fps);
        },
        saveProject,
        setProjectTitle: next => { title = next; },
        setCompilerOptions: options => vm.setCompilerOptions(options),
        setRuntimeOptions: options => vm.setRuntimeOptions(options.maxClones === null ?
            {...options, maxClones: Infinity} : options),
        setStageSize: (width, height) => vm.setStageSize(width, height),
        'renderer.setUseHighQualityRender': enabled => renderer.setUseHighQualityRender(enabled),
        setEditorDragStyle: enabled => {
            stage.setEditorDragStyle(Boolean(enabled));
        },
        getBlocksXML: id => updateToolbox(id == null ? vm.editingTarget : getTarget(vm, id)),
        getBlocksJSON: id => updateToolbox(id == null ? vm.editingTarget : getTarget(vm, id)),
        getCostumeThumbnail: request => emitCostumeThumbnail(vm, emitBinary, request),
        getSoundBuffer: (index, id) => emitSoundData(vm, emitBinary, index, id),
        blockListener: event => dispatchBlock(event, 'workspace'),
        flyoutBlockListener: event => dispatchBlock(event, 'flyout'),
        variableListener: event => dispatchBlock(event, 'variable'),
        monitorBlockListener: event => dispatchBlock(event, 'monitor'),
        clearFlyoutBlocks: () => vm.clearFlyoutBlocks(),
        refreshWorkspace: () => vm.refreshWorkspace(),
        storeProjectOptions: () => vm.storeProjectOptions(),
        loadExtensionURL: value => vm.extensionManager.loadExtensionURL(value),
        'extensionManager.loadExtensionURL': value => vm.extensionManager.loadExtensionURL(value),
        handleExtensionButtonPress: value => vm.handleExtensionButtonPress(value),
        shareBlocksToTarget: async (blocks, target, source) => {
            const sourceTarget = (source && vm.runtime.getTargetById(source)) || vm.editingTarget;
            let resolved = blocks;
            if (Array.isArray(blocks) && blocks.length > 0 && typeof blocks[0] === 'string' && sourceTarget) {
                resolved = blocks
                    .map(id => sourceTarget.blocks.getBlock(id))
                    .filter(Boolean);
            }
            await vm.shareBlocksToTarget(resolved, target, sourceTarget?.id ?? source);
            vm.emitWorkspaceUpdate();
        },
        addSprite: input => vm.addSprite(Array.isArray(input) ? Uint8Array.from(input) : input),
        duplicateSprite: id => vm.duplicateSprite(id),
        renameSprite: (id, name) => {
            vm.renameSprite(id, name);
            vm.emitWorkspaceUpdate();
        },
        reorderTarget: (from, to) => vm.reorderTarget(from, to),
        postSpriteInfo: data => vm.postSpriteInfo(data),
        setCostume: (value, id) => {
            const target = getTarget(vm, id);
            const index = typeof value === 'object' ? value.index : value;
            target.setCostume(index);
            vm.emitTargetsUpdate();
        },
        reorderCostume: (...args) => {
            const ok = vm.reorderCostume(...args);
            if (ok) vm.emitTargetsUpdate();
            return ok;
        },
        reorderSound: (...args) => {
            const ok = vm.reorderSound(...args);
            if (ok) vm.emitTargetsUpdate();
            return ok;
        },
        shareCostumeToTarget: async (costumeIndex, targetId) => {
            await vm.shareCostumeToTarget(costumeIndex, targetId);
            vm.emitTargetsUpdate();
        },
        shareSoundToTarget: async (soundIndex, targetId) => {
            await vm.shareSoundToTarget(soundIndex, targetId);
            vm.emitTargetsUpdate();
        },
        setVariableValue: (...args) => vm.setVariableValue(...args),
        applyFolderReorder: spec => {
            if (!spec || typeof spec !== 'object') return;
            const {kind, targetId, movingIndices, insertIndex, newFolder, updateFolder} = spec;
            if (!Array.isArray(movingIndices) || movingIndices.length === 0) return;
            const movingSet = new Set(movingIndices);
            if (kind === 'sprite') {
                const stages = vm.runtime.targets.filter(t => t.isStage);
                const sprites = vm.runtime.targets.filter(t => !t.isStage);
                const moving = [];
                const remaining = [];
                for (let i = 0; i < sprites.length; i++) {
                    if (movingSet.has(i)) moving.push(sprites[i]);
                    else remaining.push(sprites[i]);
                }
                const at = Math.max(0, Math.min(insertIndex | 0, remaining.length));
                remaining.splice(at, 0, ...moving);
                vm.runtime.targets = [...stages, ...remaining];
                if (updateFolder) {
                    for (const t of moving) {
                        const nextName = setFolderOfName(t.getName(), newFolder || null, true);
                        vm.renameSprite(t.id, nextName);
                    }
                }
                vm.emitTargetsUpdate();
                vm.emitWorkspaceUpdate();
                vm.runtime.emitProjectChanged();
            } else if (kind === 'costume' || kind === 'sound') {
                const target = getTarget(vm, targetId);
                const list = kind === 'costume' ? target.sprite.costumes : target.sprite.sounds;
                const currentCostume = kind === 'costume' ? list[target.currentCostume] : null;
                const moving = [];
                const remaining = [];
                for (let i = 0; i < list.length; i++) {
                    if (movingSet.has(i)) moving.push(list[i]);
                    else remaining.push(list[i]);
                }
                const at = Math.max(0, Math.min(insertIndex | 0, remaining.length));
                remaining.splice(at, 0, ...moving);
                if (kind === 'costume') {
                    target.sprite.costumes = remaining;
                } else {
                    target.sprite.sounds = remaining;
                }
                if (updateFolder) {
                    for (const item of moving) {
                        item.name = setFolderOfName(item.name, newFolder || null, false);
                    }
                }
                if (kind === 'costume' && currentCostume) {
                    const nextIdx = target.sprite.costumes.indexOf(currentCostume);
                    if (nextIdx !== -1) target.currentCostume = nextIdx;
                }
                vm.emitTargetsUpdate();
                vm.runtime.emitProjectChanged();
            }
        },
        renameFolder: (kind, targetId, oldFolder, newFolder) => {
            if (!oldFolder) return;
            const nextFolder = newFolder ? String(newFolder) : null;
            if (kind === 'sprite') {
                const stages = vm.runtime.targets.filter(t => t.isStage);
                const sprites = vm.runtime.targets.filter(t => !t.isStage);
                for (const t of sprites) {
                    if (getFolderFromName(t.getName()) === oldFolder) {
                        vm.renameSprite(t.id, setFolderOfName(t.getName(), nextFolder, true));
                    }
                }
                vm.runtime.targets = [
                    ...stages,
                    ...fixOrderOfItemsInFolders(vm.runtime.targets.filter(t => !t.isStage), t => t.getName()),
                ];
                vm.emitTargetsUpdate();
                vm.emitWorkspaceUpdate();
                vm.runtime.emitProjectChanged();
            } else if (kind === 'costume' || kind === 'sound') {
                const target = getTarget(vm, targetId);
                const list = kind === 'costume' ? target.sprite.costumes : target.sprite.sounds;
                const currentCostume = kind === 'costume' ? list[target.currentCostume] : null;
                for (const item of list) {
                    if (getFolderFromName(item.name) === oldFolder) {
                        item.name = setFolderOfName(item.name, nextFolder, false);
                    }
                }
                const fixed = fixOrderOfItemsInFolders(list, item => item.name);
                if (kind === 'costume') {
                    target.sprite.costumes = fixed;
                    if (currentCostume) {
                        const nextIdx = target.sprite.costumes.indexOf(currentCostume);
                        if (nextIdx !== -1) target.currentCostume = nextIdx;
                    }
                } else {
                    target.sprite.sounds = fixed;
                }
                vm.emitTargetsUpdate();
                vm.runtime.emitProjectChanged();
            }
        },
        setItemFolder: (kind, targetId, itemKey, newFolder) => {
            const nextFolder = newFolder ? String(newFolder) : null;
            if (kind === 'sprite') {
                const target = vm.runtime.getTargetById(String(itemKey));
                if (!target || target.isStage) return;
                vm.renameSprite(target.id, setFolderOfName(target.getName(), nextFolder, true));
                const stages = vm.runtime.targets.filter(t => t.isStage);
                const sprites = vm.runtime.targets.filter(t => !t.isStage);
                vm.runtime.targets = [...stages, ...fixOrderOfItemsInFolders(sprites, t => t.getName())];
                vm.emitTargetsUpdate();
                vm.emitWorkspaceUpdate();
                vm.runtime.emitProjectChanged();
            } else if (kind === 'costume' || kind === 'sound') {
                const target = getTarget(vm, targetId);
                const list = kind === 'costume' ? target.sprite.costumes : target.sprite.sounds;
                const idx = Number(itemKey);
                if (!Number.isInteger(idx) || idx < 0 || idx >= list.length) return;
                const currentCostume = kind === 'costume' ? list[target.currentCostume] : null;
                list[idx].name = setFolderOfName(list[idx].name, nextFolder, false);
                const fixed = fixOrderOfItemsInFolders(list, item => item.name);
                if (kind === 'costume') {
                    target.sprite.costumes = fixed;
                    if (currentCostume) {
                        const nextIdx = target.sprite.costumes.indexOf(currentCostume);
                        if (nextIdx !== -1) target.currentCostume = nextIdx;
                    }
                } else {
                    target.sprite.sounds = fixed;
                }
                vm.emitTargetsUpdate();
                vm.runtime.emitProjectChanged();
            }
        },
        setPaintEyedropper: enabled => stage.setPaintEyedropper(Boolean(enabled)),
        addSystemFont: (name, fallback) => vm.runtime.fontManager.addSystemFont(name, fallback || 'sans-serif'),
        addCustomFont: (name, fallback, format, bytes) => {
            const storage = vm.runtime.storage;
            const asset = storage.createAsset(
                storage.AssetType.Font,
                format || 'ttf',
                Uint8Array.from(bytes),
                null,
                true,
            );
            return vm.runtime.fontManager.addCustomFont(name, fallback || 'sans-serif', asset);
        },
        deleteFont: index => vm.runtime.fontManager.deleteFont(index),
        pickCustomFontFile: () => {
            const input = document.createElement('input');
            input.type = 'file';
            input.accept = '.ttf,.otf,.woff,.woff2';
            input.addEventListener('change', async () => {
                const selected = input.files?.[0];
                if (!selected) return;
                try {
                    const data = new Uint8Array(await selected.arrayBuffer());
                    const ext = (selected.name.split('.').pop() || 'ttf').toLowerCase();
                    const format = ['ttf', 'otf', 'woff', 'woff2'].includes(ext) ? ext : 'ttf';
                    const name = selected.name.replace(/\.[^.]+$/, '') || 'Custom Font';
                    const storage = vm.runtime.storage;
                    const asset = storage.createAsset(storage.AssetType.Font, format, data, null, true);
                    vm.runtime.fontManager.addCustomFont(name, 'sans-serif', asset);
                } catch (error) {
                    reportError(error, 'pickCustomFontFile');
                }
            });
            input.click();
        },
    };

    const rawObjects = {
        addSound: raw.addSound,
        updateSoundBuffer: raw.updateSoundBuffer,
        'tw.newProject': raw.loadDefaultProject,
        'tw.setProjectTitle': ({title}) => raw.setProjectTitle(title),
        'tw.setLocale': async ({locale, messages}) => {
            syncDocumentDir(locale);
            const msgMap = messages && typeof messages === 'object' ? messages : {};
            await vm.setLocale(locale, msgMap);
            invalidateBlocksJson();
            updateToolbox();
        },
    };

    const immediate = new Set([
        'loadProjectFile', 'openURL', 'tw.openPackager', 'tw.openProjectPage',
        'uploadSprite', 'uploadCostume', 'uploadBackdrop', 'uploadSound', 'playSoundPreview', 'stopSoundPreview',
        'pickCustomFontFile', 'setPaintEyedropper',
    ]);

    const commands = {
        greenFlag: async () => {
            if (precompileTimer !== null) {
                clearTimeout(precompileTimer);
                precompileTimer = null;
            }
            startingGreenFlag = true;
            try {
                await renderer._rwPrioritizeRunSkins?.(vm, 400);
                vm.greenFlag();
            } finally {
                startingGreenFlag = false;
            }
        },
        stopAll: () => {
            stage.finishPress();
            audio.stopSoundPreview();
            vm.stopAll();
        },
        setEditingTarget: ({id}) => vm.setEditingTarget(getTarget(vm, id).id),
        loadProject: ({bytes}) => loadProject(Uint8Array.from(bytes)),
        loadProjectUrl: async ({url}) => {
            try {
                return await loadProject(await loadProjectUrl(url));
            } catch (error) {
                if (handleStructuredProjectError(error)) return;
                throw error;
            }
        },
        loadProjectId: async ({id}) => {
            try {
                return await loadProject(await loadProjectId(id), 'Project', scratchId(id));
            } catch (error) {
                if (handleStructuredProjectError(error)) return;
                throw error;
            }
        },
        saveProject: () => saveProject(),
        setTurboMode: ({enabled}) => vm.setTurboMode(enabled),
        setFramerate: ({fps}) => vm.setFramerate(fps),
        setInterpolation: ({enabled}) => vm.setInterpolation(enabled),
        setHighQualityPen: ({enabled}) => renderer.setUseHighQualityRender(enabled),
        setStageSize: ({width, height}) => vm.setStageSize(width, height),
        blockEvent: ({json}) => dispatchBlock(JSON.parse(json)),
        getToolbox: ({target}) => raw.getBlocksXML(target),
        getCostumeAsset: command => emitCostumeAsset(vm, emit, command),
        getCostumeThumbnail: command => emitCostumeThumbnail(vm, emitBinary, command),
        getSoundSamples: command => emitSoundSamples(vm, emitBinary, command),
        raw: ({method, args_json}) => {
            const args = JSON.parse(args_json);
            if (args && typeof args === 'object' && !Array.isArray(args) &&
                Object.hasOwn(rawObjects, method)) {
                return rawObjects[method](args);
            }
            if (!Object.hasOwn(raw, method)) throw new Error(`Unknown runtime method: ${method}`);
            if (!Array.isArray(args)) throw new Error('Raw command arguments must be an array');
            return raw[method](...args);
        },
    };

    window.rustwarpHost = {
        send(json) {
            try {
                const command = JSON.parse(json);
                if (!Object.hasOwn(commands, command.type)) throw new Error(`Unknown command: ${command.type}`);
                if (command.type === 'raw' && immediate.has(command.method)) {
                    // Keep browser pickers and popups within the current user gesture.
                    const result = commands.raw(command);
                    return result?.catch?.(error => reportError(error, command.method));
                } else if (command.type === 'getCostumeThumbnail') {
                    return enqueueThumbnail(command);
                } else {
                    const name = command.type === 'raw' ? command.method : command.type;
                    return enqueue(() => commands[command.type](command), name);
                }
            } catch (error) {
                reportError(error, 'Invalid command');
            }
        },
        poll() {
            if (events.length === 0) return '[]';
            const pending = events;
            events = [];
            return JSON.stringify(pending);
        },
        pollBinary() {
            if (binaryEvents.length === 0) return null;
            const pending = binaryEvents;
            binaryEvents = [];
            return concatBinaryFrames(pending);
        },
        setStageRect(json) {
            const rect = JSON.parse(json);
            if (rect === null || (Array.isArray(rect) && rect.length === 4 && rect.every(Number.isFinite))) {
                stage.setRect(rect);
            }
        },
        setStageInputBlocked(modalOpen, popupOpen, popupRectsJson = '[]') {
            let rects = [];
            if (Array.isArray(popupRectsJson)) {
                rects = popupRectsJson;
            } else if (typeof popupRectsJson === 'string' && popupRectsJson.length > 0) {
                try {
                    const parsed = JSON.parse(popupRectsJson);
                    if (Array.isArray(parsed)) rects = parsed;
                } catch {
                    rects = [];
                }
            }
            stage.setInputBlocked(Boolean(modalOpen), Boolean(popupOpen), rects);
        },
        get playerOnly() {
            return playerOnly;
        },
        setCloudEnabled(enabled, opts) {
            editor.setCloudEnabled(enabled, opts);
        },
        setEventCallback(callback) {
            onEvents = callback;
            if (events.length || binaryEvents.length) onEvents();
        },
        notify() {
            onEvents?.();
        },
        dropFiles(zone, files, options) {
            return actions.dropFiles(zone, files, options, async file =>
                loadProject(await file.arrayBuffer(), file.name.replace(/\.sb[23]?$/i, '')));
        },
        getExtensionMenu(opcode, fieldName) {
            const options = evaluateExtensionMenu(opcode, fieldName);
            return options === null ? null : JSON.stringify(options);
        },
        getEditorAudioContext,
    };

    function handleStructuredProjectError(error) {
        if (error instanceof ProjectUnsharedError) {
            emit('projectLoadError', {kind: 'unshared', message: error.message, more_url: null});
            return true;
        }
        if (error instanceof ProjectUnavailableLegalReasons) {
            emit('projectLoadError', {kind: 'legal', message: error.message, more_url: error.moreUrl ?? null});
            return true;
        }
        return false;
    }

    function scratchId(value) {
        return /^#?(\d+)(?:\?|$)/.exec(value)?.[1] ?? null;
    }

    return {
        vm,
        start() {
            const initial = enqueue(async () => {
                try {
                    await loadProject(await initialProject(), 'Project',
                        urlParams.has('project_url') ? null : extractProjectIdFromLocation());
                    if (isEmbedded && truthyParam('autoplay')) {
                        vm.greenFlag();
                    }
                } catch (error) {
                    if (handleStructuredProjectError(error)) {
                        vm.start();
                        return;
                    }
                    throw error;
                }
            }, 'Load initial project');
            window.addEventListener('hashchange', () => {
                const nextId = extractProjectIdFromLocation();
                if (nextId && /^#\d+(?:\?|\/|$)/.test(location.hash)) {
                    enqueue(async () => {
                        try {
                            await loadProject(await loadProjectId(location.hash), 'Project', nextId);
                        } catch (error) {
                            if (handleStructuredProjectError(error)) return;
                            throw error;
                        }
                    }, 'Load project ID');
                }
            });
            return initial;
        },
    };
}
