//! Library modal adapter: tags, favorites and sound preview.
//!
//! The library draws from `modals/library.rs`. Cards, tags and the search field already register
//! `library:item:{index}` (ListItem), `library:tag:{tag}` (Tab) and `library:search` (Field)
//! nodes; this module adds the semantics that have no equivalent in the generic focus graph:
//!
//! | Key | Action |
//! | --- | --- |
//! | `s` / `/` | focus the search field |
//! | `t` / `T` (or `]` / `[`) | next / previous category tag |
//! | `f` | toggle the favorite star of the focused card |
//! | `p` | preview / stop the focused sound |
//!
//! Actions are queued for the draw code because favorites and previews live in
//! `AppState::modals.library`, which this adapter does not own.

use egui::Context;
use rw_vim::{FocusId, Scope, VimKey, VimState};

use super::id;

/// Selected tag key of the library (the `all` pill has key `library:tag:all`).
fn focused_tag(vim: &VimState) -> Option<String> {
    let id = vim.focus.active_id()?;
    let FocusId::Item { scope, key } = id else {
        return None;
    };
    if *scope != Scope::Modal {
        return None;
    }
    key.strip_prefix("library:tag:").map(str::to_owned)
}

/// Every registered tag pill in draw order.
fn tag_ids(vim: &VimState) -> Vec<(FocusId, String)> {
    vim.focus
        .nodes()
        .iter()
        .filter(|node| node.enabled)
        .filter_map(|node| {
            let FocusId::Item { scope, key } = &node.id else {
                return None;
            };
            if *scope != Scope::Modal {
                return None;
            }
            key.strip_prefix("library:tag:")
                .map(|tag| (node.id.clone(), tag.to_owned()))
        })
        .collect()
}

fn focused_item_index(vim: &VimState) -> Option<usize> {
    let id = vim.focus.active_id()?;
    let FocusId::Item { scope, key } = id else {
        return None;
    };
    if *scope != Scope::Modal {
        return None;
    }
    key.strip_prefix("library:item:")?.parse().ok()
}

pub(crate) fn handle_key(ctx: &Context, vim: &mut VimState, key: &VimKey) -> bool {
    match key.lower() {
        Some('s') if !key.modifiers.ctrl => {
            let search = id(Scope::Modal, "library:search");
            if vim.focus.nodes().iter().any(|node| node.id == search) {
                vim.focus.focus(search);
                vim.status = "library search".to_owned();
                ctx.request_repaint();
                return true;
            }
            false
        }
        Some('t') if !key.modifiers.ctrl => {
            cycle_tag(ctx, vim, if key.is_shift() { -1 } else { 1 })
        }
        Some('f') if !key.modifiers.ctrl => {
            let Some(index) = focused_item_index(vim) else {
                return false;
            };
            crate::modals::request_library_favorite(ctx, index);
            vim.status = "favorite".to_owned();
            true
        }
        Some('p') if !key.modifiers.ctrl => {
            let Some(index) = focused_item_index(vim) else {
                return false;
            };
            crate::modals::request_library_toggle_play(ctx, index);
            vim.status = "sound preview".to_owned();
            true
        }
        Some(']') => cycle_tag(ctx, vim, 1),
        Some('[') => cycle_tag(ctx, vim, -1),
        _ => false,
    }
}

fn cycle_tag(ctx: &Context, vim: &mut VimState, delta: isize) -> bool {
    let tags = tag_ids(vim);
    if tags.is_empty() {
        return false;
    }
    let current = focused_tag(vim).and_then(|tag| {
        tags.iter()
            .position(|(_, candidate)| candidate.eq_ignore_ascii_case(&tag))
    });
    let next = match current {
        Some(index) => (index as isize + delta).rem_euclid(tags.len() as isize) as usize,
        None if delta < 0 => tags.len() - 1,
        None => 0,
    };
    let id = tags[next].0.clone();
    let tag = tags[next].1.clone();
    vim.focus.focus(id.clone());
    // The tag pill applies its filter in the draw pass when it takes the activation.
    super::request_activation(ctx, id);
    vim.status = format!("tag {tag}");
    ctx.request_repaint();
    true
}
