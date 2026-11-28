// Recording and auto-trimming follow TurboWarp scratch-gui's AudioRecorder (GPL-3.0).
import WavEncoder from 'wav-encoder';

const BUFFER_LENGTH = 8192;
const rms = samples => Math.sqrt(samples.reduce((sum, sample) => sum + sample * sample, 0) / samples.length);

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
        recorded = null;
        const session = {chunks: [], recording: false, target: vm.editingTarget?.id};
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
                emit('soundRecorderLevel', {level: rms(levels)});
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
        const {chunks, target} = recorder;
        dispose();
        const samples = new Float32Array(chunks.length * BUFFER_LENGTH);
        chunks.forEach((chunk, index) => samples.set(chunk, index * BUFFER_LENGTH));
        const levels = [];
        for (let i = 0; i < samples.length; i += 1024) levels.push(rms(samples.subarray(i, i + 1024)));
        const threshold = levels.reduce((max, level) => Math.max(max, level), 0) / 8;
        const above = levels.flatMap((level, index) => level > threshold ? [index + 1] : []);
        let start = Math.max(2, (above[0] ?? 0) - 2) / chunks.length;
        let end = Math.min(chunks.length - 2, (above.at(-1) ?? 0) + 2) / chunks.length;
        if (!chunks.length || start >= end) [start, end] = [0, 1];
        recorded = {samples, sampleRate: context().sampleRate, target};
        emit('soundRecorderStopped', {
            samples: Array.from(samples), levels, sample_rate: recorded.sampleRate, trim_start: start, trim_end: end,
        });
    }

    async function encode({name = 'recording', trimStart = 0, trimEnd = 1, add = false} = {}) {
        if (!recorded) throw new Error('No recording to encode');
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
        const {samples, sampleRate} = recorded;
        const buffer = context().createBuffer(1, samples.length, sampleRate);
        buffer.copyToChannel(samples, 0);
        const source = context().createBufferSource();
        source.buffer = buffer;
        source.connect(context().destination);
        source.onended = () => {
            source.disconnect();
            if (preview === source) preview = null;
        };
        const start = Math.max(0, Math.min(1, trimStart)) * buffer.duration;
        const end = Math.max(0, Math.min(1, trimEnd)) * buffer.duration;
        if (end > start) {
            source.start(0, start, end - start);
            preview = source;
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
        'soundRecorder.cancel': () => {
            dispose();
            stopSoundPreview();
            recorded = null;
        },
        playNote: (note, category = 'music') => {
            const name = vm.runtime._blockInfo.find(info => info.id === category)?.name ?? category;
            vm.runtime.emit('PLAY_NOTE', note, name);
        },
    };
}
