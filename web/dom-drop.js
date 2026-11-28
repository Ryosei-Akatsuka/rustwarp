// Shared Web Animations API 250ms drop highlight helper matching TurboWarp's drag-drop addon (GPL-3.0).

const animations = new WeakMap();

export function animateDrop(elements, forward) {
    for (const el of elements) {
        if (!el || typeof el.animate !== 'function') continue;
        let anim = animations.get(el);
        if (!anim) {
            anim = el.animate(
                [{}, {backgroundColor: 'hsla(0, 100%, 77%, 1)'}],
                {duration: 250, fill: 'forwards', easing: 'ease'},
            );
            animations.set(el, anim);
        }
        anim.playbackRate = forward ? 1 : -1;
    }
}
