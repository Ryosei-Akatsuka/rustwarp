import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import test from "node:test";

test("installs the original VM scripts and live stage hooks", async t => {
    const browser = new EventTarget();
    Object.defineProperty(browser, "location", {
        value: { pathname: "/editor.html", reload() {} },
    });
    globalThis.window = browser;
    browser.console = console;
    t.after(() => browser.dispatchEvent(new Event("pagehide")));
    const { installAddons } = await import("../index.js");
    globalThis.location = { search: "" };
    globalThis.localStorage = {
        getItem(key) {
            assert.equal(key, "tw:addons");
            return JSON.stringify({
                _: 5,
                "initialise-sprite-position": { enabled: true, x: 38, y: -12 },
                "tw-disable-compiler": { enabled: true },
                "load-extensions": { enabled: true, translate: true },
                pause: { enabled: false },
                "mute-project": { enabled: true },
            });
        },
    };
    const project = new EventEmitter();
    class StageTarget {}
    const stage = Object.assign(new StageTarget(), {
        variables: {
            send: { id: "send", name: "Old", value: "Old", type: "broadcast_msg" },
            merged: { id: "merged", name: "Existing", value: "Existing", type: "broadcast_msg" },
        },
    });
    const field = { id: "send", value: "Old" };
    const blocks = { _blocks: { later: { fields: { BROADCAST_OPTION: field } } }, resetCache() {} };
    const runtime = Object.assign(project, {
        targets: [{ blocks }],
        getTargetForStage: () => stage,
        emitProjectChanged() {},
        runtimeOptions: { maxClones: 300 },
        ioDevices: { mouse: { getScratchX: () => 4, getScratchY: () => -2 } },
        audioEngine: { inputNode: { gain: { value: 1 } } },
    });
    class VM {
        constructor() {
            this.runtime = runtime;
            this.editingTarget = null;
            this.loaded = new Set();
            this.extensionManager = {
                isExtensionLoaded: ext => this.loaded.has(ext),
                loadExtensionIdSync: ext => this.loaded.add(ext),
            };
        }
        setCompilerOptions(options) { this.compiler = options; }
        emitWorkspaceUpdate() {}
        addSprite(sprite) { return sprite; }
    }
    const vm = new VM();
    const host = {};
    const addons = installAddons(vm, host);
    assert.equal(installAddons(vm, host), addons);
    assert.equal(host.addons, addons);
    assert.deepEqual(vm.compiler, { enabled: false });
    assert.deepEqual(JSON.parse(vm.addSprite('{"x":1,"y":2}')), { x: 38, y: -12 });
    assert.equal(vm.loaded.size, 0);
    project.emit("PROJECT_LOADED");
    assert.deepEqual([...vm.loaded], ["music", "pen", "translate"]);

    addons.invoke("toggleMute", "{}");
    assert.equal(JSON.parse(addons.state()).volume, 0);
    assert.deepEqual(JSON.parse(addons.state()).mouse, [4, -2]);

    const update = values => browser.dispatchEvent(new CustomEvent("rustwarp:addon-settings", {
        detail: JSON.stringify(values),
    }));
    update({ "initialise-sprite-position": { enabled: false }, "mute-project": { enabled: false } });
    assert.equal(JSON.parse(addons.state()).volume, 1);
    assert.deepEqual(vm.addSprite({ x: 1, y: 2 }), { x: 1, y: 2 });
    update({ "initialise-sprite-position": { enabled: true, x: -5, y: 8 } });
    assert.deepEqual(vm.addSprite({ x: 1, y: 2 }), { x: -5, y: 8 });

    const token = addons.invoke("renameBroadcast", '{"id":"send","name":"Existing"}');
    assert.ok(token);
    assert.equal(stage.variables.send, undefined);
    assert.deepEqual(field, { id: "merged", value: "Existing" });
    assert.ok(addons.invoke("setBroadcastRedo", JSON.stringify({ token, redo: false })));
    assert.equal(stage.variables.send.value, "Old");
    assert.deepEqual(field, { id: "send", value: "Old" });
    project.emit("PROJECT_LOADED");
    assert.equal(addons.invoke("setBroadcastRedo", JSON.stringify({ token, redo: true })), false);
});
