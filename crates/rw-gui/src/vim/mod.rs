//! GUI chrome adapter for the shared Vim layer (`rw-vim`).
//!
//! Every custom-painted, clickable rectangle in the GUI chrome registers a
//! [`rw_vim::FocusNode`] while Vim is capturing keys. The adapter then gives those nodes
//! Vim semantics: tab/hjkl navigation, `Enter` activation, type-to-search and per-surface
//! shortcuts (sprite list, asset list, stage header, menu bar, modals, backpack).
//!
//! Modals are covered surface by surface: restore points, about, alerts, security manager,
//! custom extension, sound recorder, connection, fonts, prompts, username, settings and the
//! library (category tags, favorite star, sound preview, search). `h`/`l` on a
//! [`rw_vim::FocusKind::Range`] node queue an [`take_adjust`] step instead of moving the ring,
//! which is how the direction dial, the recorder trim handles and the restore-point interval
//! select are adjusted.
//!
//! The layer is inert while `VimState::enabled` is false: no nodes are registered, no keys are
//! consumed and no pixels change.
//!
//! # Wiring
//!
//! The host (`rw-app`) is expected to call [`vim_input`] once per frame after the GUI has drawn
//! (so the focus graph is populated) and before `rw_vim::show` (so the focus ring reflects the
//! result):
//!
//! ```ignore
//! rw_vim::begin_frame(&ctx);
//! // … draw the editor …
//! let mut vim = rw_vim::take_state(&ctx);
//! rw_gui::vim::vim_input(&ctx, &mut vim, state, rt, theme);
//! rw_vim::set_state(&ctx, vim);
//! rw_vim::show(&ctx, theme);
//! ```
//!
//! When called before the draw pass the navigation keys have no nodes to move over yet; menu
//! open/close and the direct commands still work. The focus graph is rebuilt every frame by
//! `rw_vim::begin_frame`, so both orders stay consistent.

pub mod assets;
pub mod backpack;
pub mod library;
pub mod menu;
pub mod modals;
pub mod stage;
pub mod targets;

use egui::{Context, Id, Key, Rect};
use rw_bridge::Runtime;
use rw_core::{AppState, Command, ModalKind, PromptRequest, TargetId};
use rw_theme::Theme;
use rw_vim::{
    CommandKind, CommandLineState, Direction, FocusId, FocusKind, FocusNode, Mode, Scope, VimKey,
    VimState,
};

const ACTIVATION_ID: &str = "rw-gui-vim-activation";
const ADJUST_ID: &str = "rw-gui-vim-adjust";
const TEXT_FIELD_ID: &str = "rw-gui-vim-text-fields";
const PENDING_ID: &str = "rw-gui-vim-pending";
const SEARCH_ID: &str = "rw-gui-vim-search";
const RENAME_ID: &str = "rw-gui-vim-rename";
const CONTEXT_ID: &str = "rw-gui-vim-context";

/// One-shot `Enter`/`Space` activation produced by [`vim_input`] and consumed by the draw code
/// that owns the node. Activation is valid for the frame it is queued in plus the next one, so
/// it works whether `vim_input` runs before or after the widgets.
#[derive(Clone, Debug)]
struct Activation {
    id: FocusId,
    frame: u64,
}

/// Maps a text focus node to the real egui widget id so `Enter` can start Insert mode.
#[derive(Clone, Copy, Debug)]
struct TextField {
    edit: Id,
    frame: u64,
}

/// A one-shot `h`/`l` step for a [`rw_vim::FocusKind::Range`] node. Range values live in the
/// owning draw code, so the adapter only queues the delta; the widget applies it and repaints.
#[derive(Clone, Debug)]
struct Adjust {
    id: FocusId,
    delta: f64,
    frame: u64,
}

/// A pending `g`/`Ctrl+g` prefix shared across frames.
#[derive(Clone, Debug, Default)]
struct PendingKeys {
    prefix: String,
    frame: u64,
}

/// Incremental type-to-search state.
#[derive(Clone, Debug, Default)]
struct SearchState {
    query: String,
    frame: u64,
    time: f64,
}

#[derive(Clone, Debug)]
enum RenameTarget {
    Sprite(TargetId),
    Costume(TargetId, usize),
    Sound(TargetId, usize),
}

#[derive(Clone, Debug)]
struct PendingRename {
    prompt: u64,
    target: RenameTarget,
}

/// Context menu requested by `m`/`Menu` on a focused item.
#[derive(Clone, Debug)]
struct ContextRequest {
    scope: Scope,
    key: String,
    frame: u64,
}

fn activation_id() -> Id {
    Id::unique(ACTIVATION_ID)
}

fn adjust_id() -> Id {
    Id::unique(ADJUST_ID)
}

fn text_field_id() -> Id {
    Id::unique(TEXT_FIELD_ID)
}

fn pending_id() -> Id {
    Id::unique(PENDING_ID)
}

fn search_id() -> Id {
    Id::unique(SEARCH_ID)
}

fn rename_id() -> Id {
    Id::unique(RENAME_ID)
}

fn context_id() -> Id {
    Id::unique(CONTEXT_ID)
}

/// Whether Vim is enabled. The draw code uses the cheaper [`registering`] gate when it only
/// needs to know whether to build the focus graph.
pub fn enabled(ctx: &Context) -> bool {
    rw_vim::with_state(ctx, |state| state.enabled)
}

/// Cheap gate for focus registration: true exactly while the Vim layer owns the keyboard.
pub(crate) fn registering(ctx: &Context) -> bool {
    rw_vim::is_capturing(ctx)
}

/// Register one focusable rectangle for the current frame. No-op when Vim is off or not
/// capturing keys.
pub fn register(ctx: &Context, node: FocusNode) {
    if !registering(ctx) {
        return;
    }
    rw_vim::with_state(ctx, |state| {
        if state.enabled && state.capturing {
            state.focus.register(node);
        }
    });
}

/// Register a text field and remember which egui widget receives focus when Vim activates it.
#[allow(clippy::too_many_arguments)]
pub fn register_text(
    ctx: &Context,
    focus: FocusId,
    edit: Id,
    rect: Rect,
    label: impl Into<String>,
    order: usize,
) {
    if !registering(ctx) {
        return;
    }
    let node = FocusNode::new(focus.clone(), rect, FocusKind::Field, label, order);
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        let mut fields = data
            .get_temp::<std::collections::HashMap<FocusId, TextField>>(text_field_id())
            .unwrap_or_default();
        fields.insert(focus, TextField { edit, frame });
        data.insert_temp(text_field_id(), fields);
    });
    register(ctx, node);
}

fn text_field(ctx: &Context, id: &FocusId) -> Option<Id> {
    let now = ctx.cumulative_frame_nr();
    ctx.data(|data| {
        data.get_temp::<std::collections::HashMap<FocusId, TextField>>(text_field_id())
            .and_then(|fields| fields.get(id).copied())
            .filter(|field| now <= field.frame + 2)
            .map(|field| field.edit)
    })
}

