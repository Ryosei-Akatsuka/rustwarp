// SPDX-License-Identifier: GPL-3.0-only
// Minimal ZIP reader/writer and `.sb3` fixtures for the production E2E checks.
// No dependencies: an sb3 is a plain zip, so a stored-entry writer and a
// stored/deflate reader are enough to build inputs and inspect downloads.

import {createHash} from 'node:crypto';
import {inflateRawSync} from 'node:zlib';

const CRC_TABLE = (() => {
    const table = new Uint32Array(256);
    for (let n = 0; n < 256; n++) {
        let c = n;
        for (let k = 0; k < 8; k++) c = c & 1 ? 0xEDB88320 ^ (c >>> 1) : c >>> 1;
        table[n] = c >>> 0;
    }
    return table;
})();

export function crc32(buffer) {
    let c = 0xFFFFFFFF;
    for (const byte of buffer) c = CRC_TABLE[(c ^ byte) & 0xFF] ^ (c >>> 8);
    return (c ^ 0xFFFFFFFF) >>> 0;
}

const DOS_TIME = 0;
const DOS_DATE = 0x21; // 1980-01-01, valid fixed timestamp keeps builds reproducible.

/**
 * Build a ZIP archive with stored (uncompressed) entries.
 * @param {Array<{name: string, data: Buffer}>} entries
 * @returns {Buffer}
 */
export function makeZip(entries) {
    const locals = [];
    const centrals = [];
    let offset = 0;
    for (const {name, data} of entries) {
        const nameBytes = Buffer.from(name, 'utf8');
        const crc = crc32(data);
        const local = Buffer.alloc(30);
        local.writeUInt32LE(0x04034b50, 0);
        local.writeUInt16LE(20, 4);          // version needed
        local.writeUInt16LE(0x0800, 6);      // UTF-8 names
        local.writeUInt16LE(0, 8);           // stored
        local.writeUInt16LE(DOS_TIME, 10);
        local.writeUInt16LE(DOS_DATE, 12);
        local.writeUInt32LE(crc, 14);
        local.writeUInt32LE(data.length, 18);
        local.writeUInt32LE(data.length, 22);
        local.writeUInt16LE(nameBytes.length, 26);
        local.writeUInt16LE(0, 28);
        locals.push(local, nameBytes, data);

        const central = Buffer.alloc(46);
        central.writeUInt32LE(0x02014b50, 0);
        central.writeUInt16LE(20, 4);        // version made by
        central.writeUInt16LE(20, 6);        // version needed
        central.writeUInt16LE(0x0800, 8);
        central.writeUInt16LE(0, 10);        // stored
        central.writeUInt16LE(DOS_TIME, 12);
        central.writeUInt16LE(DOS_DATE, 14);
        central.writeUInt32LE(crc, 16);
        central.writeUInt32LE(data.length, 20);
        central.writeUInt32LE(data.length, 24);
        central.writeUInt16LE(nameBytes.length, 28);
        central.writeUInt16LE(0, 30);        // extra
        central.writeUInt16LE(0, 32);        // comment
        central.writeUInt16LE(0, 34);        // disk
        central.writeUInt16LE(0, 36);        // internal attrs
        central.writeUInt32LE(0, 38);        // external attrs
        central.writeUInt32LE(offset, 42);   // local header offset
        centrals.push(central, nameBytes);

        offset += local.length + nameBytes.length + data.length;
    }
    const centralSize = centrals.reduce((sum, part) => sum + part.length, 0);
    const end = Buffer.alloc(22);
    end.writeUInt32LE(0x06054b50, 0);
    end.writeUInt16LE(0, 4);
    end.writeUInt16LE(0, 6);
    end.writeUInt16LE(entries.length, 8);
    end.writeUInt16LE(entries.length, 10);
    end.writeUInt32LE(centralSize, 12);
    end.writeUInt32LE(offset, 16);
    end.writeUInt16LE(0, 20);
    return Buffer.concat([...locals, ...centrals, end]);
}

/**
 * Read a ZIP archive into a Map of name -> Buffer. Supports stored and deflate
 * entries, which covers sb3 files written by JSZip (scratch-vm) and our fixtures.
 * @param {Buffer} buffer
 * @returns {Map<string, Buffer>}
 */
