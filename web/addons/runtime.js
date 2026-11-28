// SPDX-License-Identifier: GPL-3.0-only
import * as pause from "./upstream/addons/debugger/module.js";
import * as volume from "./upstream/addons/vol-slider/module.js";

const FOLDER_DIVIDER = "//";
const RESERVED_SPRITE_NAMES = ["_mouse_", "_stage_", "_edge_", "_myself_", "_random_"];

export function getFolderFromName(name) {
    if (typeof name !== "string") return null;
    const idx = name.indexOf(FOLDER_DIVIDER);
    if (idx <= 0) return null;
    return name.slice(0, idx);
}

export function getNameWithoutFolder(name) {
    if (typeof name !== "string") return "";
    const idx = name.indexOf(FOLDER_DIVIDER);
    if (idx <= 0) return name;
    return name.slice(idx + FOLDER_DIVIDER.length);
}

export function ensureNotReservedSpriteName(name) {
    if (name === "" || RESERVED_SPRITE_NAMES.includes(name)) return `${name}2`;
    return name;
}

export function setFolderOfName(name, folder, isSprite = false) {
    const base = getNameWithoutFolder(name);
    const next = folder ? `${folder}${FOLDER_DIVIDER}${base}` : base;
    return isSprite ? ensureNotReservedSpriteName(next) : next;
}

// Groups items sharing the same folder contiguously at the first occurrence of each folder,
// preserving relative order (exact port of folders/userscript.js:fixOrderOfItemsInFolders).
export function fixOrderOfItemsInFolders(items, getName) {
    const buckets = new Map();
    const order = [];
    for (const item of items) {
        const folder = getFolderFromName(getName(item));
        if (folder === null) {
            order.push({ folder: null, item });
        } else {
            let bucket = buckets.get(folder);
            if (!bucket) {
                bucket = [];
                buckets.set(folder, bucket);
                order.push({ folder, bucket });
            }
            bucket.push(item);
        }
    }
    const result = [];
    for (const entry of order) {
        if (entry.folder === null) result.push(entry.item);
        else result.push(...entry.bucket);
    }
    return result;
}

