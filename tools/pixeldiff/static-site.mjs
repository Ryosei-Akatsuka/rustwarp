import {createReadStream} from 'node:fs';
import {stat} from 'node:fs/promises';
import {createServer} from 'node:http';
import {extname, join, resolve, sep} from 'node:path';

const mime = {
    '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.js': 'text/javascript',
    '.json': 'application/json', '.svg': 'image/svg+xml', '.png': 'image/png',
    '.jpg': 'image/jpeg', '.gif': 'image/gif', '.wav': 'audio/wav', '.mp3': 'audio/mpeg',
    '.woff': 'font/woff', '.woff2': 'font/woff2', '.wasm': 'application/wasm'
};

export async function withStaticSite(build, callback) {
    build = resolve(build);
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
        await callback(`http://127.0.0.1:${server.address().port}/`);
    } finally {
        server.closeAllConnections();
        await new Promise(resolve => server.close(resolve));
    }
}
