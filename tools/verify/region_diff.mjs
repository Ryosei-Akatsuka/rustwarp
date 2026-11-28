#!/usr/bin/env node
// Per-Region Pixel Parity Analyzer for RustWarp vs Reference TurboWarp.
//
// Partitions canonical 1280x720 (scaled by --dpr) captures into the 11 UI chrome/editor
// regions tracked in docs/pixel-parity.md and emits a Markdown summary table (plus optional JSON).
//
// Usage:
//   node tools/verify/region_diff.mjs <ref.png> <rw.png> [--dpr=1] [--json=<path>]
//   node tools/verify/region_diff.mjs --shots=<dir> [--filter=<substr>] [--dpr=1] [--json=<path>]
//   node tools/verify/region_diff.mjs --self-test

import { existsSync, readdirSync, readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { parseArgs } from 'node:util';

let cachedPngClass = null;
function getPngClass() {
    if (cachedPngClass) return cachedPngClass;
    const candidates = [
        new URL('../pixeldiff/package.json', import.meta.url),
        new URL('../../web/package.json', import.meta.url),
        new URL('./package.json', import.meta.url),
    ];
    for (const candidate of candidates) {
        try {
            const req = createRequire(candidate);
            const mod = req('pngjs');
            if (mod?.PNG) {
                cachedPngClass = mod.PNG;
                return cachedPngClass;
            }
        } catch {
            // Try next resolution root
        }
    }
    throw new Error(
        'Could not resolve "pngjs". Install dependencies in tools/pixeldiff (npm ci) or web (npm ci).'
    );
}

// Canonical 1280x720 CSS-pixel region bounds [x0, y0, x1, y1] matching the baseline
// e455314 (Verify 46125940078) audit in docs/pixel-parity.md.
export const REGIONS_CSS = [
    { id: 'menu_bar', bounds: [0, 0, 1280, 48] },
    { id: 'tabs_bar', bounds: [0, 48, 782, 92] },
    { id: 'stage_header', bounds: [782, 48, 1280, 92] },
    { id: 'category_rail', bounds: [0, 92, 60, 686] },
    { id: 'flyout', bounds: [60, 92, 310, 686] },
    { id: 'workspace', bounds: [310, 92, 782, 686] },
    { id: 'backpack_bar', bounds: [0, 686, 782, 720] },
    { id: 'stage', bounds: [782, 92, 1280, 464] },
    { id: 'sprite_info', bounds: [782, 464, 1280, 560] },
    { id: 'sprite_list', bounds: [782, 560, 1208, 720] },
    { id: 'stage_selector', bounds: [1208, 464, 1280, 720] },
];

function scaleBounds([x0, y0, x1, y1], dpr, width, height) {
    const sx0 = Math.max(0, Math.min(width, Math.round(x0 * dpr)));
    const sy0 = Math.max(0, Math.min(height, Math.round(y0 * dpr)));
    const sx1 = Math.max(sx0, Math.min(width, Math.round(x1 * dpr)));
    const sy1 = Math.max(sy0, Math.min(height, Math.round(y1 * dpr)));
    return [sx0, sy0, sx1, sy1];
}

export function diffBounds(refPng, rwPng, [x0, y0, x1, y1]) {
    let total = 0;
    let exact = 0;
    let gt16 = 0;
    let gt64 = 0;
    let sumAbsRgb = 0;
    let sumSqRgb = 0;

    for (let y = y0; y < y1; y++) {
        for (let x = x0; x < x1; x++) {
            const iRef = (y * refPng.width + x) * 4;
            const iRw = (y * rwPng.width + x) * 4;
            const dr = Math.abs(refPng.data[iRef] - rwPng.data[iRw]);
            const dg = Math.abs(refPng.data[iRef + 1] - rwPng.data[iRw + 1]);
            const db = Math.abs(refPng.data[iRef + 2] - rwPng.data[iRw + 2]);
            const da = Math.abs(refPng.data[iRef + 3] - rwPng.data[iRw + 3]);
            const maxCh = Math.max(dr, dg, db, da);
            total++;
            if (maxCh > 0) exact++;
            if (maxCh > 16) gt16++;
            if (maxCh > 64) gt64++;
            sumAbsRgb += dr + dg + db;
            sumSqRgb += dr * dr + dg * dg + db * db;
        }
    }

    const denom = total || 1;
    const channels = denom * 3;
    return {
        totalPx: total,
        exactPx: exact,
        exactPct: Number(((exact * 100) / denom).toFixed(3)),
        gt16Px: gt16,
        gt16Pct: Number(((gt16 * 100) / denom).toFixed(3)),
        gt64Px: gt64,
        gt64Pct: Number(((gt64 * 100) / denom).toFixed(3)),
        mae: Number((sumAbsRgb / channels).toFixed(3)),
        rmse: Number(Math.sqrt(sumSqRgb / channels).toFixed(3)),
    };
}

export function analyzePair(refPng, rwPng, dpr = 1) {
    const width = Math.min(refPng.width, rwPng.width);
    const height = Math.min(refPng.height, rwPng.height);
    const full = diffBounds(refPng, rwPng, [0, 0, width, height]);
    const regions = REGIONS_CSS.map(region => {
        const bounds = scaleBounds(region.bounds, dpr, width, height);
        const stats = diffBounds(refPng, rwPng, bounds);
        const share16Pct = full.gt16Px > 0
            ? Number(((stats.gt16Px * 100) / full.gt16Px).toFixed(2))
            : 0;
        return {
            id: region.id,
            cssBounds: region.bounds,
            deviceBounds: bounds,
            share16Pct,
            ...stats,
        };
    }).sort((a, b) => b.gt16Px - a.gt16Px);

    return { width, height, dpr, full, regions };
}

export function formatSingleMarkdown(label, report) {
    const lines = [
        `### Region Diff: \`${label}\` (${report.width}×${report.height} @ DPR ${report.dpr})`,
        '',
        `- **Full-screen:** \`>16/255\` **${report.full.gt16Pct.toFixed(3)}%** (${report.full.gt16Px} px), ` +
            `\`>64/255\` **${report.full.gt64Pct.toFixed(3)}%**, ` +
            `exact **${report.full.exactPct.toFixed(3)}%**, MAE **${report.full.mae.toFixed(3)}**`,
        '',
        '| Region | CSS Rect `[x0,y0,x1,y1]` | `>16/255` % | `>64/255` % | Exact % | Diff Share % | MAE |',
        '| --- | --- | ---: | ---: | ---: | ---: | ---: |',
    ];
    for (const r of report.regions) {
        lines.push(
            `| \`${r.id}\` | \`[${r.cssBounds.join(',')}]\` | ${r.gt16Pct.toFixed(2)}% | ` +
                `${r.gt64Pct.toFixed(2)}% | ${r.exactPct.toFixed(2)}% | ${r.share16Pct.toFixed(1)}% | ${r.mae.toFixed(2)} |`
        );
    }
    lines.push('');
    return lines.join('\n');
}

export function formatMatrixMarkdown(results) {
    const caseIds = results.map(r => r.caseId);
    const lines = [
        '## Per-Region Pixel Parity Matrix (`>16/255`)',
        '',
        `| Region | CSS Rect \`[x0,y0,x1,y1]\` | ${caseIds.map(id => `\`${id}\``).join(' | ')} |`,
        `| --- | --- | ${caseIds.map(() => '---:').join(' | ')} |`,
        `| **\`full\`** | \`[0,0,1280,720]\` | ${results.map(r => `**${r.report.full.gt16Pct.toFixed(3)}%**`).join(' | ')} |`,
    ];
    for (const region of REGIONS_CSS) {
        const cells = results.map(r => {
            const match = r.report.regions.find(x => x.id === region.id);
            return match ? `${match.gt16Pct.toFixed(2)}%` : 'n/a';
        });
        lines.push(`| \`${region.id}\` | \`[${region.bounds.join(',')}]\` | ${cells.join(' | ')} |`);
    }
    lines.push('');
    return lines.join('\n');
}

