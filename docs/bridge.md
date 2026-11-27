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

The stage is a WebGL canvas below egui's transparent canvas. Monitor and question elements are DOM overlays anchored to the stage rectangle. The monitor overlay scales from logical stage dimensions. Monitor drag, readout mode, slider settings and visibility changes update VM monitor records. List import reads text or a selected CSV/TSV column. List export uses CRLF-separated text. Mouse, touch, wheel and keyboard input go to the VM. The question form takes input focus while open.

## Typed commands

| Method | Caller | Arguments | Host status |
| --- | --- | --- | --- |
| `greenFlag` | [rw-gui/src/stage_header/controls.rs:63](../crates/rw-gui/src/stage_header/controls.rs#L63) | None | Starts the project. |
| `stopAll` | [rw-gui/src/stage_header/controls.rs:91](../crates/rw-gui/src/stage_header/controls.rs#L91) | None | Stops scripts and releases stage input. |
| `saveProject` | [rw-gui/src/menu_bar.rs:223](../crates/rw-gui/src/menu_bar.rs#L223) | None | Downloads an SB3 and emits `projectSaved`. |
| `setEditingTarget` | [rw-gui/src/target_pane/sprite_list.rs:179](../crates/rw-gui/src/target_pane/sprite_list.rs#L179), [rw-gui/src/target_pane/stage_selector.rs:187](../crates/rw-gui/src/target_pane/stage_selector.rs#L187) | `id` | Selects a VM target. |
| `loadProject` | [rw-gui/src/menu_bar/file_load.rs:3](../crates/rw-gui/src/menu_bar/file_load.rs#L3), [rw-gui/src/menu_bar.rs:214](../crates/rw-gui/src/menu_bar.rs#L214) | `bytes` | Loads an SB3 and emits project metadata. |
| `loadProjectUrl` | Public bridge method | `url`, a CORS-readable project URL | Loads a URL. |
| `loadProjectId` | Public bridge method | `id`, a string with an optional `?token=…` suffix | Loads a Scratch project and retains its ID. |
| `setTurboMode` | [rw-gui/src/menu_bar.rs:642](../crates/rw-gui/src/menu_bar.rs#L642), [rw-gui/src/stage_header/controls.rs:59](../crates/rw-gui/src/stage_header/controls.rs#L59) | `enabled` | Updates VM turbo mode. |
| `setFramerate` | [rw-gui/src/menu_bar.rs:647](../crates/rw-gui/src/menu_bar.rs#L647), [rw-gui/src/modals/settings.rs:270](../crates/rw-gui/src/modals/settings.rs#L270) | `fps` | Updates the VM framerate. |
| `setInterpolation` | [rw-gui/src/modals/settings.rs:276](../crates/rw-gui/src/modals/settings.rs#L276) | `enabled` | Updates VM interpolation. |
| `setHighQualityPen` | [rw-gui/src/modals/settings.rs:280](../crates/rw-gui/src/modals/settings.rs#L280) | `enabled` | Updates the renderer. |
| `setStageSize` | [rw-gui/src/modals/settings.rs:664](../crates/rw-gui/src/modals/settings.rs#L664) | `width`, `height`, in Scratch stage coordinates | Updates the renderer and the VM. |
| `blockEvent` | [rw-blocks/src/lib.rs:796](../crates/rw-blocks/src/lib.rs#L796) | `json`, a serialized Blockly event | Routes the event to the requested VM listener. |
| `getToolbox` | [rw-blocks/src/lib.rs:455](../crates/rw-blocks/src/lib.rs#L455) | `target`, optional target ID | Emits `toolboxUpdate`. |
| `getCostumeAsset` | [rw-paint/src/editor.rs:434](../crates/rw-paint/src/editor.rs#L434) | `target`, `index` | Emits `costumeAsset`. |
| `getCostumeThumbnail` | [rw-gui/src/target_pane/thumbnails.rs:72](../crates/rw-gui/src/target_pane/thumbnails.rs#L72) | `target`, `index` | Emits a PNG decoded from the costume asset. |
| `getSoundSamples` | Public bridge method | `target`, `index` | Emits deinterleaved `soundSamples`. |

A Blockly event uses the normal `toJson()` fields. Include the serialized block XML as `xml` for a create event. The host parses it as XML and passes the DOM element to the VM. The optional `listener` field accepts `workspace` (default), `flyout` (also updates monitor blocks), `variable` (the stage variable map), or `monitor`. A move needs `blockId`, `newParentId` and `newInputName` when attaching to an input. For a top-level position, `newCoordinate` accepts either the Blockly `"x, y"` string or an object with numeric `x` and `y`.

## Raw commands

Send `{"type":"raw","method":"…","args_json":"…"}`. Serialize positional arguments as an array. The host retains the standalone object forms documented for the sound editor and accepts the old menu objects for `tw.newProject`, `tw.setProjectTitle` and `tw.setLocale`.

### Project, editor, and extensions

| Method | Caller | Arguments | Host status |
| --- | --- | --- | --- |
| `tw.newProject` | [rw-gui/src/menu_bar.rs:631](../crates/rw-gui/src/menu_bar.rs#L631) | `[]` | Loads the bundled project. |
| `tw.openPackager` | [rw-gui/src/menu_bar.rs:634](../crates/rw-gui/src/menu_bar.rs#L634) | `[]` | Opens the Packager and transfers the SB3 with the P4 handshake. |
| `tw.openProjectPage` | [rw-gui/src/menu_bar.rs:808](../crates/rw-gui/src/menu_bar.rs#L808) | `[]` | Opens the source Scratch project page when a project ID exists. |
| `tw.restoreDeleted` | [rw-gui/src/menu_bar.rs:639](../crates/rw-gui/src/menu_bar.rs#L639) | `[]` | Runs the latest VM sprite, costume, or sound undo callback. |
| `tw.changeUsername` | [rw-gui/src/menu_bar.rs:204](../crates/rw-gui/src/menu_bar.rs#L204) | `[username]` | Sets VM user data and persists `tw:username`. |
| `tw.toggleCloudVariables` | [rw-gui/src/menu_bar.rs:656](../crates/rw-gui/src/menu_bar.rs#L656) | `[]` | Changes the preference. VM cloud values stay local without a provider. |
| `tw.setProjectTitle` | [rw-gui/src/menu_bar.rs:768](../crates/rw-gui/src/menu_bar.rs#L768) | `[title]` | Sets the title used by exports and restore points. |
| `tw.setLocale` | [rw-gui/src/menu_bar.rs:665](../crates/rw-gui/src/menu_bar.rs#L665) | `[locale]` | Updates VM locale. |
| `openURL` | [rw-gui/src/modals/library.rs:254](../crates/rw-gui/src/modals/library.rs#L254), [rw-gui/src/modals/settings.rs:511](../crates/rw-gui/src/modals/settings.rs#L511), [rw-gui/src/modals/dialogs.rs:562](../crates/rw-gui/src/modals/dialogs.rs#L562) | `[url]`, HTTP or HTTPS | Opens a new tab. |
| `restorePoints.list` | [rw-gui/src/menu_bar.rs:637](../crates/rw-gui/src/menu_bar.rs#L637) | `[]` | Emits `restorePointsUpdated`. |
| `restorePoints.create` | [rw-gui/src/modals/dialogs.rs:439](../crates/rw-gui/src/modals/dialogs.rs#L439) | `[]` | Creates a manual restore point and reloads the list. |
| `restorePoints.load` | [rw-gui/src/modals/dialogs.rs:441](../crates/rw-gui/src/modals/dialogs.rs#L441) | `[id]` | Loads an SB3 reconstructed from the restore point. |
| `restorePoints.export` | [rw-gui/src/modals/dialogs.rs:442](../crates/rw-gui/src/modals/dialogs.rs#L442) | `[id]` | Downloads the restore point as SB3. |
| `restorePoints.delete` | [rw-gui/src/modals/dialogs.rs:443](../crates/rw-gui/src/modals/dialogs.rs#L443) | `[id]` | Deletes a point and unreferenced data. |
| `restorePoints.deleteAll` | [rw-gui/src/modals/dialogs.rs:451](../crates/rw-gui/src/modals/dialogs.rs#L451) | `[]` | Clears all restore point stores. |
| `restorePoints.setInterval` | [rw-gui/src/modals/dialogs.rs:436](../crates/rw-gui/src/modals/dialogs.rs#L436) | `[minutes]`, with `0` for never | Persists and reschedules automatic restore points. |
| `setFramerate` | [rw-gui/src/modals/settings.rs:85](../crates/rw-gui/src/modals/settings.rs#L85) | `[fps]`, including fractional values | Updates the VM framerate. |
| `setCompilerOptions` | [rw-gui/src/modals/settings.rs:286](../crates/rw-gui/src/modals/settings.rs#L286) | `[{enabled?, warpTimer?}]` | Merges compiler options. |
| `setRuntimeOptions` | [rw-gui/src/modals/settings.rs:299](../crates/rw-gui/src/modals/settings.rs#L299) | `[{fencing?, miscLimits?, maxClones?}]`, with `null` for unlimited clones | Merges runtime options. |
| `storeProjectOptions` | [rw-gui/src/modals/settings.rs:716](../crates/rw-gui/src/modals/settings.rs#L716) | `[]` | Stores settings in the project. |
| `loadExtensionURL` | [rw-blocks/src/widgets.rs:1484](../crates/rw-blocks/src/widgets.rs#L1484) | `[built-in ID or URL]` | Loads an extension. |
| `extensionManager.loadExtensionURL` | [rw-gui/src/modals/custom_extension.rs:303](../crates/rw-gui/src/modals/custom_extension.rs#L303), [rw-gui/src/modals/library.rs:1029](../crates/rw-gui/src/modals/library.rs#L1029) | `[built-in ID or URL]` | Loads an extension. |
| `setExtensionUnsandboxed` | [rw-gui/src/modals/custom_extension.rs:297](../crates/rw-gui/src/modals/custom_extension.rs#L297) | `[data URL, ...]` | Allows explicitly trusted inline and file extensions to run unsandboxed. |
| `procedures.enableReturn` | [rw-gui/src/modals/library.rs:1023](../crates/rw-gui/src/modals/library.rs#L1023) | `[]` | Emits `procedureReturnsEnabled` for the My Blocks flyout. |
| `handleExtensionButtonPress` | [rw-blocks/src/input.rs:463](../crates/rw-blocks/src/input.rs#L463) | `[callback key]` | Invokes the VM extension callback. |
| `playNote` | [rw-blocks/src/widgets.rs:1004](../crates/rw-blocks/src/widgets.rs#L1004) | `[midiNote, extensionId?]`, default extension `music` | Auditions through the VM extension’s `PLAY_NOTE` handler. |
| `stageEyedropper.start` | [rw-blocks/src/widgets.rs:1022](../crates/rw-blocks/src/widgets.rs#L1022) | `[]` | Enables pointer sampling and selection. |
| `stageEyedropper.sample` | Public bridge method | `[x, y]` in viewport CSS pixels | Emits the color and a 40×40 RGBA loupe image. |
| `stageEyedropper.cancel` | Public bridge method | `[]` | Ends sampling. |

### Sprites, costumes, and sounds

| Method | Caller | Arguments | Host status |
| --- | --- | --- | --- |
| `postSpriteInfo` | [rw-gui/src/target_pane/sprite_info.rs:223](../crates/rw-gui/src/target_pane/sprite_info.rs#L223) | `[properties]` | Posts position, size, direction, visibility, draggable, rotation style, or costume data. |
| `renameSprite` | [rw-gui/src/target_pane/sprite_info.rs:133](../crates/rw-gui/src/target_pane/sprite_info.rs#L133) | `[id, name]` | Renames a sprite. |
| `duplicateSprite` | [rw-gui/src/target_pane/sprite_list.rs:120](../crates/rw-gui/src/target_pane/sprite_list.rs#L120) | `[id]` | Duplicates a sprite. |
| `deleteSprite` | [rw-gui/src/target_pane/sprite_list.rs:98](../crates/rw-gui/src/target_pane/sprite_list.rs#L98) | `[id]` | Deletes a sprite and records its undo callback. |
| `reorderTarget` | [rw-gui/src/target_pane/sprite_list.rs:168](../crates/rw-gui/src/target_pane/sprite_list.rs#L168) | `[from, to]`, including stage index 0 | Reorders targets. |
| `exportSprite` | [rw-gui/src/target_pane/sprite_list.rs:129](../crates/rw-gui/src/target_pane/sprite_list.rs#L129) | `[id]` | Downloads the VM’s `.sprite3` archive. |
| `addSprite` | [rw-gui/src/modals/library.rs:1044](../crates/rw-gui/src/modals/library.rs#L1044) | `[sprite JSON object, JSON string, or sprite3 bytes]` | Imports a sprite. |
| `addCostumeFromLibrary` | [rw-gui/src/modals/library.rs:1059](../crates/rw-gui/src/modals/library.rs#L1059) | `[md5ext, costume]` | Loads a library costume using the VM library import path. |
| `addBackdrop` | [rw-gui/src/modals/library.rs:1078](../crates/rw-gui/src/modals/library.rs#L1078) | `[md5ext, costume]` | Adds a stage backdrop. |
| `setCostume` | [rw-gui/src/asset_list.rs:339](../crates/rw-gui/src/asset_list.rs#L339) | `[index, target?]` | Sets the current costume. |
| `renameCostume` | [rw-paint/src/editor.rs:347](../crates/rw-paint/src/editor.rs#L347) | `[index, name, target?]` | Renames the costume. |
| `reorderCostume` | [rw-gui/src/asset_list.rs:269](../crates/rw-gui/src/asset_list.rs#L269) | `[target, from, to]` | Reorders costumes. |
| `reorderSound` | [rw-gui/src/asset_list.rs:270](../crates/rw-gui/src/asset_list.rs#L270) | `[target, from, to]` | Reorders sounds. |
| `duplicateCostume` | [rw-gui/src/asset_list.rs:379](../crates/rw-gui/src/asset_list.rs#L379) | `[index, target?]` | Duplicates a costume. |
| `duplicateSound` | [rw-gui/src/asset_list.rs:380](../crates/rw-gui/src/asset_list.rs#L380) | `[index, target?]` | Duplicates a sound. |
| `deleteCostume` | [rw-gui/src/asset_list.rs:332](../crates/rw-gui/src/asset_list.rs#L332) | `[index, target?]` | Deletes a costume and records its undo callback. |
| `deleteSound` | [rw-gui/src/asset_list.rs:333](../crates/rw-gui/src/asset_list.rs#L333) | `[index, target?]` | Deletes a sound and records its undo callback. |
| `exportCostume` | [rw-gui/src/asset_list.rs:379](../crates/rw-gui/src/asset_list.rs#L379) | `[index, target?]` | Downloads the native costume file. |
| `exportSound` | [rw-gui/src/asset_list.rs:380](../crates/rw-gui/src/asset_list.rs#L380) | `[index, target?]` | Downloads the native sound file. |
| `updateSvg` | [rw-paint/src/editor.rs:535](../crates/rw-paint/src/editor.rs#L535) | `[index, svg, centerX, centerY, target?]` | Updates the costume and its saved asset. |
| `updateBitmap` | [rw-paint/src/editor.rs:544](../crates/rw-paint/src/editor.rs#L544) | `[index, PNG data URL or {width,height,data}, centerX, centerY, resolution, target?]` | Updates the costume and waits for encoded PNG bytes. |
| `getSoundBuffer` | [rw-sound/src/editor/mod.rs:379](../crates/rw-sound/src/editor/mod.rs#L379) | `[index, target?]` | Emits `soundData` with channel 0 PCM and asset metadata. |
| `updateSoundBuffer` | [rw-sound/src/editor/mod.rs:1558](../crates/rw-sound/src/editor/mod.rs#L1558) | `[index, {sampleRate, channels}, target?]` or `{index, samples, sampleRate}` | Replaces the sound buffer and encodes WAV. |
| `playSoundPreview` | [rw-gui/src/modals/library.rs:161](../crates/rw-gui/src/modals/library.rs#L161) | `[md5ext]` | Decodes through scratch-audio and plays through the shared audio context. |
| `stopSoundPreview` | [rw-gui/src/modals/library.rs:122](../crates/rw-gui/src/modals/library.rs#L122) | `[]` | Stops playback and discards any in-flight preview. |
| `addSound` | [rw-gui/src/modals/library.rs:1100](../crates/rw-gui/src/modals/library.rs#L1100), [rw-sound/src/editor/mod.rs:1572](../crates/rw-sound/src/editor/mod.rs#L1572) | `[sound, target?]` or `{name, samples, sampleRate}` | Loads a library sound or encodes supplied PCM. |
| `uploadSprite` | [rw-gui/src/target_pane.rs:151](../crates/rw-gui/src/target_pane.rs#L151) | `[]` | Opens the browser chooser and imports selected files. |
| `surpriseSprite` | [rw-gui/src/target_pane.rs:156](../crates/rw-gui/src/target_pane.rs#L156) | `[]` | Adds a randomly selected library asset. |
| `paintNewSprite` | [rw-gui/src/target_pane.rs:161](../crates/rw-gui/src/target_pane.rs#L161) | `[]` | Creates a blank SVG asset. |
| `uploadBackdrop` | [rw-gui/src/target_pane/stage_selector.rs:159](../crates/rw-gui/src/target_pane/stage_selector.rs#L159) | `[]` | Opens the browser chooser and imports selected files. |
| `surpriseBackdrop` | [rw-gui/src/target_pane/stage_selector.rs:164](../crates/rw-gui/src/target_pane/stage_selector.rs#L164) | `[]` | Adds a randomly selected library asset. |
| `paintNewBackdrop` | [rw-gui/src/target_pane/stage_selector.rs:169](../crates/rw-gui/src/target_pane/stage_selector.rs#L169) | `[]` | Creates a blank SVG asset. |
| `uploadCostume` | [rw-gui/src/asset_list.rs:450](../crates/rw-gui/src/asset_list.rs#L450) | `[]` | Opens the browser chooser and imports selected files. |
| `surpriseCostume` | [rw-gui/src/asset_list.rs:456](../crates/rw-gui/src/asset_list.rs#L456) | `[]` | Adds a randomly selected library asset. |
| `paintNewCostume` | [rw-gui/src/asset_list.rs:462](../crates/rw-gui/src/asset_list.rs#L462) | `[]` | Creates a blank SVG asset. |
| `uploadSound` | [rw-gui/src/asset_list.rs:480](../crates/rw-gui/src/asset_list.rs#L480) | `[]` | Opens the browser chooser and imports selected files. |
| `surpriseSound` | [rw-gui/src/asset_list.rs:486](../crates/rw-gui/src/asset_list.rs#L486) | `[]` | Adds a randomly selected library asset. |
| `recordSound` | [rw-gui/src/asset_list.rs:492](../crates/rw-gui/src/asset_list.rs#L492), [rw-blocks/src/widgets.rs:958](../crates/rw-blocks/src/widgets.rs#L958) | `[]` | Opens the recorder and requests microphone access. |
| `soundRecorder.listen` | [rw-gui/src/modals/sound_recorder.rs:20](../crates/rw-gui/src/modals/sound_recorder.rs#L20) | `[]` | Requests microphone input and emits RMS levels. |
| `soundRecorder.start` | [rw-gui/src/modals/sound_recorder.rs:60](../crates/rw-gui/src/modals/sound_recorder.rs#L60) | `[]` | Starts PCM capture after `soundRecorderReady`. |
| `soundRecorder.stop` | [rw-gui/src/modals/sound_recorder.rs:56](../crates/rw-gui/src/modals/sound_recorder.rs#L56) | `[]` | Stops capture and emits PCM, RMS envelope, and trim suggestions. |
| `soundRecorder.play` | [rw-gui/src/modals/sound_recorder.rs:42](../crates/rw-gui/src/modals/sound_recorder.rs#L42) | `[{trimStart?, trimEnd?}]` | Auditions the chosen part of the recording. |
| `soundRecorder.encode` | [rw-gui/src/modals/sound_recorder.rs:46](../crates/rw-gui/src/modals/sound_recorder.rs#L46) | `[{name?, trimStart?, trimEnd?, add?}]` | Encodes trimmed WAV and optionally adds it to the original target. |
| `soundRecorder.cancel` | [rw-gui/src/modals/sound_recorder.rs:68](../crates/rw-gui/src/modals/sound_recorder.rs#L68) | `[]` | Releases microphone and playback resources. |

Costume descriptors use `name`, `dataFormat`, `bitmapResolution`, `rotationCenterX`, and `rotationCenterY`. Supply `bytes` in the descriptor for a local asset. Sound descriptors use `name`, `md5` or `md5ext`, and optionally `dataFormat`, `rate`, and `sampleCount`. A local sound can supply `bytes` and `dataFormat`, or PCM with `sampleRate` and `samples` or `channels`. Recording trim bounds are fractions from zero to one.

### Additional host methods

| Method | Caller | Arguments | Host status |
| --- | --- | --- | --- |
| `loadProjectFile` | Public bridge method | `[]` | Opens the project chooser. |
| `loadDefaultProject` | Public bridge method | `[]` | Loads the bundled project. |
| `saveProject` | Public bridge method | `[filename?]` | Downloads the project. |
| `setProjectTitle` | Public bridge method | `[title]` | Updates the name used for exports. |
| `setStageSize` | Public bridge method | `[width, height]` | Updates stage dimensions. |
| `renderer.setUseHighQualityRender` | Public bridge method | `[enabled]` | Updates the renderer. |
| `setEditorDragStyle` | Public bridge method | `[enabled]` | Allows dragging any sprite or monitor in the editor. |
| `getBlocksXML` | Public bridge method | `[target?]` | Emits `toolboxUpdate`. |
| `getBlocksJSON` | Public bridge method | `[target?]` | Emits `toolboxUpdate`. |
| `getCostumeThumbnail` | Public bridge method | `[{target, index}]` | Emits `costumeThumbnail`. |
| `blockListener` | Public bridge method | `[event]` | Routes to the workspace listener. |
| `flyoutBlockListener` | Public bridge method | `[event]` | Routes to the flyout listener. |
| `variableListener` | Public bridge method | `[event]` | Routes to the stage variable listener. |
| `monitorBlockListener` | Public bridge method | `[event]` | Routes to the monitor listener. |
| `clearFlyoutBlocks` | Public bridge method | `[]` | Clears the flyout VM workspace. |
| `refreshWorkspace` | Public bridge method | `[]` | Refreshes workspace state. |
| `shareBlocksToTarget` | Public bridge method | `[blocks, destination, source?]` | Copies VM block objects to another target. |
| `addCostume` | Public bridge method | `[md5ext, costume, target?]` | Imports a costume or supplied asset bytes. |
| `renameSound` | Public bridge method | `[index, name, target?]` | Renames a sound. |
| `setVariableValue` | Public bridge method | `[target, variableId, value]` | Writes a scalar or list value. |

### Editor actions handled in Rust

| Method | Caller | Arguments | Host status |
| --- | --- | --- | --- |
| `tw.openAddons` | [rw-gui/src/menu_bar.rs:387](../crates/rw-gui/src/menu_bar.rs#L387) | Local UI action | Opens the Rust addon settings page. |
| `tw.openAddonSettings` | [rw-gui/src/menu_bar.rs:658](../crates/rw-gui/src/menu_bar.rs#L658) | Local UI action | Opens addon settings with the requested addon selected for search. |
| `tw.openAdvancedSettings` | [rw-gui/src/menu_bar.rs:657](../crates/rw-gui/src/menu_bar.rs#L657) | Local UI action | Opens `ModalKind::Settings`. |
| `tw.openRestorePoints` | [rw-gui/src/menu_bar.rs:635](../crates/rw-gui/src/menu_bar.rs#L635) | Local UI action | Opens the Rust dialog and requests `restorePoints.list`. |
| `tw.setGuiTheme` | [rw-gui/src/menu_bar.rs:667](../crates/rw-gui/src/menu_bar.rs#L667) | Local UI action | Updates the Rust theme preference. |
| `tw.setBlocksTheme` | [rw-gui/src/menu_bar.rs:668](../crates/rw-gui/src/menu_bar.rs#L668) | Local UI action | Updates the block palette preference. |
| `tw.setAccent` | [rw-gui/src/menu_bar.rs:669](../crates/rw-gui/src/menu_bar.rs#L669) | Local UI action | Updates the Rust accent preference. |
| `openSpriteLibrary` | [rw-gui/src/target_pane.rs:146](../crates/rw-gui/src/target_pane.rs#L146) | Local UI action | Opens the Rust sprite library. |
| `openBackdropLibrary` | [rw-gui/src/target_pane/stage_selector.rs:154](../crates/rw-gui/src/target_pane/stage_selector.rs#L154), [rw-gui/src/asset_list.rs:438](../crates/rw-gui/src/asset_list.rs#L438) | Local UI action | Opens the Rust backdrop library. |
| `openCostumeLibrary` | [rw-gui/src/asset_list.rs:468](../crates/rw-gui/src/asset_list.rs#L468) | Local UI action | Opens the Rust costume library. |
| `openSoundLibrary` | [rw-gui/src/asset_list.rs:498](../crates/rw-gui/src/asset_list.rs#L498) | Local UI action | Opens the Rust sound library. |

The addon runtime uses direct calls through `rustwarpHost.addons`. Its consumers include [rw-addons/src/lib.rs:182](../crates/rw-addons/src/lib.rs#L182), [rw-addons/src/blocks.rs:140](../crates/rw-addons/src/blocks.rs#L140).

## Events

| `type` | Other fields |
| --- | --- |
| `projectLoaded`, `projectChanged` | None |
| `projectMetadata` | `title`, `project_id` (Scratch project ID or null) |
| `usernameChanged` | `username` |
| `cloudVariablesChanged` | `enabled` |
| `deletionChanged` | `kind` (`sprite`, `costume`, `sound`, or null) |
| `restorePointsUpdated` | `points` with numeric `id`, `label`, and `size_bytes`, `interval_minutes`, and deduplicated `total_size` |
| `procedureReturnsEnabled`, `stageEyedropperEnded`, `soundPreviewEnded`, `soundRecorderOpened` | None |
| `stageColorSampled` | Viewport `x`, `y`, image `width` and `height`, `rgba` color, flat RGBA `pixels`, and `selected` |
| `soundRecorderReady` | `sample_rate` |
| `soundRecorderLevel` | `level` (RMS) |
| `soundRecorderStopped` | Mono PCM `samples`, `levels`, `sample_rate`, `trim_start`, and `trim_end` |
| `soundRecorderEncoded` | `name`, `wav` bytes |
| `soundRecorderError` | `message` |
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

## Restore point storage

RustWarp uses the TurboWarp `TW_RestorePoints` IndexedDB database, version 2. Numeric keys index metadata in `meta`, project JSON in `projects`, and stage PNG snapshots in `thumbnails`. The `assets` store deduplicates binary data by `md5ext`. IndexedDB is scoped to the current site origin. Export writes a standard SB3 archive.

## Browser smoke test

With the webpack dev server running, use `node web/tests/host-smoke.mjs` from the repository root. The script uses Playwright from `tools/pixeldiff/node_modules` by default. Set `PLAYWRIGHT_MODULE` for an existing Playwright install, `CHROMIUM_PATH` for a cached Chromium executable, and `RUSTWARP_URL` for a nondefault dev server. The browser uses fixture responses for Scratch CDN assets and Chromium's simulated microphone.
