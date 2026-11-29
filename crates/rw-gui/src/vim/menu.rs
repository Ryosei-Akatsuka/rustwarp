//! Menu bar and dropdown adapter.
//!
//! The menu bar already paints every top-level item and dropdown row from explicit rects, so the
//! adapter only adds focus registration plus a keyboard cursor. The visual output is unchanged:
//! the focus ring is drawn by `rw-vim` at the `Foreground` layer, and the menu state machine is
//! the same one the mouse uses.
//!
//! Keys (while the focus is in [`rw_vim::Scope::MenuBar`] / [`rw_vim::Scope::Menu`]):
//!
//! | Key | Action |
//! | --- | --- |
//! | `h j k l` / arrows | move the focus ring |
//! | `Enter` / `Space` | open the menu / run the item / open a submenu |
//! | `l` | open the focused submenu (or run the item) |
//! | `h` | close the submenu, then the menu |
//! | `Esc` | close the submenu, then the menu |
//! | letters | type-to-search by label |

use egui::{Context, Key};
use rw_vim::{Scope, VimKey, VimState};

use super::{activate_focused, focus_scope};
use crate::menu_bar;

/// Whether a top-level menu is currently open.
pub fn is_open(ctx: &Context) -> bool {
    menu_bar::load_state(ctx).open.is_some()
}

/// Close the whole menu (top-level and submenu).
pub fn close(ctx: &Context) {
    let mut state = menu_bar::load_state(ctx);
    state.close();
    menu_bar::store_state(ctx, state);
    ctx.request_repaint();
}

/// Close the open submenu. Returns false when no submenu was open.
pub fn close_submenu(ctx: &Context) -> bool {
    let mut state = menu_bar::load_state(ctx);
    if state.sub.is_none() {
        return false;
    }
    state.sub = None;
    state.sub_pinned = false;
    state.sub_rect = None;
    state.last_sub = None;
    menu_bar::store_state(ctx, state);
    ctx.request_repaint();
    true
}

/// Handle menu-specific keys. Navigation keys fall through to the generic focus movement.
pub(crate) fn handle_key(ctx: &Context, vim: &mut VimState, key: &VimKey) -> bool {
    let scope = vim
        .focus
        .active()
        .map(|node| node.id.scope())
        .unwrap_or(vim.scope);

    // `h` is "go up a level" in a menu, not a horizontal move.
    if key.is(Key::H) && !key.is_shift() {
        if scope == Scope::Menu {
            if !close_submenu(ctx) {
                close(ctx);
                vim.status = "menu closed".to_owned();
                focus_scope(ctx, vim, Scope::MenuBar);
            }
            return true;
        }
        if scope == Scope::MenuBar && is_open(ctx) {
            close(ctx);
            return true;
        }
        return false;
    }

    // `l` opens a submenu / runs the focused row, exactly like Enter.
    if key.is(Key::L) && !key.is_shift() && matches!(scope, Scope::Menu | Scope::MenuBar) {
        return activate_focused(ctx, vim);
    }

    // `o` is a common alternative for "open" in menu-like UIs; keep Enter as the primary.
    if key.is(Key::O) && !key.is_shift() && scope == Scope::MenuBar && is_open(ctx) {
        return activate_focused(ctx, vim);
    }

    false
}
