# TurboWarp addons

This inventory follows `scratch-gui/src/addons/generated/addon-manifests.js`
and its generated manifest entries for TurboWarp Addons revision `ab799f7`.
The App/UI integrations refer to RustWarp’s crate ownership. Category A runs
in the host with the original userscript. Disable Vibrations is in A because
it wraps browser haptics and needs no editor APIs. B needs Rust editor integration.
C has only userstyles, which map to layout, theme or painting changes.

| Category | Count |
| --- | ---: |
| A | 4 |
| B | 70 |
| C | 7 |
| Total | 81 |


## TurboWarp behavior

`settings-store.js` uses localStorage key `tw:addons` and a sparse object with
`"_": 5` and per-addon overrides. The effective enabled flag and setting values
fall back to the manifest. Browser feature checks run before the manifest is
used. The `?addons=id,id` query forces the indicated set for the session and
suppresses local writes.

Defaults (subject to browser support)

`editor-devtools`, `find-bar`, `middle-click-popup`, `jump-to-def`, `reorder-custom-inputs`, `editor-searchable-dropdowns`, `drag-drop`, `pause`, `mute-project`, `color-picker`, `onion-skinning`, `bitmap-copy`, `paint-skew`, `pick-colors-from-stage`, `folders`, `block-switching`, `block-cherry-picking`, `move-to-top-bottom`, `block-duplicate`, `rename-broadcasts`, `editor-comment-previews`.


- Version 1 splits project info into Block Count and interface customization
  into Remove Backpack and Remove Feedback.
- Version 2 keeps hover mode for an enabled Hide Flyout when the legacy
  `toggled` property is absent.
- Version 3 preserves an explicit Editor Devtools disable in Find Bar and
  Middle Click Popup.
- Version 4 merges Fullscreen's `hideToolbar` and `hoverToolbar` into `toolbar`.
- Presets apply all manifest defaults, then the preset overrides. Resetting an
  addon clears its known setting overrides and keeps its enabled flag. Reset All
  restores default enables and clears the stored overrides.
- Export contains `core.lightTheme`, `core.version`, and an `addons` map whose
  entries contain `enabled` and `settings`. Import applies known entries and
  skips rejected individual settings. A six-digit color is stored, with an
  eight-digit import losing alpha.
- Enable is live. Disable is live only with `dynamicDisable`. A setting
  without `dynamic` marks the settings page for reload. An addon that has run
  gets `settings.change`, `self.disabled`, and `self.reenabled` as applicable.
  The settings page sends revisioned snapshots on `addons-change` and reloads
  editor tabs on `addons-reload`.
- Conditions combine addon IDs with OR and setting keys with AND. Each setting
  can accept one or several values. Styles re-evaluate when settings change.
  Highest precedence among the explicit list is Hide Stage, then Customizable
  Block Colors, Display Stage on Left and Two-column Editor.
- GUI dark mode belongs to the editor's global `tw:theme` preference.
  Customizable Block Colors (`editor-theme3`) changes the block palette and
  offers Dark and Darker presets.

## Inventory

The API column identifies dependencies of userscripts, including local helper
modules, or CSS targets for theme and layout changes. Standard settings,
resource and lifecycle methods are shared across entries. The generated
manifests also carry credits, tags, preset values and localization keys.

