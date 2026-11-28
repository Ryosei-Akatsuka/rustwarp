//! Scratch 3.0 Music extension (`music`).
//!
//! Ported from `reference/scratch-vm/src/extensions/scratch3_music/index.js` and
//! `reference/scratch-vm/src/util/math-util.js`. Includes a deterministic pure-Rust
//! stereo PCM synthesizer ready to feed directly into `rw-native-audio`.
//!
//! License: GPL-3.0-only (ported from LLK/TurboWarp scratch-vm).

use std::collections::HashMap;
use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use crate::pen::wrap_clamp;

/// Target custom-state key (`scratch3_music/index.js:678-680`).
pub const MUSIC_STATE_KEY: &str = "Scratch.music";

/// Total number of Scratch 3.0 drums (`scratch3_music/index.js:177-324`).
pub const DRUM_COUNT: usize = 18;

/// Total number of Scratch 3.0 melodic instruments (`scratch3_music/index.js:335-541`).
pub const INSTRUMENT_COUNT: usize = 21;

/// Minimum MIDI note number (`scratch3_music/index.js:696-698`).
pub const MIDI_NOTE_MIN: f64 = 0.0;

/// Maximum MIDI note number (`scratch3_music/index.js:696-698`).
pub const MIDI_NOTE_MAX: f64 = 130.0;

/// Minimum beat duration (`scratch3_music/index.js:705-707`).
pub const BEAT_MIN: f64 = 0.0;

/// Maximum beat duration (`scratch3_music/index.js:705-707`).
pub const BEAT_MAX: f64 = 100.0;

/// Minimum tempo in BPM (`scratch3_music/index.js:712-714`).
pub const TEMPO_MIN: f64 = 20.0;

/// Maximum tempo in BPM (`scratch3_music/index.js:712-714`).
pub const TEMPO_MAX: f64 = 500.0;

/// Default stage tempo in BPM (`scratch3_music/index.js:1338`).
pub const DEFAULT_TEMPO: f64 = 60.0;

/// Maximum simultaneous music sounds when `miscLimits` is enabled
/// (`scratch3_music/index.js:720-722`).
pub const CONCURRENCY_LIMIT: usize = 30;

/// Default release time in seconds when an instrument specifies no explicit `releaseTime`
/// (`scratch3_music/index.js:1145-1147`).
pub const DEFAULT_RELEASE_TIME_SEC: f64 = 0.01;

/// Default sample rate for pure-Rust PCM synthesis (Hz).
pub const DEFAULT_SAMPLE_RATE: u32 = 44_100;

/// Scratch 3.0 drum metadata (`scratch3_music/index.js:177-324`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrumInfo {
    /// 1-indexed Scratch drum ID (`1..=18`).
    pub id: u8,
    /// English menu label matching upstream default text.
    pub name: &'static str,
    /// Upstream asset stem (`scratch3_music/index.js:185..321`).
    pub file_name: &'static str,
}

/// All 18 Scratch 3.0 drums (`scratch3_music/index.js:177-324`).
pub const DRUM_INFO: [DrumInfo; DRUM_COUNT] = [
    DrumInfo { id: 1, name: "(1) Snare Drum", file_name: "1-snare" },
    DrumInfo { id: 2, name: "(2) Bass Drum", file_name: "2-bass-drum" },
    DrumInfo { id: 3, name: "(3) Side Stick", file_name: "3-side-stick" },
    DrumInfo { id: 4, name: "(4) Crash Cymbal", file_name: "4-crash-cymbal" },
    DrumInfo { id: 5, name: "(5) Open Hi-Hat", file_name: "5-open-hi-hat" },
    DrumInfo { id: 6, name: "(6) Closed Hi-Hat", file_name: "6-closed-hi-hat" },
    DrumInfo { id: 7, name: "(7) Tambourine", file_name: "7-tambourine" },
    DrumInfo { id: 8, name: "(8) Hand Clap", file_name: "8-hand-clap" },
    DrumInfo { id: 9, name: "(9) Claves", file_name: "9-claves" },
    DrumInfo { id: 10, name: "(10) Wood Block", file_name: "10-wood-block" },
    DrumInfo { id: 11, name: "(11) Cowbell", file_name: "11-cowbell" },
    DrumInfo { id: 12, name: "(12) Triangle", file_name: "12-triangle" },
    DrumInfo { id: 13, name: "(13) Bongo", file_name: "13-bongo" },
    DrumInfo { id: 14, name: "(14) Conga", file_name: "14-conga" },
    DrumInfo { id: 15, name: "(15) Cabasa", file_name: "15-cabasa" },
    DrumInfo { id: 16, name: "(16) Guiro", file_name: "16-guiro" },
    DrumInfo { id: 17, name: "(17) Vibraslap", file_name: "17-vibraslap" },
    DrumInfo { id: 18, name: "(18) Cuica", file_name: "18-cuica" },
];

/// Timbre family used by the pure-Rust synthesizer for each of Scratch's 21 instruments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstrumentTimbre {
    Piano,
    ElectricPiano,
    Organ,
    Pluck,
    ElectricGuitar,
    Bass,
    Bowed,
    Brass,
    WoodwindReed,
    Clarinet,
    Flute,
    Choir,
    Mallet,
    Bell,
    SynthLead,
    SynthPad,
}

