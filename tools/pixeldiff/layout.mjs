export async function readLayout(page, masks) {
    return page.evaluate(maskDefinitions => {
        const properties = [
            'fontFamily', 'fontSize', 'fontWeight', 'fontStyle', 'lineHeight', 'letterSpacing',
            'color', 'backgroundColor', 'backgroundImage', 'borderColor', 'borderWidth',
            'borderRadius', 'boxShadow', 'textShadow', 'outline', 'opacity', 'fill', 'stroke'
        ];
        const styleIds = new Map();
        const styles = [];
        const visible = [];
        const clips = new Map();
        const transparentElements = new Set();
        const intersect = (a, b) => ({
            left: Math.max(a.left, b.left), top: Math.max(a.top, b.top),
            right: Math.min(a.right, b.right), bottom: Math.min(a.bottom, b.bottom)
        });
        const rectData = rect => [rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top];
        const viewport = {left: 0, top: 0, right: innerWidth, bottom: innerHeight};
        for (const element of document.querySelectorAll('body, body *')) {
            const style = getComputedStyle(element);
            const parentClip = style.position === 'fixed' ? viewport : clips.get(element.parentElement) ?? viewport;
            const rect = element.getBoundingClientRect();
            const clipped = intersect(rect, parentClip);
            const transparent = style.opacity === '0' || transparentElements.has(element.parentElement);
            if (transparent) transparentElements.add(element);
            // Body overflow is propagated to the root viewport. Modal portals can have
            // a zero-height body while fixed overlays still fill the viewport.
            clips.set(element, element === document.body ? viewport : {
                left: style.overflowX === 'visible' ? parentClip.left : clipped.left,
                right: style.overflowX === 'visible' ? parentClip.right : clipped.right,
                top: style.overflowY === 'visible' ? parentClip.top : clipped.top,
                bottom: style.overflowY === 'visible' ? parentClip.bottom : clipped.bottom
            });
            if (transparent || style.visibility !== 'visible' || clipped.right <= clipped.left ||
                clipped.bottom <= clipped.top) continue;
            const values = properties.map(property => style[property]);
            const key = JSON.stringify(values);
            if (!styleIds.has(key)) {
                styleIds.set(key, styles.length);
                styles.push(values);
            }
            const entry = {
                tag: element.localName,
                rect: rectData(rect),
                style: styleIds.get(key)
            };
            if (JSON.stringify(entry.rect) !== JSON.stringify(rectData(clipped))) {
                entry.clippedRect = rectData(clipped);
            }
            for (const name of ['id', 'class', 'role', 'title', 'aria-label', 'type', 'placeholder']) {
                const value = element.getAttribute(name);
                if (value) entry[name] = value;
            }
            if (element === document.activeElement) entry.focused = true;
            if (element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement) {
                entry.value = element.value;
                if (element.type === 'checkbox' || element.type === 'radio') entry.checked = element.checked;
            }
            const directText = [...element.childNodes].filter(node => node.nodeType === Node.TEXT_NODE);
            const text = directText.map(node => node.textContent).join('').trim();
            if (text) entry.text = text;
            visible.push(entry);
        }
        const masks = maskDefinitions.map(({selector, reason}) => {
            const element = document.querySelector(selector);
            if (!element) throw new Error(`Missing mask target: ${selector}`);
            const rect = rectData(intersect(element.getBoundingClientRect(), viewport));
            if (rect[2] <= 0 || rect[3] <= 0) throw new Error(`Empty mask target: ${selector}`);
            return {selector, reason, rect};
        });
        return {styleProperties: properties, styles, elements: visible, masks};
    }, masks);
}

export async function platformFonts(page) {
    const cdp = await page.context().newCDPSession(page);
    try {
        await cdp.send('DOM.enable');
        await cdp.send('CSS.enable');
        const {root} = await cdp.send('DOM.getDocument');
        const selectors = [
            '[class*="settings-menu_dropdown-label_"] span',
            '[class*="menu-bar_collapsible-label_"] span',
            '[role="tab"] span',
            '.blocklyFlyoutLabelText',
            '.blocklyFlyout .blocklyText'
        ];
        const fonts = [];
        for (const selector of selectors) {
            const {nodeId} = await cdp.send('DOM.querySelector', {nodeId: root.nodeId, selector});
            if (!nodeId) continue;
            const {fonts: used} = await cdp.send('CSS.getPlatformFontsForNode', {nodeId});
            if (used.length) fonts.push({selector, fonts: used});
        }
        return fonts;
    } finally {
        await cdp.detach();
    }
}

// Keep each element and its rectangle readable without duplicating the style table.
export function layoutJson({elements, ...layout}) {
    return JSON.stringify(layout, null, 2).slice(0, -2) +
        ',\n  "elements": [\n' + elements.map(element => '    ' + JSON.stringify(element)).join(',\n') + '\n  ]\n}\n';
}
