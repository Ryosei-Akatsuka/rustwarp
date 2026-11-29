import { readFileSync, writeFileSync } from 'node:fs';

const fixture = name => JSON.parse(readFileSync(
    new URL(`../custom-blocks/${name}.project.json`, import.meta.url), 'utf8'
));
const block = opcode => ({
    opcode, next: null, parent: null, inputs: {}, fields: {},
    shadow: false, topLevel: true, x: 60, y: 60,
});

// Keep a block from each extension in the SB3. Scratch VM discovers the
// required extensions by scanning block opcodes (serialization/sb3.js).
const categories = [
    ['motion', 'Motion'],
    ['looks', 'Looks'],
    ['looks-stage', 'Looks on Stage', 'Stage', 'looks'],
    ['sound', 'Sound'],
    ['events', 'Events'],
    ['events-stage', 'Events on Stage', 'Stage', 'events'],
    ['control', 'Control'],
    ['sensing', 'Sensing'],
    ['operators', 'Operators'],
    ['variables', 'Variables and lists'],
    ['my-blocks', 'My Blocks and custom reporters', 'Sprite1', 'myBlocks'],
    ['pen', 'Pen', 'Sprite1', 'pen', 'pen_clear'],
    ['music', 'Music', 'Sprite1', 'music', 'music_getTempo'],
    ['video-sensing', 'Video Sensing', 'Sprite1', 'videoSensing', 'videoSensing_setVideoTransparency'],
    ['text-to-speech', 'Text to Speech', 'Sprite1', 'text2speech', 'text2speech_setVoice'],
    ['translate', 'Translate', 'Sprite1', 'translate', 'translate_getViewerLanguage'],
    ['makey-makey', 'Makey Makey', 'Sprite1', 'makeymakey', 'makeymakey_whenMakeyKeyPressed'],
    ['microbit', 'micro:bit', 'Sprite1', 'microbit', 'microbit_displayClear'],
    ['ev3', 'LEGO MINDSTORMS EV3', 'Sprite1', 'ev3', 'ev3_getDistance'],
    ['boost', 'LEGO BOOST', 'Sprite1', 'boost', 'boost_getMotorPosition'],
    ['wedo2', 'LEGO WeDo 2.0', 'Sprite1', 'wedo2', 'wedo2_getDistance'],
    ['gdxfor', 'Vernier Go Direct Force and Acceleration', 'Sprite1', 'gdxfor', 'gdxfor_getForce'],
    ['tw', 'TurboWarp Blocks', 'Sprite1', 'tw', 'tw_getLastKeyPressed'],
    ['face-sensing', 'Face Sensing', 'Sprite1', 'faceSensing', 'faceSensing_faceSize'],
];

for (const [name, title, target = 'Sprite1', palette = name, opcode] of categories) {
    const base = new URL(`./${name}`, import.meta.url).href;
    const project = fixture(name === 'my-blocks' ? 'return-reporter' : 'args-0');
    const [stage, sprite] = project.targets;
    if (name !== 'my-blocks') {
        const current = target === 'Stage' ? stage : sprite;
        sprite.blocks = {};
        current.blocks = {palette_marker: block(opcode ?? 'event_whenflagclicked')};
    }
    if (name === 'variables') {
        stage.variables = {points: ['points', 0]};
        stage.lists = {items: ['items', []]};
    }
    if (opcode) project.extensions = [palette];
    if (palette === 'faceSensing') {
        // Extension library entry in scratch-gui/src/lib/libraries/extensions/index.jsx.
        project.extensionURLs = {faceSensing: 'https://extensions.turbowarp.org/lab/face-sensing.js'};
    }
    writeFileSync(new URL(`${base}.project.json`), JSON.stringify(project) + '\n');
    // Preserve measured ceilings when regenerating the SB3 sources.
    const metaPath = new URL(`${base}.meta.json`);
    let ceilings;
    try {
        ceilings = JSON.parse(readFileSync(metaPath, 'utf8')).ceilings;
    } catch (error) {
        if (error.code !== 'ENOENT') throw error;
    }
    writeFileSync(metaPath, JSON.stringify({title, target, palette, ceilings, ceiling: 100}, null, 2) + '\n');
}
