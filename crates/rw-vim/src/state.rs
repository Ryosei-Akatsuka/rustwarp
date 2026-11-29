//! Global modal state shared by every editor surface.

use egui::{Id, Pos2};
use serde::{Deserialize, Serialize};

use crate::command::{CommandKind, CommandLineState};
use crate::focus::FocusRegistry;
use crate::pointer::PointerState;
use crate::settings::VimSettings;

/// The active modal mode. `StageInput` is the escape hatch that hands the keyboard back to the
/// running project instead of the Vim layer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Visual,
    VisualLine,
    VisualBlock,
    Command,
    Search,
    Help,
    Pointer,
    StageInput,
}

impl Mode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Insert => "INSERT",
            Self::Visual => "VISUAL",
            Self::VisualLine => "V-LINE",
            Self::VisualBlock => "V-BLOCK",
            Self::Command => "COMMAND",
            Self::Search => "SEARCH",
            Self::Help => "HELP",
            Self::Pointer => "POINTER",
            Self::StageInput => "STAGE",
        }
    }

    pub const fn is_visual(self) -> bool {
        matches!(self, Self::Visual | Self::VisualLine | Self::VisualBlock)
    }
}

/// A navigable region of the editor. Scopes are stacked; modals push on top of the editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    #[default]
    Editor,
    MenuBar,
    Menu,
    Tabs,
    StageHeader,
    Stage,
    SpriteList,
    SpriteInfo,
    StageSelector,
    AssetList,
    Workspace,
    Flyout,
    Paint,
    Sound,
    Backpack,
    Modal,
    CommandLine,
    Help,
    Pointer,
}

impl Scope {
    /// Editor panes in `Ctrl+w w` cycle order. Modals and overlays are excluded.
    pub const PANES: &'static [Scope] = &[
        Scope::MenuBar,
        Scope::Tabs,
        Scope::StageHeader,
        Scope::Stage,
        Scope::SpriteList,
        Scope::SpriteInfo,
        Scope::StageSelector,
        Scope::AssetList,
        Scope::Workspace,
        Scope::Paint,
        Scope::Sound,
        Scope::Backpack,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::MenuBar => "menu",
            Self::Menu => "menu",
            Self::Tabs => "tabs",
            Self::StageHeader => "stage header",
            Self::Stage => "stage",
            Self::SpriteList => "sprites",
            Self::SpriteInfo => "sprite",
            Self::StageSelector => "backdrops",
            Self::AssetList => "assets",
            Self::Workspace => "workspace",
            Self::Flyout => "flyout",
            Self::Paint => "paint",
            Self::Sound => "sound",
            Self::Backpack => "backpack",
            Self::Modal => "modal",
            Self::CommandLine => "command",
            Self::Help => "help",
            Self::Pointer => "pointer",
        }
    }
}

/// A transient status message shown next to the mode badge.
#[derive(Clone, Debug)]
pub struct Message {
    pub text: String,
    pub until: f64,
}

impl Message {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            until: f64::INFINITY,
        }
    }

    pub fn timed(text: impl Into<String>, seconds: f64, now: f64) -> Self {
        Self {
            text: text.into(),
            until: now + seconds,
        }
    }

    pub fn visible(&self, now: f64) -> bool {
        now <= self.until
    }
}