function readPng(filePath) {
    const PNG = getPngClass();
    return PNG.sync.read(readFileSync(filePath));
}

function runSelfTest() {
    const ref = { width: 1280, height: 720, data: Buffer.alloc(1280 * 720 * 4, 255) };
    const rw = { width: 1280, height: 720, data: Buffer.alloc(1280 * 720 * 4, 255) };
    // Paint a deterministic 20x10 red block inside backpack_bar [0, 686, 782, 720]
    for (let y = 694; y < 704; y++) {
        for (let x = 10; x < 30; x++) {
            const i = (y * 1280 + x) * 4;
            rw.data[i] = 255;
            rw.data[i + 1] = 0;
            rw.data[i + 2] = 0;
            rw.data[i + 3] = 255;
        }
    }
    const report = analyzePair(ref, rw, 1);
    const bp = report.regions.find(r => r.id === 'backpack_bar');
    if (!bp || bp.gt16Px !== 200 || report.full.gt16Px !== 200 || bp.share16Pct !== 100) {
        throw new Error(`Self-test mismatch: ${JSON.stringify({ full: report.full, bp })}`);
    }
    const md = formatSingleMarkdown('self-test', report);
    if (!md.includes('`backpack_bar`') || !md.includes('100.0%')) {
        throw new Error(`Markdown formatting check failed:\n${md}`);
    }
    console.log('region_diff.mjs self-test passed (200/200 px attributed to backpack_bar)');
}

