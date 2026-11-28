// Implements the camera provider interface used by TurboWarp's video IO device.
export class VideoProvider {
    constructor() {
        this.video = document.createElement('video');
        this.video.muted = true;
        this.video.playsInline = true;
        this.enabled = false;
        this.pending = null;
        this.frames = new Map();
    }

    get videoReady() {
        return Boolean(
            this.enabled &&
            this.video &&
            this.video.srcObject &&
            this.video.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA
        );
    }

    enableVideo() {
        this.enabled = true;
        if (this.video.srcObject) return Promise.resolve();
        if (!navigator.mediaDevices || typeof navigator.mediaDevices.getUserMedia !== 'function') {
            this.enabled = false;
            return Promise.resolve();
        }
        if (!this.pending) {
            const current = navigator.mediaDevices.getUserMedia({
                video: {width: {ideal: 480}, height: {ideal: 360}},
                audio: false,
            }).then(async stream => {
                if (!this.enabled || this.pending !== current) {
                    stream.getTracks().forEach(track => track.stop());
                    return;
                }
                this.video.srcObject = stream;
                await this.video.play();
            }).catch(() => {
                this.disableVideo();
            }).finally(() => {
                if (this.pending === current) this.pending = null;
            });
            this.pending = current;
        }
        return this.pending;
    }

    disableVideo() {
        this.enabled = false;
        this.pending = null;
        this.video.srcObject?.getTracks().forEach(track => track.stop());
        this.video.srcObject = null;
        this.frames.clear();
    }

    getFrame({dimensions = [480, 360], mirror = true, format = 'image-data', cacheTimeout = 16} = {}) {
        if (this.video.readyState < HTMLMediaElement.HAVE_CURRENT_DATA) return null;
        const [width, height] = dimensions;
        const key = `${width}x${height}:${mirror}`;
        let frame = this.frames.get(key);
        if (!frame) {
            const canvas = document.createElement('canvas');
            canvas.width = width;
            canvas.height = height;
            frame = {canvas, context: canvas.getContext('2d', {willReadFrequently: true}), time: -Infinity};
            this.frames.set(key, frame);
        }
        const now = performance.now();
        if (now - frame.time >= cacheTimeout) {
            frame.context.setTransform(mirror ? -1 : 1, 0, 0, 1, mirror ? width : 0, 0);
            frame.context.drawImage(this.video, 0, 0, width, height);
            frame.time = now;
            frame.imageData = null;
        }
        if (format === 'canvas') return frame.canvas;
        return frame.imageData ??= frame.context.getImageData(0, 0, width, height);
    }
}