/// The one and only Vim state. Stored in egui temporary data (see `lib.rs`), not in `AppState`,
/// so `rw-core` stays UI-framework independent.
#[derive(Clone, Debug)]
pub struct VimState {
    pub enabled: bool,
    pub settings: VimSettings,
    pub mode: Mode,
    pub scope: Scope,
    pub scope_stack: Vec<Scope>,
    pub count: Option<u32>,
    pub pending: String,
    pub keys: Vec<crate::key::VimKey>,
    pub capturing: bool,
    pub focus: FocusRegistry,
    pub pointer: PointerState,
    pub command: Option<CommandLineState>,
    pub search_text: String,
    pub search_backwards: bool,
    pub help: bool,
    pub message: Option<Message>,
    /// The egui text-edit id that must be surrendered when leaving Insert mode.
    pub insert_focus: Option<Id>,
    /// Set by surface adapters when they want the HUD to show a target description.
    pub status: String,
    /// Surface-specific `:help` rows appended after the shared table.
    pub extra_help: Vec<(String, String)>,
    /// Surface-specific which-key rows for the current pending prefix.
    pub which_key_rows: Vec<String>,
    /// Cursor position used by the virtual pointer before it has been placed.
    pub last_pointer_pos: Option<Pos2>,
    /// Scratch extension commands (intercepted by `:` handlers) can put a one-shot payload here.
    pub command_payload: Option<String>,
    /// The kind of the most recently opened command line. Domain adapters use this after
    /// `rw_vim::show` returns a `Submit` event because the event itself carries only the text.
    pub last_command_kind: Option<CommandKind>,
}

impl Default for VimState {
    fn default() -> Self {
        Self {
            enabled: false,
            settings: VimSettings::default(),
            mode: Mode::Normal,
            scope: Scope::Editor,
            scope_stack: Vec::new(),
            count: None,
            pending: String::new(),
            keys: Vec::new(),
            capturing: false,
            focus: FocusRegistry::default(),
            pointer: PointerState::default(),
            command: None,
            search_text: String::new(),
            search_backwards: false,
            help: false,
            message: None,
            insert_focus: None,
            status: String::new(),
            extra_help: Vec::new(),
            which_key_rows: Vec::new(),
            last_pointer_pos: None,
            command_payload: None,
            last_command_kind: None,
        }
    }
}

impl VimState {
    pub fn is_normal(&self) -> bool {
        self.mode == Mode::Normal
    }

    pub fn is_insert(&self) -> bool {
        self.mode == Mode::Insert
    }

    pub fn is_visual(&self) -> bool {
        self.mode.is_visual()
    }

    pub fn take_count(&mut self) -> Option<u32> {
        self.count.take()
    }

    pub fn count_or(&mut self, default: u32) -> u32 {
        self.count.take().unwrap_or(default)
    }

    pub fn clear_pending(&mut self) {
        self.pending.clear();
        self.count = None;
    }

    /// Take the keys captured for this frame. Surface adapters call this exactly once.
    pub fn take_keys(&mut self) -> Vec<crate::key::VimKey> {
        std::mem::take(&mut self.keys)
    }

    /// Peek at the next captured key without consuming it.
    pub fn peek_key(&self) -> Option<&crate::key::VimKey> {
        self.keys.first()
    }

    /// Remove and return the next captured key.
    pub fn next_key(&mut self) -> Option<crate::key::VimKey> {
        if self.keys.is_empty() {
            None
        } else {
            Some(self.keys.remove(0))
        }
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        if !mode.is_visual() {
            self.pending.clear();
        }
    }

    pub fn enter_insert(&mut self, focus: Option<Id>) {
        self.mode = Mode::Insert;
        self.insert_focus = focus;
        self.clear_pending();
    }

    pub fn leave_insert(&mut self) {
        self.mode = Mode::Normal;
        self.insert_focus = None;
        self.clear_pending();
    }

    pub fn set_extra_help(&mut self, rows: impl IntoIterator<Item = (String, String)>) {
        self.extra_help = rows.into_iter().collect();
    }

    pub fn set_which_key(&mut self, rows: impl IntoIterator<Item = String>) {
        self.which_key_rows = rows.into_iter().collect();
    }

    pub fn set_message(&mut self, text: impl Into<String>) {
        self.message = Some(Message::new(text));
    }

    pub fn flash(&mut self, text: impl Into<String>, seconds: f64, now: f64) {
        self.message = Some(Message::timed(text, seconds, now));
    }
}
