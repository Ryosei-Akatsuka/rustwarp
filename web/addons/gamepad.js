// SPDX-License-Identifier: GPL-3.0-only
// Project mapping and input conversion adapted from TurboWarp's gamepad addon.
import GamepadLib from "./upstream/addons/gamepad/gamepadlib.js";

const magic = " // _gamepad_";
const keyNames = {
    "right arrow": "ArrowRight", "up arrow": "ArrowUp",
    "left arrow": "ArrowLeft", "down arrow": "ArrowDown",
    enter: "Enter", space: " ",
};

export function startGamepad(addon, bridge) {
    if (typeof navigator.getGamepads !== "function") return;
    const vm = addon.tab.traps.vm;
    const runtime = vm.runtime;
    const gamepad = new GamepadLib();
    const getConfigComment = () =>
        Object.values(runtime.getTargetForStage()?.comments || {}).find(comment => comment.text.includes(magic));

    function storeMappings(controller, enabled) {
        const stage = runtime.getTargetForStage();
        if (!stage) return;
        const comment = getConfigComment();
        if (enabled && controller) {
            const buttons = controller.buttonMappings.map(({ deadZone, low, ...mapping }) => mapping);
            const axes = controller.axesMappings;
            const text = `Gamepad configuration\n${JSON.stringify({ buttons, axes })}${magic}`;
            if (comment) comment.text = text;
            else stage.createComment(Math.random().toString(), null, text, 50, 50, 350, 150, false);
        } else if (comment && !enabled) {
            delete stage.comments[comment.id];
        } else {
            return;
        }
        runtime.emitProjectChanged();
        if (vm.editingTarget === stage) vm.emitWorkspaceUpdate();
    }

    bridge.setGamepad(gamepad, getConfigComment, storeMappings);

    gamepad.getUserHints = () => {
        const stage = runtime.getTargetForStage();
        const line = Object.values(stage?.comments || {}).flatMap(
            comment => comment.text.split("\n")
        ).find(text => text.endsWith(magic));
        if (line) {
            try {
                const config = JSON.parse(line.slice(0, -magic.length));
                if (Array.isArray(config?.buttons) && Array.isArray(config?.axes)) {
                    return { importedSettings: config };
                }
            } catch {
                // Invalid comments fall back to automatic key detection.
            }
        }
        const usedKeys = new Set();
        for (const target of runtime.targets.filter(target => target.isOriginal)) {
            for (const block of Object.values(target.blocks._blocks)) {
                if (block.opcode === "event_whenkeypressed" ||
                    (block.opcode === "sensing_keyoptions" && block.parent)) {
                    const rawKey = block.fields?.KEY_OPTION?.value;
                    if (typeof rawKey !== "string" || !rawKey) continue;
                    const key = rawKey.toLowerCase();
                    usedKeys.add(keyNames[key] ?? key.charAt(0));
                }
            }
        }
        return { usedKeys };
    };

    const updateBounds = () => Object.assign(gamepad.virtualCursor, {
        maxX: runtime.stageWidth / 2,
        minX: -runtime.stageWidth / 2,
        maxY: runtime.stageHeight / 2,
        minY: -runtime.stageHeight / 2,
    });
    vm.on("STAGE_SIZE_CHANGED", updateBounds);
    runtime.on("PROJECT_LOADED", () => {
        gamepad.resetControls();
        updateBounds();
    });
    updateBounds();

    let cursor = { x: 0, y: 0, down: false };
    let hideTimer;
    const hideCursor = () => {
        clearTimeout(hideTimer);
        bridge.setCursor(null);
    };
    globalThis.document?.addEventListener("mousemove", hideCursor);
    function showCursor() {
        clearTimeout(hideTimer);
        bridge.setCursor(cursor);
        hideTimer = setTimeout(hideCursor, 8000);
    }
    const active = () => !addon.self.disabled &&
        Boolean(runtime.frameLoop ? runtime.frameLoop.running : runtime._steppingInterval !== null);
    const keysDown = new Set();
    const buttonsDown = new Set();
    function postMouse(data) {
        const rect = runtime.renderer?.canvas.getBoundingClientRect();
        const width = rect?.width || runtime.stageWidth;
        const height = rect?.height || runtime.stageHeight;
        vm.postIOData("mouse", {
            ...data, canvasWidth: width, canvasHeight: height,
            x: (cursor.x / runtime.stageWidth + 0.5) * width,
            y: (0.5 - cursor.y / runtime.stageHeight) * height,
        });
    }

    function releaseControls() {
        for (const key of keysDown) vm.postIOData("keyboard", { key, isDown: false });
        for (const button of buttonsDown) postMouse({ isDown: false, button });
        keysDown.clear();
        buttonsDown.clear();
        cursor = { ...cursor, down: false };
        hideCursor();
    }
    addon.self.addEventListener("disabled", releaseControls);
    gamepad.addEventListener("gamepadconnected", () => bridge.setGamepadConnected(true));
    gamepad.addEventListener("gamepaddisconnected", () => {
        bridge.setGamepadConnected(gamepad.gamepads.size > 0);
        releaseControls();
    });

    for (const [event, isDown] of [["keydown", true], ["keyup", false]]) {
        gamepad.addEventListener(event, ({ detail: key }) => {
            if (!active()) return;
            if (isDown) keysDown.add(key);
            else keysDown.delete(key);
            vm.postIOData("keyboard", { key, isDown });
        });
    }
    for (const [event, isDown] of [["mousedown", true], ["mouseup", false]]) {
        gamepad.addEventListener(event, ({ detail: button }) => {
            if (!active()) return;
            if (isDown) buttonsDown.add(button);
            else buttonsDown.delete(button);
            cursor = { ...cursor, down: buttonsDown.size > 0 };
            showCursor();
            postMouse({ isDown, button });
        });
    }
    gamepad.addEventListener("mousemove", ({ detail }) => {
        if (!active()) return;
        cursor = { ...cursor, ...detail };
        showCursor();
        postMouse({});
    });
    for (const connected of navigator.getGamepads()) {
        if (connected) gamepad.handleConnect({ gamepad: connected });
    }
}
