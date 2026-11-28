// Monitor initial placement algorithm ported from TurboWarp scratch-gui
// `src/reducers/monitor-layout.js` (Copyright Scratch Foundation, GPL-3.0).

const PADDING = 5;
const SCREEN_WIDTH = 400;
const SCREEN_HEIGHT = 300;
const SCREEN_EDGE_BUFFER = 40;

function rectsIntersect(rect1, rect2) {
    if (rect1.upperStart.x >= rect2.lowerEnd.x || rect2.upperStart.x >= rect1.lowerEnd.x) return false;
    if (rect1.upperStart.y >= rect2.lowerEnd.y || rect2.upperStart.y >= rect1.lowerEnd.y) return false;
    return true;
}

export function createMonitorLayout() {
    let monitors = Object.create(null);
    let savedMonitorPositions = Object.create(null);

    return {
        reset() {
            monitors = Object.create(null);
            savedMonitorPositions = Object.create(null);
        },
        has(id) {
            return Object.prototype.hasOwnProperty.call(monitors, id);
        },
        add(id, x, y, width, height, savePosition = false) {
            monitors[id] = {
                upperStart: {x, y},
                lowerEnd: {x: x + width, y: y + height},
            };
            if (savePosition) {
                savedMonitorPositions[id] = {x, y};
            }
        },
        move(id, newX, newY) {
            const old = monitors[id];
            if (!old) {
                savedMonitorPositions[id] = {x: newX, y: newY};
                return;
            }
            const width = old.lowerEnd.x - old.upperStart.x;
            const height = old.lowerEnd.y - old.upperStart.y;
            monitors[id] = {
                upperStart: {x: newX, y: newY},
                lowerEnd: {x: newX + width, y: newY + height},
            };
            savedMonitorPositions[id] = {x: newX, y: newY};
        },
        resize(id, newWidth, newHeight) {
            const old = monitors[id];
            if (!old) return;
            monitors[id] = {
                upperStart: old.upperStart,
                lowerEnd: {x: old.upperStart.x + newWidth, y: old.upperStart.y + newHeight},
            };
        },
        remove(id) {
            delete monitors[id];
        },
        getInitialPosition(id, eltWidth, eltHeight) {
            if (Object.prototype.hasOwnProperty.call(savedMonitorPositions, id)) {
                const saved = savedMonitorPositions[id];
                return {
                    upperStart: saved,
                    lowerEnd: {x: saved.x + eltWidth, y: saved.y + eltHeight},
                };
            }

            const endXs = [0];
            const endYs = [0];
            for (const key in monitors) {
                let x = monitors[key].lowerEnd.x;
                x = Math.ceil(x / 50) * 50;
                endXs.push(x);
                endYs.push(Math.ceil(monitors[key].lowerEnd.y));
            }
            endXs.sort((a, b) => a - b);
            endYs.sort((a, b) => a - b);

            let lastX = null;
            let planB = null;
            for (const x of endXs) {
                if (x === lastX) continue;
                lastX = x;
                let lastY = null;
                outer:
                for (const y of endYs) {
                    if (y === lastY) continue;
                    lastY = y;
                    const monitorRect = {
                        upperStart: {x: x + PADDING, y: y + PADDING},
                        lowerEnd: {x: x + PADDING + eltWidth, y: y + PADDING + eltHeight},
                    };
                    const rect = {
                        upperStart: {x, y},
                        lowerEnd: {x: x + eltWidth + (2 * PADDING), y: y + eltHeight + (2 * PADDING)},
                    };
                    for (const key in monitors) {
                        if (rectsIntersect(monitors[key], rect)) {
                            continue outer;
                        }
                    }
                    if (rect.lowerEnd.x > SCREEN_WIDTH || rect.lowerEnd.y > SCREEN_HEIGHT) {
                        if (!planB &&
                                !(rect.upperStart.x + SCREEN_EDGE_BUFFER > SCREEN_WIDTH ||
                                    rect.upperStart.y + SCREEN_EDGE_BUFFER > SCREEN_HEIGHT)) {
                            planB = monitorRect;
                        }
                        continue;
                    }
                    return monitorRect;
                }
            }

            if (planB) return planB;

            const randX = Math.ceil(Math.random() * (SCREEN_WIDTH / 2));
            const randY = Math.ceil(Math.random() * (SCREEN_HEIGHT - SCREEN_EDGE_BUFFER));
            return {
                upperStart: {x: randX, y: randY},
                lowerEnd: {x: randX + eltWidth, y: randY + eltHeight},
            };
        },
    };
}
