// Implements the camera provider interface used by TurboWarp's video IO device.
export class VideoProvider {
    constructor() {
        this.video = document.createElement('video');
        this.video.muted = true;
        this.video.playsInline = true;
        this.frames = new Map();
    }

    enableVideo() {
        if (this.pending) return this.pending;

        this.pending = (async () => {
            const stream = await navigator.mediaDevices.getUserMedia({video: true, audio: false});
            if (this.pending !== pending) {
                stream.getTracks().forEach(track => track.stop());
                return;
            }
            this.video.srcObject = stream;
            try {
                await this.video.play();
            } catch (error) {
                if (this.pending !== pending) return;
                throw error;
            }
        })();
        const pending = this.pending;
        pending.catch(() => {
            if (this.pending === pending) this.disableVideo();
        });
        return pending;
    }

    disableVideo() {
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