/// Sync the Vim focus to a rectangle the user just clicked. Hovering never moves focus.
pub fn sync_click(ctx: &Context, id: &FocusId) {
    if !registering(ctx) {
        return;
    }
    rw_vim::with_state(ctx, |state| state.focus.focus(id.clone()));
}

/// Move the focus ring to a registered node (used after keyboard-driven menu opening).
pub fn focus_id(ctx: &Context, id: FocusId) {
    if !registering(ctx) {
        return;
    }
    rw_vim::with_state(ctx, |state| state.focus.focus(id));
}

/// The node the focus ring is on, if any.
pub fn focused_node(ctx: &Context) -> Option<FocusNode> {
    rw_vim::with_state(ctx, |state| state.focus.active().cloned())
}

/// Whether the focus ring is on `id` this frame.
pub fn is_focused(ctx: &Context, id: &FocusId) -> bool {
    rw_vim::with_state(ctx, |state| state.focus.active_id() == Some(id))
}

/// Take a queued activation for `id`. Returns true at most once per key press.
pub fn activate(ctx: &Context, id: &FocusId) -> bool {
    let now = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        let Some(activation) = data.get_temp::<Activation>(activation_id()) else {
            return false;
        };
        if now > activation.frame + 2 {
            data.remove::<Activation>(activation_id());
            return false;
        }
        if &activation.id != id {
            return false;
        }
        data.remove::<Activation>(activation_id());
        true
    })
}

/// Queue `id` for activation by the owning draw function.
pub fn request_activation(ctx: &Context, id: FocusId) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| data.insert_temp(activation_id(), Activation { id, frame }));
    ctx.request_repaint();
}

/// Take the queued activation when it belongs to `scope`. Call once per draw function; hold the
/// returned id and compare it with each item's id via [`activate`].
pub fn take_activation(ctx: &Context, scope: Scope) -> Option<FocusId> {
    let now = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        let activation = data.get_temp::<Activation>(activation_id())?;
        if now > activation.frame + 2 {
            data.remove::<Activation>(activation_id());
            return None;
        }
        if activation.id.scope() != scope {
            return None;
        }
        data.remove::<Activation>(activation_id());
        Some(activation.id)
    })
}

/// Queue an `h`/`l` step for a range node. The owning draw code calls [`take_adjust`] and applies
/// the delta to its value.
pub fn request_adjust(ctx: &Context, id: FocusId, delta: f64) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| data.insert_temp(adjust_id(), Adjust { id, delta, frame }));
    ctx.request_repaint();
}

/// Take a queued step for `id`. Valid for the frame it was queued in plus the next two, so the
/// order of `vim_input` and the draw pass does not matter.
pub fn take_adjust(ctx: &Context, id: &FocusId) -> Option<f64> {
    let now = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        let adjust = data.get_temp::<Adjust>(adjust_id())?;
        if now > adjust.frame + 2 {
            data.remove::<Adjust>(adjust_id());
            return None;
        }
        if &adjust.id != id {
            return None;
        }
        data.remove::<Adjust>(adjust_id());
        Some(adjust.delta)
    })
}

/// Queue a context-menu request for the next draw of `scope`.
pub(crate) fn request_context_menu(ctx: &Context, scope: Scope, key: impl Into<String>) {
    let request = ContextRequest {
        scope,
        key: key.into(),
        frame: ctx.cumulative_frame_nr(),
    };
    ctx.data_mut(|data| data.insert_temp(context_id(), request));
    ctx.request_repaint();
}

/// Take a context-menu request matching `scope` and `key`.
pub(crate) fn take_context_menu(ctx: &Context, scope: Scope, key: &str) -> bool {
    let now = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        let Some(request) = data.get_temp::<ContextRequest>(context_id()) else {
            return false;
        };
        if now > request.frame + 2 {
            data.remove::<ContextRequest>(context_id());
            return false;
        }
        if request.scope != scope || request.key != key {
            return false;
        }
        data.remove::<ContextRequest>(context_id());
        true
    })
}

fn set_scope(vim: &mut VimState, scope: Scope) {
    if vim.scope != scope {
        vim.scope = scope;
    }
}

fn active_scope(vim: &VimState) -> Option<Scope> {
    vim.focus
        .active()
        .map(|node| node.id.scope())
        .filter(|scope| is_gui_scope(*scope))
}

fn is_gui_scope(scope: Scope) -> bool {
    matches!(
        scope,
        Scope::MenuBar
            | Scope::Menu
            | Scope::Tabs
            | Scope::StageHeader
            | Scope::Stage
            | Scope::SpriteList
            | Scope::SpriteInfo
            | Scope::StageSelector
            | Scope::AssetList
            | Scope::Backpack
            | Scope::Modal
    )
}

fn is_list_scope(scope: Scope) -> bool {
    matches!(
        scope,
        Scope::Menu
            | Scope::SpriteList
            | Scope::StageSelector
            | Scope::AssetList
            | Scope::Backpack
            | Scope::Modal
            | Scope::StageHeader
            | Scope::MenuBar
    )
}

/// Focus the first enabled node in `scope`.
pub(crate) fn focus_scope(ctx: &Context, vim: &mut VimState, scope: Scope) -> bool {
    let first = vim
        .focus
        .nodes()
        .iter()
        .find(|node| node.enabled && node.id.scope() == scope)
        .map(|node| node.id.clone());
    match first {
        Some(id) => {
            vim.focus.focus(id);
            set_scope(vim, scope);
            ctx.request_repaint();
            true
        }
        None => {
            vim.status = format!("no {}", scope.label());
            false
        }
    }
}

fn focus_last_in_scope(vim: &mut VimState) {
    let scope = active_scope(vim).unwrap_or(vim.scope);
    let last = vim
        .focus
        .nodes()
        .iter()
        .rev()
        .find(|node| node.enabled && node.id.scope() == scope)
        .map(|node| node.id.clone());
    if let Some(id) = last {
        vim.focus.focus(id);
    }
}

fn focus_first_in_scope(vim: &mut VimState) {
    let scope = active_scope(vim).unwrap_or(vim.scope);
    if let Some(id) = vim
        .focus
        .nodes()
        .iter()
        .find(|node| node.enabled && node.id.scope() == scope)
        .map(|node| node.id.clone())
    {
        vim.focus.focus(id);
    }
}

fn move_focus(vim: &mut VimState, direction: Direction) -> bool {
    let moved = vim.focus.move_spatial(direction);
    if moved && let Some(scope) = active_scope(vim) {
        set_scope(vim, scope);
    }
    moved
}