export function readZip(buffer) {
    const buf = Buffer.isBuffer(buffer) ? buffer : Buffer.from(buffer);
    let eocd = -1;
    const earliest = Math.max(0, buf.length - 22 - 0xFFFF);
    for (let i = buf.length - 22; i >= earliest; i--) {
        if (buf.readUInt32LE(i) === 0x06054b50) {
            eocd = i;
            break;
        }
    }
    if (eocd < 0) throw new Error('zip: end of central directory not found');
    const count = buf.readUInt16LE(eocd + 10);
    const centralOffset = buf.readUInt32LE(eocd + 16);
    const entries = new Map();
    let pos = centralOffset;
    for (let i = 0; i < count; i++) {
        if (buf.readUInt32LE(pos) !== 0x02014b50) throw new Error('zip: bad central directory header');
        const method = buf.readUInt16LE(pos + 10);
        const compressedSize = buf.readUInt32LE(pos + 20);
        const nameLength = buf.readUInt16LE(pos + 28);
        const extraLength = buf.readUInt16LE(pos + 30);
        const commentLength = buf.readUInt16LE(pos + 32);
        const localOffset = buf.readUInt32LE(pos + 42);
        const name = buf.toString('utf8', pos + 46, pos + 46 + nameLength);
        if (buf.readUInt32LE(localOffset) !== 0x04034b50) throw new Error(`zip: bad local header for ${name}`);
        const localNameLength = buf.readUInt16LE(localOffset + 26);
        const localExtraLength = buf.readUInt16LE(localOffset + 28);
        const dataStart = localOffset + 30 + localNameLength + localExtraLength;
        const raw = buf.subarray(dataStart, dataStart + compressedSize);
        let data;
        if (method === 0) data = Buffer.from(raw);
        else if (method === 8) data = inflateRawSync(raw);
        else throw new Error(`zip: unsupported compression method ${method} for ${name}`);
        entries.set(name, data);
        pos += 46 + nameLength + extraLength + commentLength;
    }
    return entries;
}

// scratch-gui components/stage/stage.css renders the default blank backdrop as an
// empty SVG; a 10x10 blue square is enough for scratch-render to draw a target.
const COSTUME_SVG = Buffer.from(
    '<svg xmlns="http://www.w3.org/2000/svg" version="1.1" width="10" height="10" ' +
    'viewBox="0 0 10 10"><rect width="10" height="10" fill="#4c97ff"/></svg>',
    'utf8'
);
const COSTUME_MD5 = createHash('md5').update(COSTUME_SVG).digest('hex');

const costume = () => ({
    name: 'e2e costume',
    dataFormat: 'svg',
    assetId: COSTUME_MD5,
    md5ext: `${COSTUME_MD5}.svg`,
    rotationCenterX: 5,
    rotationCenterY: 5,
});

const sprite = ({name, x, y, blocks}) => ({
    isStage: false,
    name,
    variables: {},
    lists: {},
    broadcasts: {},
    blocks,
    comments: {},
    currentCostume: 0,
    costumes: [costume()],
    sounds: [],
    volume: 100,
    layerOrder: 1,
    visible: true,
    x,
    y,
    size: 100,
    direction: 90,
    draggable: false,
    rotationStyle: 'all around',
});

const stage = () => ({
    isStage: true,
    name: 'Stage',
    variables: {},
    lists: {},
    broadcasts: {},
    blocks: {},
    comments: {},
    currentCostume: 0,
    costumes: [costume()],
    sounds: [],
    volume: 100,
    layerOrder: 0,
    tempo: 60,
    videoTransparency: 50,
    videoState: 'on',
    textToSpeechLanguage: null,
});

const whenFlag = (x, y, next) => ({
    opcode: 'event_whenflagclicked',
    next,
    parent: null,
    inputs: {},
    fields: {},
    shadow: false,
    topLevel: true,
    x,
    y,
});

/**
 * @param {{spriteName: string, x?: number, y?: number, moveSteps?: number}} options
 * @returns {{bytes: Buffer, targetNames: string[], spriteName: string, spriteBlocks: number}}
 */
export function makeProject({spriteName, x = 0, y = 0, moveSteps = 10}) {
    const blocks = {
        'e2e-when-flag': whenFlag(40, 40, 'e2e-move'),
        'e2e-move': {
            opcode: 'motion_movesteps',
            next: null,
            parent: 'e2e-when-flag',
            inputs: {STEPS: [1, [4, String(moveSteps)]]},
            fields: {},
            shadow: false,
            topLevel: false,
        },
    };
    const project = {
        targets: [stage(), sprite({name: spriteName, x, y, blocks})],
        monitors: [],
        extensions: [],
        meta: {
            semver: '3.0.0',
            vm: '0.2.0',
            agent: 'RustWarp production E2E',
        },
    };
    const bytes = makeZip([
        {name: 'project.json', data: Buffer.from(JSON.stringify(project), 'utf8')},
        {name: `${COSTUME_MD5}.svg`, data: COSTUME_SVG},
    ]);
    return {
        bytes,
        targetNames: ['Stage', spriteName],
        spriteName,
        spriteBlocks: 2,
    };
}

/** Expected .sb3 shapes used by the load/save checks. */
export const PROJECT_A = makeProject({spriteName: 'E2E Sprite', x: -40, y: 20, moveSteps: 15});
export const PROJECT_B = makeProject({spriteName: 'Dropped Sprite', x: 60, y: -20, moveSteps: 5});
