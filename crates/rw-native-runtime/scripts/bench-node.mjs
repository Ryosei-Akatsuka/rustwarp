#!/usr/bin/env node
// Node.js (Chrome V8) baseline benchmark matching examples/bench.rs exactly.
// Runs the identical bundled TurboWarp scratch-vm + identical 100-step movement &
// 1,000,000-iteration compute projects in Node.js V8 for apples-to-apples comparison.

import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import vm from 'node:vm';
import {performance} from 'node:perf_hooks';
import {fileURLToPath} from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const jsDir = path.resolve(__dirname, '../js');

const bootStart = performance.now();
const bundleJs = zlib.gunzipSync(fs.readFileSync(path.join(jsDir, 'scratch-vm.bundle.js.gz'))).toString('utf8');
const shimsJs = fs.readFileSync(path.join(jsDir, 'shims.js'), 'utf8');
const hostJs = fs.readFileSync(path.join(jsDir, 'host.js'), 'utf8');

const events = [];
const sandbox = {
    __rw_now_ms: () => performance.now(),
    __rw_console: () => {},
    __rw_emit: json => events.push(json),
    __rw_set_timer: (ms, repeat) => {
        const fn = () => sandbox.__rw_fire_timer(handleId);
        const handleId = ++nextTimerId;
        const h = repeat ? setInterval(fn, ms) : setTimeout(fn, ms);
        timerMap.set(handleId, {h, repeat});
        return handleId;
    },
    __rw_clear_timer: id => {
        const entry = timerMap.get(id);
        if (!entry) return;
        timerMap.delete(id);
        if (entry.repeat) clearInterval(entry.h);
        else clearTimeout(entry.h);
    },
    __rw_utf8_encode: s => new TextEncoder().encode(s),
    __rw_utf8_decode: b => new TextDecoder().decode(b),
    __rw_b64_encode: s => Buffer.from(s, 'latin1').toString('base64'),
    __rw_b64_decode: s => Buffer.from(s, 'base64').toString('latin1'),
    __rw_random_bytes: arr => crypto.getRandomValues(arr),
};
let nextTimerId = 0;
const timerMap = new Map();

const ctx = vm.createContext(sandbox);
vm.runInContext(shimsJs, ctx, {filename: 'shims.js'});
vm.runInContext(bundleJs, ctx, {filename: 'scratch-vm.bundle.js'});
vm.runInContext(hostJs, ctx, {filename: 'host.js'});
const bootMs = performance.now() - bootStart;

const host = sandbox.__rw_host;
const svm = sandbox.__rw_vm;
console.log(`Node.js ${process.version} (V8 ${process.versions.v8}) boot: ${bootMs.toFixed(2)} ms (compiler_enabled=${host.compilerEnabled()})`);

const BLANK_SVG = `<svg version="1.1" width="2" height="2" viewBox="-1 -1 2 2" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">\n  <!-- Exported by Scratch - http://scratch.mit.edu/ -->\n</svg>`;
const BLANK_MD5 = 'cd21514d0531fdffb22204e0ec5ed84a';