| Addon | Category and crate | Behavior | Userscripts | Userstyles | API / UI targets | Settings and defaults | Lifecycle | Editor status |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| cat-blocks | B · rw-blocks | Brings back editor cat hat blocks that were first introduced for April Fools' Day 2020. | `userscript.js` | — | `Blockly.BlockSvg.START_HAT_HEIGHT`, `Blockly.BlockSvg.START_HAT_PATH`, `Blockly.BlockSvg.TOP_LEFT_CORNER_DEFINE_HAT`, `Blockly.BlockSvg.prototype.CAT_BLOCKS`, `Blockly.BlockSvg.prototype.dispose`, `Blockly.BlockSvg.prototype.getCatFacePosition`, `Blockly.BlockSvg.prototype.initCatStuff`, `Blockly.BlockSvg.prototype.renderCatFace_`, `Blockly.BlockSvg.prototype.renderDraw_`, `Blockly.BlockSvg.prototype.sa_catBlockConstructor`, `Blockly.BlockSvg.prototype.setGlowStack`, `Blockly.BlockSvg.prototype.shouldWatchMouse`, `Blockly.Events.disable`, `Blockly.Events.enable`, `Blockly.Xml.clearWorkspaceAndLoadFromXml`, `Blockly.Xml.workspaceToDom`, `Blockly.getMainWorkspace`, `Blockly.utils.createSvgElement`, `document.addEventListener`, `document.removeEventListener`, `tab.traps.getBlockly`, `tab.traps.vm`, `vm.editingTarget`, `vm.emitWorkspaceUpdate`, `window.CAT_CHASE_MOUSE`, `window.vmLoadHigh`, `workspace.getFlyout`, `workspace.getParentSvg`, `workspace.getToolbox`, `workspace.getWidth`, `workspace.scale`, `workspace.scrollX`, `workspace.scrollY`, `workspace.toolboxRefreshEnabled_` | `watch` boolean `false` (reload) | Off, reload to disable, editor only | Missing |
| editor-devtools | B · rw-blocks | Adds new menu options to the editor: copy/paste blocks, better clean up, and more! | `userscript.js` | — | `Blockly.Block`, `Blockly.VariableModel`, `Blockly.Xml.domToWorkspace`, `Blockly.getMainWorkspace`, `document.URL.indexOf`, `document.activeElement`, `document.activeElement.tagName`, `document.createEvent`, `document.dispatchEvent`, `document.implementation.createDocument`, `document.querySelector`, `document.querySelectorAll`, `tab.createBlockContextMenu`, `tab.traps.getBlockly`, `tab.traps.vm`, `tab.waitForElement`, `vm.editingTarget`, `vm.runtime.targets`, `window.prompt`, `workspace.deleteVariableById`, `workspace.getTopComments`, `workspace.getVariableMap`, `workspace.undoStack_` | `enableCleanUpPlus` boolean `true`<br>`enablePasteBlocksAtMouse` boolean `true` | On, reload to disable, editor only | Partial |
| find-bar | B · rw-blocks | Adds a find bar to find and jump to scripts, costumes and sounds next to the sounds tab. Use Ctrl+Left and Ctrl+Right in the code area to navigate to previous or next visited position after using the find bar. | `userscript.js` | `userstyle.css` | `Blockly.Block`, `Blockly.BlockSvg`, `Blockly.FieldImage`, `Blockly.Gesture.prototype.doBlockClick_`, `Blockly.VariableModel`, `Blockly.Workspace`, `Blockly.getMainWorkspace`, `document.activeElement.tagName`, `document.addEventListener`, `document.createElement`, `document.createTextNode`, `document.getElementsByClassName`, `document.querySelector`, `runtime.targets`, `tab.displayNoneWhileDisabled`, `tab.redux.addEventListener`, `tab.redux.initialize`, `tab.redux.state.scratchGui.editorTab.activeTabIndex`, `tab.scratchClass`, `tab.traps.getBlockly`, `tab.traps.getInternalKey`, `tab.traps.vm`, `tab.traps.vm.runtime`, `tab.waitForElement`, `vm.runtime.getEditingTarget`, `vm.setEditingTarget`, `workspace.getAllBlocks`, `workspace.getBlockById`, `workspace.getMetrics`, `workspace.getTopBlocks`, `workspace.getVariableMap`, `workspace.hideChaff`, `workspace.scale`, `workspace.scrollbar.set` | — | On, live disable, editor only | Partial |
| middle-click-popup | B · rw-blocks | Middle or shift-click the code area, or press Ctrl+Space to bring up a block search window. Type block names (or parts of them) and drag them into the code area to add them to your project. The menu can be navigated with the arrow keys and Enter and supports autocompleting with Tab. To prevent the menu from closing, hold Shift while dragging blocks out of it. | `userscript.js` | `userstyle.css` | `Blockly.DELETE_AREA_TOOLBOX`, `Blockly.Events.BlockCreate`, `Blockly.Events.disable`, `Blockly.Events.enable`, `Blockly.Events.fire`, `Blockly.Events.isEnabled`, `Blockly.FieldImage`, `Blockly.Gesture.prototype.doWorkspaceClick_`, `Blockly.Msg.SENSING_OF_BACKDROPNAME`, `Blockly.Msg.SENSING_OF_BACKDROPNUMBER`, `Blockly.Msg.SENSING_OF_COSTUMENAME`, `Blockly.Msg.SENSING_OF_COSTUMENUMBER`, `Blockly.Msg.SENSING_OF_DIRECTION`, `Blockly.Msg.SENSING_OF_SIZE`, `Blockly.Msg.SENSING_OF_VOLUME`, `Blockly.Msg.SENSING_OF_XPOSITION`, `Blockly.Msg.SENSING_OF_YPOSITION`, `Blockly.WorkspaceSvg.prototype.isDeleteArea`, `Blockly.Xml.domToBlock`, `Blockly.Xml.workspaceToDom`, `Blockly.getMainWorkspace`, `Blockly.scratchBlocksUtils.changeObscuredShadowIds`, `document.addEventListener`, `document.body.appendChild`, `document.createElement`, `document.createElementNS`, `document.createTextNode`, `tab.direction`, `tab.editorMode`, `tab.redux.state.scratchGui.editorTab.activeTabIndex`, `tab.scratchClass`, `tab.traps.getBlockly`, `tab.traps.vm`, `vm.getAddonBlock`, `vm.runtime.getSpriteTargetByName`, `vm.runtime.getTargetForStage`, `window.innerHeight`, `window.innerWidth`, `workspace.getGesture`, `workspace.getToolbox`, `workspace.scale`, `workspace.setResizesEnabled`, `workspace.startDragWithFakeEvent` | `popup_scale` integer `48` (1–100)<br>`popup_width` integer `16` (1–100)<br>`popup_max_height` integer `40` (1–100) | On, reload to disable, editor only | Partial |
| jump-to-def | B · rw-blocks | Allows you to jump to a custom block's definition using the middle mouse button or Shift+Click on the block. | `userscript.js` | — | `Blockly.Gesture.prototype`, `Blockly.Gesture.prototype.doBlockClick_`, `tab.traps.getBlockly` | — | On, live disable | Partial |
| reorder-custom-inputs | B · rw-blocks | Allows rearranging custom block parameters on the "Make a block" screen. | `userscript.js` | `arrows.css` | `Blockly.Blocks`, `Blockly.DUMMY_INPUT`, `Blockly.Events.disable`, `Blockly.Events.enable`, `Blockly.FieldTextInputRemovable.prototype.showEditor_`, `Blockly.INPUT_VALUE`, `Blockly.WidgetDiv.DIV.insertAdjacentHTML`, `Blockly.WidgetDiv.DIV.lastChild.addEventListener`, `Blockly.WidgetDiv.DIV.querySelectorAll`, `Blockly.WidgetDiv.hide`, `Blockly.getMainWorkspace`, `tab.redux.state.scratchGui.customProcedures.active`, `tab.traps.getBlockly`, `tab.traps.getWorkspace` | `InsertInputsAfter` boolean `false` | On, live disable, editor only | Partial |
| editor-searchable-dropdowns | B · rw-blocks | Allows you to search the options in block dropdowns. | `userscript.js` | `userscript.css` | `Blockly.DropDownDiv.clearContent`, `Blockly.DropDownDiv.content_.style.height`, `Blockly.DropDownDiv.getContentDiv`, `Blockly.DropDownDiv.hide`, `Blockly.DropDownDiv.show`, `Blockly.Events.setGroup`, `Blockly.FieldDropdown.prototype.getOptions`, `Blockly.FieldVariable.prototype.onItemSelected`, `Blockly.selected`, `document.createElement`, `document.querySelector`, `tab.displayNoneWhileDisabled`, `tab.traps.getBlockly`, `tab.traps.vm`, `vm.editingTarget`, `vm.editingTarget.isStage`, `vm.editingTarget.lookupVariableByNameAndType`, `vm.runtime.getAllVarNamesOfType`, `workspace.createVariable` | — | On, live disable, Desktop default only, editor only | Partial |
| data-category-tweaks-v2 | B · rw-blocks | Provides tweaks for the Data ("Variables") block category. | `userscript.js` | — | `Blockly.getMainWorkspace`, `ScratchBlocks.Colours.data.primary`, `ScratchBlocks.Colours.data.tertiary`, `ScratchBlocks.Colours.data_lists.primary`, `ScratchBlocks.Colours.data_lists.tertiary`, `ScratchBlocks.DataCategory`, `ScratchBlocks.Flyout.prototype.show`, `document.createElement`, `runtime.js`, `tab.traps.getBlockly`, `tab.traps.vm`, `vm.editingTarget`, `vm.emitWorkspaceUpdate`, `vm.runtime.getBlocksXML`, `workspace.getVariableById`, `workspace.refreshToolboxSelection_` | `separateListCategory` boolean `true`<br>`separateLocalVariables` boolean `false`<br>`moveReportersDown` boolean `false` | Off, live disable, editor only | Missing |
| block-palette-icons | C · rw-blocks | Adds icons inside the colored circles that identify block categories. | — | `userstyle.css` | — | — | Off, live disable, editor only | Complete |
| hide-flyout | B · rw-blocks | Hides the block palette unless you're hovering over it. Click the lock icon to lock it in place temporarily. Or use the "category click" mode to show/hide it when you click a block category. | `userscript.js` | `style.css` | `Blockly.Flyout.prototype.stepScrollAnimation`, `Blockly.Toolbox.prototype.selectCategoryById`, `Blockly.Toolbox.prototype.setSelectedItem`, `Blockly.getMainWorkspace`, `Blockly.svgResize`, `document.body.addEventListener`, `document.createElement`, `document.createElementNS`, `document.documentElement.classList.toggle`, `document.querySelector`, `self.enabledLate`, `tab.displayNoneWhileDisabled`, `tab.redux.addEventListener`, `tab.redux.initialize`, `tab.redux.state.scratchGui.mode.isFullScreen`, `tab.traps.getBlockly`, `tab.traps.getWorkspace`, `tab.waitForElement` | `toggle` select `"cathover"` [`"hover"`, `"cathover"`, `"category"`]<br>`speed` select `"default"` [`"none"`, `"short"`, `"default"`, `"long"`]<br>`lockLoad` boolean `false` (reload) | Off, live disable, editor only | Partial |
| mediarecorder | B · rw-app | Adds a "start recording" button to the editor menu bar that allows you to record the project's stage. | `userscript.js` | `style.css` | `document.createElement`, `navigator.mediaDevices.getUserMedia`, `tab.createModal`, `tab.redux.state`, `tab.scratchClass`, `tab.traps.vm`, `tab.traps.vm.runtime.off`, `tab.waitForElement`, `vm.runtime.audioEngine.audioContext.createMediaStreamDestination`, `vm.runtime.audioEngine.inputNode.connect`, `vm.runtime.once`, `vm.runtime.renderer.canvas.captureStream` | — | Off, reload to disable, Requires MediaRecorder | Missing |
| drag-drop | B · rw-app | Lets you drag images and sounds from your file manager into the sprite pane or costume/sound list. You can also drag text files into lists or "ask and wait" question inputs. | `userscript.js` | — | `document.addEventListener`, `document.body.appendChild`, `document.querySelector`, `window.HTMLInputElement.prototype`, `window.requestAnimationFrame` | `use-hd-upload` boolean `false` if `{"addonEnabled":"better-img-uploads"}` | On, live disable | Missing |
| debugger | B · rw-blocks, rw-gui | Adds a new "debugger" window to the editor. Allows for logging into the "Logs" tab of the debugger window using the "log", "warn" and "error" blocks. The "breakpoint" block will pause the project when executed. All running stacks of blocks can be viewed in the "Threads" tab of the debugger window, and when paused the "Step" button can be used to execute the next block. A graph of frames per second and number of clones can be viewed in the "Performance" tab. Allows for timing sections of your code with the "start timing" and "stop timing" block. Timing results and more are accessible from the "Timing" tab. | `userscript.js` | `style.css` | `ScratchBlocks.Blocks`, `ScratchBlocks.ScratchMsgs.translate`, `document.addEventListener`, `document.body.append`, `document.body.clientHeight`, `document.body.clientWidth`, `document.createElement`, `document.documentElement`, `document.documentElement.clientHeight`, `document.documentElement.clientWidth`, `document.removeEventListener`, `runtime.profiler`, `runtime.threads`, `tab.addBlock`, `tab.appendToSharedSpace`, `tab.editorMode`, `tab.getCustomBlock`, `tab.loadScript`, `tab.prompt`, `tab.recolorable`, `tab.redux`, `tab.redux.addEventListener`, `tab.redux.dispatch`, `tab.redux.state.scratchGui.mode.isPlayerOnly`, `tab.scratchClass`, `tab.traps.getBlockly`, `tab.traps.getWorkspace`, `tab.traps.vm`, `tab.waitForElement`, `vm.editingTarget`, `vm.editingTarget.id`, `vm.exports.Sampler`, `vm.on`, `vm.runtime`, `vm.runtime._cloneCounter`, `vm.runtime._getMonitorThreadCount`, `vm.runtime._hats`, `vm.runtime._primitives.data_addtolist`, `vm.runtime._primitives.data_insertatlist`, `vm.runtime._primitives.data_setvariableto`, `vm.runtime._step`, `vm.runtime.attachAudioEngine`, `vm.runtime.audioEngine`, `vm.runtime.audioEngine.audioContext`, `vm.runtime.audioEngine.audioContext.resume`, `vm.runtime.audioEngine.audioContext.suspend`, `vm.runtime.clonesAvailable`, `vm.runtime.compilerOptions.enabled`, `vm.runtime.currentMSecs`, `vm.runtime.currentStepTime`, `vm.runtime.emit`, `vm.runtime.flyoutBlocks.getBlock`, `vm.runtime.frameLoop.framerate`, `vm.runtime.getTargetById`, `vm.runtime.greenFlag`, `vm.runtime.ioDevices.clock._paused`, `vm.runtime.ioDevices.clock._pausedTime`, `vm.runtime.ioDevices.clock.pause`, `vm.runtime.ioDevices.clock.resume`, `vm.runtime.once`, `vm.runtime.profiler`, `vm.runtime.sampler`, `vm.runtime.sampler.isAvailable`, `vm.runtime.sampler.setEnabled`, `vm.runtime.sequencer.activeThread`, `vm.runtime.sequencer.stepThread`, `vm.runtime.sequencer.stepThreads`, `vm.runtime.startHats`, `vm.runtime.targets`, `vm.runtime.threads`, `vm.runtime.threads.findIndex`, `vm.runtime.threads.forEach`, `vm.runtime.threads.indexOf`, `vm.runtime.threads.some`, `vm.setCompilerOptions`, `vm.setEditingTarget`, `window.ResizeObserver`, `window.addEventListener`, `window.dispatchEvent`, `workspace.blockDB_`, `workspace.getAllBlocks`, `workspace.getBlockById`, `workspace.isFlyout` | `log_clear_greenflag` boolean `false`<br>`log_greenflag` boolean `false`<br>`log_clone_create` boolean `false`<br>`log_failed_clone_creation` boolean `true` (reload)<br>`log_broadcasts` boolean `false`<br>`log_max_list_length` boolean `true` (reload)<br>`log_invalid_cloud_data` boolean `false` (reload)<br>`fancy_graphs` boolean `false` (reload)<br>`auto_stop_timing` boolean `false` (reload)<br>`show_ratio_time` boolean `false` (reload) | Off, reload to disable, editor only | Partial |
| pause | B · rw-gui | Adds a button to pause the project next to the green flag. | `userscript.js` | `style.css` | `document.addEventListener`, `document.createElement`, `tab.appendToSharedSpace`, `tab.displayNoneWhileDisabled`, `tab.waitForElement` | — | On, live disable | Complete |
| mute-project | B · rw-gui | Ctrl+Click the green flag to mute/unmute the project. | `userscript.js` | — | `document.createElement`, `tab.appendToSharedSpace`, `tab.displayNoneWhileDisabled`, `tab.traps.vm`, `tab.waitForElement` | — | On, live disable | Complete |
| vol-slider | B · rw-gui | Adds a volume slider next to the green flag controls. | `userscript.js` | `userstyle.css`, `hover.css` if `{"settings":{"always":false}}` | `document.createElement`, `tab.appendToSharedSpace`, `tab.displayNoneWhileDisabled`, `tab.traps.vm`, `tab.waitForElement`, `vm.runtime.audioEngine`, `vm.runtime.once` | `defVol` integer `100` (0–100) (reload)<br>`always` boolean `false` (reload) | Off, live disable | Partial |
| clones | B · rw-gui | Adds a counter above the stage in the editor which shows the total amount of clones. | `userscript.js` | `style.css` | `document.createElement`, `self.enabledLate`, `tab.appendToSharedSpace`, `tab.displayNoneWhileDisabled`, `tab.editorMode`, `tab.redux.state.scratchGui.mode.isEmbedded`, `tab.traps.vm`, `tab.waitForElement`, `vm.runtime._cloneCounter`, `vm.runtime._step`, `vm.runtime.runtimeOptions.maxClones`, `vm.runtime.targets` | `projectpage` boolean `false`<br>`showicononly` boolean `false` | Off, live disable, editor only | Partial |
| mouse-pos | B · rw-gui | Displays your mouse x/y position above the stage in the editor. | `userscript.js` | `style.css` | `document.createElement`, `tab.appendToSharedSpace`, `tab.displayNoneWhileDisabled`, `tab.editorMode`, `tab.traps.vm`, `tab.waitForElement`, `vm.runtime.ioDevices.mouse`, `vm.runtime.ioDevices.mouse.__scratchX`, `vm.runtime.ioDevices.mouse.__scratchY`, `vm.runtime.ioDevices.mouse._scratchX`, `vm.runtime.ioDevices.mouse._scratchY` | — | Off, live disable, editor only | Partial |
| color-picker | B · rw-blocks | Adds hex code inputs to color pickers. | `userscript.js` | `style.css` | `ScratchBlocks.DropDownDiv.getContentDiv`, `ScratchBlocks.FieldColourSlider.prototype.showEditor_`, `ScratchBlocks.FieldColourSlider.prototype.sliderCallbackFactory_`, `document.body.classList.add`, `document.body.classList.remove`, `document.createElement`, `document.querySelector`, `tab.displayNoneWhileDisabled`, `tab.editorMode`, `tab.redux`, `tab.redux.addEventListener`, `tab.redux.dispatch`, `tab.redux.initialize`, `tab.redux.removeEventListener`, `tab.redux.state`, `tab.redux.state.scratchGui`, `tab.redux.state.scratchPaint`, `tab.redux.state.scratchPaint.color.eyeDropper.callback`, `tab.redux.state.scratchPaint.color.eyeDropper.previousTool`, `tab.redux.state.scratchPaint.fillMode`, `tab.scratchClass`, `tab.traps.getBlockly`, `tab.waitForElement` | — | On, live disable, editor only | Partial |
| remove-sprite-confirm | B · rw-gui | Asks if you're sure when deleting a sprite inside a project. | `userscript.js` | — | `tab.redux.dispatch`, `tab.redux.state`, `tab.redux.state.scratchGui.restoreDeletion`, `tab.traps.vm`, `vm.deleteSprite` | — | Off, live disable, editor only | Complete |
| block-count | B · rw-blocks | Shows the total number of blocks in a project in the editor menu bar. Previously part of "sprite and script count". | `blockcount.js` | — | `document.createElement`, `tab.displayNoneWhileDisabled`, `tab.traps.vm`, `tab.waitForElement`, `vm.editingTarget`, `vm.off`, `vm.on`, `vm.runtime.off`, `vm.runtime.on`, `vm.runtime.targets.map` | — | Off, live disable, editor only | Partial |
| onion-skinning | B · rw-paint | Shows transparent overlays of previous or next costumes when editing a costume. Controlled by buttons under the costume editor by the zoom buttons. | `userscript.js` | `style.css` | `document.body.addEventListener`, `document.createElement`, `document.createElementNS`, `document.createTextNode`, `document.querySelector`, `document.querySelectorAll`, `paper.Base`, `paper.Layer`, `paper.Layer.prototype.remove`, `paper.Matrix`, `paper.Point`, `paper.Project.prototype.addLayer`, `paper.Project.prototype.importJSON`, `paper.Raster`, `paper.Size`, `paper.js`, `paper.project`, `paper.project.importSVG`, `paper.project.layers`, `paper.project.layers.find`, `tab.appendToSharedSpace`, `tab.displayNoneWhileDisabled`, `tab.redux.state.scratchPaint.fillMode`, `tab.traps.getInternalKey`, `tab.traps.getPaper`, `tab.traps.vm`, `tab.waitForElement`, `vm.editingTarget.sprite.costumes`, `vm.getCostume`, `window.devicePixelRatio` | `default` boolean `false` (reload)<br>`previous` integer `1` (0–100) (reload)<br>`next` integer `0` (0–100) (reload)<br>`opacity` integer `25` (0–100) (reload)<br>`opacityStep` integer `10` (0–100) (reload)<br>`layering` select `"front"` [`"front"`, `"behind"`] (reload)<br>`mode` select `"merge"` [`"merge"`, `"tint"`] (reload)<br>`beforeTint` color `"#FF0000"` (reload)<br>`afterTint` color `"#0000FF"` (reload) | On, live disable, editor only | Partial |
| paint-snap | B · rw-paint | Snap objects in the costume editor to bounding boxes and vector nodes. | `userscript.js` | `userstyle.css` | `document.body.addEventListener`, `document.createElement`, `document.createElementNS`, `document.createTextNode`, `document.querySelectorAll`, `paper.Color`, `paper.Group`, `paper.Path.Circle`, `paper.Path.Line`, `paper.Path.Rectangle`, `paper.Point`, `paper.Rectangle`, `paper.project.getItem`, `paper.project.layers`, `paper.tools`, `paper.view.bounds.unite`, `paper.view.zoom`, `tab.appendToSharedSpace`, `tab.displayNoneWhileDisabled`, `tab.traps.getPaper`, `tab.traps.vm`, `tab.waitForElement`, `vm.on`, `vm.runtime.stageHeight`, `vm.runtime.stageWidth` | `enable-default` boolean `true` (reload)<br>`guide-color` color `"#ff0000"`<br>`pageCenter` boolean `true` (reload)<br>`pageAxes` boolean `true` (reload)<br>`pageEdges` boolean `true` (reload)<br>`pageCorners` boolean `false` (reload)<br>`objectEdges` boolean `true` (reload)<br>`objectCenters` boolean `true` (reload)<br>`objectMidlines` boolean `true` (reload)<br>`objectCorners` boolean `false` (reload)<br>`boxCenter` boolean `true` (reload)<br>`boxCorners` boolean `false` (reload)<br>`boxEdgeMids` boolean `false` (reload)<br>`threshold` positive_integer `10` (4–100) (reload) | Off, live disable | Missing |
| default-costume-editor-color | B · rw-paint | Changes the default colors and outline size used by the costume editor. | `userscript.js` | — | `tab.redux.addEventListener`, `tab.redux.dispatch`, `tab.redux.initialize`, `tab.redux.state`, `tab.redux.state.scratchPaint.color.strokeWidth`, `tab.redux.state.scratchPaint.mode`, `tab.traps.getPaper` | `fill` color `"#9966FF"`<br>`stroke` color `"#000000"`<br>`strokeSize` integer `4` (0–100)<br>`persistence` boolean `true` | Off, live disable, editor only | Partial |
| bitmap-copy | B · rw-paint | Allows you to copy a bitmap image from the costume editor into the system clipboard, so that you can paste it in other websites or software. | `userscript.js` | — | `tab.redux.addEventListener`, `tab.redux.initialize`, `tab.redux.state` | — | On, live disable, Requires Clipboard.write, editor only | Partial |
| 2d-color-picker | B · rw-paint | Replaces saturation and brightness sliders in the costume editor with a 2D color picker. Hold Shift while dragging the cursor to change the values on a single axis. | `userscript.js` | `style.css` | `document.createElement`, `document.getElementsByClassName`, `tab.editorMode`, `tab.redux`, `tab.redux.addEventListener`, `tab.redux.dispatch`, `tab.redux.initialize`, `tab.redux.removeEventListener`, `tab.redux.state`, `tab.redux.state.scratchPaint`, `tab.redux.state.scratchPaint.color.eyeDropper.callback`, `tab.redux.state.scratchPaint.color.eyeDropper.previousTool`, `tab.redux.state.scratchPaint.fillMode`, `tab.redux.state.scratchPaint.fillMode.gradientType`, `tab.scratchClass`, `tab.waitForElement`, `window.addEventListener`, `window.removeEventListener` | — | Off, reload to disable, editor only | Partial |
| paint-skew | B · rw-paint | Hold Ctrl while scaling an object on its sides to skew it. Hold Alt while skewing an object to skew it from its center. | `userscript.js` | — | `paper.Point`, `paper.tool`, `paper.tool.boundingBoxTool`, `paper.tool.boundingBoxTool._modeMap`, `tab.redux.addEventListener`, `tab.redux.initialize`, `tab.traps.getPaper` | — | On, live disable, editor only | Partial |
| better-img-uploads | B · rw-gui | Adds a new button above the "upload costume" button that automatically converts uploaded bitmap images into SVG (vector) images to avoid losing quality. | `userscript.js` | `style.css` | `document.createElement`, `document.getElementById`, `tab.displayNoneWhileDisabled`, `tab.scratchClass`, `tab.waitForElement`, `window.innerWidth` | `fitting` select `"fit"` [`"full"`, `"fill"`, `"fit"`] | Off, live disable, editor only | Missing |
| pick-colors-from-stage | B · rw-paint | Allows the eyedropper in the costume editor to also pick colors from the stage. | `userscript.js` | `style.css` | `document.addEventListener`, `document.body.classList.toggle`, `tab.redux.addEventListener`, `tab.redux.dispatch`, `tab.redux.initialize`, `tab.redux.state.scratchGui.colorPicker.active` | — | On, live disable, editor only | Partial |
| custom-block-shape | B · rw-blocks | Adjust the padding, corner radius, and notch height of blocks. | `userscript.js` | — | `tab.traps.getBlockly`, `tab.traps.getWorkspace`, `tab.traps.vm`, `vm.editingTarget`, `vm.emitWorkspaceUpdate`, `window.Blockly`, `window.Blockly.Xml.clearWorkspaceAndLoadFromXml`, `window.Blockly.Xml.workspaceToDom`, `workspace.getFlyout`, `workspace.getToolbox`, `workspace.toolboxRefreshEnabled_` | `paddingSize` integer `100` (50–200)<br>`cornerSize` integer `100` (0–300)<br>`notchSize` integer `100` (0–150)<br>Presets `default3`, `default2`, `flat3`, `flat2` | Off, live disable, editor only | Missing |
| editor-square-inputs | B · rw-blocks | Makes certain block input types (such as text or color) rectangular instead of round, like in Scratch 2.0. | `userscript.js` | — | `ScratchBlocks.BlockSvg.prototype.jsonInit`, `ScratchBlocks.OUTPUT_SHAPE_SQUARE`, `tab.traps.getBlockly`, `tab.traps.getWorkspace`, `tab.traps.vm` | `text` boolean `true`<br>`color` boolean `true`<br>`number` boolean `false` (reload) | Off, live disable, editor only | Complete |
| zebra-striping | B · rw-blocks | Makes blocks of the same category alternate between lighter and darker shades when nested inside each other. This is also known as zebra striping. | `userscript.js` | `userstyle.css` | `ScratchBlocks.BlockSvg.prototype.render`, `document.documentElement.style.setProperty`, `tab.traps.getBlockly`, `tab.traps.vm`, `tab.waitForElement`, `vm.editingTarget`, `vm.emitWorkspaceUpdate` | `shade` select `"lighter"` [`"lighter"`, `"darker"`]<br>`intensity` integer `20` (0–100) | Off, live disable, editor only | Partial |
| editor-compact | B · rw-gui, rw-app | Decreases the size of buttons, input fields, the menu bar, and other elements in the editor, making more space for components such as the code area, the costume editor, and costume previews, as was the case in Scratch 2.0. | `userscript.js` | `userstyle.css`, `hide-labels.css` if `{"settings":{"hideLabels":true}}`, `sprite-properties.css` if `{"addonEnabled":["sprite-properties"]}` | `document.querySelectorAll`, `tab.waitForElement`, `window.dispatchEvent` | `hideLabels` boolean `true` (reload) | Off, live disable, editor only | Missing |
| custom-menu-bar | C · rw-gui | Allows you to hide specific editor menu bar items or remove their labels or icons. | — | `menu-icons.css` if `{"settings":{"menu-labels":"icons"}}`, `menu-labels.css` if `{"settings":{"menu-labels":"labels"}}` | `CSS menu-bar_collapsible-label`, `CSS menu-bar_file-group`, `CSS menu-bar_hoverable`, `CSS menu-bar_tutorials-label`, `CSS settings-menu_dropdown-label` | `menu-labels` select `"both"` [`"both"`, `"icons"`, `"labels"`] | Off, live disable | Partial |
| editor-theme3 | B · rw-blocks, rw-theme | Edit block colors for each category in the editor. | `theme3.js` | `theme3.css`, `black_text.css` if `{"settings":{"text":"black"}}`, `color_on_white.css` if `{"settings":{"text":"colorOnWhite"}}`, `color_on_black.css` if `{"settings":{"text":"colorOnBlack"}}` | `Blockly.Block`, `Blockly.BlockSvg.prototype.showContextMenu_`, `Blockly.BlockSvg.prototype.updateColour`, `Blockly.DropDownDiv.DIV_.style.backgroundColor`, `Blockly.DropDownDiv.getContentDiv`, `Blockly.Field`, `Blockly.FieldDropdown.prototype.init`, `Blockly.FieldDropdown.prototype.showEditor_`, `Blockly.FieldImage.prototype.setValue`, `Blockly.FieldLabel.prototype.init`, `Blockly.FieldVariableGetter.prototype.init`, `Blockly.FieldVerticalSeparator.prototype.init`, `Blockly.Toolbox.Category.prototype.createDom`, `Blockly.WidgetDiv.DIV.style.setProperty`, `Blockly.utils.createSvgElement`, `tab.redux.dispatch`, `tab.redux.state.scratchGui.theme.theme.set`, `tab.traps.getBlockly` | `motion-color` color `"#4C97FF"`<br>`looks-color` color `"#9966FF"`<br>`sounds-color` color `"#CF63CF"`<br>`events-color` color `"#FFBF00"`<br>`control-color` color `"#FFAB19"`<br>`sensing-color` color `"#5CB1D6"`<br>`operators-color` color `"#59C059"`<br>`data-color` color `"#FF8C1A"`<br>`data-lists-color` color `"#FF661A"`<br>`custom-color` color `"#FF6680"`<br>`Pen-color` color `"#0FBD8C"`<br>`sa-color` color `"#29BEB8"` if `{"addonEnabled":["debugger"]}`<br>`input-color` color `"#FFFFFF"`<br>`comment-color` color `"#FEF49C"`<br>`text` select `"white"` [`"white"`, `"black"`, `"colorOnWhite"`, `"colorOnBlack"`]<br>Presets `contrast`, `new-dark`, `dark`, `tweaks`, `original`, `black` | Off, live disable, editor only | Partial |
| custom-block-text | B · rw-blocks | Lets you customize the style of text on blocks, including adjusting the size, using bold text, or adding a shadow. | `userscript.js` | — | `document.createElement`, `document.documentElement.style.setProperty`, `document.head.appendChild`, `tab.traps.getBlockly`, `tab.traps.getWorkspace`, `tab.traps.vm` | `size` integer `100` (75–200)<br>`bold` boolean `false`<br>`shadow` boolean `false` | Off, live disable | Partial |
| editor-colored-context-menus | B · rw-blocks | Makes block right click context menus colorful. | `userscript.js` | `userscript.css` | `ScratchBlocks.Colours.text`, `ScratchBlocks.Gesture.prototype.handleRightClick`, `ScratchBlocks.WidgetDiv.DIV`, `ScratchBlocks.WidgetDiv.DIV.classList.remove`, `ScratchBlocks.WidgetDiv.hide`, `tab.traps.getBlockly` | — | Off, live disable, editor only | Partial |
| editor-stage-left | B · rw-gui, rw-app | Moves the stage to the left side of the editor, like in Scratch 2.0. | `fix-share-the-love.js` | `stageleft.css` | `Blockly.getMainWorkspace`, `ScratchBlocks.TOOLBOX_AT_LEFT`, `ScratchBlocks.VerticalFlyout.prototype.getClientRect`, `tab.traps.getBlockly`, `window.dispatchEvent` | — | Off, live disable | Partial |
| editor-buttons-reverse-order | C · rw-gui, rw-app | Moves the green flag and stop buttons to the right and the full screen button to the left, like in Scratch 2.0. | — | `userstyle.css` | `CSS controls_controls-container_`, `CSS green-flag_green-flag_`, `CSS stage-header_stage-menu-wrapper`, `CSS stage-header_stage-size-row`, `CSS stage-header_stage-size-toggle-group`, `CSS stop-all_stop-all_` | — | Off, live disable | Partial |
| variable-manager | B · rw-gui | Adds a tab next to "sounds" in the editor for easily updating variables and lists. | `userscript.js` | `style.css` | `Blockly.getMainWorkspace`, `document.body.contains`, `document.createElement`, `document.querySelector`, `tab.appendToSharedSpace`, `tab.displayNoneWhileDisabled`, `tab.recolorable`, `tab.redux.addEventListener`, `tab.redux.dispatch`, `tab.redux.initialize`, `tab.redux.state`, `tab.redux.state.scratchGui.editorTab.activeTabIndex`, `tab.scratchClass`, `tab.traps.vm`, `tab.waitForElement`, `vm.runtime._step`, `vm.runtime.getAllVarNamesOfType`, `vm.runtime.getEditingTarget`, `vm.runtime.getTargetForStage`, `vm.runtime.on`, `vm.setVariableValue`, `window.dispatchEvent`, `workspace.getVariable`, `workspace.renameVariableById` | — | Off, live disable, editor only | Missing |
| search-sprites | B · rw-gui | Adds a search box to the sprite pane to search for sprites by name. | `userscript.js` | `search-bar.css` | `document.createElement`, `document.querySelector`, `tab.displayNoneWhileDisabled`, `tab.waitForElement` | — | Off, live disable, editor only | Complete |
| sprite-properties | B · rw-gui | Hides the sprite properties panel by default, like in Scratch 2.0. Use the info button on the currently selected sprite or double-click a sprite to show the properties panel again. To re-hide it, use the collapse button in the properties panel or double-click a sprite. | `userscript.js` | `userstyle.css` | `document.addEventListener`, `document.body.addEventListener`, `document.body.classList.contains`, `document.body.classList.toggle`, `document.createElement`, `document.querySelector`, `tab.displayNoneWhileDisabled`, `tab.redux.addEventListener`, `tab.redux.initialize`, `tab.waitForElement` | `autoCollapse` boolean `false`<br>`hideByDefault` boolean `true` if `{"settings":{"autoCollapse":false}}`<br>`transitionDuration` select `"default"` [`"none"`, `"short"`, `"default"`, `"long"`] | Off, live disable, editor only | Missing |
| gamepad | B · rw-app | Interact with projects using a USB or Bluetooth controller/gamepad. | `userscript.js` | `style.css`, `gamepadlib.css` | `document.addEventListener`, `document.body.classList.add`, `document.body.classList.remove`, `document.body.classList.toggle`, `document.createElement`, `navigator.getGamepads`, `navigator.userAgent.includes`, `navigator.userAgent.match`, `renderer._xLeft`, `renderer._xRight`, `renderer._yBottom`, `renderer._yTop`, `renderer.canvas`, `settings.removeEventListener`, `tab.appendToSharedSpace`, `tab.createModal`, `tab.displayNoneWhileDisabled`, `tab.editorMode`, `tab.scratchClass`, `tab.traps.vm`, `tab.waitForElement`, `vm.editingTarget`, `vm.emitWorkspaceUpdate`, `vm.on`, `vm.postIOData`, `vm.renderer.addOverlay`, `vm.runtime._steppingInterval`, `vm.runtime.emitProjectChanged`, `vm.runtime.getTargetForStage`, `vm.runtime.on`, `vm.runtime.once`, `vm.runtime.renderer`, `vm.runtime.stageHeight`, `vm.runtime.stageWidth`, `vm.runtime.targets`, `window.ResizeObserver`, `window.addEventListener`, `window.console`, `window.removeEventListener` | `hide` boolean `false` | Off, live disable | Partial |
| editor-sounds | B · rw-blocks | Plays sound effects when you connect or delete blocks. | `userscript.js` | — | `Blockly.getMainWorkspace`, `ScratchBlocks.init_`, `ScratchBlocks.inject.loadSounds_`, `tab.traps.getBlockly`, `workspace.getAudioManager`, `workspace.options.pathToMedia` | — | Off, live disable, editor only | Missing |
| folders | B · rw-gui | Adds folders to the sprite pane, as well as costume and sound lists. To create a folder, right click any sprite and click "create folder". Click a folder to open or close it. Right click a sprite to see what folders you can move it to, or alternatively drag and drop it into an open folder. This feature works by adding "[folderName]//" at the beginning of the names for your sprites. | `userscript.js` | `style.css` | `document.addEventListener`, `document.createElement`, `document.head.appendChild`, `document.querySelector`, `document.removeEventListener`, `runtime.getTargetById`, `runtime.targets`, `tab.confirm`, `tab.createEditorContextMenu`, `tab.prompt`, `tab.redux.state.scratchGui.assetDrag.currentOffset`, `tab.scratchClassReady`, `tab.traps.getInternalKey`, `tab.traps.vm`, `tab.waitForElement`, `vm.constructor.prototype.reorderTarget`, `vm.duplicateSprite`, `vm.editingTarget`, `vm.editingTarget.sprite.costumes`, `vm.editingTarget.sprite.costumes.indexOf`, `vm.editingTarget.sprite.costumes.length`, `vm.editingTarget.sprite.sounds`, `vm.editingTarget.sprite.sounds.indexOf`, `vm.editingTarget.sprite.sounds.length`, `vm.emitTargetsUpdate`, `vm.emitWorkspaceUpdate`, `vm.installTargets`, `vm.renameCostume`, `vm.renameSound`, `vm.renameSprite`, `vm.reorderTarget`, `vm.runtime.getTargetById`, `vm.runtime.targets`, `vm.shareSoundToTarget` | — | On, reload to disable, editor only | Missing |
| block-switching | B · rw-blocks | Right click on a block to switch it to a related block. | `userscript.js` | — | `ScratchBlocks.Events.setGroup`, `ScratchBlocks.Msg.DELETE_BLOCK`, `ScratchBlocks.Xml.blockToDom`, `ScratchBlocks.Xml.domToBlock`, `document.createElement`, `tab.createBlockContextMenu`, `tab.traps.getBlockly`, `tab.traps.vm`, `vm.editingTarget` | `motion` boolean `true`<br>`looks` boolean `true`<br>`sound` boolean `true`<br>`event` boolean `true`<br>`control` boolean `true`<br>`operator` boolean `true`<br>`sensing` boolean `true`<br>`data` boolean `true`<br>`extension` boolean `true`<br>`sa` boolean `true` if `{"addonEnabled":["debugger"]}`<br>`customargs` boolean `true`<br>`customargsmode` select `"defOnly"` [`"defOnly"`, `"all"`] if `{"settings":{"customargs":true}}`<br>`noop` boolean `true` | On, live disable, editor only | Partial |
| load-extensions | A · web/addons | Auto-shows music, pen, and other extensions in the block category menu in the editor. | `userscript.js` | — | `tab.traps.vm`, `vm.editingTarget`, `vm.extensionManager.isExtensionLoaded`, `vm.extensionManager.loadExtensionIdSync`, `vm.runtime.once` | `music` boolean `true` (reload)<br>`pen` boolean `true` (reload)<br>`text2speech` boolean `false` (reload)<br>`translate` boolean `false` (reload) | Off, live disable, editor only | Complete |
| custom-zoom | B · rw-blocks | Choose custom settings for the minimum, maximum, speed, and start size of the zoom of scripts in the code area, and autohide the controls. | `userscript.js` | `style.css` | `Blockly.getMainWorkspace`, `document.addEventListener`, `document.createElement`, `document.querySelector`, `document.removeEventListener`, `tab.editorMode`, `tab.traps.getBlockly`, `tab.waitForElement`, `window.addEventListener`, `window.dispatchEvent` | `maxZoom` integer `300` (100–500)<br>`minZoom` integer `30` (1–100)<br>`startZoom` integer `68` (50–500)<br>`zoomSpeed` integer `100` (50–200)<br>`autohide` boolean `false` (reload)<br>`speed` select `"default"` [`"none"`, `"short"`, `"default"`, `"long"`] if `{"settings":{"autohide":true}}` | Off, reload to disable, editor only | Partial |
| copy-reporter | B · rw-blocks | Adds the option to copy values displayed by variable monitors (from the right click context menu) and block reporter balloons. | `userscript.js` | `style.css` | `ScratchBlocks.Colours.valueReportBackground`, `ScratchBlocks.Colours.valueReportBorder`, `ScratchBlocks.DropDownDiv.clearContent`, `ScratchBlocks.DropDownDiv.getContentDiv`, `ScratchBlocks.DropDownDiv.hideWithoutAnimation`, `ScratchBlocks.DropDownDiv.setColour`, `ScratchBlocks.DropDownDiv.showPositionedByBlock`, `ScratchBlocks.WorkspaceSvg.prototype.reportValue`, `document.createElement`, `navigator.clipboard.writeText`, `tab.createEditorContextMenu`, `tab.displayNoneWhileDisabled`, `tab.traps.getBlockly` | — | Off, live disable, editor only | Missing |
| initialise-sprite-position | A · web/addons | Change where newly created sprites are placed on the stage. | `userscript.js` | — | `tab.traps.vm`, `vm.constructor.prototype.addSprite`, `vm.runtime.getTargetForStage`, `vm.runtime.once` | `x` integer `0` (-240–240)<br>`y` integer `0` (-180–180)<br>`library` boolean `false`<br>`duplicate` select `"randomize"` [`"custom"`, `"keep"`, `"randomize"`] | Off, live disable, editor only | Complete |
| blocks2image | B · rw-blocks | Right click the code area to export blocks as SVG/PNG images. | `userscript.js` | — | `Blockly.Colours.text`, `Blockly.Colours.textFieldText`, `document.body.append`, `document.body.appendChild`, `document.body.removeChild`, `document.createElement`, `document.createElementNS`, `document.documentElement.style`, `document.documentElement.style.getPropertyValue`, `document.querySelector`, `document.querySelectorAll`, `tab.createBlockContextMenu`, `tab.traps.getBlockly`, `window.URL.createObjectURL`, `window.URL.revokeObjectURL` | — | Off, live disable, editor only | Missing |
| remove-curved-stage-border | C · rw-app | Removes the curved border around the stage, allowing you to see the corners. | — | `remove-borders.css` | `CSS stage_green-flag-overlay-wrapper`, `CSS stage_stage` | — | Off, live disable | Complete |
| transparent-orphans | C · rw-blocks | Adjust the transparency for blocks in the editor, with separate options for orphaned blocks (those without a hat block at the top) and blocks that are being dragged. | — | `userstyle.css` | `CSS blocklyBlockCanvas`, `CSS blocklyBlockDragSurface`, `CSS blocklyDraggable`, `CSS blocklyFlyout`, `CSS blocklySvg`, `CSS blocklyWorkspace`, `CSS blocklyWsDragSurface` | `block` integer `0` (0–100)<br>`orphan` integer `25` (0–100)<br>`dragged` integer `25` (0–100) | Off, live disable, editor only | Partial |
| paint-by-default | B · rw-gui | Changes the default action of "Choose a Sprite/Costume/Backdrop/Sound" buttons, which open the library by default. | `userscript.js` | — | `document.body.addEventListener`, `tab.redux.state.locales.messages`, `tab.redux.state.scratchGui.editorTab.activeTabIndex` | `sprite` select `"paint"` [`"library"`, `"paint"`, `"surprise"`, `"upload"`]<br>`costume` select `"paint"` [`"library"`, `"paint"`, `"surprise"`, `"upload"`]<br>`backdrop` select `"paint"` [`"library"`, `"paint"`, `"surprise"`, `"upload"`]<br>`sound` select `"library"` [`"library"`, `"record"`, `"surprise"`, `"upload"`] | Off, live disable, editor only | Partial |
| block-cherry-picking | B · rw-blocks | Adds the ability to drag a single block out of the middle of a script (instead of the entire stack attached below it) while holding the Ctrl key. | `userscript.js` | — | — | `invertDrag` boolean `false` | On, live disable, editor only | Partial |
| hide-new-variables | B · rw-blocks | Do not automatically show monitors for newly created variables or lists. | `userscript.js` | — | `ScratchBlocks.Variables.createVariable`, `tab.traps.getBlockly`, `workspace.getFlyout`, `workspace.isFlyout` | — | Off, live disable, editor only | Missing |
| editor-extra-keys | B · rw-blocks | Adds more keys to the "key () pressed?" and "when () key pressed" block dropdowns, such as enter, dot, comma, and more. These keys will work even for users who do not have this addon. | `userscript.js` | — | `Blockly.getMainWorkspace`, `ScratchBlocks.Blocks`, `tab.traps.getBlockly`, `workspace.getAllBlocks`, `workspace.getFlyout` | `experimentalKeys` boolean `false`<br>`shiftKeys` boolean `false`<br>`twKeys` boolean `false` | Off, live disable, editor only | Complete |
| hide-delete-button | C · rw-gui | Hides delete button (trash can icon) from sprites, costumes and sounds. They can still be deleted using the right click context menu. | — | `sprites.css` if `{"settings":{"sprites":true}}`, `costumes.css` if `{"settings":{"costumes":true}}`, `sounds.css` if `{"settings":{"sounds":true}}` | `CSS delete-button_delete-button_`, `CSS sprite-selector_sprite-wrapper_` | `sprites` boolean `true`<br>`costumes` boolean `true`<br>`sounds` boolean `true` | Off, live disable | Complete |
| no-script-bumping | B · rw-blocks | Allows scripts to be moved and modified without causing overlapping scripts to move around. | `userscript.js` | — | `ScratchBlocks.BlockSvg.prototype.bumpNeighbours_`, `tab.traps.getBlockly` | — | Off, live disable, editor only | Missing |
| disable-stage-drag-select | B · rw-app | Removes the ability to drag sprites around on the stage in the editor, except those explicitly set as draggable. Hold Shift while dragging a sprite to move it normally. | `userscript.js` | — | `document.addEventListener`, `runtime.getTargetById`, `tab.redux.state.scratchGui.vmStatus.running`, `tab.traps.vm`, `vm.getTargetIdForDrawableId`, `vm.stopDrag` | `drag_while_stopped` boolean `false` (reload) | Off, live disable, editor only | Missing |
| move-to-top-bottom | B · rw-gui | Adds options to the right click context menu for costumes and sounds to move them to the top or the bottom of the list. | `userscript.js` | — | `tab.createEditorContextMenu`, `tab.traps.vm.editingTarget`, `tab.traps.vm.emitTargetsUpdate`, `tab.traps.vm.runtime.emitProjectChanged` | — | On, live disable, editor only | Partial |
| move-to-top-layer | B · rw-gui | Shift+Click a sprite within the sprite pane to move it to the front (top layer) of the stage. | `userscript.js` | — | `document.body.addEventListener`, `tab.traps.vm`, `vm.runtime.getSpriteTargetByName` | — | Off, live disable, editor only | Complete |
| disable-paste-offset | B · rw-paint | Paste copied items at their original position instead of shifted slightly in the costume editor. | `userscript.js` | — | `self.enabledLate`, `tab.redux.addEventListener`, `tab.redux.dispatch`, `tab.redux.initialize` | — | Off, live disable, editor only | Complete |
| block-duplicate | B · rw-blocks | Quickly duplicate a script by dragging it while holding the Alt key. Hold Ctrl as well to only duplicate a single block instead of the entire stack attached below it. | `userscript.js` | — | `ScratchBlocks.Events.BlockCreate`, `ScratchBlocks.Events.disable`, `ScratchBlocks.Events.enable`, `ScratchBlocks.Events.fire`, `ScratchBlocks.Events.getGroup`, `ScratchBlocks.Events.isEnabled`, `ScratchBlocks.Events.setGroup`, `ScratchBlocks.Gesture.prototype.startDraggingBlock_`, `ScratchBlocks.Xml.blockToDom`, `ScratchBlocks.Xml.domToBlock`, `ScratchBlocks.scratchBlocksUtils.changeObscuredShadowIds`, `document.addEventListener`, `tab.traps.getBlockly` | — | On, live disable, editor only | Complete |
| rename-broadcasts | B · rw-blocks | Adds an option to rename broadcast messages in the broadcast blocks' dropdowns. | `userscript.js` | — | `Blockly.BROADCAST_MESSAGE_VARIABLE_TYPE`, `Blockly.Events.FIRE_QUEUE_`, `Blockly.Events.setGroup`, `Blockly.FieldVariable`, `Blockly.FieldVariable.dropdownCreate`, `Blockly.FieldVariable.prototype.onItemSelected`, `Blockly.Variables.trimName_`, `Blockly.getMainWorkspace`, `Blockly.prompt`, `tab.traps.getBlockly`, `tab.traps.vm`, `vm.runtime.getTargetForStage`, `vm.runtime.targets.map`, `workspace.deleteVariableById`, `workspace.getAllBlocks`, `workspace.getFlyout`, `workspace.getVariable`, `workspace.getVariableTypes`, `workspace.renameVariableById` | — | On, live disable, editor only | Partial |
| swap-local-global | B · rw-blocks | Adds more options when renaming an existing variable or list: allows changing between "For all sprites" and "For this sprite only" and whether variables are stored in the cloud. Also adds a new option when right clicking a variable/list to quickly change its scope. | `userscript.js` | `style.css` | `ScratchBlocks.Events.VarCreate`, `ScratchBlocks.Events.VarDelete`, `ScratchBlocks.Events.fireNow_`, `ScratchBlocks.Events.setGroup`, `ScratchBlocks.ScratchMsgs.translate`, `ScratchBlocks.Variables.renameVariable`, `document.createElement`, `document.querySelector`, `tab.createBlockContextMenu`, `tab.displayNoneWhileDisabled`, `tab.scratchClass`, `tab.scratchMessage`, `tab.traps.getBlockly`, `tab.traps.getInternalKey`, `tab.traps.vm`, `vm.editingTarget`, `vm.editingTarget.isStage`, `vm.editingTarget.lookupVariableById`, `vm.runtime._monitorState.get`, `vm.runtime.canAddCloudVariable`, `vm.runtime.getTargetForStage`, `vm.runtime.monitorBlocks`, `vm.runtime.monitorBlocks.changeBlock`, `vm.runtime.requestAddMonitor`, `vm.runtime.targets`, `vm.runtime.targets.filter`, `workspace.createVariable`, `workspace.getAllBlocks`, `workspace.getVariableById`, `workspace.undoStack_`, `workspace.variableMap_.deleteVariable` | — | Off, live disable, editor only | Missing |
| editor-comment-previews | B · rw-blocks | Allows you to preview the contents of comments by hovering over collapsed comments and blocks. You can use this to view comments that are off-screen, identify a loop block from the bottom by its preview, fit many long comments in a small space, and more. | `userscript.js` | `userstyle.css` | `document.addEventListener`, `document.body.appendChild`, `document.createElement`, `tab.displayNoneWhileDisabled`, `tab.traps.vm`, `vm.editingTarget.blocks._blocks`, `vm.editingTarget.blocks.getBlock`, `vm.editingTarget.comments`, `vm.runtime.flyoutBlocks.getBlock` | `hover-view` boolean `true`<br>`hover-view-block` boolean `true`<br>`hover-view-procedure` boolean `true`<br>`delay` select `"short"` [`"none"`, `"short"`, `"long"`]<br>`follow-mouse` boolean `true`<br>`reduce-transparency` boolean `false`<br>`reduce-animation` boolean `false` | On, live disable, editor only | Partial |
| columns | B · rw-blocks, rw-app | Splits the block category menu into two columns and moves it to the top of the block palette, like in Scratch 2.0. | `userscript.js` | `style.css` | `Blockly.TOOLBOX_AT_RIGHT`, `Blockly.Toolbox.Category`, `Blockly.Toolbox.CategoryMenu.prototype.createDom`, `Blockly.Toolbox.CategoryMenu.prototype.dispose`, `Blockly.Toolbox.CategoryMenu.prototype.populate`, `Blockly.Toolbox.prototype.position`, `Blockly.VerticalFlyout.prototype.getWidth`, `Blockly.VerticalFlyout.prototype.position`, `Blockly.getMainWorkspace`, `Blockly.utils.setCssTransform`, `document.body.classList.add`, `document.body.classList.remove`, `document.createElement`, `tab.displayNoneWhileDisabled`, `tab.redux.state.scratchGui.mode.isPlayerOnly`, `tab.scratchMessage`, `tab.traps.getBlockly`, `tab.waitForElement`, `workspace.getToolbox`, `workspace.options.languageTree` | — | Off, live disable, editor only | Missing |
| number-pad | B · rw-blocks | Show Scratch's virtual number pad when editing number fields in blocks on all devices, instead of only touchscreen devices. | `userscript.js` | — | `ScratchBlocks.FieldNumber.prototype.showEditor_`, `tab.traps.getBlockly` | — | Off, live disable, editor only | Complete |
| editor-number-arrow-keys | B · rw-blocks | Use the up and down arrow keys to increase or decrease number values in numeric input fields such as those in blocks or the sprite properties area. | `userscript.js` | — | `document.body.addEventListener`, `document.timeline.currentTime` | `regular` select `"one"` [`"none"`, `"hundredth"`, `"tenth"`, `"one"`, `"ten"`] if `{"settings":{"useCustom":false}}`<br>`regularCustom` untranslated `"1"` (–8) if `{"settings":{"useCustom":true}}`<br>`shift` select `"ten"` [`"none"`, `"hundredth"`, `"tenth"`, `"one"`, `"ten"`] if `{"settings":{"useCustom":false}}`<br>`shiftCustom` untranslated `"10"` (–8) if `{"settings":{"useCustom":true}}`<br>`alt` select `"tenth"` [`"none"`, `"hundredth"`, `"tenth"`, `"one"`, `"ten"`] if `{"settings":{"useCustom":false}}`<br>`altCustom` untranslated `"0.1"` (–8) if `{"settings":{"useCustom":true}}`<br>`useCustom` boolean `false` | Off, live disable, editor only | Partial |
| expanded-backpack | B · rw-gui | Arranges the contents of the editor backpack into an expandable two-way grid, similar to the costume library and increases the size of certain thumbnails. | `userscript.js` | `backpack.css` | `window.dispatchEvent` | `rows` integer `2` (1–4)<br>`upscale` boolean `true` | Off, live disable | Partial |
| script-snap | B · rw-blocks | Drag a script to automatically align its position to the code area dots. | `userscript.js` | — | `Blockly.getMainWorkspace`, `Blockly.init_`, `tab.traps.getBlockly`, `workspace.grid_.snapToGrid_`, `workspace.grid_.spacing_`, `workspace.grid_.update`, `workspace.scale` | `grid` integer `40` (1–)<br>Presets `whole-block`, `half-block`, `default` | Off, live disable, editor only | Complete |
| fullscreen | B · rw-app | Fixes some undesired effects in the project player's full screen mode, opens it in your browser's full screen mode, and hides the green flag toolbar. | `userscript.js` | `hideOverflow.css`, `removeBorder.css`, `resizeWindow.css` if `{"settings":{"toolbar":"show"}}`, `resizeWindow_noToolbar.css` if `{"settings":{"toolbar":["hide","hover"]}}`, `hideToolbar.css` if `{"settings":{"toolbar":["hide","hover"]}}` | `document.addEventListener`, `document.body.addEventListener`, `document.createElement`, `document.documentElement.requestFullscreen`, `document.documentElement.style.setProperty`, `document.exitFullscreen`, `document.fullscreenElement`, `renderer.resize`, `tab.redux.addEventListener`, `tab.redux.dispatch`, `tab.redux.initialize`, `tab.redux.state.scratchGui.mode.isFullScreen`, `tab.traps.vm`, `tab.traps.vm.runtime.renderer`, `tab.waitForElement`, `vm.on`, `vm.runtime.stageHeight`, `vm.runtime.stageWidth`, `window.addEventListener` | `browserFullscreen` boolean `true`<br>`toolbar` select `"show"` [`"show"`, `"hover"`, `"hide"`] | Off, live disable | Partial |
| hide-stage | B · rw-app | Adds a button next to the "small stage" and "large stage" buttons that hides the stage and the sprite pane, making the code area much larger. | `userscript.js` | `style.css` | `document.body.classList.add`, `document.body.classList.remove`, `document.createElement`, `document.querySelector`, `tab.recolorable`, `tab.redux.state`, `tab.redux.state.scratchGui.stageSize.stageSize`, `tab.scratchClass`, `tab.waitForElement`, `window.dispatchEvent` | — | Off, live disable, editor only | Partial |
| tw-straighten-comments | B · rw-blocks | Forces block comments to always be connected to their source block by a horizontal straight line, not at an angle. | `userscript.js` | — | `Blockly.BubbleDragger.prototype.endBubbleDrag`, `Blockly.ScratchBubble.TOP_BAR_HEIGHT`, `tab.traps.getBlockly` | — | Off, live disable, editor only | Complete |
| tw-remove-backpack | B · rw-gui, rw-app | Removes the backpack feature from the editor. | `remove-backpack.js` | `remove-backpack.css` | `window.dispatchEvent` | — | Off, live disable | Complete |
| tw-remove-feedback | C · rw-gui | Removes the feedback button from the menu bar. | — | `remove-feedback.css` | `CSS menu-bar_feedback-link_` | — | Off, live disable | Complete |
| tw-disable-vibration | A · web/addons | Prevents the vibration and gamepad extensions from causing vibrations. | `userscript.js` | — | `navigator.vibrate` | — | Off, reload to disable | Complete |
| tw-disable-cloud-variables | B · rw-app | Disable cloud variables by default. You can still re-enable them using the Edit > Enable cloud variables menu. | `userscript.js` | — | `tab.redux.dispatch` | — | Off, reload to disable, Web only | Partial |
| tw-disable-compiler | A · web/addons | Turns off the compiler by default in the script editor. It can still be manually enabled through the "Advanced" menu bar button. | `userscript.js` | — | `tab.traps.vm.setCompilerOptions` | — | Off, reload to disable, editor only | Complete |
| editor-stepping | B · rw-blocks | Adds a colored highlight to the blocks that are currently being executed in a project. | `userscript.js` | — | `Blockly.getMainWorkspace`, `document.body.appendChild`, `document.createElementNS`, `tab.traps.vm`, `vm.runtime._step`, `vm.runtime.threads.filter`, `workspace.getBlockById` | `highlight-color` color `"#0000ff"` | Off, live disable, requires interpreter, editor only | Partial |

