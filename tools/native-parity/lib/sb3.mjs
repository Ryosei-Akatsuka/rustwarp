// Deterministic ZIP (STORE) + PNG + SB3 fixture helpers for tools/native-parity.
// The PNG encoder is self-contained (node:zlib only) so fixture generation works without
// node_modules; reading and diffing PNGs happens in the capture step with tools/pixeldiff's pngjs.

import { createHash } from 'node:crypto';
import { deflateSync } from 'node:zlib';

const CRC32_TABLE = (() => {
    const table = new Uint32Array(256);
    for (let i = 0; i < 256; i++) {
        let c = i;
        for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
        table[i] = c >>> 0;
    }
    return table;
})();

function crc32(buf) {
    let c = 0xffffffff;
    for (let i = 0; i < buf.length; i++) c = CRC32_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
}

function buildZipStore(entries) {
    const locals = [];
    const centrals = [];
    let offset = 0;
    for (const { name, data } of entries) {
        const nameBuf = Buffer.from(name, 'utf8');
        const dataBuf = Buffer.isBuffer(data) ? data : Buffer.from(data, 'utf8');
        const crc = crc32(dataBuf);

        const local = Buffer.alloc(30 + nameBuf.length);
        local.writeUInt32LE(0x04034b50, 0);
        local.writeUInt16LE(20, 4);
        local.writeUInt16LE(0, 6);
        local.writeUInt16LE(0, 8); // STORE
        local.writeUInt32LE(crc, 14);
        local.writeUInt32LE(dataBuf.length, 18);
        local.writeUInt32LE(dataBuf.length, 22);
        local.writeUInt16LE(nameBuf.length, 26);
        nameBuf.copy(local, 30);

        const central = Buffer.alloc(46 + nameBuf.length);
        central.writeUInt32LE(0x02014b50, 0);
        central.writeUInt16LE(20, 4);
        central.writeUInt16LE(20, 6);
        central.writeUInt32LE(crc, 16);
        central.writeUInt32LE(dataBuf.length, 20);
        central.writeUInt32LE(dataBuf.length, 24);
        central.writeUInt16LE(nameBuf.length, 28);
        central.writeUInt32LE(offset, 42);
        nameBuf.copy(central, 46);

        locals.push(local, dataBuf);
        centrals.push(central);
        offset += local.length + dataBuf.length;
    }
    const centralBuf = Buffer.concat(centrals);
    const eocd = Buffer.alloc(22);
    eocd.writeUInt32LE(0x06054b50, 0);
    eocd.writeUInt16LE(entries.length, 8);
    eocd.writeUInt16LE(entries.length, 10);
    eocd.writeUInt32LE(centralBuf.length, 12);
    eocd.writeUInt32LE(offset, 16);
    return Buffer.concat([...locals, centralBuf, eocd]);
}

export function md5Hex(buf) {
    return createHash('md5').update(buf).digest('hex');
}

export function makePngBuffer(width, height, pixelFn) {
    // 8-bit RGBA, filter type 0 (None) on every scanline. Small costumes compress fine and the
    // bytes are identical everywhere, which keeps fixture `.sb3` asset ids stable.
    const stride = width * 4;
    const raw = Buffer.alloc((stride + 1) * height);
    for (let y = 0; y < height; y++) {
        const rowStart = y * (stride + 1);
        raw[rowStart] = 0;
        for (let x = 0; x < width; x++) {
            const [r, g, b, a = 255] = pixelFn(x, y, width, height);
            const idx = rowStart + 1 + x * 4;
            raw[idx] = r;
            raw[idx + 1] = g;
            raw[idx + 2] = b;
            raw[idx + 3] = a;
        }
    }
    const chunk = (type, data) => {
        const length = Buffer.alloc(4);
        length.writeUInt32BE(data.length, 0);
        const body = Buffer.concat([Buffer.from(type, 'ascii'), data]);
        const crc = Buffer.alloc(4);
        crc.writeUInt32BE(crc32(body), 0);
        return Buffer.concat([length, body, crc]);
    };
    const header = Buffer.alloc(13);
    header.writeUInt32BE(width, 0);
    header.writeUInt32BE(height, 4);
    header[8] = 8; // bit depth
    header[9] = 6; // colour type: RGBA
    header[10] = 0; // deflate
    header[11] = 0; // adaptive filtering
    header[12] = 0; // no interlace
    return Buffer.concat([
        Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
        chunk('IHDR', header),
        chunk('IDAT', deflateSync(raw, { level: 9 })),
        chunk('IEND', Buffer.alloc(0)),
    ]);
}

