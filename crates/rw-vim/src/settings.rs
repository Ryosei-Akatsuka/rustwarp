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

    /// Apply one `:set` option. Returns a user-facing error for unknown options.
    pub fn apply_option(&mut self, option: &str) -> Result<(), String> {
        let option = option.trim();
        if option.is_empty() {
            return Err("missing option".into());
        }
        let (name, value) = match option.split_once('=') {
            Some((name, value)) => (name.trim(), Some(value.trim())),
            None => (option, None),
        };
        match (name, value) {
            ("vim", None) => self.enabled = true,
            ("novim", None) => self.enabled = false,
            ("hud", None) => self.hud = true,
            ("nohud", None) => self.hud = false,
            ("whichkey", None) => self.which_key = true,
            ("nowhichkey", None) => self.which_key = false,
            ("statusline", None) => self.status_line = true,
            ("nostatusline", None) => self.status_line = false,
            ("pointer", None) => self.pointer_fallback = true,
            ("nopointer", None) => self.pointer_fallback = false,
            ("toggle", None) => self.toggle_shortcut = true,
            ("notoggle", None) => self.toggle_shortcut = false,
            ("scrolloff", Some(value)) => {
                let parsed = value
                    .parse::<f32>()
                    .map_err(|_| format!("scrolloff: not a number: {value}"))?;
                if !parsed.is_finite() {
                    return Err(format!("scrolloff: not a finite number: {value}"));
                }
                self.scroll_off = parsed.clamp(0.0, 0.45);
            }
            ("navigation", Some(value)) => {
                self.navigation = match value {
                    "preorder" | "pre-order" => Navigation::PreOrder,
                    "stack" => Navigation::Stack,
                    _ => {
                        return Err(format!(
                            "navigation: expected preorder or stack, got {value}"
                        ));
                    }
                };
            }
            ("commandhistory", Some(value)) => {
                let parsed = value
                    .parse::<usize>()
                    .map_err(|_| format!("commandhistory: not a number: {value}"))?;
                self.command_history = parsed.clamp(1, 10_000);
            }
            _ => return Err(format!("unknown option: {option}")),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_boolean_options() {
        let mut settings = VimSettings::default();
        settings.apply_option("vim").unwrap();
        assert!(settings.enabled);
        settings.apply_option("novim").unwrap();
        assert!(!settings.enabled);
        settings.apply_option("nohud").unwrap();
        assert!(!settings.hud);
        settings.apply_option("hud").unwrap();
        assert!(settings.hud);
    }

    #[test]
    fn applies_values_and_clamps() {
        let mut settings = VimSettings::default();
        settings.apply_option("scrolloff=0.4").unwrap();
        assert_eq!(settings.scroll_off, 0.4);
        settings.apply_option("scrolloff=9").unwrap();
        assert_eq!(settings.scroll_off, 0.45);
        settings.apply_option("navigation=stack").unwrap();
        assert_eq!(settings.navigation, Navigation::Stack);
        settings.apply_option("navigation=preorder").unwrap();
        assert_eq!(settings.navigation, Navigation::PreOrder);
        settings.apply_option("commandhistory=500").unwrap();
        assert_eq!(settings.command_history, 500);
    }

    #[test]
    fn rejects_unknown_options() {
        let mut settings = VimSettings::default();
        assert!(settings.apply_option("nonsense").is_err());
        assert!(settings.apply_option("navigation=sideways").is_err());
        assert!(settings.apply_option("scrolloff=nan").is_err());
    }
}