## Build and wire the ports

The settings catalog lives in `web/addons/manifests.json`. Rust and JavaScript
both read it. It comes from the generated per-addon manifest objects in the
order of `generated/addon-manifests.js`. Browser support checks from the
generated module tails live in the Rust and JS readers. The settings page uses
the upstream settings translations and icons. The runtime scripts under
`web/addons/upstream` come from the same revision.

### Host and app shell

- In `web/main.js`, call `installAddons(vm, window.rustwarpHost)` from
  `web/addons/index.js` after creating the VM, before loading the first project.
  The bridge branch already calls the export when present. Call
  `host.addons.setEditorMode(is_editor: boolean)` at editor/player transitions.
  The returned controller contains `state(): string` and
  `invoke(method: string, argsJson: string): unknown`. Rust reads these
  through `window.rustwarpHost.addons`. A host that supplies cloud providers
  must expose `host.setCloudEnabled(false)` for the Disable Cloud Variables
  addon to turn off network updates.
- In `RustWarpApp::ui` after `pump_events`, keep
  `addons.before_frame(ctx, &mut state, rt)`. In the settings route, hide the
  stage with `rt.set_stage_rect(None)`, draw
  `addons.show_settings(ui: &mut egui::Ui, theme: &rw_theme::Theme, locale: &str)`
  in the full-area central UI, then return before laying out the editor.
  `addons.is_settings_page() -> bool` recognizes `/addons.html` on wasm.
  The Addons button opens `addons.html` in a separate browser tab. Customize
  in Addon Settings opens `addons.html#editor-theme3` with the block-color
  addon selected in search. On native, both actions open the same settings
  page in the editor window and Escape returns to the editor.
  Keep the egui SVG image loaders installed for this route.
