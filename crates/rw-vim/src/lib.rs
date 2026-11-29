//! Modal (Vim-style) input layer shared by every RustWarp editor surface.
//!
//! `rw-vim` deliberately has no dependency on the block, GUI, paint or sound crates. It owns the
//! global mode/scope state, key capture, focus registry, HUD/command-line overlays and the
//! keyboard-pointer fallback. Each editor crate implements its own surface adapter and registers
//! focusable rectangles here.
//!
//! The state lives in egui's temporary data, mirroring `rw_addons`, so deep UI code can reach it
//! without threading another parameter through every `show` function.

pub mod command;
pub mod ex;
pub mod focus;
pub mod hud;
pub mod key;
pub mod pane;
pub mod pointer;
pub mod settings;
pub mod state;

use egui::Context;

pub use command::{CommandEvent, CommandKind, CommandLineState};
pub use ex::{ExCommand, ExRange};
pub use focus::{Direction, FocusId, FocusKind, FocusNode, FocusRegistry};
pub use key::{VimKey, is_app_shortcut};
pub use pane::{PaneCommand, parse as parse_pane_command};
pub use pointer::{PointerEvent, PointerState};
pub use settings::{Navigation, VimSettings};
pub use state::{Message, Mode, Scope, VimState};

const STATE_ID: &str = "rw-vim-state";
const CAPTURE_ID: &str = "rw-vim-capturing";

/// Remove the shared state from egui storage. Callers must put it back with [`set_state`].
pub fn take_state(ctx: &Context) -> VimState {
    ctx.data_mut(|data| data.remove_temp::<VimState>(egui::Id::unique(STATE_ID)))
        .unwrap_or_default()
}

/// Store the shared state again.
pub fn set_state(ctx: &Context, state: VimState) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique(STATE_ID), state));
}

/// Read-modify-write the shared state.
pub fn with_state<R>(ctx: &Context, f: impl FnOnce(&mut VimState) -> R) -> R {
    let mut state = take_state(ctx);
    let result = f(&mut state);
    set_state(ctx, state);
    result
}

/// Access the focus registry without moving the whole state out of egui storage. Use this from
/// draw code when registering many nodes; `with_state` moves the state and is intended for
/// infrequent mutations.
pub fn with_focus<R>(ctx: &Context, f: impl FnOnce(&mut FocusRegistry) -> R) -> R {
    ctx.data_mut(|data| {
        let state = data.get_temp_mut_or_default::<VimState>(egui::Id::unique(STATE_ID));
        f(&mut state.focus)
    })
}

/// Register one focusable rectangle. Domains that register many nodes should use [`with_focus`]
/// once instead of calling this per node.
pub fn register_focus(ctx: &Context, node: FocusNode) {
    with_focus(ctx, |focus| focus.register(node));
}

/// Whether the layer is currently enabled.
pub fn is_enabled(ctx: &Context) -> bool {
    ctx.data(|data| {
        data.get_temp::<VimState>(egui::Id::unique(STATE_ID))
            .is_some_and(|state| state.enabled)
    })
}

/// Register a pane rectangle. `Ctrl+w h/j/k/l` and `Ctrl+w w` use these to move between panes.
pub fn register_scope(ctx: &Context, scope: Scope, rect: egui::Rect) {
    if !is_enabled(ctx) {
        return;
    }
    with_focus(ctx, |focus| {
        focus.register(FocusNode::new(
            FocusId::Scope(scope),
            rect,
            FocusKind::Custom,
            scope.label(),
            usize::MAX,
        ));
    });
}

/// Focus the first item in a pane.
pub fn focus_scope(ctx: &Context, scope: Scope) -> bool {
    with_focus(ctx, |focus| focus.focus_scope(scope))
}

/// Move focus to the nearest pane.
pub fn move_scope(ctx: &Context, direction: Direction) -> bool {
    with_focus(ctx, |focus| focus.move_scope(direction))
}

/// Cycle panes.
pub fn cycle_scope(ctx: &Context, delta: isize) -> bool {
    with_focus(ctx, |focus| focus.cycle_scope(delta))
}

/// Read a clone of the current focus snapshot. Intended for tests and host special cases.
pub fn focus_snapshot(ctx: &Context) -> FocusRegistry {
    ctx.data(|data| {
        data.get_temp::<VimState>(egui::Id::unique(STATE_ID))
            .map(|state| state.focus)
            .unwrap_or_default()
    })
}

/// Whether Vim currently owns keyboard events. Native and Web hosts use this to stop forwarding
/// keys to `scratch-vm` while the editor is in Normal/Visual/Command mode.
pub fn is_capturing(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(egui::Id::unique(CAPTURE_ID)))
        .unwrap_or(false)
}

