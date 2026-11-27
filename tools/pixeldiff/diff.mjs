import {copyFile, mkdir, readFile, rm, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import pngjs from 'pngjs';
import {out, profiles, referenceDir, selection, viewport, writeJson} from './common.mjs';

const {PNG} = pngjs;
const {names, states} = selection('canonical');

async function readOptional(path) {
    try {
        return await readFile(path);
    } catch (error) {
        if (error.code !== 'ENOENT') throw error;
        return null;
    }
}

function compare(reference, rustwarp, masks, dpr) {
    const {width, height} = reference;
    const heatmap = new PNG({width, height});
    const maskPixels = new Uint8Array(width * height);
    for (const {rect: [x, y, w, h]} of masks) {
        const left = Math.max(0, Math.floor(x * dpr));
        const top = Math.max(0, Math.floor(y * dpr));
        const right = Math.min(width, Math.ceil((x + w) * dpr));
        const bottom = Math.min(height, Math.ceil((y + h) * dpr));
        for (let row = top; row < bottom; row++) maskPixels.fill(1, row * width + left, row * width + right);
    }
    const r = reference.data;
    const w = rustwarp.data;
    let mismatched = 0;
    let above16 = 0;
    let masked = 0;
    for (let pixel = 0; pixel < width * height; pixel++) {
        const index = pixel * 4;
        heatmap.data[index + 3] = 255;
        if (maskPixels[pixel]) {
            masked++;
            heatmap.data[index] = 64;
            heatmap.data[index + 1] = 101;
            heatmap.data[index + 2] = 144;
            continue;
        }
        if (r[index] !== w[index] || r[index + 1] !== w[index + 1] ||
            r[index + 2] !== w[index + 2] || r[index + 3] !== w[index + 3]) {
            mismatched++;
            if ([0, 1, 2, 3].some(channel => Math.abs(r[index + channel] - w[index + channel]) > 16)) {
                above16++;
            }
            heatmap.data[index] = 255;
            heatmap.data[index + 1] = 20;
            heatmap.data[index + 2] = 50;
        } else {
            const gray = Math.round(48 + (r[index] + r[index + 1] + r[index + 2]) / 5);
            heatmap.data[index] = gray;
            heatmap.data[index + 1] = gray;
            heatmap.data[index + 2] = gray;
        }
    }
    const compared = width * height - masked;
    return {
        heatmap, masked, compared, mismatched, above16,
        percentage: compared ? mismatched * 100 / compared : null,
        percentageAbove16: compared ? above16 * 100 / compared : null
    };
}

async function diffState(profile, {name}) {
    const dir = join(out, profile, name);
    await mkdir(dir, {recursive: true});
    for (const file of ['reference.png', 'diff.png', 'result.json']) {
        await rm(join(dir, file), {force: true});
    }
    const source = process.env.REFERENCE_SOURCE === 'hosted' ? 'hosted' : 'local';
    const referenceBase = join(referenceDir(profile, source), name);
    const referenceFile = join(referenceBase, 'reference.png');
    const [referenceBytes, rustwarpBytes] = await Promise.all([
        readOptional(referenceFile),
        readOptional(join(dir, 'rustwarp.png'))
    ]);
    if (referenceBytes) await copyFile(referenceFile, join(dir, 'reference.png'));
    const result = {profile, state: name, reference: !!referenceBytes, rustwarp: !!rustwarpBytes};
    if (!referenceBytes || !rustwarpBytes) return {...result, status: 'missing'};
    const reference = PNG.sync.read(referenceBytes);
    const rustwarp = PNG.sync.read(rustwarpBytes);
    const dpr = profiles[profile].deviceScaleFactor;
    if ([reference, rustwarp].some(png => png.width !== viewport.width * dpr || png.height !== viewport.height * dpr)) {
        const dimensions = ({width, height}) => `${width}×${height}`;
        return {...result, status: 'error', error: `Invalid dimensions (${dimensions(reference)} and ${dimensions(rustwarp)})`};
    }
    const layout = JSON.parse(await readFile(join(referenceBase, 'layout.json'), 'utf8'));
    const {heatmap, ...counts} = compare(reference, rustwarp, layout.masks, dpr);
    await writeFile(join(dir, 'diff.png'), PNG.sync.write(heatmap));
    return {...result, ...counts, status: counts.mismatched ? 'different' : 'match'};
}

function renderReport(results) {
    const escape = value => String(value).replace(/[&<>"']/g, character => ({
        '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'
    })[character]);
    const rows = results.map(result => {
        const dir = `${result.profile}/${result.state}`;
        const label = result.error ?? (result.status === 'missing'
            ? `Missing ${[!result.reference && 'reference', !result.rustwarp && 'RustWarp'].filter(Boolean).join(' and ')}`
            : `${result.mismatched.toLocaleString('en')} of ${result.compared.toLocaleString('en')} pixels differ (${result.percentage?.toFixed(6) ?? 'n/a'}%)${result.masked ? `, ${result.masked.toLocaleString('en')} masked` : ''}`);
        const figure = (file, title) =>
            `<figure><a href="${dir}/${file}"><img src="${dir}/${file}" loading="lazy" alt="${title}"></a><figcaption>${title}</figcaption></figure>`;
        return `<details class="${result.status}"><summary><strong>${dir}</strong><span>${escape(label)}</span></summary><div class="images">` +
            (result.reference ? figure('reference.png', 'TurboWarp') : '') +
            (result.rustwarp ? figure('rustwarp.png', 'RustWarp') : '') +
            (result.compared === undefined ? '' : figure('diff.png', 'Difference')) +
            '</div></details>';
    }).join('\n');
    return `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>RustWarp pixel comparison</title>
<style>
:root { color-scheme: light dark; font-family: system-ui, sans-serif }
body { margin: 2rem auto; padding: 0 1rem; max-width: 100rem }
details { border-top: 1px solid #8886; padding: .8rem 0 }
summary { cursor: pointer }
summary span { margin-left: 1rem }
.different summary span, .error summary span { color: light-dark(#9f1221, #ffa4a4) }
.images { display: flex; flex-wrap: wrap; gap: .75rem; margin-top: 1rem }
figure { flex: 1 1 320px; margin: 0; min-width: 0 }
img { display: block; width: 100% }
figcaption { margin-top: .25rem }
</style>
<h1>RustWarp pixel comparison</h1>
<p>Red pixels differ. Blue pixels are masked. Open a screenshot to see it at full size.</p>
${rows}
</html>\n`;
}

await mkdir(out, {recursive: true});
const results = [];
for (const profile of names) {
    for (const state of states) {
        let result;
        try {
            result = await diffState(profile, state);
        } catch (error) {
            result = {profile, state: state.name, status: 'error', error: error.message};
        }
        await writeJson(join(out, profile, state.name, 'result.json'), result);
        results.push(result);
    }
}
await writeJson(join(out, 'results.json'), results);
await writeFile(join(out, 'index.html'), renderReport(results));
const counts = Object.groupBy(results, result => result.status);
console.log(Object.entries(counts).map(([status, rows]) => `${rows.length} ${status}`).join(', '));
console.log(join(out, 'index.html'));
if (counts.different || counts.error) process.exitCode = 1;