function buildMovementJson(steps) {
    return {
        targets: [
            {
                isStage: true,
                name: 'Stage',
                variables: {var_counter: ['counter', 0], var_sum: ['sum', 0]},
                lists: {},
                broadcasts: {},
                blocks: {},
                comments: {},
                currentCostume: 0,
                costumes: [{assetId: BLANK_MD5, name: 'backdrop1', md5ext: `${BLANK_MD5}.svg`, dataFormat: 'svg', rotationCenterX: 240, rotationCenterY: 180}],
                sounds: [],
                volume: 100,
                layerOrder: 0,
            },
            {
                isStage: false,
                name: 'Runner',
                variables: {},
                lists: {},
                broadcasts: {},
                blocks: {
                    hat: {opcode: 'event_whenflagclicked', next: 'reset_pos', parent: null, inputs: {}, fields: {}, shadow: false, topLevel: true, x: 0, y: 0},
                    reset_pos: {opcode: 'motion_gotoxy', next: 'reset_counter', parent: 'hat', inputs: {X: [1, [4, '0']], Y: [1, [4, '0']]}, fields: {}, shadow: false, topLevel: false},
                    reset_counter: {opcode: 'data_setvariableto', next: 'reset_sum', parent: 'reset_pos', inputs: {VALUE: [1, [10, '0']]}, fields: {VARIABLE: ['counter', 'var_counter']}, shadow: false, topLevel: false},
                    reset_sum: {opcode: 'data_setvariableto', next: 'loop', parent: 'reset_counter', inputs: {VALUE: [1, [10, '0']]}, fields: {VARIABLE: ['sum', 'var_sum']}, shadow: false, topLevel: false},
                    loop: {opcode: 'control_repeat', next: null, parent: 'reset_sum', inputs: {TIMES: [1, [6, String(steps)]], SUBSTACK: [2, 'move_x']}, fields: {}, shadow: false, topLevel: false},
                    move_x: {opcode: 'motion_changexby', next: 'move_y', parent: 'loop', inputs: {DX: [1, [4, '2']]}, fields: {}, shadow: false, topLevel: false},
                    move_y: {opcode: 'motion_changeyby', next: 'inc_counter', parent: 'move_x', inputs: {DY: [1, [4, '1']]}, fields: {}, shadow: false, topLevel: false},
                    inc_counter: {opcode: 'data_changevariableby', next: 'add_sum', parent: 'move_y', inputs: {VALUE: [1, [4, '1']]}, fields: {VARIABLE: ['counter', 'var_counter']}, shadow: false, topLevel: false},
                    add_sum: {opcode: 'data_setvariableto', next: null, parent: 'inc_counter', inputs: {VALUE: [3, 'sum_expr', [10, '0']]}, fields: {VARIABLE: ['sum', 'var_sum']}, shadow: false, topLevel: false},
                    sum_expr: {opcode: 'operator_add', next: null, parent: 'add_sum', inputs: {NUM1: [3, [12, 'sum', 'var_sum'], [4, '0']], NUM2: [3, [12, 'counter', 'var_counter'], [4, '0']]}, fields: {}, shadow: false, topLevel: false},
                },
                comments: {},
                currentCostume: 0,
                costumes: [{assetId: BLANK_MD5, name: 'costume1', md5ext: `${BLANK_MD5}.svg`, dataFormat: 'svg', rotationCenterX: 1, rotationCenterY: 1}],
                sounds: [],
                volume: 100,
                layerOrder: 1,
                visible: true,
                x: 0,
                y: 0,
                size: 100,
                direction: 90,
                draggable: false,
                rotationStyle: 'all around',
            },
        ],
        monitors: [],
        extensions: [],
        meta: {semver: '3.0.0', vm: '2.1.46', agent: 'Node Baseline'},
    };
}

