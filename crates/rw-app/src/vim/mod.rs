//! App-shell integration of the optional Vim layer.
//!
//! `rw-vim` owns the mode/scope state, key capture, focus graph and overlays. This module owns
//! everything that needs the application shell: persisted settings (Web `localStorage`, native
//! `settings.json`), the `:` command dispatcher, tab/stage/monitor focus registration, the
//! keyboard pointer injection hook and the platform-specific stage input isolation.
//!
//! Domain adapters (`rw-gui`, `rw-blocks`, `rw-paint`, `rw-sound`) are wired in by
//! [`register_domain_handler`]; [`dispatch`] calls them after the app-level bindings. Keeping the
//! hook list dynamic means the app crate compiles without any of the in-progress domain APIs.

pub mod command;
pub mod focus;
pub mod hud;
pub mod keys;
pub mod pointer;
pub mod stage;

use egui::{Context, Id};
use rw_bridge::Runtime;
use rw_core::AppState;
use rw_vim::{Mode, Scope, VimSettings, VimState};

#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

pub use command::run as run_command;
pub use focus::{
    TabTarget, activate_tab_index, activate_tab_key, focus_scope, focus_scope_in, register_stage,
    register_tabs, resolve_pending_focus, tab_targets,
};
pub use hud::show as show_hud;
pub use pointer::raw_input_hook;
pub use stage::cache_monitors;

/// Web `localStorage` key. Mirrors TurboWarp's `tw:*` convention.
pub const STORAGE_KEY: &str = "rw:vim";

const SAVED_ENABLED_ID: &str = "rw-vim-saved-enabled";
const FORCE_OFF_ID: &str = "rw-vim-force-off";
const PERSIST_OFF_ID: &str = "rw-vim-persist-off";
const PUBLISHED_CAPTURE_ID: &str = "rw-vim-capture-published";

/// Platform/session inputs that decide whether Vim starts enabled.
///
/// Precedence: pixel tests and player/embed pages force it off, then an explicit URL/environment
/// override, then the persisted setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BootOptions {
    /// `?vim=1` / `?vim=0` (Web). `None` when the parameter is absent.
    pub url_enabled: Option<bool>,
    /// `RUSTWARP_VIM=1` / `=0` (native). `None` when the variable is unset.
    pub env_enabled: Option<bool>,
    /// `?pixeltest=1`: never show the layer, and never persist while it is active.
    pub pixel_test: bool,
    /// Player and embedded pages have no editor chrome, so Vim is disabled there.
    pub player_or_embedded: bool,
}

impl BootOptions {
    #[cfg(target_arch = "wasm32")]
    pub fn for_web(
        config: &crate::url_params::UrlConfig,
        pixel_test: bool,
        player_or_embedded: bool,
    ) -> Self {
        Self {
            url_enabled: config.vim_override,
            env_enabled: None,
            pixel_test,
            player_or_embedded,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn for_native(player_or_embedded: bool) -> Self {
        Self {
            url_enabled: None,
            env_enabled: std::env::var("RUSTWARP_VIM")
                .ok()
                .as_deref()
                .and_then(parse_flag),
            pixel_test: false,
            player_or_embedded,
        }
    }

    fn forced_off(self) -> bool {
        self.pixel_test || self.player_or_embedded
    }
}

/// Parse a boolean-ish URL/environment value. Absent or empty means "not specified".
pub fn parse_flag(value: &str) -> Option<bool> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    Some(!matches!(
        value.to_ascii_lowercase().as_str(),
        "0" | "false" | "no" | "off"
    ))
}

/// Resolve the startup `enabled` flag from the persisted preference and the session overrides.
pub fn resolve_enabled(persisted: bool, options: BootOptions) -> bool {
    if options.forced_off() {
        return false;
    }
    options
        .url_enabled
        .or(options.env_enabled)
        .unwrap_or(persisted)
}

/// Read the persisted Vim settings from the platform store.
#[cfg(target_arch = "wasm32")]
pub fn load_persisted_settings() -> VimSettings {
    let Some(storage) = web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    else {
        return VimSettings::default();
    };
    storage
        .get_item(STORAGE_KEY)
        .ok()
        .flatten()
        .and_then(|raw| VimSettings::from_json(&raw))
        .unwrap_or_default()
}

/// Read the persisted Vim settings from the platform store.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_persisted_settings() -> VimSettings {
    crate::native_settings::NativeSettings::load(crate::native_settings::app_data_dir().as_deref())
        .vim_settings()
}

/// Persist Vim settings to the platform store. Failures are logged, never fatal.
#[cfg(target_arch = "wasm32")]
pub fn save_persisted_settings(settings: &VimSettings) {
    let Some(storage) = web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    else {
        return;
    };
    if let Err(error) = storage.set_item(STORAGE_KEY, &settings.to_json()) {
        log::warn!("[vim] could not write {STORAGE_KEY}: {error:?}");
    }
}