/// Scratch 3.0 melodic instrument metadata (`scratch3_music/index.js:335-541`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InstrumentInfo {
    /// 1-indexed Scratch instrument ID (`1..=21`).
    pub id: u8,
    /// English menu label matching upstream default text.
    pub name: &'static str,
    /// Upstream asset directory name.
    pub dir_name: &'static str,
    /// Release duration in seconds (`scratch3_music/index.js:344..537, 1144-1147`).
    pub release_time: f64,
    /// Synthesizer timbre profile.
    pub timbre: InstrumentTimbre,
}

/// All 21 Scratch 3.0 melodic instruments (`scratch3_music/index.js:335-541`).
pub const INSTRUMENT_INFO: [InstrumentInfo; INSTRUMENT_COUNT] = [
    InstrumentInfo { id: 1, name: "(1) Piano", dir_name: "1-piano", release_time: 0.5, timbre: InstrumentTimbre::Piano },
    InstrumentInfo { id: 2, name: "(2) Electric Piano", dir_name: "2-electric-piano", release_time: 0.5, timbre: InstrumentTimbre::ElectricPiano },
    InstrumentInfo { id: 3, name: "(3) Organ", dir_name: "3-organ", release_time: 0.5, timbre: InstrumentTimbre::Organ },
    InstrumentInfo { id: 4, name: "(4) Guitar", dir_name: "4-guitar", release_time: 0.5, timbre: InstrumentTimbre::Pluck },
    InstrumentInfo { id: 5, name: "(5) Electric Guitar", dir_name: "5-electric-guitar", release_time: 0.5, timbre: InstrumentTimbre::ElectricGuitar },
    InstrumentInfo { id: 6, name: "(6) Bass", dir_name: "6-bass", release_time: 0.25, timbre: InstrumentTimbre::Bass },
    InstrumentInfo { id: 7, name: "(7) Pizzicato", dir_name: "7-pizzicato", release_time: 0.25, timbre: InstrumentTimbre::Pluck },
    InstrumentInfo { id: 8, name: "(8) Cello", dir_name: "8-cello", release_time: 0.1, timbre: InstrumentTimbre::Bowed },
    InstrumentInfo { id: 9, name: "(9) Trombone", dir_name: "9-trombone", release_time: DEFAULT_RELEASE_TIME_SEC, timbre: InstrumentTimbre::Brass },
    InstrumentInfo { id: 10, name: "(10) Clarinet", dir_name: "10-clarinet", release_time: DEFAULT_RELEASE_TIME_SEC, timbre: InstrumentTimbre::Clarinet },
    InstrumentInfo { id: 11, name: "(11) Saxophone", dir_name: "11-saxophone", release_time: DEFAULT_RELEASE_TIME_SEC, timbre: InstrumentTimbre::WoodwindReed },
    InstrumentInfo { id: 12, name: "(12) Flute", dir_name: "12-flute", release_time: DEFAULT_RELEASE_TIME_SEC, timbre: InstrumentTimbre::Flute },
    InstrumentInfo { id: 13, name: "(13) Wooden Flute", dir_name: "13-wooden-flute", release_time: DEFAULT_RELEASE_TIME_SEC, timbre: InstrumentTimbre::Flute },
    InstrumentInfo { id: 14, name: "(14) Bassoon", dir_name: "14-bassoon", release_time: DEFAULT_RELEASE_TIME_SEC, timbre: InstrumentTimbre::WoodwindReed },
    InstrumentInfo { id: 15, name: "(15) Choir", dir_name: "15-choir", release_time: 0.25, timbre: InstrumentTimbre::Choir },
    InstrumentInfo { id: 16, name: "(16) Vibraphone", dir_name: "16-vibraphone", release_time: 0.5, timbre: InstrumentTimbre::Mallet },
    InstrumentInfo { id: 17, name: "(17) Music Box", dir_name: "17-music-box", release_time: 0.25, timbre: InstrumentTimbre::Bell },
    InstrumentInfo { id: 18, name: "(18) Steel Drum", dir_name: "18-steel-drum", release_time: 0.5, timbre: InstrumentTimbre::Bell },
    InstrumentInfo { id: 19, name: "(19) Marimba", dir_name: "19-marimba", release_time: DEFAULT_RELEASE_TIME_SEC, timbre: InstrumentTimbre::Mallet },
    InstrumentInfo { id: 20, name: "(20) Synth Lead", dir_name: "20-synth-lead", release_time: 0.1, timbre: InstrumentTimbre::SynthLead },
    InstrumentInfo { id: 21, name: "(21) Synth Pad", dir_name: "21-synth-pad", release_time: 0.25, timbre: InstrumentTimbre::SynthPad },
];