export function installEditorRuntime(vm, host) {
    const runtime = vm.runtime;
    let generation = 0;
    let currentSpriteFolder = null;
    let currentAssetFolder = null;
    let foldersAddon = null;
    let gamepad = null;
    let gamepadComment;
    let storeGamepad;
    let cursor = null;
    let connected = false;
    let blockCount = 0;
    let pauseReady = false;
    let audioReady = false;
    let executingBlocks = [];
    let ownedFullscreen = false;
    let fullscreenExit = 0;
    const logs = [];
    const broadcastUndo = new Map();
    let nextBroadcastUndo = 0;
    let debuggerAddon = null;
    let timers = Object.create(null);
    let lastTimerLabel = null;
    const renderTimes = [];
    const perfFps = [];
    const perfClones = [];
    let lastPerfUpdate = performance.now();
    let pauseStartTime = null;

    function resetPerf() {
        renderTimes.length = 0;
        perfFps.length = 0;
        perfClones.length = 0;
        lastPerfUpdate = performance.now();
        pauseStartTime = null;
    }

    function clearTimers() {
        timers = Object.create(null);
        lastTimerLabel = null;
    }

    function startTimer(label, targetId, targetName, blockId) {
        const raw = Object.is(label, -0) ? "-0" : String(label ?? "");
        const isEmpty = raw === "";
        const key = isEmpty ? "__empty_timer__" : raw;
        const now = performance.now();
        if (lastTimerLabel !== null && debuggerAddon?.settings.get("auto_stop_timing")) {
            stopTimer(lastTimerLabel, now);
            lastTimerLabel = null;
        }
        if (timers[key]) {
            timers[key].startTime = now;
            timers[key].callCount += 1;
            timers[key].isActive = true;
        } else {
            timers[key] = {
                startTime: now,
                totalTime: 0,
                callCount: 1,
                target: targetId || "",
                targetName: targetName || "",
                block: blockId || "",
                idx: Object.keys(timers).length,
                isActive: true,
                displayLabel: isEmpty ? "" : raw,
            };
        }
        lastTimerLabel = key;
    }

    function stopTimer(label, now = performance.now()) {
        const raw = Object.is(label, -0) ? "-0" : String(label ?? "");
        const key = raw === "" ? "__empty_timer__" : raw;
        const entry = timers[key];
        if (entry && entry.isActive) {
            entry.totalTime += now - entry.startTime;
            entry.isActive = false;
        }
        if (key === lastTimerLabel) lastTimerLabel = null;
    }

    runtime.on("PROJECT_LOADED", () => {
        if (pauseReady && pause.isPaused()) pause.setPaused(false);
        generation++;
        broadcastUndo.clear();
        logs.length = 0;
        clearTimers();
        resetPerf();
        executingBlocks = [];
        lastPollSig = null;
        host?.notify?.();
    });
    globalThis.document?.addEventListener("fullscreenchange", () => {
        if (ownedFullscreen && !document.fullscreenElement) {
            ownedFullscreen = false;
            fullscreenExit++;
            host?.notify?.();
        }
    });

    function refreshProject() {
        for (const blocks of new Set(runtime.targets.map(target => target.blocks))) {
            blocks.resetCache();
        }
        runtime.emitProjectChanged();
        vm.emitWorkspaceUpdate();
    }

    function renameBroadcast(id, name) {
        const stage = runtime.getTargetForStage();
        const source = stage?.variables[id];
        const trimmed = name.trim();
        if (!trimmed || source?.type !== "broadcast_msg" || trimmed === source.name) return false;
        const existing = Object.values(stage.variables).find(
            variable => variable.id !== id && variable.type === "broadcast_msg" &&
                variable.name.toLowerCase() === trimmed.toLowerCase()
        );
        const fields = [];
        for (const blocks of new Set(runtime.targets.map(target => target.blocks))) {
            for (const block of Object.values(blocks._blocks)) {
                const field = block.fields?.BROADCAST_OPTION;
                if (field?.id === id) fields.push([field, field.value]);
            }
        }
        const oldName = source.name;
        const oldValue = source.value;
        const token = ++nextBroadcastUndo;
        const apply = redo => {
            if (existing) {
                if (redo) delete stage.variables[id];
                else stage.variables[id] = source;
            } else {
                source.name = redo ? trimmed : oldName;
                source.value = redo ? trimmed : oldValue;
            }
            for (const [field, oldFieldValue] of fields) {
                field.id = redo && existing ? existing.id : id;
                field.value = redo ? existing?.name ?? trimmed : oldFieldValue;
            }
            refreshProject();
        };
        broadcastUndo.set(token, apply);
        apply(true);
        return token;
    }

    function invoke(method, json) {
        let args = {};
        if (typeof json === "string" && json.length > 0) {
            try {
                args = JSON.parse(json) ?? {};
            } catch (error) {
                console.error(`[RustWarp] Invalid addon invoke payload for ${method}:`, error);
                return false;
            }
        }
        switch (method) {
        case "togglePause":
            if (pauseReady) {
                pause.setPaused(!pause.isPaused());
                host?.notify?.();
            }
            break;
        case "singleStep":
            if (pauseReady && pause.isPaused()) {
                pause.singleStep();
                host?.notify?.();
            }
            break;
        case "toggleMute":
            if (audioReady) {
                volume.setMuted(!volume.isMuted());
                host?.notify?.();
            }
            break;
        case "setVolume":
            if (audioReady) {
                const next = Math.max(0, Math.min(1, Number(args.value) || 0));
                volume.setVolume(next);
                if (args.commit && next > 0) volume.setUnmutedVolume(next);
                host?.notify?.();
            }
            break;
        case "stageColor":
            return runtime.renderer?.extractColor(args.x, args.y, 20)?.color;
        case "stageColorPatch": {
            const radius = Math.max(1, Math.min(40, Number(args.radius) || 20));
            const res = runtime.renderer?.extractColor(args.x, args.y, radius);
            if (!res) return null;
            const c = res.color || {r: 0, g: 0, b: 0, a: 0};
            return {
                width: res.width,
                height: res.height,
                rgba: [c.r, c.g, c.b, c.a],
                pixels: Array.from(res.data),
            };
        }
        case "moveSpriteToFront": {
            const target = runtime.getTargetById(args.target);
            if (!target || target.isStage) return false;
            target.goToFront();
            runtime.emitProjectChanged();
            return true;
        }
        case "browserFullscreen":
            if (args.enabled && !document.fullscreenElement && document.documentElement.requestFullscreen) {
                document.documentElement.requestFullscreen().then(() => { ownedFullscreen = true; }).catch(() => {});
            } else if (!args.enabled && ownedFullscreen && document.fullscreenElement) {
                ownedFullscreen = false;
                document.exitFullscreen().catch(() => {});
            }
            return true;
        case "renameBroadcast":
            return renameBroadcast(args.id, args.name);
        case "setBroadcastRedo": {
            const undo = broadcastUndo.get(args.token);
            if (undo) undo(args.redo);
            return Boolean(undo);
        }
        case "moveAsset": {
            const target = runtime.getTargetById(args.target);
            if (!target) return false;
            if (args.sound) target.reorderSound(args.index, args.end ? Infinity : 0);
            else target.reorderCostume(args.index, args.end ? Infinity : 0);
            vm.emitTargetsUpdate();
            runtime.emitProjectChanged();
            return true;
        }
        case "clearDebugger":
            logs.length = 0;
            lastPollSig = null;
            host?.notify?.();
            break;
        case "clearDebuggerTimers":
            clearTimers();
            lastPollSig = null;
            host?.notify?.();
            break;
        case "exportDebuggerLogs": {
            const text = logs.map(entry => {
                const prefix = `[${entry.kind}]${entry.targetName ? ` (${entry.targetName})` : ""}`;
                const repeat = entry.count > 1 ? ` (x${entry.count})` : "";
                return `${prefix} ${entry.message}${repeat}`;
            }).join("\n");
            if (typeof Blob !== "undefined" && typeof URL !== "undefined" && globalThis.document) {
                const url = URL.createObjectURL(new Blob([text], { type: "text/plain" }));
                const a = document.createElement("a");
                a.href = url;
                a.download = "logs.txt";
                a.click();
                setTimeout(() => URL.revokeObjectURL(url), 1000);
            }
            return true;
        }
        case "resetGamepad":
            gamepad?.resetControls();
            if (gamepadComment?.()) storeGamepad(gamepad.gamepads.get(args.id), true);
            lastPollSig = null;
            host?.notify?.();
            break;
        case "clearGamepad":
            gamepad?.clearControls();
            if (gamepadComment?.()) storeGamepad(gamepad.gamepads.get(args.id), true);
            lastPollSig = null;
            host?.notify?.();
            break;
        case "setGamepadMapping": {
            const controller = gamepad?.gamepads.get(args.id);
            if (!controller) return false;
            const mappings = args.axis ? controller.axesMappings : controller.buttonMappings;
            if (!mappings[args.index]) return false;
            mappings[args.index] = args.mapping;
            if (gamepadComment?.()) storeGamepad(controller, true);
            lastPollSig = null;
            host?.notify?.();
            return true;
        }
        case "storeGamepad":
            storeGamepad?.(gamepad?.gamepads.get(args.id), args.enabled);
            lastPollSig = null;
            host?.notify?.();
            break;
        case "setCurrentFolder":
            if (args.kind === "sprite") {
                currentSpriteFolder = args.folder || null;
            } else {
                currentAssetFolder = args.folder || null;
            }
            break;
        }
    }

    let lastPollSig = null;

    function buildDebuggerThreads() {
        if (!debuggerAddon || debuggerAddon.self.disabled) return [];
        const runningThread = pauseReady ? pause.getRunningThread() : null;
        const out = [];
        for (let i = 0; i < runtime.threads.length; i++) {
            const thread = runtime.threads[i];
            if (!thread || thread.updateMonitor) continue;
            const target = thread.target;
            const original = target && !target.isOriginal ? target.sprite?.clones?.[0] : target;
            const targetId = original?.id || target?.id || "";
            const targetName = target
                ? (target.isOriginal ? target.getName() : `Clone of ${target.getName()}`)
                : "";
            const stack = [];
            if (!thread.isCompiled && Array.isArray(thread.stack)) {
                const blocks = target?.blocks?._blocks;
                for (let j = thread.stack.length - 1; j >= 0; j--) {
                    const blockId = thread.stack[j];
                    if (!blockId) continue;
                    const blk = blocks?.[blockId];
                    stack.push({
                        block: blockId,
                        label: blk?.opcode || blockId,
                    });
                }
            }
            out.push({
                id: i + 1,
                target: targetId,
                targetName,
                isCompiled: Boolean(thread.isCompiled),
                running: thread === runningThread,
                stack,
            });
        }
        return out;
    }

    function buildDebuggerTimers() {
        const now = performance.now();
        return Object.values(timers)
            .sort((a, b) => a.idx - b.idx)
            .map(entry => ({
                label: entry.displayLabel,
                totalTime: entry.isActive ? entry.totalTime + (now - entry.startTime) : entry.totalTime,
                callCount: entry.callCount,
                isActive: entry.isActive,
                target: entry.target,
                targetName: entry.targetName,
                block: entry.block,
            }));
    }

    function buildStatePayload() {
        const mouse = runtime.ioDevices.mouse;
        const maxFps = runtime.frameLoop?.framerate || (runtime.currentStepTime ? Math.round(1000 / runtime.currentStepTime) : 30);
        return JSON.stringify({
            generation,
            paused: pauseReady && pause.isPaused(),
            volume: audioReady ? volume.getVolume() : 1,
            clones: runtime._cloneCounter || 0,
            blockCount,
            executingBlocks,
            fullscreenExit,
            maxClones: Number.isFinite(runtime.runtimeOptions.maxClones) ? runtime.runtimeOptions.maxClones : null,
            mouse: [mouse.getScratchX() || 0, mouse.getScratchY() || 0],
            debugger: logs,
            debuggerState: {
                compilerEnabled: Boolean(runtime.compilerOptions?.enabled),
                threads: buildDebuggerThreads(),
                perfFps,
                perfClones,
                maxFps: maxFps || 30,
                timers: buildDebuggerTimers(),
            },
            gamepad: {
                connected, cursor, stored: Boolean(gamepadComment?.()),
                controllers: [...(gamepad?.gamepads || [])].map(([id, controller]) => ({
                    id, buttons: controller.buttonMappings, axes: controller.axesMappings,
                })),
            },
        });
    }

    function state() {
        return buildStatePayload();
    }

    function pollState() {
        const mouse = runtime.ioDevices.mouse;
        const paused = pauseReady && pause.isPaused();
        const vol = audioReady ? volume.getVolume() : 1;
        const clones = runtime._cloneCounter || 0;
        const maxClones = Number.isFinite(runtime.runtimeOptions.maxClones) ? runtime.runtimeOptions.maxClones : -1;
        const mx = mouse.getScratchX() || 0;
        const my = mouse.getScratchY() || 0;
        const stored = Boolean(gamepadComment?.());
        const gpCount = gamepad?.gamepads?.size || 0;
        const execLen = executingBlocks.length;
        const execSig = execLen > 0 ? executingBlocks.join(',') : '';
        const debuggerActive = Boolean(debuggerAddon && !debuggerAddon.self.disabled);
        const timerCount = Object.keys(timers).length;
        const compilerEnabled = Boolean(runtime.compilerOptions?.enabled);
        const sig = `${generation}|${paused}|${vol}|${clones}|${blockCount}|${execLen}:${execSig}|${fullscreenExit}|${maxClones}|${mx},${my}|${logs.length}|${timerCount}|${perfFps.length}|${compilerEnabled}|${connected}|${cursor}|${stored}|${gpCount}`;
        if (sig === lastPollSig && gpCount === 0 && logs.length === 0 && execLen === 0 && !debuggerActive) {
            return null;
        }
        lastPollSig = sig;
        return buildStatePayload();
    }

    function preparePause(addon) {
        pause.setup(addon);
        pauseReady = true;
    }

    function prepareAudio() {
        volume.setup(vm);
        audioReady = true;
    }

    return {
        invoke,
        state,
        pollState,
        setGamepad(controller, getComment, storeMappings) {
            gamepad = controller;
            gamepadComment = getComment;
            storeGamepad = storeMappings;
        },
        setGamepadConnected(value) { connected = value; lastPollSig = null; host?.notify?.(); },
        setCursor(value) { cursor = value; host?.notify?.(); },
        enableBlockCount(addon) {
            let updateTimer;
            const update = () => {
                if (addon.self.disabled) return;
                const sprites = new Set(runtime.targets.map(target => target.sprite.blocks));
                blockCount = [...sprites].reduce((total, container) => total +
                    Object.values(container._blocks).filter(block => !block.shadow).length, 0);
            };
            const schedule = () => {
                clearTimeout(updateTimer);
                updateTimer = setTimeout(update, 1000);
            };
            update();
            vm.on("PROJECT_CHANGED", schedule);
            runtime.on("PROJECT_LOADED", schedule);
            addon.self.addEventListener("reenabled", update);
        },
        enablePause(addon) {
            preparePause(addon);
            addon.self.addEventListener("disabled", () => pause.setPaused(false));
        },
        enableMute(addon) {
            prepareAudio();
            addon.self.addEventListener("disabled", () => {
                if (volume.isMuted()) volume.setMuted(false);
            });
        },
        enableVolume(addon) {
            prepareAudio();
            const reset = () => volume.setVolume(addon.settings.get("defVol") / 100);
            reset();
            addon.self.addEventListener("disabled", () => volume.setVolume(1));
            addon.self.addEventListener("reenabled", reset);
        },
        enableStepping(addon) {
            const original = runtime._step;
            runtime._step = function (...args) {
                original.apply(this, args);
                if (!addon.self.disabled) {
                    const runningThread = pause.getRunningThread();
                    const active = new Set();
                    for (const thread of this.threads) {
                        if (thread === runningThread || thread.isCompiled || thread.target?.blocks?.forceNoGlow) {
                            continue;
                        }
                        const stack = thread.stack || [];
                        const blocks = thread.target?.blocks?._blocks;
                        for (let i = 0; i < stack.length; i++) {
                            const blockId = stack[i];
                            if (!blockId) continue;
                            // Match upstream editor-stepping/highlighter.js: skip an outer block
                            // only if a block later in its `next` chain is also in `thread.stack`.
                            let hasNextInStack = false;
                            if (blocks) {
                                let cur = blocks[blockId];
                                let hops = 0;
                                while (cur && cur.next && hops++ < 1024) {
                                    if (stack.includes(cur.next)) {
                                        hasNextInStack = true;
                                        break;
                                    }
                                    cur = blocks[cur.next];
                                }
                            }
                            if (!hasNextInStack) active.add(blockId);
                        }
                    }
                    executingBlocks = [...active];
                }
            };
            addon.self.addEventListener("disabled", () => { executingBlocks = []; });
        },
        enableDebugger(addon) {
            debuggerAddon = addon;
            preparePause(addon);

            const resolveThreadMeta = thread => {
                const target = thread?.target;
                const original = target && !target.isOriginal ? target.sprite?.clones?.[0] : target;
                const targetId = original?.id || target?.id || "";
                const targetName = target
                    ? (target.isOriginal ? target.getName() : `Clone of ${target.getName()}`)
                    : "";
                const block = thread?.peekStack?.() || "";
                return { targetId, targetName, block };
            };

            const pushLog = (kind, message, thread, internal = false) => {
                const { targetId, targetName, block } = resolveThreadMeta(thread);
                const msg = Object.is(message, -0) ? "-0" : String(message ?? "");
                const prev = logs.length > 0 ? logs[logs.length - 1] : null;
                if (prev &&
                    prev.kind === kind &&
                    prev.message === msg &&
                    prev.target === targetId &&
                    prev.block === block &&
                    prev.internal === internal) {
                    prev.count = (prev.count || 1) + 1;
                } else {
                    if (logs.length >= 1000) logs.shift();
                    logs.push({
                        kind,
                        message: msg,
                        target: targetId,
                        targetName,
                        block,
                        internal,
                        count: 1,
                    });
                }
                lastPollSig = null;
                host?.notify?.();
            };

            const register = (procedureCode, kind) => {
                const args = kind === "breakpoint" ? [] : ["content"];
                vm.addAddonBlock({
                    procedureCode,
                    arguments: args,
                    argumentDefaults: args.map(() => ""),
                    callback(values, util) {
                        if (addon.self.disabled) return;
                        pushLog(kind, kind === "breakpoint" ? "" : values.content, util.thread, false);
                        if (kind === "breakpoint") pause.setPaused(true);
                    },
                });
            };
            vm.addAddonBlock({
                procedureCode: "sa-pause",
                hidden: true,
                callback(_args, util) {
                    if (!addon.self.disabled && !host.playerOnly) {
                        pushLog("breakpoint", "", util.thread, false);
                        pause.setPaused(true);
                    }
                },
            });
            register("\u200B\u200Bbreakpoint\u200B\u200B", "breakpoint");
            register("\u200B\u200Blog\u200B\u200B %s", "log");
            register("\u200B\u200Bwarn\u200B\u200B %s", "warn");
            register("\u200B\u200Berror\u200B\u200B %s", "error");
            vm.addAddonBlock({
                procedureCode: "\u200B\u200Bstart timer\u200B\u200B %s",
                arguments: ["timer"],
                argumentDefaults: ["timer"],
                callback(values, util) {
                    if (addon.self.disabled) return;
                    const { targetId, targetName, block } = resolveThreadMeta(util.thread);
                    startTimer(values.timer, targetId, targetName, block);
                    lastPollSig = null;
                    host?.notify?.();
                },
            });
            vm.addAddonBlock({
                procedureCode: "\u200B\u200Bstop timer\u200B\u200B %s",
                arguments: ["timer"],
                argumentDefaults: ["timer"],
                callback(values) {
                    if (addon.self.disabled) return;
                    stopTimer(values.timer);
                    lastPollSig = null;
                    host?.notify?.();
                },
            });

            // 1. log_clear_greenflag, 2. log_greenflag, & timer reset on green flag
            const origGreenFlag = runtime.greenFlag;
            runtime.greenFlag = function (...args) {
                if (!addon.self.disabled) {
                    if (addon.settings.get("log_clear_greenflag")) {
                        logs.length = 0;
                    }
                    clearTimers();
                    if (addon.settings.get("log_greenflag")) {
                        pushLog("log", "Green flag clicked", null, true);
                    } else {
                        lastPollSig = null;
                        host?.notify?.();
                    }
                }
                return origGreenFlag.apply(this, args);
            };

            // 3. log_clone_create & 4. log_failed_clone_creation
            const sampleTarget = runtime.targets[0];
            const TargetProto = sampleTarget ? sampleTarget.constructor?.prototype : null;
            if (TargetProto && typeof TargetProto.makeClone === "function" && !TargetProto._rwDebuggerClonePatched) {
                TargetProto._rwDebuggerClonePatched = true;
                const origMakeClone = TargetProto.makeClone;
                TargetProto.makeClone = function (...args) {
                    const clone = origMakeClone.apply(this, args);
                    if (!addon.self.disabled) {
                        const thread = runtime.sequencer?.activeThread || null;
                        if (clone) {
                            if (addon.settings.get("log_clone_create")) {
                                pushLog("log", `Created clone of ${this.getName()}`, thread, true);
                            }
                        } else if (addon.settings.get("log_failed_clone_creation")) {
                            pushLog("warn", `Failed to create clone of ${this.getName()} (clone limit reached)`, thread, true);
                        }
                    }
                    return clone;
                };
            }

            // 5. log_broadcasts
            const origStartHats = runtime.startHats;
            runtime.startHats = function (hat, optMatchFields, ...rest) {
                if (!addon.self.disabled &&
                    hat === "event_whenbroadcastreceived" &&
                    addon.settings.get("log_broadcasts")) {
                    const broadcast = optMatchFields?.BROADCAST_OPTION ?? "";
                    const thread = runtime.sequencer?.activeThread || null;
                    pushLog("log", `Broadcast "${broadcast}"`, thread, true);
                }
                return origStartHats.call(this, hat, optMatchFields, ...rest);
            };

            // 6. log_max_list_length
            const wrapListAdd = primName => {
                const orig = runtime._primitives?.[primName];
                if (typeof orig !== "function") return;
                runtime._primitives[primName] = function (args, util) {
                    if (!addon.self.disabled && addon.settings.get("log_max_list_length")) {
                        const list = util?.target?.lookupOrCreateList?.(args.LIST.id, args.LIST.name);
                        if (list && Array.isArray(list.value) && list.value.length >= 200000) {
                            pushLog("warn", `List "${list.name}" reached maximum length (200000)`, util.thread, true);
                        }
                    }
                    return orig.call(this, args, util);
                };
            };
            wrapListAdd("data_addtolist");
            wrapListAdd("data_insertatlist");

            // 7. log_invalid_cloud_data
            const origSetVar = runtime._primitives?.data_setvariableto;
            if (typeof origSetVar === "function") {
                runtime._primitives.data_setvariableto = function (args, util) {
                    if (!addon.self.disabled && addon.settings.get("log_invalid_cloud_data")) {
                        const variable = util?.target?.lookupOrCreateVariable?.(args.VARIABLE.id, args.VARIABLE.name);
                        if (variable && variable.isCloud) {
                            const raw = String(args.VALUE ?? "");
                            if (Number.isNaN(Number(raw)) || raw.length > 256) {
                                pushLog("warn", `Invalid cloud variable value for "${variable.name}"`, util.thread, true);
                            }
                        }
                    }
                    return origSetVar.call(this, args, util);
                };
            }

            // Performance sampling with pause-duration compensation
            pause.onPauseChanged(isPaused => {
                if (isPaused) {
                    pauseStartTime = performance.now();
                } else if (pauseStartTime !== null) {
                    const pausedFor = performance.now() - pauseStartTime;
                    pauseStartTime = null;
                    lastPerfUpdate += pausedFor;
                    for (let i = 0; i < renderTimes.length; i++) renderTimes[i] += pausedFor;
                }
                lastPollSig = null;
                host?.notify?.();
            });

            const origStep = runtime._step;
            runtime._step = function (...args) {
                const result = origStep.apply(this, args);
                if (!addon.self.disabled && !pause.isPaused()) {
                    const now = performance.now();
                    renderTimes.push(now);
                    while (renderTimes.length > 0 && renderTimes[0] <= now - 1000) {
                        renderTimes.shift();
                    }
                    if (now - lastPerfUpdate >= 1000) {
                        lastPerfUpdate = now;
                        perfFps.push(renderTimes.length);
                        if (perfFps.length > 20) perfFps.shift();
                        perfClones.push(runtime._cloneCounter || 0);
                        if (perfClones.length > 20) perfClones.shift();
                    }
                }
                return result;
            };
        },
        enableFolders(addon) {
            foldersAddon = addon;
            const isEnabled = () => Boolean(foldersAddon && !foldersAddon.self.disabled);
            const fixSprites = () => {
                const stage = runtime.targets.filter(t => t.isStage);
                const sprites = runtime.targets.filter(t => !t.isStage);
                const fixed = fixOrderOfItemsInFolders(sprites, t => t.getName());
                runtime.targets = [...stage, ...fixed];
            };
            const fixCostumes = target => {
                const current = target.sprite.costumes[target.currentCostume];
                target.sprite.costumes = fixOrderOfItemsInFolders(target.sprite.costumes, c => c.name);
                if (current) {
                    const nextIdx = target.sprite.costumes.indexOf(current);
                    if (nextIdx !== -1) target.currentCostume = nextIdx;
                }
            };
            const fixSounds = target => {
                target.sprite.sounds = fixOrderOfItemsInFolders(target.sprite.sounds, s => s.name);
            };

            const origInstallTargets = vm.installTargets.bind(vm);
            vm.installTargets = function (targets, wholeProject, ...rest) {
                if (isEnabled() && !wholeProject && currentSpriteFolder && Array.isArray(targets)) {
                    for (const t of targets) {
                        if (t && !t.isStage && t.sprite && getFolderFromName(t.sprite.name) === null) {
                            t.sprite.name = setFolderOfName(t.sprite.name, currentSpriteFolder, true);
                        }
                    }
                }
                const res = origInstallTargets(targets, wholeProject, ...rest);
                return Promise.resolve(res).then(val => {
                    if (isEnabled() && !wholeProject) {
                        fixSprites();
                        vm.emitTargetsUpdate();
                    }
                    return val;
                });
            };

            const origDuplicateSprite = vm.duplicateSprite.bind(vm);
            vm.duplicateSprite = function (...args) {
                return Promise.resolve(origDuplicateSprite(...args)).then(val => {
                    if (isEnabled()) {
                        fixSprites();
                        vm.emitTargetsUpdate();
                    }
                    return val;
                });
            };

            const sampleTarget = runtime.targets[0];
            const TargetProto = sampleTarget ? Object.getPrototypeOf(sampleTarget) : null;
            if (TargetProto && !TargetProto._rwFoldersPatched) {
                TargetProto._rwFoldersPatched = true;
                const origAddCostume = TargetProto.addCostume;
                if (typeof origAddCostume === "function") {
                    TargetProto.addCostume = function (costumeObject, optIndex) {
                        if (isEnabled() && currentAssetFolder && costumeObject
                            && getFolderFromName(costumeObject.name) === null) {
                            costumeObject.name = setFolderOfName(costumeObject.name, currentAssetFolder, false);
                        }
                        const res = origAddCostume.call(this, costumeObject, optIndex);
                        if (isEnabled()) fixCostumes(this);
                        return res;
                    };
                }
                const origAddSound = TargetProto.addSound;
                if (typeof origAddSound === "function") {
                    TargetProto.addSound = function (soundObject, optIndex) {
                        if (isEnabled() && currentAssetFolder && soundObject
                            && getFolderFromName(soundObject.name) === null) {
                            soundObject.name = setFolderOfName(soundObject.name, currentAssetFolder, false);
                        }
                        const res = origAddSound.call(this, soundObject, optIndex);
                        if (isEnabled()) fixSounds(this);
                        return res;
                    };
                }
            }
        },
    };
}
