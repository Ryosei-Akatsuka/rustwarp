# Fix Batch 8 Implementation Blueprint: `rw-sound` & Audio Pipeline

**Target Branch:** `integration` (verified current repo state)  
**Scope:** Sound Editor DSP & state (`rw-sound`), Sound Recorder modal & Asset List (`rw-gui`), Audio/Upload/Host JS pipeline (`web/`), additive `Sound`/`AppState`/`Event` plumbing (`rw-core`, `rw-bridge`, `rw-app`).  
**Reference Truth:** `/Users/dia/.t3/projects/rustwarp/reference/scratch-gui/src/...`

---

## Cross-Boundary Ownership & File Map

Per `docs/ownership.md`, Batch 8 touches the following files. All changes outside `rw-sound` / `rw-gui::modals::sound_recorder` / `web/editor-audio.js` are minimal, additive, and backward-compatible:

| File | Items | Boundary Note |
|---|---|---|
| `crates/rw-sound/src/effects.rs` | #1, #3 | Owned (`rw-sound`) |
| `crates/rw-sound/src/audio.rs` | #3 | Owned (`rw-sound`) |
| `crates/rw-sound/src/player.rs` | #2, #6 | Owned (`rw-sound`) |
| `crates/rw-sound/src/waveform.rs` | #5, #11 | Owned (`rw-sound`) |
| `crates/rw-sound/src/editor/mod.rs` | #2, #3, #5, #7, #9, #10, #11, #12, #13 | Owned (`rw-sound`) |
| `crates/rw-gui/src/modals/sound_recorder.rs` | #5 | Owned (`rw-gui` recorder) |
| `crates/rw-gui/src/asset_list.rs` | #5, #7 | Cross-boundary (small additive: hide sound action menu when `!audio_supported`; auto-select newly added sound) |
| `crates/rw-gui/Cargo.toml` | #5 | Cross-boundary if reusing `rw_sound::waveform::Waveform` (or share lightweight SVG waveform helper) |
| `crates/rw-core/src/lib.rs` | #5, #7, #10 | Cross-boundary (additive `#[serde(default)] pub sound_id: String` on `Sound`, `pub audio_supported: bool` on `AppState`, `Event::AudioSupportChanged { supported: bool }`, `Event::SoundRecorderPlaybackEnded`) |
| `crates/rw-core/src/modals.rs` | #5 | Cross-boundary (additive `live_levels`, `playing`, `playhead`, `playback_started_at`, `encoding` fields on `SoundRecorderModal`) |
| `crates/rw-app/src/lib.rs` | #5, #7 | Cross-boundary (wire `AudioSupportChanged`, `SoundRecorderPlaybackEnded`, auto-select newly added sound) |
| `web/editor-audio.js` | #5, #6, #7, #8 | Owned (audio pipeline) |
| `web/asset-actions.js` | #4, #6 | Owned (audio upload) |
| `web/assets.js` | #10 | Owned (sound buffer IPC) |
| `web/host.js` | #6, #7, #8 | Cross-boundary (dedicated editor AudioContext unlock, `audioSupportChanged` emit, stop preview on `stopAll`/`loadProject`) |
| `web/events.js` | #10 | Cross-boundary (additive `sound_id` in `soundInfo` and `structuralSignature`) |
| `web/addons/upstream/addons/debugger/module.js` | #6, #7 | Cross-boundary (null-guard `vm.runtime.audioEngine` when AudioContext unsupported) |

---

## Item 1: `Echo` +128-Frame WebAudio Feedback Quantum Delay

### 1. Current Buggy Code (`crates/rw-sound/src/effects.rs:257-278`)
```rust
fn echo(plan: &Plan) -> Vec<f32> {
    let rate = f64::from(plan.sample_rate);
    let delay_samples = ECHO_DELAY_TIME * rate;
    let fade_start = plan.trim_end_seconds - 0.05;
    let mut delay_line = vec![0.0f64; plan.sample_count];
    let mut compressor_input = Vec::with_capacity(plan.sample_count);

    for n in 0..plan.sample_count {
        let t = n as f64 / rate;
        let x = f64::from(plan.samples.get(n).copied().unwrap_or(0.0));
        let gate = if t < fade_start {
            1.0
        } else if t < plan.trim_end_seconds {
            ((plan.trim_end_seconds - t) / 0.05).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let read_pos = n as f64 - delay_samples;
        let delayed = if read_pos < 0.0 {
            0.0
        } else {
            read_interp(&delay_line, read_pos)
        };
        compressor_input.push((x + delayed) as f32);
        delay_line[n] = gate * x + 0.3 * delayed; // <-- BUG: missing 128-frame WebAudio cycle delay
    }
    compress(&compressor_input, plan.sample_rate)
}
```
**Observed failure:** Compared against Chromium `OfflineAudioContext` at both 16 kHz and 44.1 kHz (`scratch/w3-sound-effects-deep/test4-deep-dive-report.json`, `scratch/w3-sound-deep-parity/edges_and_echo_proof.json`), impulse peaks at 16 kHz land at:
- **RustWarp:** `1096, 5096 (+4000), 9096 (+4000), 13096 (+4000), ...` (`maxAbsDiff` up to `~0.19`).
- **TurboWarp:** `1096, 5096 (+4000 — first echo has NO +128), 9224 (+4128), 13352 (+4128), 17480 (+4128), ...`.

### 2. Reference TurboWarp Spec (`reference/scratch-gui/src/lib/audio/effects/echo-effect.js:19-40`)
```js
this.delay = audioContext.createDelay(1);
this.delay.delayTime.value = 0.25;
this.decay = audioContext.createGain();
this.decay.gain.value = 0.3;
...
this.input.connect(this.output);
this.input.connect(this.delayInput);
this.delayInput.connect(this.delay);
this.delay.connect(this.decay);
this.decay.connect(this.delay); // <-- audio graph cycle!
this.delay.connect(this.output);
```
Per the W3C Web Audio API spec (§1.27 "Cycle" / Blink `DelayHandler::Process` in a cycle), a feedback edge `delay -> decay -> delay` adds **one render quantum (`128` sample frames)** of delay specifically on the feedback path back into `delay`, while the forward feed `delayInput -> delay -> output` remains exact `delayTime * sampleRate`.