/** Register an SVG costume and return its project.json entry. */
export function svgCostume(assets, { name, svg, centerX, centerY }) {
    const bytes = Buffer.from(svg, 'utf8');
    const md5 = md5Hex(bytes);
    const md5ext = `${md5}.svg`;
    assets.set(md5ext, bytes);
    return {
        assetId: md5,
        name,
        dataFormat: 'svg',
        md5ext,
        rotationCenterX: centerX,
        rotationCenterY: centerY,
    };
}

/** Register a PNG costume and return its project.json entry. */
export function pngCostume(assets, { name, png, resolution = 1, centerX, centerY }) {
    const md5 = md5Hex(png);
    const md5ext = `${md5}.png`;
    assets.set(md5ext, png);
    return {
        assetId: md5,
        name,
        dataFormat: 'png',
        md5ext,
        bitmapResolution: resolution,
        rotationCenterX: centerX,
        rotationCenterY: centerY,
    };
}

export function whiteBackdrop(assets, { width = 480, height = 360, fill = '#ffffff' } = {}) {
    return svgCostume(assets, {
        name: 'backdrop1',
        svg:
            `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" ` +
            `viewBox="0 0 ${width} ${height}"><rect width="${width}" height="${height}" fill="${fill}"/></svg>`,
        centerX: width / 2,
        centerY: height / 2,
    });
}

export function stageTarget(assets, { backdrop = null, variables = {} } = {}) {
    return {
        isStage: true,
        name: 'Stage',
        variables,
        lists: {},
        broadcasts: {},
        blocks: {},
        comments: {},
        currentCostume: 0,
        costumes: [backdrop ?? whiteBackdrop(assets)],
        sounds: [],
        volume: 100,
        layerOrder: 0,
        tempo: 60,
        videoTransparency: 50,
        videoState: 'on',
        textToSpeechLanguage: null,
    };
}

export function spriteTarget({
    name,
    costume,
    costumes = null,
    x = 0,
    y = 0,
    size = 100,
    direction = 90,
    rotationStyle = 'all around',
    visible = true,
    layerOrder = 1,
}) {
    return {
        isStage: false,
        name,
        variables: {},
        lists: {},
        broadcasts: {},
        blocks: {},
        comments: {},
        currentCostume: 0,
        costumes: costumes ?? [costume],
        sounds: [],
        volume: 100,
        layerOrder,
        visible,
        x,
        y,
        size,
        direction,
        draggable: false,
        rotationStyle,
    };
}

/** Build a `.sb3` archive. `extensions` must list every extension the project uses. */
export function sb3Buffer(targets, assets, { extensions = [], monitors = [] } = {}) {
    const projectJson = {
        targets,
        monitors,
        extensions,
        meta: { semver: '3.0.0', vm: '0.2.0', agent: 'rustwarp/tools/native-parity' },
    };
    const entries = [{ name: 'project.json', data: Buffer.from(JSON.stringify(projectJson), 'utf8') }];
    for (const [name, data] of assets) entries.push({ name, data });
    return buildZipStore(entries);
}

// ---------------------------------------------------------------------------
// Block inputs
// ---------------------------------------------------------------------------

/** Numeric literal input (shadow type 4). */
export const num = value => [1, [4, String(value)]];
/** String literal input (shadow type 10). */
export const text = value => [1, [10, String(value)]];
/** Colour literal input (shadow type 9). */
export const color = value => [1, [9, String(value)]];

/** `go to x: (x) y: (y)` */
export function goTo(x, y) {
    return { opcode: 'motion_gotoxy', inputs: { X: text(x), Y: text(y) } };
}

/** `set pen color to (#rrggbb)` */
export function setPenColor(hex) {
    return { opcode: 'pen_setPenColorToColor', inputs: { COLOR: color(hex) } };
}
