//! Backpack adapter.
//!
//! The backpack header and visible tiles register `backpack:header` / `backpack:{id}` nodes from
//! `backpack.rs`. `Enter` on the header toggles the strip, `Enter` on a tile opens the same
//! rename/delete context menu as a right click, and `m` requests that menu for the focused tile.

use egui::Context;
use rw_vim::{Scope, VimKey, VimState};

use super::{focused_key, request_context_menu};

pub(crate) fn handle_key(ctx: &Context, vim: &mut VimState, key: &VimKey) -> bool {
    if key.lower() == Some('m') && !key.modifiers.ctrl {
        let Some(key) = focused_key(vim, Scope::Backpack) else {
            return false;
        };
        if key == "header" {
            return false;
        }
        request_context_menu(ctx, Scope::Backpack, key.to_owned());
        vim.status = "backpack item menu".to_owned();
        return true;
    }
    false
}
