// SPDX-License-Identifier: GPL-3.0-only
// IndexedDB layout and asset formats from TurboWarp's tw-local-backpack-api.js.
const databaseName = "TW_Backpack";
const storeName = "backpack";
const pageSize = 20;
const soundThumbnail = new URL("./sound-thumbnail.png", import.meta.url);

function asBuffer(bytes) {
    return Uint8Array.from(bytes).buffer;
}

function fromBase64(base64) {
    return asBuffer(Array.from(atob(base64), character => character.charCodeAt(0)));
}

async function thumbnail(url) {
    const image = new Image();
    image.src = url;
    await image.decode();
    const canvas = document.createElement("canvas");
    const scale = 96 / Math.max(image.naturalWidth, image.naturalHeight, 1);
    canvas.width = Math.max(1, Math.floor(image.naturalWidth * scale));
    canvas.height = Math.max(1, Math.floor(image.naturalHeight * scale));
    if (image.naturalWidth && image.naturalHeight) {
        canvas.getContext("2d").drawImage(image, 0, 0, canvas.width, canvas.height);
    }
    return fromBase64(canvas.toDataURL("image/png").split(",")[1]);
}

function makeScript(vm, target, rootId, blockIds) {
    const root = target.blocks.getBlock(rootId);
    if (!root || root.shadow) throw new Error("The script is no longer in the workspace.");
    const blocks = [];
    const seen = new Set();
    const included = blockIds && new Set(blockIds);
    function visit(id, parent) {
        if (!id || seen.has(id) || (included && !included.has(id))) return;
        const block = target.blocks.getBlock(id);
        if (!block) return;
        seen.add(id);
        const next = included && !included.has(block.next) ? null : block.next;
        blocks.push({ ...block, topLevel: parent === null, parent, next });
        for (const { block: input, shadow } of Object.values(block.inputs)) {
            visit(input, id);
            visit(shadow, id);
        }
        visit(next, id);
    }
    visit(rootId, null);
    return new TextEncoder().encode(JSON.stringify(vm.exportStandaloneBlocks(blocks))).buffer;
}

const mimeForFormat = {
    svg: "image/svg+xml", png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg",
    wav: "audio/x-wav", mp3: "audio/mp3",
};
const formatForMime = {
    "image/svg+xml": "svg", "image/png": "png", "image/jpeg": "jpg",
    "audio/x-wav": "wav", "audio/mp3": "mp3",
};

