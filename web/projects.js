// Project data, web stores and token lookup follow TurboWarp scratch-gui (GPL-3.0).
import ScratchStorage from '@turbowarp/scratch-storage';
import defaultProject from './default-project/project.json';
import backdrop from './default-project/cd21514d0531fdffb22204e0ec5ed84a.svg?raw';
import costume from './default-project/dango-cat.svg?raw';

const PROJECT_HOST = 'https://projects.scratch.mit.edu';
const ASSET_HOST = 'https://assets.scratch.mit.edu';
const METADATA_HOSTS = ['trampoline.turbowarp.org', 'trampoline.turbowarp.xyz'];

export function createStorage() {
    const storage = new ScratchStorage();
    const {AssetType, DataFormat} = storage;
    const encoder = new TextEncoder();
    storage.cache(AssetType.ImageVector, DataFormat.SVG, encoder.encode(backdrop),
        'cd21514d0531fdffb22204e0ec5ed84a');
    storage.cache(AssetType.ImageVector, DataFormat.SVG, encoder.encode(costume),
        '927d672925e7b99f7813735c484c6922');

    storage.addWebStore([AssetType.Project], asset => `${PROJECT_HOST}/${asset.assetId}`);
    storage.addWebStore([AssetType.ImageVector, AssetType.ImageBitmap, AssetType.Sound, AssetType.Font],
        asset => `${ASSET_HOST}/internalapi/asset/${asset.assetId}.${asset.dataFormat}/get/`);
    return storage;
}

export class ProjectUnsharedError extends Error {
    constructor(message = 'Project is unshared') {
        super(message);
        this.name = 'ProjectUnsharedError';
    }
}

export class ProjectUnavailableLegalReasons extends Error {
    constructor(message = 'Project is unavailable due to legal reasons', moreUrl = null) {
        super(message);
        this.name = 'ProjectUnavailableLegalReasons';
        this.moreUrl = moreUrl;
    }
}

export class ProjectFetchError extends Error {
    constructor(message) {
        super(message);
        this.name = 'ProjectFetchError';
    }
}

export async function fetchProjectMeta(id) {
    let firstError;
    const query = new URLSearchParams({rudebuster: Math.random()});
    for (const host of METADATA_HOSTS) {
        let response;
        try {
            response = await fetch(`https://${host}/api/projects/${id}?${query}`);
            if (response.status === 400 || response.status === 404) {
                throw new ProjectUnsharedError(`HTTP ${response.status}`);
            }
            if (response.status === 451) {
                const body = await response.json().catch(() => ({}));
                const moreUrl = typeof body?.url === 'string' ? body.url : null;
                throw new ProjectUnavailableLegalReasons('HTTP 451', moreUrl);
            }
            if (!response.ok) throw new Error(`HTTP ${response.status}`);
            return await response.json();
        } catch (error) {
            if (error instanceof ProjectUnsharedError || error instanceof ProjectUnavailableLegalReasons) {
                throw error;
            }
            if ([400, 404, 451].includes(response?.status)) throw error;
            firstError ??= error;
        }
    }
    throw firstError;
}

async function fetchProject(url) {
    const response = await fetch(url);
    if (!response.ok) throw new ProjectFetchError(`Could not load project: HTTP ${response.status}`);
    return response.arrayBuffer();
}

export function loadProjectUrl(url) {
    url = url.trim();
    if (!url) throw new Error('A project URL is required');
    if (!/^(https?|data):/i.test(url)) url = `https://${url}`;
    return fetchProject(url);
}