- In the app's stage/target column layout, use
  `addons.active().stage_on_left() -> bool`. Use
  `addons.stage_hidden() -> bool` to omit both stage and sprite pane and send
  `None` to the runtime. Call `addons.set_stage_hidden(hidden: bool)` from
  the extra size button when `addons.active().enabled("hide-stage")`.
  Preserve ordinary resize and fullscreen behavior. Apply
  `addons.active().stage_radius(original: f32) -> f32` to the stage canvas
  clip and click-to-start cover, including the host canvas border radius.
- In the stage drag handler, before starting a sprite press or selecting the
  dragged target, test `addons.active().allow_dragging_sprite(draggable: bool,
  running: bool, shift: bool) -> bool`. For external files call
  `addons.active().file_drop(name: &str, mime: &str) -> Option<FileDrop>`
  and dispatch to the destination pane's existing upload or text import
  action. These functions supply policy and file classification.

### Stage header, menu bar and asset lists

- In `rw_gui::stage_header::show`, handle a modified green flag
  click/context click with `addons.green_flag_click(modifiers: egui::Modifiers)
  -> bool` before sending Green Flag or opening its menu. Skip the standard
  action when this returns true.
- In the stage control row call `addons.show_pause_button(ui, theme)`
  after the green flag, then `addons.show_stage_indicators(ui, theme, state,
  mode: stage::ProjectMode)` after Stop. Use
  `addons.active().reverse_stage_controls() -> bool` to reverse the controls
  row and the separate stage-size group. Call `addons.show_stage_tools(ui,
  theme)` next to the fullscreen buttons. Call
  `addons.show_stage_dialogs(ctx) -> Option<blocks::Location>` after laying
  out the editor and route its location to the block navigator.
