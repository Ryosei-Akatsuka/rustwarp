import {execFileSync} from 'node:child_process';
import {createReadStream} from 'node:fs';
import {readFile, stat} from 'node:fs/promises';
import {createServer} from 'node:http';
import {extname, join, resolve, sep} from 'node:path';
import {out} from './common.mjs';

export const commit = '28132778f766e97d1cc7553bc5e4f269c6737bb8';
export const packageVersion = '3.2.37';

const mime = {
    '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.js': 'text/javascript',
    '.json': 'application/json', '.svg': 'image/svg+xml', '.png': 'image/png',
    '.jpg': 'image/jpeg', '.gif': 'image/gif', '.wav': 'audio/wav', '.mp3': 'audio/mpeg',
    '.woff': 'font/woff', '.woff2': 'font/woff2', '.wasm': 'application/wasm'
};

export async function withReference(callback) {
    const override = process.env.REFERENCE_URL;
    if (override) {
        if (new URL(override).origin !== 'https://turbowarp.org') {
            throw new Error('Use REFERENCE_BUILD for a local build or REFERENCE_URL for the hosted TurboWarp editor.');
        }
        const version = process.env.REFERENCE_VERSION;
        if (!version) throw new Error('Set REFERENCE_VERSION to the observed hosted TurboWarp version.');
        return callback(override, {source: 'hosted', version});
    }
    const provenance = {source: 'local', commit, packageVersion};

    const checkout = resolve(process.env.REFERENCE_BUILD ?? join(out, 'scratch-gui'));
    const marker = await readFile(join(checkout, '.pixel-reference-commit'), 'utf8').catch(() => '');
    // A prepared Git checkout is also usable, provided it points at the pin.
    const actualCommit = marker.trim() || (() => {
        try {
            return execFileSync('git', ['rev-parse', 'HEAD'], {cwd: checkout, stdio: ['ignore', 'pipe', 'ignore']})
                .toString().trim();
        } catch {
            return '';
        }
    })();
    if (actualCommit !== commit) throw new Error('Prepare the pinned reference build as described in docs/pixel-parity.md.');
    const build = join(checkout, 'build');
    await stat(join(build, 'editor.html'));

    const server = createServer(async (request, response) => {
        try {
            const pathname = decodeURIComponent(new URL(request.url, 'http://localhost').pathname);
            let path = resolve(build, '.' + pathname);
            if (path !== build && !path.startsWith(build + sep)) {
                response.writeHead(403).end();
                return;
            }
            if (pathname.endsWith('/')) path = join(path, 'index.html');
            const file = await stat(path);
            if (!file.isFile()) {
                response.writeHead(404).end();
                return;
            }
            response.writeHead(200, {
                'Content-Type': mime[extname(path)] ?? 'application/octet-stream',
                'Content-Length': file.size,
                'Document-Isolation-Policy': 'isolate-and-credentialless'
            });
            createReadStream(path).on('error', () => response.destroy()).pipe(response);
        } catch {
            response.writeHead(404).end();
        }
    });
    await new Promise((resolve, reject) => {
        server.once('error', reject);
        server.listen(0, '127.0.0.1', resolve);
    });
    try {
        await callback(`http://127.0.0.1:${server.address().port}/editor.html`, provenance);
    } finally {
        await new Promise(resolve => server.close(resolve));
    }
}