/// Mapping from 1-indexed General MIDI program (0..127 index) to 1-indexed Scratch instrument ID
/// (`scratch3_music/index.js:547-614`).
pub const MIDI_INSTRUMENTS: [u8; 128] = [
    1, 1, 1, 1, 2, 2, 4, 4, 17, 17, 17, 16, 19, 16, 17, 17,
    3, 3, 3, 3, 3, 3, 3, 3, 4, 4, 5, 5, 5, 5, 5, 5,
    6, 6, 6, 6, 6, 6, 6, 6, 8, 8, 8, 8, 8, 7, 8, 19,
    8, 8, 8, 8, 15, 15, 15, 19, 9, 9, 9, 9, 9, 9, 9, 9,
    11, 11, 11, 11, 14, 14, 14, 10, 12, 12, 13, 13, 13, 13, 12, 12,
    20, 20, 20, 20, 20, 20, 20, 20, 21, 21, 21, 21, 21, 21, 21, 21,
    21, 21, 21, 21, 21, 21, 21, 21, 4, 4, 4, 4, 17, 14, 8, 10,
    17, 17, 18, 19, 1, 1, 1, 1, 21, 21, 21, 21, 21, 21, 21, 21,
];

/// Mapping from MIDI percussion note `35..=81` (index `note - 35`) to 0-indexed Scratch drum
/// (`scratch3_music/index.js:622-672`).
pub const MIDI_DRUMS_ZERO_INDEXED: [u8; 47] = [
    1, 1, 2, 0, 7, 0, 1, 5, 1, 5, 1, 4, 1, 1, 3, 1,
    4, 3, 4, 6, 3, 10, 3, 16, 4, 12, 12, 13, 13, 13, 12, 12,
    10, 10, 14, 14, 17, 17, 15, 15, 8, 9, 9, 17, 17, 11, 11,
];

/// Interleaved stereo `f32` PCM buffer (`[L0, R0, L1, R1, ...]`) ready for `rw-native-audio`.
#[derive(Clone, Debug, PartialEq)]
pub struct StereoPcmBuffer {
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Interleaved stereo samples (`len() == frames * 2`), normalized in `[-1.0, 1.0]`.
    pub samples: Vec<f32>,
}

impl StereoPcmBuffer {
    /// Number of stereo sample frames.
    pub fn frame_count(&self) -> usize {
        self.samples.len() / 2
    }

    /// Buffer duration in seconds.
    pub fn duration_seconds(&self) -> f64 {
        if self.sample_rate == 0 {
            return 0.0;
        }
        self.frame_count() as f64 / self.sample_rate as f64
    }
}

/// Clamp tempo to Scratch's `20..=500` BPM range (`scratch3_music/index.js:712-714, 1321-1327`).
#[inline]
pub fn clamp_tempo(tempo_bpm: f64) -> f64 {
    if !tempo_bpm.is_finite() {
        return DEFAULT_TEMPO;
    }
    tempo_bpm.clamp(TEMPO_MIN, TEMPO_MAX)
}

/// Clamp beats to Scratch's `0..=100` range (`scratch3_music/index.js:705-707, 1206-1208`).
#[inline]
pub fn clamp_beats(beats: f64) -> f64 {
    if !beats.is_finite() {
        return 0.0;
    }
    beats.clamp(BEAT_MIN, BEAT_MAX)
}

/// Clamp MIDI note number to Scratch's `0..=130` range (`scratch3_music/index.js:696-698, 1057-1058`).
#[inline]
pub fn clamp_midi_note(note: f64) -> f64 {
    if !note.is_finite() {
        return 60.0;
    }
    note.clamp(MIDI_NOTE_MIN, MIDI_NOTE_MAX)
}

/// Convert MIDI note number to frequency in Hz: `440 * 2^((note - 69) / 12)`.
/// Matches Scratch's 12-TET pitch interval ratio `Math.pow(2, interval / 12)`
/// (`scratch3_music/index.js:1196-1198`).
#[inline]
pub fn midi_note_to_freq(note: f64) -> f64 {
    440.0 * 2.0_f64.powf((note - 69.0) / 12.0)
}

/// Convert a beat count to seconds at a given tempo in BPM (`scratch3_music/index.js:1216-1218`).
#[inline]
pub fn beats_to_seconds(beats: f64, tempo_bpm: f64) -> f64 {
    let clamped_beats = clamp_beats(beats);
    let clamped_tempo = clamp_tempo(tempo_bpm);
    (60.0 / clamped_tempo) * clamped_beats
}

/// Normalize a 1-indexed Scratch drum argument into `1..=18` using Scratch's round + wrapClamp
/// (`scratch3_music/index.js:974-977`).
pub fn wrap_drum_id(drum_num: f64) -> u8 {
    let rounded = if drum_num.is_finite() {
        drum_num.round()
    } else {
        1.0
    };
    let zero_idx = wrap_clamp(rounded - 1.0, 0.0, (DRUM_COUNT - 1) as f64) as usize;
    (zero_idx + 1) as u8
}

/// Map a legacy Scratch 2.0 MIDI percussion number (`35..=81`) to a 1-indexed Scratch drum ID
/// (`scratch3_music/index.js:953-964`).
pub fn midi_drum_to_scratch_drum_id(midi_drum: f64) -> u8 {
    let rounded = if midi_drum.is_finite() {
        midi_drum.round() as i32
    } else {
        0
    };
    let zero_idx = if (35..=81).contains(&rounded) {
        MIDI_DRUMS_ZERO_INDEXED[(rounded - 35) as usize]
    } else {
        2 // Default instrument used in Scratch 2.0 (scratch3_music/index.js:960)
    };
    zero_idx + 1
}