/// Persist Vim settings to the platform store. Failures are logged, never fatal.
#[cfg(not(target_arch = "wasm32"))]
pub fn save_persisted_settings(settings: &VimSettings) {
    save_native_settings(settings, crate::native_settings::app_data_dir().as_deref());
}

/// Read-modify-write the native `settings.json` so Vim never clobbers the other desktop keys.
#[cfg(not(target_arch = "wasm32"))]
pub fn save_native_settings(settings: &VimSettings, dir: Option<&Path>) {
    let mut native = crate::native_settings::NativeSettings::load(dir);
    native.set_vim_settings(settings.clone());
    native.save(dir);
}

/// Begin a Vim frame. Wraps [`rw_vim::begin_frame`] with the parts the host must persist:
///
/// - `Ctrl+Alt+V` is consumed here so it can re-enable Vim after it was turned off (the core
///   only checks the shortcut while enabled) and so the decision is written to the settings
///   store immediately.
pub fn begin_frame(ctx: &Context) {
    let toggle = ctx.input_mut(|input| {
        input.consume_key(egui::Modifiers::CTRL | egui::Modifiers::ALT, egui::Key::V)
    });
    if toggle && !forced_off(ctx) {
        let enabled = rw_vim::with_state(ctx, |state| state.enabled);
        set_enabled(ctx, !enabled);
    }
    rw_vim::begin_frame(ctx);
}

/// Apply the startup settings. Must run before the first [`rw_vim::begin_frame`].
pub fn init(ctx: &Context, options: BootOptions) {
    let mut settings = load_persisted_settings();
    settings.enabled = resolve_enabled(settings.enabled, options);
    rw_vim::apply_settings(ctx, settings.clone());
    mark_saved(ctx, settings.enabled);
    let forced = options.forced_off();
    ctx.data_mut(|data| {
        data.insert_temp(Id::unique(FORCE_OFF_ID), forced);
        data.insert_temp(Id::unique(PERSIST_OFF_ID), forced);
    });
}

/// True while a pixel test or a player page keeps Vim off. Toggles are refused while this is set.
fn forced_off(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(Id::unique(FORCE_OFF_ID)))
        .unwrap_or(false)
}

/// Persistence is suppressed for the same pages, and for unit tests that must not touch the
/// user's real settings file.
fn persist_disabled(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(Id::unique(PERSIST_OFF_ID)))
        .unwrap_or(false)
}

fn mark_saved(ctx: &Context, enabled: bool) {
    ctx.data_mut(|data| data.insert_temp(Id::unique(SAVED_ENABLED_ID), enabled));
}

fn saved_enabled(ctx: &Context) -> Option<bool> {
    ctx.data(|data| data.get_temp::<bool>(Id::unique(SAVED_ENABLED_ID)))
}

/// Persist the current settings if the enabled flag changed since the last save.
///
/// `:set vim`, `:set novim` and `Ctrl+Alt+V` all persist immediately through [`persist_now`];
/// this comparison is the safety net for any other path that flips `state.enabled` (a future
/// menu item, a domain adapter, the core toggle).
pub fn after_frame(ctx: &Context) {
    let enabled = rw_vim::with_state(ctx, |state| state.enabled);
    if saved_enabled(ctx) == Some(enabled) || persist_disabled(ctx) {
        return;
    }
    let settings = rw_vim::with_state(ctx, |state| state.settings.clone());
    save_persisted_settings(&settings);
    mark_saved(ctx, enabled);
}

/// Save the current settings immediately (`:set vim`, `:set novim`).
pub fn persist_now(ctx: &Context) {
    let settings = rw_vim::with_state(ctx, |state| state.settings.clone());
    if !persist_disabled(ctx) {
        save_persisted_settings(&settings);
    }
    mark_saved(ctx, settings.enabled);
}

/// Enable/disable Vim and persist the decision.
pub fn set_enabled(ctx: &Context, enabled: bool) {
    if enabled && forced_off(ctx) {
        message(ctx, "Vim is disabled in player pages and pixel tests");
        return;
    }
    rw_vim::set_enabled(ctx, enabled);
    // `rw_vim::set_enabled` updates `settings.enabled`, which `persist_now` reads.
    persist_now(ctx);
    rw_vim::with_state(ctx, |state| {
        state.set_message(if enabled {
            "Vim enabled"
        } else {
            "Vim disabled"
        });
    });
}

/// Write a transient message to the HUD.
pub fn message(ctx: &Context, text: impl Into<String>) {
    rw_vim::with_state(ctx, |state| state.set_message(text));
}

/// Enter `StageInput`: every key goes back to the running project until `Esc`.
///
/// Takes the state the frame router already owns; see [`enter_stage_input_now`] for callers
/// outside the router.
pub fn enter_stage_input(vim: &mut VimState) {
    vim.mode = Mode::StageInput;
    vim.capturing = false;
    vim.set_message("Stage input - Esc for normal mode");
}