### 3. Proposed Fix (`crates/rw-sound/src/effects.rs:257-278`)
Add a 128-frame feedback delay buffer (`feedback_line`) so the first echo is delayed by `delay_samples` and every subsequent feedback echo is delayed by `delay_samples + 128`:
```rust
const WEBAUDIO_RENDER_QUANTUM: usize = 128;

fn echo(plan: &Plan) -> Vec<f32> {
    let rate = f64::from(plan.sample_rate);
    let delay_samples = ECHO_DELAY_TIME * rate;
    let fade_start = plan.trim_end_seconds - 0.05;
    let mut delay_line = vec![0.0f64; plan.sample_count];
    let mut feedback_line = vec![0.0f64; plan.sample_count];
    let mut compressor_input = Vec::with_capacity(plan.sample_count);

    for n in 0..plan.sample_count {
        let t = n as f64 / rate;
        let x = f64::from(plan.samples.get(n).copied().unwrap_or(0.0));
        let gate = if t < fade_start {
            1.0
        } else if t < plan.trim_end_seconds {
            ((plan.trim_end_seconds - t) / 0.05).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let read_pos = n as f64 - delay_samples;
        let delayed = if read_pos < 0.0 {
            0.0
        } else {
            read_interp(&delay_line, read_pos)
        };
        compressor_input.push((x + delayed) as f32);
        let feedback = if n >= WEBAUDIO_RENDER_QUANTUM {
            0.3 * feedback_line[n - WEBAUDIO_RENDER_QUANTUM]
        } else {
            0.0
        };
        feedback_line[n] = delayed;
        delay_line[n] = gate * x + feedback;
    }
    compress(&compressor_input, plan.sample_rate)
}
```
**Existing unit test update (`crates/rw-sound/src/effects.rs:881-899`):**
`echo_delay_feedback_and_tail` uses 8000 Hz (`delay_samples = 2000`). Update its assertions for the 128-frame feedback quantum:
- At `n = 2000`: first echo arrives (`0.1 + 0.1 = 0.2`), identical.
- At `n = 4000`: still `0.1 + 0.1 = 0.2` (second echo doesn't arrive until `4000 + 128 = 4128`!).
- At `n = 4128`: `0.1 + 0.1 + 0.03 = 0.23`.
- Add a dedicated impulse test at 16000 Hz verifying peak indices at `1096`, `5096` (`+4000`), `9224` (`+4128`), `13352` (`+4128`).

### 4. Verification Criteria
- `cargo test -p rw-sound` passes updated `echo_delay_feedback_and_tail` and impulse peak test.
- OfflineAudioContext parity check (`scratch/w3-sound-deep-parity/test_edges_and_echo44k.mjs`): `Echo` achieves **`maxAbsDiff <= 1e-6` (`0.000000` at 16-bit PCM)** and **`rmse = 0.000000`** vs Chromium `OfflineAudioContext` at both **16000 Hz** and **44100 Hz** (full and partial selection).

---

## Item 2: `trim_start` / `trim_end` (and `playhead`) `f32 -> f64`

### 1. Current Buggy Code
- `crates/rw-sound/src/editor/mod.rs:48-49` (`UndoItem`): `trim_start: Option<f32>, trim_end: Option<f32>`
- `crates/rw-sound/src/editor/mod.rs:105-115` (`Drag`): `initial: f32`, `initial_start: f32`, `initial_end: f32`
- `crates/rw-sound/src/editor/mod.rs:353-355` (`Editor`):
  ```rust
  trim_start: Option<f32>,
  trim_end: Option<f32>,
  playhead: Option<f32>,
  ```
- `crates/rw-sound/src/editor/mod.rs:481` (`set_trim(start: f32, end: f32)`), `:902` (`play`), `:1028-1054` (`paste`, casts `adjusted_start as f32`), `:1066-1071` (`delete_selection`), `:1100-1112` (`apply_effect`, casts `adjusted_trim_start as f32`), `:1184-1247` (`handle_pointer`), `:1266-1267` (`handle_hit`), `:1648-1649` & `:1722` (`draw_waveform`), `:1854-1867` (`drag_new_selection`, `drag_start_handle`, `drag_end_handle`), `:1877-1894` (`format_duration`), `:1906-1924` (`too_loud`, `slice_index`).
- `crates/rw-sound/src/player.rs:16-17, 38, 106, 128, 134, 199-200, 235-236`: `trim_start: f32, trim_end: f32` and `playhead() -> Option<f32>`.

**Observed failure (`scratch/w3-sound-deep-parity/edges_and_echo_proof.json`):**
JavaScript stores `trimStart`/`trimEnd` as IEEE-754 `f64` (e.g., `0.7_f64 = 0.69999999999999996`, `0.7_f64 * 32000 = 22400.0`). Storing it as `f32` truncates to `0.699999988079071`, so `(0.7_f32 as f64) * 32000 = 22399.9996`, shifting `trim_end_seconds` / `slice_index` by **1 sample** (`22399` instead of `22400`). On partial `Fade out` (whose gain jumps from `0.0` back to `1.0` at `t >= trim_end_seconds`), that 1-sample error creates a **`0.50` right-edge sample spike** (`0.0` vs `0.50`)!

### 2. Reference TurboWarp Spec (`reference/scratch-gui/src/containers/sound-editor.jsx:36-41, 194-210, 234-269`)
All trim fractions (`trimStart`, `trimEnd`, `playhead`) are JS `Number` (`f64`):
- `sliceIndex = Math.floor(fraction * samples.length)` in `f64`
- `adjustedTrimStart = (trimStart * originalLen) / newLen` in `f64`
- `trimStartSeconds = trimStart * duration` in `f64`
- `AudioSelector` computes pointer fractions as `(clientX - rect.left) / rect.width` in `f64`.

### 3. Proposed Fix
1. **`crates/rw-sound/src/editor/mod.rs`:**
   - Change `UndoItem::{trim_start, trim_end}`, `Drag::{NewSelection::initial, StartHandle::initial_start, EndHandle::initial_end}`, and `Editor::{trim_start, trim_end, playhead}` from `f32` to `f64`.
   - Change `set_trim(&mut self, start: f64, end: f64)`, `drag_new_selection`, `drag_start_handle`, `drag_end_handle`, `format_duration`, `too_loud`, `slice_index` to take/return `f64`.
   - In `handle_pointer` (`mod.rs:1184-1247`), compute pointer fractions in `f64`:
     ```rust
     let fraction = (f64::from(pos.x - inner.left()) / f64::from(inner.width())).clamp(0.0, 1.0);
     // and drag delta:
     let delta = f64::from(pos.x - press_x) / f64::from(width);
     ```
   - In `paste` (`mod.rs:1032-1054`) and `apply_effect` (`mod.rs:1100-1112`), remove the `as f32` truncation casts — keep `adjusted_start`/`adjusted_end`/`adjusted_trim_start`/`adjusted_trim_end` directly in `f64`.
   - Cast to `f32` **only** at pixel-drawing boundaries (`draw_waveform` lines 1648-1649, 1722, and `handle_hit` lines 1266-1267):
     ```rust
     let x0 = inner.left() + (start * f64::from(inner.width())) as f32;
     let x1 = inner.left() + (end * f64::from(inner.width())) as f32;
     ```
2. **`crates/rw-sound/src/player.rs`:**
   - Change `Player::play(&mut self, buffer: &AudioBuffer, trim_start: f64, trim_end: f64)` and `Player::poll(&mut self) -> Option<f64>` (plus internal `Playback::{trim_start, trim_end}` fields) to `f64`.
3. Update any callers of `set_trim` in `crates/rw-sound/src/editor/mod.rs` tests and `crates/rw-app/src/lib.rs` (if any pass `f32` literals, pass `f64`).

### 4. Verification Criteria
- Unit test in `crates/rw-sound/src/editor/mod.rs`: `set_trim(0.3, 0.7)` on a 32000-sample 16 kHz buffer produces `slice_index(0.7, 32000) == 22400` (not `22399`) and partial `Fade out` produces `0.0` difference at index `22399` and `22400` vs reference.
- `test_edges_and_echo44k.mjs` partial-selection `Fade out` / `Fade in` / `Mute` / `Louder` / `Softer` / `Reverse`: **`maxAbsDiff < 1e-4`** (0.50 right-edge spike completely eliminated).

---

## Item 3: `submit_new_samples` Empty/0-Rate Guard & `audio.rs` Div-by-0 / OOM Guards

### 1. Current Buggy Code
1. **`crates/rw-sound/src/audio.rs:33-42` (`chunk_levels`):**
   ```rust
   pub fn chunk_levels(&self, chunk_size: usize) -> Vec<f32> {
       let mut out = Vec::with_capacity(self.samples.len().div_ceil(chunk_size.max(1)));
       let mut i = 0;
       while i < self.samples.len() {
           let end = (i + chunk_size).min(self.samples.len());
           out.push(rms(&self.samples, i, end, 0.55));
           i += chunk_size; // <-- BUG: infinite loop + OOM when chunk_size == 0 and !samples.is_empty()!
       }
       out
   }
   ```
2. **`crates/rw-sound/src/audio.rs:48-65` (`resample_to`):**
   ```rust
   pub fn resample_to(&self, new_rate: u32) -> Self {
       if new_rate == 0 {
           return Self::new(Vec::new(), new_rate);
       }
       let ratio = new_rate as f64 / self.sample_rate as f64; // <-- BUG: self.sample_rate == 0 => ratio = inf!
       let new_len = (ratio * self.samples.len() as f64) as u32 as usize; // <-- BUG: inf as u32 == u32::MAX (4.29B) => 16 GB OOM panic!
       let mut out = Vec::with_capacity(new_len);
   ```
3. **`crates/rw-sound/src/editor/mod.rs:855-896` (`submit_new_samples`):**
   - Returns `()` instead of `bool`.
   - Never guards `samples.is_empty()` or `rate == 0` (either before or after `downsample_if_needed()`).
   - Unconditionally pushes to `undo_stack`, overwrites `loaded.buffer`, pushes `(samples.len(), rate)` to `pending_edits`, and fires `Command::UpdateSoundBuffer` with an empty `Vec<f32>` or `0` sample rate!
   - Proven in `scratch/w3-fuzz-panic-audit/fuzz_report_2.json`: on 1-sample or 2-sample WAVs (`wav_1_sample_exact`, `wav_2_samples_exact`), applying `Faster` (or `delete_selection` / extreme downsample) yields 0 samples, causing JS `web/assets.js:235` to throw `Error: All sound channels must have the same positive length` and permanently desyncing `pending_edits`!
4. **`crates/rw-sound/src/effects.rs:64-97` (`Plan::new`):**
   - For `Effect::Faster`, `sample_count` shrinks by `speed_factor = 2^(2/12)` (~1.1225). For a 1-sample sound, `(1.0 / 1.1225).floor()` or `round()` can become `0` if not clamped/checked (`plan.sample_count == 0`).

### 2. Reference TurboWarp Spec (`reference/scratch-gui/src/containers/sound-editor.jsx:144-170`)
```js
submitNewSamples (samples, sampleRate, skipUndo) {
    return downsampleIfNeeded({samples, sampleRate}, resampleBufferToRate)
        .then(({samples: newSamples, sampleRate: newSampleRate}) => {
            ...
            this.props.vm.updateSoundBuffer(this.props.soundIndex, audioBuffer, soundBuffer);
            ...
            return true;
        })
        .catch(e => {
            log.error(`Encountered error while trying to encode sound update: ${e.message}`);
            return false;
        });
}
```
In TurboWarp, `AudioContext.createBuffer(1, 0, rate)` and `OfflineAudioContext(1, 0, rate)` throw `NotSupportedError`, which is caught cleanly and returns `false` — undo stack is NOT mutated, `trimStart`/`trimEnd` are NOT updated, and `play()` is NOT called.

### 3. Proposed Fix
1. **`crates/rw-sound/src/audio.rs:33-65`:**
   ```rust
   /// Upper bound matching ~4x SOUND_BYTE_LIMIT samples (prevents hostile-rate OOM).
   const MAX_RESAMPLE_SAMPLES: usize = SOUND_BYTE_LIMIT * 2;

   pub fn chunk_levels(&self, chunk_size: usize) -> Vec<f32> {
       if chunk_size == 0 || self.samples.is_empty() {
           return Vec::new();
       }
       let mut out = Vec::with_capacity(self.samples.len().div_ceil(chunk_size));
       let mut i = 0;
       while i < self.samples.len() {
           let end = (i + chunk_size).min(self.samples.len());
           out.push(rms(&self.samples, i, end, 0.55));
           i += chunk_size;
       }
       out
   }

   pub fn resample_to(&self, new_rate: u32) -> Self {
       if new_rate == 0 || self.sample_rate == 0 || self.samples.is_empty() {
           return Self::new(Vec::new(), new_rate);
       }
       if new_rate == self.sample_rate {
           return self.clone();
       }
       let ratio = f64::from(new_rate) / f64::from(self.sample_rate);
       let new_len_f = ratio * self.samples.len() as f64;
       if !new_len_f.is_finite() || new_len_f <= 0.0 || new_len_f > MAX_RESAMPLE_SAMPLES as f64 {
           return Self::new(Vec::new(), new_rate);
       }
       let new_len = new_len_f as usize;
       if new_len == 0 {
           return Self::new(Vec::new(), new_rate);
       }
       let mut out = Vec::with_capacity(new_len);
       let last = self.samples.len() - 1;
       for i in 0..new_len {
           let pos = i as f64 / ratio;
           let idx = (pos.floor() as usize).min(last);
           let next = (idx + 1).min(last);
           let frac = (pos - idx as f64) as f32;
           let a = self.samples[idx];
           let b = self.samples[next];
           out.push(a + (b - a) * frac);
       }
       Self::new(out, new_rate)
   }
   ```
   Also guard `AudioBuffer::downsample_if_needed` (`audio.rs:76-94`): if `self.sample_rate == 0 || self.samples.is_empty()`, return `self.clone()` early without dividing by `sample_rate`.

2. **`crates/rw-sound/src/effects.rs`:**
   - In `apply(effect, buffer, trim_start, trim_end)`: guard `if buffer.samples.is_empty() || buffer.sample_rate == 0 { return buffer.clone(); }` (or return early when `plan.sample_count == 0`).

3. **`crates/rw-sound/src/editor/mod.rs:855-896` (`submit_new_samples`):**
   - Change signature to `fn submit_new_samples(&mut self, samples: Vec<f32>, rate: u32, skip_undo: bool, runtime: &mut dyn Runtime) -> bool`.
   - At top of `submit_new_samples`:
     ```rust
     if samples.is_empty() || rate == 0 {
         return false;
     }
     let Some(loaded) = self.loaded.as_mut() else {
         return false;
     };
     let buffer = AudioBuffer::new(samples, rate).downsample_if_needed();
     if buffer.samples.is_empty() || buffer.sample_rate == 0 {
         return false;
     }
     ```
   - Only after the guard passes: push to `undo_stack` (if `!skip_undo`), clear `redo_stack`, update `loaded.buffer`/`loaded.levels`/`loaded.waveform`/`loaded.channels = 1`/`loaded.size`, push `(len, rate)` to `pending_edits`, call `runtime.send(...)`, and return `true`.
   - Update all 5 callers (`apply_effect` `:1100`, `paste` `:1028`, `delete_selection` `:1076`, `undo` `:957`, `redo` `:975`): if `!self.submit_new_samples(...)`, do NOT update `trim_start`/`trim_end` and do NOT call `self.play()`! (And for `undo`/`redo`, pop stack only after verifying non-empty/valid rate, or restore stack entry on `false`.)

### 4. Verification Criteria
- New unit tests in `crates/rw-sound/src/audio.rs`:
  - `chunk_levels(0)` on non-empty buffer returns `vec![]` immediately (no hang/OOM).
  - `resample_to(44100)` when `self.sample_rate == 0` returns empty buffer (no `u32::MAX` OOM panic).
  - `resample_to(u32::MAX)` on large buffer returns empty buffer cleanly (no OOM).
  - `downsample_if_needed()` on 0-rate / empty buffer does not panic or divide by zero.
- New unit tests in `crates/rw-sound/src/editor/mod.rs`:
  - `submit_new_samples(vec![], 16000, ...)` and `submit_new_samples(vec![0.1], 0, ...)` return `false`, leave `undo_stack`, `loaded.buffer`, and `pending_edits` unchanged, and send zero runtime commands.
  - Applying `Faster` / `Delete` to a 1-sample or 2-sample sound never throws in JS `updateSoundBuffer` and leaves editor state consistent (`pending_edits` empty after update).

---

## Item 4: Preserve Raw `.mp3`/`.wav` Bytes in `uploadSound`

### 1. Current Buggy Code (`web/asset-actions.js:35-53, 97-102`)
```js
// web/asset-actions.js:45-47
const dot = file.name.lastIndexOf('.');
const name = dot > 0 ? file.name.slice(0, dot) : file.name;
const format = dot > 0 ? file.name.slice(dot + 1).toLowerCase() : '';
```
```js
// web/asset-actions.js:97-102
const uploadSound = () => picker('audio/*', async ({file, name}) => {
    const decoded = await vm.runtime.audioEngine.audioContext.decodeAudioData(await file.arrayBuffer());
    const channels = Array.from({length: decoded.numberOfChannels}, (_, i) => decoded.getChannelData(i));
    await assets.addSound({name, sampleRate: decoded.sampleRate, channels}, target());
}, 'Upload sound');
```
**Observed failures (`scratch/w3-sound-deep-parity/interaction_report.json:180-351`, `verify_batches.mjs:3894-3936`):**
1. Uploading `verify_clip.mp3` (17,179 B) decodes and re-encodes as `dataFormat: 'wav'` (32,044 B).
2. Uploading 48 kHz stereo `.wav` (192,044 B) decodes & re-encodes at 16 kHz (64,044 B), losing original WAV bytes.
3. Uploading IMA-ADPCM `.wav` (`adpcm_clip.wav`) fails `decodeAudioData` in Chromium (`EncodingError: Unable to decode audio data`), whereas TurboWarp passes raw bytes to `vm.addSound` (which uses `scratch-audio`'s built-in ADPCM decoder).
4. Multi-dot filenames like `my.cool.clip.mp3` become `"my.cool.clip"` instead of `"my"` (first-dot rule in `file-uploader.js:14-18`).
5. `accept` attribute is `'audio/*'` instead of `'.wav, .mp3, .ogg, .flac, .aac, .m4a'`.
6. Uses `vm.runtime.audioEngine.audioContext` instead of the dedicated Sound Editor `AudioContext` (fails if Stage Pause suspended VM context).

### 2. Reference TurboWarp Spec
- **`reference/scratch-gui/src/containers/sound-tab.jsx:237`:**
  `fileAccept: '.wav, .mp3, .ogg, .flac, .aac, .m4a'`
- **`reference/scratch-gui/src/lib/file-uploader.js:14-18`:**
  ```js
  const extractFileName = nameExt => nameExt.split('.', 1)[0];
  ```
- **`reference/scratch-gui/src/lib/file-uploader.js:205-236` (`soundUpload`):**
  ```js
  switch (fileType) {
  case 'audio/mp3':
  case 'audio/mpeg':
      soundFormat = storage.DataFormat.MP3; // 'mp3'
      break;
  case 'audio/wav':
  case 'audio/wave':
  case 'audio/x-wav':
  case 'audio/x-pn-wav':
      soundFormat = storage.DataFormat.WAV; // 'wav'
      break;
  default:
      // Non-WAV/MP3 (ogg, flac, aac, m4a): decode via SharedAudioContext and encode WAV
      return convertAudioToWav(fileData)
          .then(wavData => addSound(wavData, storage.DataFormat.WAV));
  }
  return addSound(new Uint8Array(fileData), soundFormat);
  ```
  Where `addSound(uint8Array, dataFormat)` creates a VM storage asset directly from the raw bytes (`storage.createAsset(AssetType.Sound, dataFormat, uint8Array, null, true)`) and calls `vm.addSound({ assetId, md5: `${assetId}.${dataFormat}`, name, dataFormat, asset }, targetId)`.

### 3. Proposed Fix
1. **`web/asset-actions.js:45-47` (`picker`):**
   Keep `format` from the last extension (`lastIndexOf('.')`), and extract `name` at the **first dot** (matching `file-uploader.js:14-18`, with safe fallback if filename starts with `.`):
   ```js
   const firstDot = file.name.indexOf('.');
   const lastDot = file.name.lastIndexOf('.');
   const name = firstDot > 0 ? file.name.slice(0, firstDot) : file.name;
   const format = lastDot > 0 ? file.name.slice(lastDot + 1).toLowerCase() : '';
   ```
2. **`web/asset-actions.js:97-102` (`uploadSound`):**
   - Change `accept` to `'.wav, .mp3, .ogg, .flac, .aac, .m4a'`.
   - Pass `getEditorAudioContext` into `assetActionMethods(...)` (see Item 6).
   - Detect raw passthrough by MIME type (`file.type.toLowerCase()`), falling back to `format` when `file.type` is empty or `'application/octet-stream'`:
     ```js
     const MP3_TYPES = new Set(['audio/mp3', 'audio/mpeg']);
     const WAV_TYPES = new Set(['audio/wav', 'audio/wave', 'audio/x-wav', 'audio/x-pn-wav']);

     const uploadSound = () => picker('.wav, .mp3, .ogg, .flac, .aac, .m4a', async ({file, name, format}) => {
         const buffer = await file.arrayBuffer();
         const mime = (file.type || '').toLowerCase();
         let rawFormat = null;
         if (MP3_TYPES.has(mime) || (!mime && format === 'mp3')) {
             rawFormat = 'mp3';
         } else if (WAV_TYPES.has(mime) || (!mime && format === 'wav')) {
             rawFormat = 'wav';
         }
         if (rawFormat) {
             const data = new Uint8Array(buffer);
             const asset = vm.runtime.storage.createAsset(
                 vm.runtime.storage.AssetType.Sound,
                 rawFormat,
                 data,
                 null,
                 true
             );
             const md5 = `${asset.assetId}.${rawFormat}`;
             await vm.addSound({
                 assetId: asset.assetId,
                 md5,
                 name,
                 dataFormat: rawFormat,
                 asset
             }, target());
             return;
         }
         // OGG, FLAC, AAC, M4A, etc. -> decode via dedicated editor AudioContext and encode WAV
         const ctx = getEditorAudioContext();
         if (!ctx) throw new Error('AudioContext is not supported');
         const decoded = await ctx.decodeAudioData(buffer.slice(0));
         const channels = Array.from(
             {length: decoded.numberOfChannels},
             (_, i) => decoded.getChannelData(i)
         );
         await assets.addSound({name, sampleRate: decoded.sampleRate, channels}, target());
     }, 'Upload sound');
     ```
   - Note: `vm.addSound` accepts `{ assetId, md5, name, dataFormat, asset }` and automatically calls `loadSoundFromMessage` -> `scratch-audio`'s `decodeSoundPlayer` (which handles MP3, PCM WAV, and IMA-ADPCM WAV!) and updates `target.sprite.sounds`, triggering `TARGETS_UPDATE`. Verify in `web/assets.js` whether `assets.addRawSound(name, dataFormat, bytes, targetId)` helper is cleaner so `host-smoke.mjs` can unit-test it directly too.

### 4. Verification Criteria
- **`verify_batches.mjs` `runBatch8`:**
  - `mp3Preserved`: uploading `verify_clip.mp3` results in `sound.dataFormat === 'mp3'` and `sound.asset.data.byteLength === mp3Bytes.length`.
  - `adpcmSucceeded`: uploading `adpcm_clip.wav` (IMA-ADPCM) succeeds (`found === true`, zero console/host errors).
- Additional checks:
  - 48 kHz stereo `.wav` preserves exact original `byteLength` (`192044` B) and `dataFormat === 'wav'`.
  - `.ogg`/`.m4a` still decodes via editor `AudioContext` and saves as `'wav'`.
  - Multi-dot file `my.clip.v2.mp3` produces sound name `"my"`.
  - `<input type="file">` has `accept === '.wav, .mp3, .ogg, .flac, .aac, .m4a'`.

---

## Item 5: Full `sound_recorder.rs` UI + `editor-audio.js` Fixes + Auto-Select New Sound

### 1. Current Buggy Code
**A. `web/editor-audio.js`:**
- Line 5: `const rms = samples => Math.sqrt(samples.reduce((sum, sample) => sum + sample * sample, 0) / samples.length);` — **missing `/ 0.55` scaling and outer `Math.sqrt`**, and returns `NaN` on empty `samples`.
- Line 12: `const context = () => vm.runtime.audioEngine.audioContext;` — shares VM context instead of dedicated editor `AudioContext`.
- Line 101 (`stop()`): unconditionally calls `dispose()` even when `chunks.length === 0`! Because `RecordModal` stays on RecordingStep when `samples.length === 0`, clicking Record again throws `Error: The microphone is not ready` (`editor-audio.js:155`)! (Explicitly tested by `verify_batches.mjs:3978-3992` `noMicNotReadyError`!)
- Lines 108-109 (`stop()`):
  ```js
  let start = Math.max(2, (above[0] ?? 0) - 2) / chunks.length;
  let end = Math.min(chunks.length - 2, (above.at(-1) ?? 0) + 2) / chunks.length;
  ```
  **8× denominator bug**: `above` holds indices into `levels` (1024-sample chunks), while `chunks.length` counts 8192-sample `ScriptProcessorNode` buffers (`8192 / 1024 = 8`). Dividing by `chunks.length` inflates `start`/`end` by 8×!
- Line 117 (`encode`): default name is `name = 'recording'` instead of `'recording1'`.
- Lines 128-147 (`audition`): no `soundRecorder.stopPlayback` command, and `source.onended` clears `preview = null` without emitting `soundRecorderPlaybackEnded`, so the UI cannot toggle Stop -> Play or track playhead accurately.

**B. `crates/rw-gui/src/modals/sound_recorder.rs:1-76`:**
- Barebones egui controls (`ProgressBar`, `Slider`, plain `ui.button(...)`, hardcoded unlocalized English strings `"Try again"`, `"Trim start"`, `"Trim end"`, `"Re-record"`, `"Play"`, `"Save"`).
- No `Meter` (19 colored bars), no smooth `Waveform` (`440x150` live / `480x150` playback), no `52x52` red/coral circular Record button (`$red-primary` / `$red-tertiary` + pulsing outer ring), no `AudioTrimmer` drag handles or striped red trim masks, no icons (`icon--stop-recording.svg`, `icon--play.svg`, `icon--stop-playback.svg`, `icon--back.svg`, `icon--handle.svg` — all already exist in `assets/gui/components/`!).
- **Fails `verify_batches.mjs:3951-3976` `styledRecorderUi`** (`modalBodyHeight >= 200` and `recordCircleRedPx >= 500` inside body with `r > 210 && g < 120 && b < 110`).

**C. Auto-select new sound (`crates/rw-gui/src/asset_list.rs:165-178`, `crates/rw-sound/src/editor/mod.rs:521-528`, `crates/rw-app/src/lib.rs`):**
- Only `duplicateSound` updates `selected = index + 1` (`asset_list.rs:440-441`).
- Saving a recording, uploading a sound, adding from Library, or Surprise sound all leave `selected` unchanged at index `0` instead of selecting the newly appended sound (`scratch/w3-sound-workflow-e2e/report_edge_cases.json:123-124`: `autoSelectedNewSound: false` vs TW `true`)!
- **Important TurboWarp exception (empirically verified in `w3-sound-workflow-e2e`):** `Copy to New` does **NOT** auto-select the new sound in TurboWarp (`reference/scratch-gui/src/containers/sound-editor.jsx:333-338` calls `encodeAndAddSoundToVM(...)` directly without invoking `sound-tab.jsx`'s `handleNewSound`). RustWarp MUST match TurboWarp exactly: auto-select on **Library, Surprise, Upload, Record** (`sounds.len() - 1`) and **Duplicate** (`index + 1`), and keep the current selection unchanged on **Copy to New**!

### 2. Reference TurboWarp Spec
**A. Audio math (`reference/scratch-gui/src/lib/audio/audio-util.js:5-40`, `audio-recorder.js:85-120`):**
- `computeRMS(samples, scaling = 0.55)`:
  ```js
  if (!samples || samples.length === 0) return 0;
  let sum = 0;
  for (let i = 0; i < samples.length; i++) sum += samples[i] * samples[i];
  const rms = Math.sqrt(sum / samples.length);
  return Math.sqrt(rms / scaling); // scaling = 0.55
  ```
- Auto-trim in `stop()`:
  ```js
  const levels = [];
  for (let i = 0; i < samples.length; i += 1024) {
      levels.push(computeRMS(samples.subarray(i, i + 1024), 0.55));
  }
  const threshold = Math.max(...levels) * 0.1;
  const above = levels.flatMap((v, i) => (v > threshold ? [i] : []));
  let trimStart = 0;
  let trimEnd = 1;
  if (levels.length > 0 && above.length > 0) {
      trimStart = Math.max(2, above[0] - 2) / levels.length;
      trimEnd = Math.min(levels.length - 2, above[above.length - 1] + 2) / levels.length;
      if (trimStart >= trimEnd || trimStart < 0 || trimEnd > 1) {
          trimStart = 0;
          trimEnd = 1;
      }
  }
  ```
- Default saved sound name (`reference/scratch-gui/src/containers/record-modal.jsx:75`): `'recording1'`.
- `AudioRecorder.stop()` does NOT dispose the mic stream when `samples.length === 0` (`containers/record-modal.jsx:45-49` only transitions to `PlaybackStep` — unmounting `RecordingStep` and calling `dispose()` — when `samples.length > 0`).

**B. Record Modal UI (`reference/scratch-gui/src/components/record-modal/{record-modal.css, recording-step.jsx, playback-step.jsx}`, `meter/{meter.jsx, meter.css}`, `audio-trimmer/{audio-trimmer.jsx, audio-trimmer.css}`):**
- Modal width: **`600.0` px** (`ModalSpec::new(..., title).width(600.0)`), body padding **`24.0` top/bottom × `36.0` left/right** (`1.5rem 2.25rem`), background `theme.ui_modal_background`.
- **Visualization row (`height: 180.0` px):**
  - **RecordingStep only — Left Meter box (`width: 28.0`, `height: 180.0`, `margin_right: 5.0` [flipped in RTL]):**
    - Fill `theme.ui_primary`, stroke `1.0` `theme.ui_black_transparent`, radius `5.0`, inner padding `3.0` (`20×172` meter area).
    - `Meter`: `n_bars = 19`, `bar_spacing = 2.5`, `bar_rounding = 3.0`, `bar_height = (172.0 - 2.5 * 20.0) / 19.0`.
    - Bars from bottom (0) to top (18):
      - `0..11` (11 green): `rgb(171, 220, 170)` (`#ABDCAA`)
      - `11..16` (5 yellow): `rgb(251, 219, 130)` (`#FBDB82`)
      - `16..19` (3 red): `rgb(251, 194, 142)` (`#FBC28E`)
    - Top-down dimming mask: `n_unlit = 19 - (level.clamp(0.0, 1.0) * 19.0).floor() as usize`, height `= (n_unlit as f32 / 19.0) * 172.0` from top, filled with `theme.ui_primary` at `0.75` opacity.
  - **Waveform box (`flex: 1`, `height: 180.0`):**
    - Fill `theme.ui_primary`, stroke `1.0` `theme.ui_black_transparent`, radius `5.0`, inner padding `3.0`.
    - **RecordingStep:**
      - If `error.is_some()`: centered error message + styled retry button.
      - Else if `recording`: render live smooth `Waveform` (`440×150` viewBox, centered vertically in waveform box) from accumulated `live_levels` (capped/sampled cleanly).
      - Else if `!ready`: centered help text (`"↖️ "` / RTL `"↗️ "` + `t("gui.recordingStep.permission", "We need your permission to use your microphone")`), color `rgb(167, 170, 181)`, `15.2px` (`0.95rem`), Medium.
      - Else (`ready && !recording`): centered help text `t("gui.recordingStep.beginRecord", "Begin recording by clicking the button below")`, color `rgb(167, 170, 181)`.
    - **PlaybackStep:**
      - Render smooth `Waveform` (`480×150` viewBox) from `levels`.
      - Render `AudioTrimmer` overlay inside waveform box:
        - Left trim mask `[0, trim_start]` and right trim mask `[trim_end, 1]`: 45° diagonal stripes alternating `theme.red_primary` and `theme.red_tertiary` at `0.5` alpha, inner border `1px solid theme.red_tertiary`.
        - Vertical `2px` trim lines at `x0` and `x1` in `theme.red_primary`.
        - Draggable top & bottom handles (`icon--handle.svg` recolored to `theme.red_primary`, `30×30` protruding above/below waveform box like SoundEditor, `MIN_LENGTH = 0.01`, clamped `[0.0, trim_end - 0.01]` and `[trim_start + 0.01, 1.0]`, stopping playback on drag start).
        - Playhead `1px` vertical line in `theme.looks_secondary` while `playing`.
- **Main button row (`margin_top: 15.0`, centered):**
  - **RecordingStep (idle):**
    - `52×52` interactive circle button:
      - Outer level halo circle: center `(cx, cy)`, radius `27.0 + level.clamp(0.0, 1.0) * 5.0`, fill `theme.red_primary` at `0.2` alpha (when `ready`).
      - Main circle: radius `25.0`, fill `theme.red_primary` (`rgb(255, 102, 25)`), stroke `1.0` `theme.red_tertiary` (`rgb(230, 77, 0)`). Note: when `!ready`, draw at `0.25` opacity and disable click (`Sense::hover()`).
    - Below button (`margin_top: 10px`): label `t("gui.recordingStep.record", "Record")` in `theme.red_primary`, `15.2px` (`0.95rem`).
  - **RecordingStep (recording):**
    - `52×52` button displaying `assets/gui/components/record-modal/icon--stop-recording.svg` + label `t("gui.recordingStep.stop", "Stop recording")` in `theme.red_primary`.
  - **PlaybackStep:**
    - `52×52` button displaying `icon--stop-playback.svg` (if `playing`) or `icon--play.svg` (recolored to `theme.looks_secondary`), plus label `t("gui.playbackStep.stopMsg", "Stop")` or `t("gui.playbackStep.playMsg", "Play")` in `theme.looks_secondary`.
- **Bottom button row (PlaybackStep only, `margin_top: 16px`, space-between):**
  - **Left:** Re-record button (`white`/`theme.ui_white` fill, `1px` `theme.ui_black_transparent` border, radius `4px`, padding `12px 16px`, `icon--back.svg` flipped in RTL + `t("gui.playbackStep.reRecordMsg", "Re-record")`, text `theme.looks_secondary`, `13.6px` bold).
  - **Right:** Save button (`theme.looks_secondary` fill, white text, radius `4px`, padding `12px 16px`, disabled while `encoding`, text `t("gui.playbackStep.saveMsg", "Save")` or `t("gui.playbackStep.loadingMsg", "Loading...")`).
- **Auto-select new sound (`reference/scratch-gui/src/containers/sound-tab.jsx:106-113` & `sound-editor.jsx:333-338`):**
  `handleNewSound()` selects `Math.max(sounds.length - 1, 0)` whenever a new sound is added via **Record, Upload, Library, or Surprise** (and Duplicate selects `index + 1`), whereas **Copy to New** (`sound-editor.jsx:333-338`) calls `encodeAndAddSoundToVM` directly and does **NOT** change the selected sound index.

### 3. Proposed Fix
1. **`web/editor-audio.js`:**
   - Replace `rms` (`line 5`) with TurboWarp `computeRMS(samples, scaling = 0.55)`:
     ```js
     const computeRMS = (samples, scaling = 0.55) => {
         if (!samples || samples.length === 0) return 0;
         let sum = 0;
         for (let i = 0; i < samples.length; i++) sum += samples[i] * samples[i];
         const rms = Math.sqrt(sum / samples.length);
         return Math.sqrt(rms / scaling);
     };
     ```
   - Use `getEditorAudioContext()` (Item 6) instead of `vm.runtime.audioEngine.audioContext`.
   - In `onaudioprocess` (`line 72`): emit `level: computeRMS(input, 0.55)`.
   - In `stop()` (`lines 97-115`):
     ```js
     if (!recorder) return;
     const {chunks, sampleRate} = recorder;
     recorder.recording = false;
     if (chunks.length === 0) {
         // Keep mic stream & processor alive so user can click Record again without "microphone is not ready"!
         emit({
             type: 'soundRecorderStopped',
             samples: [],
             sample_rate: sampleRate,
             levels: [],
             trim_start: 0,
             trim_end: 1
         });
         return;
     }
     dispose(); // Now transitioning to PlaybackStep -> release mic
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
     const maxLevel = levels.reduce((m, v) => (v > m ? v : m), 0);
     const threshold = maxLevel * 0.1;
     const above = levels.flatMap((v, i) => (v > threshold ? [i] : []));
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
     recorded = {samples, sampleRate};
     emit({
         type: 'soundRecorderStopped',
         samples: Array.from(samples),
         sample_rate: sampleRate,
         levels,
         trim_start: start,
         trim_end: end
     });
     ```
   - In `encode` (`line 117`): change default `name = 'recording1'`.
   - In `audition` (`lines 128-147`): stop any prior `preview`, add `soundRecorder.stopPlayback` command, and in `source.onended` emit `{ type: 'soundRecorderPlaybackEnded' }` when the ended source is still the current `preview`!
2. **`crates/rw-core/src/modals.rs` & `crates/rw-core/src/lib.rs`:**
   - Extend `SoundRecorderModal` with `pub live_levels: Vec<f32>`, `pub playing: bool`, `pub playhead: Option<f64>`, `pub playback_started_at: Option<f64>`, `pub encoding: bool`, and change `trim_start: f64`, `trim_end: f64` (default `0.0`, `1.0`).
   - Add `Event::SoundRecorderPlaybackEnded` (handled in `AppState::apply` to clear `playing = false; playhead = None;`).
   - On `Event::SoundRecorderLevel { level }`: if `modal.recording`, push `level` to `modal.live_levels` (keep last e.g. 440 or all samples for `Waveform::from_levels`).
   - On `Event::SoundRecorderStopped`: if `levels.is_empty()` (0 chunks), set `recording = false; live_levels.clear(); has_samples = false;` (stay on RecordingStep with `ready = true`!).
   - On `soundRecorder.reRecord` (click Re-record): reset `has_samples = false; levels.clear(); live_levels.clear(); playing = false; playhead = None; ready = false;`, call `soundRecorder.stopPlayback` + `soundRecorder.listen`.
3. **`crates/rw-gui/src/modals/sound_recorder.rs`:**
   - Reimplement full TurboWarp `RecordModal` UI using `ModalSpec::new("sound_recorder", title).width(600.0)` and explicit layout geometry matching `record-modal.css` (`24×36` body padding, `180px` visualization row with `28px` 19-bar `Meter` + smooth `Waveform` + `AudioTrimmer` handles/striped masks, `52×52` `$red-primary`/`$red-tertiary` circular Record button + outer level halo, Play/Stop button, Re-record + Save footer row, all localized with `rw_i18n::t` and RTL-aware).
   - Note: `crates/rw-sound/src/waveform.rs` `Waveform::from_levels(levels, 440.0, 150.0)` / `(levels, 480.0, 150.0)` can either be imported (if `rw-gui` adds `rw-sound` dependency — check for circular dep: `rw-sound` depends only on `rw-core`, `rw-bridge`, `rw-i18n`, `rw-theme`, NOT `rw-gui`, so `rw-gui -> rw-sound` is acyclic!) OR the waveform path/SVG helper can be shared cleanly.
4. **Auto-select newly added sound (`crates/rw-sound/src/editor/mod.rs:521-528`, `crates/rw-gui/src/asset_list.rs:165-178`, `crates/rw-app/src/lib.rs`):**
   - Track `pending_copy_to_new: bool` (set in `Editor::copy_to_new`, cleared when `target.sounds.len()` increases) OR explicitly flag `auto_select_new_sound: bool` on **Library, Surprise, Upload, and Record** actions (leaving **Duplicate** selecting `index + 1` and **Copy to New** keeping the current selection unchanged!).
   - Specifically: when `Event::TargetsUpdate` arrives for the **same** `editing_target` (not after `ProjectLoaded`) with `target.sounds.len() > prev_sound_count`:
     - If triggered by **Library, Surprise, Upload, or Record** (and NOT `duplicate` or `copy_to_new`), select `target.sounds.len() - 1` (matching `sound-tab.jsx:106-113` `handleNewSound`).
     - If triggered by **Copy to New**, keep `self.selected` unchanged (matching `sound-editor.jsx:333-338`!).
     - If triggered by **Duplicate**, select `index + 1` (existing behavior).
   - Guard against `ProjectLoaded` / sprite switch: reset `prev_sound_count = None` and any pending flags on `ProjectLoaded` and sprite switch so initial load always selects index `0`.

### 4. Verification Criteria
- **`verify_batches.mjs` `runBatch8`:**
  - `styledRecorderUi`: `modalBodyWhite.bbox.h >= 200` and `recordCircleRedPx >= 500` (`r > 210 && g < 120 && b < 110`) inside modal body below `y=158`.
  - `noMicNotReadyError`: `soundRecorder.start` -> immediate `soundRecorder.stop` (0 chunks) -> `soundRecorder.start` produces zero `microphone is not ready` errors.
- Additional checks:
  - Recording with synthetic audio saves a sound named `'recording1'` (not `'recording'`), auto-selects it in Sound Editor, and trims using `levels.length` (no 8× overshoot).
  - `computeRMS` matches `Math.sqrt(Math.sqrt(meanSq) / 0.55)` on both live meter and `levels` array.
  - Upload Sound, Library Sound, Surprise Sound, and Record Save auto-select the newly added sound (`selected === sounds.length - 1`), Duplicate selects `index + 1`, and **Copy to New** keeps the currently selected sound index unchanged (exact TurboWarp parity).

---

## Item 6: Dedicated Sound Editor `AudioContext`

### 1. Current Buggy Code
- `crates/rw-sound/src/player.rs:52-60, 185-193`:
  ```rust
  fn shared_vm_audio_context() -> Option<AudioContext> {
      let window = web_sys::window()?;
      let vm = Reflect::get(&window, &JsValue::from_str("vm")).ok()?;
      let runtime = Reflect::get(&vm, &JsValue::from_str("runtime")).ok()?;
      let engine = Reflect::get(&runtime, &JsValue::from_str("audioEngine")).ok()?;
      let context = Reflect::get(&engine, &JsValue::from_str("audioContext")).ok()?;
      context.dyn_into::<AudioContext>().ok()
  }
  ```
- `web/editor-audio.js:12`: `const context = () => vm.runtime.audioEngine.audioContext;`
- `web/asset-actions.js:98`: `vm.runtime.audioEngine.audioContext.decodeAudioData(...)`
- `web/addons/upstream/addons/debugger/module.js:114, 131, 436-440`: Stage Pause addon calls `audioContext.suspend()` on `vm.runtime.audioEngine.audioContext` and monkey-patches its `.resume()` to a no-op while paused!

**Observed failure (`scratch/w3-stage-audio-runtime/results/audio-suite-results.json`, `targeted-probes.json:392-529`):**
When the Stage Pause addon pauses the stage, `vm.runtime.audioEngine.audioContext` is suspended and `.resume()` is blocked. Because RustWarp's Sound Editor `Player` and `editor-audio.js` reuse that exact `AudioContext`, pressing Play in the Sound Editor while the stage is paused produces **silent playback with `ctxTimeDelta === 0`** (playhead frozen until wall-clock fallback aborts)!

### 2. Reference TurboWarp Spec (`reference/scratch-gui/src/lib/audio/shared-audio-context.js:1-35`)
TurboWarp creates a **separate, dedicated singleton `SharedAudioContext`** (`window.AudioContext || window.webkitAudioContext`) unlocked by `StartAudioContext(AUDIO_CONTEXT)` on user gesture, completely independent from `vm.runtime.audioEngine.audioContext`.
- `AudioBufferPlayer` (`audio-buffer-player.js:16`), `AudioRecorder` (`audio-recorder.js:12`), and `convertAudioToWav` (`tw-convert-audio-wav.js:4`) ALL use `new SharedAudioContext()`, NEVER `vm.runtime.audioEngine.audioContext`.
- Therefore pausing the stage ONLY suspends `vm.runtime.audioEngine.audioContext`, while the Sound Editor & Sound Recorder continue playing and recording normally!

### 3. Proposed Fix
1. **Create dedicated editor `AudioContext` singleton in JS (`web/editor-audio.js` + `web/host.js`):**
   - In `web/editor-audio.js` (or exported helper `createEditorAudioContext()`):
     ```js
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
     ```
   - In `web/host.js:221-236` (`unlockAudio`): unlock **both** `vm.runtime.audioEngine?.audioContext` AND `getEditorAudioContext()` on capture-phase `pointerdown`/`mousedown`/`touchstart`/`keydown` gestures.
   - Expose `getEditorAudioContext` on `window.rustwarpHost` (e.g., `host.getEditorAudioContext = getEditorAudioContext`).
   - In `web/editor-audio.js`: replace `const context = () => vm.runtime.audioEngine.audioContext;` with `const context = () => getEditorAudioContext();` (and guard `if (!audio) throw new Error('AudioContext is not supported');`).
   - In `web/asset-actions.js`: use `getEditorAudioContext()` for non-WAV/MP3 `decodeAudioData` fallback (Item 4).
2. **`crates/rw-sound/src/player.rs:52-60, 185-193`:**
   - Replace `shared_vm_audio_context()` with `shared_editor_audio_context()`:
     ```rust
     fn shared_editor_audio_context() -> Option<AudioContext> {
         let window = web_sys::window()?;
         let host = Reflect::get(&window, &JsValue::from_str("rustwarpHost")).ok()?;
         let getter = Reflect::get(&host, &JsValue::from_str("getEditorAudioContext")).ok()?;
         if let Some(func) = getter.dyn_ref::<js_sys::Function>() {
             if let Ok(ctx) = func.call0(&host) {
                 if let Ok(ac) = ctx.dyn_into::<AudioContext>() {
                     return Some(ac);
                 }
             }
         }
         None
     }
     ```
   - In `Player::play` (`player.rs:52-60`), if `self.context` is `None`, call `shared_editor_audio_context()` (or fallback `AudioContext::new().ok()` if running standalone without `rustwarpHost`) — **NEVER** read `vm.runtime.audioEngine.audioContext`!
   - Also keep `let _ = context.resume();` before `source.start_with_when_and_grain_offset_and_grain_duration(...)`.
3. **Null-guard Pause addon (`web/addons/upstream/addons/debugger/module.js:114, 131, 336`):**
   - Guard `const audioContext = vm.runtime.audioEngine?.audioContext; if (!audioContext) return;` (and around `setPaused` / `audioContext.suspend()` / `audioContext.resume()`) so browsers without `AudioContext` don't throw `TypeError: Cannot read properties of undefined (reading 'audioContext')` (`targeted-probes.json:534-547`).

### 4. Verification Criteria
- Activate Stage Pause addon -> pause stage -> switch to Sounds tab -> click Play in Sound Editor:
  - `vm.runtime.audioEngine.audioContext.state === 'suspended'`
  - `window.rustwarpHost.getEditorAudioContext() !== vm.runtime.audioEngine.audioContext`
  - Editor `AudioContext.state === 'running'` and `currentTime` advances (`ctxTimeDelta > 0.1s`) while stage remains paused!
  - Sound Recorder audition also plays cleanly while stage is paused.

---

## Item 7: `"Sound editor is not supported"` State When No `AudioContext`

### 1. Current Buggy Behavior
- `web/host.js:212-239`: If `new AudioEngine()` throws (e.g., browser blocks/lacks `AudioContext`), `vm.runtime.audioEngine` stays `undefined`, `reportError('Audio engine', err)` logs an error, and Rust UI is never notified.
- Opening the Sounds tab triggers `getSoundBuffer` -> throws `Missing audio buffer for index 0` (`web/assets.js`), renders a blank editor area, and leaves the bottom Sounds action menu enabled (clicking Upload/Record/etc. crashes).
- Confirmed in `scratch/w3-stage-audio-runtime/results/targeted-probes.json:531-548`.

### 2. Reference TurboWarp Spec
- **`reference/scratch-gui/src/containers/sound-tab.jsx:191, 229, 253, 264-270`:**
  ```jsx
  const isSupported = !!(vm.runtime.audioEngine && new SharedAudioContext());
  ...
  buttons={isSupported ? [ ... ] : []}
  ...
  {sprite.sounds && sprite.sounds[selectedSoundIndex] ? (
      isSupported ? (
          <SoundEditor soundIndex={selectedSoundIndex} />
      ) : (
          <SoundEditorNotSupported />
      )
  ) : null}
  ```
- **`reference/scratch-gui/src/components/tw-sound-editor-not-supported/sound-editor-not-supported.jsx` & `.css`:**
  - Centered vertically & horizontally (`display: flex; align-items: center; justify-content: center; text-align: center; width: 100%; height: 100%; font-size: 1.5em` = `24px`, color `$text-primary`).
  - Message ID: `"tw.soundEditorNotSupported"`, default `"Sound editor is not supported in this browser."` (already present in `crates/rw-i18n` locale data!).

### 3. Proposed Fix
1. **`web/host.js:212-239`:**
   - Compute `const audioSupported = Boolean(vm.runtime.audioEngine && getEditorAudioContext());` after `AudioEngine` initialization (wrapping `AudioEngine` construction so failure doesn't throw unhandled errors).
   - Emit `{ type: 'audioSupportChanged', supported: audioSupported }` on init (and include `audio_supported` or emit right after `ready`).
   - In `web/editor-audio.js` `playSoundPreview`: guard `if (!vm.runtime.audioEngine || !getEditorAudioContext()) return;` cleanly.
   - In `web/assets.js` `getSoundBuffer`: guard `if (!vm.runtime.audioEngine) return;` cleanly instead of throwing uncaught errors if ever called.
2. **`crates/rw-core/src/lib.rs`:**
   - Add `pub audio_supported: bool` to `AppState` (default `true` so native/tests are unaffected).
   - Add `Event::AudioSupportChanged { supported: bool }` (serialized as `#[serde(rename = "audioSupportChanged")]`); in `AppState::apply`, set `self.audio_supported = supported`.
3. **`crates/rw-gui/src/asset_list.rs:395-408`:**
   - When `kind == AssetKind::Sounds && !state.audio_supported`, skip rendering the bottom `+` action menu button (`buttons={[]}` parity).
4. **`crates/rw-sound/src/editor/mod.rs:show` (`mod.rs:582-645`):**
   - If `!state.audio_supported`:
     - If the active target has a selected sound (`target.sounds.get(self.selected).is_some()`), do **NOT** send `Command::GetSoundBuffer`.
     - Instead paint the background (`theme.ui_white`) and render centered wrapped text `rw_i18n::t("tw.soundEditorNotSupported", "Sound editor is not supported in this browser.")` using `TextStyle::gui(24.0)` (1.5 × 16px) in `theme.text_primary` inside `editor_rect.shrink(16.0)`.
     - Return early cleanly.

### 4. Verification Criteria
- Launch Playwright with `window.AudioContext = undefined; window.webkitAudioContext = undefined;` (via `page.addInitScript`), switch to Sounds tab:
  - Zero uncaught `pageErrors` and zero `TypeError` from debugger/pause addon or `getSoundBuffer`.
  - `"Sound editor is not supported in this browser."` is visibly rendered centered in the Sound Editor pane.
  - Bottom Sounds `+` action menu button is hidden.

---

## Item 8: Stop `playSoundPreview` on `StopAll` / `loadProject`

### 1. Current Buggy Code
- `web/host.js:334-369` (`loadProject`): calls `vm.quit()` and clears state, but **never calls `audio.stopSoundPreview()`** (nor cancels an active recording).
- `web/host.js:491-494` (`commands.stopAll`):
  ```js
  stopAll() {
      stage.finishPress();
      vm.stopAll();
      // <-- BUG: never calls audio.stopSoundPreview()!
  },
  ```
- `web/editor-audio.js:36-41` (`stopSoundPreview`): stops the active `AudioBufferSourceNode` (`preview.stop()`), but never emits `{ type: 'soundPreviewEnded' }` so `state.modals.library.playing` can stay stuck on an item if stopped externally!
- Note ordering in `web/host.js`: `loadProject` is declared at line 334, while `const audio = audioMethods(...)` is declared at line 400.

**Observed failure (`scratch/w3-stage-audio-runtime/results/targeted-probes.json:442-461`):**
`previewLifecycle`: `afterStart: [id 2]`, `afterStopAll: [id 2]` (still playing!), `afterNewProject: [id 2]` (still playing!).

### 2. Reference TurboWarp Spec
- Clicking Stop All or loading a new project stops all active audio previews and cancels active audio operations so sound library previews never bleed across project loads or Stop All.

### 3. Proposed Fix
1. **`web/editor-audio.js:36-45` (`stopSoundPreview`):**
   ```js
   const stopSoundPreview = () => {
       if (!preview) return;
       const active = preview;
       preview = null;
       try { active.stop(); } catch { /* already ended */ }
       emit({type: 'soundPreviewEnded'});
   };
   ```
   (And in `source.onended` at line 55: `if (preview === source) { preview = null; emit({type: 'soundPreviewEnded'}); }` so stopping manually emits `soundPreviewEnded` once without double-firing.)
2. **`web/host.js:334-369, 400, 491-494`:**
   - Move `const audio = audioMethods(...)` above `loadProject` (or bind `let audio = null;` and call `audio?.stopSoundPreview(); audio?.['soundRecorder.cancel']?.();` inside `loadProject`).
   - In `loadProject` (at start, right beside `vm.quit()`):
     ```js
     audio?.stopSoundPreview();
     audio?.['soundRecorder.cancel']?.();
     ```
   - In `commands.stopAll` (`line 491`):
     ```js
     stopAll() {
         stage.finishPress();
         audio.stopSoundPreview();
         vm.stopAll();
     },
     ```
3. **`crates/rw-sound/src/editor/mod.rs`:**
   - Already stops Sound Editor `Player` on `Event::ProjectLoaded` (`mod.rs:502` -> `reset_for_sound_change(false)` -> `self.stop()`). Verify `StopAll` does NOT wrongly stop Sound Editor playback if TW keeps it independent — actually in TW, Stop button on stage calls `vm.stopAll()`, which stops VM sounds (and previews), while Sound Editor's `AudioBufferPlayer` is only stopped on project load/sound switch/tab switch.

### 4. Verification Criteria
- Start a Sound Library preview (`playSoundPreview`), verify active `AudioBufferSourceNode` exists -> trigger `stopAll` -> active preview count drops to `0` immediately and `soundPreviewEnded` fires.
- Start a Sound Library preview -> trigger `newProject` / `loadProject` -> active preview count drops to `0` immediately.

---

## Item 9: Preserve `copy_buffer` Across Sprite Switch

### 1. Current Buggy Code (`crates/rw-sound/src/editor/mod.rs:508-514`)
```rust
if &self.editing_target != editing_target {
    self.selected = 0;
    self.last_key = None;
    self.copy_buffer = None; // <-- BUG: clears sound clipboard when switching sprites!
    self.reset_for_sound_change(false);
    self.editing_target.clone_from(editing_target);
}
```

### 2. Reference TurboWarp Spec (`reference/scratch-gui/src/containers/sound-editor.jsx:68-78`)
```js
componentWillReceiveProps (newProps) {
    if (newProps.soundId !== this.props.soundId) { // A different sound has been selected
        this.resetState(newProps.samples, newProps.sampleRate);
    }
}
```
`resetState` clears `undoStack`, `redoStack`, `trimStart`, `trimEnd`, and stops `audioBufferPlayer`, while **preserving `this.state.copyBuffer`**! As long as the user stays on the Sounds tab, switching from Sprite1 to Sprite2 (or Stage) keeps `copyBuffer` intact so users can Copy from Sprite1 and Paste into Sprite2's sound! (`copy_buffer` IS still cleared on `ProjectLoaded` and on `hide()` when leaving the Sounds tab, matching React unmounting `SoundEditor`.)

### 3. Proposed Fix (`crates/rw-sound/src/editor/mod.rs:508-514`)
Remove line 511 (`self.copy_buffer = None;`):
```rust
if &self.editing_target != editing_target {
    self.selected = 0;
    self.last_key = None;
    self.reset_for_sound_change(false);
    self.editing_target.clone_from(editing_target);
}
```
Keep `self.copy_buffer = None;` only in `Event::ProjectLoaded` (`mod.rs:501`), `hide()` (`mod.rs:462`), and `test_state()` (`mod.rs:469`).

### 4. Verification Criteria
- Unit test in `crates/rw-sound/src/editor/mod.rs`: copy selection on Sprite1 -> emit `TargetsUpdate` switching `editing_target` to Sprite2 -> verify `self.copy_buffer.is_some()` and Paste button is enabled -> paste appends/replaces into Sprite2's sound!
- Switching away from Sounds tab (`hide()`) or loading a new project (`Event::ProjectLoaded`) still clears `copy_buffer`.

---

## Item 10: `updateSoundBuffer` Object `target` & `sound_id` Tracking

### 1. Current Buggy Code
**A. `web/assets.js:298-317` (`updateSoundBuffer`):**
```js
async function updateSoundBuffer(index, pcm, id) {
    if (typeof index === 'object') {
        pcm = index;
        index = pcm.index;
        // <-- BUG: ignores pcm.target! `id` remains undefined, so getTarget(vm, undefined)
        // silently writes to the current editingTarget instead of the requested target!
    }
    const target = getTarget(vm, id);
```
(Also check `web/assets.js:275-296` `addSound` and `getSoundBuffer` to ensure object-argument forms consistently forward `target` / `id`.)

**B. Missing `sound_id` tracking (`web/events.js:17-25, 76-78`, `crates/rw-core/src/lib.rs:68-75`, `crates/rw-sound/src/editor/mod.rs:289-295, 362-366, 529-552, 614-624`):**
- `web/events.js:17-25` (`soundInfo`) omits `sound_id: sound.soundId ?? ''`, and `structuralSignature` (`events.js:76-78`) omits `soundId`.
- `crates/rw-core/src/lib.rs:68-75` (`struct Sound`) has only `name`, `asset_id`, `data_format`, `rate`, `sample_count` — no `sound_id`.
- `crates/rw-sound/src/editor/mod.rs:529-552` checks only `last_key: Option<(TargetId, usize)>` and `asset_id: Option<String>`:
  ```rust
  } else if self.asset_id.as_ref() != Some(&sound.asset_id) {
      self.reset_for_sound_change(false);
  }
  ```
**Observed failure (`scratch/w3-sound-effects-deep/test3-edge-cases-report.json:485-488` `duplicateAssetId`):**
When a sprite has 2 sounds sharing the same `asset_id` (e.g., after Duplicate Sound) and the user deletes sound `0` while playing it, sound `1` shifts down into index `0` with the **identical `asset_id`**. Because `(target.id, 0)` and `asset_id` both match, `Editor::on_event` fails to detect a different sound instance: **playback does NOT stop (`activeAfter: 1`)**, and undo/redo/trim are NOT cleared!

### 2. Reference TurboWarp Spec (`reference/scratch-gui/src/containers/sound-editor.jsx:69, 503`)
`scratch-vm` assigns every sound instance a unique `sound.soundId` (even when `assetId` is duplicated). `SoundEditor` maps `soundId: sound.soundId` and checks `if (newProps.soundId !== this.props.soundId)` to stop playback and reset undo/redo/trim/buffer state.

### 3. Proposed Fix
1. **`web/assets.js:298-303` (`updateSoundBuffer`):**
   ```js
   async function updateSoundBuffer(index, pcm, id) {
       if (typeof index === 'object') {
           pcm = index;
           index = pcm.index;
           id = pcm.target ?? pcm.id ?? id;
       }
       const target = getTarget(vm, id);
   ```
   (Verify `web/assets.js:239` `getSoundBuffer` and `addSound` also extract `id = arg.target ?? arg.id ?? id` if called with an object.)
2. **`web/events.js:17-25, 76-78`:**
   - In `soundInfo(sound)`: add `sound_id: sound.soundId ?? ''`.
   - In `structuralSignature`: include `s[j].soundId ?? ''` in the sound loop so deleting a duplicate-`assetId` sound always produces a distinct signature and emits `TargetsUpdate`.
3. **`crates/rw-core/src/lib.rs:68-75` (`struct Sound`):**
   - Add additive backward-compatible field:
     ```rust
     #[serde(default)]
     pub sound_id: String,
     ```
4. **`crates/rw-sound/src/editor/mod.rs`:**
   - Add `sound_id: String` to `SoundInfo` (`mod.rs:289-295`).
   - Add `sound_id: Option<String>` to `Editor` (`mod.rs:362-366`), cleared in `reset_for_sound_change` (`false`), `ProjectLoaded`, and sprite switch.
   - In `on_event` (`mod.rs:529-552`):
     ```rust
     let id_changed = !sound.sound_id.is_empty()
         && self.sound_id.as_deref() != Some(sound.sound_id.as_str());
     let asset_changed = self.asset_id.as_ref() != Some(&sound.asset_id);
     let acknowledged = !count_changed
         && !id_changed
         && self.pending_edits.front()
             == Some(&(sound.sample_count as usize, sound.rate))
         && self
             .loaded
             .as_ref()
             .is_some_and(|loaded| loaded.name == sound.name);
     if acknowledged {
         self.pending_edits.pop_front();
     } else if id_changed || asset_changed {
         self.reset_for_sound_change(false);
         self.last_key = None; // force fresh getSoundBuffer if needed
     }
     self.sound_id = (!sound.sound_id.is_empty()).then(|| sound.sound_id.clone());
     self.asset_id = Some(sound.asset_id.clone());
     ```
   - In `show` (`mod.rs:614-624`): when setting `self.last_key = Some(...)`, also store `self.sound_id = (!info.sound_id.is_empty()).then(|| info.sound_id.clone());` and check `sound_id` mismatch alongside `last_key` mismatch.

### 4. Verification Criteria
- JS unit test (`web/tests/host-smoke.mjs` or Playwright): call `updateSoundBuffer({ index: 0, target: sprite2.id, sampleRate: 16000, channels: [...] })` while `editingTarget === sprite1` -> updates `sprite2`'s sound, NOT `sprite1`'s.
- Duplicate a sound (two sounds with identical `asset_id` and distinct `sound_id`), start playing sound `0`, delete sound `0`:
  - `Editor` detects `sound_id` change, stops playback immediately (`activeAfter === 0`), clears undo/redo & trim.
- Rust unit test in `crates/rw-sound/src/editor/mod.rs` verifying duplicate-`asset_id` deletion resets state when `sound_id` changes.

---

## Item 11: Multi-Locale Label Wrap (`ja`/`de`/`ar`), RTL Duration Order, HiDPI Waveform Rendering

### 1. Current Buggy Code
**A. Single-line fixed-width effect & tool button labels (`crates/rw-sound/src/editor/mod.rs:32-34, 162-278, 1765-1814`):**
- Fixed constants: `EFFECT_WIDTH = 60.0`, `EFFECT_HEIGHT = 42.0`, `TOOL_BUTTON_WIDTH = 64.0`, `ROW_HEIGHT = 46.0`.
- `draw_icon_button` (`mod.rs:1805-1812`) calls `text::paint_aligned(..., Align2::CENTER_TOP, title, FONT_TINY, ...)` which uses `Overflow::Visible` — **never wraps**, and fixed 60px/64px cells never expand for long unbreakable words!
- **Observed visual failures** (verified directly in `layout_ja_1280_rw.png`, `layout_de_1280_rw.png`, `layout_ar_rtl_1280_rw.png` vs TW):
  - **`ja`:** `"フェードイン"` and `"フェードアウト"` overflow 60px horizontally and collide into `"フェードインフェードアウト"` instead of wrapping onto 2 lines (TW `telemetry.json`: row 1 height `60px`, row 2 height `45px`).
  - **`de`:** `"Stummschalten"` (~70px wide, single unbreakable word) collides into `"Einblenden"` instead of expanding its flex item width to `min-content` (`70px`) as CSS `flex: 0 0 60px` does!
  - **`ar`:** `"نسخ إلى صوت جديد"` ("Copy to New" in row 1) overflows its 64px button on 1 line instead of wrapping to 2 lines (`"نسخ إلى صوت"` / `"جديد"`).

**B. RTL Duration Order (`crates/rw-sound/src/editor/mod.rs:718-728, 1877-1894`):**
- `format_duration` returns `format!("{current} / {total}")` (e.g. `"00:00.00 / 00:00.67"`).
- `rw_theme::text::web` renders on `CanvasRenderingContext2d` with default `direction = "ltr"`, so in Arabic (`rtl == true`), RustWarp draws **`00:00.00 / 00:00.67`**, whereas TurboWarp (HTML `dir="rtl"`, confirmed visually in `layout_ar_rtl_1280_tw.png`) draws **`00:00.80 / 00:00.00`** (`<total> / <current>`) due to Unicode Bidirectional Algorithm (UBA N1/N2: `/` between two EN runs in an RTL paragraph resolves to R, placing the first logical run on the right and the second on the left)!

**C. HiDPI Waveform Rendering (`crates/rw-sound/src/waveform.rs:25-31, 74-125, 150-156`):**
```rust
let tex_w = rect.width().ceil().max(1.0) as u32;
let tex_h = rect.height().ceil().max(1.0) as u32;
let scale_y_bits = rect.height().to_bits();
```
1. Computes `tex_w`/`tex_h` in **logical CSS pixels**, ignoring `ui.pixels_per_point()` (DPR 1.25 / 1.5 / 2.0).
2. `CachedSvg` does not key on `pixels_per_point` or `rect.width().to_bits()`.
3. `target = Rect::from_min_size(rect.min, Vec2::new(tex_w as f32, tex_h as f32))` rounds up to integer CSS px, overflowing `rect` by up to `1.0` logical px (2 physical px at DPR 2) over the 1px `wave_outer` border!
4. `build_svg` and `transform_y` hardcode `VIEWBOX_WIDTH = 600.0` and `VIEWBOX_HEIGHT = 160.0` instead of storing `viewbox_w`/`viewbox_h` per `Waveform` (preventing clean reuse in `sound_recorder.rs` which uses `440×150` and `480×150`).

### 2. Reference TurboWarp Spec
- **CSS Flex Layout (`reference/scratch-gui/src/components/sound-editor/sound-editor.css`, `icon-button/icon-button.css`):**
  - `.effects`: `display: flex; flex-wrap: wrap;`
  - `.effect-button`: `flex: 0 0 60px; padding: 4px;` — in CSS Flexbox, `flex-basis: 60px` with `min-width: auto` means each button's width is `max(60px, longest_unbreakable_token_width + 8px)`, multi-word/CJK labels wrap at the button width (centered per line), and each flex line's height is `max(42px, max_item_height_in_row)`!
  - `.tool-button`: `min-width: 64px; padding: 4px;` — same word-wrap + `min-content` width expansion and row height expansion so row 1 grows cleanly when a tool label wraps to 2 lines (e.g., `"نسخ إلى صوت"` / `"جديد"` in `ar`, `"In neuen Klang"` / `"kopieren"` in `de`).
  - `.play-button` container (`rowReverse`): vertically centered against `.effects` total height.
- **RTL Duration (`sound-editor.jsx:169, 360` + HTML `dir="rtl"`):**
  - Visually `<total> / <current>` in RTL (`00:02.00 / 00:00.00`), `<current> / <total>` in LTR (`00:00.00 / 00:02.00`).
- **Waveform (`waveform.jsx:49-55`):**
  - `<svg viewBox="0 0 {w} {h}" width="100%" height="100%">` rasterized at native device resolution (`rect.size() * devicePixelRatio`), clipped cleanly inside `wave_inner`.

### 3. Proposed Fix
**A. Multi-locale wrapping & flex-like layout (`crates/rw-sound/src/editor/mod.rs`):**
1. Add a helper `measure_icon_button(ctx: &egui::Context, title: &str, min_width: f32, icon_size: f32, min_height: f32) -> (f32, text::TextLayout)`:
   - Compute `min_content_w` = max single-word width for ASCII/Latin words (split on ASCII whitespace, measuring each word with `text::measure_width(ctx, word, FONT_TINY)` — note CJK characters can break between chars so CJK runs don't inflate `min_content_w` past `min_width`!).
   - `cell_w = min_width.max((min_content_w + 8.0).ceil())` (e.g. `"Stummschalten"` expands from `60.0` to `~70.0`, while `"フェードイン"` stays `60.0` and wraps to 2 lines!).
   - Lay out wrapped text with `text::layout(ctx, title, FONT_TINY, text::Overflow::Wrap((cell_w - 4.0).max(1.0)))`.
   - Button height `cell_h = min_height.max(4.0 + icon_size + 2.0 + layout.height + 4.0)`.
2. Update `Layout::new` (`mod.rs:162-278`):
   - Pre-measure the 4 tool buttons (Copy, Paste, Copy to New, Delete) and 10 effect buttons using `measure_icon_button`.
   - **Row 1:** compute actual `tool_widths: [f32; 4]` (each `>= TOOL_BUTTON_WIDTH`) and `row1_height = ROW_HEIGHT.max(max_tool_height)`. Center `name_input`, `label`, and `undo_group` vertically in `row1` (matching CSS `align-items: center`), and position `tool_group`, dividers, and `delete` using their real widths (reflected in RTL!).
   - **Row 3 (`effects`):** perform greedy flex-wrap into rows using `effects_width`:
     ```rust
     // Store precomputed effect_rects: [Rect; 10] directly on Layout!
     let mut x = 0.0f32;
     let mut y = 0.0f32;
     let mut row_items: Vec<(usize, f32, f32)> = Vec::new();
     // flush helper: row_h = max item height in row; assign each item Rect at y..y+row_h
     // mirroring x inside `effects` when `rtl == true`!
     ```
   - `row3_height = total_effects_height.max(48.0)`, `play_top = (row3.center().y - 24.0).round()`, `info` positioned at `row3.bottom() + 16.0`.
3. Update `draw_icon_button` (`mod.rs:1765-1814`):
   - Accept the pre-computed `text_layout` (or compute `text::layout(ui.ctx(), title, FONT_TINY, Overflow::Wrap((rect.width() - 4.0).max(1.0)))`).
   - Paint each line centered horizontally:
     ```rust
     let text_top = rect.top() + 4.0 + icon_size + 2.0;
     let color = theme.text_primary.gamma_multiply(opacity);
     for (i, line) in label_layout.lines.iter().enumerate() {
         let y = text_top + i as f32 * label_layout.line_height + label_layout.baseline;
         let x = rect.center().x - line.width / 2.0;
         text::paint_baseline(painter, Pos2::new(x, y), &line.text, FONT_TINY, color);
     }
     ```

**B. RTL Duration Order (`crates/rw-sound/src/editor/mod.rs:718-728, 1877-1894`):**
- Pass `rtl: bool` to `format_duration` (or swap in `format_duration`):
  ```rust
  if rtl {
      format!("{total} / {current}")
  } else {
      format!("{current} / {total}")
  }
  ```
- Result in Arabic (`ar`, `rtl = true`): `00:00.80 / 00:00.00` — exact visual parity with TurboWarp (`layout_ar_rtl_1280_tw.png`)!
- Result in LTR (`en`, `ja`, `de`, `rtl = false`): `00:00.00 / 00:02.00` — unchanged!

**C. HiDPI Waveform Rendering (`crates/rw-sound/src/waveform.rs:25-156`):**
1. Store `viewbox_w: f32` and `viewbox_h: f32` on `Waveform` (set in `from_levels(levels, width, height)`, used in `build_svg` and `transform_y`).
2. Update `CachedSvg`:
   ```rust
   #[derive(Clone, Debug)]
   struct CachedSvg {
       phys_size: (u32, u32),
       rect_bits: (u32, u32),
       ppp_bits: u32,
       uri: String,
       bytes: Bytes,
   }
   ```
3. In `Waveform::paint(&self, ui: &egui::Ui, rect: Rect)`:
   ```rust
   let ppp = ui.pixels_per_point().max(1.0);
   let phys_w = (rect.width() * ppp).ceil().max(1.0) as u32;
   let phys_h = (rect.height() * ppp).ceil().max(1.0) as u32;
   let rect_bits = (rect.width().to_bits(), rect.height().to_bits());
   let ppp_bits = ppp.to_bits();
   // Rebuild if phys_size, rect_bits, or ppp_bits changed:
   let svg = build_svg(
       &self.path_d,
       phys_w,
       phys_h,
       rect.width() * ppp / self.viewbox_w,
       rect.height() * ppp / self.viewbox_h,
       self.viewbox_h,
   );
   ```
   - Notice: inside `build_svg`, `width="{phys_w}" height="{phys_h}" viewBox="0 0 {phys_w} {phys_h}"` and `transform="scale({scale_x}, {-scale_y}) translate(0, {-viewbox_h / 2.0})"` (with `stroke-width="1"` unchanged because `<g scale>` already scales the stroke by `ppp`!).
   - Paint with `target = Rect::from_min_size(rect.min, Vec2::new(phys_w as f32 / ppp, phys_h as f32 / ppp))`, clipped to `rect` (`ui.scope_builder(UiBuilder::new(), |ui| { ui.set_clip_rect(ui.clip_rect().intersect(rect)); ... })`) so `egui::Image::paint_at` (`image.rs:389-399`) computes `pixel_size = (ppp * target.size()).round() == (phys_w, phys_h)` -> **exact 1:1 physical pixel rasterization in `resvg` with zero upscaling blur and zero border bleed at DPR 1.0, 1.25, 1.5, 2.0, and 3.0!**

### 4. Verification Criteria
- **Multi-locale (`ja`, `de`, `ar`) at 1280×720 and 1024×768:**
  - `ja`: `"フェードイン"` and `"フェードアウト"` wrap cleanly onto 2 lines with zero horizontal collision; row 1 height expands so row 2 (`"ロボット"`, `"エコー"`) sits cleanly below.
  - `de`: `"Stummschalten"` expands its flex button width with zero overlap against `"Einblenden"`.
  - `ar`: `"نسخ إلى صوت جديد"` wraps cleanly onto 2 lines inside its top-row button; duration displays `<total> / <current>` (`00:02.00 / 00:00.00`).
- **HiDPI (`deviceScaleFactor: 2` and `1.5`):**
  - `Waveform::paint` generates `phys_w × phys_h` SVG matching `ceil(rect * ppp)`, stroke edges are sharp (no 1× bilinear blur), no border bleed outside `wave_outer`, and resizing or changing DPR invalidates and forgets the prior `CachedSvg` URI cleanly.
- Rust unit tests:
  - `format_duration` returns `"00:02.00 / 00:00.00"` when `rtl = true` and `"00:00.00 / 00:02.00"` when `rtl = false`.
  - `Layout::new` produces non-overlapping `effect_rects` and `tool_rects` for Japanese/German/Arabic strings.
  - `Waveform::from_levels(&[0.0, 1.0], 440.0, 150.0)` generates `translate(0, -75)` and scales correctly with `ppp = 2.0`.

---

## Item 12 (P1): `Escape` in Sound Name Input Commits Instead of Cancelling

*Source: Empirical finding from `a7d87044` (`scratch/w3-sound-workflow-e2e/`).*

### 1. Current Buggy Code (`crates/rw-sound/src/editor/mod.rs:1292-1314`)
```rust
fn draw_name_input(
    &mut self,
    ui: &mut egui::Ui,
    layout: &Layout,
    theme: &Theme,
) -> Option<Action> {
    ...
    let response = input_ui.add(
        TextInput::singleline(&mut self.name_buffer, theme)
            .width(layout.name_input.width())
            .right_aligned(layout.rtl)
            .id(self.name_input_id),
    );
    let focused = response.has_focus();
    let submit = self.name_input_active && !focused || response.lost_focus();
    self.name_input_active = focused;
    submit.then_some(Action::Rename)
}
```
**Root cause:** egui's `TextEdit` automatically surrenders focus when `egui::Key::Escape` is pressed. That makes both `self.name_input_active && !focused` and `response.lost_focus()` evaluate to `true` on the `Escape` frame, returning `Some(Action::Rename)` and **committing the cancelled draft name** to the VM instead of discarding it!

### 2. Reference TurboWarp Spec (`reference/scratch-gui/src/components/forms/buffered-input-hoc.jsx:23-36, 46-48`)
```js
handleKeyPress (e) {
    if (e.key === 'Enter') {
        this.handleFlush();
        e.target.blur();
    }
}
handleFlush () {
    ...
    if (this.state.value !== null && validatesNumeric) {
        this.props.onSubmit(...);
    }
    this.setState({value: null});
}
```
In TurboWarp / browser `<input>`, pressing `Enter` flushes and blurs, and normal click-outside `onBlur` flushes; pressing `Escape` NEVER commits an uncommitted edit. In egui (where `Escape` blurs the `TextEdit`), `Escape` must cancel the edit and restore `self.name_buffer` to the current sound's saved name without emitting `Action::Rename`.

### 3. Proposed Fix (`crates/rw-sound/src/editor/mod.rs:1310-1314`)
Check `egui::Key::Escape` before treating focus loss as a commit:
```rust
let focused = response.has_focus();
let escaped = (self.name_input_active || response.lost_focus())
    && ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
if escaped {
    if let Some(loaded) = &self.loaded {
        self.name_buffer.clone_from(&loaded.name);
    }
    self.name_input_active = false;
    return None;
}
let submit = self.name_input_active && !focused || response.lost_focus();
self.name_input_active = focused;
submit.then_some(Action::Rename)
```
*(Note: `Enter` and click-outside blur still yield `escaped == false` and `submit == true`, preserving `Enter`-blur-and-commit and blur-commit parity verified in `report_edge_cases.json:114-118`.)*

### 4. Verification Criteria
- Rust unit test & Playwright E2E test: focus Sound Name input, type `"AbortedName"`, press `Escape`:
  - Input loses focus cleanly.
  - `Action::Rename` / `renameSound` is **NOT** dispatched.
  - `name_buffer` and VM `sound.name` remain the original sound name (e.g., `"Meow"`).
- Focusing input, typing `"EnterTest"`, and pressing `Enter` (or clicking outside to blur) still commits `"EnterTest"` cleanly and allows `Space` to play afterward.

---

## Item 13 (P2): 4.5px Offset Between Visual Trim Handles and Pointer Hit-Boxes

*Source: Empirical finding from `a7d87044` (`scratch/w3-sound-workflow-e2e/`).*

### 1. Current Buggy Code (`crates/rw-sound/src/editor/mod.rs:1278-1281` vs `:1685, 1694, 1703, 1712`)
- **Visual rendering (`mod.rs:1682-1717`):**
  ```rust
  // Left handles: [x0 - 25.5 .. x0 + 4.5]
  Rect::from_min_size(Pos2::new(x0 - 25.5, top_y), Vec2::splat(30.0))
  Rect::from_min_size(Pos2::new(x0 - 25.5, bottom_y), Vec2::splat(30.0))
  // Right handles: [x1 - 4.5 .. x1 + 25.5]
  Rect::from_min_size(Pos2::new(x1 - 4.5, top_y), Vec2::splat(30.0))
  Rect::from_min_size(Pos2::new(x1 - 4.5, bottom_y), Vec2::splat(30.0))
  ```
- **Pointer hit-testing (`mod.rs:1278-1281`):**
  ```rust
  // BUG: shifted 4.5px left on start handle and 4.5px right on end handle!
  let left_top = Rect::from_min_size(Pos2::new(x0 - 30.0, top), Vec2::splat(30.0));
  let left_bottom = Rect::from_min_size(Pos2::new(x0 - 30.0, bottom), Vec2::splat(30.0));
  let right_top = Rect::from_min_size(Pos2::new(x1, top), Vec2::splat(30.0));
  let right_bottom = Rect::from_min_size(Pos2::new(x1, bottom), Vec2::splat(30.0));
  ```
Clicking the inner 4.5px of a handle misses the handle (falling through to a new selection drag), while clicking 4.5px outside the visible handle erroneously grabs it.

### 2. Reference TurboWarp Spec (`reference/scratch-gui/src/components/audio-trimmer/audio-trimmer.css`)
In TurboWarp, pointer listeners (`onMouseDown` / `onTouchStart`) are attached directly to the rendered handle DOM elements (`30×30` SVG container positioned at the exact rendered offset), so the hit-box and painted bounding rect are 100% identical.

### 3. Proposed Fix (`crates/rw-sound/src/editor/mod.rs:1262-1290, 1678-1718`)
Define shared constants / a helper method `handle_rects(inner, start, end)` used by **both** `handle_hit` and `draw_waveform`:
```rust
const HANDLE_SIZE: f32 = 30.0;
const LEFT_HANDLE_OFFSET_X: f32 = -25.5;
const RIGHT_HANDLE_OFFSET_X: f32 = -4.5;
const TOP_HANDLE_OFFSET_Y: f32 = -26.0;
const BOTTOM_HANDLE_OFFSET_Y: f32 = -4.0;
```
In `handle_hit` (`mod.rs:1278-1281`):
```rust
let left_top = Rect::from_min_size(
    Pos2::new(x0 + LEFT_HANDLE_OFFSET_X, top),
    Vec2::splat(HANDLE_SIZE),
);
let left_bottom = Rect::from_min_size(
    Pos2::new(x0 + LEFT_HANDLE_OFFSET_X, bottom),
    Vec2::splat(HANDLE_SIZE),
);
let right_top = Rect::from_min_size(
    Pos2::new(x1 + RIGHT_HANDLE_OFFSET_X, top),
    Vec2::splat(HANDLE_SIZE),
);
let right_bottom = Rect::from_min_size(
    Pos2::new(x1 + RIGHT_HANDLE_OFFSET_X, bottom),
    Vec2::splat(HANDLE_SIZE),
);
```
And use the exact same constants in `draw_waveform` (`mod.rs:1679-1717`).

### 4. Verification Criteria
- Rust unit test in `crates/rw-sound/src/editor/mod.rs`:
  - `handle_hit(inner, Pos2::new(x0 + 3.0, top + 10.0)) == Some(Side::Start)` (previously `None`!).
  - `handle_hit(inner, Pos2::new(x0 - 28.0, top + 10.0)) == None` (previously `Some(Side::Start)`!).
  - `handle_hit(inner, Pos2::new(x1 - 3.0, top + 10.0)) == Some(Side::End)` (previously `None`!).
  - `handle_hit(inner, Pos2::new(x1 + 28.0, top + 10.0)) == None` (previously `Some(Side::End)`!).

---

## Master Verification Matrix & Recommended Commit Order

### Recommended Commit Sequence
1. **Commit 1 (DSP & Core Safety — Items #1, #2, #3, #12, #13):** `effects.rs` Echo +128-frame feedback quantum, `trim_start`/`trim_end`/`playhead` `f32 -> f64` (`editor/mod.rs` + `player.rs`), `audio.rs` `chunk_levels(0)`/`resample_to` guards, `submit_new_samples -> bool` guard, `Escape`-cancel in `draw_name_input`, aligned `handle_hit` / `draw_waveform` trim handle rects + unit tests.
2. **Commit 2 (Audio Context, Unsupported State & Preview Lifecycle — Items #6, #7, #8):** Dedicated editor `AudioContext` in `editor-audio.js`/`host.js`/`player.rs`, Pause addon null guard, `audioSupportChanged` + `"Sound editor is not supported"` UI + hide sound action menu, stop preview on `stopAll`/`loadProject`.
3. **Commit 3 (Upload Preservation, `sound_id` & Clipboard — Items #4, #9, #10):** Raw `.mp3`/`.wav` passthrough + first-dot name + accept list in `asset-actions.js`, `updateSoundBuffer` object `target` in `assets.js`, `sound_id` in `events.js`/`rw-core`/`rw-sound`, preserve `copy_buffer` across sprite switch.
4. **Commit 4 (Sound Recorder UI, `editor-audio.js` Fixes & Auto-Select — Item #5):** `computeRMS(..., 0.55)`, `levels.length` 8× trim fix, 0-chunk stop keep-mic-alive, `'recording1'`, `stopPlayback`/`soundRecorderPlaybackEnded`, full TurboWarp-styled `sound_recorder.rs` (`Meter`, live/playback `Waveform`, red circular Record button, `AudioTrimmer` handles), auto-select newly added sound.
5. **Commit 5 (Multi-locale Wrap, RTL Duration & HiDPI Waveform — Item #11):** Dynamic flex-wrap `Layout::new` & multi-line `draw_icon_button`, RTL duration order, `pixels_per_point`-aware `Waveform::paint` + `viewbox_w`/`viewbox_h`.

### Required Verification Commands & Gate Checks
1. **Build & Test (all 4 must pass cleanly):**
   ```sh
   cargo build
   cargo build --target wasm32-unknown-unknown -p rw-app --lib
   cargo clippy --workspace --all-targets
   cargo test --workspace
   ```
2. **Batch 8 Automated E2E Gate (`scratch/w3-verify-suite/verify_batches.mjs --batch 8`):**
   - `mp3Preserved === true` (`dataFormat === 'mp3'`, exact original byteLength)
   - `adpcmSucceeded === true` (IMA-ADPCM `.wav` loads without error)
   - `styledRecorderUi === true` (`modalBodyWhite.bbox.h >= 200`, `recordCircleRedPx >= 500`)
   - `noMicNotReadyError === true` (0-chunk start -> stop -> start produces no `microphone is not ready` error)
   - `pageErrors.length === 0`
3. **Deep Parity Spot-Checks:**
   - `Echo` at 16 kHz & 44.1 kHz vs `OfflineAudioContext`: `maxAbsDiff = 0.000000`.
   - Partial `Fade out` `[0.3, 0.7]` right-edge diff: `< 1e-4` (no `0.50` spike).
   - Stage Pause addon + Sound Editor Play: editor `AudioContext.currentTime` advances while stage is suspended.
   - No `AudioContext` environment: renders `"Sound editor is not supported in this browser."`, hides `+` menu, 0 page errors.
   - `playSoundPreview` stops on `stopAll` and `loadProject`.
   - Duplicate `asset_id` deletion stops playback (`sound_id` tracking) & `copy_buffer` survives sprite switch.
   - `ja` / `de` / `ar` screenshots at 1280×720 + DPR 2.0 screenshot: zero text overlap, RTL duration `<total> / <current>`, crisp 2× waveform.