- When painting overlays above the stage, call `addons.paint_gamepad_cursor(ui:
  &egui::Ui, stage: egui::Rect, width: f32, height: f32)` with the VM stage
  dimensions. Gamepad input and the virtual cursor are updated by the host.
- In `rw_gui::menu_bar::show`, call
  `addons.active().menu_labels(viewport_width: f32) -> theme::MenuLabels`
  to pick which parts of the menu triggers to paint. Use
  `addons.block_count() -> Option<u32>` to render the count in the main menu.
  Call `addons.show_feedback() -> bool` for the editor feedback link and
  `addons.show_backpack() -> bool` for the backpack row in the app shell.
- In the sprite, costume and sound tile renderers, call
  `addons.active().show_asset_delete(kind: theme::AssetKind) -> bool` before
  painting the tile delete button. The context menu delete action stays
  available. In the costume and sound context menus, after Export, use
  `addons.asset_move_options(index: usize, total: usize) -> [bool; 2]` to
  offer Move to top and Move to bottom. Execute with
  `addons.move_asset(target: &str, index: usize, sound: bool, end: bool) -> bool`.
  In the Add action menu call `addons.active().default_add_asset(kind: &str)
  -> stage::AddAsset` for `sprite`, `costume`, `backdrop` or `sound` and
  dispatch the returned action when the main button is clicked.
