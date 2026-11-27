# Browser runtime bridge

The browser installs `window.rustwarpHost` before calling the wasm entry point, `start("rustwarp-canvas")`. The host owns the TurboWarp VM, renderer, storage and audio engine.

## Running the host

From `web/`, run `npm ci --ignore-scripts` and `npm run dev`. Open `http://127.0.0.1:5173/`. For rebuilds while editing Rust, run `npm run wasm:watch` in another terminal. Webpack reloads the page when the wasm or JavaScript changes. `npm run build` builds the release wasm and writes the static site to `web/dist/`.

Install the Rust `wasm32-unknown-unknown` target and use a `wasm-bindgen` CLI that matches the version in `Cargo.lock`. Set `WASM_BINDGEN` to its path if the executable is outside `PATH`. The GitHub package tarballs pin the commits in TurboWarp scratch-gui's lockfile. Webpack handles the upstream shader and extension worker imports.

The initial project comes from TurboWarp's bundled English default project. Use `?project_url=…` for a project URL or `#<id>` for a public Scratch project. The ID loader obtains the project token through TurboWarp's metadata service unless a token was supplied in the URL. If `web/addons/index.js` exists when webpack starts, the host calls its `installAddons(vm, host)` export before loading the project.

## Transport

- `send(json)` takes a JSON string with one command. Failures arrive as `error` events.
- `poll()` returns a JSON string containing the pending event array and drains that queue.
- `setStageRect(json)` takes `[left, top, width, height]` in CSS pixels from the viewport origin, or `null` to hide the stage.
- `setEventCallback(callback)` lets the wasm app request a repaint after events arrive.

The wire format uses camelCase `type` tags and snake_case Rust fields. Target IDs are opaque strings. Costume and sound indices are zero-based within the target's current asset list. Bytes are arrays of integers from 0 through 255.

The stage is a WebGL canvas below egui's transparent canvas. Monitor and question elements are DOM overlays anchored to the stage rectangle. Monitor positions use the logical stage dimensions and scale with its rendered width and height. Mouse, touch, wheel and keyboard input go to the VM. The question form takes input focus while open.

## Commands

| `type` | Other fields |
| --- | --- |
| `greenFlag`, `stopAll`, `saveProject` | None. Save downloads an SB3 and emits `projectSaved`. |
| `setEditingTarget` | `id` |
| `loadProject` | `bytes` |
| `loadProjectUrl` | `url`, a CORS-readable project URL |
| `loadProjectId` | `id`, a Scratch project ID encoded as a string, with an optional `?token=…` suffix |
| `setTurboMode`, `setInterpolation`, `setHighQualityPen` | `enabled` |
| `setFramerate` | `fps` |
| `setStageSize` | `width`, `height`, the logical Scratch stage dimensions |
| `blockEvent` | `json`, a serialized Blockly event |
| `getToolbox` | `target`, optional target ID, defaulting to the editing target |
| `getCostumeAsset` | `target`, `index` |
| `getCostumeThumbnail` | `target`, `index` |
| `getSoundSamples` | `target`, `index` |
| `raw` | `method`, `args_json` containing serialized arguments |

A Blockly event uses the normal `toJson()` fields. Include the serialized block XML as `xml` for a create event. The host parses it as XML and passes the DOM element to the VM. The optional `listener` field accepts `workspace` (default), `flyout` (also updates monitor blocks), `variable` (the stage variable map), or `monitor`. A move needs `blockId`, `newParentId` and `newInputName` when attaching to an input. For a top-level position, `newCoordinate` accepts either the Blockly `"x, y"` string or an object with numeric `x` and `y`.

### Raw methods

The method is one of the following. Pass arguments as a JSON array in VM order unless the entry specifies another shape.