/// Normalize a 1-indexed Scratch instrument argument into `1..=21` using Scratch's round + wrapClamp
/// (`scratch3_music/index.js:1285-1292`).
pub fn wrap_instrument_id(inst_num: f64) -> u8 {
    let rounded = if inst_num.is_finite() {
        inst_num.round()
    } else {
        1.0
    };
    let zero_idx = wrap_clamp(rounded - 1.0, 0.0, (INSTRUMENT_COUNT - 1) as f64) as usize;
    (zero_idx + 1) as u8
}

/// Map a legacy Scratch 2.0 MIDI program number (1-indexed) to a 1-indexed Scratch instrument ID
/// (`scratch3_music/index.js:1272-1293`).
pub fn midi_instrument_to_scratch_id(midi_inst: f64) -> u8 {
    let rounded = if midi_inst.is_finite() {
        midi_inst.round() as i32
    } else {
        1
    };
    let idx = rounded - 1;
    let mapped = if (0..128).contains(&idx) {
        MIDI_INSTRUMENTS[idx as usize] as f64
    } else {
        0.0
    };
    wrap_instrument_id(mapped)
}

/// Look up [`DrumInfo`] for a 1-indexed drum ID (`1..=18`).
pub fn drum_info(drum_id: u8) -> DrumInfo {
    let id = wrap_drum_id(drum_id as f64);
    DRUM_INFO[(id - 1) as usize]
}

/// Look up [`InstrumentInfo`] for a 1-indexed instrument ID (`1..=21`).
pub fn instrument_info(instrument_id: u8) -> InstrumentInfo {
    let id = wrap_instrument_id(instrument_id as f64);
    INSTRUMENT_INFO[(id - 1) as usize]
}

/// Per-target music state (`scratch3_music/index.js:686-690`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MusicTargetState {
    /// 1-indexed current instrument (`1..=21`; default `1` = Piano).
    pub instrument_id: u8,
}

impl Default for MusicTargetState {
    fn default() -> Self {
        Self { instrument_id: 1 }
    }
}

/// Extension manager holding stage tempo and per-target instrument selection
/// (`scratch3_music/index.js:39-91, 1283-1339`).
#[derive(Clone, Debug)]
pub struct MusicExtension {
    tempo: f64,
    targets: HashMap<String, MusicTargetState>,
}

impl Default for MusicExtension {
    fn default() -> Self {
        Self::new()
    }
}

impl MusicExtension {
    /// Create a Music extension initialized to default `60.0` BPM (`scratch3_music/index.js:1338`).
    pub fn new() -> Self {
        Self {
            tempo: DEFAULT_TEMPO,
            targets: HashMap::new(),
        }
    }

    /// Get current stage tempo in BPM (`scratch3_music/index.js:1333-1339`).
    pub const fn tempo(&self) -> f64 {
        self.tempo
    }

    /// Set stage tempo, clamped to `20..=500` BPM (`scratch3_music/index.js:1300-1303`).
    pub fn set_tempo(&mut self, tempo_bpm: f64) {
        self.tempo = clamp_tempo(tempo_bpm);
    }

    /// Change stage tempo by `delta`, clamped to `20..=500` BPM (`scratch3_music/index.js:1310-1314`).
    pub fn change_tempo(&mut self, delta_bpm: f64) {
        self.tempo = clamp_tempo(self.tempo + delta_bpm);
    }

    /// Convert beats to seconds using the current stage tempo (`scratch3_music/index.js:1216-1218`).
    pub fn beats_to_seconds(&self, beats: f64) -> f64 {
        beats_to_seconds(beats, self.tempo)
    }

    /// Get a target's 1-indexed instrument ID (`1..=21`).
    pub fn instrument_for(&self, target_id: &str) -> u8 {
        self.targets
            .get(target_id)
            .map_or(1, |s| s.instrument_id)
    }

    /// Set a target's instrument (`1..=21`, wrapped) (`scratch3_music/index.js:1261-1293`).
    pub fn set_instrument(&mut self, target_id: &str, inst_num: f64) {
        let id = wrap_instrument_id(inst_num);
        self.targets
            .entry(target_id.to_owned())
            .or_default()
            .instrument_id = id;
    }

    /// Set a target's instrument from a legacy MIDI program number (`scratch3_music/index.js:1272-1274`).
    pub fn set_midi_instrument(&mut self, target_id: &str, midi_inst: f64) {
        let id = midi_instrument_to_scratch_id(midi_inst);
        self.targets
            .entry(target_id.to_owned())
            .or_default()
            .instrument_id = id;
    }

    /// Clone a source target's music state (`scratch3_music/index.js:745-752`).
    pub fn clone_target_state(&mut self, source_id: &str, new_id: &str) {
        if let Some(state) = self.targets.get(source_id).copied() {
            self.targets.insert(new_id.to_owned(), state);
        }
    }

