// Upload and surprise actions follow TurboWarp scratch-gui's sprite, costume and sound tabs (GPL-3.0).
import sprites from '../crates/rw-gui/src/modals/data/sprites.json';
import costumes from '../crates/rw-gui/src/modals/data/costumes.json';
import backdrops from '../crates/rw-gui/src/modals/data/backdrops.json';
import sounds from '../crates/rw-gui/src/modals/data/sounds.json';
import {getAsset, getTarget} from './assets.js';
import {download, withExtension} from './download.js';

const random = list => list[Math.floor(Math.random() * list.length)];
const SVG = '<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2" viewBox="0 0 2 2"></svg>';

export function assetActions(vm, assets, enqueue, rememberDeletion) {
    const blank = name => ({name, dataFormat: 'svg', rotationCenterX: 1, rotationCenterY: 1,
        bitmapResolution: 1, bytes: new TextEncoder().encode(SVG)});
    const addImage = (kind, md5ext, descriptor, target) =>
        assets[kind === 'Backdrop' ? 'addBackdrop' : 'addCostume'](md5ext, descriptor, target);

    async function addSprite(source) {
        const sprite = {...source, x: Math.round(Math.random() * 100 - 50), y: Math.round(Math.random() * 100 - 50)};
        await vm.addSprite(JSON.stringify(sprite));
    }

    async function paintSprite() {
        const storage = vm.runtime.storage;
        const descriptor = blank('costume1');
        const asset = storage.createAsset(storage.AssetType.ImageVector, 'svg', descriptor.bytes, null, true);
        storage.cache(storage.AssetType.ImageVector, 'svg', asset.data, asset.assetId);
        await addSprite({name: 'Sprite', isStage: false, visible: true, size: 100, direction: 90, draggable: false,
            rotationStyle: 'all around', currentCostume: 0, variables: {}, lists: {}, broadcasts: {}, blocks: {},
            comments: {}, sounds: [], costumes: [{name: descriptor.name, assetId: asset.assetId,
                md5ext: `${asset.assetId}.svg`, dataFormat: 'svg', bitmapResolution: 1,
                rotationCenterX: 1, rotationCenterY: 1}]});
    }

    function picker(kind, accept, handler) {
        const input = document.createElement('input');
        input.type = 'file';
        input.accept = accept;
        input.multiple = true;
        input.addEventListener('change', () => {
            const target = vm.editingTarget?.id;
            const files = Array.from(input.files);
            enqueue(async () => {
                for (const file of files) {
                    const dot = file.name.lastIndexOf('.');
                    const name = dot > 0 ? file.name.slice(0, dot) : file.name;
                    const format = file.name.slice(dot + 1).toLowerCase();
                    await handler(file, name, format, target);
                }
            }, `Upload ${kind.toLowerCase()}`);
        });
        input.click();
    }

    async function loadImage(kind, file, name, format, target) {
        if (format === 'svg') {
            const bytes = new Uint8Array(await file.arrayBuffer());
            await addImage(kind, `${name}.svg`, {name, dataFormat: 'svg', bitmapResolution: 1, bytes}, target);
            return;
        }
        const bitmap = await createImageBitmap(file);
        const canvas = document.createElement('canvas');
        try {
            canvas.width = bitmap.width;
            canvas.height = bitmap.height;
            canvas.getContext('2d').drawImage(bitmap, 0, 0);
        } finally {
            bitmap.close();
        }
        const blob = await new Promise(resolve => canvas.toBlob(resolve));
        if (!blob) throw new Error('Unable to encode uploaded image');
        await addImage(kind, `${name}.png`, {name, dataFormat: 'png', bitmapResolution: 1,
            rotationCenterX: canvas.width / 2, rotationCenterY: canvas.height / 2,
            bytes: new Uint8Array(await blob.arrayBuffer())}, target);
    }

    function exportAsset(kind, index, id) {
        const target = getTarget(vm, id);
        const item = getAsset(target, kind, index);
        if (kind === 'costume') {
            return download(new Blob([vm.getExportedCostume(item)]), withExtension(item.name, `.${item.dataFormat}`));
        }
        download(new Blob([item.asset.data]), withExtension(item.name, `.${item.dataFormat}`));
    }

    return {
        exportSprite: async id => download(await vm.exportSprite(id), withExtension(getTarget(vm, id).getName(), '.sprite3')),
        exportCostume: (index, id) => exportAsset('costume', index, id),
        exportSound: (index, id) => exportAsset('sound', index, id),
        deleteSprite: id => rememberDeletion(vm.deleteSprite(id), 'sprite'),
        deleteCostume: (...args) => rememberDeletion(assets.deleteCostume(...args), 'costume'),
        deleteSound: (...args) => rememberDeletion(assets.deleteSound(...args), 'sound'),
        uploadSprite: () => picker('Sprite', '.sprite,.sprite2,.sprite3', async file =>
            vm.addSprite(await file.arrayBuffer())),
        uploadCostume: () => picker('Costume', 'image/*', (...args) => loadImage('Costume', ...args)),
        uploadBackdrop: () => picker('Backdrop', 'image/*', (...args) => loadImage('Backdrop', ...args)),
        uploadSound: () => picker('Sound', 'audio/*', async (file, name, format, target) => {
            const buffer = await vm.runtime.audioEngine.audioContext.decodeAudioData(await file.arrayBuffer());
            const channels = Array.from({length: buffer.numberOfChannels}, (_, channel) =>
                Array.from(buffer.getChannelData(channel)));
            await assets.addSound({name, sampleRate: buffer.sampleRate, channels}, target);
        }),
        surpriseSprite: () => addSprite(random(sprites)),
        surpriseCostume: () => {
            const item = random(costumes);
            return addImage('Costume', item.md5ext, item);
        },
        surpriseBackdrop: () => {
            const item = random(backdrops);
            return addImage('Backdrop', item.md5ext, item);
        },
        surpriseSound: () => {
            const item = random(sounds);
            return assets.addSound({...item, md5: item.md5ext, dataFormat: item.dataFormat ?? item.format});
        },
        paintNewSprite: paintSprite,
        paintNewCostume: () => addImage('Costume', 'blank.svg', blank('costume1')),
        paintNewBackdrop: () => addImage('Backdrop', 'blank.svg', blank('backdrop1')),
    };
}