fn move_order(vim: &mut VimState, delta: isize) -> bool {
    let moved = vim.focus.move_order(delta);
    if moved && let Some(scope) = active_scope(vim) {
        set_scope(vim, scope);
    }
    moved
}

/// Move within a restricted set of scopes (modal, menu + menu bar, or a context menu).
fn move_scope_order(vim: &mut VimState, scopes: &[Scope], delta: isize) -> bool {
    let nodes: Vec<(FocusId, Rect)> = vim
        .focus
        .nodes()
        .iter()
        .filter(|node| node.enabled && scopes.contains(&node.id.scope()))
        .map(|node| (node.id.clone(), node.rect))
        .collect();
    if nodes.is_empty() {
        return false;
    }
    let current = vim
        .focus
        .active_id()
        .and_then(|id| nodes.iter().position(|(node_id, _)| node_id == id));
    let next = match current {
        Some(index) => {
            let len = nodes.len() as isize;
            (index as isize + delta).rem_euclid(len) as usize
        }
        None if delta < 0 => nodes.len() - 1,
        None => 0,
    };
    let id = nodes[next].0.clone();
    let scope = id.scope();
    vim.focus.focus(id);
    set_scope(vim, scope);
    true
}

fn move_scope_spatial(vim: &mut VimState, scopes: &[Scope], direction: Direction) -> bool {
    let Some(current) = vim.focus.active().cloned() else {
        return move_scope_order(vim, scopes, 1);
    };
    let origin = current.rect.center();
    let mut best: Option<(f32, FocusId)> = None;
    for node in vim.focus.nodes() {
        if !node.enabled || node.id == current.id || !scopes.contains(&node.id.scope()) {
            continue;
        }
        let delta = node.rect.center() - origin;
        let (primary, secondary) = match direction {
            Direction::Up => (-delta.y, delta.x.abs()),
            Direction::Down => (delta.y, delta.x.abs()),
            Direction::Left => (-delta.x, delta.y.abs()),
            Direction::Right => (delta.x, delta.y.abs()),
        };
        if primary <= 0.5 {
            continue;
        }
        let score = primary + secondary * 0.5;
        if best
            .as_ref()
            .is_none_or(|(best_score, _)| score < *best_score)
        {
            best = Some((score, node.id.clone()));
        }
    }
    if let Some((_, id)) = best {
        let scope = id.scope();
        vim.focus.focus(id);
        set_scope(vim, scope);
        true
    } else {
        false
    }
}

fn focus_first_in_scopes(vim: &mut VimState, scopes: &[Scope]) {
    if let Some(id) = vim
        .focus
        .nodes()
        .iter()
        .find(|node| node.enabled && scopes.contains(&node.id.scope()))
        .map(|node| node.id.clone())
    {
        let scope = id.scope();
        vim.focus.focus(id);
        set_scope(vim, scope);
    }
}

fn focus_last_in_scopes(vim: &mut VimState, scopes: &[Scope]) {
    if let Some(id) = vim
        .focus
        .nodes()
        .iter()
        .rev()
        .find(|node| node.enabled && scopes.contains(&node.id.scope()))
        .map(|node| node.id.clone())
    {
        let scope = id.scope();
        vim.focus.focus(id);
        set_scope(vim, scope);
    }
}

/// Turn `Enter` on a text node into a real egui focus + Insert mode; activate anything else.
pub(crate) fn activate_focused(ctx: &Context, vim: &mut VimState) -> bool {
    let Some(node) = vim.focus.active().cloned() else {
        vim.status = "nothing focused".to_owned();
        return false;
    };
    if (node.kind == FocusKind::Text || node.kind == FocusKind::Field)
        && let Some(edit) = text_field(ctx, &node.id)
    {
        ctx.memory_mut(|memory| memory.request_focus(edit));
        vim.mode = Mode::Insert;
        vim.insert_focus = Some(edit);
        vim.status = format!("editing {}", node.label);
        ctx.request_repaint();
        return true;
    }
    vim.status.clone_from(&node.label);
    request_activation(ctx, node.id);
    true
}

fn type_search(
    ctx: &Context,
    vim: &mut VimState,
    key: &VimKey,
    restrict: Option<&[Scope]>,
) -> bool {
    let Some(ch) = key.char() else {
        return false;
    };
    if ch.is_control() || ch.is_whitespace() {
        return false;
    }
    if key.is_ctrl() || key.is_command() || key.modifiers.alt {
        return false;
    }
    let now_frame = ctx.cumulative_frame_nr();
    let now_time = ctx.input(|input| input.time);
    let mut search = ctx
        .data(|data| data.get_temp::<SearchState>(search_id()))
        .unwrap_or_default();
    if now_frame > search.frame + 30 || now_time - search.time > 0.75 {
        search.query.clear();
    }
    search.frame = now_frame;
    search.time = now_time;
    search.query.push(ch.to_ascii_lowercase());
    let query = search.query.clone();
    ctx.data_mut(|data| data.insert_temp(search_id(), search));

    let scope = active_scope(vim).unwrap_or(vim.scope);
    let scopes: Vec<Scope> = if let Some(scopes) = restrict {
        scopes.to_vec()
    } else if is_gui_scope(scope) {
        vec![scope]
    } else {
        vec![
            Scope::Menu,
            Scope::SpriteList,
            Scope::AssetList,
            Scope::Backpack,
            Scope::Modal,
        ]
    };
    let found = vim
        .focus
        .nodes()
        .iter()
        .filter(|node| node.enabled && scopes.contains(&node.id.scope()))
        .find(|node| node.label.to_ascii_lowercase().starts_with(query.as_str()))
        .map(|node| node.id.clone());
    if let Some(id) = found {
        let found_scope = id.scope();
        vim.focus.focus(id);
        set_scope(vim, found_scope);
        ctx.request_repaint();
        true
    } else {
        false
    }
}

fn take_pending(ctx: &Context) -> PendingKeys {
    let now = ctx.cumulative_frame_nr();
    let mut pending = ctx
        .data(|data| data.get_temp::<PendingKeys>(pending_id()))
        .unwrap_or_default();
    if now > pending.frame + 2 {
        pending.prefix.clear();
    }
    pending
}

fn store_pending(ctx: &Context, pending: PendingKeys) {
    ctx.data_mut(|data| data.insert_temp(pending_id(), pending));
}

fn clear_pending(ctx: &Context) {
    ctx.data_mut(|data| data.remove::<PendingKeys>(pending_id()));
}

fn raw(rt: &mut dyn Runtime, method: &str, args: serde_json::Value) {
    rt.send(Command::Raw {
        method: method.to_owned(),
        args_json: serde_json::to_string(&args).unwrap_or_default(),
    });
}

fn focused_key(vim: &VimState, scope: Scope) -> Option<&str> {
    vim.focus
        .active()
        .filter(|node| node.id.scope() == scope)
        .and_then(|node| match &node.id {
            FocusId::Item { key, .. } => Some(key.as_str()),
            FocusId::Scope(_) => None,
        })
}

