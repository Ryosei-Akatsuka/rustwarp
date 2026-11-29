//! Sprite pane adapter: sprite list, stage selector and sprite info fields.
//!
//! List rows register themselves from `target_pane/sprite_list.rs`; this module owns the direct
//! Vim commands. Activating a row with `Enter` is handled by the draw code (it runs the same
//! selection path as a click), while the keys below act on the focused row immediately.

use egui::Context;
use rw_bridge::Runtime;
use rw_core::{AppState, Command, LibraryKind};
use rw_vim::{Scope, VimKey, VimState};

use super::RenameTarget;
use super::{focused_key, raw, request_context_menu, sprite_id_from_key};

pub(crate) fn handle_key(
    ctx: &Context,
    vim: &mut VimState,
    app: &mut AppState,
    rt: &mut dyn Runtime,
    key: &VimKey,
) -> bool {
    let scope = vim
        .focus
        .active()
        .map(|node| node.id.scope())
        .unwrap_or(vim.scope);
    match scope {
        Scope::SpriteList => sprite_key(ctx, vim, app, rt, key),
        Scope::StageSelector => stage_selector_key(app, rt, key),
        Scope::SpriteInfo => sprite_info_key(vim, key),
        _ => false,
    }
}

fn sprite_key(
    ctx: &Context,
    vim: &mut VimState,
    app: &mut AppState,
    rt: &mut dyn Runtime,
    key: &VimKey,
) -> bool {
    let Some(id) = focused_key(vim, Scope::SpriteList)
        .and_then(sprite_id_from_key)
        .map(ToOwned::to_owned)
    else {
        return false;
    };
    let target = app
        .targets
        .iter()
        .find(|target| target.id == id && !target.is_stage)
        .cloned();
    let Some(target) = target else {
        return false;
    };

    match key.lower() {
        Some('a') if !key.modifiers.ctrl => {
            rt.send(Command::OpenLibrary {
                kind: LibraryKind::Sprite,
            });
            vim.status = "add sprite".to_owned();
            true
        }
        Some('d') if !key.modifiers.ctrl => {
            raw(rt, "duplicateSprite", serde_json::json!([target.id]));
            vim.status = "duplicate sprite".to_owned();
            true
        }
        Some('x') if !key.modifiers.ctrl => {
            raw(rt, "deleteSprite", serde_json::json!([target.id]));
            vim.status = "delete sprite".to_owned();
            true
        }
        Some('e') if !key.modifiers.ctrl => {
            raw(rt, "exportSprite", serde_json::json!([target.id]));
            vim.status = "export sprite".to_owned();
            true
        }
        Some('v') if !key.modifiers.ctrl => {
            raw(
                rt,
                "postSpriteInfo",
                serde_json::json!({ "visible": !target.visible }),
            );
            vim.status = if target.visible {
                "hide sprite".to_owned()
            } else {
                "show sprite".to_owned()
            };
            true
        }
        Some('r') if !key.modifiers.ctrl => {
            super::open_rename_prompt(
                ctx,
                app,
                RenameTarget::Sprite(target.id.clone()),
                &target.name,
                "Rename Sprite",
                "New name:",
            );
            true
        }
        Some('m') if !key.modifiers.ctrl => {
            request_context_menu(ctx, Scope::SpriteList, target.id.clone());
            vim.status = "context menu".to_owned();
            true
        }
        Some('j') if key.is_shift() => {
            reorder_sprite(rt, app, &target.id, 1);
            true
        }
        Some('k') if key.is_shift() => {
            reorder_sprite(rt, app, &target.id, -1);
            true
        }
        _ => false,
    }
}

fn reorder_sprite(rt: &mut dyn Runtime, app: &AppState, id: &str, delta: i32) {
    let sprites: Vec<&str> = app
        .targets
        .iter()
        .filter(|target| !target.is_stage)
        .map(|target| target.id.as_str())
        .collect();
    let Some(from) = sprites.iter().position(|sprite| *sprite == id) else {
        return;
    };
    let to = from as i32 + delta;
    if to < 0 || to as usize >= sprites.len() {
        return;
    }
    // `containers/target-pane.jsx:handleDrop` calls `reorderTarget(index + 1, newIndex + 1)`:
    // both indices are one-based and skip the stage (`target_pane.rs` module docs).
    raw(rt, "reorderTarget", serde_json::json!([from + 1, to + 1]));
}

fn stage_selector_key(_app: &mut AppState, rt: &mut dyn Runtime, key: &VimKey) -> bool {
    match key.lower() {
        Some('a') if !key.modifiers.ctrl => {
            rt.send(Command::OpenLibrary {
                kind: LibraryKind::Backdrop,
            });
            true
        }
        _ => false,
    }
}

fn sprite_info_key(vim: &mut VimState, key: &VimKey) -> bool {
    // `t` focuses the name field by walking the focus graph: the fields are registered as Field
    // nodes by `sprite_info.rs`, and `Enter` starts Insert mode there. This key is only a quick
    // way to reach the first field without counting tabs.
    if key.lower() == Some('t') && !key.modifiers.ctrl {
        let first = vim
            .focus
            .nodes()
            .iter()
            .find(|node| node.enabled && node.id.scope() == Scope::SpriteInfo)
            .map(|node| node.id.clone());
        if let Some(id) = first {
            vim.focus.focus(id);
            vim.status = "sprite properties".to_owned();
            return true;
        }
    }
    false
}
