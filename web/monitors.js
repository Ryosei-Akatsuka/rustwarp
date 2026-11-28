// Monitor actions and geometry follow TurboWarp scratch-gui (GPL-3.0).
import {exportList, importList, parseListText} from './monitor-list.js';
import {animateDrop} from './dom-drop.js';

const COLORS = {
    motion: '#4c97ff',
    looks: '#9966ff',
    sound: '#cf63cf',
    sensing: '#5cb1d6',
    data: '#ff8c1a',
};

const LABELS = {
    motion_xposition: 'x position',
    motion_yposition: 'y position',
    motion_direction: 'direction',
    looks_costumenumbername: 'costume',
    looks_backdropnumbername: 'backdrop',
    looks_size: 'size',
    sound_volume: 'volume',
    sensing_answer: 'answer',
    sensing_loudness: 'loudness',
    sensing_timer: 'timer',
    sensing_username: 'username',
};

export function connectMonitors(vm, container, reportError) {
    const elements = new Map();

    let draggable = true;
    let drag;
    const menu = document.createElement('div');
    menu.className = 'monitor-menu';
    menu.hidden = true;
    menu.setAttribute('role', 'menu');
    document.body.append(menu);
    const closeMenu = () => { menu.hidden = true; };
    document.addEventListener('pointerdown', event => {
        if (!menu.contains(event.target)) closeMenu();
    }, true);
    document.addEventListener('keydown', event => {
        if (event.key === 'Escape') closeMenu();
    });

    const modes = monitor => monitor.mode === 'list' ? ['list'] :
        monitor.opcode === 'data_variable' ? ['default', 'large', 'slider'] : ['default', 'large'];
    const target = monitor => monitor.targetId == null ? vm.runtime.getTargetForStage() :
        vm.runtime.getTargetById(monitor.targetId);

    function change(monitor, properties) {
        vm.runtime.requestUpdateMonitor({id: monitor.id, ...properties});
        vm.runtime.emitProjectChanged();
    }

    function sliderRange(monitor) {
        const dialog = document.createElement('dialog');
        dialog.className = 'monitor-range';
        dialog.innerHTML = `<form method="dialog">
            <header>Change slider range</header>
            <div class="monitor-range-body">
                <label>Minimum value <input name="min" inputmode="decimal" required></label>
                <label>Maximum value <input name="max" inputmode="decimal" required></label>
                <footer><button value="cancel" formnovalidate>Cancel</button><button value="ok">OK</button></footer>
            </div>
        </form>`;
        const {min, max} = dialog.querySelector('form').elements;
        const digits = monitor.isDiscrete ? 0 : 2;
        min.value = monitor.sliderMin.toFixed(digits);
        max.value = monitor.sliderMax.toFixed(digits);
        dialog.addEventListener('close', () => {
            const limits = [parseFloat(min.value), parseFloat(max.value)];
            if (dialog.returnValue === 'ok' && limits.every(Number.isFinite)) {
                change(monitor, {
                    sliderMin: Math.min(...limits),
                    sliderMax: Math.max(...limits),
                    isDiscrete: !min.value.includes('.') && !max.value.includes('.'),
                });
            }
            dialog.remove();
        });
        document.body.append(dialog);
        dialog.showModal();
    }

    function contextMenu(event, monitor) {
        if (!draggable && monitor.mode !== 'list') return;
        event.preventDefault();
        menu.replaceChildren();
        const add = (label, action, bordered = false) => {
            const button = document.createElement('button');
            button.type = 'button';
            button.textContent = label;
            button.setAttribute('role', 'menuitem');
            if (bordered) button.classList.add('bordered');
            button.onclick = () => {
                closeMenu();
                action();
            };
            menu.append(button);
        };
        if (monitor.mode === 'list') {
            add('import', () => importList(values => {
                const owner = target(monitor);
                if (owner && vm.setVariableValue(owner.id, monitor.id, values)) vm.runtime.emitProjectChanged();
            }, reportError));
            add('export', () => {
                const variable = target(monitor)?.lookupVariableById(monitor.id);
                if (variable) exportList(variable);
            });
        } else {
            const labels = {default: 'normal readout', large: 'large readout', slider: 'slider'};
            for (const mode of modes(monitor)) add(labels[mode], () => change(monitor, {mode}));
            if (monitor.mode === 'slider') add('change slider range', () => sliderRange(monitor), true);
        }
        if (draggable) add('hide', () => change(monitor, {visible: false}), true);
        menu.hidden = false;
        menu.style.left = `${Math.max(0, Math.min(event.clientX, innerWidth - menu.offsetWidth))}px`;
        menu.style.top = `${Math.max(0, Math.min(event.clientY, innerHeight - menu.offsetHeight - 2))}px`;
    }

    function connectPointer(view) {
        const {element} = view;
        element.addEventListener('contextmenu', event => contextMenu(event, view.monitor));
        element.addEventListener('dblclick', event => {
            const {monitor} = view;
            if (!draggable || monitor.mode === 'list' || event.target.closest('input')) return;
            const available = modes(monitor);
            change(monitor, {mode: available[(available.indexOf(monitor.mode) + 1) % available.length]});
        });
        element.addEventListener('pointerdown', event => {
            if (!draggable || drag || event.button !== 0 || event.target.closest('input,ol,button')) return;
            element.setPointerCapture(event.pointerId);
            closeMenu();
            drag = {view, pointer: event.pointerId, clientX: event.clientX, clientY: event.clientY,
                x: element.offsetLeft, y: element.offsetTop, moved: false};
        });
        element.addEventListener('pointermove', event => {
            if (drag?.view !== view || drag.pointer !== event.pointerId) return;
            const {width, height} = container.getBoundingClientRect();
            const [nativeWidth, nativeHeight] = vm.renderer.getNativeSize();
            if (!width || !height) return;
            const x = drag.x + (event.clientX - drag.clientX) * nativeWidth / width;
            const y = drag.y + (event.clientY - drag.clientY) * nativeHeight / height;
            drag.moved ||= event.clientX !== drag.clientX || event.clientY !== drag.clientY;
            if (!drag.moved) return;
            element.classList.add('dragging');
            element.style.left = `${Math.max(0, Math.min(x, nativeWidth - element.offsetWidth))}px`;
            element.style.top = `${Math.max(0, Math.min(y, nativeHeight - element.offsetHeight))}px`;
        });
        const finish = event => {
            if (drag?.view !== view || drag.pointer !== event.pointerId) return;
            if (drag.moved) change(view.monitor, {x: element.offsetLeft, y: element.offsetTop});
            element.classList.remove('dragging');
            drag = null;
        };
        element.addEventListener('pointerup', finish);
        element.addEventListener('lostpointercapture', finish);
    }

    function create(monitor) {
        const element = document.createElement('div');
        const label = document.createElement('span');
        const value = document.createElement(monitor.mode === 'list' ? 'ol' : 'span');
        element.className = 'monitor';
        element.dataset.mode = monitor.mode;
        element.dataset.id = monitor.id;
        element.dataset.opcode = monitor.opcode;
        const color = COLORS[monitor.opcode?.split('_')[0]];
        if (color) element.style.setProperty('--monitor-color', color);
        label.className = 'monitor-label';
        const row = document.createElement('div');
        row.className = 'monitor-row';
        if (monitor.mode !== 'list') value.className = 'monitor-value';
        if (monitor.mode !== 'large') row.append(label);
        row.append(value);
        element.append(row);
        let footer;
        if (monitor.mode === 'list') {
            footer = document.createElement('div');
            footer.className = 'monitor-footer';
            element.append(footer);
        }

        let slider;
        if (monitor.mode === 'slider') {
            slider = document.createElement('input');
            slider.type = 'range';
            slider.addEventListener('input', () => {
                const id = target(elements.get(monitor.id).monitor)?.id;
                vm.setVariableValue(id, monitor.id, slider.valueAsNumber);
            });
            element.append(slider);
        }

        container.append(element);
        const view = {element, label, value, slider, footer, monitor};
        connectPointer(view);
        if (monitor.mode === 'list') {
            element.addEventListener('dragover', event => {
                if (!window.rustwarpHost?.addons?.isEnabled?.('drag-drop')) return;
                if (!event.dataTransfer?.types?.includes('Files')) return;
                event.preventDefault();
                event.stopPropagation();
                event.dataTransfer.dropEffect = 'copy';
                animateDrop([element, value], true);
            });
            element.addEventListener('dragleave', event => {
                if (event.relatedTarget && element.contains(event.relatedTarget)) return;
                animateDrop([element, value], false);
            });
            element.addEventListener('drop', async event => {
                if (!window.rustwarpHost?.addons?.isEnabled?.('drag-drop')) return;
                const file = event.dataTransfer?.files?.[0];
                if (!file) return;
                event.preventDefault();
                event.stopPropagation();
                animateDrop([element, value], false);
                try {
                    const text = await file.text();
                    parseListText(text, values => {
                        const owner = target(view.monitor);
                        if (owner && vm.setVariableValue(owner.id, view.monitor.id, values)) {
                            vm.runtime.emitProjectChanged();
                        }
                    }, reportError);
                } catch (error) {
                    reportError(error, 'Import list');
                }
            });
        }
        return view;
    }

    return {
        style: container.style,
        setDraggable(value) {
            draggable = value;
            closeMenu();
        },
        update(monitors) {
            const hidden = new Set(elements.keys());
            for (const monitor of monitors) {
                if (!monitor.visible) continue;
                hidden.delete(monitor.id);
                let view = elements.get(monitor.id);
                if (view?.element.dataset.mode !== monitor.mode) {
                    view?.element.remove();
                    view = create(monitor);
                    elements.set(monitor.id, view);
                }
                view.monitor = monitor;
                let x = monitor.x;
                let y = monitor.y;
                if (x === null || y === null) {
                    x = 5;
                    y = Math.max(5, ...Array.from(elements.values(), other => other === view ? 0 :
                        other.element.offsetTop + other.element.offsetHeight + 5));
                    vm.runtime.requestUpdateMonitor({id: monitor.id, x, y});
                }
                if (drag?.view !== view) {
                    view.element.style.left = `${x}px`;
                    view.element.style.top = `${y}px`;
                }
                const name = monitor.params?.VARIABLE ?? monitor.params?.LIST ??
                    LABELS[monitor.opcode] ?? monitor.opcode;
                view.label.textContent = monitor.spriteName ? `${monitor.spriteName}: ${name}` : name;

                if (monitor.mode === 'list') {
                    const values = Array.isArray(monitor.value) ? monitor.value : [];
                    if (values !== view.previousValue) {
                        const rows = document.createDocumentFragment();
                        for (const text of values) {
                            const row = document.createElement('li');
                            row.textContent = String(text);
                            rows.append(row);
                        }
                        view.value.replaceChildren(rows);
                        view.previousValue = values;
                    }
                    view.element.style.width = `${monitor.width || 100}px`;
                    view.element.style.height = `${monitor.height || 200}px`;
                    view.footer.textContent = `length ${values.length}`;
                } else {
                    view.value.textContent = String(monitor.value ?? '');
                }
                if (view.slider) {
                    view.slider.min = monitor.sliderMin;
                    view.slider.max = monitor.sliderMax;
                    view.slider.step = monitor.isDiscrete ? '1' : 'any';
                    view.slider.value = Number(monitor.value) || 0;
                }
            }
            for (const id of hidden) {
                elements.get(id).element.remove();
                elements.delete(id);
            }
        },
    };
}