- Before painting the sprite, costume or sound grid, call
  `settings.asset_rows(names) -> Vec<folders::AssetRow<'_>>` to group the
  existing list and keep the original indices for selections and moves.
  On rename or drop into/out of a folder, apply
  `folders::rename_into_folder(name: &str, folder: Option<&str>) -> Option<String>`
  via the VM's regular rename event. Folder previews, folder context menus,
  creation in the current folder and grouped reordering still need editor
  behavior.

### Blocks

- In `rw_app`'s tab strip beside Sounds, get `(settings, tools)` from
  `addons.blocks() -> (&SettingsStore, &mut blocks::BlockAddons)`. Call
  `tools.show_find(ui, settings, items: &[blocks::FindItem])
  -> Option<blocks::Location>`. Build items from the block index and
  each sprite's costume and sound lists. Route returned locations through the
  existing target/tab change, then scroll/highlight the destination once its
  model becomes available. Call `tools.find_history(ctx, settings)` in the
  workspace shortcut handler. Record additional navigation with
  `tools.visit(location)`.
- In the code canvas pointer handler, before executing a clicked block, call
  `settings.jump_to_definition(trigger: bool, procedure: Option<&str>,
  definitions: &[blocks::Procedure<'_>]) -> Option<&str>` where `trigger` is
  Shift or middle button and `procedure` comes from the enclosing procedure
  call. Scroll to the matching definition and consume the click when found.
  Otherwise feed Shift/middle-click on the canvas to
  `tools.open_insert(settings, screen_position: egui::Pos2)`. After painting
  the workspace call `tools.show_insert(ctx, settings, canvas: egui::Rect,
  choices: &[blocks::BlockChoice]) -> Option<blocks::InsertBlock>`. Pass the
  flyout's constructible blocks. Insert at the output screen position through
  the same event/undo path as a flyout insertion.