/// [`enter_stage_input`] for callers that do not already hold the shared state.
pub fn enter_stage_input_now(ctx: &Context) {
    rw_vim::with_state(ctx, enter_stage_input);
}

/// `i` on the stage hands the keyboard back to the project.
pub fn toggle_stage_input(vim: &mut VimState) -> bool {
    if vim.mode == Mode::StageInput {
        vim.mode = Mode::Normal;
        vim.set_message("Vim normal mode");
    } else {
        enter_stage_input(vim);
    }
    true
}

/// Pointer-mode state used by the app-level dispatcher.
pub fn pointer_mode(ctx: &Context) -> bool {
    rw_vim::with_state(ctx, |state| state.mode == Mode::Pointer)
}

/// Enter pointer mode with the caret at the center of the active focus node (or the viewport).
pub fn enter_pointer(ctx: &Context, vim: &mut VimState) {
    let pos = vim
        .focus
        .active()
        .map(|node| node.rect.center())
        .or(vim.last_pointer_pos)
        .unwrap_or_else(|| ctx.content_rect().center());
    vim.pointer.enter(pos);
    vim.mode = Mode::Pointer;
    vim.set_message("Pointer - hjkl move, Enter click, Space drag");
}

/// Leave pointer mode.
pub fn exit_pointer(ctx: &Context) {
    rw_vim::with_state(ctx, |state| {
        state.pointer.exit();
        state.mode = Mode::Normal;
    });
}

// ---------------------------------------------------------------------------------------------
// Domain extension point
// ---------------------------------------------------------------------------------------------

/// A domain adapter dispatcher. It receives the frame's [`VimState`] (still removed from egui's
/// temporary data, so it must not call `rw_vim::take_state`) and returns `true` when it consumed
/// the frame's keys.
pub type DomainHandler = fn(&Context, &mut VimState, &mut AppState, &mut dyn Runtime) -> bool;

