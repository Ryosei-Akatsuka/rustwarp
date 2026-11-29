//! Persisted Vim preferences. Storage is platform specific and lives in `rw-app`; this module only
//! defines the serialized shape and defaults.

use serde::{Deserialize, Serialize};

use crate::state::Mode;

/// How `j`/`k` traverse the block workspace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Navigation {
    /// Pre-order traversal: `j`/`k` visit every block, entering and leaving C-blocks.
    #[default]
    PreOrder,
    /// Stack traversal: `j`/`k` move between top-level stacks; use `w`/`b` inside a stack.
    Stack,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct VimSettings {
    /// Off by default so the TurboWarp pixel gates and ordinary editing are untouched.
    pub enabled: bool,
    pub start_mode: Mode,
    pub hud: bool,
    pub which_key: bool,
    /// Fraction of the viewport kept above/below the cursor for `zz`-style scrolling.
    pub scroll_off: f32,
    pub navigation: Navigation,
    /// Show the mode badge at the bottom-left of the editor.
    pub status_line: bool,
    /// Allow `Ctrl+Alt+V` to toggle Vim without editing settings files.
    pub toggle_shortcut: bool,
    /// Maximum number of entries kept in `:` history.
    pub command_history: usize,
    /// Use the keyboard pointer when a surface has no semantic binding.
    pub pointer_fallback: bool,
}

impl Default for VimSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            start_mode: Mode::Normal,
            hud: true,
            which_key: true,
            scroll_off: 0.25,
            navigation: Navigation::PreOrder,
            status_line: true,
            toggle_shortcut: true,
            command_history: 100,
            pointer_fallback: true,
        }
    }
}

impl VimSettings {
    pub fn from_json(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}