    /// Synthesize a note for a target at the current tempo (`scratch3_music/index.js:1054-1168`).
    pub fn synthesize_target_note(
        &self,
        target_id: &str,
        midi_note: f64,
        beats: f64,
        volume_percent: f64,
        sample_rate: u32,
    ) -> StereoPcmBuffer {
        let clamped_beats = clamp_beats(beats);
        // "play note for 0 beats" is silent (scratch3_music/index.js:1061-1063)
        if clamped_beats <= 0.0 {
            return StereoPcmBuffer {
                sample_rate,
                samples: Vec::new(),
            };
        }
        let duration_sec = self.beats_to_seconds(clamped_beats);
        let inst_id = self.instrument_for(target_id);
        synthesize_note(inst_id, midi_note, duration_sec, volume_percent, sample_rate)
    }

    /// Synthesize a drum hit (`scratch3_music/index.js:972-1028`).
    /// Note: "play drum for 0 beats" still triggers the drum hit (`scratch3_music/index.js:1061-1062`).
    pub fn synthesize_target_drum(
        &self,
        drum_num: f64,
        volume_percent: f64,
        sample_rate: u32,
    ) -> StereoPcmBuffer {
        let drum_id = wrap_drum_id(drum_num);
        synthesize_drum(drum_id, volume_percent, sample_rate)
    }
}

/// Deterministic xorshift64 PRNG for noise percussion & breath transients (no external crate).
struct DeterministicNoise {
    state: u64,
}

impl DeterministicNoise {
    fn new(seed: u64) -> Self {
        Self {
            state: seed.max(0x9E37_79B9_7F4A_7C15),
        }
    }

    #[inline]
    fn next_f64(&mut self) -> f64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        // Map to [-1.0, 1.0]
        ((x >> 11) as f64 / ((1u64 << 53) as f64)) * 2.0 - 1.0
    }
}

/// ADSR envelope parameters in seconds / linear sustain level.
#[derive(Clone, Copy)]
struct Adsr {
    attack: f64,
    decay: f64,
    sustain: f64,
    release: f64,
}

impl Adsr {
    #[inline]
    fn gain(&self, t: f64, note_duration: f64) -> f64 {
        if t < 0.0 {
            return 0.0;
        }
        let base_env = if t < self.attack && self.attack > 0.0 {
            t / self.attack
        } else if t < self.attack + self.decay && self.decay > 0.0 {
            let progress = (t - self.attack) / self.decay;
            1.0 - (1.0 - self.sustain) * progress
        } else {
            self.sustain
        };

        if t <= note_duration {
            base_env
        } else if self.release > 0.0 {
            let rel_t = (t - note_duration) / self.release;
            if rel_t >= 1.0 {
                0.0
            } else {
                base_env * (1.0 - rel_t)
            }
        } else {
            0.0
        }
    }
}