fn sprite_id_from_key(key: &str) -> Option<&str> {
    key.strip_prefix("sprite:")
}

fn asset_index_from_key(key: &str) -> Option<(&'static str, usize)> {
    if let Some(index) = key.strip_prefix("costume:") {
        return index.parse().ok().map(|index| ("costume", index));
    }
    if let Some(index) = key.strip_prefix("sound:") {
        return index.parse().ok().map(|index| ("sound", index));
    }
    None
}

fn open_rename_prompt(
    ctx: &Context,
    app: &mut AppState,
    target: RenameTarget,
    current: &str,
    title: &str,
    label: &str,
) {
    let request = PromptRequest::text(0, title, label, current);
    let prompt = app.modals.request_prompt(request);
    ctx.data_mut(|data| {
        data.insert_temp(rename_id(), PendingRename { prompt, target });
    });
    ctx.request_repaint();
}

fn poll_pending_rename(ctx: &Context, app: &mut AppState, rt: &mut dyn Runtime) {
    let Some(pending) = ctx.data(|data| data.get_temp::<PendingRename>(rename_id())) else {
        return;
    };
    if let Some(outcome) = app.modals.take_prompt_result_matching(pending.prompt) {
        let value = outcome.value.trim().to_owned();
        if !value.is_empty() {
            match &pending.target {
                RenameTarget::Sprite(id) => {
                    raw(rt, "renameSprite", serde_json::json!([id, value]));
                }
                RenameTarget::Costume(id, index) => {
                    raw(rt, "renameCostume", serde_json::json!([index, value, id]));
                }
                RenameTarget::Sound(id, index) => {
                    raw(rt, "renameSound", serde_json::json!([index, value, id]));
                }
            }
        }
        ctx.data_mut(|data| data.remove::<PendingRename>(rename_id()));
    } else if !app.modals.is_open(ModalKind::Prompt) {
        ctx.data_mut(|data| data.remove::<PendingRename>(rename_id()));
    }
}

