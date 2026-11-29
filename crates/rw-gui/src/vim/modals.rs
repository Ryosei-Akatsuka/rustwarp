//! Modal adapter: generic focus navigation plus Enter/Esc.
//!
//! Every modal draws through `modals/frame.rs`, which registers the close button last so
//! `FocusRegistry::focus_first` lands on content instead of dismissing the dialog. Individual
//! modals register their search field, cards, checkboxes and buttons as they paint.
//!
//! | Key | Action |
//! | --- | --- |
//! | `Tab` / `Shift+Tab`, `h j k l` | move between controls |
//! | `Enter` / `Space` | activate (button) or start Insert (text field) |
//! | `/` | focus the first text field (library search, prompt input) |
//! | `Esc` | close the modal |

use egui::Context;
use rw_bridge::Runtime;
use rw_core::{AppState, Command, LibraryKind, ModalKind};
use rw_vim::{FocusKind, Scope, VimKey, VimState};

/// Close the topmost modal, reproducing the Escape cleanup of the modal draw code.
pub(crate) fn close_top(ctx: &Context, app: &mut AppState, rt: &mut dyn Runtime) {
    let Some(kind) = app.modals.top() else {
        return;
    };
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
                    rw_vim::FocusId::Item { key, .. } if key.starts_with("close:")
                )
        })
        .map(|node| node.id.clone());
    if let Some(id) = first {
        vim.focus.focus(id);
        vim.scope = Scope::Modal;
        ctx.request_repaint();
    }
}

pub(crate) fn handle_key(_ctx: &Context, _vim: &mut VimState, _key: &VimKey) -> bool {
    // Navigation, activation and Escape are handled generically by `vim_input`; per-modal
    // shortcuts (search, tabs) use the shared text-field focus above.
    false
}
