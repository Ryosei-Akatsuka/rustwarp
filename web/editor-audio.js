// Recording and auto-trimming follow TurboWarp scratch-gui's AudioRecorder (GPL-3.0).
import WavEncoder from 'wav-encoder';

const BUFFER_LENGTH = 8192;
const computeRMS = (samples, scaling = 0.55) => {
    if (!samples || samples.length === 0) return 0;
    let sum = 0;
    for (let i = 0; i < samples.length; i++) sum += samples[i] * samples[i];
    const rms = Math.sqrt(sum / samples.length);
    return Math.sqrt(rms / scaling);
};

let editorAudioContext = null;
let editorAudioChecked = false;

export function getEditorAudioContext() {
    if (editorAudioChecked) return editorAudioContext;
    editorAudioChecked = true;
    const Ctx = globalThis.AudioContext || globalThis.webkitAudioContext;
    if (!Ctx) return null;
    try {
        editorAudioContext = new Ctx();
    } catch {
        editorAudioContext = null;
    }
    return editorAudioContext;
}

export function audioMethods(vm, emit, addSound) {
    let preview;
    let previewRequest = 0;
    let recorderPreview;
    let recorder;
    let recorded;
    const context = () => {
        const audio = getEditorAudioContext();
        if (!audio) throw new Error('AudioContext is not supported');
        return audio;
    };

    function stopSoundPreview() {
        previewRequest++;
        if (!preview) return;
        const active = preview;
        preview = null;
        try {
            active.stop();
        } catch {
            // already ended
        }
        emit('soundPreviewEnded');
    }

    function stopRecorderPlayback() {
        if (!recorderPreview) return;
        const active = recorderPreview;
        recorderPreview = null;
        try {
            active.stop();
        } catch {
            // already ended
        }
        emit('soundRecorderPlaybackEnded');
    }

    async function playSoundPreview(md5ext) {
        stopSoundPreview();
        const audio = getEditorAudioContext();
        if (!vm.runtime.audioEngine || !audio) return;
        const request = previewRequest;
        const storage = vm.runtime.storage;
        const split = md5ext.lastIndexOf('.');
        const asset = await storage.load(storage.AssetType.Sound, md5ext.slice(0, split), md5ext.slice(split + 1));
        if (request !== previewRequest) return;
        if (!asset) throw new Error(`Sound preview ${md5ext} is unavailable`);
        const player = await vm.runtime.audioEngine.decodeSoundPlayer({
            md5: md5ext, name: md5ext, data: new Uint8Array(asset.data),
        });
        if (request !== previewRequest) return;
        audio.resume?.().catch?.(() => {});
        const source = audio.createBufferSource();
        source.buffer = player.buffer;
        source.connect(audio.destination);
        source.onended = () => {
            source.disconnect();
            if (preview === source) {
                preview = null;
                emit('soundPreviewEnded');
            }
        };
        source.start();
        preview = source;
    }

    function dispose() {
        if (!recorder) return;
        const {stream, source, analyser, processor, frame} = recorder;
        recorder = null;
        cancelAnimationFrame(frame);
        if (processor) processor.onaudioprocess = null;
        processor?.disconnect();
        analyser?.disconnect();
        source?.disconnect();
        stream?.getTracks().forEach(track => track.stop());
    }

    function listen() {
        dispose();
        stopRecorderPlayback();
        recorded = null;
        const session = {chunks: [], recording: false, target: vm.editingTarget?.id, sampleRate: 0};
        recorder = session;
        emit('soundRecorderOpened');
        // Do not hold the command queue while the browser asks for microphone access.
        (async () => {
            const stream = await navigator.mediaDevices.getUserMedia({audio: true});
            if (recorder !== session) {
                stream.getTracks().forEach(track => track.stop());
                return;
            }
            session.stream = stream;
            const audio = context();
            audio.resume?.().catch?.(() => {});
            session.sampleRate = audio.sampleRate;
            session.source = audio.createMediaStreamSource(stream);
            session.analyser = audio.createAnalyser();
            session.analyser.fftSize = 2048;
            session.processor = audio.createScriptProcessor(BUFFER_LENGTH, 1, 1);
            session.processor.onaudioprocess = ({inputBuffer}) => {
                if (session.recording) session.chunks.push(new Float32Array(inputBuffer.getChannelData(0)));
            };
            session.source.connect(session.analyser);
            session.analyser.connect(session.processor);
            session.processor.connect(audio.destination);
            const levels = new Float32Array(session.analyser.frequencyBinCount);
            const measure = () => {
                session.analyser.getFloatTimeDomainData(levels);
                emit('soundRecorderLevel', {level: computeRMS(levels, 0.55)});
                session.frame = requestAnimationFrame(measure);
            };
            session.frame = requestAnimationFrame(measure);
            emit('soundRecorderReady', {sample_rate: audio.sampleRate});
        })().catch(error => {
            if (recorder !== session) return;
            dispose();
            emit('soundRecorderError', {message: error?.message ?? String(error)});
        });
    }

    function stop() {
        if (!recorder?.processor) throw new Error('The microphone is not ready');
        const {chunks, target, sampleRate} = recorder;
        recorder.recording = false;
        const rate = sampleRate || context().sampleRate;
        if (chunks.length === 0) {
            // Keep mic stream and processor alive so the user can click Record again.
            emit('soundRecorderStopped', {
                samples: [], levels: [], sample_rate: rate, trim_start: 0, trim_end: 1,
            });
            return;
        }
        dispose();
        const total = chunks.reduce((sum, chunk) => sum + chunk.length, 0);
        const samples = new Float32Array(total);
        let offset = 0;
        for (const chunk of chunks) {
            samples.set(chunk, offset);
            offset += chunk.length;
        }
        const levels = [];
        for (let i = 0; i < samples.length; i += 1024) {
            levels.push(computeRMS(samples.subarray(i, i + 1024), 0.55));
        }
        const maxLevel = levels.reduce((max, level) => Math.max(max, level), 0);
        const threshold = maxLevel * 0.1;
        const above = levels.flatMap((level, index) => level > threshold ? [index] : []);
        let start = 0;
        let end = 1;
        if (levels.length > 0 && above.length > 0) {
            start = Math.max(2, above[0] - 2) / levels.length;
            end = Math.min(levels.length - 2, above[above.length - 1] + 2) / levels.length;
            if (!(start >= 0 && end <= 1 && start < end)) {
                start = 0;
                end = 1;
            }
        }
        recorded = {samples, sampleRate: rate, target};
        emit('soundRecorderStopped', {
            samples: Array.from(samples), levels, sample_rate: recorded.sampleRate, trim_start: start, trim_end: end,
        });
    }

    async function encode({name = 'recording1', trimStart = 0, trimEnd = 1, add = false} = {}) {
        if (!recorded) throw new Error('No recording to encode');
        stopRecorderPlayback();
        const {samples, sampleRate, target} = recorded;
        const start = Math.max(0, Math.floor(trimStart * samples.length));
        const end = Math.min(samples.length, Math.floor(trimEnd * samples.length));
        if (!Number.isFinite(start) || !Number.isFinite(end) || start >= end) throw new Error('Invalid recording range');
        const bytes = new Uint8Array(await WavEncoder.encode({sampleRate, channelData: [samples.subarray(start, end)]}));
        if (add) await addSound({name, dataFormat: 'wav', bytes}, target);
        emit('soundRecorderEncoded', {name, wav: Array.from(bytes)});
    }

    function audition({trimStart = 0, trimEnd = 1} = {}) {
        if (!recorded?.samples.length) return;
        stopSoundPreview();
        stopRecorderPlayback();
        const audio = context();
        audio.resume?.().catch?.(() => {});
        const {samples, sampleRate} = recorded;
        const buffer = audio.createBuffer(1, samples.length, sampleRate);
        buffer.copyToChannel(samples, 0);
        const source = audio.createBufferSource();
        source.buffer = buffer;
        source.connect(audio.destination);
        source.onended = () => {
            source.disconnect();
            if (recorderPreview === source) {
                recorderPreview = null;
                emit('soundRecorderPlaybackEnded');
            }
        };
        const start = Math.max(0, Math.min(1, trimStart)) * buffer.duration;
        const end = Math.max(0, Math.min(1, trimEnd)) * buffer.duration;
        if (end > start) {
            source.start(0, start, end - start);
            recorderPreview = source;
        } else {
            emit('soundRecorderPlaybackEnded');
        }
    }

    return {
        playSoundPreview,
        stopSoundPreview,
        recordSound: listen,
        'soundRecorder.listen': listen,
        'soundRecorder.start': () => {
            if (!recorder?.processor) throw new Error('The microphone is not ready');
            recorder.chunks = [];
            recorder.recording = true;
        },
        'soundRecorder.stop': stop,
        'soundRecorder.encode': encode,
        'soundRecorder.play': audition,
        'soundRecorder.stopPlayback': stopRecorderPlayback,
        'soundRecorder.cancel': () => {
            dispose();
            stopRecorderPlayback();
            stopSoundPreview();
            recorded = null;
        },
        playNote: (note, category = 'music') => {
            const name = vm.runtime._blockInfo.find(info => info.id === category)?.name ?? category;
            vm.runtime.emit('PLAY_NOTE', note, name);
        },
    };
}
