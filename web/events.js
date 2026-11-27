import {encodeWorkspaceBinary, frameWorkspaceBinary} from './workspace-binary.js';

const finite = (value, fallback) => Number.isFinite(value) ? value : fallback;

function costumeInfo(costume) {
    return {
        name: costume.name,
        asset_id: costume.assetId ?? '',
        data_format: costume.dataFormat ?? '',
        bitmap_resolution: finite(costume.bitmapResolution, 1),
        rotation_center_x: finite(costume.rotationCenterX, 0),
        rotation_center_y: finite(costume.rotationCenterY, 0),
        size: costume.size?.length === 2 && costume.size.every(Number.isFinite) ? Array.from(costume.size) : null,
    };
}

function soundInfo(sound) {
    return {
        name: sound.name,
        asset_id: sound.assetId ?? '',
        data_format: sound.dataFormat ?? '',
        rate: finite(sound.rate, 0),
        sample_count: finite(sound.sampleCount, 0),
    };
}

function targetInfo(target) {
    return {
        id: target.id,
        name: target.name,
        is_stage: target.isStage,
        x: finite(target.x, 0),
        y: finite(target.y, 0),
        size: finite(target.size, 100),
        direction: finite(target.direction, 90),
        visible: target.visible ?? true,
        draggable: target.draggable ?? false,
        rotation_style: target.rotationStyle ?? 'all around',
        current_costume: target.currentCostume,
        costumes: target.costumes.map(costumeInfo),
        sounds: target.sounds.map(soundInfo),
    };
}

