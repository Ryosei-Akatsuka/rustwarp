// SPDX-License-Identifier: GPL-3.0-only
//
// TurboWarp-compatible URL routing.
//
// Source of truth:
// - `reference/scratch-gui/src/lib/tw-state-manager-hoc.jsx`
//   (`Router`, `HashRouter`, `FileHashRouter`, `WildcardRouter`, and the
//   `onhashchange`/`onpathchange`/`generateURL` contract)
// - `reference/scratch-gui/src/lib/hash-parser-hoc.jsx` (legacy `#<id>` URLs)
// - `reference/scratch-gui/src/lib/tw-navigation-utils.js`
//   (`searchParamsToString`, `setSearchParams`)
// - `reference/scratch-gui/src/playground/embed.jsx` (embed project id lookup)
//
// turbowarp.org runs the wildcard router with ROOT = '/':
//
//   /                       homepage (player-only interface)
//   /<id>                   project page (player-only)
//   /<id>/editor            editor
//   /<id>/fullscreen        fullscreen player
//   /<id>/embed             transparent embed player
//   /editor /fullscreen /embed /addons     default-project variants
//
// Every function here is pure so `web/tests/routing.mjs` can assert the matrix
// without a browser.

/** Route root, identical to scratch-gui's `process.env.ROOT` with a trailing slash. */
export const ROUTE_ROOT = '/';

/** scratch-gui `reducers/project-state.js` `defaultProjectId`. */
export const DEFAULT_PROJECT_ID = '0';

/** Route modes, named after the URL segment that selects them. */
export const MODE = {
    home: 'home',
    player: 'player',
    editor: 'editor',
    fullscreen: 'fullscreen',
    embed: 'embed',
    addons: 'addons',
};

/**
 * File-style entry points that TurboWarp also ships (`editor.html`,
 * `fullscreen.html`, `embed.html`, `addons.html`). Cloudflare Pages redirects
 * `X.html` to `X`, but a local static server or a `file://` build still serves
 * the extensions, so both spellings must resolve to the same mode.
 */
const FILE_ROUTES = {
    'index.html': MODE.home,
    'player.html': MODE.player,
    'editor.html': MODE.editor,
    'fullscreen.html': MODE.fullscreen,
    'embed.html': MODE.embed,
    'addons.html': MODE.addons,
};

/**
 * Legacy hash ids (`hash-parser-hoc.jsx:56`: `location.hash.match(/#(\d+)/)`).
 * Also accepts the `#<mode>/<id>` and `#<id>/<mode>` spellings this project
 * has always accepted via `early-preload.js`, so old links keep working.
 */