function buildComputeJson(iterations) {
    return {
        targets: [
            {
                isStage: true,
                name: 'Stage',
                variables: {var_i: ['i', 0], var_acc: ['acc', 0], var_done: ['done', 0]},
                lists: {},
                broadcasts: {},
                blocks: {
                    hat: {opcode: 'event_whenflagclicked', next: 'call_bench', parent: null, inputs: {}, fields: {}, shadow: false, topLevel: true, x: 0, y: 0},
                    call_bench: {opcode: 'procedures_call', next: 'mark_done', parent: 'hat', inputs: {}, fields: {}, shadow: false, topLevel: false, mutation: {tagName: 'mutation', children: [], proccode: 'run_bench', argumentids: '[]', warp: 'true'}},
                    mark_done: {opcode: 'data_setvariableto', next: null, parent: 'call_bench', inputs: {VALUE: [1, [10, '1']]}, fields: {VARIABLE: ['done', 'var_done']}, shadow: false, topLevel: false},
                    proc_def: {opcode: 'procedures_definition', next: 'reset_i', parent: null, inputs: {custom_block: [1, 'proc_proto']}, fields: {}, shadow: false, topLevel: true, x: 0, y: 200},
                    proc_proto: {opcode: 'procedures_prototype', next: null, parent: 'proc_def', inputs: {}, fields: {}, shadow: true, topLevel: false, mutation: {tagName: 'mutation', children: [], proccode: 'run_bench', argumentids: '[]', argumentnames: '[]', argumentdefaults: '[]', warp: 'true'}},
                    reset_i: {opcode: 'data_setvariableto', next: 'reset_acc', parent: 'proc_def', inputs: {VALUE: [1, [4, '0']]}, fields: {VARIABLE: ['i', 'var_i']}, shadow: false, topLevel: false},
                    reset_acc: {opcode: 'data_setvariableto', next: 'repeat_loop', parent: 'reset_i', inputs: {VALUE: [1, [4, '0']]}, fields: {VARIABLE: ['acc', 'var_acc']}, shadow: false, topLevel: false},
                    repeat_loop: {opcode: 'control_repeat', next: null, parent: 'reset_acc', inputs: {TIMES: [1, [6, String(iterations)]], SUBSTACK: [2, 'inc_i']}, fields: {}, shadow: false, topLevel: false},
                    inc_i: {opcode: 'data_changevariableby', next: 'update_acc', parent: 'repeat_loop', inputs: {VALUE: [1, [4, '1']]}, fields: {VARIABLE: ['i', 'var_i']}, shadow: false, topLevel: false},
                    update_acc: {opcode: 'data_setvariableto', next: null, parent: 'inc_i', inputs: {VALUE: [3, 'add_op', [4, '0']]}, fields: {VARIABLE: ['acc', 'var_acc']}, shadow: false, topLevel: false},
                    add_op: {opcode: 'operator_add', next: null, parent: 'update_acc', inputs: {NUM1: [3, [12, 'acc', 'var_acc'], [4, '0']], NUM2: [3, 'sub_op', [4, '0']]}, fields: {}, shadow: false, topLevel: false},
                    sub_op: {opcode: 'operator_subtract', next: null, parent: 'add_op', inputs: {NUM1: [3, 'mul_op', [4, '0']], NUM2: [1, [4, '1']]}, fields: {}, shadow: false, topLevel: false},
                    mul_op: {opcode: 'operator_multiply', next: null, parent: 'sub_op', inputs: {NUM1: [3, [12, 'i', 'var_i'], [4, '0']], NUM2: [1, [4, '3']]}, fields: {}, shadow: false, topLevel: false},
                },
                comments: {},
                currentCostume: 0,
                costumes: [{assetId: BLANK_MD5, name: 'backdrop1', md5ext: `${BLANK_MD5}.svg`, dataFormat: 'svg', rotationCenterX: 240, rotationCenterY: 180}],
                sounds: [],
                volume: 100,
                layerOrder: 0,
            },
        ],
        monitors: [],
        extensions: [],
        meta: {semver: '3.0.0', vm: '2.1.46', agent: 'Node Baseline'},
    };
}

// 1. Movement-100
{
    const loadStart = performance.now();
    await svm.loadProject(JSON.stringify(buildMovementJson(100)));
    const loadMs = performance.now() - loadStart;

    const runStart = performance.now();
    svm.greenFlag();
    let ticks = 0;
    while (host.activeThreadCount() > 0 && ticks < 500) {
        host.step();
        ticks++;
    }
    const runMs = performance.now() - runStart;
    const runner = JSON.parse(host.getTargetJson('Runner'));
    const sum = JSON.parse(host.getVariableJson(null, 'sum'));
    const stepsPerSec = ticks / (runMs / 1000);
    console.log(`[movement-100] load=${loadMs.toFixed(2)} ms, run=${runMs.toFixed(2)} ms (${ticks} ticks, ${stepsPerSec.toFixed(0)} steps/s), Runner=(${runner.x}, ${runner.y}), sum=${sum}`);
}

// 2. Compute-1M
{
    const iterations = 1_000_000;
    const loadStart = performance.now();
    await svm.loadProject(JSON.stringify(buildComputeJson(iterations)));
    const loadMs = performance.now() - loadStart;

    const warmupStart = performance.now();
    svm.greenFlag();
    while (host.activeThreadCount() > 0) host.step();
    const warmupMs = performance.now() - warmupStart;

    const times = [];
    for (let i = 0; i < 5; i++) {
        const t0 = performance.now();
        svm.greenFlag();
        while (host.activeThreadCount() > 0) host.step();
        times.push(performance.now() - t0);
    }
    times.sort((a, b) => a - b);
    const medianMs = times[Math.floor(times.length / 2)];
    const minMs = times[0];
    const acc = JSON.parse(host.getVariableJson(null, 'acc'));
    const mIterPerSec = (iterations / 1e6) / (medianMs / 1000);
    console.log(`[compute-1M]   load=${loadMs.toFixed(2)} ms, warmup=${warmupMs.toFixed(2)} ms, median=${medianMs.toFixed(2)} ms, min=${minMs.toFixed(2)} ms (${mIterPerSec.toFixed(2)} M iter/s), acc=${acc}`);
}
