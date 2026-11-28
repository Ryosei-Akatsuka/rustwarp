// Drag timing, offsets and drop behavior follow TurboWarp scratch-gui's stage
// container (Copyright Scratch Foundation and TurboWarp contributors, GPL-3.0).
import {connectMonitors} from './monitors.js';
import {animateDrop} from './dom-drop.js';

const DRAG_THRESHOLD = 3;
const DRAG_DELAY = 400;

export function connectStage(vm, editorCanvas, emit, reportError) {
    const renderer = vm.renderer;
    const stage = document.getElementById('stage');
    const overlays = document.getElementById('stage-overlays');
    const dragPreview = document.getElementById('drag-preview');
    const question = document.getElementById('question');
    const answer = document.getElementById('answer');
    const monitors = connectMonitors(vm, document.getElementById('monitors'), reportError);
    overlays.prepend(renderer.overlayContainer);

    let rect;
    let monitorRecords = [];
    let editorDragStyle = true;
    let press;
    let drag;
    let eyedropper = false;
    let paintEyedropper = false;
    const pressedKeys = new Map();

    function coordinates(event) {
        if (!rect) return null;
        const [left, top, width, height] = rect;
        return {x: event.clientX - left, y: event.clientY - top, canvasWidth: width, canvasHeight: height};
    }

    function inside(point) {
        return point && point.x >= 0 && point.y >= 0 &&
            point.x < point.canvasWidth && point.y < point.canvasHeight;
    }

    function scratchPosition({x, y, canvasWidth, canvasHeight}) {
        const [width, height] = renderer.getNativeSize();
        return [width * (x / canvasWidth - 0.5), height * (0.5 - y / canvasHeight)];
    }

    function targetAt(point) {
        const drawable = renderer.pick(point.x, point.y);
        if (drawable !== -1) return vm.runtime.getTargetById(vm.getTargetIdForDrawableId(drawable));
    }

    function positionPreview(point) {
        dragPreview.style.transform = `translate(${rect[0] + point.x}px, ${rect[1] + point.y}px)`;
    }

    function beginDrag(point) {
        if (drag || !press) return;
        const target = targetAt(point);
        if (!target || (!editorDragStyle && !target.draggable)) return;

        const preview = editorDragStyle ? renderer.extractDrawableScreenSpace(target.drawableID) : null;
        const [x, y] = scratchPosition(point);
        target.goToFront();
        vm.startDrag(target.id);
        drag = {target, dx: target.x - x, dy: target.y - y, preview: Boolean(preview)};

        if (preview) {
            const {imageData, x: left, y: top, width, height} = preview;
            dragPreview.width = imageData.width;
            dragPreview.height = imageData.height;
            Object.assign(dragPreview.style, {
                left: `${left - point.x}px`,
                top: `${top - point.y}px`,
                width: `${width}px`,
                height: `${height}px`,
            });
            dragPreview.getContext('2d').putImageData(imageData, 0, 0);
            positionPreview(point);
            dragPreview.hidden = false;
            vm.postSpriteInfo({visible: false});
            renderer.draw();
        }
    }

    function placeDraggedSprite(point, properties = {}) {
        const [x, y] = scratchPosition(point);
        vm.postSpriteInfo({...properties, x: x + drag.dx, y: y + drag.dy, force: true});
    }

    function finishPress(point, canceled = false) {
        if (!press) return;
        clearTimeout(press.timer);
        const wasDragged = Boolean(drag);
        if (drag) {
            if (vm.runtime.getTargetById(drag.target.id)) {
                if (drag.preview) {
                    if (!canceled && inside(point)) placeDraggedSprite(point, {visible: true});
                    else vm.postSpriteInfo({visible: true});
                }
                vm.stopDrag(drag.target.id);
            } else {
                // The VM retains the drag target reference when a project is
                // replaced or the sprite is deleted before pointer-up.
                vm._dragTarget = null;
            }
            dragPreview.hidden = true;
            dragPreview.width = dragPreview.height = 0;
            drag = null;
            renderer.draw();
        }
        vm.postIOData('mouse', {
            ...point,
            isDown: false,
            button: press.button,
            wasDragged: wasDragged || canceled,
        });
        press = null;
    }

    function sampleColor(x, y, selected = false) {
        const point = coordinates({clientX: x, clientY: y});
        if (!inside(point)) return;
        const {data, width, height, color} = renderer.extractColor(point.x, point.y, 20);
        emit('stageColorSampled', {
            x, y, width, height, rgba: color ? [color.r, color.g, color.b, color.a] : [0, 0, 0, 0],
            pixels: Array.from(data), selected,
        });
    }

    function setEyedropper(enabled) {
        eyedropper = enabled;
        if (enabled) finishPress(press?.point, true);
        editorCanvas.classList.toggle('stage-eyedropper', enabled);
        if (!enabled) emit('stageEyedropperEnded');
    }

    function setPaintEyedropper(enabled) {
        paintEyedropper = Boolean(enabled);
        if (paintEyedropper) finishPress(press?.point, true);
    }

    document.addEventListener('pointerdown', event => {
        const point = coordinates(event);
        if (eyedropper) {
            if (inside(point) && event.button === 0) {
                sampleColor(event.clientX, event.clientY, true);
                event.preventDefault();
                event.stopPropagation();
            }
            setEyedropper(false);
            return;
        }
        if (paintEyedropper && inside(point)) return;
        if (press || event.target !== editorCanvas || !inside(point)) return;
        press = {point, id: event.pointerId, button: event.button};
        if (event.button === 0) {
            press.timer = setTimeout(() => beginDrag(point), DRAG_DELAY);
        }
        vm.postIOData('mouse', {...point, isDown: true, button: event.button});
    }, true);

    document.addEventListener('pointermove', event => {
        const point = coordinates(event);
        if (eyedropper) {
            sampleColor(event.clientX, event.clientY);
            return;
        }
        if (!point || (press ? event.pointerId !== press.id : !inside(point))) return;
        if (press?.button === 0 && !drag &&
                Math.hypot(point.x - press.point.x, point.y - press.point.y) > DRAG_THRESHOLD) {
            clearTimeout(press.timer);
            beginDrag(press.point);
        }
        if (drag?.preview) positionPreview(point);
        else if (drag) placeDraggedSprite(point);
        vm.postIOData('mouse', point);
    }, true);

    document.addEventListener('pointerup', event => {
        if (press?.id === event.pointerId) finishPress(coordinates(event));
    }, true);
    document.addEventListener('pointercancel', event => {
        if (press?.id === event.pointerId) finishPress(coordinates(event), true);
    }, true);
    document.addEventListener('dblclick', event => {
        if (!editorDragStyle || event.target !== editorCanvas) return;
        const point = coordinates(event);
        const target = inside(point) && targetAt(point);
        if (target) vm.setEditingTarget(target.id);
    }, true);
    document.addEventListener('wheel', event => {
        if (event.target === editorCanvas && inside(coordinates(event))) {
            vm.postIOData('mouseWheel', {deltaX: event.deltaX, deltaY: event.deltaY});
        }
    }, {capture: true, passive: true});
    document.addEventListener('contextmenu', event => {
        if (inside(coordinates(event)) && vm.runtime.ioDevices.mouse.usesRightClickDown) {
            event.preventDefault();
        }
    }, true);

    document.addEventListener('keydown', event => {
        if (eyedropper && event.key === 'Escape') {
            setEyedropper(false);
            return;
        }
        if (!rect || event.isComposing ||
            ![document, document.body, editorCanvas].includes(event.target)) return;
        const {keyCode} = event;
        const key = !event.key || event.key === 'Dead' ? keyCode : event.key;
        pressedKeys.set(event.code || keyCode, {key, keyCode});
        vm.postIOData('keyboard', {key, keyCode, isDown: true});
        if ([8, 32, 37, 38, 39, 40, 191, 222].includes(keyCode)) event.preventDefault();
        const deletionKey = {8: 'backspace', 46: 'delete'}[keyCode];
        if (deletionKey && (!editorDragStyle || vm.runtime.ioDevices.keyboard.hasUsedKey(deletionKey))) {
            event.stopPropagation();
        }
    }, true);

    document.addEventListener('keyup', event => {
        const id = event.code || event.keyCode;
        const key = pressedKeys.get(id);
        if (key) vm.postIOData('keyboard', {...key, isDown: false});
        pressedKeys.delete(id);
    }, true);

    window.addEventListener('blur', () => {
        finishPress(press?.point, true);
        for (const key of pressedKeys.values()) vm.postIOData('keyboard', {...key, isDown: false});
        pressedKeys.clear();
    });

    vm.runtime.on('QUESTION', text => {
        question.hidden = text === null;
        if (text !== null) {
            question.querySelector('label').textContent = text;
            answer.value = '';
            if (rect) answer.focus();
        }
    });
    question.addEventListener('submit', event => {
        event.preventDefault();
        question.hidden = true;
        vm.runtime.emit('ANSWER', answer.value);
    });

    // drag-drop addon: text file drop into ask-and-wait #answer input.
    answer.addEventListener('dragover', event => {
        if (!window.rustwarpHost?.addons?.isEnabled?.('drag-drop')) return;
        if (!event.dataTransfer?.types?.includes('Files')) return;
        event.preventDefault();
        event.stopPropagation();
        event.dataTransfer.dropEffect = 'copy';
        animateDrop([answer], true);
    });
    answer.addEventListener('dragleave', () => {
        animateDrop([answer], false);
    });
    answer.addEventListener('drop', async event => {
        if (!window.rustwarpHost?.addons?.isEnabled?.('drag-drop')) return;
        if (!event.dataTransfer?.files?.length) return;
        event.preventDefault();
        event.stopPropagation();
        animateDrop([answer], false);
        try {
            const parts = [];
            for (const file of Array.from(event.dataTransfer.files)) {
                const rawText = await file.text();
                parts.push(rawText.replace(/[\r\n]+$/, '').replace(/\r?\n|\r/g, ' '));
            }
            const inserted = parts.join(' ');
            const start = answer.selectionStart ?? answer.value.length;
            const end = answer.selectionEnd ?? answer.value.length;
            answer.value = answer.value.slice(0, start) + inserted + answer.value.slice(end);
            answer.selectionStart = start;
            answer.selectionEnd = start + inserted.length;
            answer.dispatchEvent(new Event('input', {bubbles: true}));
        } catch (error) {
            reportError(error, 'Drop answer text');
        }
    });

    let lastDpr = window.devicePixelRatio || 1;
    const syncDpr = () => {
        const dpr = window.devicePixelRatio || 1;
        if (dpr === lastDpr) return;
        lastDpr = dpr;
        if (rect) {
            renderer.resize(rect[2], rect[3]);
            renderer.draw();
        }
    };
    window.addEventListener('resize', syncDpr);

    function resizeMonitors() {
        if (!rect) return;
        const [width, height] = renderer.getNativeSize();
        monitors.style.setProperty('--monitor-width', `${width}px`);
        monitors.style.setProperty('--monitor-height', `${height}px`);
        monitors.style.transform = `scale(${rect[2] / width}, ${rect[3] / height})`;
    }

    return {
        resizeMonitors,
        setEyedropper,
        setPaintEyedropper,
        sampleColor,
        updateMonitors(records) {
            monitorRecords = records;
            if (rect) monitors.update(records);
        },
        finishPress: () => finishPress(press?.point, true),
        setEditorDragStyle: value => {
            editorDragStyle = value;
            monitors.setDraggable(value);
        },
        setRect(next) {
            if (next && (next[2] <= 0 || next[3] <= 0)) next = null;
            const dpr = window.devicePixelRatio || 1;
            const dprChanged = dpr !== lastDpr;
            lastDpr = dpr;
            if (!dprChanged && (next ? next.every((value, index) => value === rect?.[index]) : !rect)) return;
            if (!next) {
                finishPress(press?.point, true);
                if (eyedropper) setEyedropper(false);
            }
            const previous = rect;
            rect = next;
            stage.hidden = overlays.hidden = !rect;
            if (!rect) return;
            const [left, top, width, height] = rect;
            const style = {left: `${left}px`, top: `${top}px`, width: `${width}px`, height: `${height}px`};
            Object.assign(stage.style, style);
            Object.assign(overlays.style, style);
            if (dprChanged || !previous || width !== previous[2] || height !== previous[3]) {
                renderer.resize(width, height);
                renderer.draw();
            }
            resizeMonitors();
            if (!previous) {
                monitors.update(monitorRecords);
                if (!question.hidden) answer.focus();
            }
        },
    };
}