export function readHashRoute(hash = '') {
    const raw = (hash || '').replace(/^#/, '');
    if (!raw) return null;
    const queryIndex = raw.indexOf('?');
    const path = (queryIndex >= 0 ? raw.slice(0, queryIndex) : raw)
        .replace(/^\/+|\/+$/g, '');
    const query = queryIndex >= 0 ? raw.slice(queryIndex + 1) : '';
    const modeFirst = /^(embed|player|editor|fullscreen|addons)\/(\d+)$/i.exec(path);
    const idFirst = /^(\d+)(?:\/(embed|player|editor|fullscreen|addons))?$/i.exec(path);
    if (!modeFirst && !idFirst) return null;
    return {
        projectId: modeFirst ? modeFirst[2] : idFirst[1],
        mode: (modeFirst ? modeFirst[1] : (idFirst[2] || '')).toLowerCase(),
        query,
        raw,
    };
}

/** `WildcardRouter.parseURL`: split a pathname into project id + page type. */
export function splitWildcardPath(pathname = '/') {
    let path = pathname || ROUTE_ROOT;
    path = path.startsWith(ROUTE_ROOT) ? path.slice(ROUTE_ROOT.length) : path.replace(/^\/+/, '');
    path = path.replace(/\/+$/, '');
    const parts = path === '' ? [] : path.split('/');
    const first = parts[0] ?? '';
    const hasId = /^\d+$/.test(first);
    const segment = (hasId ? (parts[1] ?? '') : first).toLowerCase();
    return {
        projectId: hasId ? first : null,
        hasId,
        segment,
        remaining: hasId ? parts.slice(2) : parts.slice(1),
    };
}

/** Maps a path segment (`editor`, `editor.html`, …) to a route mode. */
export function modeForSegment(segment) {
    if (!segment) return null;
    const name = segment.toLowerCase();
    if (Object.hasOwn(FILE_ROUTES, name)) return FILE_ROUTES[name];
    if (name === 'editor') return MODE.editor;
    if (name === 'fullscreen') return MODE.fullscreen;
    if (name === 'embed') return MODE.embed;
    if (name === 'player') return MODE.player;
    if (name === 'addons') return MODE.addons;
    return null;
}

const truthyParam = (params, name) => params.has(name) &&
    !['0', 'false', 'no', 'off'].includes((params.get(name) || '').toLowerCase());

/**
 * Resolves the current location into a route.
 *
 * The pathname is authoritative whenever it names a page type, exactly like
 * `WildcardRouter.parseURL` (the URL, not a query parameter, decides the mode
 * on turbowarp.org). Query parameters only pick a mode for the bare `/`
 * entry point, which is how this project has always accepted the legacy
 * `?embed` / `?player` / `?fullscreen` forms.
 *
 * `home` (bare `/`) currently boots the editor because RustWarp has no
 * homepage interface yet; the wildcard number routes below already match
 * turbowarp.org (`/<id>` is the player page). The homepage itself is the
 * separate project-page task.
 */
export function resolveRoute({
    pathname = '/',
    search = '',
    hash = '',
    protocol = 'http:',
    homeMode = MODE.editor,
} = {}) {
    const params = new URLSearchParams(search);
    const hashRoute = readHashRoute(hash);
    const {projectId, hasId, segment} = splitWildcardPath(pathname);

    // A HashRouter-style URL only exists off the wildcard routes; when it does
    // the hash wins over the path so `#104` keeps loading project 104.
    let pathMode = modeForSegment(segment);
    let pathId = projectId;

    if (hashRoute) {
        pathId = hashRoute.projectId;
        if (!pathMode && hashRoute.mode) pathMode = modeForSegment(hashRoute.mode);
    }

    let mode = pathMode;
    if (!mode) {
        if (truthyParam(params, 'fullscreen')) mode = MODE.fullscreen;
        else if (truthyParam(params, 'embed')) mode = MODE.embed;
        else if (truthyParam(params, 'player')) mode = MODE.player;
        else if (hasId) mode = MODE.player; // turbowarp.org/<id> is the project page
        else mode = homeMode;
    }

    const addons = mode === MODE.addons;
    const embedded = mode === MODE.embed;
    const fullscreen = mode === MODE.fullscreen;
    const playerOnly = !addons && (embedded || fullscreen || mode === MODE.player || mode === MODE.home && homeMode !== MODE.editor);

    return {
        mode,
        addons,
        embedded,
        fullscreen,
        playerOnly,
        projectId: pathId && pathId !== DEFAULT_PROJECT_ID ? pathId : null,
        // The file-style entry points below are addressed by pathname alone.
        hasPathId: hasId || Boolean(hashRoute),
        hashRoute,
    };
}

/**
 * `WildcardRouter.generateURL`: `<root><id?>/<mode?>`. The default project
 * omits the id, fullscreen wins over editor, and only editor needs a suffix
 * (the bare `/<id>` is already the player page).
 */
export function generateRoutePath({projectId, playerOnly, fullscreen}) {
    const parts = [];
    const id = projectId == null ? '' : String(projectId);
    if (id && id !== DEFAULT_PROJECT_ID) parts.push(id);
    if (fullscreen) parts.push('fullscreen');
    else if (!playerOnly) parts.push('editor');
    return `${ROUTE_ROOT}${parts.join('/')}`;
}

/**
 * Rewrites a legacy hash URL into its wildcard equivalent, mirroring
 * `WildcardRouter.onhashchange` (read `#<id>`, then `history.replaceState` to
 * drop the hash). Hash query parameters (`#104?token=…`) are moved into
 * `location.search`, because this project's token lookup reads both places and
 * upstream would otherwise silently drop them.
 */
export function canonicalizeHashRoute({pathname = '/', search = '', hash = '', protocol = 'http:'} = {}) {
    if (protocol !== 'http:' && protocol !== 'https:') return null;
    const hashRoute = readHashRoute(hash);
    if (!hashRoute) return null;
    const {projectId, hasId, segment} = splitWildcardPath(pathname);
    const pathMode = modeForSegment(segment);
    // `/#104` on `/<other>/…` keeps the path project id: the hash only sets the
    // project on the routes that do not already carry one.
    const nextId = hasId ? projectId : hashRoute.projectId;
    const mode = pathMode ?? modeForSegment(hashRoute.mode) ?? null;
    const params = new URLSearchParams(search);
    if (hashRoute.query) {
        for (const [key, value] of new URLSearchParams(hashRoute.query)) params.set(key, value);
    }
    const nextSearch = (() => {
        const text = params.toString();
        return text ? `?${text}` : '';
    })();
    const nextPath = generateRoutePath({
        projectId: nextId,
        playerOnly: mode === MODE.player || mode === MODE.home || mode === MODE.embed,
        fullscreen: mode === MODE.fullscreen,
    });
    return `${nextPath}${nextSearch}`;
}

/**
 * `searchParamsToString` from `tw-navigation-utils.js:14-28`: empty values lose
 * their `=`, and `/` / `:` stay readable (common inside `?project_url=`).
 */
export function searchParamsToString(params) {
    let search = params.toString();
    if (search.length > 0) {
        search = `?${search}`
            .replace(/=(?=$|&)/g, '')
            .replace(/%2F/g, '/')
            .replace(/%3A/g, ':');
    }
    return search;
}

/**
 * Runtime settings that TurboWarp mirrors into `location.search`
 * (`tw-state-manager-hoc.jsx:401-481`). `stuck` is only managed outside the
 * editor, where upstream leaves the parameter untouched.
 */
export function runtimeSearchParams({
    params = new URLSearchParams(),
    customStageSize = null,
    defaultStageSize = {width: 480, height: 360},
    framerate = 30,
    interpolation = false,
    turbo = false,
    highQualityPen = false,
    compilerOptions = {},
    runtimeOptions = {},
    isPlayerOnly = false,
} = {}) {
    const next = new URLSearchParams(params);
    // Always remove the legacy parameter (tw-state-manager-hoc.jsx:415).
    next.delete('60fps');

    if (customStageSize) {
        if (customStageSize.width === defaultStageSize.width &&
            customStageSize.height === defaultStageSize.height) {
            next.delete('size');
        } else {
            next.set('size', `${customStageSize.width}x${customStageSize.height}`);
        }
    }

    if (framerate === 30) next.delete('fps');
    else next.set('fps', String(framerate));

    if (interpolation) next.set('interpolate', '');
    else next.delete('interpolate');

    if (turbo) next.set('turbo', '');
    else next.delete('turbo');

    if (highQualityPen) next.set('hqpen', '');
    else next.delete('hqpen');

    if (compilerOptions.enabled) next.delete('nocompile');

    if (isPlayerOnly) {
        if (compilerOptions.warpTimer) next.set('stuck', '');
        else next.delete('stuck');
    }

    if (runtimeOptions.fencing) next.delete('offscreen');
    else next.set('offscreen', '');

    if (runtimeOptions.miscLimits) next.delete('limitless');
    else next.set('limitless', '');

    if (runtimeOptions.maxClones === 300) next.delete('clones');
    else next.set('clones', String(runtimeOptions.maxClones));

    return next;
}

/** Same as `runtimeSearchParams`, but only with the values worth rewriting. */
export function urlSettingsFromRuntime(vm) {
    const runtime = vm?.runtime;
    if (!runtime) return {};
    return {
        framerate: runtime.frameLoop?.framerate ?? 30,
        interpolation: Boolean(runtime.interpolationEnabled),
        turbo: Boolean(runtime.turboMode),
        highQualityPen: Boolean(runtime.renderer?.useHighQualityRender),
        compilerOptions: runtime.compilerOptions ?? {},
        runtimeOptions: runtime.runtimeOptions ?? {},
        customStageSize: (runtime.stageWidth || 480) === 480 && (runtime.stageHeight || 360) === 360
            ? null
            : {width: runtime.stageWidth, height: runtime.stageHeight},
    };
}

/**
 * `<origin>/<id>` for `link[rel=canonical]`, exactly like
 * `WildcardRouter.generateURL` (tw-state-manager-hoc.jsx:227).
 */
export function canonicalUrl(projectId, origin = '') {
    const id = projectId == null ? '' : String(projectId);
    return `${origin}${ROUTE_ROOT}${id === DEFAULT_PROJECT_ID ? '' : id}`;
}
