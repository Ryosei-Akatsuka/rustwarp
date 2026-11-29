//! `[count] [register] operator motion/text-object` state machine.
//!
//! The parser is deliberately independent of egui and the workspace: it consumes abstract
//! [`KeyInput`]s and returns either a pending state (HUD shows `d`, `di`, `2g`, ...) or a resolved
//! command. That makes every key sequence unit-testable.

use super::motions::{Motion, Viewport};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Delete,
    Yank,
    Change,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Subject {
    Motion(Motion),
    Current,
    ToEnd,
    TextObject { modifier: char, selector: char },
    VisualRange { line: bool, blocks: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertIntent {
    InsideTop,
    InsideEnd,
    Below,
    Above,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Center {
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Simple {
    Paste { before: bool },
    DeleteCurrent,
    DeleteToEnd,
    YankCurrent,
    Undo,
    Redo,
    Dot,
    InsertBlock(InsertIntent),
    EditValue { last: bool },
    EditField,
    Search { forward: bool },
    SearchRepeat { forward: bool },
    SearchWord { forward: bool },
    GotoDefinition,
    JumpBack,
    JumpForward,
    Center(Center),
    ScrollHalf { down: bool },
    ScrollPage { down: bool },
    ScrollLine { down: bool },
    Zoom(i32),
    RunStack,
    TabPayload { forward: bool },
    ChangeOlder,
    ChangeNewer,
    ReselectVisual,
    PasteSelect,
    VisualBlock,
    FlashJump(char),
    SetMark(char),
    JumpMark(char),
    RecordMacro(char),
    PlayMacro(Option<char>),
    RepeatFind { forward: bool },
    Command,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Pending,
    Cancel,
    Motion {
        motion: Motion,
        count: u32,
    },
    Operator {
        op: Op,
        subject: Subject,
        count: u32,
        register: Option<char>,
    },
    Visual {
        line: bool,
        count: u32,
    },
    Simple {
        kind: Simple,
        count: u32,
        register: Option<char>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prefix {
    G,
    Z,
    Find { forward: bool, till: bool },
    MarkSet,
    MarkJump,
    MacroRecord,
    MacroPlay,
    Flash,
    Register,
}

#[derive(Clone, Debug, Default)]
pub struct Parser {
    count: Option<u32>,
    op: Option<Op>,
    op_count: Option<u32>,
    modifier: Option<char>,
    prefix: Option<Prefix>,
    register: Option<char>,
    last_find: Option<(bool, bool, char)>,
}

impl Parser {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_pending(&self) -> bool {
        self.op.is_some()
            || self.count.is_some()
            || self.op_count.is_some()
            || self.modifier.is_some()
            || self.prefix.is_some()
            || self.register.is_some()
    }

    pub fn count(&self) -> Option<u32> {
        self.count
    }

    pub fn pending_text(&self) -> String {
        let mut out = String::new();
        if let Some(count) = self.count {
            out.push_str(&count.to_string());
        }
        if let Some(register) = self.register {
            out.push('"');
            out.push(register);
        }
        if let Some(op) = self.op {
            out.push(match op {
                Op::Delete => 'd',
                Op::Yank => 'y',
                Op::Change => 'c',
            });
        }
        if let Some(count) = self.op_count {
            out.push_str(&count.to_string());
        }
        if let Some(modifier) = self.modifier {
            out.push(modifier);
        }
        match self.prefix {
            Some(Prefix::G) => out.push('g'),
            Some(Prefix::Z) => out.push('z'),
            Some(Prefix::Find { forward, till }) => {
                out.push(if forward {
                    if till { 't' } else { 'f' }
                } else if till {
                    'T'
                } else {
                    'F'
                });
            }
            Some(Prefix::MarkSet) => out.push('m'),
            Some(Prefix::MarkJump) => out.push('\''),
            Some(Prefix::MacroRecord) => out.push('q'),
            Some(Prefix::MacroPlay) => out.push('@'),
            Some(Prefix::Flash) => out.push('s'),
            Some(Prefix::Register) => out.push('"'),
            None => {}
        }
        out
    }

    fn total_count(&self) -> u32 {
        let before = self.count.unwrap_or(1).max(1) as u64;
        let after = self.op_count.unwrap_or(1).max(1) as u64;
        before.saturating_mul(after).min(1_000_000) as u32
    }

    fn take_register(&mut self) -> Option<char> {
        self.register.take()
    }

    fn clear_operator(&mut self) {
        self.op = None;
        self.op_count = None;
        self.modifier = None;
        self.count = None;
        self.register = None;
    }

    fn complete(&mut self) {
        self.count = None;
        self.op = None;
        self.op_count = None;
        self.modifier = None;
        self.prefix = None;
        self.register = None;
    }

    fn operator(&mut self, subject: Subject) -> Output {
        let Some(op) = self.op else {
            return Output::Cancel;
        };
        let output = Output::Operator {
            op,
            subject,
            count: self.total_count(),
            register: self.take_register(),
        };
        self.complete();
        output
    }

    fn motion(&mut self, motion: Motion) -> Output {
        if self.op.is_some() {
            self.operator(Subject::Motion(motion))
        } else {
            let output = Output::Motion {
                motion,
                count: self.total_count(),
            };
            self.complete();
            output
        }
    }

    fn simple(&mut self, kind: Simple) -> Output {
        if self.op.is_some() {
            // A stray operator is cancelled by an unrelated command, like Vim.
            self.clear_operator();
            return Output::Cancel;
        }
        let output = Output::Simple {
            kind,
            count: self.total_count(),
            register: self.take_register(),
        };
        self.complete();
        output
    }

    pub fn feed(&mut self, key: KeyInput) -> Output {
        // Register argument (`"a`, `"A`, `"0`, `"-`, `"+`).
        if self.prefix == Some(Prefix::Register) {
            self.prefix = None;
            if let Some(ch) = key.ch
                && (ch.is_ascii_alphabetic() || matches!(ch, '0' | '-' | '+' | '*' | '"'))
            {
                self.register = Some(ch);
                return Output::Pending;
            }
            self.clear_operator();
            return Output::Cancel;
        }

        match self.prefix {
            Some(Prefix::Find { forward, till }) => {
                self.prefix = None;
                let Some(ch) = key.ch else {
                    self.clear_operator();
                    return Output::Cancel;
                };
                self.last_find = Some((forward, till, ch));
                let motion = Motion::Find { forward, till, ch };
                return self.motion(motion);
            }
            Some(Prefix::MarkSet) => {
                self.prefix = None;
                return match key.ch.filter(char::is_ascii_lowercase) {
                    Some(ch) => self.simple(Simple::SetMark(ch)),
                    None => Output::Cancel,
                };
            }
            Some(Prefix::MarkJump) => {
                self.prefix = None;
                return match key.ch.filter(char::is_ascii_lowercase) {
                    Some(ch) => self.simple(Simple::JumpMark(ch)),
                    None => Output::Cancel,
                };
            }
            Some(Prefix::MacroRecord) => {
                self.prefix = None;
                return match key.ch.filter(char::is_ascii_lowercase) {
                    Some(ch) => self.simple(Simple::RecordMacro(ch)),
                    None => Output::Cancel,
                };
            }
            Some(Prefix::MacroPlay) => {
                self.prefix = None;
                return match key.ch {
                    Some('@') => self.simple(Simple::PlayMacro(None)),
                    Some(ch) if ch.is_ascii_lowercase() => self.simple(Simple::PlayMacro(Some(ch))),
                    _ => Output::Cancel,
                };
            }
            Some(Prefix::G) => {
                self.prefix = None;
                let no_count_operator = self.op.is_none() && self.count.is_none();
                return match key.ch {
                    Some('g') => {
                        self.motion(Motion::NthStack(self.count.unwrap_or(1).max(1) as usize))
                    }
                    Some('d') => self.simple(Simple::GotoDefinition),
                    Some('t') if no_count_operator => {
                        self.simple(Simple::TabPayload { forward: true })
                    }
                    Some('T') if no_count_operator => {
                        self.simple(Simple::TabPayload { forward: false })
                    }
                    Some(';') => self.simple(Simple::ChangeOlder),
                    Some(',') => self.simple(Simple::ChangeNewer),
                    Some('v') => self.simple(Simple::ReselectVisual),
                    Some('p') => self.simple(Simple::PasteSelect),
                    _ => {
                        self.clear_operator();
                        Output::Cancel
                    }
                };
            }
            Some(Prefix::Flash) => {
                self.prefix = None;
                return match key.ch {
                    Some(ch) => self.simple(Simple::FlashJump(ch)),
                    None => Output::Cancel,
                };
            }
            Some(Prefix::Z) => {
                self.prefix = None;
                return match key.ch {
                    Some('z') => self.simple(Simple::Center(Center::Middle)),
                    Some('t') => self.simple(Simple::Center(Center::Top)),
                    Some('b') => self.simple(Simple::Center(Center::Bottom)),
                    _ => {
                        self.clear_operator();
                        Output::Cancel
                    }
                };
            }
            _ => {}
        }

        // Text-object modifier after an operator.
        if let Some(modifier) = self.modifier {
            self.modifier = None;
            let Some(selector) = key.ch.filter(|ch| "wbsBcS".contains(*ch)) else {
                self.clear_operator();
                return Output::Cancel;
            };
            return self.operator(Subject::TextObject { modifier, selector });
        }

        // Digits. A leading `0` is the line-start motion, not a count.
        if let Some(ch) = key.ch
            && ch.is_ascii_digit()
            && (ch != '0' || self.count.is_some() || self.op_count.is_some())
        {
            let digit = ch.to_digit(10).unwrap_or(0);
            let target = if self.op.is_some() {
                &mut self.op_count
            } else {
                &mut self.count
            };
            *target = Some(target.unwrap_or(0).saturating_mul(10).saturating_add(digit));
            return Output::Pending;
        }

        if key.enter {
            if self.op.is_some() {
                self.clear_operator();
                return Output::Cancel;
            }
            return self.simple(Simple::EditField);
        }

        let Some(ch) = key.ch else {
            return Output::Cancel;
        };

        // Ctrl chords.
        if key.ctrl {
            return match ch.to_ascii_lowercase() {
                'r' => self.simple(Simple::Redo),
                'd' => self.simple(Simple::ScrollHalf { down: true }),
                'u' => self.simple(Simple::ScrollHalf { down: false }),
                'f' => self.simple(Simple::ScrollPage { down: true }),
                'b' => self.simple(Simple::ScrollPage { down: false }),
                'e' => self.simple(Simple::ScrollLine { down: true }),
                'y' => self.simple(Simple::ScrollLine { down: false }),
                'o' => self.simple(Simple::JumpBack),
                'i' => self.simple(Simple::JumpForward),
                'v' => self.simple(Simple::VisualBlock),
                _ => Output::Cancel,
            };
        }

        // An operator is armed.
        if self.op.is_some() {
            if ch == 'i' || ch == 'a' {
                self.modifier = Some(ch);
                return Output::Pending;
            }
            if ch == 'g' {
                self.prefix = Some(Prefix::G);
                return Output::Pending;
            }
            if Some(ch) == self.op_char() {
                return self.operator(Subject::Current);
            }
            if ch == 'G' || (ch == 'g' && key.shift) {
                return self.motion(Motion::Last);
            }
            if let Some(motion) = motion_key(ch, key.shift) {
                return self.motion(motion);
            }
            if let Some((forward, till)) = find_key(ch) {
                self.prefix = Some(Prefix::Find { forward, till });
                return Output::Pending;
            }
            if ch == '/' || ch == '?' {
                self.prefix = None;
                return self.simple(Simple::Search { forward: ch == '/' });
            }
            self.clear_operator();
            return Output::Cancel;
        }

        // Register prefix.
        if ch == '"' {
            self.prefix = Some(Prefix::Register);
            return Output::Pending;
        }

        // Operators.
        if let Some(op) = op_key(ch) {
            self.op = Some(op);
            return Output::Pending;
        }

        match ch {
            'g' => {
                self.prefix = Some(Prefix::G);
                Output::Pending
            }
            'z' => {
                self.prefix = Some(Prefix::Z);
                Output::Pending
            }
            's' => {
                self.prefix = Some(Prefix::Flash);
                Output::Pending
            }
            'm' => {
                self.prefix = Some(Prefix::MarkSet);
                Output::Pending
            }
            '\'' | '`' => {
                self.prefix = Some(Prefix::MarkJump);
                Output::Pending
            }
            'q' => {
                self.prefix = Some(Prefix::MacroRecord);
                Output::Pending
            }
            '@' => {
                self.prefix = Some(Prefix::MacroPlay);
                Output::Pending
            }
            'f' | 't' | 'F' | 'T' => {
                let (forward, till) = find_key(ch).unwrap();
                self.prefix = Some(Prefix::Find { forward, till });
                Output::Pending
            }
            'v' => {
                let count = self.total_count();
                self.count = None;
                Output::Visual { line: false, count }
            }
            'V' => {
                let count = self.total_count();
                self.count = None;
                Output::Visual { line: true, count }
            }
            'x' => self.simple(Simple::DeleteCurrent),
            'D' => self.simple(Simple::DeleteToEnd),
            'Y' => self.simple(Simple::YankCurrent),
            'p' => self.simple(Simple::Paste { before: false }),
            'P' => self.simple(Simple::Paste { before: true }),
            'u' => self.simple(Simple::Undo),
            '.' => self.simple(Simple::Dot),
            'i' => self.simple(Simple::InsertBlock(InsertIntent::InsideTop)),
            'a' => self.simple(Simple::InsertBlock(InsertIntent::InsideEnd)),
            'o' => self.simple(Simple::InsertBlock(InsertIntent::Below)),
            'O' => self.simple(Simple::InsertBlock(InsertIntent::Above)),
            'I' => self.simple(Simple::EditValue { last: false }),
            'A' => self.simple(Simple::EditValue { last: true }),
            '/' => self.simple(Simple::Search { forward: true }),
            '?' => self.simple(Simple::Search { forward: false }),
            'n' => self.simple(Simple::SearchRepeat { forward: true }),
            'N' => self.simple(Simple::SearchRepeat { forward: false }),
            '*' => self.simple(Simple::SearchWord { forward: true }),
            '#' => self.simple(Simple::SearchWord { forward: false }),
            ';' => self.simple(Simple::RepeatFind { forward: true }),
            ',' => self.simple(Simple::RepeatFind { forward: false }),
            '+' => self.simple(Simple::Zoom(1)),
            '-' => self.simple(Simple::Zoom(-1)),
            'r' => self.simple(Simple::RunStack),
            ':' => self.simple(Simple::Command),
            _ => {
                if let Some(motion) = motion_key(ch, key.shift) {
                    return self.motion(motion);
                }
                Output::Cancel
            }
        }
    }

    fn op_char(&self) -> Option<char> {
        self.op.map(|op| match op {
            Op::Delete => 'd',
            Op::Yank => 'y',
            Op::Change => 'c',
        })
    }
}

fn op_key(ch: char) -> Option<Op> {
    match ch {
        'd' => Some(Op::Delete),
        'y' => Some(Op::Yank),
        'c' => Some(Op::Change),
        _ => None,
    }
}

fn find_key(ch: char) -> Option<(bool, bool)> {
    match ch {
        'f' => Some((true, false)),
        't' => Some((true, true)),
        'F' => Some((false, false)),
        'T' => Some((false, true)),
        _ => None,
    }
}

fn motion_key(ch: char, _shift: bool) -> Option<Motion> {
    Some(match ch {
        'h' => Motion::ArgPrev,
        'l' => Motion::ArgNext,
        'j' => Motion::Next,
        'k' => Motion::Prev,
        'w' => Motion::NextStack,
        'b' => Motion::PrevStack,
        '0' => Motion::LineStart,
        '$' => Motion::LineEnd,
        'G' => Motion::Last,
        'H' => Motion::Viewport(Viewport::Top),
        'M' => Motion::Viewport(Viewport::Middle),
        'L' => Motion::Viewport(Viewport::Bottom),
        '{' => Motion::Boundary { forward: false },
        '}' => Motion::Boundary { forward: true },
        '(' => Motion::ArgPrev,
        ')' => Motion::ArgNext,
        '%' => Motion::ParentOrChild,
        _ => return None,
    })
}

/// One normalized key press. Created from [`rw_vim::VimKey`] in the editor adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyInput {
    pub ch: Option<char>,
    pub ctrl: bool,
    pub shift: bool,
    pub enter: bool,
}

impl KeyInput {
    pub fn ch(ch: char) -> Self {
        Self {
            ch: Some(ch),
            ctrl: false,
            shift: ch.is_ascii_uppercase(),
            enter: false,
        }
    }

    pub fn upper(ch: char) -> Self {
        Self {
            ch: Some(ch),
            ctrl: false,
            shift: true,
            enter: false,
        }
    }

    pub fn enter() -> Self {
        Self {
            ch: None,
            ctrl: false,
            shift: false,
            enter: true,
        }
    }

    pub fn from_vim(key: &rw_vim::VimKey) -> Option<Self> {
        // Text events duplicate the key event for printable input; commands use key events.
        key.key?;
        if key.is_enter() {
            return Some(Self::enter());
        }
        if key.is_escape() {
            return None;
        }
        let mut input = Self {
            ch: shifted_char(key),
            // App shortcuts (Cmd/Ctrl+S, …) are filtered by `rw_vim::begin_frame`; anything left
            // with Ctrl belongs to Vim even on platforms where Ctrl is also `command`.
            ctrl: key.modifiers.ctrl,
            shift: key.modifiers.shift,
            enter: false,
        };
        // egui reports punctuation as its unshifted key; recover the shifted symbol.
        if let (Some(ch), true) = (input.ch, key.modifiers.shift)
            && ch.is_ascii_lowercase()
        {
            input.ch = Some(ch.to_ascii_uppercase());
        }
        Some(input)
    }
}

fn shifted_char(key: &rw_vim::VimKey) -> Option<char> {
    use egui::Key;
    let shift = key.modifiers.shift;
    let plain = |ch: char| Some(ch);
    match key.key? {
        Key::Num0 if shift => plain(')'),
        Key::Num1 if shift => plain('!'),
        Key::Num2 if shift => plain('@'),
        Key::Num3 if shift => plain('#'),
        Key::Num4 if shift => plain('$'),
        Key::Num5 if shift => plain('%'),
        Key::Num6 if shift => plain('^'),
        Key::Num7 if shift => plain('&'),
        Key::Num8 if shift => plain('*'),
        Key::Num9 if shift => plain('('),
        Key::Slash if shift => plain('?'),
        Key::Semicolon if shift => plain(':'),
        Key::Quote if shift => plain('"'),
        Key::OpenBracket if shift => plain('{'),
        Key::CloseBracket if shift => plain('}'),
        Key::Equals if shift => plain('+'),
        Key::Comma if shift => plain('<'),
        Key::Period if shift => plain('>'),
        Key::Backslash if shift => plain('|'),
        Key::Minus if shift => plain('_'),
        // Arrow aliases match the generic focus navigation contract.
        Key::ArrowDown => plain('j'),
        Key::ArrowUp => plain('k'),
        Key::ArrowLeft => plain('h'),
        Key::ArrowRight => plain('l'),
        _ => key.char(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(parser: &mut Parser, keys: &str) -> Output {
        let mut last = Output::Pending;
        for ch in keys.chars() {
            let input = if ch.is_ascii_uppercase() {
                KeyInput::upper(ch)
            } else {
                KeyInput::ch(ch)
            };
            last = parser.feed(input);
        }
        last
    }

    #[test]
    fn counts_and_operators_resolve_to_one_command() {
        let mut parser = Parser::default();
        assert_eq!(feed(&mut parser, "2d3"), Output::Pending);
        assert_eq!(parser.pending_text(), "2d3");
        assert_eq!(
            feed(&mut parser, "j"),
            Output::Operator {
                op: Op::Delete,
                subject: Subject::Motion(Motion::Next),
                count: 6,
                register: None,
            }
        );
        assert!(!parser.is_pending());
    }

    #[test]
    fn dd_and_text_objects() {
        let mut parser = Parser::default();
        assert_eq!(feed(&mut parser, "d"), Output::Pending);
        assert_eq!(
            feed(&mut parser, "d"),
            Output::Operator {
                op: Op::Delete,
                subject: Subject::Current,
                count: 1,
                register: None,
            }
        );
        assert_eq!(feed(&mut parser, "di"), Output::Pending);
        assert_eq!(
            feed(&mut parser, "w"),
            Output::Operator {
                op: Op::Delete,
                subject: Subject::TextObject {
                    modifier: 'i',
                    selector: 'w'
                },
                count: 1,
                register: None,
            }
        );
    }

    #[test]
    fn registers_and_special_operators() {
        let mut parser = Parser::default();
        assert_eq!(feed(&mut parser, "\"a2"), Output::Pending);
        assert_eq!(
            feed(&mut parser, "yy"),
            Output::Operator {
                op: Op::Yank,
                subject: Subject::Current,
                count: 2,
                register: Some('a'),
            }
        );
        let mut parser = Parser::default();
        assert_eq!(
            feed(&mut parser, "3x"),
            Output::Simple {
                kind: Simple::DeleteCurrent,
                count: 3,
                register: None,
            }
        );
    }

    #[test]
    fn g_and_z_prefixes_and_search() {
        let mut parser = Parser::default();
        assert_eq!(feed(&mut parser, "2g"), Output::Pending);
        assert_eq!(
            feed(&mut parser, "g"),
            Output::Motion {
                motion: Motion::NthStack(2),
                count: 2,
            }
        );
        assert_eq!(
            feed(&mut parser, "zt"),
            Output::Simple {
                kind: Simple::Center(Center::Top),
                count: 1,
                register: None,
            }
        );
        assert_eq!(
            feed(&mut parser, "n"),
            Output::Simple {
                kind: Simple::SearchRepeat { forward: true },
                count: 1,
                register: None,
            }
        );
    }

    #[test]
    fn find_motion_remembers_character() {
        let mut parser = Parser::default();
        assert_eq!(feed(&mut parser, "df"), Output::Pending);
        assert_eq!(
            feed(&mut parser, "x"),
            Output::Operator {
                op: Op::Delete,
                subject: Subject::Motion(Motion::Find {
                    forward: true,
                    till: false,
                    ch: 'x'
                }),
                count: 1,
                register: None,
            }
        );
    }
}