/// Pure-Rust deterministic stereo PCM synthesizer for Scratch melodic notes (`1..=21`).
///
/// Produces an interleaved stereo `f32` buffer containing the note duration plus the
/// instrument's upstream release tail (`scratch3_music/index.js:1144-1151`), scaled by
/// `volume_percent` (`0..=100`, clamped to `0..=200` for headroom).
pub fn synthesize_note(
    instrument_id: u8,
    midi_note: f64,
    duration_sec: f64,
    volume_percent: f64,
    sample_rate: u32,
) -> StereoPcmBuffer {
    if sample_rate == 0 || !duration_sec.is_finite() || duration_sec <= 0.0 {
        return StereoPcmBuffer {
            sample_rate,
            samples: Vec::new(),
        };
    }

    let info = instrument_info(instrument_id);
    let clamped_note = clamp_midi_note(midi_note);
    let freq = midi_note_to_freq(clamped_note);
    let volume = (volume_percent / 100.0).clamp(0.0, 2.0);
    let release = info.release_time.max(DEFAULT_RELEASE_TIME_SEC);
    let total_sec = (duration_sec + release).min(120.0);
    let frames = (total_sec * sample_rate as f64).ceil() as usize;

    let adsr = match info.timbre {
        InstrumentTimbre::Piano => Adsr { attack: 0.005, decay: 0.25, sustain: 0.35, release },
        InstrumentTimbre::ElectricPiano => Adsr { attack: 0.006, decay: 0.30, sustain: 0.40, release },
        InstrumentTimbre::Organ => Adsr { attack: 0.012, decay: 0.05, sustain: 0.85, release },
        InstrumentTimbre::Pluck => Adsr { attack: 0.003, decay: 0.22, sustain: 0.12, release },
        InstrumentTimbre::ElectricGuitar => Adsr { attack: 0.004, decay: 0.18, sustain: 0.45, release },
        InstrumentTimbre::Bass => Adsr { attack: 0.008, decay: 0.20, sustain: 0.50, release },
        InstrumentTimbre::Bowed => Adsr { attack: 0.060, decay: 0.10, sustain: 0.80, release },
        InstrumentTimbre::Brass => Adsr { attack: 0.035, decay: 0.08, sustain: 0.78, release },
        InstrumentTimbre::WoodwindReed => Adsr { attack: 0.025, decay: 0.08, sustain: 0.75, release },
        InstrumentTimbre::Clarinet => Adsr { attack: 0.020, decay: 0.07, sustain: 0.78, release },
        InstrumentTimbre::Flute => Adsr { attack: 0.040, decay: 0.06, sustain: 0.80, release },
        InstrumentTimbre::Choir => Adsr { attack: 0.090, decay: 0.12, sustain: 0.82, release },
        InstrumentTimbre::Mallet => Adsr { attack: 0.002, decay: 0.18, sustain: 0.10, release },
        InstrumentTimbre::Bell => Adsr { attack: 0.002, decay: 0.35, sustain: 0.15, release },
        InstrumentTimbre::SynthLead => Adsr { attack: 0.008, decay: 0.10, sustain: 0.72, release },
        InstrumentTimbre::SynthPad => Adsr { attack: 0.120, decay: 0.20, sustain: 0.80, release },
    };

    let mut noise = DeterministicNoise::new(
        ((info.id as u64) << 32) ^ (clamped_note.to_bits().wrapping_mul(0x517C_C1B7_2722_0A95)),
    );
    let mut samples = Vec::with_capacity(frames * 2);
    let nyquist = sample_rate as f64 * 0.48;
    let sr = sample_rate as f64;

    for i in 0..frames {
        let t = i as f64 / sr;
        let env = adsr.gain(t, duration_sec);
        let phase = TAU * freq * t;

        let raw = match info.timbre {
            InstrumentTimbre::Piano => {
                let damp = (-t * 2.2).exp();
                let mut s = phase.sin();
                if freq * 2.0 < nyquist {
                    s += 0.45 * damp * (2.0 * phase).sin();
                }
                if freq * 3.0 < nyquist {
                    s += 0.22 * damp * damp * (3.0 * phase).sin();
                }
                if freq * 4.0 < nyquist {
                    s += 0.10 * damp * damp * (4.0 * phase).sin();
                }
                s * 0.58
            }
            InstrumentTimbre::ElectricPiano => {
                let bell = (-t * 7.0).exp();
                let mut s = phase.sin();
                if freq * 2.0 < nyquist {
                    s += 0.30 * (2.0 * phase).sin();
                }
                if freq * 7.0 < nyquist {
                    s += 0.16 * bell * (7.0 * phase).sin();
                }
                s * 0.65
            }
            InstrumentTimbre::Organ => {
                let mut s = phase.sin();
                if freq * 2.0 < nyquist {
                    s += 0.55 * (2.0 * phase).sin();
                }
                if freq * 3.0 < nyquist {
                    s += 0.35 * (3.0 * phase).sin();
                }
                if freq * 4.0 < nyquist {
                    s += 0.25 * (4.0 * phase).sin();
                }
                s * 0.44
            }
            InstrumentTimbre::Pluck => {
                let bright = (-t * 6.5).exp();
                let mut s = phase.sin();
                for k in 2..=6 {
                    let kf = k as f64;
                    if freq * kf < nyquist {
                        s += (bright.powf(kf * 0.45) / kf) * (kf * phase).sin();
                    }
                }
                s * 0.62
            }
            InstrumentTimbre::ElectricGuitar => {
                let bright = (-t * 3.5).exp();
                let mut s = phase.sin();
                for k in 2..=7 {
                    let kf = k as f64;
                    if freq * kf < nyquist {
                        s += (0.65 * bright / kf) * (kf * phase).sin();
                    }
                }
                // Soft saturation for electric bite
                (s * 1.15).tanh() * 0.60
            }
            InstrumentTimbre::Bass => {
                let mut s = phase.sin();
                if freq * 2.0 < nyquist {
                    s += 0.40 * (-t * 3.0).exp() * (2.0 * phase).sin();
                }
                if freq * 3.0 < nyquist {
                    s += 0.15 * (-t * 5.0).exp() * (3.0 * phase).sin();
                }
                s * 0.68
            }
            InstrumentTimbre::Bowed => {
                let vib = 1.0 + 0.004 * (TAU * 5.5 * t).sin();
                let p = TAU * freq * vib * t;
                let mut s = p.sin();
                for k in 2..=6 {
                    let kf = k as f64;
                    if freq * kf < nyquist {
                        s += (0.7 / kf) * (kf * p).sin();
                    }
                }
                s * 0.46
            }
            InstrumentTimbre::Brass => {
                let swell = (t / 0.08).min(1.0);
                let mut s = phase.sin();
                for k in 2..=7 {
                    let kf = k as f64;
                    if freq * kf < nyquist {
                        s += (swell * 0.8 / kf.powf(0.9)) * (kf * phase).sin();
                    }
                }
                s * 0.42
            }
            InstrumentTimbre::WoodwindReed => {
                let mut s = phase.sin();
                for k in 2..=5 {
                    let kf = k as f64;
                    if freq * kf < nyquist {
                        let weight = if k % 2 == 1 { 0.6 / kf } else { 0.35 / kf };
                        s += weight * (kf * phase).sin();
                    }
                }
                s * 0.55
            }
            InstrumentTimbre::Clarinet => {
                // Hollow odd-harmonic woodwind spectrum
                let mut s = phase.sin();
                for &k in &[3u32, 5, 7] {
                    let kf = k as f64;
                    if freq * kf < nyquist {
                        s += (0.85 / kf) * (kf * phase).sin();
                    }
                }
                s * 0.62
            }
            InstrumentTimbre::Flute => {
                let breath = (-t * 14.0).exp() * 0.12 * noise.next_f64();
                let vib = (TAU * 5.0 * t).sin() * 0.003;
                let p = TAU * freq * (1.0 + vib) * t;
                let mut s = p.sin();
                if freq * 2.0 < nyquist {
                    s += 0.18 * (2.0 * p).sin();
                }
                (s + breath) * 0.72
            }
            InstrumentTimbre::Choir => {
                let vib = (TAU * 5.2 * t).sin() * 0.005;
                let p = TAU * freq * (1.0 + vib) * t;
                let detuned = TAU * freq * 1.003 * t;
                let s = 0.55 * p.sin() + 0.35 * detuned.sin() + 0.22 * (2.0 * p).sin();
                s * 0.65
            }
            InstrumentTimbre::Mallet => {
                let body = (-t * 5.0).exp() * phase.sin();
                let overtone = if freq * 4.0 < nyquist {
                    0.25 * (-t * 18.0).exp() * (4.0 * phase).sin()
                } else {
                    0.0
                };
                (body + overtone) * 0.78
            }
            InstrumentTimbre::Bell => {
                let p1 = phase.sin();
                let p2 = if freq * 2.756 < nyquist {
                    0.40 * (-t * 6.0).exp() * (2.756 * phase).sin()
                } else {
                    0.0
                };
                let p3 = if freq * 5.404 < nyquist {
                    0.20 * (-t * 11.0).exp() * (5.404 * phase).sin()
                } else {
                    0.0
                };
                (p1 + p2 + p3) * 0.58
            }
            InstrumentTimbre::SynthLead => {
                // Band-limited saw + square blend
                let mut s = 0.0;
                for k in 1..=8 {
                    let kf = k as f64;
                    if freq * kf < nyquist {
                        let amp = if k % 2 == 1 { 1.0 / kf } else { 0.45 / kf };
                        s += amp * (kf * phase).sin();
                    }
                }
                s * 0.45
            }
            InstrumentTimbre::SynthPad => {
                // Warm detuned chorus pair
                let p_l = TAU * freq * 0.997 * t;
                let p_r = TAU * freq * 1.003 * t;
                let s = 0.45 * phase.sin()
                    + 0.30 * p_l.sin()
                    + 0.30 * p_r.sin()
                    + 0.18 * (2.0 * phase).sin();
                s * 0.55
            }
        };

        // Subtle stereo spread on choir/pad; centered mono-compatible on others
        let (l, r) = match info.timbre {
            InstrumentTimbre::SynthPad | InstrumentTimbre::Choir => {
                let pan_mod = 0.08 * (TAU * 1.5 * t).sin();
                (raw * (1.0 - pan_mod), raw * (1.0 + pan_mod))
            }
            _ => (raw, raw),
        };

        let left = (l * env * volume).clamp(-1.0, 1.0) as f32;
        let right = (r * env * volume).clamp(-1.0, 1.0) as f32;
        samples.push(left);
        samples.push(right);
    }

    StereoPcmBuffer {
        sample_rate,
        samples,
    }
}