/// Consume the keys captured for this frame and apply them to the GUI chrome.
///
/// Returns true when at least one key was consumed. Only Normal/Visual modes are handled;
/// Insert, Command, Search and Help are owned by `rw-vim` and the focused text widget.
pub fn vim_input(
    ctx: &Context,
    vim: &mut VimState,
    app: &mut AppState,
    rt: &mut dyn Runtime,
    _theme: &Theme,
) -> bool {
    if !vim.enabled {
        return false;
    }
    poll_pending_rename(ctx, app, rt);
    // A submitted text field drops egui focus while Vim is still in Insert mode; return to
    // Normal so the next key is handled by the Vim layer instead of disappearing.
    if vim.mode == Mode::Insert && !ctx.text_edit_focused() {
        vim.mode = Mode::Normal;
        vim.insert_focus = None;
    }
    if vim.scope == Scope::Modal && !app.modals.any_modal_open() {
        vim.scope = Scope::Editor;
    }
    if vim.scope == Scope::Menu
        && !menu::is_open(ctx)
        && !crate::target_pane::widgets::has_active_context_menu(ctx)
    {
        vim.scope = Scope::Editor;
    }

    if vim.mode != Mode::Normal {
        return false;
    }
    if app.player_only || app.embedded {
        // Player/embedded modes disable the editor chrome; let the project keep the keyboard.
        return false;
    }
    if vim.keys.is_empty() {
        return false;
    }
    if app.modals.any_modal_open()
        && !vim
            .focus
            .active()
            .is_some_and(|node| node.id.scope() == Scope::Modal)
    {
        modals::default_focus(ctx, vim);
    }
    let modal_open = app.modals.any_modal_open();
    let menu_open = menu::is_open(ctx);
    let context_open = crate::target_pane::widgets::has_active_context_menu(ctx);
    const MODAL_SCOPES: &[Scope] = &[Scope::Modal];
    const MENU_SCOPES: &[Scope] = &[Scope::MenuBar, Scope::Menu];
    const CONTEXT_SCOPES: &[Scope] = &[Scope::Menu];
    let restrict: Option<&[Scope]> = if modal_open {
        Some(MODAL_SCOPES)
    } else if menu_open {
        Some(MENU_SCOPES)
    } else if context_open {
        Some(CONTEXT_SCOPES)
    } else {
        None
    };

    // `begin_frame` records both the key event and its text payload for letters. Keep the key
    // events only; fall back to text events for IME/no-key input.
    let original_keys = vim.keys.clone();
    let has_keys = vim.keys.iter().any(|key| key.key.is_some());
    let mut keys = std::mem::take(&mut vim.keys);
    if has_keys {
        keys.retain(|key| key.key.is_some());
    }

    let mut consumed_any = false;
    let mut pending = take_pending(ctx);

    for key in &keys {
        if key.is_ctrl() && key.is_command() {
            continue;
        }
        // Stage input and player mode are filtered above.
        if key.is(Key::Escape) {
            if crate::target_pane::widgets::close_active_context_menu(ctx) {
                consumed_any = true;
                continue;
            }
            if menu::is_open(ctx) {
                // Submenu first, then the whole menu (mirrors the mouse Escape behaviour).
                if !menu::close_submenu(ctx) {
                    menu::close(ctx);
                    vim.status = "menu closed".to_owned();
                }
                consumed_any = true;
                continue;
            }
            if app.modals.any_modal_open() {
                modals::close_top(ctx, app, rt);
                consumed_any = true;
                continue;
            }
            // Drawing-code owned dialogs that are not `ModalKind`s still need a safe Escape.
            if crate::backpack::rename_open(ctx) {
                crate::backpack::request_rename_cancel(ctx);
                consumed_any = true;
                continue;
            }
            if crate::target_pane::direction_popover_open(ctx) {
                crate::target_pane::request_direction_popover_close(ctx);
                consumed_any = true;
                continue;
            }
            if crate::modals::close_focused_alert(ctx, vim) {
                consumed_any = true;
                continue;
            }
            if matches!(vim.scope, Scope::MenuBar | Scope::Menu) {
                vim.scope = Scope::Editor;
                vim.status.clear();
                consumed_any = true;
                continue;
            }
            let scope = active_scope(vim).unwrap_or(vim.scope);
            if is_gui_scope(scope) {
                vim.clear_pending();
                vim.status.clear();
                consumed_any = true;
                continue;
            }
            // Another surface (blocks, paint, sound) owns Escape here.
            continue;
        }

        // `Ctrl+g` is the chrome prefix while another surface owns `g` (`gg` in the workspace).
        if key.is(Key::G) && key.is_ctrl() {
            if restrict.is_some() {
                consumed_any = true;
                continue;
            }
            pending.prefix = "g".to_owned();
            pending.frame = ctx.cumulative_frame_nr();
            store_pending(ctx, pending.clone());
            consumed_any = true;
            continue;
        }
        if !pending.prefix.is_empty() {
            let prefix = std::mem::take(&mut pending.prefix);
            if modal_open {
                if key.lower() == Some('g') {
                    focus_first_in_scopes(vim, MODAL_SCOPES);
                }
                clear_pending(ctx);
                consumed_any = true;
                continue;
            }
            let handled = match (prefix.as_str(), key.lower()) {
                ("g", Some('g')) => {
                    if let Some(scopes) = restrict {
                        focus_first_in_scopes(vim, scopes);
                    } else {
                        focus_first_in_scope(vim);
                    }
                    true
                }
                ("g", Some('m')) => focus_scope(ctx, vim, Scope::MenuBar),
                ("g", Some('s')) => focus_scope(ctx, vim, Scope::SpriteList),
                ("g", Some('a')) => focus_scope(ctx, vim, Scope::AssetList),
                ("g", Some('h')) => focus_scope(ctx, vim, Scope::StageHeader),
                ("g", Some('b')) => focus_scope(ctx, vim, Scope::Backpack),
                ("g", Some('t')) => focus_scope(ctx, vim, Scope::Tabs),
                ("g", Some('i')) => {
                    vim.scope = Scope::Editor;
                    vim.status = "editor".to_owned();
                    true
                }
                _ => false,
            };
            clear_pending(ctx);
            pending.frame = ctx.cumulative_frame_nr();
            if handled {
                consumed_any = true;
                continue;
            }
            // Unknown prefix: fall through and let the key act normally.
        }

        if key.is(Key::Tab) {
            let scope = active_scope(vim).unwrap_or(vim.scope);
            if let Some(scopes) = restrict {
                move_scope_order(vim, scopes, if key.is_shift() { -1 } else { 1 });
                consumed_any = true;
            } else if is_gui_scope(scope) {
                move_order(vim, if key.is_shift() { -1 } else { 1 });
                consumed_any = true;
            }
            continue;
        }
        if (key.is_enter() || key.is(Key::Space)) && active_scope(vim).is_some() {
            let allowed = restrict.is_none_or(|scopes| {
                vim.focus
                    .active()
                    .is_some_and(|node| scopes.contains(&node.id.scope()))
            });
            if allowed {
                activate_focused(ctx, vim);
            }
            consumed_any = true;
            continue;
        }
        match key.char() {
            Some(':') if !key.is_shift() => {
                // `vim_input` owns the state (egui storage is empty here), so open the overlays
                // by mutating it directly instead of `rw_vim::open_command`.
                vim.mode = Mode::Command;
                vim.command = Some(CommandLineState::new(CommandKind::Command));
                consumed_any = true;
                continue;
            }
            Some('?') => {
                vim.mode = Mode::Help;
                vim.help = true;
                consumed_any = true;
                continue;
            }
            Some('/') => {
                if app.modals.any_modal_open() {
                    modals::focus_first_text(ctx, vim);
                    consumed_any = true;
                } else if is_gui_scope(active_scope(vim).unwrap_or(vim.scope)) {
                    vim.mode = Mode::Search;
                    vim.search_backwards = false;
                    vim.search_text.clear();
                    vim.command = Some(CommandLineState::new(CommandKind::Search));
                    consumed_any = true;
                }
                continue;
            }
            _ => {}
        }

        let scope = if let Some(scopes) = restrict {
            active_scope(vim)
                .filter(|scope| scopes.contains(scope))
                .unwrap_or(scopes[0])
        } else {
            active_scope(vim).unwrap_or(vim.scope)
        };
        let scope_handled = match scope {
            Scope::MenuBar => menu::handle_key(ctx, vim, key),
            Scope::Menu if menu::is_open(ctx) => menu::handle_key(ctx, vim, key),
            Scope::SpriteList | Scope::SpriteInfo | Scope::StageSelector => {
                targets::handle_key(ctx, vim, app, rt, key)
            }
            Scope::AssetList => assets::handle_key(ctx, vim, app, rt, key),
            Scope::StageHeader => stage::handle_key(ctx, vim, app, rt, key),
            Scope::Modal => modals::handle_key(ctx, vim, key),
            Scope::Backpack => backpack::handle_key(ctx, vim, key),
            _ => false,
        };
        if scope_handled {
            consumed_any = true;
            continue;
        }

        // Uppercase `G` is the last item; `g` starts the prefix and must be stored.
        if key.is(Key::G) && key.is_shift() && is_gui_scope(scope) {
            if let Some(scopes) = restrict {
                focus_last_in_scopes(vim, scopes);
            } else {
                focus_last_in_scope(vim);
            }
            consumed_any = true;
            continue;
        }
        if key.is(Key::G) && is_gui_scope(scope) {
            pending.prefix = "g".to_owned();
            pending.frame = ctx.cumulative_frame_nr();
            store_pending(ctx, pending.clone());
            consumed_any = true;
            continue;
        }

        // `h`/`l` on a range node steps the value instead of moving the ring. Shift multiplies
        // the step by 10 (dial degrees, trim percent, list intervals).
        let range_step = match key.key {
            Some(Key::H) | Some(Key::ArrowLeft) => Some(-1.0_f64),
            Some(Key::L) | Some(Key::ArrowRight) => Some(1.0_f64),
            _ => None,
        };
        if let Some(step) = range_step
            && let Some(node) = vim.focus.active().cloned()
            && node.kind.is_range()
        {
            let multiplier = if key.is_shift() { 10.0 } else { 1.0 };
            request_adjust(ctx, node.id, step * multiplier);
            vim.status = format!("{} {}{}", node.label, if step > 0.0 { "+" } else { "" }, step);
            consumed_any = true;
            continue;
        }

        let direction = match key.key {
            Some(Key::H) => Some(Direction::Left),
            Some(Key::J) => Some(Direction::Down),
            Some(Key::K) => Some(Direction::Up),
            Some(Key::L) => Some(Direction::Right),
            Some(Key::ArrowLeft) => Some(Direction::Left),
            Some(Key::ArrowRight) => Some(Direction::Right),
            Some(Key::ArrowUp) => Some(Direction::Up),
            Some(Key::ArrowDown) => Some(Direction::Down),
            _ => None,
        };
        if let Some(direction) = direction
            && is_list_scope(scope)
        {
            if let Some(scopes) = restrict {
                move_scope_spatial(vim, scopes, direction);
            } else {
                move_focus(vim, direction);
            }
            consumed_any = true;
            continue;
        }

        if is_gui_scope(scope) && type_search(ctx, vim, key, restrict) {
            consumed_any = true;
            continue;
        }

        // Keys in a GUI scope belong to the chrome adapter even when unbound; this keeps them
        // from leaking into hidden widgets. Editor/workspace scopes keep their own adapter.
        if is_gui_scope(scope) {
            consumed_any = true;
        }
    }

    pending.frame = ctx.cumulative_frame_nr();
    if pending.prefix.is_empty() {
        ctx.data_mut(|data| data.remove::<PendingKeys>(pending_id()));
    } else {
        store_pending(ctx, pending);
    }
    if consumed_any {
        vim.keys.clear();
    } else {
        // Another surface owns these keys (workspace/paint/sound); leave them in the queue.
        vim.keys = original_keys;
    }
    consumed_any
}