export function connectEvents(vm, stage, emit, reportError, emitBinary) {
    const runtime = vm.runtime;
    let cachedBlocksJson = null;
    const encodedWorkspaceCache = new Map();
    const getBlocksJson = () => {
        if (cachedBlocksJson === null) {
            cachedBlocksJson = JSON.stringify(runtime.getBlocksJSON());
        }
        return cachedBlocksJson;
    };
    const updateToolbox = (target = vm.editingTarget) => emit('toolboxUpdate', {
        target: target?.id ?? null,
        xml: runtime.getBlocksXML(target).map(category => category.xml).join(''),
        blocks_json: getBlocksJson(),
    });

    vm.on('targetsUpdate', ({targetList, editingTarget}) => emit('targetsUpdate', {
        targets: targetList.map(targetInfo),
        editing_target: editingTarget,
    }));

    // Fast binary workspace bridge: bypasses multi-megabyte XML string generation &
    // JSON escaping unless external listeners are explicitly attached to `workspaceUpdate`.
    const origEmitWorkspaceUpdate = vm.emitWorkspaceUpdate.bind(vm);
    vm.emitWorkspaceUpdate = function fastEmitWorkspaceUpdate() {
        const stageTarget = runtime.getTargetForStage();
        if (stageTarget?.variables) {
            const unused = new Set();
            for (const varId in stageTarget.variables) {
                if (stageTarget.variables[varId]?.type === 'broadcast_msg') {
                    unused.add(varId);
                }
            }
            if (unused.size > 0) {
                const targets = runtime.targets;
                for (let i = 0; i < targets.length && unused.size > 0; i++) {
                    const blocks = targets[i].blocks._blocks;
                    for (const blockId in blocks) {
                        const field = blocks[blockId].fields?.BROADCAST_OPTION;
                        if (field) {
                            unused.delete(field.id);
                            if (unused.size === 0) break;
                        }
                    }
                }
                if (unused.size > 0) {
                    encodedWorkspaceCache.clear();
                    for (const id of unused) {
                        delete stageTarget.variables[id];
                    }
                }
            }
        }
        if (vm.editingTarget) {
            if (emitBinary) {
                const targetId = vm.editingTarget.id;
                let frame = encodedWorkspaceCache.get(targetId);
                if (!frame) {
                    const blob = encodeWorkspaceBinary(vm);
                    if (blob) {
                        frame = frameWorkspaceBinary(targetId, blob);
                        encodedWorkspaceCache.set(targetId, frame);
                    }
                }
                if (frame) {
                    emitBinary(frame);
                }
            }
            updateToolbox();
        }
        if (vm.listenerCount('workspaceUpdate') > 0) {
            origEmitWorkspaceUpdate();
        }
    };

    vm.on('PROJECT_CHANGED', () => {
        encodedWorkspaceCache.clear();
        emit('projectChanged');
    });
    vm.on('PROJECT_RUN_START', () => emit('runningChanged', {running: true}));
    vm.on('PROJECT_RUN_STOP', () => emit('runningChanged', {running: false}));
    vm.on('TURBO_MODE_ON', () => emit('turboModeChanged', {enabled: true}));
    vm.on('TURBO_MODE_OFF', () => emit('turboModeChanged', {enabled: false}));
    vm.on('FRAMERATE_CHANGED', fps => emit('framerateChanged', {fps}));
    vm.on('INTERPOLATION_CHANGED', enabled => emit('interpolationChanged', {enabled}));
    vm.on('STAGE_SIZE_CHANGED', (width, height) => {
        stage.resizeMonitors();
        emit('stageSizeChanged', {width, height});
    });
    vm.on('RUNTIME_OPTIONS_CHANGED', options => emit('runtimeOptionsChanged', {
        fencing: options.fencing,
        misc_limits: options.miscLimits,
        max_clones: Number.isFinite(options.maxClones) ? options.maxClones : null,
    }));
    vm.on('COMPILER_OPTIONS_CHANGED', options => emit('compilerOptionsChanged', {
        enabled: options.enabled,
        warp_timer: options.warpTimer,
    }));
    vm.renderer.on('UseHighQualityRenderChanged', enabled => emit('highQualityPenChanged', {enabled}));

    const updateExtension = type => category => {
        cachedBlocksJson = null;
        encodedWorkspaceCache.clear();
        emit(type, {id: category.id, category_json: JSON.stringify(category)});
        updateToolbox();
    };
    vm.on('EXTENSION_ADDED', updateExtension('extensionAdded'));
    vm.on('BLOCKSINFO_UPDATE', updateExtension('blocksInfoUpdate'));
    runtime.on('TOOLBOX_EXTENSIONS_NEED_UPDATE', () => {
        cachedBlocksJson = null;
        encodedWorkspaceCache.clear();
        updateToolbox();
    });
    runtime.on('PROJECT_LOADED', () => {
        cachedBlocksJson = null;
        encodedWorkspaceCache.clear();
    });
    vm.on('MONITORS_UPDATE', monitorMap => {
        const monitors = monitorMap.values().map(monitor => ({...monitor}));
        stage.updateMonitors(monitors);
        emit('monitorsUpdate', {monitors_json: JSON.stringify(monitors)});
    });

    for (const [name, type, active] of [
        ['SCRIPT_GLOW_ON', 'scriptGlow', true],
        ['SCRIPT_GLOW_OFF', 'scriptGlow', false],
        ['BLOCK_GLOW_ON', 'blockGlow', true],
        ['BLOCK_GLOW_OFF', 'blockGlow', false],
    ]) {
        vm.on(name, ({id}) => emit(type, {id, active}));
    }
    vm.on('VISUAL_REPORT', ({id, value}) => emit('visualReport', {id, value: String(value)}));
    vm.on('COMPILE_ERROR', (target, error) => {
        if (!String(error).includes('Script explicitly disables compilation')) {
            reportError(error, `Compile error in ${target.getName()}`);
        }
    });
    for (const name of ['error', 'RUNTIME_ERROR', 'PERIPHERAL_REQUEST_ERROR']) {
        runtime.on(name, error => reportError(error, name));
    }
    runtime.on('PERIPHERAL_CONNECTION_LOST_ERROR', data => {
        const extensionId = data?.extensionId ?? '';
        if (extensionId) emit('peripheralConnectionLost', {extension_id: extensionId});
        else reportError(data?.message ?? data, 'PERIPHERAL_CONNECTION_LOST_ERROR');
    });

    return updateToolbox;
}
