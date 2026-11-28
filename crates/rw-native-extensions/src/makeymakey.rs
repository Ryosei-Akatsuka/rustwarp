//! Scratch 3.0 Makey Makey extension (`makeymakey`).
//!
//! Ported from `reference/scratch-vm/src/extensions/scratch3_makeymakey/index.js`.
//!
//! License: GPL-3.0-only (ported from LLK/TurboWarp scratch-vm).

use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};

/// Maximum number of recent key presses retained for sequence matching
/// (`scratch3_makeymakey/index.js:17`).
pub const KEY_BUFFER_LENGTH: usize = 100;

/// Duration in milliseconds that a completed sequence hat remains true before resetting
/// (`scratch3_makeymakey/index.js:23`: `SEQUENCE_HAT_TIMEOUT = 100`).
pub const SEQUENCE_TIMEOUT_MS: u64 = 100;

/// Canonical Makey Makey key IDs (`scratch3_makeymakey/index.js:28-48`).
pub const KEY_ID_SPACE: &str = "SPACE";
pub const KEY_ID_LEFT: &str = "LEFT";
pub const KEY_ID_RIGHT: &str = "RIGHT";
pub const KEY_ID_UP: &str = "UP";
pub const KEY_ID_DOWN: &str = "DOWN";

/// Menu item for the `when [KEY] key pressed` hat (`scratch3_makeymakey/index.js:212-259`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MakeyKeyMapping {
    /// Block argument / menu value (`SPACE`, `UP`, ..., `w`, `a`, `s`, `d`, `f`, `g`).
    pub menu_value: &'static str,
    /// Scratch keyboard IO key name (`space`, `up arrow`, ..., `w`, `a`, `s`, `d`, `f`, `g`).
    pub scratch_key: &'static str,
}

/// Exact 11 keys exposed by Scratch's Makey Makey `KEY` menu
/// (`scratch3_makeymakey/index.js:54-60, 212-259`).
pub const MAKEY_KEY_MAPPINGS: &[MakeyKeyMapping] = &[
    MakeyKeyMapping { menu_value: KEY_ID_SPACE, scratch_key: "space" },
    MakeyKeyMapping { menu_value: KEY_ID_UP, scratch_key: "up arrow" },
    MakeyKeyMapping { menu_value: KEY_ID_DOWN, scratch_key: "down arrow" },
    MakeyKeyMapping { menu_value: KEY_ID_RIGHT, scratch_key: "right arrow" },
    MakeyKeyMapping { menu_value: KEY_ID_LEFT, scratch_key: "left arrow" },
    MakeyKeyMapping { menu_value: "w", scratch_key: "w" },
    MakeyKeyMapping { menu_value: "a", scratch_key: "a" },
    MakeyKeyMapping { menu_value: "s", scratch_key: "s" },
    MakeyKeyMapping { menu_value: "d", scratch_key: "d" },
    MakeyKeyMapping { menu_value: "f", scratch_key: "f" },
    MakeyKeyMapping { menu_value: "g", scratch_key: "g" },
];

/// Default ordered key sequences offered by `when [SEQUENCE] pressed in order`
/// (`scratch3_makeymakey/index.js:152-165`).
pub const DEFAULT_SEQUENCES: &[&str] = &[
    "LEFT UP RIGHT",
    "RIGHT UP LEFT",
    "LEFT RIGHT",
    "RIGHT LEFT",
    "UP DOWN",
    "DOWN UP",
    "UP RIGHT DOWN LEFT",
    "UP LEFT DOWN RIGHT",
    "UP UP DOWN DOWN LEFT RIGHT LEFT RIGHT",
];

/// Map a Makey Makey block `KEY` argument to the Scratch keyboard IO key name
/// (`scratch3_makeymakey/index.js:54-60, 302-309`).
///
/// Converts `SPACE`/`LEFT`/`UP`/`RIGHT`/`DOWN` to `"space"`/`"left arrow"`/`"up arrow"`/
/// `"right arrow"`/`"down arrow"`, and passes other keys (such as `"w"`, `"a"`, `"s"`, `"d"`,
/// `"f"`, `"g"`, or arbitrary reporter strings) through unchanged.
pub fn makey_key_to_scratch_key(key_arg: &str) -> &str {
    match key_arg {
        KEY_ID_SPACE => "space",
        KEY_ID_LEFT => "left arrow",
        KEY_ID_UP => "up arrow",
        KEY_ID_RIGHT => "right arrow",
        KEY_ID_DOWN => "down arrow",
        other => other,
    }
}

/// Normalize a Scratch keyboard key event name into the buffer token format used for sequence
/// matching (`scratch3_makeymakey/index.js:318-323`).
///
/// Takes the first space-separated word and uppercases it (e.g. `"left arrow"` -> `"LEFT"`,
/// `"space"` -> `"SPACE"`, `"w"` -> `"W"`).
pub fn normalize_pressed_key_token(scratch_key: &str) -> String {
    scratch_key
        .split(' ')
        .next()
        .unwrap_or("")
        .to_uppercase()
}

