import {rm} from 'node:fs/promises';
import {join} from 'node:path';
import {out, profiles, screenshot, selection, settle, viewport, withBrowser, withPage} from './common.mjs';

const {names, states} = selection('canonical');
const url = new URL(process.env.RUSTWARP_URL ?? 'http://127.0.0.1:5173/');
url.searchParams.set('pixeltest', '1');

for (const profile of names) {
    for (const {name} of states) {
        await rm(join(out, profile, name, 'rustwarp.png'), {force: true});
    }
}

try {
    const response = await fetch(url, {signal: AbortSignal.timeout(3000)});
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    await response.body?.cancel();
} catch (error) {
    console.log(`RustWarp capture skipped. ${url.href} is unavailable (${error.message}).`);
    process.exit(0);
}

await withBrowser(async browser => {
    let failures = 0;
    for (const profile of names) {
        const options = {
            profile, viewport, locale: profiles[profile].locale,
            devicePixelRatio: profiles[profile].deviceScaleFactor
        };
        let hookAvailable = true;
        for (const {name} of states) {
            try {
                await withPage(browser, profile, async page => {
                    await page.goto(url.href, {waitUntil: 'domcontentloaded', timeout: 15000});
                    const hasHook = await page.waitForFunction(
                        () => typeof window.rustwarpTest?.goto === 'function', null, {timeout: 8000}
                    ).then(() => true, error => {
                        if (error.name === 'TimeoutError') return false;
                        throw error;
                    });
                    if (!hasHook) {
                        hookAvailable = false;
                        return;
                    }
                    const resolved = await page.evaluate(async ({name, options}) => {
                        let timer;
                        try {
                            return await Promise.race([
                                window.rustwarpTest.goto(name, options),
                                new Promise((_, reject) => {
                                    timer = setTimeout(() => reject(new Error('goto timed out')), 10000);
                                })
                            ]);
                        } finally {
                            clearTimeout(timer);
                        }
                    }, {name, options});
                    if (resolved !== true) {
                        if (resolved === false) {
                            console.log(`Skipped ${profile}/${name}: state is unimplemented.`);
                            return;
                        }
                        throw new Error('goto must resolve to true or false');
                    }
                    await settle(page);
                    await screenshot(page, join(out, profile, name), 'rustwarp.png');
                    console.log(`Captured ${profile}/${name}`);
                });
                if (!hookAvailable) {
                    console.log(`Skipped ${profile}: window.rustwarpTest.goto is unavailable.`);
                    break;
                }
            } catch (error) {
                failures++;
                console.error(`${profile}/${name}: ${error.message}`);
            }
        }
    }
    if (failures) process.exitCode = 1;
});
