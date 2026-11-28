import RestorePoints from './restore-points.js';
import {download, withExtension} from './download.js';

const PACKAGER = 'https://packager.turbowarp.org';
const USERNAME_KEY = 'tw:username';
const CLOUD_KEY = 'tw:cloud';

function readPreference(key) {
    try { return localStorage.getItem(key); } catch { return null; }
}

function writePreference(key, value) {
    try { localStorage.setItem(key, value); } catch { /* Storage may be unavailable. */ }
}

function openURL(value) {
    const url = new URL(value, location.href);
    if (url.protocol !== 'https:' && url.protocol !== 'http:') throw new Error('Expected an HTTP(S) URL');
    window.open(url.href, '_blank', 'noopener,noreferrer');
}

export function editorActions(vm, stage, emit, enqueue, {loadProject, title, projectId, isEmbedded = false, urlUsername = null}) {
    const trusted = new Set();
    let packager;
    let deletion;
    let changed = false;
    let restoreTimer;
    let cloudEnabled = readPreference(CLOUD_KEY) !== 'false';
    let cloudForceDisabled = false;
    function setCloudEnabled(enabled, opts = {}) {
        const persist = typeof opts === 'boolean' ? opts : Boolean(opts?.persist);
        const forceDisable = typeof opts === 'object' && opts !== null && Boolean(opts.forceDisable);
        if (forceDisable) {
            cloudForceDisabled = !enabled;
        }
        cloudEnabled = cloudForceDisabled ? false : Boolean(enabled);
        if (!cloudEnabled) vm.setCloudProvider(null);
        if (persist) writePreference(CLOUD_KEY, cloudEnabled);
        emit('cloudVariablesChanged', {enabled: cloudEnabled});
    }
    const isTrusted = url => {
        if (trusted.has(url)) return true;
        try { return new URL(url).origin === 'https://extensions.turbowarp.org'; } catch { return false; }
    };
    vm.securityManager.getSandboxMode = url => isTrusted(url) ? 'unsandboxed' : 'iframe';
    vm.securityManager.canLoadExtensionFromProject = isTrusted;

    function setUsername(username, persist = true) {
        if (typeof username !== 'string') throw new Error('Expected a username');
        vm.postIOData('userData', {username});
        if (persist) writePreference(USERNAME_KEY, username);
        emit('usernameChanged', {username});
    }
    if (urlUsername !== null) {
        setUsername(urlUsername, false);
    } else if (isEmbedded) {
        setUsername(`player${Math.floor(Math.random() * 10000)}`, false);
    } else {
        setUsername(readPreference(USERNAME_KEY) ?? `player${Math.floor(Math.random() * 10000)}`, true);
    }
    // No remote cloud provider is configured. The VM keeps all cloud values local.
    emit('cloudVariablesChanged', {enabled: cloudEnabled});

    function rememberDeletion(restore, kind) {
        if (typeof restore === 'function') {
            deletion = restore;
            emit('deletionChanged', {kind});
        }
    }

    const updateRestorePoints = async () => {
        try {
            const {restorePoints, totalSize} = await RestorePoints.getAllRestorePoints();
            const rawInterval = RestorePoints.readInterval();
            emit('restorePointsUpdated', {
                points: restorePoints.map(point => ({
                    id: point.id,
                    label: point.title,
                    created: point.created,
                    asset_count: Object.keys(point.assets || {}).length,
                    size_bytes: point.projectSize + point.thumbnailSize +
                        Object.values(point.assets).reduce((total, size) => total + size, 0),
                })),
                total_size: totalSize,
                interval_minutes: rawInterval < 0 ? 0 : Math.max(1, Math.round(rawInterval / 60000)),
            });
        } catch (error) {
            emit('restorePointsError', {message: String(error?.message ?? error)});
        }
    };

    const createRestorePoint = async type => {
        emit('restorePointStatus', {status: 'creating'});
        try {
            await RestorePoints.createRestorePoint(vm, title(), type);
            if (type === RestorePoints.TYPE_AUTOMATIC) await RestorePoints.removeExtraneousRestorePoints();
            changed = false;
            emit('restorePointStatus', {status: 'success'});
            await updateRestorePoints();
        } catch (error) {
            emit('restorePointStatus', {status: 'error'});
            throw error;
        }
    };

    function scheduleRestore() {
        clearTimeout(restoreTimer);
        const interval = RestorePoints.readInterval();
        if (interval <= 0) return;
        restoreTimer = setTimeout(async () => {
            if (changed) {
                await enqueue(() => createRestorePoint(RestorePoints.TYPE_AUTOMATIC), 'Automatic restore point');
            }
            scheduleRestore();
        }, interval);
    }
    vm.on('PROJECT_CHANGED', () => { changed = true; });
    scheduleRestore();

    window.addEventListener('message', event => {
        if (event.origin !== PACKAGER || !packager || event.source !== packager ||
                event.data?.p4?.type !== 'ready-for-import') return;
        const post = (type, extra, transfer = []) => event.source.postMessage({p4: {type, ...extra}}, PACKAGER, transfer);
        post('start-import');
        enqueue(async () => {
            try {
                const name = withExtension(title(), '.sb3');
                const data = await vm.saveProjectSb3('arraybuffer');
                post('finish-import', {name, data}, [data]);
            } catch (error) {
                post('cancel-import');
                throw error;
            }
        }, 'Export to Packager');
    });

    return {
        rememberDeletion,
        setCloudEnabled,
        projectLoaded() {
            deletion = null;
            changed = false;
            emit('deletionChanged', {kind: null});
        },
        raw: {
            openURL,
            'tw.openPackager': () => {
                const params = new URLSearchParams({import_from: location.origin});
                packager = window.open(`${PACKAGER}/?${params}`);
            },
            'tw.openProjectPage': () => {
                const id = projectId();
                if (id) openURL(`https://scratch.mit.edu/projects/${id}/`);
            },
            'tw.restoreDeleted': async () => {
                if (!deletion) return;
                await deletion();
                deletion = null;
                emit('deletionChanged', {kind: null});
            },
            'tw.changeUsername': setUsername,
            'tw.toggleCloudVariables': () => {
                setCloudEnabled(!cloudEnabled, {persist: true});
            },
            setExtensionUnsandboxed: (...urls) => {
                if (urls.some(url => typeof url !== 'string' || !url.startsWith('data:'))) {
                    throw new Error('Explicit unsandboxed trust requires a local extension');
                }
                urls.forEach(url => trusted.add(url));
            },
            'procedures.enableReturn': () => emit('procedureReturnsEnabled'),
            'restorePoints.list': updateRestorePoints,
            'restorePoints.create': () => createRestorePoint(RestorePoints.TYPE_MANUAL),
            'restorePoints.getThumbnail': async id => {
                try {
                    const bytes = await RestorePoints.getThumbnailBytes(id);
                    emit('restorePointThumbnail', {id, png: Array.from(bytes)});
                } catch {
                    emit('restorePointThumbnail', {id, png: null});
                }
            },
            'restorePoints.load': async id => {
                const {title: name, blob} = await RestorePoints.exportRestorePoint(id);
                await loadProject(await blob.arrayBuffer(), name);
            },
            'restorePoints.export': async id => {
                try {
                    const {title: name, blob} = await RestorePoints.exportRestorePoint(id);
                    download(blob, withExtension(name, '.sb3'));
                } finally {
                    emit('restorePointExported', {id});
                }
            },
            'restorePoints.delete': async id => {
                try {
                    await RestorePoints.deleteRestorePoint(id);
                    await updateRestorePoints();
                } catch (error) {
                    emit('restorePointsError', {message: String(error?.message ?? error)});
                }
            },
            'restorePoints.deleteAll': async () => {
                try {
                    await RestorePoints.deleteAllRestorePoints();
                    await updateRestorePoints();
                } catch (error) {
                    emit('restorePointsError', {message: String(error?.message ?? error)});
                }
            },
            'restorePoints.setInterval': minutes => {
                if (!Number.isFinite(minutes) || minutes < 0) throw new Error('Expected a restore interval in minutes');
                RestorePoints.setInterval(minutes === 0 ? -1 : minutes * 60000);
                scheduleRestore();
                return updateRestorePoints();
            },
            'stageEyedropper.start': () => stage.setEyedropper(true),
            'stageEyedropper.cancel': () => stage.setEyedropper(false),
            'stageEyedropper.sample': (x, y) => stage.sampleColor(x, y),
        },
    };
}