/// Static help rows contributed by the GUI chrome. The host appends these to `:help`.
pub fn vim_help() -> &'static [(&'static str, &'static str)] {
    &[
        ("Tab / Shift+Tab", "next / previous focusable element"),
        ("h j k l / arrows", "move focus between chrome controls"),
        ("Enter / Space", "activate the focused control"),
        (
            "gm / gs / ga / gh / gb",
            "jump to menu / sprites / assets / stage / backpack",
        ),
        ("Ctrl+g m", "jump to the menu bar from the block workspace"),
        ("gg / G", "first / last item in the current surface"),
        ("type letters", "find a menu entry, sprite or asset by name"),
        ("a", "add (sprite / costume / sound)"),
        ("d / x / e / r", "duplicate / delete / export / rename"),
        ("J / K", "reorder the focused asset"),
        ("v", "show or hide the focused sprite"),
        ("m", "open the context menu for the focused item"),
        ("f / p", "favorite / preview the focused library card"),
        ("t / T", "next / previous library category"),
        ("s", "focus the library search field"),
        ("h / l", "adjust a focused range (direction dial, trim, interval)"),
        ("r / s / f", "run / stop / fullscreen on the stage header"),
        ("1 / 2 / 3", "small / large / full stage size"),
        ("Esc", "close menu / modal / popup, or leave the surface"),
        ("? / :", "help / command line"),
    ]
}