export async function loadProjectId(input, onMeta) {
    const [id, query] = input.replace(/^#/, '').split('?');
    if (id === '0') return defaultProject;
    if (!/^\d+$/.test(id)) throw new Error(`Invalid Scratch project ID: ${id}`);
    const explicitToken = new URLSearchParams(query).get('token') ??
        new URLSearchParams(location.search).get('token');
    let token = explicitToken;
    if (!token) {
        const meta = await fetchProjectMeta(id);
        onMeta?.(meta);
        token = meta?.project_token;
    } else if (typeof onMeta === 'function') {
        fetchProjectMeta(id).then(onMeta).catch(() => {});
    }
    const url = new URL(`${PROJECT_HOST}/${id}`);
    if (token) url.searchParams.set('token', token);
    return fetchProject(url);
}

export async function fetchFeaturedProjects(studioId = '27205657', offset = 0) {
    let firstError;
    const safeStudio = encodeURIComponent(String(studioId || '27205657'));
    const safeOffset = Math.max(0, Math.floor(Number(offset) || 0));
    for (const host of METADATA_HOSTS) {
        try {
            const response = await fetch(`https://${host}/api/studios/${safeStudio}/projects?offset=${safeOffset}`);
            if (!response.ok) throw new Error(`HTTP ${response.status}`);
            const list = await response.json();
            if (!Array.isArray(list)) return [];
            return list
                .filter(item => item && item.id != null)
                .map(item => {
                    const id = String(item.id);
                    return {
                        id,
                        title: typeof item.title === 'string' ? item.title : '',
                        author: typeof item.username === 'string'
                            ? item.username
                            : (typeof item.author?.username === 'string' ? item.author.username : ''),
                        thumbnail: `https://trampoline.turbowarp.org/thumbnails/${id}`,
                    };
                });
        } catch (error) {
            firstError ??= error;
        }
    }
    throw firstError ?? new Error('Could not fetch featured projects');
}

export function extractProjectIdFromLocation() {
    const hash = location.hash;
    const hashMatch =
        /^#(\d+)(?:\?|\/|$)/.exec(hash) ||
        /^#(?:embed|player|editor|fullscreen)\/(\d+)(?:\?|\/|$)/i.exec(hash);
    if (hashMatch) return hashMatch[1];
    const pathMatch = /\/(\d+)(?:\/(?:embed|fullscreen|editor|player))?\/?$/i.exec(location.pathname);
    if (pathMatch) return pathMatch[1];
    return null;
}

export function parseRouteFromLocation(pathname = location.pathname, search = location.search, hash = location.hash) {
    const params = new URLSearchParams(search);
    const truthy = name =>
        params.has(name) && !['0', 'false', 'no', 'off'].includes((params.get(name) || '').toLowerCase());
    const pathLower = pathname.replace(/\/+$/, '').toLowerCase();
    const hashPart = hash.replace(/^#/, '').split('?')[0];
    const hashLower = hashPart.toLowerCase();

    const embedded =
        pathLower.endsWith('/embed') || pathLower.endsWith('/embed.html') ||
        hashLower === 'embed' || hashLower.startsWith('embed/') || hashLower.endsWith('/embed') ||
        truthy('embed');
    const editorExplicit =
        pathLower.endsWith('/editor') || pathLower.endsWith('/editor.html') ||
        hashLower === 'editor' || hashLower.startsWith('editor/') || hashLower.endsWith('/editor');
    const playerExplicit =
        pathLower.endsWith('/player') || pathLower.endsWith('/player.html') ||
        hashLower === 'player' || hashLower.startsWith('player/') || hashLower.endsWith('/player') ||
        truthy('player');
    const fullscreenExplicit =
        pathLower.endsWith('/fullscreen') || pathLower.endsWith('/fullscreen.html') ||
        hashLower === 'fullscreen' || hashLower.startsWith('fullscreen/') || hashLower.endsWith('/fullscreen') ||
        truthy('fullscreen');

    const fullscreen = !embedded && fullscreenExplicit;
    const playerOnly = embedded || (!editorExplicit && (playerExplicit || fullscreenExplicit));

    const hashIdMatch =
        /^(\d+)(?:\/|$)/.exec(hashPart) ||
        /^(?:embed|player|editor|fullscreen)\/(\d+)(?:\/|$)/i.exec(hashPart);
    const pathIdMatch = /\/(\d+)(?:\/(?:embed|fullscreen|editor|player))?\/?$/i.exec(pathname);
    const projectId = hashIdMatch?.[1] ?? pathIdMatch?.[1] ?? null;

    return {embedded, playerOnly, fullscreen, projectId};
}

export function initialProject(onMeta) {
    const url = new URLSearchParams(location.search).get('project_url');
    if (url) return loadProjectUrl(url);
    const id = extractProjectIdFromLocation();
    if (id) {
        const hashQuery = location.hash.includes('?') ? location.hash.slice(location.hash.indexOf('?')) : '';
        return loadProjectId(`${id}${hashQuery}`, onMeta);
    }
    return defaultProject;
}

export {defaultProject};
