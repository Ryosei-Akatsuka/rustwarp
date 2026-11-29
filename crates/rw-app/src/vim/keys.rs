//! Normalize the key stream captured by `rw-vim`.
//!
//! `egui-winit` pushes both a key event and a text event for every printable key press. The
//! order differs by backend: native pushes `Event::Key` then `Event::Text`
//! (`egui-winit-0.37.0/src/lib.rs:1155-1181`), the Web backend delivered `Text` first in testing.
//! The text event is redundant for the editor's key parsers and actively harmful: the pane leader
//! took `\` as the prefix and the duplicate cancelled it, and a bare `g` met its own text twin and
//! resolved as `gg`.
//!
//! Web builds can also deliver the leader only as `Event::Text("\\")`, so a standalone text
//! backslash is promoted to `Key::Backslash`. A shifted backslash is accepted when the text
//! payload says `\` (a US `Shift+\` says `|` and stays the pipe motion).

use egui::{Key, Modifiers};
use rw_vim::VimKey;

/// Collapse the text twin of every key press (in either order) and normalize a backslash leader.
pub fn normalize(keys: Vec<VimKey>) -> Vec<VimKey> {
    let mut out = Vec::with_capacity(keys.len());
    let mut index = 0;

    while index < keys.len() {
        let event = &keys[index];
        let Some(code) = event.key else {
            // A text event followed by its own key event: the key carries the command, so drop
            // the text regardless of backend ordering.
            if keys
                .get(index + 1)
                .filter(|next| next.key.is_some())
                .is_some_and(|next| {
                    next.key == Some(Key::IntlBackslash) || is_text_twin(next, &event.text)
                })
            {
                index += 1;
                continue;
            }
            // No key event: a Web engine (or an IME) delivered the characters as text.
            if event.text == "\\" {
                out.push(VimKey::from_key(
                    Key::Backslash,
                    Modifiers::NONE,
                    event.repeat,
                ));
            } else {
                out.push(event.clone());
            }
            index += 1;
            continue;
        };

        let mut key = event.clone();
        let mut code = code;
        let was_intl_backslash = code == Key::IntlBackslash;
        if was_intl_backslash {
            // JIS keyboards report the `\` key as `IntlBackslash`; egui has no character for it.
            // Treat it as the same leader and drop its character payload.
            key.key = Some(Key::Backslash);
            code = Key::Backslash;
        }
        if code == Key::Backslash {
            let next_text = keys
                .get(index + 1)
                .filter(|next| next.key.is_none())
                .map(|next| next.text.as_str())
                .unwrap_or_default();
            let prev_text = index
                .checked_sub(1)
                .and_then(|prev| keys.get(prev))
                .filter(|prev| prev.key.is_none())
                .map(|prev| prev.text.as_str())
                .unwrap_or_default();
            // Keep Shift only when the adjacent text says the physical key produced `|`; a
            // layout that needs Shift to type `\` still works as the pane leader.
            if next_text != "|" && prev_text != "|" {
                key.modifiers.shift = false;
            }
        }

        let mut drop_twin = (was_intl_backslash
            && keys
                .get(index + 1)
                .is_some_and(|next| next.key.is_none() && next.text.chars().count() == 1))
            || keys
                .get(index + 1)
                .filter(|next| next.key.is_none())
                .is_some_and(|next| is_text_twin(&key, &next.text));
        if code == Key::Backslash
            && keys
                .get(index + 1)
                .is_some_and(|next| next.key.is_none() && next.text == "\\")
        {
            drop_twin = true;
        }
        out.push(key);
        index += 1;
        if drop_twin {
            index += 1;
        }
    }

    out
}

/// True when `text` is exactly the printable character of `key` (case-insensitive for letters).
fn is_text_twin(key: &VimKey, text: &str) -> bool {
    let Some(key_char) = key.char() else {
        return false;
    };
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(text_char), None) if text_char.eq_ignore_ascii_case(&key_char)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key) -> VimKey {
        VimKey::from_key(key, Modifiers::NONE, false)
    }

    fn shifted(key: Key) -> VimKey {
        VimKey::from_key(key, Modifiers::SHIFT, false)
    }

    fn text(text: &str) -> VimKey {
        VimKey::from_text(text.into())
    }

    #[test]
    fn drops_the_text_twin_in_native_order() {
        let keys = normalize(vec![key(Key::J), text("j"), key(Key::L), text("l")]);
        assert_eq!(keys, vec![key(Key::J), key(Key::L)]);
    }

    #[test]
    fn drops_the_text_twin_in_web_order() {
        let keys = normalize(vec![text("j"), key(Key::J), text("l"), key(Key::L)]);
        assert_eq!(keys, vec![key(Key::J), key(Key::L)]);
    }

    #[test]
    fn keeps_a_shifted_symbol_text_payload() {
        // `Shift+1` is `!`: the text is not a duplicate of `Key::Num1`'s unshifted char.
        let keys = normalize(vec![shifted(Key::Num1), text("!")]);
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0].key, Some(Key::Num1));
        assert_eq!(keys[1].text, "!");
    }

    #[test]
    fn promotes_a_standalone_text_backslash() {
        let keys = normalize(vec![text("\\"), key(Key::M)]);
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0].key, Some(Key::Backslash));
        assert!(keys[0].modifiers.is_none());
        assert_eq!(keys[1].key, Some(Key::M));
    }

    #[test]
    fn drops_the_backslash_twin_in_both_orders_and_tolerates_shift() {
        for events in [
            vec![key(Key::Backslash), text("\\"), key(Key::M)],
            vec![text("\\"), key(Key::Backslash), key(Key::M)],
            vec![shifted(Key::Backslash), text("\\"), key(Key::M)],
        ] {
            let keys = normalize(events);
            assert_eq!(keys.len(), 2);
            assert_eq!(keys[0].key, Some(Key::Backslash));
            assert!(!keys[0].modifiers.shift);
            assert_eq!(keys[1].key, Some(Key::M));
        }
    }

    #[test]
    fn intl_backslash_is_the_same_leader_in_both_orders() {
        for events in [
            vec![key(Key::IntlBackslash), text("\\"), key(Key::M)],
            vec![text("\\"), key(Key::IntlBackslash), key(Key::M)],
            vec![key(Key::IntlBackslash), text("¥"), key(Key::M)],
        ] {
            let keys = normalize(events);
            assert_eq!(keys.len(), 2);
            assert_eq!(keys[0].key, Some(Key::Backslash));
            assert_eq!(keys[1].key, Some(Key::M));
        }
    }

    #[test]
    fn keeps_a_shifted_backslash_pipe_in_both_orders() {
        for events in [
            vec![shifted(Key::Backslash), text("|")],
            vec![text("|"), shifted(Key::Backslash)],
        ] {
            let keys = normalize(events);
            let backslash = keys
                .iter()
                .find(|key| key.key == Some(Key::Backslash))
                .expect("backslash");
            assert!(backslash.modifiers.shift);
        }
    }

    #[test]
    fn keeps_multichar_ime_text() {
        let keys = normalize(vec![text("かな")]);
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].text, "かな");
    }
}