/// Pure-Rust deterministic stereo PCM synthesizer for Scratch's 18 drum IDs (`1..=18`).
pub fn synthesize_drum(drum_id: u8, volume_percent: f64, sample_rate: u32) -> StereoPcmBuffer {
    if sample_rate == 0 {
        return StereoPcmBuffer {
            sample_rate,
            samples: Vec::new(),
        };
    }

    let id = wrap_drum_id(drum_id as f64);
    let volume = (volume_percent / 100.0).clamp(0.0, 2.0);
    let duration_sec = match id {
        4 => 0.70,            // Crash Cymbal
        5 | 12 | 17 => 0.45,  // Open Hi-Hat, Triangle, Vibraslap
        1 | 2 | 7 | 8 | 14 | 16 | 18 => 0.28,
        _ => 0.18,
    };

    let frames = (duration_sec * sample_rate as f64).ceil() as usize;
    let sr = sample_rate as f64;
    let mut noise = DeterministicNoise::new(0xD00D_F00D_0000_0000u64 | (id as u64));
    let mut samples = Vec::with_capacity(frames * 2);
    let mut prev_noise = 0.0;

    for i in 0..frames {
        let t = i as f64 / sr;
        let n = noise.next_f64();
        let hp_noise = n - prev_noise;
        prev_noise = n;

        let s = match id {
            // (1) Snare Drum: 185Hz body + snappy noise
            1 => {
                let body = (-t * 22.0).exp() * (TAU * (185.0 - 45.0 * t.min(0.1)) * t).sin();
                let snare = (-t * 15.0).exp() * hp_noise * 0.55;
                (0.65 * body + snare) * 0.80
            }
            // (2) Bass Drum: exponential pitch-drop sine + click
            2 => {
                let freq = 48.0 + 115.0 * (-t * 36.0).exp();
                let body = (-t * 11.0).exp() * (TAU * freq * t).sin();
                let click = (-t * 140.0).exp() * n * 0.25;
                (body + click) * 0.90
            }
            // (3) Side Stick: short sharp woody click
            3 => (-t * 55.0).exp() * ((TAU * 820.0 * t).sin() + 0.45 * (TAU * 1680.0 * t).sin()) * 0.65,
            // (4) Crash Cymbal: shimmering metallic partials + long high-passed wash
            4 => {
                let env = (-t * 4.2).exp();
                let metal = (TAU * 311.0 * t).sin()
                    + (TAU * 467.0 * t).sin()
                    + (TAU * 719.0 * t).sin()
                    + (TAU * 1091.0 * t).sin();
                env * (0.20 * metal + 0.45 * hp_noise) * 0.72
            }
            // (5) Open Hi-Hat
            5 => {
                let env = (-t * 8.5).exp();
                let metal = (TAU * 523.0 * t).sin() + (TAU * 809.0 * t).sin() + (TAU * 1361.0 * t).sin();
                env * (0.18 * metal + 0.55 * hp_noise) * 0.68
            }
            // (6) Closed Hi-Hat
            6 => {
                let env = (-t * 48.0).exp();
                let metal = (TAU * 613.0 * t).sin() + (TAU * 997.0 * t).sin();
                env * (0.18 * metal + 0.60 * hp_noise) * 0.70
            }
            // (7) Tambourine: jingle bursts + bright noise
            7 => {
                let jingle = 0.5 + 0.5 * (TAU * 32.0 * t).sin();
                (-t * 11.0).exp() * jingle * (0.45 * hp_noise + 0.25 * (TAU * 2850.0 * t).sin()) * 0.75
            }
            // (8) Hand Clap: 3 staggered bursts + tail
            8 => {
                let burst = if t < 0.012 || (0.015..0.026).contains(&t) || (0.029..0.040).contains(&t) {
                    1.0
                } else {
                    (-((t - 0.040).max(0.0)) * 22.0).exp() * 0.75
                };
                burst * (0.65 * hp_noise + 0.35 * n) * 0.70
            }
            // (9) Claves: pure woody 2.5kHz resonant hit
            9 => (-t * 42.0).exp() * (TAU * 2520.0 * t).sin() * 0.85,
            // (10) Wood Block: 780Hz + 1560Hz hollow ping
            10 => (-t * 36.0).exp() * ((TAU * 780.0 * t).sin() + 0.35 * (TAU * 1590.0 * t).sin()) * 0.75,
            // (11) Cowbell: classic 560Hz + 845Hz metallic dual-oscillator
            11 => (-t * 18.0).exp() * ((TAU * 560.0 * t).sin() + 0.85 * (TAU * 845.0 * t).sin()) * 0.50,
            // (12) Triangle: high bright inharmonic partials
            12 => {
                (-t * 6.0).exp()
                    * ((TAU * 2140.0 * t).sin()
                        + 0.60 * (TAU * 3420.0 * t).sin()
                        + 0.35 * (TAU * 5180.0 * t).sin())
                    * 0.45
            }
            // (13) Bongo: crisp high membrane pitch drop
            13 => {
                let f = 260.0 + 120.0 * (-t * 45.0).exp();
                (-t * 24.0).exp() * (TAU * f * t).sin() * 0.85
            }
            // (14) Conga: warmer lower membrane pitch drop
            14 => {
                let f = 170.0 + 80.0 * (-t * 30.0).exp();
                (-t * 15.0).exp() * (TAU * f * t).sin() * 0.85
            }
            // (15) Cabasa: tight granular scrape noise
            15 => {
                let grains = 0.5 + 0.5 * (TAU * 55.0 * t).sin();
                (-t * 24.0).exp() * grains * hp_noise * 0.65
            }
            // (16) Guiro: rhythmic ridged scrape pulses
            16 => {
                let ridges = (0.5 + 0.5 * (TAU * 42.0 * t).sin()).powi(2);
                (-t * 9.0).exp() * ridges * (0.50 * hp_noise + 0.35 * (TAU * 1150.0 * t).sin()) * 0.75
            }
            // (17) Vibraslap: decaying wooden rattle
            17 => {
                let rattle = 0.5 + 0.5 * (TAU * 28.0 * t).sin();
                (-t * 5.5).exp() * rattle * (0.45 * n + 0.45 * (TAU * 920.0 * t).sin()) * 0.70
            }
            // (18) Cuica: nasal upward pitch glide
            _ => {
                let f = 290.0 + 210.0 * (t / duration_sec).min(1.0);
                let env = (t / 0.015).min(1.0) * (-t * 10.0).exp();
                env * ((TAU * f * t).sin() + 0.40 * (TAU * 2.0 * f * t).sin()) * 0.62
            }
        };

        let sample = (s * volume).clamp(-1.0, 1.0) as f32;
        samples.push(sample);
        samples.push(sample);
    }

    StereoPcmBuffer {
        sample_rate,
        samples,
    }
}