- At the workspace, block and broadcast dropdown menu construction call
  `settings.block_menu(menu: blocks::Menu) -> Vec<blocks::BlockAction>` and
  render the available actions with `action.label()`. A Paste action uses
  the editor clipboard at the context click. The keyboard paste path uses
  `settings.paste_at_cursor() -> bool`. Copy All copies the stack downstream,
  Copy Block selects one block with its inputs and Cut Block heals the
  original stack after copying. Clean Up Blocks + and Make Space use
  `blocks::clean_up(scripts: &[blocks::ScriptBounds<'_>], make_space_for:
  Option<&str>, keep_orphans: bool) -> blocks::CleanUp<'_>`. Confirm deletion
  of returned orphan reporters and use `blocks::unused_locals` on workspace
  variable/list references. Commit layout, deletions and comment repositioning
  through the editor's undo group. Copy Reporter and Save as image still need
  the editor's serialization and image export actions.
- In the block menu before Developer Tools entries, insert
  `settings.block_switches(opcode: &str, procedure: Option<&str>)`.
  `switches::BlockSwitch` describes opcode, input/shadow renames, disconnections,
  field/mutation changes and new shadows. Apply them as one edit, preserve the
  parent connection and leave detached non-shadow inputs on the canvas. For
  custom arguments also call
  `settings.argument_switches(current: &str, arguments: impl IntoIterator<Item = &str>)`
  with arguments of the same shape and scope selected by `customargsmode`.