/// Begin a frame: toggle handling, key capture, insert/command escape handling and focus reset.
pub fn begin_frame(ctx: &Context) {
    let mut state = take_state(ctx);

    // The settings are written by the host (rw-app) before this call. `enabled` is the single
    // source of truth; the URL/env override is applied there as well.
    state.enabled = state.settings.enabled;

    // Toggle in both directions. The shortcut is consumed even while Vim is off, otherwise
    // `Ctrl+Alt+V` could only ever disable the layer.
    if state.settings.toggle_shortcut {
        let toggle = ctx.input_mut(|input| {
            input.consume_key(egui::Modifiers::CTRL | egui::Modifiers::ALT, egui::Key::V)
        });
        if toggle {
            state.settings.enabled = !state.settings.enabled;
            state.enabled = state.settings.enabled;
            state.mode = Mode::Normal;
            state.command = None;
            state.help = false;
            state.pointer.visible = false;
            state.message = Some(Message::new(if state.enabled {
                "Vim enabled"
            } else {
                "Vim disabled"
            }));
        }
    }

    state.keys.clear();
    state.focus.begin_frame();

    if !state.enabled || state.mode == Mode::StageInput {
        state.capturing = false;
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique(CAPTURE_ID), false));
        set_state(ctx, state);
        return;
    }

    // Esc must be handled before text widgets (Insert / Command / Search) see it.
    let escape_only = matches!(state.mode, Mode::Insert | Mode::Command | Mode::Search);
    let capture_all = matches!(
        state.mode,
        Mode::Normal
            | Mode::Visual
            | Mode::VisualLine
            | Mode::VisualBlock
            | Mode::Pointer
            | Mode::Help
    );

    let keys = key::drain(ctx, capture_all, escape_only);
    state.capturing = capture_all || escape_only;

    if matches!(state.mode, Mode::Insert | Mode::Command | Mode::Search)
        && keys.iter().any(VimKey::is_escape)
    {
        if state.mode == Mode::Insert {
            state.mode = Mode::Normal;
        } else {
            state.mode = Mode::Normal;
            state.command = None;
            state.search_text.clear();
        }
        // Release the real text edit focus. The surface adapter restores its own cursor.
        if let Some(id) = state.insert_focus.take() {
            ctx.memory_mut(|memory| memory.surrender_focus(id));
        }
        state.keys = keys.into_iter().filter(|key| !key.is_escape()).collect();
        state.capturing = false;
    } else {
        state.keys = keys;
    }

    if state.mode == Mode::Pointer && state.keys.iter().any(VimKey::is_escape) {
        state.mode = Mode::Normal;
        state.pointer.visible = false;
        state.keys.retain(|key| !key.is_escape());
    }

    if state.mode == Mode::Help && state.keys.iter().any(VimKey::is_escape) {
        state.mode = Mode::Normal;
        state.help = false;
        state.keys.retain(|key| !key.is_escape());
    }

    ctx.data_mut(|data| data.insert_temp(egui::Id::unique(CAPTURE_ID), state.capturing));
    set_state(ctx, state);
}

/// Draw the mode HUD, focus ring, command line, help and pointer, then return user events.
pub fn show(ctx: &Context, theme: &rw_theme::Theme) -> Vec<CommandEvent> {
    let mut state = take_state(ctx);
    let events = hud::show(ctx, &mut state, theme);
    set_state(ctx, state);
    events
}

/// Toggle Vim from host code (menu, URL test hook, settings).
pub fn set_enabled(ctx: &Context, enabled: bool) {
    with_state(ctx, |state| {
        state.settings.enabled = enabled;
        state.enabled = enabled;
        if !enabled {
            state.mode = Mode::Normal;
            state.command = None;
            state.help = false;
            state.pointer.visible = false;
        }
    });
}

/// Apply settings loaded by the host. Does not persist them; persistence is platform specific.
pub fn apply_settings(ctx: &Context, settings: VimSettings) {
    with_state(ctx, |state| {
        state.enabled = settings.enabled;
        state.settings = settings;
    });
}

/// Replace the active scope. Pushes the previous scope so `Esc` can return.
pub fn set_scope(ctx: &Context, scope: Scope) {
    with_state(ctx, |state| {
        if state.scope != scope {
            state.scope_stack.push(state.scope);
            state.scope = scope;
        }
    });
}

/// Pop one scope. Returns the new active scope.
pub fn pop_scope(ctx: &Context) -> Scope {
    with_state(ctx, |state| {
        state.scope = state.scope_stack.pop().unwrap_or(Scope::Editor);
        state.scope
    })
}

/// The default pane for an editor tab. The host uses this when the current scope is `Editor`
/// or belongs to a different tab.
pub fn scope_for_tab(tab: rw_core::EditorTab) -> Scope {
    match tab {
        rw_core::EditorTab::Code => Scope::Workspace,
        rw_core::EditorTab::Costumes => Scope::Paint,
        rw_core::EditorTab::Sounds => Scope::Sound,
        rw_core::EditorTab::Variables => Scope::Editor,
    }
}

/// The active mode, if the state exists.
pub fn mode(ctx: &Context) -> Mode {
    ctx.data(|data| {
        data.get_temp::<VimState>(egui::Id::unique(STATE_ID))
            .map(|state| state.mode)
            .unwrap_or_default()
    })
}

/// The active scope, if the state exists.
pub fn scope(ctx: &Context) -> Scope {
    ctx.data(|data| {
        data.get_temp::<VimState>(egui::Id::unique(STATE_ID))
            .map(|state| state.scope)
            .unwrap_or_default()
    })
}

/// Whether the given scope is active and Vim is enabled.
pub fn is_scope(ctx: &Context, wanted: Scope) -> bool {
    ctx.data(|data| {
        data.get_temp::<VimState>(egui::Id::unique(STATE_ID))
            .is_some_and(|state| state.enabled && state.scope == wanted)
    })
}

/// Open the `:` command line.
pub fn open_command(ctx: &Context) {
    with_state(ctx, |state| {
        state.mode = Mode::Command;
        state.command = Some(CommandLineState::new(CommandKind::Command));
        state.last_command_kind = Some(CommandKind::Command);
    });
}

/// Open `/` or `?` search.
pub fn open_search(ctx: &Context, backwards: bool) {
    with_state(ctx, |state| {
        state.mode = Mode::Search;
        state.search_backwards = backwards;
        state.search_text.clear();
        state.command = Some(CommandLineState::new(CommandKind::Search));
        state.last_command_kind = Some(CommandKind::Search);
    });
}

/// Open the help overlay.
pub fn open_help(ctx: &Context) {
    with_state(ctx, |state| {
        state.mode = Mode::Help;
        state.help = true;
        state.last_command_kind = Some(CommandKind::Help);
    });
}
