//! Keyboard event capture. The Vim layer removes the events it owns from egui's event queue
//! before widgets run, so a Normal-mode `j` never reaches a hidden text field, a slider or the
//! running project.

use egui::{Context, Event, Key, Modifiers};

/// One captured key press (or committed text event).
#[derive(Clone, Debug, PartialEq)]
pub struct VimKey {
    pub key: Option<Key>,
    pub text: String,
    pub modifiers: Modifiers,
    pub repeat: bool,
}

impl VimKey {
    pub fn from_key(key: Key, modifiers: Modifiers, repeat: bool) -> Self {
        Self {
            key: Some(key),
            text: String::new(),
            modifiers,
            repeat,
        }
    }

    pub fn from_text(text: String) -> Self {
        Self {
            key: None,
            text,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
    }

    pub fn is(&self, key: Key) -> bool {
        self.key == Some(key)
    }

    pub fn is_escape(&self) -> bool {
        self.is(Key::Escape) || (self.modifiers.ctrl && self.is(Key::OpenBracket))
    }

    pub fn is_enter(&self) -> bool {
        self.is(Key::Enter)
    }

    pub fn is_shift(&self) -> bool {
        self.modifiers.shift
    }

    pub fn is_ctrl(&self) -> bool {
        self.modifiers.ctrl
    }

    pub fn is_command(&self) -> bool {
        self.modifiers.command
    }

    /// The shifted character for letter keys, or the text payload for IME/`Event::Text`.
    pub fn char(&self) -> Option<char> {
        if let Some(key) = self.key {
            return key_char(key);
        }
        self.text.chars().next()
    }

    /// The key as a lower-case character, ignoring Shift. Used for counts and commands.
    pub fn lower(&self) -> Option<char> {
        let ch = self.char()?;
        Some(ch.to_ascii_lowercase())
    }

    pub fn is_digit(&self) -> Option<u32> {
        let ch = self.char()?;
        // A leading zero starts a count only when a count is already being accumulated; the
        // parser decides that. `0` alone is the line-start motion.
        ch.to_digit(10)
    }
}

fn key_char(key: Key) -> Option<char> {
    Some(match key {
        Key::A => 'a',
        Key::B => 'b',
        Key::C => 'c',
        Key::D => 'd',
        Key::E => 'e',
        Key::F => 'f',
        Key::G => 'g',
        Key::H => 'h',
        Key::I => 'i',
        Key::J => 'j',
        Key::K => 'k',
        Key::L => 'l',
        Key::M => 'm',
        Key::N => 'n',
        Key::O => 'o',
        Key::P => 'p',
        Key::Q => 'q',
        Key::R => 'r',
        Key::S => 's',
        Key::T => 't',
        Key::U => 'u',
        Key::V => 'v',
        Key::W => 'w',
        Key::X => 'x',
        Key::Y => 'y',
        Key::Z => 'z',
        Key::Num0 => '0',
        Key::Num1 => '1',
        Key::Num2 => '2',
        Key::Num3 => '3',
        Key::Num4 => '4',
        Key::Num5 => '5',
        Key::Num6 => '6',
        Key::Num7 => '7',
        Key::Num8 => '8',
        Key::Num9 => '9',
        Key::Colon => ':',
        Key::Semicolon => ';',
        Key::Comma => ',',
        Key::Period => '.',
        Key::Slash => '/',
        Key::Backslash => '\\',
        Key::OpenBracket => '[',
        Key::CloseBracket => ']',
        Key::Minus => '-',
        Key::Equals => '=',
        Key::Plus => '+',
        Key::Quote => '\'',
        Key::Backtick => '`',
        Key::Questionmark => '?',
        Key::Pipe => '|',
        Key::Space => ' ',
        _ => return None,
    })
}

/// Drain the events Vim owns. Returns the captured keys and leaves everything else in the queue.
///
/// `capture_all` is used by Normal/Visual/Pointer/Help. `escape_only` is used by Insert/Command/
/// Search, where the real text widget keeps ownership of everything except the Vim escape.
pub fn drain(ctx: &Context, capture_all: bool, escape_only: bool) -> Vec<VimKey> {
    if !capture_all && !escape_only {
        return Vec::new();
    }

    let mut captured = Vec::new();
    ctx.input_mut(|input| {
        let events = std::mem::take(&mut input.events);
        let mut kept = Vec::with_capacity(events.len());
        for event in events {
            match event {
                Event::Key {
                    key,
                    pressed,
                    repeat,
                    modifiers,
                    ..
                } => {
                    let escape = key == Key::Escape || (modifiers.ctrl && key == Key::OpenBracket);
                    if escape_only {
                        if pressed && escape {
                            captured.push(VimKey::from_key(key, modifiers, repeat));
                        } else {
                            kept.push(Event::Key {
                                key,
                                physical_key: None,
                                pressed,
                                repeat,
                                modifiers,
                            });
                        }
                        continue;
                    }
                    if !pressed {
                        // Drop releases for keys Vim owns. Widgets read presses; keeping a release
                        // without its press would confuse keyboard state.
                        continue;
                    }
                    if is_app_shortcut(key, modifiers) {
                        kept.push(Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat,
                            modifiers,
                        });
                    } else {
                        captured.push(VimKey::from_key(key, modifiers, repeat));
                    }
                }
                Event::Text(text) if capture_all => {
                    // In Normal/Visual/Pointer mode printable text must not leak into a text
                    // widget. Domains use the key event for the actual command; the text payload
                    // is kept for IME/fuzzy input.
                    captured.push(VimKey::from_text(text));
                }
                other => kept.push(other),
            }
        }
        input.events = kept;
    });
    captured
}

/// Application shortcuts that always belong to RustWarp/TurboWarp, not to Vim. On macOS these are
/// Command shortcuts; elsewhere `Modifiers::command` is Ctrl, which is why Vim's Ctrl bindings
/// (Ctrl+r, Ctrl+o, ...) are not in this list.
pub fn is_app_shortcut(key: Key, modifiers: Modifiers) -> bool {
    if !modifiers.command || modifiers.alt {
        return false;
    }
    matches!(
        key,
        Key::S | Key::O | Key::Z | Key::Y | Key::C | Key::X | Key::V | Key::A | Key::F
    )
}