/// Create a GUI scope focus id with a stable key. Shared by the surface adapters.
pub(crate) fn id(scope: Scope, key: impl Into<String>) -> FocusId {
    FocusId::item(scope, key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rw_vim::VimSettings;

    fn node(scope: Scope, key: &str, rect: Rect, label: &str) -> FocusNode {
        FocusNode::new(FocusId::item(scope, key), rect, FocusKind::Button, label, 0)
    }

    #[test]
    fn spatial_navigation_moves_down_a_sprite_grid() {
        let mut registry = rw_vim::FocusRegistry::default();
        for (index, y) in [0.0, 70.0, 140.0].iter().enumerate() {
            registry.register(node(
                Scope::SpriteList,
                &format!("sprite:{index}"),
                Rect::from_min_size(egui::pos2(0.0, *y), egui::vec2(64.0, 64.0)),
                "Sprite",
            ));
        }
        registry.validate();
        assert_eq!(
            registry.active_id(),
            Some(&FocusId::item(Scope::SpriteList, "sprite:0"))
        );
        assert!(registry.move_spatial(Direction::Down));
        assert_eq!(
            registry.active_id(),
            Some(&FocusId::item(Scope::SpriteList, "sprite:1"))
        );
        assert!(registry.move_order(1));
        assert_eq!(
            registry.active_id(),
            Some(&FocusId::item(Scope::SpriteList, "sprite:2"))
        );
    }

    #[test]
    fn activation_round_trip_only_consumes_matching_scope() {
        let ctx = Context::default();
        rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
        rw_vim::with_state(&ctx, |state| state.capturing = true);
        let id = FocusId::item(Scope::SpriteList, "sprite:1");
        register(
            &ctx,
            FocusNode::new(
                id.clone(),
                Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(4.0, 4.0)),
                FocusKind::ListItem,
                "Sprite1",
                0,
            ),
        );
        focus_id(&ctx, id.clone());
        request_activation(&ctx, id.clone());
        assert_eq!(take_activation(&ctx, Scope::AssetList), None);
        assert_eq!(take_activation(&ctx, Scope::SpriteList), Some(id.clone()));
        assert!(!activate(&ctx, &id));
    }

    #[test]
    fn help_rows_have_non_empty_keys_and_text() {
        for (keys, description) in vim_help() {
            assert!(!keys.is_empty());
            assert!(!description.is_empty());
        }
    }

    #[test]
    fn enter_queues_activation_for_the_focused_menu_item() {
        let ctx = Context::default();
        rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
        rw_vim::begin_frame(&ctx);
        let id = FocusId::item(Scope::Menu, "menu:2:0");
        register(
            &ctx,
            FocusNode::new(
                id.clone(),
                Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(10.0, 10.0)),
                FocusKind::MenuItem,
                "New",
                0,
            ),
        );
        focus_id(&ctx, id.clone());
        let mut vim = rw_vim::take_state(&ctx);
        vim.keys = vec![VimKey::from_key(
            egui::Key::Enter,
            egui::Modifiers::NONE,
            false,
        )];
        let mut app = AppState::default();
        let mut rt = rw_bridge::NullRuntime::default();
        assert!(vim_input(
            &ctx,
            &mut vim,
            &mut app,
            &mut rt,
            &Theme::default()
        ));
        rw_vim::set_state(&ctx, vim);
        assert_eq!(take_activation(&ctx, Scope::Menu), Some(id));
    }

    #[test]
    fn type_search_moves_focus_to_the_menu_entry_with_the_prefix() {
        let ctx = Context::default();
        rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
        rw_vim::begin_frame(&ctx);
        for (order, (key, label)) in [
            ("menu:0:0", "New"),
            ("menu:0:1", "File"),
            ("menu:0:2", "Edit"),
        ]
        .into_iter()
        .enumerate()
        {
            register(
                &ctx,
                FocusNode::new(
                    FocusId::item(Scope::Menu, key),
                    Rect::from_min_size(
                        egui::pos2(0.0, order as f32 * 20.0),
                        egui::vec2(40.0, 16.0),
                    ),
                    FocusKind::MenuItem,
                    label,
                    order,
                ),
            );
        }
        focus_id(&ctx, FocusId::item(Scope::Menu, "menu:0:0"));
        let mut vim = rw_vim::take_state(&ctx);
        let key = VimKey::from_key(egui::Key::F, egui::Modifiers::NONE, false);
        assert!(type_search(&ctx, &mut vim, &key, None));
        assert_eq!(
            vim.focus.active_id(),
            Some(&FocusId::item(Scope::Menu, "menu:0:1"))
        );
    }

    #[test]
    fn menu_open_state_round_trips_through_egui_data() {
        let ctx = Context::default();
        assert!(!menu::is_open(&ctx));
        let state = crate::menu_bar::MenuBarState {
            open: Some(crate::menu_bar::TopMenu::File),
            ..Default::default()
        };
        crate::menu_bar::store_state(&ctx, state);
        assert!(menu::is_open(&ctx));
        menu::close(&ctx);
        assert!(!menu::is_open(&ctx));
    }

    #[derive(Default)]
    struct RecordingRuntime {
        commands: Vec<Command>,
    }

    impl Runtime for RecordingRuntime {
        fn send(&mut self, cmd: Command) {
            self.commands.push(cmd);
        }
        fn poll(&mut self) -> Vec<rw_core::Event> {
            Vec::new()
        }
        fn set_stage_rect(&mut self, _rect: Option<[f32; 4]>) {}
    }

    #[test]
    fn focused_sprite_shortcuts_send_runtime_commands() {
        let ctx = Context::default();
        rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
        rw_vim::begin_frame(&ctx);
        let mut app = AppState::default();
        app.targets.push(rw_core::Target {
            id: "sprite-1".into(),
            name: "Sprite1".into(),
            ..Default::default()
        });
        app.editing_target = Some("sprite-1".into());
        let id = FocusId::item(Scope::SpriteList, "sprite:sprite-1");
        register(
            &ctx,
            FocusNode::new(
                id.clone(),
                Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(64.0, 64.0)),
                FocusKind::ListItem,
                "Sprite1",
                0,
            ),
        );
        focus_id(&ctx, id);
        let mut vim = rw_vim::take_state(&ctx);
        vim.keys = vec![VimKey::from_key(egui::Key::X, egui::Modifiers::NONE, false)];
        let mut rt = RecordingRuntime::default();
        assert!(vim_input(
            &ctx,
            &mut vim,
            &mut app,
            &mut rt,
            &Theme::default()
        ));
        assert!(matches!(
            rt.commands.as_slice(),
            [Command::Raw { method, .. }] if method == "deleteSprite"
        ));
    }

    fn enabled_ctx() -> Context {
        let ctx = Context::default();
        Theme::default().install(&ctx);
        rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
        rw_vim::begin_frame(&ctx);
        ctx
    }

    fn focus_ids(ctx: &Context) -> Vec<FocusId> {
        rw_vim::with_state(ctx, |state| {
            state
                .focus
                .nodes()
                .iter()
                .map(|node| node.id.clone())
                .collect()
        })
    }

    /// Draw the alert bar / loader / modal stack once and swallow the texture deltas.
    fn draw_modals(
        ctx: &Context,
        app: &mut AppState,
        rt: &mut dyn rw_bridge::Runtime,
        theme: &Theme,
    ) {
        let mut output = ctx.run_ui(egui::RawInput::default(), |_ui| {
            crate::modals::show(ctx, app, rt, theme);
        });
        output.textures_delta.clear();
    }

    #[test]
    fn h_and_l_adjust_a_range_node_instead_of_moving_focus() {
        let ctx = enabled_ctx();
        let dial = FocusId::item(Scope::SpriteInfo, "direction_dial");
        register(
            &ctx,
            FocusNode::new(
                dial.clone(),
                Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 100.0)),
                FocusKind::Range,
                "Direction",
                0,
            ),
        );
        focus_id(&ctx, dial.clone());
        let mut vim = rw_vim::take_state(&ctx);
        vim.keys = vec![VimKey::from_key(
            egui::Key::L,
            egui::Modifiers::NONE,
            false,
        )];
        let mut app = AppState::default();
        let mut rt = rw_bridge::NullRuntime::default();
        assert!(vim_input(
            &ctx,
            &mut vim,
            &mut app,
            &mut rt,
            &Theme::default()
        ));
        rw_vim::set_state(&ctx, vim);
        assert_eq!(take_adjust(&ctx, &dial), Some(1.0));

        // Shift scales the step for coarse range edits.
        let mut vim = rw_vim::take_state(&ctx);
        vim.keys = vec![VimKey::from_key(
            egui::Key::H,
            egui::Modifiers::SHIFT,
            false,
        )];
        assert!(vim_input(
            &ctx,
            &mut vim,
            &mut app,
            &mut rt,
            &Theme::default()
        ));
        rw_vim::set_state(&ctx, vim);
        assert_eq!(take_adjust(&ctx, &dial), Some(-10.0));
    }

    #[test]
    fn library_tag_cycle_focuses_the_next_pill_and_queues_activation() {
        let ctx = enabled_ctx();
        for (order, tag) in ["all", "animals", "music"].into_iter().enumerate() {
            register(
                &ctx,
                FocusNode::new(
                    FocusId::item(Scope::Modal, format!("library:tag:{tag}")),
                    Rect::from_min_size(
                        egui::pos2(order as f32 * 60.0, 0.0),
                        egui::vec2(56.0, 32.0),
                    ),
                    FocusKind::Tab,
                    tag,
                    order,
                ),
            );
        }
        focus_id(&ctx, FocusId::item(Scope::Modal, "library:tag:all"));
        let mut vim = rw_vim::take_state(&ctx);
        let key = VimKey::from_key(egui::Key::T, egui::Modifiers::NONE, false);
        assert!(library::handle_key(&ctx, &mut vim, &key));
        assert_eq!(
            vim.focus.active_id(),
            Some(&FocusId::item(Scope::Modal, "library:tag:animals"))
        );
        rw_vim::set_state(&ctx, vim);
        assert_eq!(
            take_activation(&ctx, Scope::Modal),
            Some(FocusId::item(Scope::Modal, "library:tag:animals"))
        );
    }

    #[test]
    fn restore_points_modal_registers_rows_and_actions_and_delete_all_confirms() {
        let ctx = enabled_ctx();
        let mut app = AppState::default();
        app.modals.restore_points.points = vec![rw_core::RestorePoint {
            id: 42,
            label: "Project".into(),
            size_bytes: 1024,
            created: 1_764_267_843,
            asset_count: 3,
        }];
        app.modals.open(ModalKind::RestorePoints);
        let mut rt = rw_bridge::NullRuntime::default();
        let theme = Theme::default();
        draw_modals(&ctx, &mut app, &mut rt, &theme);

        // A freshly opened modal takes the ring, and the default is content, not the close button.
        let state = rw_vim::take_state(&ctx);
        assert_eq!(state.scope, Scope::Modal);
        assert!(
            state
                .focus
                .active()
                .is_some_and(|node| node.id.scope() == Scope::Modal),
            "modal default focus must land inside the modal"
        );
        rw_vim::set_state(&ctx, state);

        let ids = focus_ids(&ctx);
        for key in [
            "restore:interval",
            "restore:row:42",
            "restore:export:42",
            "restore:delete:42",
            "restore:delete_all",
            "close:restore-points-modal",
        ] {
            let id = FocusId::item(Scope::Modal, key);
            assert!(ids.contains(&id), "missing focus node {key}");
        }

        request_activation(
            &ctx,
            FocusId::item(Scope::Modal, "restore:delete_all"),
        );
        draw_modals(&ctx, &mut app, &mut rt, &theme);
        assert!(app.modals.is_open(ModalKind::Confirm));
    }

    #[test]
    fn settings_modal_registers_help_links_and_store_button() {
        let ctx = enabled_ctx();
        let mut app = AppState::default();
        app.modals.settings.help_open[1] = true;
        app.modals.open(ModalKind::Settings);
        let mut rt = rw_bridge::NullRuntime::default();
        let theme = Theme::default();
        draw_modals(&ctx, &mut app, &mut rt, &theme);

        let ids = focus_ids(&ctx);
        for key in [
            "settings:1",
            "settings:help:1",
            "settings:learn:1",
            "settings:stage_help",
            "settings:store_project_options",
        ] {
            let id = FocusId::item(Scope::Modal, key);
            assert!(ids.contains(&id), "missing focus node {key}");
        }
    }

    #[test]
    fn alerts_register_their_close_button() {
        let ctx = enabled_ctx();
        let mut app = AppState::default();
        app.modals
            .alert(rw_core::Alert::warn("Could not save the project."));
        let mut rt = rw_bridge::NullRuntime::default();
        let theme = Theme::default();
        draw_modals(&ctx, &mut app, &mut rt, &theme);
        let ids = focus_ids(&ctx);
        assert!(ids.contains(&FocusId::item(Scope::Modal, "alert:0:close")));
    }

    #[test]
    fn library_registers_tags_items_open_links_and_sound_controls() {
        let ctx = enabled_ctx();
        let mut app = AppState::default();
        app.modals.open_library(rw_core::LibraryKind::Sound);
        let mut rt = rw_bridge::NullRuntime::default();
        let theme = Theme::default();
        draw_modals(&ctx, &mut app, &mut rt, &theme);

        let keys: Vec<String> = focus_ids(&ctx)
            .into_iter()
            .filter_map(|id| match id {
                FocusId::Item { key, .. } => Some(key),
                FocusId::Scope(_) => None,
            })
            .collect();
        assert!(keys.iter().any(|key| key == "library:search"));
        assert!(keys.iter().any(|key| key == "library:tag:all"));
        assert!(keys.iter().any(|key| key.starts_with("library:item:")));
        assert!(keys.iter().any(|key| key.starts_with("library:play:")));
        assert!(keys.iter().any(|key| key.starts_with("library:favorite:")));

        // `s` jumps to the search field, `f` queues a favorite toggle for the focused card.
        let mut vim = rw_vim::take_state(&ctx);
        let s = VimKey::from_key(egui::Key::S, egui::Modifiers::NONE, false);
        assert!(library::handle_key(&ctx, &mut vim, &s));
        assert_eq!(
            vim.focus.active_id(),
            Some(&FocusId::item(Scope::Modal, "library:search"))
        );
        rw_vim::set_state(&ctx, vim);
    }

    #[test]
    fn modal_default_focus_skips_alert_buttons() {
        let ctx = enabled_ctx();
        let mut app = AppState::default();
        app.modals
            .alert(rw_core::Alert::warn("Could not save the project."));
        app.modals.open(ModalKind::Settings);
        let mut rt = rw_bridge::NullRuntime::default();
        let theme = Theme::default();
        draw_modals(&ctx, &mut app, &mut rt, &theme);

        let state = rw_vim::take_state(&ctx);
        let active = state.focus.active().expect("settings modal takes focus");
        let key = match &active.id {
            FocusId::Item { key, .. } => key.clone(),
            FocusId::Scope(_) => String::new(),
        };
        assert!(
            !key.starts_with("alert:"),
            "default focus must not land on an alert button, got {key}"
        );
        rw_vim::set_state(&ctx, state);
    }

    #[test]
    fn vim_off_registers_no_focus_nodes() {
        let ctx = Context::default();
        Theme::default().install(&ctx);
        let mut app = AppState::default();
        app.modals.restore_points.points = vec![rw_core::RestorePoint {
            id: 7,
            label: "Project".into(),
            size_bytes: 10,
            created: 0,
            asset_count: 1,
        }];
        app.modals.open(ModalKind::RestorePoints);
        let mut rt = rw_bridge::NullRuntime::default();
        let theme = Theme::default();
        draw_modals(&ctx, &mut app, &mut rt, &theme);
        assert!(focus_ids(&ctx).is_empty());
        assert!(rw_vim::focus_snapshot(&ctx).nodes().is_empty());
    }

    #[test]
    fn colon_and_help_open_the_overlays_from_a_gui_scope() {
        let ctx = enabled_ctx();
        let sprite = FocusId::item(Scope::SpriteList, "sprite:1");
        register(
            &ctx,
            FocusNode::new(
                sprite.clone(),
                Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(64.0, 64.0)),
                FocusKind::ListItem,
                "Sprite1",
                0,
            ),
        );
        focus_id(&ctx, sprite);
        let mut app = AppState::default();
        let mut rt = rw_bridge::NullRuntime::default();

        let mut vim = rw_vim::take_state(&ctx);
        vim.keys = vec![VimKey::from_key(
            egui::Key::Colon,
            egui::Modifiers::NONE,
            false,
        )];
        assert!(vim_input(
            &ctx,
            &mut vim,
            &mut app,
            &mut rt,
            &Theme::default()
        ));
        rw_vim::set_state(&ctx, vim);
        let vim = rw_vim::take_state(&ctx);
        assert_eq!(vim.mode, Mode::Command);
        assert!(vim.command.is_some());
        rw_vim::set_state(&ctx, vim);

        let mut vim = rw_vim::take_state(&ctx);
        vim.mode = Mode::Normal;
        vim.command = None;
        vim.keys = vec![VimKey::from_key(
            egui::Key::Questionmark,
            egui::Modifiers::SHIFT,
            false,
        )];
        assert!(vim_input(
            &ctx,
            &mut vim,
            &mut app,
            &mut rt,
            &Theme::default()
        ));
        rw_vim::set_state(&ctx, vim);
        let vim = rw_vim::take_state(&ctx);
        assert_eq!(vim.mode, Mode::Help);
        assert!(vim.help);
        rw_vim::set_state(&ctx, vim);
    }

    #[test]
    fn escape_requests_backpack_rename_cancel() {
        let ctx = enabled_ctx();
        crate::backpack::set_rename_open(&ctx, true);
        let mut vim = rw_vim::take_state(&ctx);
        vim.keys = vec![VimKey::from_key(
            egui::Key::Escape,
            egui::Modifiers::NONE,
            false,
        )];
        let mut app = AppState::default();
        let mut rt = rw_bridge::NullRuntime::default();
        assert!(vim_input(
            &ctx,
            &mut vim,
            &mut app,
            &mut rt,
            &Theme::default()
        ));
        rw_vim::set_state(&ctx, vim);
        assert!(crate::backpack::rename_cancel_requested(&ctx));
    }
}
