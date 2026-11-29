//! Asset list adapter (costumes / backdrops / sounds).
//!
//! Rows come from `asset_list.rs`: they register `costume:{index}` / `sound:{index}` focus nodes
//! while Vim captures keys. `Enter` selects the focused row through the same path as a click;
//! the commands here mirror the context menu entries.

use egui::Context;
use rw_bridge::Runtime;
use rw_core::{AppState, Command, LibraryKind};
use rw_vim::{Scope, VimKey, VimState};

use super::{RenameTarget, asset_index_from_key, focused_key, raw, request_context_menu};

pub(crate) fn handle_key(
    ctx: &Context,
    vim: &mut VimState,
    app: &mut AppState,
    rt: &mut dyn Runtime,
    key: &VimKey,
) -> bool {
    let Some((kind, index)) = focused_key(vim, Scope::AssetList).and_then(asset_index_from_key)
    else {
        return false;
    };
    let Some(target) = app.editing().cloned() else {
        return false;
    };
    let target_id = target.id.clone();
    let is_sound = kind == "sound";
    let count = if is_sound {
        target.sounds.len()
    } else {
        target.costumes.len()
    };
    if index >= count {
        return false;
    }

    match key.lower() {
        Some('a') if !key.modifiers.ctrl => {
            let library = if is_sound {
                LibraryKind::Sound
            } else if target.is_stage {
                LibraryKind::Backdrop
            } else {
                LibraryKind::Costume
            };
            rt.send(Command::OpenLibrary { kind: library });
            vim.status = "add asset".to_owned();
            true
        }
        Some('d') if !key.modifiers.ctrl => {
            if is_sound {
                raw(rt, "duplicateSound", serde_json::json!([index, target_id]));
                vim.status = "duplicate sound".to_owned();
            } else {
                raw(rt, "duplicateCostume", serde_json::json!([index]));
                vim.status = "duplicate costume".to_owned();
            }
            true
        }
        Some('x') if !key.modifiers.ctrl => {
            if is_sound {
                raw(rt, "deleteSound", serde_json::json!([index, target_id]));
                vim.status = "delete sound".to_owned();
            } else if count > 1 {
                raw(rt, "deleteCostume", serde_json::json!([index]));
                vim.status = "delete costume".to_owned();
            }
            true
        }
        Some('e') if !key.modifiers.ctrl => {
            if is_sound {
                raw(rt, "exportSound", serde_json::json!([index, target_id]));
                vim.status = "export sound".to_owned();
            } else {
                raw(rt, "exportCostume", serde_json::json!([index]));
                vim.status = "export costume".to_owned();
            }
            true
        }
        Some('r') if !key.modifiers.ctrl => {
            let (name, title, label) = if is_sound {
                let name = target
                    .sounds
                    .get(index)
                    .map(|sound| sound.name.clone())
                    .unwrap_or_default();
                (name, "Rename Sound", "New name:")
            } else {
                let name = target
                    .costumes
                    .get(index)
                    .map(|costume| costume.name.clone())
                    .unwrap_or_default();
                (name, "Rename Costume", "New name:")
            };
            let rename_target = if is_sound {
                RenameTarget::Sound(target_id.clone(), index)
            } else {
                RenameTarget::Costume(target_id.clone(), index)
            };
            super::open_rename_prompt(ctx, app, rename_target, &name, title, label);
            true
        }
        Some('m') if !key.modifiers.ctrl => {
            let key = if is_sound {
                format!("sound:{index}")
            } else {
                format!("costume:{index}")
            };
            request_context_menu(ctx, Scope::AssetList, key);
            vim.status = "context menu".to_owned();
            true
        }
        Some('j') if key.is_shift() => {
            if let Some(destination) = reorder_asset(rt, &target_id, is_sound, index, count, 1) {
                let prefix = if is_sound { "sound" } else { "costume" };
                vim.focus.focus(crate::vim::id(
                    Scope::AssetList,
                    format!("{prefix}:{destination}"),
                ));
            }
            true
        }
        Some('k') if key.is_shift() => {
            if let Some(destination) = reorder_asset(rt, &target_id, is_sound, index, count, -1) {
                let prefix = if is_sound { "sound" } else { "costume" };
                vim.focus.focus(crate::vim::id(
                    Scope::AssetList,
                    format!("{prefix}:{destination}"),
                ));
            }
            true
        }
        _ => false,
    }
}

fn reorder_asset(
    rt: &mut dyn Runtime,
    target: &str,
    is_sound: bool,
    index: usize,
    count: usize,
    delta: i32,
) -> Option<usize> {
    let destination = index as i32 + delta;
    if destination < 0 || destination as usize >= count {
        return None;
    }
    let method = if is_sound {
        "reorderSound"
    } else {
        "reorderCostume"
    };
    raw(
        rt,
        method,
        serde_json::json!([target, index, destination as usize]),
    );
    Some(destination as usize)
}
