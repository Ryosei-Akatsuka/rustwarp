import VM from 'scratch-vm';
import {Buffer} from 'buffer';
import Renderer from 'scratch-render';
import AudioEngine from 'scratch-audio';
import {BitmapAdapter} from '@turbowarp/scratch-svg-renderer';

import {assetMethods, emitCostumeAsset, emitCostumeThumbnail, emitSoundData, emitSoundSamples, getTarget} from './assets.js';
import {connectEvents} from './events.js';
import {createStorage, defaultProject, initialProject, loadProjectId, loadProjectUrl} from './projects.js';
import {connectStage} from './stage.js';
import {VideoProvider} from './video-provider.js';

function decodeBlockEvent(event) {
    const data = {...event};
    if (typeof data.xml === 'string') {
        const xml = new DOMParser().parseFromString(data.xml, 'application/xml');
        if (xml.querySelector('parsererror')) throw new Error('Invalid Blockly event XML');
        data.xml = xml.documentElement;
        // VM's adapter reads a block's outerHTML. Accept the standard Blockly
        // workspace wrapper when it contains the single created root block.
        if (data.xml.localName === 'xml' && data.xml.childElementCount === 1) {
            data.xml = data.xml.firstElementChild;
        }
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

function download(blob, title) {
    const link = document.createElement('a');
    const url = URL.createObjectURL(blob);
    link.href = url;
    link.download = /\.sb3$/i.test(title) ? title : `${title}.sb3`;
    document.body.append(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export function createHost(editorCanvas) {
    let events = [];
    let onEvents;
    let operations = Promise.resolve();
    let title = 'Project';

    function emit(type, data) {
        const wasEmpty = events.length === 0;
        events.push({type, ...data});
        if (wasEmpty) onEvents?.();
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
    const renderer = new Renderer(canvas, -240, 240, -180, 180);
    vm.setStageSize(480, 360);
    vm.attachRenderer(renderer);
    vm.attachV2BitmapAdapter(new BitmapAdapter());
    vm.setVideoProvider(new VideoProvider());
    try {
        vm.attachAudioEngine(new AudioEngine());
    } catch (error) {
        reportError(error, 'Audio initialization');
    }
    for (const font of ['Helvetica Neue', 'Helvetica', 'Arial']) vm.runtime.fontManager.restrictFont(font);
    vm.runtime.fontManager.on('change', () => {
        const fonts = vm.runtime.fontManager.getFonts().map(({name, family, data}) => ({
            name, family, data: data ? Buffer.from(data).toString('base64') : null
        }));
        emit('costumeFontsChanged', {fonts});
    });
    vm.setLocale('en', {});
    vm.setInEditor(true);
    vm.initialized = true;
    renderer.draw();

    const stage = connectStage(vm, editorCanvas);
    const updateToolbox = connectEvents(vm, stage, emit, reportError);
    const file = document.getElementById('project-file');
    file.addEventListener('change', event => {
        const selected = event.target.files[0];
        file.value = '';
        if (selected) enqueue(async () => loadProject(await selected.arrayBuffer(),
            selected.name.replace(/\.sb[23]?$/i, '')), 'Load project file');
    });

    vm.setFramerate(30);
    vm.setInterpolation(false);
    vm.setCompilerOptions({enabled: true, warpTimer: false});
    vm.setRuntimeOptions({maxClones: 300, miscLimits: true, fencing: true});
    renderer.setUseHighQualityRender(false);

    async function loadProject(data, nextTitle = 'Project') {
        stage.finishPress();
        vm.quit();
        try {
            await vm.loadProject(data);
            title = nextTitle;
            renderer.draw();
            emit('projectLoaded');
        } finally {
            vm.start();
        }
    }

    async function saveProject(filename = title) {
        const blob = await vm.saveProjectSb3();
        download(blob, filename || 'Project');
        emit('projectSaved', {bytes: Array.from(new Uint8Array(await blob.arrayBuffer()))});
    }

    function dispatchBlock(event, listener = event.listener ?? 'workspace') {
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

    const raw = {
        ...assetMethods(vm),
        loadProjectFile: () => file.click(),
        loadDefaultProject: () => loadProject(defaultProject),
        saveProject,
        setProjectTitle: next => { title = next; },
        setCompilerOptions: options => vm.setCompilerOptions(options),
        setRuntimeOptions: options => vm.setRuntimeOptions(options.maxClones === null ?
            {...options, maxClones: Infinity} : options),
        setStageSize: (width, height) => vm.setStageSize(width, height),
        'renderer.setUseHighQualityRender': enabled => renderer.setUseHighQualityRender(enabled),
        setEditorDragStyle: enabled => {
            stage.setEditorDragStyle(enabled);
            window.rustwarpHost.addons?.setEditorMode?.(enabled);
        },
        getBlocksXML: id => updateToolbox(id == null ? vm.editingTarget : getTarget(vm, id)),
        getBlocksJSON: id => updateToolbox(id == null ? vm.editingTarget : getTarget(vm, id)),
        getCostumeThumbnail: request => emitCostumeThumbnail(vm, emit, request),
        getSoundBuffer: (index, id) => emitSoundData(vm, emit, index, id),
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
            await vm.shareBlocksToTarget(blocks, target, source);
            vm.refreshWorkspace();
        },
        addSprite: input => vm.addSprite(Array.isArray(input) ? Uint8Array.from(input) : input),
        duplicateSprite: id => vm.duplicateSprite(id),
        deleteSprite: id => vm.deleteSprite(id),
        renameSprite: (id, name) => vm.renameSprite(id, name),
        reorderTarget: (from, to) => vm.reorderTarget(from, to),
        postSpriteInfo: data => vm.postSpriteInfo(data),
        setCostume: (value, id) => {
            const target = getTarget(vm, id);
            const index = typeof value === 'object' ? value.index : value;
            target.setCostume(index);
            vm.emitTargetsUpdate();
        },
        reorderCostume: (...args) => vm.reorderCostume(...args),
        reorderSound: (...args) => vm.reorderSound(...args),
        setVariableValue: (...args) => vm.setVariableValue(...args),
    };

    const rawObjects = {
        addSound: raw.addSound,
        updateSoundBuffer: raw.updateSoundBuffer,
        'tw.newProject': raw.loadDefaultProject,
        'tw.setProjectTitle': ({title}) => raw.setProjectTitle(title),
        'tw.setLocale': ({locale}) => vm.setLocale(locale, {}),
    };

    const commands = {
        greenFlag: () => vm.greenFlag(),
        stopAll: () => {
            stage.finishPress();
            vm.stopAll();
        },
        setEditingTarget: ({id}) => vm.setEditingTarget(getTarget(vm, id).id),
        loadProject: ({bytes}) => loadProject(Uint8Array.from(bytes)),
        loadProjectUrl: async ({url}) => loadProject(await loadProjectUrl(url)),
        loadProjectId: async ({id}) => loadProject(await loadProjectId(id)),
        saveProject: () => saveProject(),
        setTurboMode: ({enabled}) => vm.setTurboMode(enabled),
        setFramerate: ({fps}) => vm.setFramerate(fps),
        setInterpolation: ({enabled}) => vm.setInterpolation(enabled),
        setHighQualityPen: ({enabled}) => renderer.setUseHighQualityRender(enabled),
        setStageSize: ({width, height}) => vm.setStageSize(width, height),
        blockEvent: ({json}) => dispatchBlock(JSON.parse(json)),
        getToolbox: ({target}) => raw.getBlocksXML(target),
        getCostumeAsset: command => emitCostumeAsset(vm, emit, command),
        getCostumeThumbnail: command => emitCostumeThumbnail(vm, emit, command),
        getSoundSamples: command => emitSoundSamples(vm, emit, command),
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
                if (command.type === 'raw' && command.method === 'loadProjectFile') {
                    // Keep opening the picker within the current user gesture.
                    commands.raw(command);
                } else {
                    const name = command.type === 'raw' ? command.method : command.type;
                    enqueue(() => commands[command.type](command), name);
                }
            } catch (error) {
                reportError(error, 'Invalid command');
            }
        },
        poll() {
            const pending = events;
            events = [];
            return JSON.stringify(pending);
        },
        setStageRect(json) {
            const rect = JSON.parse(json);
            if (rect === null || (Array.isArray(rect) && rect.length === 4 && rect.every(Number.isFinite))) {
                stage.setRect(rect);
            }
        },
        setEventCallback(callback) {
            onEvents = callback;
            if (events.length) onEvents();
        },
    };

    return {
        vm,
        start() {
            const initial = enqueue(async () => loadProject(await initialProject()), 'Load initial project');
            window.addEventListener('hashchange', () => {
                if (/^#\d+(?:\?|$)/.test(location.hash)) {
                    enqueue(async () => loadProject(await loadProjectId(location.hash)), 'Load project ID');
                }
            });
            return initial;
        },
    };
}
