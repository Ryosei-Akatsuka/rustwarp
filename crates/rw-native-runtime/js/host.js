// Headless RustWarp host bridge inside V8.
// Wires TurboWarp's scratch-vm to rw_core::Command / rw_core::Event JSON messages.
// Licensed under GPL-3.0-only (RustWarp).
(function initNativeHost(g) {
    'use strict';

    const VirtualMachine = g.VirtualMachine;
    const ScratchStorage = g.ScratchStorage;
    if (!VirtualMachine) {
        throw new Error('VirtualMachine global not loaded before host.js');
    }

    const finite = (value, fallback) => (Number.isFinite(value) ? value : fallback);

    function costumeInfo(costume) {
        return {
            name: costume.name,
            asset_id: costume.assetId ?? '',
            data_format: costume.dataFormat ?? '',
            bitmap_resolution: finite(costume.bitmapResolution, 1),
            rotation_center_x: finite(costume.rotationCenterX, 0),
            rotation_center_y: finite(costume.rotationCenterY, 0),
            size: costume.size?.length === 2 && costume.size.every(Number.isFinite)
                ? Array.from(costume.size)
                : null,
        };
    }

    function soundInfo(sound) {
        return {
            name: sound.name,
            asset_id: sound.assetId ?? '',
            sound_id: sound.soundId ?? '',
            data_format: sound.dataFormat ?? '',
            rate: finite(sound.rate, 0),
            sample_count: finite(sound.sampleCount, 0),
        };
    }

    function targetInfo(target) {
        const vars = target.variables ? Object.values(target.variables) : [];
        const costumes = target.costumes || target.sprite?.costumes || [];
        const sounds = target.sounds || target.sprite?.sounds || [];
        const name = typeof target.getName === 'function' ? target.getName() : (target.name ?? '');
        return {
            id: target.id,
            name,
            is_stage: Boolean(target.isStage),
            x: finite(target.x, 0),
            y: finite(target.y, 0),
            size: finite(target.size, 100),
            direction: finite(target.direction, 90),
            visible: target.visible ?? true,
            draggable: target.draggable ?? false,
            rotation_style: target.rotationStyle ?? 'all around',
            current_costume: target.currentCostume | 0,
            costumes: costumes.map(costumeInfo),
            sounds: sounds.map(soundInfo),
            variables: vars.map(v => ({
                id: String(v.id ?? ''),
                name: String(v.name ?? ''),
                kind: String(v.type ?? ''),
                is_cloud: Boolean(v.isCloud),
            })),
        };
    }

    function emit(type, data) {
        g.__rw_emit(JSON.stringify({type, ...data}));
    }

    const vm = new VirtualMachine();
    vm.setCompatibilityMode(true);
    vm.setCompilerOptions({enabled: true, warpTimer: false});
    vm.runtime.cloudOptions.limit = Infinity;

    const storage = new ScratchStorage();
    vm.attachStorage(storage);

    const renderer = new g.__rw_RustStageRenderer();
    vm.setStageSize(480, 360);
    vm.attachRenderer(renderer);
    const audio = new g.__rw_NativeAudioEngine();
    vm.attachAudioEngine(audio);
    vm.attachV2BitmapAdapter(new g.__rw_HeadlessBitmapAdapter());

    const runtime = vm.runtime;
    g.__rw_install_extensions(vm);
    runtime.on('PROJECT_STOP_ALL', () => audio.stopAllSounds());
    runtime.on('AFTER_EXECUTE', () => audio.pollVoices());
    runtime.on('RUNTIME_OPTIONS_CHANGED', options => {
        g.__rw_audio_set_misc_limits(options.miscLimits !== false);
    });
    runtime.on('targetWasRemoved', target => audio.stopTargetSounds(target.id));

    // -------------------------------------------------------------------------
    // Connect scratch-vm events -> rw_core::Event
    // -------------------------------------------------------------------------
    vm.on('targetsUpdate', ({targetList, editingTarget}) => {
        emit('targetsUpdate', {
            targets: targetList.map(targetInfo),
            editing_target: editingTarget ?? null,
        });
    });

    vm.on('workspaceUpdate', ({xml}) => {
        if (vm.editingTarget) {
            emit('workspaceUpdate', {
                target: vm.editingTarget.id,
                xml: xml || '',
            });
        }
    });

    vm.on('PROJECT_CHANGED', () => emit('projectChanged'));
    vm.on('PROJECT_RUN_START', () => emit('runningChanged', {running: true}));
    vm.on('PROJECT_RUN_STOP', () => {
        vm.emitTargetsUpdate(false);
        emit('runningChanged', {running: false});
    });
    vm.on('TURBO_MODE_ON', () => emit('turboModeChanged', {enabled: true}));
    vm.on('TURBO_MODE_OFF', () => emit('turboModeChanged', {enabled: false}));
    vm.on('FRAMERATE_CHANGED', fps => emit('framerateChanged', {fps}));
    vm.on('INTERPOLATION_CHANGED', enabled => emit('interpolationChanged', {enabled: Boolean(enabled)}));
    vm.on('STAGE_SIZE_CHANGED', (width, height) => emit('stageSizeChanged', {width, height}));
    vm.on('RUNTIME_OPTIONS_CHANGED', options => emit('runtimeOptionsChanged', {
        fencing: options.fencing !== false,
        misc_limits: options.miscLimits !== false,
        max_clones: Number.isFinite(options.maxClones) ? options.maxClones : null,
    }));
    vm.on('COMPILER_OPTIONS_CHANGED', options => emit('compilerOptionsChanged', {
        enabled: options.enabled !== false,
        warp_timer: Boolean(options.warpTimer),
    }));
    renderer.on('UseHighQualityRenderChanged', enabled => emit('highQualityPenChanged', {enabled}));

    vm.on('MONITORS_UPDATE', monitorMap => {
        const monitors = [];
        for (const m of monitorMap.values()) {
            monitors.push({
                id: m.id,
                opcode: m.opcode,
                visible: Boolean(m.visible),
                value: m.value,
                spriteName: m.spriteName ?? null,
                params: m.params ?? {},
            });
        }
        emit('monitorsUpdate', {monitors_json: JSON.stringify(monitors)});
    });

    vm.on('SCRIPT_GLOW_ON', ({id}) => emit('scriptGlow', {id, active: true}));
    vm.on('SCRIPT_GLOW_OFF', ({id}) => emit('scriptGlow', {id, active: false}));
    vm.on('BLOCK_GLOW_ON', ({id}) => emit('blockGlow', {id, active: true}));
    vm.on('BLOCK_GLOW_OFF', ({id}) => emit('blockGlow', {id, active: false}));
    vm.on('VISUAL_REPORT', ({id, value}) => emit('visualReport', {id, value: String(value)}));
    vm.on('COMPILE_ERROR', (target, error) => {
        const msg = String(error);
        if (msg.includes('Script explicitly disables compilation')) return;
        emit('compileError', {sprite: target?.getName?.() ?? 'Stage', error: msg});
    });
    runtime.on('RUNTIME_STARTED', () => emit('clearCompileErrors'));

    // -------------------------------------------------------------------------
    // Project load state tracking (for synchronous load_project_sync)
    // -------------------------------------------------------------------------
    let loadPending = false;
    let lastLoadError = null;

    function loadProjectBytes(uint8Array) {
        loadPending = true;
        lastLoadError = null;
        emit('projectLoadStart', {creating: false});
        return vm.loadProject(uint8Array).then(() => {
            loadPending = false;
            vm.emitTargetsUpdate(false);
            emit('projectLoaded');
            emit('projectLoadEnd');
        }).catch(err => {
            loadPending = false;
            const msg = String(err?.message ?? err);
            lastLoadError = msg;
            emit('projectLoadError', {kind: 'invalid', message: msg, more_url: null});
            emit('projectLoadEnd');
        });
    }

    function getTarget(id) {
        if (id == null) return vm.editingTarget;
        return runtime.getTargetById(id) || runtime.getSpriteTargetByName(id) || null;
    }

    // -------------------------------------------------------------------------
    // Command dispatch (matches rw_core::Command serde tags)
    // -------------------------------------------------------------------------
    const rawHandlers = {
        renameSprite(id, name) {
            vm.renameSprite(id, name);
            vm.emitTargetsUpdate(false);
        },
        postSpriteInfo(data) {
            vm.postSpriteInfo(data);
            vm.emitTargetsUpdate(false);
        },
        setTargetPosition(id, x, y) {
            const target = getTarget(id);
            if (!target) throw new Error(`Target not found: ${id}`);
            target.setXY(Number(x), Number(y));
            vm.emitTargetsUpdate(false);
        },
        keyDown(key) {
            vm.postIOData('keyboard', {key: String(key), isDown: true});
        },
        keyUp(key) {
            vm.postIOData('keyboard', {key: String(key), isDown: false});
        },
        postIOData(device, data) {
            vm.postIOData(device, data);
        },
        setCompilerOptions(options) {
            vm.setCompilerOptions(options);
        },
        setRuntimeOptions(options) {
            vm.setRuntimeOptions(options);
        },
        setVariableValue(targetId, variableId, value) {
            vm.setVariableValue(targetId, variableId, value);
        },
        precompile() {
            if (typeof runtime.precompile === 'function') {
                runtime.precompile();
            }
        },
    };

    function handleCommand(cmd) {
        switch (cmd.type) {
        case 'greenFlag':
            vm.greenFlag();
            break;
        case 'stopAll':
            vm.stopAll();
            break;
        case 'setEditingTarget': {
            const t = getTarget(cmd.id);
            if (!t) throw new Error(`Target not found: ${cmd.id}`);
            vm.setEditingTarget(t.id);
            break;
        }
        case 'loadProject':
            loadProjectBytes(Uint8Array.from(cmd.bytes));
            break;
        case 'saveProject':
            vm.saveProjectSb3('uint8array').then(bytes => {
                emit('projectSaved', {bytes: Array.from(bytes)});
            }).catch(err => {
                emit('error', {message: String(err?.message ?? err), operation: 'saveProject'});
            });
            break;
        case 'setTurboMode':
            vm.setTurboMode(Boolean(cmd.enabled));
            break;
        case 'setFramerate':
            vm.setFramerate(Number(cmd.fps));
            break;
        case 'setInterpolation':
            vm.setInterpolation(Boolean(cmd.enabled));
            break;
        case 'setHighQualityPen':
            renderer.setUseHighQualityRender(Boolean(cmd.enabled));
            break;
        case 'setStageSize':
            vm.setStageSize(Number(cmd.width), Number(cmd.height));
            break;
        case 'getToolbox': {
            const target = getTarget(cmd.target);
            emit('toolboxUpdate', {
                target: target?.id ?? null,
                xml: runtime.getBlocksXML(target).map(c => c.xml).join(''),
                blocks_json: JSON.stringify(runtime.getBlocksJSON()),
            });
            break;
        }
        case 'raw': {
            const args = JSON.parse(cmd.args_json);
            if (!Object.hasOwn(rawHandlers, cmd.method)) {
                throw new Error(`Unknown native runtime method: ${cmd.method}`);
            }
            if (Array.isArray(args)) {
                rawHandlers[cmd.method](...args);
            } else {
                rawHandlers[cmd.method](args);
            }
            break;
        }
        default:
            emit('error', {
                message: `Unsupported command in Stage 1 headless native runtime: ${cmd.type}`,
                operation: cmd.type,
            });
        }
    }

    // -------------------------------------------------------------------------
    // Exported host entry points invoked from Rust (isolate.rs)
    // -------------------------------------------------------------------------
    g.__rw_vm = vm;
    g.__rw_host = {
        sendJson(json) {
            try {
                handleCommand(JSON.parse(json));
            } catch (err) {
                emit('error', {message: String(err?.message ?? err), operation: 'send'});
            }
        },
        loadProjectBytes(bytes) {
            loadProjectBytes(bytes);
        },
        isLoadPending() {
            return loadPending;
        },
        lastLoadError() {
            return lastLoadError;
        },
        step() {
            runtime._step();
            renderer.flushBatch();
            return runtime.threads.length;
        },
        stepN(count) {
            const n = count | 0;
            for (let i = 0; i < n; i++) {
                runtime._step();
            }
            renderer.flushBatch();
            vm.emitTargetsUpdate(false);
            return runtime.threads.length;
        },
        flushRendererBatch() {
            return renderer.flushBatch();
        },
        emitTargetsSnapshot() {
            vm.emitTargetsUpdate(false);
        },
        activeThreadCount() {
            return runtime.threads.length;
        },
        compilerEnabled() {
            return Boolean(runtime.compilerOptions?.enabled);
        },
        getVariableJson(targetNameOrId, variableName) {
            const target = targetNameOrId
                ? (runtime.getTargetById(targetNameOrId) || runtime.getSpriteTargetByName(targetNameOrId))
                : runtime.getTargetForStage();
            if (!target) return 'null';
            const variable = target.lookupVariableByNameAndType(variableName, '')
                || target.lookupVariableByNameAndType(variableName, 'list');
            if (!variable) return 'null';
            return JSON.stringify(variable.value);
        },
        getTargetJson(targetNameOrId) {
            const target = getTarget(targetNameOrId);
            return target ? JSON.stringify(targetInfo(target)) : 'null';
        },
        evalJson(expr) {
            const fn = new Function('vm', 'runtime', `return (${expr});`);
            const val = fn(vm, runtime);
            return JSON.stringify(val === undefined ? null : val);
        },
    };
})(globalThis);