function printUsage() {
    console.log(`Usage:
  node tools/verify/region_diff.mjs <ref.png> <rw.png> [--dpr=1] [--json=<path>]
  node tools/verify/region_diff.mjs --shots=<dir> [--filter=<substr>] [--dpr=1] [--json=<path>]
  node tools/verify/region_diff.mjs --self-test`);
}

function main() {
    const { values, positionals } = parseArgs({
        args: process.argv.slice(2),
        allowPositionals: true,
        options: {
            shots: { type: 'string', default: '' },
            filter: { type: 'string', default: '' },
            dpr: { type: 'string', default: '1' },
            json: { type: 'string', default: '' },
            'self-test': { type: 'boolean', default: false },
            help: { type: 'boolean', short: 'h', default: false },
        },
        strict: true,
    });

    if (values.help) {
        printUsage();
        return;
    }
    if (values['self-test']) {
        runSelfTest();
        return;
    }

    const dpr = Number(values.dpr);
    if (!Number.isFinite(dpr) || dpr <= 0 || dpr > 4) {
        throw new Error(`Invalid --dpr value: ${values.dpr}`);
    }

    if (values.shots) {
        const shotsDir = resolve(values.shots);
        const filter = values.filter.trim().toLowerCase();
        const entries = readdirSync(shotsDir, { withFileTypes: true })
            .filter(d => d.isDirectory() && (!filter || d.name.toLowerCase().includes(filter)))
            .map(d => d.name)
            .sort();
        const results = [];
        for (const caseId of entries) {
            const refPath = join(shotsDir, caseId, 'ref.png');
            const rwPath = join(shotsDir, caseId, 'rw.png');
            if (!existsSync(refPath) || !existsSync(rwPath)) continue;
            results.push({
                caseId,
                report: analyzePair(readPng(refPath), readPng(rwPath), dpr),
            });
        }
        if (results.length === 0) {
            throw new Error(`No ref.png + rw.png pairs found under ${shotsDir}`);
        }
        process.stdout.write(formatMatrixMarkdown(results));
        for (const item of results) {
            process.stdout.write(formatSingleMarkdown(item.caseId, item.report));
        }
        if (values.json) {
            const outPath = resolve(values.json);
            mkdirSync(dirname(outPath), { recursive: true });
            writeFileSync(outPath, JSON.stringify({ dpr, cases: results }, null, 2));
        }
        return;
    }

    if (positionals.length !== 2) {
        printUsage();
        process.exitCode = 1;
        return;
    }

    const [refPath, rwPath] = positionals.map(p => resolve(p));
    const report = analyzePair(readPng(refPath), readPng(rwPath), dpr);
    process.stdout.write(formatSingleMarkdown(`${refPath} vs ${rwPath}`, report));
    if (values.json) {
        const outPath = resolve(values.json);
        mkdirSync(dirname(outPath), { recursive: true });
        writeFileSync(outPath, JSON.stringify(report, null, 2));
    }
}

if (import.meta.url === `file://${process.argv[1]}`) {
    main();
}