thread_local! {
    static DOMAIN_HANDLERS: std::cell::RefCell<Vec<DomainHandler>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Register a domain adapter dispatcher. Idempotent per function pointer, so the integrator can
/// install adapters from `RustWarpApp::new` without growing the list every frame.
pub fn register_domain_handler(handler: DomainHandler) {
    DOMAIN_HANDLERS.with(|handlers| {
        let mut handlers = handlers.borrow_mut();
        if !handlers.contains(&handler) {
            handlers.push(handler);
        }
    });
}

fn run_domain_handlers(
    ctx: &Context,
    vim: &mut VimState,
    state: &mut AppState,
    rt: &mut dyn Runtime,
) -> bool {
    let handlers: Vec<DomainHandler> = DOMAIN_HANDLERS.with(|handlers| handlers.borrow().clone());
    for handler in handlers {
        if handler(ctx, vim, state, rt) {
            return true;
        }
    }
    false
}

// ---------------------------------------------------------------------------------------------
// Frame router
// ---------------------------------------------------------------------------------------------

/// Whether the Vim layer currently owns the keyboard. Same rule as [`rw_vim::is_capturing`],
/// but evaluated from the live mode before `begin_frame` runs, so the native host does not lose
/// the first frame of `StageInput` to the previous frame's flag.
pub fn captures_input(ctx: &Context) -> bool {
    rw_vim::with_state(ctx, |state| capture_for(state.enabled, state.mode))
}

fn capture_for(enabled: bool, mode: Mode) -> bool {
    enabled
        && matches!(
            mode,
            Mode::Normal
                | Mode::Visual
                | Mode::VisualLine
                | Mode::VisualBlock
                | Mode::Pointer
                | Mode::Help
        )
}

/// Publish the capture flag as soon as a key changes the mode, instead of waiting for the next
/// `begin_frame`. On the Web build the stage's DOM key listener reads this flag before egui runs.
///
/// The comparison uses its own "published" slot rather than `VimState::capturing`: the core sets
/// `capturing = true` for Insert/Command/Search (it owns only `Esc` there), while the host must
/// keep forwarding text to the focused field.
fn sync_capture_flag(ctx: &Context, vim: &mut VimState, rt: &mut dyn Runtime) {
    let capture = capture_for(vim.enabled, vim.mode);
    vim.capturing = capture;
    let published = ctx.data(|data| data.get_temp::<bool>(Id::unique(PUBLISHED_CAPTURE_ID)));
    if published == Some(capture) {
        return;
    }
    ctx.data_mut(|data| data.insert_temp(Id::unique(PUBLISHED_CAPTURE_ID), capture));
    rt.send(rw_core::Command::Raw {
        method: "setVimCapture".into(),
        args_json: format!("[{capture}]"),
    });
    ctx.request_repaint();
}

/// The single entry point the app shell calls every frame, after drawing and after
/// [`rw_vim::show`]. Returns whether any key was consumed.
///
/// App-level bindings (tabs, stage, monitors, command line, focus movement) win over domain
/// adapters only inside the scopes the app owns. Domain adapters receive everything else.
pub fn dispatch(ctx: &Context, state: &mut AppState, rt: &mut dyn Runtime) -> bool {
    let mut vim = rw_vim::take_state(ctx);
    if vim.enabled {
        // `egui-winit` reports every printable key twice (key + text). Collapse the twin before
        // any parser sees it; otherwise `\` is cancelled by its own `"\\"` payload and `g`
        // resolves as `gg` in the same batch.
        vim.keys = keys::normalize(std::mem::take(&mut vim.keys));
        hud::clear_stale_status(ctx, &mut vim);
        focus::resolve_pending_focus(ctx, &mut vim);
        // A leader cannot survive a modal or a text-entry mode: the next captured key belongs to
        // that surface, not to the pane prefix.
        if state.modals.any_modal_open()
            || (!matches!(vim.mode, Mode::Normal) && !vim.mode.is_visual())
            || ctx.input(|input| input.pointer.primary_clicked())
        {
            set_pane_prefix_pending(ctx, false);
        }
    } else {
        set_pane_prefix_pending(ctx, false);
    }
    let handled = if vim.enabled {
        dispatch_state(ctx, &mut vim, state, rt)
    } else {
        false
    };
    sync_capture_flag(ctx, &mut vim, rt);
    rw_vim::set_state(ctx, vim);
    if handled {
        ctx.request_repaint();
    }
    handled
}

/// Re-publish the capture flag after a domain adapter changed the mode (for example entering
/// Insert or StageInput). `dispatch` already does this for app-level bindings.
pub fn publish_capture(ctx: &Context, rt: &mut dyn Runtime) {
    let mut vim = rw_vim::take_state(ctx);
    sync_capture_flag(ctx, &mut vim, rt);
    rw_vim::set_state(ctx, vim);
}

// ---------------------------------------------------------------------------------------------
// Pane prefix (app-owned)
// ---------------------------------------------------------------------------------------------

const PANE_PREFIX_ID: &str = "rw-app-vim-pane-prefix";

/// Whether a pane leader (`Ctrl+w` or `\`) is waiting for its continuation key.
///
/// This deliberately does not use `VimState::pending`: the block/paint/sound parsers own that
/// field and `BlockVim::sync` rewrites it from their own state after app dispatch, which used to
/// erase the pane prefix before the next key arrived.
pub(crate) fn pane_prefix_pending(ctx: &Context) -> bool {
    ctx.data(|data| {
        data.get_temp::<bool>(Id::unique(PANE_PREFIX_ID))
            .unwrap_or(false)
    })
}

fn set_pane_prefix_pending(ctx: &Context, pending: bool) {
    ctx.data_mut(|data| data.insert_temp(Id::unique(PANE_PREFIX_ID), pending));
}

/// Drive the pane prefix from the captured keys. Returns whether a leader or command consumed a
/// key. Remaining keys (after an unknown continuation, or after a command) fall through to the
/// normal dispatcher.
fn dispatch_pane(ctx: &Context, vim: &mut VimState) -> bool {
    if !matches!(vim.mode, Mode::Normal) && !vim.mode.is_visual() {
        set_pane_prefix_pending(ctx, false);
        return false;
    }

    let mut pending = pane_prefix_pending(ctx);
    let mut handled = false;
    while let Some(key) = vim.keys.first().cloned() {
        if pending {
            if let Some(command) = pane_command_for(&key) {
                vim.keys.remove(0);
                pending = false;
                handled = true;
                vim.clear_pending();
                apply_pane_command(vim, command);
                continue;
            }
            // An unknown continuation cancels the prefix and is left for the surface.
            pending = false;
            break;
        }
        if pane_leader(&key) {
            vim.keys.remove(0);
            pending = true;
            handled = true;
            // A surface operator must not leak across the leader.
            vim.clear_pending();
            continue;
        }
        break;
    }
    set_pane_prefix_pending(ctx, pending);
    handled
}

fn apply_pane_command(vim: &mut VimState, command: rw_vim::PaneCommand) {
    match command {
        rw_vim::PaneCommand::Focus(scope) => {
            // Clears the previous pane's status and focuses the first real item, not the pane
            // rectangle.
            focus::focus_scope_in(vim, scope);
        }
        rw_vim::PaneCommand::Move(direction) => {
            if vim.focus.move_scope(direction) {
                sync_scope_to_active(vim);
            }
        }
        rw_vim::PaneCommand::Cycle => {
            if vim.focus.cycle_scope(1) {
                sync_scope_to_active(vim);
            }
        }
    }
}

/// Use `rw-vim`'s own parser for a key, but in a scratch state so the live `pending` stays owned
/// by the active surface.
fn pane_command_for(key: &rw_vim::VimKey) -> Option<rw_vim::PaneCommand> {
    let mut scratch = VimState {
        pending: "Ctrl+w".into(),
        keys: vec![key.clone()],
        ..Default::default()
    };
    rw_vim::parse_pane_command(&mut scratch)
}

fn pane_leader(key: &rw_vim::VimKey) -> bool {
    let mut scratch = VimState {
        keys: vec![key.clone()],
        ..Default::default()
    };
    let _ = rw_vim::parse_pane_command(&mut scratch);
    scratch.pending == "Ctrl+w"
}

fn dispatch_state(
    ctx: &Context,
    vim: &mut VimState,
    state: &mut AppState,
    rt: &mut dyn Runtime,
) -> bool {
    // Text-entry modes own the keyboard through a real `TextEdit`; nothing to route.
    if matches!(
        vim.mode,
        Mode::Insert | Mode::Command | Mode::Search | Mode::Help
    ) || state.modals.any_modal_open()
    {
        return false;
    }

    // `gt` / `gT` are global tab motions. The block/paint/sound parsers own the `g` prefix, so
    // by the time the next key arrives `vim.pending` is `"g"`; consume the `t` here before the
    // surface adapter sees it.
    if vim.pending == "g"
        && let Some(key) = vim.keys.first()
        && key.lower() == Some('t')
    {
        let delta = if key.is_shift() { -1 } else { 1 };
        vim.keys.remove(0);
        vim.pending.clear();
        focus::cycle_tab(ctx, vim, state, delta);
        return true;
    }

    // `Ctrl+w` / `\` pane navigation is shared by every surface and runs before the surface
    // bindings. The prefix lives in app-owned state: `vim.pending` belongs to the surface
    // parsers and `BlockVim::sync` overwrites it every frame.
    let mut handled = dispatch_pane(ctx, vim);

    // Pointer mode is a modal surface of its own.
    if vim.mode == Mode::Pointer {
        let keys = std::mem::take(&mut vim.keys);
        handled |= pointer::dispatch(ctx, vim, &keys, state);
        vim.keys = keys;
        return handled;
    }

    // Mouse clicks sync the focus ring to the clicked node (hover never moves focus).
    sync_focus_from_pointer(ctx, vim);

    let keys = std::mem::take(&mut vim.keys);
    handled |= dispatch_keys(ctx, vim, state, rt, &keys);
    vim.keys = keys;

    // Universal keyboard-pointer fallback for surfaces without a semantic binding.
    if handled {
        return true;
    }
    run_domain_handlers(ctx, vim, state, rt)
}

fn sync_focus_from_pointer(ctx: &Context, vim: &mut VimState) {
    let Some(pos) = ctx.input(|input| {
        input
            .pointer
            .primary_clicked()
            .then(|| input.pointer.interact_pos())
            .flatten()
    }) else {
        return;
    };
    if let Some(node) = vim.focus.nearest(pos, 6.0) {
        let id = node.id.clone();
        let scope = id.scope();
        vim.focus.focus(id);
        if vim.scope != scope {
            vim.scope = scope;
            vim.status.clear();
            vim.message = None;
            vim.clear_pending();
        }
    }
    vim.last_pointer_pos = Some(pos);
}

fn dispatch_keys(
    ctx: &Context,
    vim: &mut VimState,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    keys: &[rw_vim::VimKey],
) -> bool {
    let mut handled = false;
    for key in keys {
        if key.is_escape() {
            // Only the app-owned chrome scopes pop here. Workspace/paint/sound adapters and the
            // GUI modal/menu adapters own Escape; consuming it here left modals uncloseable.
            if matches!(vim.scope, Scope::Editor | Scope::Tabs | Scope::Stage) {
                if vim.scope != Scope::Editor || !vim.scope_stack.is_empty() {
                    vim.scope = vim.scope_stack.pop().unwrap_or(Scope::Editor);
                    vim.status.clear();
                    vim.message = None;
                    vim.clear_pending();
                    handled = true;
                } else {
                    vim.clear_pending();
                }
            }
            continue;
        }

        // `g` prefix: app-level `gt`, `gT`, `gg`, `gp`, `gs` in chrome scopes.
        if vim.pending == "g" && app_owns_prefix(vim.scope) {
            if let Some(ch) = key.lower() {
                let shift = key.is_shift();
                let consumed = match (ch, shift) {
                    ('t', false) => focus::cycle_tab(ctx, vim, state, 1),
                    ('t', true) => focus::cycle_tab(ctx, vim, state, -1),
                    ('g', _) => focus::activate_tab_index(ctx, vim, state, 0),
                    ('p', _) => {
                        enter_pointer(ctx, vim);
                        true
                    }
                    ('s', _) => {
                        focus::focus_scope_in(vim, Scope::Stage);
                        true
                    }
                    _ => false,
                };
                if consumed {
                    vim.clear_pending();
                    handled = true;
                    continue;
                }
                vim.clear_pending();
            } else {
                vim.clear_pending();
            }
        }

        match key.key {
            Some(egui::Key::Tab) if matches!(vim.scope, Scope::Tabs | Scope::Stage) => {
                // Focus order is the registration order of the whole graph (tabs → stage →
                // backdrop → sprites → monitors). Spatial `hjkl` stays inside one scope.
                let delta = if key.is_shift() { -1 } else { 1 };
                if vim.focus.move_order(delta) {
                    sync_scope_to_active(vim);
                    handled = true;
                }
            }
            Some(egui::Key::Enter) if matches!(vim.scope, Scope::Tabs | Scope::Stage) => {
                handled |= activate_active(ctx, vim, state, rt);
            }
            Some(egui::Key::Space) if matches!(vim.scope, Scope::Tabs | Scope::Stage) => {
                handled |= pointer::press_active(ctx, vim);
            }
            _ => {
                handled |= dispatch_plain_key(ctx, vim, state, rt, key);
            }
        }
        if matches!(
            vim.mode,
            Mode::StageInput | Mode::Command | Mode::Search | Mode::Help
        ) {
            break;
        }
    }
    handled
}

fn dispatch_plain_key(
    ctx: &Context,
    vim: &mut VimState,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    key: &rw_vim::VimKey,
) -> bool {
    let Some(ch) = key.lower() else {
        return false;
    };

    // `:` opens the command line from any scope.
    let colon = ch == ':' || (ch == ';' && key.is_shift());
    if colon && !key.is_control_chord() {
        vim.mode = Mode::Command;
        vim.command = Some(rw_vim::CommandLineState::new(rw_vim::CommandKind::Command));
        vim.clear_pending();
        return true;
    }

    // `1`..`4` select a tab by index in chrome scopes, like `{n}gt`.
    if let Some(digit) = ch.to_digit(10)
        && (1..=4).contains(&digit)
        && app_owns_prefix(vim.scope)
        && vim.pending.is_empty()
        && focus::activate_tab_index(ctx, vim, state, (digit - 1) as usize)
    {
        return true;
    }

    // `i` on the stage hands the keyboard to the running project.
    if ch == 'i' && vim.pending.is_empty() && matches!(vim.scope, Scope::Stage) {
        enter_stage_input(vim);
        return true;
    }

    // `g` starts an app prefix only where the app owns navigation.
    if ch == 'g' && vim.pending.is_empty() && app_owns_prefix(vim.scope) {
        vim.pending.push('g');
        return true;
    }

    // Spatial focus movement in the chrome scopes.
    if let Some(direction) = direction_for(ch)
        && app_owns_navigation(vim.scope)
    {
        if focus::move_spatial_in_scope(vim, direction, vim.scope) {
            sync_scope_to_active(vim);
            return true;
        }
        return false;
    }

    // Stage scope: sprite and monitor manipulation.
    if matches!(
        vim.scope,
        Scope::Stage | Scope::SpriteList | Scope::StageSelector
    ) {
        return stage::dispatch_key(ctx, vim, state, rt, key);
    }

    false
}

fn activate_active(
    ctx: &Context,
    vim: &mut VimState,
    state: &mut AppState,
    rt: &mut dyn Runtime,
) -> bool {
    let Some(node) = vim.focus.active().cloned() else {
        if vim.focus.nodes().is_empty() {
            return false;
        }
        vim.focus.focus_first();
        return true;
    };
    match &node.id {
        rw_vim::FocusId::Item {
            scope: Scope::Tabs,
            key,
        } => focus::activate_tab_key(ctx, vim, state, key),
        rw_vim::FocusId::Item {
            scope: Scope::SpriteList | Scope::StageSelector,
            key,
        } => {
            if state.targets.iter().any(|target| &target.id == key) {
                rt.send(rw_core::Command::SetEditingTarget { id: key.clone() });
                true
            } else {
                false
            }
        }
        rw_vim::FocusId::Item {
            scope: Scope::Stage,
            key,
        } if key.starts_with("monitor:") => stage::activate_monitor(ctx, vim, state, rt, key),
        rw_vim::FocusId::Scope(Scope::Stage) => {
            stage::click_stage(ctx, vim, state);
            true
        }
        _ => pointer::click_at(ctx, vim, node.rect.center()),
    }
}

fn sync_scope_to_active(vim: &mut VimState) {
    if let Some(scope) = vim.focus.active().map(|node| node.id.scope())
        && scope != vim.scope
    {
        // Focus navigation moves through scopes; it must not grow the Esc stack every Tab.
        vim.scope = scope;
        vim.status.clear();
        vim.message = None;
        vim.clear_pending();
    }
}

/// Scopes where the app owns `g`-prefixed navigation and digit tab selection.
fn app_owns_prefix(scope: Scope) -> bool {
    !matches!(
        scope,
        Scope::Workspace | Scope::Flyout | Scope::Paint | Scope::Sound
    )
}

/// Scopes where `hjkl` moves the focus ring instead of editing content.
fn app_owns_navigation(scope: Scope) -> bool {
    // Chrome surfaces own their own focus movement in `rw-gui`; the app only needs Tab order for
    // the tab bar. Stage/workspace/paint/sound dispatch their own hjkl semantics.
    matches!(scope, Scope::Tabs)
}

fn direction_for(ch: char) -> Option<rw_vim::Direction> {
    match ch {
        'h' => Some(rw_vim::Direction::Left),
        'j' => Some(rw_vim::Direction::Down),
        'k' => Some(rw_vim::Direction::Up),
        'l' => Some(rw_vim::Direction::Right),
        _ => None,
    }
}

trait VimKeyExt {
    fn is_control_chord(&self) -> bool;
}

impl VimKeyExt for rw_vim::VimKey {
    fn is_control_chord(&self) -> bool {
        self.modifiers.ctrl || self.modifiers.command || self.modifiers.alt
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_parsing_matches_the_documented_overrides() {
        for value in ["1", "true", "TRUE", "yes", "on", "anything"] {
            assert_eq!(parse_flag(value), Some(true), "{value}");
        }
        for value in ["0", "false", "FALSE", "no", "off"] {
            assert_eq!(parse_flag(value), Some(false), "{value}");
        }
        assert_eq!(parse_flag(""), None);
        assert_eq!(parse_flag("  "), None);
    }

    #[test]
    fn startup_precedence_is_pixel_test_then_url_then_env_then_persisted() {
        let persisted = true;
        assert!(!resolve_enabled(
            persisted,
            BootOptions {
                pixel_test: true,
                ..Default::default()
            }
        ));
        assert!(!resolve_enabled(
            persisted,
            BootOptions {
                player_or_embedded: true,
                url_enabled: Some(true),
                ..Default::default()
            }
        ));
        assert!(!resolve_enabled(
            true,
            BootOptions {
                url_enabled: Some(false),
                env_enabled: Some(true),
                ..Default::default()
            }
        ));
        assert!(resolve_enabled(
            false,
            BootOptions {
                url_enabled: None,
                env_enabled: Some(true),
                ..Default::default()
            }
        ));
        assert!(resolve_enabled(true, BootOptions::default()));
        assert!(!resolve_enabled(false, BootOptions::default()));
    }

    #[test]
    fn settings_json_round_trips_through_the_storage_format() {
        let settings = VimSettings::default().with_enabled(true);
        let json = settings.to_json();
        assert!(json.contains("\"enabled\":true"));
        let parsed = VimSettings::from_json(&json).expect("settings json");
        assert!(parsed.enabled);
        assert_eq!(parsed.scroll_off, settings.scroll_off);
        assert_eq!(parsed.command_history, settings.command_history);
    }

    fn key_event(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn modified_key_event(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn text_event(text: &str) -> egui::Event {
        egui::Event::Text(text.into())
    }

    fn enabled_ctx() -> Context {
        let ctx = Context::default();
        rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
        // Never touch the real settings file from a unit test.
        ctx.data_mut(|data| {
            data.insert_temp(Id::unique(PERSIST_OFF_ID), true);
        });
        ctx
    }

    fn run_frame(ctx: &Context, events: Vec<egui::Event>, state: &mut AppState) {
        let raw = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut rt = rw_bridge::NullRuntime::default();
        ctx.begin_pass(raw);
        begin_frame(ctx);
        dispatch(ctx, state, &mut rt);
        let mut output = ctx.end_pass();
        output.textures_delta.clear();
    }

    #[test]
    fn backslash_leader_with_its_text_twin_focuses_the_menu() {
        let ctx = enabled_ctx();
        let mut state = AppState::default();
        // Real egui input: a printable key arrives as a Key event followed by its Text twin.
        run_frame(
            &ctx,
            vec![
                key_event(egui::Key::Backslash),
                text_event("\\"),
                key_event(egui::Key::M),
            ],
            &mut state,
        );
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.scope), Scope::MenuBar);
        assert!(rw_vim::with_state(&ctx, |vim| vim.pending.is_empty()));
    }

    #[test]
    fn backslash_leader_survives_a_domain_sync_and_two_frames() {
        let ctx = enabled_ctx();
        let mut state = AppState::default();
        run_frame(
            &ctx,
            vec![key_event(egui::Key::Backslash), text_event("\\")],
            &mut state,
        );
        assert!(pane_prefix_pending(&ctx));
        // `BlockVim::sync` owns `vim.pending`; it must not matter to the pane prefix.
        rw_vim::with_state(&ctx, |vim| vim.pending = "m".into());

        run_frame(&ctx, vec![key_event(egui::Key::M)], &mut state);
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.scope), Scope::MenuBar);
        assert!(!pane_prefix_pending(&ctx));
    }

    #[test]
    fn backslash_s_reaches_the_sprite_list() {
        let ctx = enabled_ctx();
        let mut state = AppState::default();
        run_frame(
            &ctx,
            vec![key_event(egui::Key::Backslash), text_event("\\")],
            &mut state,
        );
        run_frame(&ctx, vec![key_event(egui::Key::S)], &mut state);
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.scope), Scope::SpriteList);
    }

    #[test]
    fn an_unknown_pane_continuation_cancels_and_acts_normally() {
        let ctx = enabled_ctx();
        let mut state = AppState::default();
        run_frame(&ctx, vec![key_event(egui::Key::Backslash)], &mut state);
        assert!(pane_prefix_pending(&ctx));
        run_frame(&ctx, vec![key_event(egui::Key::Colon)], &mut state);
        assert!(!pane_prefix_pending(&ctx));
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.mode), Mode::Command);
    }

    #[test]
    fn text_only_and_shifted_backslashes_are_accepted() {
        for events in [
            vec![text_event("\\"), key_event(egui::Key::M)],
            vec![
                modified_key_event(egui::Key::Backslash, egui::Modifiers::SHIFT),
                text_event("\\"),
                key_event(egui::Key::M),
            ],
        ] {
            let ctx = enabled_ctx();
            let mut state = AppState::default();
            run_frame(&ctx, events, &mut state);
            assert_eq!(rw_vim::with_state(&ctx, |vim| vim.scope), Scope::MenuBar);
        }
    }

    #[test]
    fn ctrl_w_still_focuses_panes() {
        let ctx = enabled_ctx();
        let mut state = AppState::default();
        run_frame(
            &ctx,
            vec![
                modified_key_event(egui::Key::W, egui::Modifiers::CTRL),
                key_event(egui::Key::M),
            ],
            &mut state,
        );
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.scope), Scope::MenuBar);
    }

    #[test]
    fn a_shifted_backslash_pipe_is_not_a_leader() {
        let ctx = enabled_ctx();
        let mut state = AppState::default();
        run_frame(
            &ctx,
            vec![
                modified_key_event(egui::Key::Backslash, egui::Modifiers::SHIFT),
                text_event("|"),
                key_event(egui::Key::M),
            ],
            &mut state,
        );
        assert_ne!(rw_vim::with_state(&ctx, |vim| vim.scope), Scope::MenuBar);
    }

    #[test]
    fn a_g_text_twin_does_not_fire_gg_and_gt_moves_into_the_pane() {
        let ctx = enabled_ctx();
        let tabs = vec![
            focus::TabTarget {
                tab: rw_core::EditorTab::Code,
                label: "Code".into(),
                rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(80.0, 40.0)),
            },
            focus::TabTarget {
                tab: rw_core::EditorTab::Costumes,
                label: "Costumes".into(),
                rect: egui::Rect::from_min_size(egui::pos2(80.0, 0.0), egui::vec2(80.0, 40.0)),
            },
        ];
        focus::register_tabs(&ctx, rw_core::EditorTab::Code, &tabs);
        rw_vim::with_state(&ctx, |vim| vim.scope = Scope::Tabs);
        let mut state = AppState {
            tab: rw_core::EditorTab::Code,
            ..Default::default()
        };

        // A bare `g` must stay pending, not resolve as `gg` (which selects the first tab).
        run_frame(
            &ctx,
            vec![key_event(egui::Key::G), text_event("g")],
            &mut state,
        );
        assert_eq!(state.tab, rw_core::EditorTab::Code);
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.pending.clone()), "g");

        run_frame(&ctx, vec![key_event(egui::Key::T)], &mut state);
        assert_eq!(state.tab, rw_core::EditorTab::Costumes);
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.scope), Scope::Paint);
    }

    #[test]
    fn colon_opens_the_command_line_from_normal_mode() {
        let ctx = enabled_ctx();
        let mut state = AppState::default();
        run_frame(&ctx, vec![key_event(egui::Key::Colon)], &mut state);
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.mode), Mode::Command);
        assert!(rw_vim::with_state(&ctx, |vim| vim.command.is_some()));
    }

    #[test]
    fn i_on_the_stage_enters_stage_input_and_esc_leaves_it() {
        let ctx = enabled_ctx();
        rw_vim::with_state(&ctx, |vim| vim.scope = Scope::Stage);
        let mut state = AppState::default();
        run_frame(&ctx, vec![key_event(egui::Key::I)], &mut state);
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.mode), Mode::StageInput);
        assert!(!captures_input(&ctx));

        // The next frame's raw input carries the Escape; the hook consumes it and returns to
        // Normal before egui (and the native host) sees the key.
        let mut raw = egui::RawInput::default();
        raw.events.push(key_event(egui::Key::Escape));
        pointer::handle_stage_input_escape(&ctx, &mut raw);
        assert!(raw.events.is_empty());
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.mode), Mode::Normal);
        assert!(captures_input(&ctx));
    }
}