export function installBackpack(vm) {
    let connection;
    let queue = Promise.resolve();
    let soundImage;
    const loadSoundImage = () => soundImage ??= fetch(soundThumbnail).then(response => {
        if (!response.ok) throw new Error("Could not load the sound thumbnail.");
        return response.arrayBuffer();
    });

    function open() {
        if (!connection) {
            connection = new Promise((resolve, reject) => {
                const request = globalThis.indexedDB.open(databaseName, 1);
                request.onupgradeneeded = () => {
                    request.result.createObjectStore(storeName, { keyPath: "id", autoIncrement: true });
                };
                request.onblocked = () => reject(new Error("The Backpack database is busy."));
                request.onerror = () => reject(request.error);
                request.onsuccess = () => {
                    const db = request.result;
                    db.onversionchange = () => {
                        db.close();
                        connection = undefined;
                    };
                    resolve(db);
                };
            }).catch(error => {
                connection = undefined;
                throw error;
            });
        }
        return connection;
    }

    async function transact(mode, operation) {
        const db = await open();
        return new Promise((resolve, reject) => {
            const transaction = db.transaction(storeName, mode);
            let result;
            transaction.oncomplete = () => resolve(result);
            transaction.onabort = () => reject(transaction.error || new Error("Backpack transaction aborted."));
            operation(transaction.objectStore(storeName), value => { result = value; });
        });
    }

    const get = id => transact("readonly", (store, result) => {
        const request = store.get(id);
        request.onsuccess = () => result(request.result);
    });

    async function list(limit) {
        const records = [];
        await transact("readonly", store => {
            const request = store.openCursor(null, "prev");
            request.onsuccess = () => {
                const cursor = request.result;
                if (cursor && records.length < limit + 1) {
                    records.push(cursor.value);
                    cursor.continue();
                }
            };
        });
        const items = await Promise.all(records.slice(0, limit).map(async item => ({
            id: item.id,
            name: item.name,
            kind: item.type,
            thumbnail: Array.from(new Uint8Array(
                item.type === "sound" ? await loadSoundImage() : item.thumbnailData
            )),
        })));
        return { items, more: records.length > limit };
    }

    async function save(source) {
        const target = vm.runtime.getTargetById(source.target);
        if (!target) throw new Error("The target is no longer in the project.");
        const type = source.kind;
        let bodyData, thumbnailData, name, mime;
        if (type === "script") {
            bodyData = makeScript(vm, target, source.block, source.blockIds);
            thumbnailData = await thumbnail("data:image/svg+xml," + encodeURIComponent(source.thumbnail));
            name = "code";
            mime = "application/json";
        } else if (type === "sprite") {
            if (target.isStage) throw new Error("The stage cannot be saved as a sprite.");
            const costume = target.getCostumes()[target.currentCostume];
            const thumb = costume?.asset ? thumbnail(costume.asset.encodeDataURI()) : Promise.resolve(new ArrayBuffer(0));
            [bodyData, thumbnailData] = await Promise.all([vm.exportSprite(target.id, "arraybuffer"), thumb]);
            name = target.getName();
            mime = "application/zip";
        } else {
            const item = (type === "costume" ? target.getCostumes() : target.getSounds())[source.index];
            if (!item?.asset || (source.assetId && item.assetId !== source.assetId)) {
                throw new Error("The asset is no longer in the project.");
            }
            ({ name } = item);
            mime = mimeForFormat[item.dataFormat];
            if (!mime) throw new Error(`Cannot save this format: ${item.dataFormat}`);
            if (type === "costume") {
                bodyData = asBuffer(vm.getExportedCostume(item));
                thumbnailData = await thumbnail(item.asset.encodeDataURI());
            } else {
                bodyData = asBuffer(item.asset.data);
                thumbnailData = await loadSoundImage();
            }
        }

        const bodyMD5 = vm.runtime.storage.md5(bodyData);
        await transact("readwrite", store => store.add({ type, mime, name, bodyData, bodyMD5, thumbnailData }));
    }

    async function restore({ id, target, position }) {
        const item = await get(id);
        if (!item) throw new Error("This item has been deleted from the backpack.");
        const { type, name, mime, bodyData, bodyMD5 } = item;
        if (type === "sprite") {
            await vm.addSprite(new Uint8Array(bodyData));
        } else if (type === "script") {
            const payload = JSON.parse(new TextDecoder().decode(bodyData));
            const root = (payload.blocks || payload).find(block => block.topLevel);
            if (root && position) [root.x, root.y] = position;
            await vm.shareBlocksToTarget(payload, target);
            vm.refreshWorkspace();
            vm.runtime.emitProjectChanged();
        } else {
            const storage = vm.runtime.storage;
            const format = formatForMime[mime];
            if (!format) throw new Error(`Cannot restore this format: ${mime}`);
            const sound = type === "sound";
            const assetType = sound ? storage.AssetType.Sound
                : format === "svg" ? storage.AssetType.ImageVector : storage.AssetType.ImageBitmap;
            const asset = storage.createAsset(assetType, format, new Uint8Array(bodyData), bodyMD5);
            const md5ext = `${bodyMD5}.${format}`;
            if (sound) await vm.addSound({ name, md5: md5ext, asset }, target);
            else await vm.addCostume(md5ext, { name, asset }, target);
        }
    }

    function rename(id, name) {
        return transact("readwrite", store => {
            const request = store.get(id);
            request.onsuccess = () => {
                const item = request.result;
                if (item && item.type !== "sprite") store.put({ ...item, name });
            };
        });
    }

    const commands = {
        list: ({ limit = pageSize }) => list(limit),
        save,
        restore,
        delete: ({ id }) => transact("readwrite", store => store.delete(id)),
        rename: ({ id, name }) => rename(id, name),
    };

    return {
        invoke(method, json) {
            // Keep item edits and list reads in gesture order even when thumbnail
            // encoding or archive export takes longer than an IndexedDB transaction.
            if (!Object.hasOwn(commands, method)) throw new Error(`Unknown Backpack method: ${method}`);
            if (method === "save") navigator.storage?.persist?.().catch(() => {});
            const result = queue.then(() => commands[method](JSON.parse(json)));
            queue = result.catch(() => {});
            return result.then(value => JSON.stringify(value ?? null));
        },
    };
}
