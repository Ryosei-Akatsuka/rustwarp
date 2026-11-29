//! Modal adapter: generic focus navigation plus Enter/Esc.
//!
//! Every modal draws through `modals/frame.rs`, which registers the close button last so
//! `FocusRegistry::focus_first` lands on content instead of dismissing the dialog. Individual
//! modals register their search field, cards, checkboxes and buttons as they paint; the library
//! adds tags (`t`/`T`), the favorite star (`f`), sound preview (`p`) and search (`s`) in
//! [`super::library`].
//!
//! | Key | Action |
//! | --- | --- |
//! | `Tab` / `Shift+Tab`, `h j k l` | move between controls |
//! | `Enter` / `Space` | activate (button) or start Insert (text field) |
//! | `h` / `l` on a range | adjust direction dial, trim handles, restore interval |
//! | `/` | focus the first text field (library search, prompt input) |
//! | `Esc` | close the nested popup, then the modal (with its cleanup) |

use egui::Context;
use rw_bridge::Runtime;
use rw_core::{AppState, Command, LibraryKind, ModalKind};
use rw_vim::{FocusKind, Scope, VimKey, VimState};

/// Close the topmost modal, reproducing the Escape cleanup of the modal draw code.
pub(crate) fn close_top(ctx: &Context, app: &mut AppState, rt: &mut dyn Runtime) {
    let Some(kind) = app.modals.top() else {
        return;
    };
    // The restore point interval dropdown is a nested popup on top of the modal.
    if kind == ModalKind::RestorePoints && crate::modals::close_restore_interval_popup(ctx) {
        return;
    }
    if let ModalKind::Library(library_kind) = kind
        && (app.modals.library.playing.is_some()
            || (library_kind == LibraryKind::Sound
                && app.modals.library.last_hovered_sound.is_some()))
    {
        rt.send(Command::Raw {
            method: "stopSoundPreview".into(),
            args_json: "[]".into(),
        });
    }
    if kind == ModalKind::Confirm
        && let Some(request) = app.modals.confirm.clone()
    {
        app.modals.push_confirm_result(rw_core::ConfirmOutcome {
            id: request.id,
            confirmed: false,
        });
    }
    match kind {
        ModalKind::SoundRecorder => {
            crate::modals::cancel_sound_recorder(ctx, app, rt);
            return;
        }
        ModalKind::SecurityManager => {
            crate::modals::deny_security_prompt(app, rt, ctx.input(|i| i.time));
            return;
        }
        ModalKind::UnknownPlatform => {
            crate::modals::acknowledge_unknown_platform(app, rt, ctx.input(|i| i.time));
            return;
        }
        ModalKind::Connection => {
            let ext_id = app.modals.connection.extension_id.clone();
            if !ext_id.is_empty() && !app.connected_peripherals.contains(&ext_id) {
                rt.send(Command::Raw {
                    method: "peripheral.disconnect".into(),
                    args_json: serde_json::json!([ext_id]).to_string(),
                });
            }
        }
        ModalKind::Fonts
            if app.modals.fonts.screen != rw_core::modals::FontsModalScreen::Main =>
        {
            // The frame's Escape goes Back to the font list before closing the modal.
            app.modals.fonts.screen = rw_core::modals::FontsModalScreen::Main;
            ctx.request_repaint();
            return;
        }
        _ => {}
    }
    app.modals.close();
    ctx.request_repaint();
}

/// Focus the first text field in the modal (library search, prompt input).
pub(crate) fn focus_first_text(ctx: &Context, vim: &mut VimState) {
    let first = vim
        .focus
        .nodes()
        .iter()
        .find(|node| {
            node.enabled
                && node.id.scope() == Scope::Modal
                && (node.kind == FocusKind::Text || node.kind == FocusKind::Field)
        })
        .map(|node| node.id.clone());
    if let Some(id) = first {
        vim.focus.focus(id);
        vim.status = "modal input".to_owned();
        ctx.request_repaint();
    }
}

/// Pick a sensible starting focus when a modal opens: the first content node, not the close
/// button registered by the shared frame.
pub(crate) fn default_focus(ctx: &Context, vim: &mut VimState) {
    let nodes = vim.focus.nodes();
    let first = nodes
        .iter()
        .find(|node| {
            node.enabled
                && node.id.scope() == Scope::Modal
                && !matches!(
                    &node.id,
                    rw_vim::FocusId::Item { key, .. }
                        if key.starts_with("close:") || key.starts_with("alert:")
                )
        })
        .map(|node| node.id.clone());
    if let Some(id) = first {
        vim.focus.focus(id);
        vim.scope = Scope::Modal;
        ctx.request_repaint();
    }
}

/// Called by the modal stack after drawing: when a modal is open but the focus ring is still on
/// editor chrome (a modal just opened, or the focused node disappeared), move it into the modal.
pub fn focus_modal_default(ctx: &Context) {
    rw_vim::with_state(ctx, |state| {
        if !(state.enabled && state.capturing) {
            return;
        }
        if state
            .focus
            .active()
            .is_some_and(|node| node.id.scope() == Scope::Modal)
        {
            return;
        }
        default_focus(ctx, state);
    });
}

pub(crate) fn handle_key(ctx: &Context, vim: &mut VimState, key: &VimKey) -> bool {
    // Library-only shortcuts first: they are meaningful only when the library modal is open.
    if crate::modals::library_is_open(ctx) && super::library::handle_key(ctx, vim, key) {
        return true;
    }
    // Navigation, activation and Escape are handled generically by `vim_input`; per-modal
    // shortcuts (search, tabs) use the shared text-field focus above.
    false
}