/// Tracked key sequence entry (`scratch3_makeymakey/index.js:369-378`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SequenceEntry {
    tokens: Vec<String>,
    /// Timestamp (ms) when this sequence was last completed; expires after `SEQUENCE_TIMEOUT_MS`.
    completed_at_ms: Option<u64>,
}

/// Scratch 3.0 Makey Makey extension controller handling both `WHEN_KEY_PRESSED` and
/// `WHEN_CODE_PRESSED` hats (`scratch3_makeymakey/index.js:66-395`).
#[derive(Clone, Debug, Default)]
pub struct MakeyMakeyExtension {
    /// Alternates true/false each frame so edge-triggered key hats re-fire on held keys
    /// (`scratch3_makeymakey/index.js:79-84, 310`).
    frame_toggle: bool,
    /// FIFO buffer of recent normalized key tokens, capped at [`KEY_BUFFER_LENGTH`]
    /// (`scratch3_makeymakey/index.js:109, 323-327`).
    key_press_buffer: VecDeque<String>,
    /// Registered sequences keyed by uppercased sequence string
    /// (`scratch3_makeymakey/index.js:103, 369-378`).
    sequences: HashMap<String, SequenceEntry>,
}

impl MakeyMakeyExtension {
    /// Create a new Makey Makey extension controller.
    pub fn new() -> Self {
        Self::default()
    }

    /// Advance one runtime frame, toggling the `frame_toggle` used by `WHEN_KEY_PRESSED`
    /// (`scratch3_makeymakey/index.js:82-84`).
    pub fn tick_frame(&mut self) {
        self.frame_toggle = !self.frame_toggle;
    }

    /// Current state of the per-frame toggle (`scratch3_makeymakey/index.js:79`).
    pub const fn frame_toggle(&self) -> bool {
        self.frame_toggle
    }

    /// Clear the key press buffer (`PROJECT_STOP_ALL`, `scratch3_makeymakey/index.js:360-362`).
    pub fn clear_key_press_buffer(&mut self) {
        self.key_press_buffer.clear();
    }

    /// Inspect the current key press buffer tokens (oldest to newest).
    pub fn key_press_buffer(&self) -> &VecDeque<String> {
        &self.key_press_buffer
    }

    /// Evaluate the `when [KEY] key pressed` (`WHEN_KEY_PRESSED`) hat block
    /// (`scratch3_makeymakey/index.js:302-311`).
    pub fn when_key_pressed<F>(&self, key_arg: &str, is_key_down: F) -> bool
    where
        F: FnOnce(&str) -> bool,
    {
        let scratch_key = makey_key_to_scratch_key(key_arg);
        is_key_down(scratch_key) && self.frame_toggle
    }

    /// Register a space-separated key sequence for tracking (`scratch3_makeymakey/index.js:369-378`).
    /// Returns the canonical uppercased key if the sequence has at least 2 tokens.
    pub fn add_sequence(&mut self, sequence: &str) -> Option<String> {
        let canonical = sequence.to_uppercase();
        let tokens: Vec<String> = canonical
            .split(' ')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        if tokens.len() < 2 {
            return None;
        }
        let normalized_key = tokens.join(" ");
        self.sequences
            .entry(normalized_key.clone())
            .or_insert_with(|| SequenceEntry {
                tokens,
                completed_at_ms: None,
            });
        Some(normalized_key)
    }

    /// Record a `KEY_PRESSED` event at timestamp `now_ms` and mark any matching registered
    /// sequences as completed (`scratch3_makeymakey/index.js:318-355`).
    pub fn key_pressed(&mut self, scratch_key: &str, now_ms: u64) {
        let token = normalize_pressed_key_token(scratch_key);
        self.key_press_buffer.push_back(token);
        while self.key_press_buffer.len() > KEY_BUFFER_LENGTH {
            self.key_press_buffer.pop_front();
        }

        let buf_len = self.key_press_buffer.len();
        for entry in self.sequences.values_mut() {
            let seq_len = entry.tokens.len();
            if buf_len < seq_len {
                continue;
            }
            let start = buf_len - seq_len;
            let matched = entry
                .tokens
                .iter()
                .enumerate()
                .all(|(i, expected)| self.key_press_buffer[start + i] == *expected);
            if matched {
                entry.completed_at_ms = Some(now_ms);
            }
        }
    }

    /// Evaluate the `when [SEQUENCE] pressed in order` (`WHEN_CODE_PRESSED`) hat block at
    /// timestamp `now_ms` (`scratch3_makeymakey/index.js:385-394`).
    ///
    /// Automatically registers the sequence if not yet tracked, and expires completed flags
    /// once `now_ms - completed_at_ms >= SEQUENCE_TIMEOUT_MS` (100ms).
    pub fn when_code_pressed(&mut self, sequence: &str, now_ms: u64) -> bool {
        let Some(key) = self.add_sequence(sequence) else {
            return false;
        };
        let Some(entry) = self.sequences.get_mut(&key) else {
            return false;
        };
        match entry.completed_at_ms {
            Some(completed_at) if now_ms.saturating_sub(completed_at) < SEQUENCE_TIMEOUT_MS => true,
            Some(_) => {
                entry.completed_at_ms = None;
                false
            }
            None => false,
        }
    }
}
