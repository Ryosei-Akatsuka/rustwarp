# Browser runtime bridge

The browser installs `window.rustwarpHost` before calling the wasm entry point, `start("rustwarp-canvas")`. The host owns the TurboWarp VM, renderer, storage and audio engine.

- `send(json)` takes a JSON string with one command. Failures arrive as `error` events.
- `poll()` returns a JSON string containing the pending event array and drains that queue.
- `setStageRect(json)` takes `[left, top, width, height]` in CSS pixels from the viewport origin, or `null` to hide the stage.

The wire format uses camelCase `type` tags and snake_case Rust fields. Target IDs are opaque strings. Costume and sound indices are zero-based within the target's current asset list. Bytes are arrays of integers from 0 through 255.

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
| `raw` | `method`, `args_json` containing a serialized argument array |

A Blockly event uses the normal `toJson()` fields. Include the serialized block XML as `xml` for a create event. The host parses it as XML and passes the DOM element to the VM. The optional `listener` field accepts `workspace` (default), `flyout` (also updates monitor blocks), or `variable` (the stage variable map). For example, a move needs `blockId`, `newParentId` and `newInputName` when attaching to an input, or `newCoordinate` as an object with numeric `x` and `y` for a top-level position.

### Raw methods

The method is one of the following. Arguments are in VM order unless specified here.

| Method | Positional arguments |
| --- | --- |
| `loadProjectFile` | None. Opens the browser file chooser. |
| `loadDefaultProject` | None |
| `saveProject` | Optional filename |
| `setProjectTitle` | Title used for subsequent downloads |
| `setCompilerOptions` | Partial options object with `enabled` and `warpTimer` booleans |
| `setRuntimeOptions` | Partial options object with `fencing` and `miscLimits` booleans and numeric `maxClones`. Use `null` for an unlimited clone count. |
| `setEditorDragStyle` | Boolean. The default editor drag style allows any visible sprite to be dragged. Disable it in the player to honor each sprite's draggable flag. |
| `getBlocksXML`, `getBlocksJSON` | Optional target ID. Either emits `toolboxUpdate`. |
| `blockListener`, `flyoutBlockListener`, `variableListener`, `monitorBlockListener` | Blockly event object, including string `xml` when required |
| `clearFlyoutBlocks`, `refreshWorkspace`, `storeProjectOptions` | None |
| `loadExtensionURL` | Built-in extension ID or extension URL |
| `handleExtensionButtonPress` | VM extension button callback data |
| `shareBlocksToTarget` | Scratch VM block objects, destination target ID, optional source target ID |
| `addSprite` | Sprite JSON object or array of `.sprite3` bytes |
| `duplicateSprite`, `deleteSprite` | Sprite ID |
| `renameSprite` | Sprite ID, name |
| `reorderTarget` | Source index, destination index |
| `postSpriteInfo` | Properties object. The VM accepts `x`, `y`, `size`, `direction`, `visible`, `draggable`, `rotationStyle`, `costume` and `force`. |
| `addCostume`, `addBackdrop` | `md5ext`, costume descriptor, optional target ID for `addCostume`. Supply `bytes` in the descriptor for a local asset. Otherwise the VM loads the named asset from storage. |
| `renameCostume`, `renameSound` | Index, name, optional target ID |
| `deleteCostume`, `deleteSound`, `duplicateCostume`, `duplicateSound` | Index, optional target ID |
| `reorderCostume`, `reorderSound` | Target ID, source index, destination index |
| `updateSvg` | Index, SVG source, rotation center X, rotation center Y, optional target ID |
| `updateBitmap` | Index, `{width, height, data}` with flat RGBA bytes, rotation center X, rotation center Y, bitmap resolution, optional target ID |
| `addSound` | Sound descriptor, optional target ID. Include `md5` or `md5ext` for a stored asset, or include `bytes` and `dataFormat` for local audio. |
| `updateSoundBuffer` | Index, `{sampleRate, channels}` with one float PCM array per channel, optional target ID. The host encodes a WAV for project saves. |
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
| `toolboxUpdate` | `target` (ID or null), `xml` (concatenated dynamic extension category XML), `blocks_json` (JSON string for the VM's Blockly definitions) |
| `extensionAdded`, `blocksInfoUpdate` | `id`, `category_json` (serialized VM category and block definitions) |
| `monitorsUpdate` | `monitors_json`, a JSON string containing an array of VM monitor records with fields including `id`, `opcode`, `params`, `spriteName`, `value`, `mode`, `visible`, `x`, `y`, `width`, `height`, `sliderMin`, `sliderMax`, and `isDiscrete` |
| `costumeAsset` | `target`, `index`, `asset_id`, `data_url` (base64-encoded source SVG or bitmap) |
| `costumeThumbnail` | `target`, `index`, `asset_id`, `data_url` (PNG rendered from the skin) |
| `soundSamples` | `target`, `index`, `asset_id`, `sample_rate`, `channels` (deinterleaved float PCM) |
| `error` | `message` |

Each target contains `id`, `name`, `is_stage`, `x`, `y`, `size`, `direction`, `visible`, `draggable`, `rotation_style`, `current_costume`, `costumes`, and `sounds`. Targets exclude clones. Costumes contain `name`, `asset_id`, `data_format`, `bitmap_resolution`, `rotation_center_x`, and `rotation_center_y`. Sounds contain `name`, `asset_id`, `data_format`, `rate`, and `sample_count`. Use the returned asset ID to check whether the asset at an index changed while a request was in flight.