| Method | Positional arguments |
| --- | --- |
| `loadProjectFile` | None. Opens the browser file chooser. |
| `loadDefaultProject` | None |
| `saveProject` | Optional filename |
| `setProjectTitle` | Title used for subsequent downloads |
| `tw.newProject`, `tw.setProjectTitle`, `tw.setLocale` | Menu bar object arguments. Pass `{}`, `{title}`, or `{locale}` respectively. |
| `setCompilerOptions` | Partial options object with `enabled` and `warpTimer` booleans |
| `setRuntimeOptions` | Partial options object with `fencing` and `miscLimits` booleans and numeric `maxClones`. Use `null` for an unlimited clone count. |
| `setStageSize` | Width, height |
| `renderer.setUseHighQualityRender` | Boolean |
| `setEditorDragStyle` | Boolean. The default editor drag style allows any visible sprite to be dragged. Disable it in the player to honor each sprite's draggable flag. |
| `getBlocksXML`, `getBlocksJSON` | Optional target ID. Either emits `toolboxUpdate`. |
| `getCostumeThumbnail` | `[{target, index}]`. Emits the same PNG bytes as the typed command. |
| `getSoundBuffer` | Index, optional target ID. Emits `soundData` for the sound editor. |
| `blockListener`, `flyoutBlockListener`, `variableListener`, `monitorBlockListener` | Blockly event object, including string `xml` when required |
| `clearFlyoutBlocks`, `refreshWorkspace`, `storeProjectOptions` | None |
| `loadExtensionURL`, `extensionManager.loadExtensionURL` | Built-in extension ID or extension URL |
| `handleExtensionButtonPress` | VM extension button callback data |
| `shareBlocksToTarget` | Scratch VM block objects, destination target ID, optional source target ID |
| `addSprite` | Sprite JSON object, JSON string, or array of `.sprite3` bytes |
| `duplicateSprite`, `deleteSprite` | Sprite ID |
| `renameSprite` | Sprite ID, name |
| `reorderTarget` | Source index, destination index |
| `postSpriteInfo` | Properties object. The VM accepts `x`, `y`, `size`, `direction`, `visible`, `draggable`, `rotationStyle`, `costume` and `force`. |
| `setCostume` | Index or `{index}`, optional target ID |
| `addCostume`, `addBackdrop`, `addCostumeFromLibrary` | `md5ext`, costume descriptor, optional target ID for `addCostume`. Supply `bytes` in the descriptor for a local asset. Otherwise the VM loads the named asset from storage. |
| `renameCostume`, `renameSound` | Index, name, optional target ID |
| `deleteCostume`, `deleteSound`, `duplicateCostume`, `duplicateSound` | Index, optional target ID |
| `reorderCostume`, `reorderSound` | Target ID, source index, destination index |
| `updateSvg` | Index, SVG source, rotation center X, rotation center Y, optional target ID |
| `updateBitmap` | Index, PNG data URL or `{width, height, data}` with flat RGBA bytes, rotation center X, rotation center Y, bitmap resolution, optional target ID. A save issued after this command uses the encoded PNG. |
| `addSound` | Sound descriptor, optional target ID. Include `md5` or `md5ext` for a stored asset, or include `bytes` and `dataFormat` for local audio. The sound editor can also pass a standalone `{name, samples, sampleRate}` object with mono PCM. |
| `updateSoundBuffer` | Index, `{sampleRate, channels}` with one float PCM array per channel, optional target ID. The sound editor can also pass a standalone `{index, samples, sampleRate}` object with mono PCM. The host encodes a WAV for project saves. |
| `setVariableValue` | Target ID, variable ID, value |

Costume descriptors use VM field names such as `name`, `dataFormat`, `bitmapResolution`, `rotationCenterX`, and `rotationCenterY`. Sound descriptors use `name`, `dataFormat`, and optionally `rate` and `sampleCount`.

## Events

| `type` | Other fields |
| --- | --- |
| `projectLoaded`, `projectChanged` | None |
| `projectSaved` | `bytes`, the SB3 archive |
| `targetsUpdate` | `targets`, `editing_target` (ID or null) |
| `workspaceUpdate` | `target`, `xml` (VM workspace XML, including variables and comments) |
| `runningChanged` | `running` |
| `turboModeChanged`, `interpolationChanged`, `highQualityPenChanged` | `enabled` |
| `framerateChanged` | `fps` |
| `stageSizeChanged` | `width`, `height` |
| `compilerOptionsChanged` | `enabled`, `warp_timer` |
| `runtimeOptionsChanged` | `fencing`, `misc_limits`, `max_clones` (number or null for unlimited) |
| `toolboxUpdate` | `target` (ID or null), `xml` (concatenated dynamic extension category XML), `blocks_json` (JSON string for the VM's Blockly definitions) |
| `extensionAdded`, `blocksInfoUpdate` | `id`, `category_json` (serialized VM category and block definitions) |
| `monitorsUpdate` | `monitors_json`, a JSON string containing an array of VM monitor records with fields including `id`, `opcode`, `params`, `spriteName`, `value`, `mode`, `visible`, `x`, `y`, `width`, `height`, `sliderMin`, `sliderMax`, and `isDiscrete` |
| `scriptGlow`, `blockGlow` | `id`, `active` |
| `visualReport` | `id`, `value` (formatted string) |
| `costumeAsset` | `target`, `index`, `asset_id`, `data_url` (base64-encoded source SVG or bitmap) |
| `costumeThumbnail` | `target`, `index`, `png` (bytes rendered from the skin) |
| `soundSamples` | `target`, `index`, `asset_id`, `sample_rate`, `channels` (deinterleaved float PCM) |
| `soundData` | `target`, `index`, `name`, `samples` (channel 0 PCM), `rate` (sample rate), `channels` (original channel count), `size` (source asset bytes) |
| `error` | `message` |

Each target contains `id`, `name`, `is_stage`, `x`, `y`, `size`, `direction`, `visible`, `draggable`, `rotation_style`, `current_costume`, `costumes`, and `sounds`. Targets exclude clones. Costumes contain `name`, `asset_id`, `data_format`, `bitmap_resolution`, `rotation_center_x`, `rotation_center_y`, and `size` (`[width, height]` or null). Sounds contain `name`, `asset_id`, `data_format`, `rate`, and `sample_count`. Asset and multichannel sound responses include the asset ID so callers can check whether it changed while a request was in flight.
