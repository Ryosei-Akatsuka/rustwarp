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

export function connectMonitors(vm, container) {
    const elements = new Map();

    function create(monitor) {
        const element = document.createElement('div');
        const label = document.createElement('span');
        const value = document.createElement(monitor.mode === 'list' ? 'ol' : 'span');
        element.className = 'monitor';
        element.dataset.mode = monitor.mode;
        const color = COLORS[monitor.opcode?.split('_')[0]];
        if (color) element.style.setProperty('--monitor-color', color);
        if (monitor.mode !== 'list') value.className = 'monitor-value';
        if (monitor.mode !== 'large') element.append(label);
        element.append(value);

        let slider;
        if (monitor.mode === 'slider') {
            slider = document.createElement('input');
            slider.type = 'range';
            slider.addEventListener('input', () => {
                const id = elements.get(monitor.id).targetId ?? vm.runtime.getTargetForStage()?.id;
                vm.setVariableValue(id, monitor.id, slider.valueAsNumber);
            });
            element.append(slider);
        }

        container.append(element);
        return {element, label, value, slider};
    }

    return {
        style: container.style,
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
                view.targetId = monitor.targetId;
                let x = monitor.x;
                let y = monitor.y;
                if (x === null || y === null) {
                    x = 5;
                    y = Math.max(5, ...Array.from(elements.values(), other => other === view ? 0 :
                        other.element.offsetTop + other.element.offsetHeight + 5));
                    vm.runtime.requestUpdateMonitor({id: monitor.id, x, y});
                }
                view.element.style.left = `${x}px`;
                view.element.style.top = `${y}px`;
                const name = monitor.params?.VARIABLE ?? monitor.params?.LIST ??
                    LABELS[monitor.opcode] ?? monitor.opcode;
                view.label.textContent = monitor.spriteName ? `${monitor.spriteName}: ${name}` : name;

                if (monitor.mode === 'list') {
                    const values = Array.isArray(monitor.value) ? monitor.value : [];
                    if (values !== view.previousValue) {
                        view.value.replaceChildren(...values.map(text => {
                            const row = document.createElement('li');
                            row.textContent = String(text);
                            return row;
                        }));
                        view.previousValue = values;
                    }
                    view.value.style.width = `${monitor.width || 100}px`;
                    view.value.style.height = `${monitor.height || 200}px`;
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
