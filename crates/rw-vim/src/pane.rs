//! `Ctrl+w` pane navigation. The prefix is parsed centrally so every surface agrees on the
//! meaning of `h/j/k/l`, `w` and the direct pane letters.

use egui::Key;

use crate::focus::Direction;
use crate::key::VimKey;
use crate::state::{Mode, Scope, VimState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneCommand {
    Move(Direction),
    Cycle,
    Focus(Scope),
}

const PREFIX: &str = "Ctrl+w";

/// Parse the next pane command from the captured keys. Returns `None` while the prefix is pending.
/// The caller should run this before dispatching keys to the active surface.
pub fn parse(state: &mut VimState) -> Option<PaneCommand> {
    if state.mode != Mode::Normal && !state.mode.is_visual() {
        return None;
    }
    if !state.pending.is_empty() && state.pending != PREFIX {
        return None;
    }

    if state.pending.is_empty() {
        let is_prefix = state.keys.first().is_some_and(|key| {
            // `Ctrl+W` is the Vim binding, but browsers reserve it for closing a tab. A bare
            // backslash is the browser-safe leader and works in every surface.
            (key.modifiers.ctrl && key.is(Key::W))
                || (!key.modifiers.ctrl
                    && !key.modifiers.alt
                    && !key.modifiers.shift
                    && !key.modifiers.command
                    && key.is(Key::Backslash))
        });
        if !is_prefix {
            return None;
        }
        state.keys.remove(0);
        state.pending = PREFIX.to_owned();
        return None;
    }

    let Some(key) = state.keys.first() else {
        return None;
    };
    let command = pane_command(key);
    // An unknown continuation cancels the prefix and is left for the surface.
    if command.is_none() {
        state.pending.clear();
        return None;
    }
    state.keys.remove(0);
    state.pending.clear();
    command
}

fn pane_command(key: &VimKey) -> Option<PaneCommand> {
    let ch = key.lower()?;
    Some(match ch {
        'h' => PaneCommand::Move(Direction::Left),
        'j' => PaneCommand::Move(Direction::Down),
        'k' => PaneCommand::Move(Direction::Up),
        'l' => PaneCommand::Move(Direction::Right),
        'w' => PaneCommand::Cycle,
        'm' => PaneCommand::Focus(Scope::MenuBar),
        't' => PaneCommand::Focus(Scope::Tabs),
        's' => PaneCommand::Focus(Scope::SpriteList),
        'a' => PaneCommand::Focus(Scope::AssetList),
        'c' => PaneCommand::Focus(Scope::Workspace),
        'p' => PaneCommand::Focus(Scope::Paint),
        'o' => PaneCommand::Focus(Scope::Sound),
        'b' => PaneCommand::Focus(Scope::Backpack),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key::VimKey;

    fn key(ch: char) -> VimKey {
        let key = match ch {
            'w' => Key::W,
            'h' => Key::H,
            'j' => Key::J,
            'k' => Key::K,
            'l' => Key::L,
            'm' => Key::M,
            't' => Key::T,
            's' => Key::S,
            'a' => Key::A,
            'c' => Key::C,
            'p' => Key::P,
            'o' => Key::O,
            'b' => Key::B,
            _ => panic!("unhandled test key"),
        };
        VimKey::from_key(key, egui::Modifiers::NONE, false)
    }

    fn ctrl_w() -> VimKey {
        VimKey::from_key(Key::W, egui::Modifiers::CTRL, false)
    }

    #[test]
    fn parses_prefix_and_motion() {
        let mut state = VimState::default();
        state.keys = vec![ctrl_w(), key('h')];
        assert_eq!(parse(&mut state), None);
        assert_eq!(state.pending, PREFIX);
        assert_eq!(parse(&mut state), Some(PaneCommand::Move(Direction::Left)));
        assert!(state.pending.is_empty());
        assert!(state.keys.is_empty());
    }

    #[test]
    fn parses_the_backslash_leader() {
        let mut state = VimState::default();
        state.keys = vec![
            VimKey::from_key(Key::Backslash, egui::Modifiers::NONE, false),
            key('s'),
        ];
        assert_eq!(parse(&mut state), None);
        assert_eq!(
            parse(&mut state),
            Some(PaneCommand::Focus(Scope::SpriteList))
        );
    }

    #[test]
    fn parses_direct_panes() {
        for (ch, scope) in [
            ('m', Scope::MenuBar),
            ('t', Scope::Tabs),
            ('s', Scope::SpriteList),
            ('a', Scope::AssetList),
            ('c', Scope::Workspace),
            ('p', Scope::Paint),
            ('o', Scope::Sound),
            ('b', Scope::Backpack),
        ] {
            let mut state = VimState::default();
            state.pending = PREFIX.into();
            state.keys = vec![key(ch)];
            assert_eq!(parse(&mut state), Some(PaneCommand::Focus(scope)));
        }
    }

    #[test]
    fn unknown_continuation_cancels_prefix() {
        let mut state = VimState::default();
        state.pending = PREFIX.into();
        state.keys = vec![key('j')];
        state.pending = PREFIX.into();
        state.keys[0] = VimKey::from_key(Key::Z, egui::Modifiers::NONE, false);
        assert_eq!(parse(&mut state), None);
        assert!(state.pending.is_empty());
        assert_eq!(state.keys.len(), 1);
    }
}
