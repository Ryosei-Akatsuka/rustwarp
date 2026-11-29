//! Macro recording (`q{a-z}`) and replay (`@{a-z}`, `@@`).
//!
//! Macros record normalized keys, including counts, registers, `g`/`z` prefixes and find
//! characters, then feed them through the same parser on replay.

use std::collections::BTreeMap;

use super::parser::KeyInput;

#[derive(Clone, Debug, Default)]
pub struct Macros {
    macros: BTreeMap<char, Vec<KeyInput>>,
    recording: Option<(char, Vec<KeyInput>)>,
    last: Option<char>,
    /// Recursive `@a` guard.
    depth: u8,
}

impl Macros {
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    pub fn start(&mut self, name: char) {
        if name.is_ascii_lowercase() {
            self.recording = Some((name, Vec::new()));
        }
    }

    pub fn stop(&mut self) {
        if let Some((name, keys)) = self.recording.take() {
            self.macros.insert(name, keys);
            self.last = Some(name);
        }
    }

    pub fn record(&mut self, key: KeyInput) {
        if let Some((_, keys)) = &mut self.recording {
            keys.push(key);
        }
    }

    pub fn get(&self, name: char) -> Option<&[KeyInput]> {
        self.macros.get(&name).map(Vec::as_slice)
    }

    pub fn last(&self) -> Option<char> {
        self.last
    }

    pub fn set_last(&mut self, name: char) {
        self.last = Some(name);
    }

    pub fn enter_replay(&mut self) -> bool {
        if self.depth >= 16 {
            return false;
        }
        self.depth += 1;
        true
    }

    pub fn leave_replay(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }
}