- In the broadcast dropdown's rename dialog, call
  `addons.rename_broadcast(id: &str, name: &str) -> Option<u64>`. The VM
  updates or merges message references and emits a workspace refresh. Keep
  the token in a single editor undo entry and invoke
  `addons.set_broadcast_redo(token: u64, redo: bool) -> bool` for that entry.
  Clear those entries when a new project loads.
- In the drag initializer call `settings.block_drag(gesture: blocks::DragGesture)
  -> blocks::DragBehavior`. Clone before detaching when requested. For a
  single block drag, heal the original stack and leave following blocks behind.
  Finish top-level drag with `settings.snap_script(position: egui::Pos2) -> egui::Pos2`
  and render grid spacing with `settings.script_grid() -> Option<f32>`.
- In the procedure input modal, call `settings.update_procedure_order(inputs:
  &mut Vec<T>, from: usize, to: usize) -> bool` on drag release for complete
  argument records, including their IDs. In field dropdowns call
  `settings.filter_dropdown(query, choices)` with label/value pairs and keep
  static entries such as create, rename and delete in their usual positions.
  In the color field popup add `blocks::hex_color_input(ui, settings, color)
  -> Option<egui::Color32>` below the HSB controls and commit through the
  regular field change event.
- In the block painter use `settings.block_colors(category: &str,
  extension_color: Option<egui::Color32>) -> Option<theme::BlockColors>`
  and `settings.field_colors() -> Option<theme::FieldColors>` for the addon
  palette. Use category foreground and border for toolbox bubbles and draw
  `settings.palette_icon(category: &str) -> Option<egui::ImageSource<'static>>`
  over the existing bubble. Apply `settings.block_opacity(appearance:
  theme::StackAppearance) -> f32` to a whole root stack, including inputs,
  labels and shadows, after determining whether it is under a hat, in the
  palette or being dragged. Query `settings.shape_scale()` when constructing
  paths and `settings.zebra_color(color, same_color_depth)` at connected
  block levels.
- In the workspace zoom controller apply `settings.custom_zoom() -> Option<blocks::Zoom>`
  when creating or resizing the workspace. During hover on a collapsed block
  comment or procedure use `settings.comment_delay(is_procedure: bool) -> Option<f32>`,
  then draw `blocks::paint_comment_preview(ui, anchor, text, opaque)`. The
  caller tracks the hover timer and chooses a pointer or block anchor.

### Costume and sound editors

- Next to costume zoom, get `(settings, tools)` from
  `addons.paint() -> (&SettingsStore, &mut paint::PaintAddons)` and call
  `tools.show_onion_controls(ui, settings, theme)`. Before painting the
  costume, call `tools.onion_layers(settings, index: usize, total: usize)
  -> Vec<paint::OnionLayer>`. Reuse the costume source and center transforms
  for these layers without adding them to the editable scene or exported
  costume. Render each layer's `behind` flag and opacity. For a tinted
  raster call `paint::tint_onion_rgba(pixels: &mut [u8], color: egui::Color32)`
  on a copy of the source texture. This works for SVG after rasterization.
- On Ctrl/Command drag of a vector side-center scale handle, call
  `settings.paint_shear(bounds: egui::Rect, handle: egui::Pos2,
  delta: egui::Vec2, centered: bool) -> Option<(egui::Pos2, egui::Vec2)>`
  with Alt selecting the center pivot. Apply
  `paint::shear_point(point, pivot, shear)` to the pre-gesture geometry
  on each drag frame and commit one transform on release.
- At costume tool initialization read `settings.paint_defaults()` for fill,
  stroke and width. Honor `persist_last_colors` on canvas changes. Pass
  normal bitmap paste displacement through `settings.paste_offset(offset)`.
  After a single bitmap is copied to the editor clipboard, call
  `addons.copy_bitmap(png: &[u8]) -> bool` inside the browser key gesture.
  During a user-activated eyedropper gesture, call
  `addons.pick_stage_color(stage: egui::Rect, pointer: egui::Pos2)
  -> Option<egui::Color32>` on a stage click and apply the returned color
  through the same tool state as a costume sample.
- The sound editor uses the same asset list hooks for delete visibility and
  moving assets. No sound waveform hook is needed by the moves.

## Port status

| Status | Count |
| --- | ---: |
| Complete | 21 |
| Partial | 41 |
| Missing | 19 |

Complete means the editor or host invokes the port and implements the
addon’s primary behavior. It does not certify pixel parity. Partial means
the addon has an active integration with gaps in behavior, layout, or a
supported environment. Missing means enabling the addon in settings has
no editor effect in this branch. The settings catalog supports all 81 entries.

The debugger records log, warn, error, and breakpoint messages. It supports
pause, single step, and navigation to a recorded block. Its threads, timing,
and performance views are pending. The insert popup currently inserts by
keyboard or click. Dragging choices out of the popup and the upstream block
preview rendering are pending. Find can index the active workspace and each
target’s assets. Folders have a grouping helper, with editor operations
still pending. A host that supplies cloud providers must expose
`setCloudEnabled` so the Disable Cloud Variables addon can disable network
updates.

## Local Backpack

The Backpack sits below the editor tabs. Expand it to drag a workspace stack,
costume, sound, or sprite into the list. Dropping copies the source. The
list shows the newest items first, with 20 items initially. The context menu
deletes items and renames scripts, costumes, and sounds. Drag scripts out to
the workspace. Drop costumes and sounds onto an asset list, sprite, or the
stage selector. Drop a sprite into the sprite pane.

RustWarp uses the same origin-local IndexedDB database and record layout as
TurboWarp’s local Backpack. The database is `TW_Backpack` version 1. The
`backpack` store uses an auto-incremented numeric `id` and holds `type`,
`mime`, `name`, `bodyData`, `bodyMD5`, and `thumbnailData`. The body and thumbnail
are ArrayBuffers. The body is TurboWarp standalone block JSON, a sprite3
archive, or the original exported asset. Browser origins have separate
databases. The native editor uses the NullRuntime and draws an empty Backpack.

The Remove Backpack addon hides the strip without changing its contents.
Multiple rows in backpack switches the strip to a wrapped grid, with live
row-count and thumbnail-size settings. Script thumbnails use the Rust block
outlines and labels. The current SVG export omits inline block icons and
special-field graphics.
