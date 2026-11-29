//! Vim-style keyboard control for the addon settings page (`addons.html` and the in-editor
//! settings route).
//!
//! The page is custom painted: every clickable rectangle owns an `egui::Response` but has no
//! intrinsic focus order. While Vim is enabled the draw code registers one [`rw_vim::FocusNode`]
//! per control, and this adapter gives those nodes mouse-parity semantics:
//!
//! | Key | Action |
//! | --- | --- |
//! | `Tab` / `Shift+Tab` | next / previous control in registration order |
//! | `j` `k` `h` `l`, arrows | spatially nearest control (`h`/`l` adjust a focused range) |
//! | `Enter` / `Space` | activate: toggle an addon, press a button, edit a field |
//! | `h` `l`, `-` `+` `=` | decrement / increment the focused integer or select |
//! | `/` | focus the search field (Insert mode) |
//! | printable keys | type-to-search (appends to the search field) |
//! | `Esc` | close the color picker / dialog, clear the search, then close the page |
//! | `gg` / `G` | first / last control |
//! | `Ctrl+d/u/f/b` | scroll half / full page |
//! | `?` / `:` | `:help` / command line (`:set vim`, `:help`, `:q`) |
//!
//! Everything is inert while Vim is off: no nodes are registered, no keys are consumed and no
//! pixels change. Activation maps to an existing mouse action; the adapter never invents an
//! action the pointer cannot perform (the color picker's hex field stands in for dragging the
//! picker's sliders).

use std::collections::HashMap;

use egui::{Context, Id, Key, Modifiers, Rect};
use rw_theme::Theme;
use rw_vim::{
    CommandEvent, Direction, ExCommand, FocusId, FocusKind, FocusNode, Mode, Scope, VimKey,
    VimSettings, VimState,
};

use super::{Dialog, SettingsPage};
use crate::catalog::{SettingKind, manifest};
use crate::platform::Platform;
use crate::settings::SettingsStore;

/// Web `localStorage` key used by `rw-app` for the Vim settings.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(super) const STORAGE_KEY: &str = "rw:vim";

// Focus keys. The value after the prefix is the manifest id, so keys stay stable across
// localization changes.
pub(super) const KEY_SEARCH: &str = "search";
pub(super) const KEY_SEARCH_CLEAR: &str = "search-clear";
pub(super) const KEY_FEEDBACK: &str = "feedback";
pub(super) const KEY_CLOSE: &str = "close";
pub(super) const KEY_RELOAD: &str = "reload";
pub(super) const KEY_VERSION: &str = "version";
pub(super) const KEY_LIST: &str = "list";
const PREFIX_CARD: &str = "card:";
const PREFIX_TOGGLE: &str = "toggle:";
const PREFIX_RESET: &str = "reset:";
const PREFIX_SETTING: &str = "setting:";
const PREFIX_SETTING_RESET: &str = "reset-setting:";
const PREFIX_PRESET: &str = "preset:";
const PREFIX_GROUP: &str = "group:";
const PREFIX_CREDIT: &str = "credit:";
const PREFIX_FOOTER: &str = "footer:";
const PREFIX_DIALOG: &str = "dialog:";

pub(super) fn card_key(addon: &str) -> String {
    format!("{PREFIX_CARD}{addon}")
}

pub(super) fn toggle_key(addon: &str) -> String {
    format!("{PREFIX_TOGGLE}{addon}")
}

pub(super) fn reset_key(addon: &str) -> String {
    format!("{PREFIX_RESET}{addon}")
}

pub(super) fn setting_key(addon: &str, setting: &str) -> String {
    format!("{PREFIX_SETTING}{addon}:{setting}")
}

pub(super) fn setting_reset_key(addon: &str, setting: &str) -> String {
    format!("{PREFIX_SETTING_RESET}{addon}:{setting}")
}

pub(super) fn preset_key(addon: &str, preset: &str) -> String {
    format!("{PREFIX_PRESET}{addon}:{preset}")
}

pub(super) fn group_key(category: &str) -> String {
    format!("{PREFIX_GROUP}{category}")
}

pub(super) fn credit_key(addon: &str, index: usize) -> String {
    format!("{PREFIX_CREDIT}{addon}:{index}")
}

pub(super) const KEY_FOOTER_RESET_ALL: &str = "footer:reset-all";
pub(super) const KEY_FOOTER_EXPORT: &str = "footer:export";
pub(super) const KEY_FOOTER_IMPORT: &str = "footer:import";

const DIALOG_ACCEPT: &str = "dialog:accept";
const DIALOG_CANCEL: &str = "dialog:cancel";
const DIALOG_OK: &str = "dialog:ok";
const DIALOG_JSON: &str = "dialog:json";

/// Per-page Vim state. Lives next to the `SettingsPage` fields it drives and is rebuilt on every
/// open, so nothing leaks between visits.
#[derive(Default)]
pub(super) struct PageVim {
    /// Persisted settings were read once.
    booted: bool,
    /// Last enabled flag written to the platform store.
    saved_enabled: Option<bool>,
    /// Cached `rw_vim::is_enabled` for the frame (registration fast path).
    pub(super) enabled: bool,
    /// The page owns the whole viewport (`addons.html`) and therefore its own `begin_frame`.
    standalone: bool,
    /// A close/back affordance exists (the page is embedded in the editor).
    closable: bool,
    order: usize,
    frame_nodes: Vec<FocusNode>,
    /// Text widgets drawn this frame; `rw_vim` stays in Insert while one of them has egui focus.
    text_ids: Vec<Id>,
    text_rects: Vec<(Id, Rect)>,
    search_id: Option<Id>,
    text_id_for_key: HashMap<String, Id>,
    popup_id_for_key: HashMap<String, Id>,
    link_for_key: HashMap<String, String>,
    /// List viewport and scroll state, recorded while drawing the scroll area.
    viewport: Option<Rect>,
    offset: f32,
    content_height: f32,
    /// One-shot scroll offset applied on the next frame.
    scroll_to: Option<f32>,
    close_requested: bool,
    reload_requested: bool,
    dialog_accept: bool,
    dialog_cancel: bool,
    /// A color control asked for its hex field to be focused once the popup exists.
    pub(super) pending_hex: Option<String>,
}

impl PageVim {
    pub(super) fn begin(&mut self, ctx: &Context, standalone: bool, closable: bool) {
        self.standalone = standalone;
        self.closable = closable;
        self.order = 0;
        self.frame_nodes.clear();
        self.text_ids.clear();
        self.text_rects.clear();
        self.text_id_for_key.clear();
        self.popup_id_for_key.clear();
        self.link_for_key.clear();
        self.search_id = None;

        if standalone {
            if !self.booted {
                self.boot(ctx);
            }
            // Mirror `rw_app::vim::begin_frame`: consume the shortcut while Vim is off too, so it
            // can be used to turn the layer back on, and persist the result.
            let toggle_shortcut = rw_vim::with_state(ctx, |vim| vim.settings.toggle_shortcut);
            let toggle = toggle_shortcut
                && ctx
                    .input_mut(|input| input.consume_key(Modifiers::CTRL | Modifiers::ALT, Key::V));
            if toggle {
                let enabled = rw_vim::is_enabled(ctx);
                rw_vim::set_enabled(ctx, !enabled);
            }
            rw_vim::begin_frame(ctx);
            // The standalone page is the only surface: it is the `Modal` scope. (`rw-app` owns
            // the scope stack in the editor, so the embedded page must not touch it.)
            if rw_vim::scope(ctx) != Scope::Modal {
                rw_vim::set_scope(ctx, Scope::Modal);
            }
            if self.saved_enabled != Some(rw_vim::is_enabled(ctx)) {
                self.persist(ctx);
            }
        }

        self.enabled = rw_vim::is_enabled(ctx);
    }

    /// Read the persisted settings and the page's URL overrides once per page.
    fn boot(&mut self, ctx: &Context) {
        self.booted = true;
        let mut settings = load_settings();
        let pixel_test = url_flag("pixeltest").is_some_and(|enabled| enabled);
        if pixel_test {
            // Pixel gates and the default screenshots must always run with Vim off.
            settings.enabled = false;
        } else if let Some(enabled) = url_flag("vim") {
            settings.enabled = enabled;
        }
        rw_vim::apply_settings(ctx, settings.clone());
        self.saved_enabled = Some(settings.enabled);
    }

    fn persist(&mut self, ctx: &Context) {
        let settings = rw_vim::with_state(ctx, |vim| vim.settings.clone());
        save_settings(&settings);
        self.saved_enabled = Some(settings.enabled);
    }

    /// Register one focusable rectangle. No-op while Vim is off.
    pub(super) fn node(
        &mut self,
        key: &str,
        rect: Rect,
        kind: FocusKind,
        label: impl Into<String>,
        enabled: bool,
    ) {
        if !self.enabled {
            return;
        }
        let order = self.order;
        self.order += 1;
        let node = FocusNode::new(FocusId::item(Scope::Modal, key), rect, kind, label, order);
        self.frame_nodes
            .push(if enabled { node } else { node.disabled() });
    }

    /// Register a text field and remember the egui id that receives focus in Insert mode.
    pub(super) fn text(
        &mut self,
        key: &str,
        edit: Id,
        rect: Rect,
        kind: FocusKind,
        label: impl Into<String>,
        enabled: bool,
    ) {
        if !self.enabled {
            return;
        }
        self.text_id_for_key.insert(key.to_owned(), edit);
        self.text_ids.push(edit);
        self.text_rects.push((edit, rect));
        self.node(key, rect, kind, label, enabled);
    }

    pub(super) fn popup(&mut self, key: &str, id: Id) {
        if self.enabled {
            self.popup_id_for_key.insert(key.to_owned(), id);
        }
    }

    pub(super) fn link(&mut self, key: &str, url: &str) {
        if self.enabled {
            self.link_for_key.insert(key.to_owned(), url.to_owned());
        }
    }

    pub(super) fn remember_search(&mut self, id: Id) {
        if self.enabled {
            self.search_id = Some(id);
        }
    }

    /// Push the collected nodes into the shared focus graph once per frame (one data access
    /// instead of one per control).
    pub(super) fn flush(&mut self, ctx: &Context) {
        if !self.enabled || self.frame_nodes.is_empty() {
            return;
        }
        let nodes = std::mem::take(&mut self.frame_nodes);
        rw_vim::with_focus(ctx, |focus| {
            for node in nodes {
                focus.register(node);
            }
        });
    }

    /// Keep `rw_vim` in Insert while a page text field owns egui focus. This runs after the draw
    /// pass so the next frame's `begin_frame` (ours on `addons.html`, `rw_app`'s in the editor)
    /// knows not to capture printable keys.
    pub(super) fn end(&mut self, ctx: &Context) {
        if !self.enabled {
            return;
        }
        let focused = ctx.memory(|memory| memory.focused());
        let page_text = focused.is_some_and(|id| self.text_ids.contains(&id));
        // egui's own Tab/arrow focus handling runs before we can capture the keys, so a Tab can
        // land on a text field even though the ring (not egui) owns the focus. Only a real
        // pointer press turns a page text field into Insert mode; otherwise let the ring keep
        // the keyboard.
        let clicked = ctx.input(|input| input.pointer.any_pressed());
        let (mode, active) = rw_vim::with_state(ctx, |vim| {
            if page_text && vim.mode == Mode::Normal {
                if clicked {
                    vim.mode = Mode::Insert;
                    vim.insert_focus = focused;
                } else if let Some(id) = focused {
                    ctx.memory_mut(|memory| memory.surrender_focus(id));
                }
            } else if !page_text && vim.mode == Mode::Insert {
                // The field lost focus (click elsewhere, or `Esc` already surrendered it).
                vim.mode = Mode::Normal;
                vim.insert_focus = None;
            }
            (vim.mode, vim.focus.active().cloned())
        });
        if mode == Mode::Insert {
            return;
        }
        if let Some(node) = active {
            self.reveal(node.rect, &node.id);
        }
    }

    fn reveal(&mut self, rect: Rect, id: &FocusId) {
        if self.scroll_to.is_some() {
            return;
        }
        let Some(viewport) = self.viewport else {
            return;
        };
        if matches!(id, FocusId::Item { key, .. } if key == KEY_LIST) {
            return;
        }
        // Header controls sit outside the list; only reveal nodes that belong to the content.
        if rect.bottom() <= viewport.top() || rect.top() >= viewport.bottom() {
            return;
        }
        let margin = 8.0;
        if rect.top() < viewport.top() + margin {
            self.scroll_to = Some((self.offset - (viewport.top() + margin - rect.top())).max(0.0));
        } else if rect.bottom() > viewport.bottom() - margin {
            self.scroll_to = Some(
                (self.offset + rect.bottom() - (viewport.bottom() - margin)).min(self.max_offset()),
            );
        }
    }

    fn max_offset(&self) -> f32 {
        self.viewport.map_or(0.0, |viewport| {
            (self.content_height - viewport.height()).max(0.0)
        })
    }

    pub(super) fn remember_scroll(&mut self, offset: f32, viewport: Rect, content_height: f32) {
        self.offset = offset;
        self.viewport = Some(viewport);
        self.content_height = content_height;
    }

    pub(super) fn take_scroll_request(&mut self) -> Option<f32> {
        let offset = self.scroll_to.take();
        // Never move the list for a request queued while Vim was still on.
        if self.enabled { offset } else { None }
    }

    pub(super) fn scroll_by(&mut self, pages: f32) {
        let Some(viewport) = self.viewport else {
            return;
        };
        let target = self.offset + viewport.height() * pages;
        self.scroll_to = Some(target.clamp(0.0, self.max_offset()));
    }

    pub(super) fn scroll_to_edge(&mut self, bottom: bool) {
        self.scroll_to = Some(if bottom { self.max_offset() } else { 0.0 });
    }

    pub(super) fn take_requests(&mut self) -> (bool, bool) {
        (
            std::mem::take(&mut self.reload_requested),
            std::mem::take(&mut self.close_requested),
        )
    }

    pub(super) fn take_dialog_accept(&mut self) -> bool {
        std::mem::take(&mut self.dialog_accept)
    }

    pub(super) fn take_dialog_cancel(&mut self) -> bool {
        std::mem::take(&mut self.dialog_cancel)
    }
}

// ---------------------------------------------------------------------------------------------
// Page adapter
// ---------------------------------------------------------------------------------------------

impl SettingsPage {
    /// Handle the keys captured by `rw_vim::begin_frame` for this page.
    ///
    /// Runs after the draw pass so the focus graph and all control ids are current. Returns
    /// whether a key was consumed (the page owns the keyboard while visible).
    pub(super) fn vim_dispatch(
        &mut self,
        ui: &egui::Ui,
        theme: &Theme,
        store: &mut SettingsStore,
        platform: &Platform,
    ) {
        if !self.vim.enabled {
            return;
        }
        let ctx = ui.ctx().clone();
        let mut vim = rw_vim::take_state(&ctx);
        if vim.mode.is_visual() {
            // Visual mode belongs to the editor surfaces. The settings page owns the screen, so
            // `Esc` leaves Visual instead of leaking motions into the editor behind it.
            let escape = vim.keys.iter().any(VimKey::is_escape);
            vim.keys.clear();
            if escape {
                vim.mode = Mode::Normal;
                vim.clear_pending();
                ctx.request_repaint();
            }
            rw_vim::set_state(&ctx, vim);
            return;
        }
        if vim.mode != Mode::Normal {
            rw_vim::set_state(&ctx, vim);
            return;
        }
        self.sync_click(&ctx, &mut vim);
        if vim.keys.is_empty() {
            rw_vim::set_state(&ctx, vim);
            return;
        }
        let keys = std::mem::take(&mut vim.keys);
        let handled = self.dispatch_keys(&ctx, &mut vim, theme, store, platform, &keys);
        vim.keys.clear();
        rw_vim::set_state(&ctx, vim);
        if handled {
            ctx.request_repaint();
        }
    }

    /// Draw the HUD, focus ring, command line and `:help` overlay, then run `:` commands. Only the
    /// standalone page owns these: in the editor `rw-app` draws them after the page.
    pub(crate) fn vim_show(&mut self, ctx: &Context, theme: &Theme) {
        if !self.vim.enabled {
            return;
        }
        let events = rw_vim::show(ctx, theme);
        for event in events {
            if let CommandEvent::Submit(command) = event {
                self.run_command(ctx, &command);
            }
        }
    }

    /// Close/reload requests produced by `:` commands after the page outcome was built.
    pub(crate) fn vim_take_requests(&mut self) -> (bool, bool) {
        self.vim.take_requests()
    }

    fn run_command(&mut self, ctx: &Context, text: &str) {
        let Some(command) = ExCommand::parse(text) else {
            return;
        };
        match command.name.as_str() {
            "set" => {
                let mut applied = false;
                rw_vim::with_state(ctx, |vim| {
                    // Apply to a copy so a bad option in the middle of the line leaves the
                    // settings untouched.
                    let mut settings = vim.settings.clone();
                    for option in command.args.split_whitespace() {
                        if let Err(message) = settings.apply_option(option) {
                            vim.set_message(message);
                            return;
                        }
                    }
                    vim.settings = settings;
                    vim.enabled = vim.settings.enabled;
                    if !vim.enabled {
                        vim.mode = Mode::Normal;
                        vim.command = None;
                        vim.help = false;
                        vim.pointer.visible = false;
                    }
                    vim.set_message(format!(":set {}", command.args));
                    applied = true;
                });
                if applied && self.vim.standalone {
                    self.vim.persist(ctx);
                }
            }
            "help" | "h" => rw_vim::open_help(ctx),
            "q" | "quit" | "close" => {
                if self.vim.closable {
                    self.vim.close_requested = true;
                } else {
                    rw_vim::with_state(ctx, |vim| {
                        vim.set_message("Close the browser tab to leave this page")
                    });
                }
            }
            other => rw_vim::with_state(ctx, |vim| {
                vim.set_message(format!("unknown command: {other}"))
            }),
        }
    }

    fn sync_click(&self, ctx: &Context, vim: &mut VimState) {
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
            vim.focus.focus(id);
        }
    }

    fn dispatch_keys(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        theme: &Theme,
        store: &mut SettingsStore,
        platform: &Platform,
        keys: &[VimKey],
    ) -> bool {
        // `begin_frame` records both the key and its text payload for letters. Keep the key
        // events only; the text path is only needed for IME input.
        let has_keys = keys.iter().any(|key| key.key.is_some());
        let restrict = self.dialog_ids(vim);
        // A modal owns the keyboard: no type-to-search or page jumps behind it (a mouse click
        // cannot reach those either).
        let dialog_open = restrict.is_some();
        let mut handled = false;
        let mut typed = String::new();

        for key in keys {
            if key.key.is_none() {
                if !has_keys && !key.text.is_empty() {
                    typed.push_str(&key.text);
                    handled = true;
                }
                continue;
            }
            if key.is_escape() {
                handled |= self.escape(vim, platform);
                continue;
            }
            if key.is(Key::Tab) {
                let delta = if key.is_shift() { -1 } else { 1 };
                let moved = match &restrict {
                    Some(ids) => move_restricted(vim, ids, delta),
                    None => vim.focus.move_order(delta),
                };
                if moved {
                    self.reveal_focus(vim);
                }
                handled |= moved;
                continue;
            }
            if key.is_enter() || key.is(Key::Space) {
                handled |= self.activate_focused(ctx, vim, theme, store, platform);
                continue;
            }
            if key.is(Key::Backspace) && !dialog_open && !self.search.is_empty() {
                self.search.pop();
                platform.clear_search();
                handled = true;
                continue;
            }
            if key.is_ctrl() || (key.is_command() && !key.is_shift()) {
                // Application shortcuts were left in the event queue; anything else with a
                // control chord that reached us is scrolling or unbound.
                match key.key {
                    _ if dialog_open => {}
                    Some(Key::D) => {
                        self.vim.scroll_by(0.5);
                        handled = true;
                    }
                    Some(Key::U) => {
                        self.vim.scroll_by(-0.5);
                        handled = true;
                    }
                    Some(Key::F) => {
                        self.vim.scroll_by(1.0);
                        handled = true;
                    }
                    Some(Key::B) => {
                        self.vim.scroll_by(-1.0);
                        handled = true;
                    }
                    _ => {}
                }
                continue;
            }

            // A pending `g` from the previous frame: `gg` is first, anything else falls through.
            if vim.pending == "g" {
                vim.pending.clear();
                vim.set_which_key(Vec::new());
                if key.lower() == Some('g') {
                    self.focus_edge(vim, false);
                    handled = true;
                    continue;
                }
            }

            match key.key {
                Some(Key::ArrowLeft) => {
                    handled |= self.move_focus(ctx, vim, Direction::Left, &restrict);
                    continue;
                }
                Some(Key::ArrowRight) => {
                    handled |= self.move_focus(ctx, vim, Direction::Right, &restrict);
                    continue;
                }
                Some(Key::ArrowUp) => {
                    handled |= self.move_focus(ctx, vim, Direction::Up, &restrict);
                    continue;
                }
                Some(Key::ArrowDown) => {
                    handled |= self.move_focus(ctx, vim, Direction::Down, &restrict);
                    continue;
                }
                _ => {}
            }

            let Some(ch) = key.char() else {
                continue;
            };
            match ch {
                // `key.char()` lowercases letters, so `G` arrives as `'g'` with Shift.
                'g' if dialog_open => {}
                'g' if key.is_shift() => {
                    self.focus_edge(vim, true);
                    handled = true;
                }
                'g' => {
                    vim.pending.push('g');
                    if vim.settings.which_key {
                        vim.set_which_key(["g  first control".to_owned()]);
                    }
                    handled = true;
                }
                'h' | 'l' if vim.focus.active().is_some_and(|node| node.kind.is_range()) => {
                    let delta = if ch == 'h' { -1 } else { 1 };
                    handled |= self.adjust(vim, store, delta);
                }
                'h' => handled |= self.move_focus(ctx, vim, Direction::Left, &restrict),
                'j' => handled |= self.move_focus(ctx, vim, Direction::Down, &restrict),
                'k' => handled |= self.move_focus(ctx, vim, Direction::Up, &restrict),
                'l' => handled |= self.move_focus(ctx, vim, Direction::Right, &restrict),
                '-' | '+' | '=' if range_focused(vim) => {
                    let delta = if ch == '-' { -1 } else { 1 };
                    handled |= self.adjust(vim, store, delta);
                }
                '-' | '+' | '=' => {
                    if !dialog_open && !key.is_ctrl() && !key.is_command() {
                        typed.push(ch);
                        handled = true;
                    }
                }
                '/' => {
                    if !dialog_open {
                        self.focus_search(ctx, vim);
                    }
                    handled = true;
                }
                '?' => {
                    rw_vim::open_help(ctx);
                    handled = true;
                }
                ':' => {
                    rw_vim::open_command(ctx);
                    handled = true;
                }
                _ => {
                    if !dialog_open && !key.is_ctrl() && !key.is_command() && !key.modifiers.alt {
                        typed.push(ch);
                        handled = true;
                    }
                }
            }
        }

        if !typed.is_empty() {
            self.type_to_search(ctx, vim, platform, &typed);
        }
        if vim.pending != "g" && !vim.which_key_rows.is_empty() {
            vim.set_which_key(Vec::new());
        }
        handled
    }

    fn escape(&mut self, vim: &mut VimState, platform: &Platform) -> bool {
        vim.clear_pending();
        vim.set_which_key(Vec::new());
        if self.open_color_popup.take().is_some() {
            self.vim.pending_hex = None;
            vim.set_message("Color picker closed");
            return true;
        }
        if self.dialog.is_some() || self.error.is_some() {
            self.vim.dialog_cancel = true;
            return true;
        }
        if !self.search.is_empty() {
            self.search.clear();
            platform.clear_search();
            vim.set_message("Search cleared");
            return true;
        }
        if self.vim.closable {
            self.vim.close_requested = true;
            return true;
        }
        vim.clear_pending();
        true
    }

    fn move_focus(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        direction: Direction,
        restrict: &Option<Vec<FocusId>>,
    ) -> bool {
        let moved = match restrict {
            Some(ids) => move_spatial_restricted(vim, ids, direction),
            None => vim.focus.move_spatial(direction),
        };
        if moved {
            self.reveal_focus(vim);
            ctx.request_repaint();
        }
        moved
    }

    /// Queue the auto-reveal for the new active node. Dispatch runs after the draw, so the node
    /// rects are current and the offset applies to the next frame's scroll area.
    fn reveal_focus(&mut self, vim: &VimState) {
        if let Some(node) = vim.focus.active() {
            let rect = node.rect;
            let id = node.id.clone();
            self.vim.reveal(rect, &id);
        }
    }

    fn focus_edge(&mut self, vim: &mut VimState, bottom: bool) {
        let ids = self.page_ids(vim);
        let Some(id) = (if bottom { ids.last() } else { ids.first() }).cloned() else {
            return;
        };
        vim.focus.focus(id);
        self.vim.scroll_to_edge(bottom);
    }

    fn page_ids(&self, vim: &VimState) -> Vec<FocusId> {
        vim.focus
            .nodes()
            .iter()
            .filter(|node| node.enabled && node.id.scope() == Scope::Modal)
            .map(|node| node.id.clone())
            .collect()
    }

    /// While a dialog or error is open, only its own controls are navigable.
    fn dialog_ids(&self, vim: &VimState) -> Option<Vec<FocusId>> {
        if self.dialog.is_none() && self.error.is_none() {
            return None;
        }
        let ids: Vec<FocusId> = vim
            .focus
            .nodes()
            .iter()
            .filter(|node| node.enabled)
            .filter(|node| {
                matches!(&node.id, FocusId::Item { key, .. } if key.starts_with(PREFIX_DIALOG))
            })
            .map(|node| node.id.clone())
            .collect();
        (!ids.is_empty()).then_some(ids)
    }

    fn focus_search(&mut self, ctx: &Context, vim: &mut VimState) {
        let Some(id) = self.vim.search_id else {
            return;
        };
        ctx.memory_mut(|memory| memory.request_focus(id));
        vim.focus.focus(FocusId::item(Scope::Modal, KEY_SEARCH));
        vim.enter_insert(Some(id));
        vim.status = "search".to_owned();
        self.autofocus_ring = false;
        let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
        let end = self.search.chars().count();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(end),
            )));
        egui::TextEdit::store_state(ctx, id, state);
    }

    fn type_to_search(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        platform: &Platform,
        typed: &str,
    ) {
        if typed.trim().is_empty() {
            return;
        }
        self.search.push_str(typed);
        platform.clear_search();
        vim.set_message(format!("search: {}", self.search));
        self.focus_search(ctx, vim);
    }

    fn activate_focused(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        theme: &Theme,
        store: &mut SettingsStore,
        platform: &Platform,
    ) -> bool {
        let dialog_open = self.dialog.is_some() || self.error.is_some();
        let Some(node) = vim.focus.active().cloned() else {
            self.focus_edge(vim, false);
            return true;
        };
        let FocusId::Item { key, .. } = node.id.clone() else {
            return false;
        };
        if dialog_open && !key.starts_with(PREFIX_DIALOG) {
            if let Some(ids) = self.dialog_ids(vim)
                && let Some(first) = ids.first().cloned()
            {
                vim.focus.focus(first);
            }
            return true;
        }
        self.activate_key(ctx, vim, &key, theme, store, platform)
    }

    #[allow(clippy::too_many_arguments)]
    fn activate_key(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        key: &str,
        theme: &Theme,
        store: &mut SettingsStore,
        platform: &Platform,
    ) -> bool {
        vim.status = label_for(vim, key);
        match key {
            KEY_SEARCH | KEY_SEARCH_CLEAR => {
                if key == KEY_SEARCH_CLEAR && !self.search.is_empty() {
                    self.search.clear();
                    platform.clear_search();
                }
                self.focus_search(ctx, vim);
                true
            }
            KEY_FEEDBACK => {
                ctx.open_url(egui::OpenUrl::new_tab(
                    "https://github.com/rbstxt/rustwarp/issues",
                ));
                true
            }
            KEY_CLOSE => {
                self.vim.close_requested = true;
                true
            }
            KEY_RELOAD => {
                self.vim.reload_requested = true;
                true
            }
            KEY_VERSION => {
                self.debug = !self.debug;
                true
            }
            KEY_LIST => {
                self.vim.scroll_by(1.0);
                true
            }
            DIALOG_OK => {
                self.vim.dialog_cancel = true;
                true
            }
            DIALOG_ACCEPT => {
                self.vim.dialog_accept = true;
                true
            }
            DIALOG_CANCEL => {
                self.vim.dialog_cancel = true;
                true
            }
            DIALOG_JSON => self.start_edit(ctx, vim, key),
            _ => {
                if let Some(category) = key.strip_prefix(PREFIX_GROUP) {
                    return self.activate_group(category);
                }
                if let Some(addon_id) = key.strip_prefix(PREFIX_TOGGLE) {
                    return self.activate_toggle(vim, store, addon_id);
                }
                if let Some(addon_id) = key.strip_prefix(PREFIX_CARD) {
                    return self.activate_toggle(vim, store, addon_id);
                }
                if let Some(addon_id) = key.strip_prefix(PREFIX_RESET) {
                    let result = store.reset_addon(addon_id, false);
                    self.drafts.clear();
                    self.report(vim, result, "Addon reset");
                    return true;
                }
                if let Some(addon_id) = key.strip_prefix(PREFIX_PRESET) {
                    let Some((addon_id, preset)) = addon_id.split_once(':') else {
                        return false;
                    };
                    let result = store.apply_preset(addon_id, preset);
                    self.drafts.clear();
                    self.report(vim, result, "Preset applied");
                    return true;
                }
                if let Some(rest) = key.strip_prefix(PREFIX_SETTING_RESET) {
                    let Some((addon_id, setting_id)) = rest.split_once(':') else {
                        return false;
                    };
                    let result = store.set_setting(addon_id, setting_id, serde_json::Value::Null);
                    if let Some(id) = self.vim.text_id_for_key.get(key) {
                        self.drafts.remove(id);
                    }
                    self.report(vim, result, "Setting reset");
                    return true;
                }
                if let Some(rest) = key.strip_prefix(PREFIX_SETTING) {
                    let Some((addon_id, setting_id)) = rest.split_once(':') else {
                        return false;
                    };
                    return self.activate_setting(ctx, vim, store, key, addon_id, setting_id);
                }
                if key.starts_with(PREFIX_CREDIT) {
                    if let Some(url) = self.vim.link_for_key.get(key).cloned() {
                        ctx.open_url(egui::OpenUrl::new_tab(url));
                    }
                    return true;
                }
                if let Some(action) = key.strip_prefix(PREFIX_FOOTER) {
                    return self.activate_footer(theme, store, platform, action);
                }
                false
            }
        }
    }

    fn activate_group(&mut self, category: &str) -> bool {
        let open = if category == "danger" {
            self.open_danger
        } else {
            !self.closed_groups.contains(category)
        };
        if category == "danger" {
            self.open_danger = !open;
        } else if open {
            // `closed_groups` holds `&'static str`; map the three known categories.
            let Some(name) = ["new", "others"].into_iter().find(|name| *name == category) else {
                return false;
            };
            self.closed_groups.insert(name);
        } else {
            let Some(name) = ["new", "others"].into_iter().find(|name| *name == category) else {
                return false;
            };
            self.closed_groups.remove(name);
        }
        true
    }

    fn activate_toggle(
        &mut self,
        vim: &mut VimState,
        store: &mut SettingsStore,
        addon_id: &str,
    ) -> bool {
        let Some(addon) = manifest(addon_id) else {
            return false;
        };
        let enabled = store.enabled(addon_id);
        if !enabled && addon.tags.iter().any(|tag| tag == "danger") {
            self.dialog = Some(Dialog::Danger(addon_id.to_owned()));
            return true;
        }
        let result = store.set_enabled(addon_id, Some(!enabled));
        self.report(
            vim,
            result,
            if enabled {
                "Addon disabled"
            } else {
                "Addon enabled"
            },
        );
        true
    }

    fn activate_setting(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        store: &mut SettingsStore,
        key: &str,
        addon_id: &str,
        setting_id: &str,
    ) -> bool {
        let Some(addon) = manifest(addon_id) else {
            return false;
        };
        let Some(setting) = addon.setting(setting_id) else {
            return false;
        };
        match setting.kind {
            SettingKind::Boolean | SettingKind::Select => self.adjust(vim, store, 1),
            SettingKind::Color => {
                if let Some(popup) = self.vim.popup_id_for_key.get(key).copied() {
                    self.open_color_popup = Some(popup);
                    self.vim.pending_hex = Some(key.to_owned());
                    vim.set_message("Color picker - edit Hex, Esc closes");
                    true
                } else {
                    false
                }
            }
            SettingKind::Integer
            | SettingKind::PositiveInteger
            | SettingKind::Untranslated
            | SettingKind::String
            | SettingKind::Key => self.start_edit(ctx, vim, key),
        }
    }

    fn start_edit(&mut self, ctx: &Context, vim: &mut VimState, key: &str) -> bool {
        let Some(id) = self.vim.text_id_for_key.get(key).copied() else {
            vim.set_message("This control cannot be edited");
            return true;
        };
        ctx.memory_mut(|memory| memory.request_focus(id));
        vim.enter_insert(Some(id));
        true
    }

    fn activate_footer(
        &mut self,
        theme: &Theme,
        store: &mut SettingsStore,
        platform: &Platform,
        action: &str,
    ) -> bool {
        match action {
            "reset-all" => self.dialog = Some(Dialog::ResetAll),
            "export" => {
                let data = store.export(theme.mode != rw_theme::Mode::Dark).to_string();
                if !platform.export_file(&data) {
                    self.json = data;
                    self.dialog = Some(Dialog::Export);
                }
            }
            "import" => {
                if !platform.import_file() {
                    self.json.clear();
                    self.dialog = Some(Dialog::Import);
                }
            }
            _ => return false,
        }
        true
    }

    fn report(
        &self,
        vim: &mut VimState,
        result: Result<(), crate::settings::SettingsError>,
        success: &str,
    ) {
        match result {
            Ok(()) => vim.set_message(success),
            Err(error) => vim.set_message(error.to_string()),
        }
    }

    /// Apply an `h`/`l`/`-`/`+` step to the focused setting. Only controls with a discrete range
    /// (boolean, integer, select) respond; text, key and color controls use `Enter`.
    fn adjust(&mut self, vim: &mut VimState, store: &mut SettingsStore, delta: i64) -> bool {
        let Some(key) = active_key(vim) else {
            return false;
        };
        let Some(rest) = key.strip_prefix(PREFIX_SETTING) else {
            return false;
        };
        let Some((addon_id, setting_id)) = rest.split_once(':') else {
            return false;
        };
        let Some(setting) = manifest(addon_id).and_then(|addon| addon.setting(setting_id)) else {
            return false;
        };
        let current = store
            .setting(addon_id, setting_id)
            .cloned()
            .unwrap_or_else(|| setting.default.clone());
        let next = match setting.kind {
            SettingKind::Boolean => serde_json::Value::Bool(!current.as_bool().unwrap_or(false)),
            SettingKind::Integer | SettingKind::PositiveInteger => {
                let min = if setting.kind == SettingKind::PositiveInteger {
                    0.0
                } else {
                    setting.min.unwrap_or(f64::MIN)
                };
                let max = setting.max.unwrap_or(f64::MAX);
                let value = current
                    .as_f64()
                    .unwrap_or_else(|| setting.default.as_f64().unwrap_or(0.0));
                let next = (value + delta as f64).clamp(min, max);
                serde_json::json!((next + 0.5).floor() as i64)
            }
            SettingKind::Select => {
                let count = setting.potential_values.len();
                if count == 0 {
                    return false;
                }
                let index = setting
                    .potential_values
                    .iter()
                    .position(|choice| choice.id == current)
                    .unwrap_or(0) as i64;
                let next = (index + delta).rem_euclid(count as i64) as usize;
                setting.potential_values[next].id.clone()
            }
            _ => {
                vim.set_message("Press Enter to edit this value");
                return false;
            }
        };
        let result = store.set_setting(addon_id, setting_id, next);
        if let Some(id) = self.vim.text_id_for_key.get(key) {
            self.drafts.remove(id);
        }
        self.report(vim, result, "Value changed");
        true
    }
}

fn range_focused(vim: &VimState) -> bool {
    vim.focus.active().is_some_and(|node| node.kind.is_range())
}

fn active_key(vim: &VimState) -> Option<&str> {
    match vim.focus.active_id()? {
        FocusId::Item { key, .. } => Some(key.as_str()),
        FocusId::Scope(_) => None,
    }
}

fn label_for(vim: &VimState, key: &str) -> String {
    vim.focus
        .nodes()
        .iter()
        .find(|node| matches!(&node.id, FocusId::Item { key: node_key, .. } if node_key == key))
        .map(|node| node.label.clone())
        .unwrap_or_default()
}

fn move_restricted(vim: &mut VimState, ids: &[FocusId], delta: isize) -> bool {
    if ids.is_empty() {
        return false;
    }
    let current = vim
        .focus
        .active_id()
        .and_then(|id| ids.iter().position(|candidate| candidate == id));
    let next = match current {
        Some(index) => (index as isize + delta).rem_euclid(ids.len() as isize) as usize,
        None if delta < 0 => ids.len() - 1,
        None => 0,
    };
    vim.focus.focus(ids[next].clone());
    true
}

fn move_spatial_restricted(vim: &mut VimState, ids: &[FocusId], direction: Direction) -> bool {
    if ids.is_empty() {
        return false;
    }
    let Some(current) = vim.focus.active().cloned() else {
        return move_restricted(vim, ids, 1);
    };
    let origin = current.rect.center();
    let mut best: Option<(f32, FocusId)> = None;
    for node in vim.focus.nodes() {
        if !node.enabled || !ids.contains(&node.id) || node.id == current.id {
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
    match best {
        Some((_, id)) => {
            vim.focus.focus(id);
            true
        }
        None => false,
    }
}

// ---------------------------------------------------------------------------------------------
// Platform settings
// ---------------------------------------------------------------------------------------------

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn parse_flag(value: &str) -> Option<bool> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    Some(!matches!(
        value.to_ascii_lowercase().as_str(),
        "0" | "false" | "no" | "off"
    ))
}

#[cfg(target_arch = "wasm32")]
fn url_flag(name: &str) -> Option<bool> {
    let window = web_sys::window()?;
    let search = window.location().search().ok()?;
    let params = web_sys::UrlSearchParams::new_with_str(&search).ok()?;
    params.get(name).as_deref().and_then(parse_flag)
}

#[cfg(not(target_arch = "wasm32"))]
fn url_flag(_name: &str) -> Option<bool> {
    None
}

fn load_settings() -> VimSettings {
    #[cfg(target_arch = "wasm32")]
    if let Some(storage) =
        web_sys::window().and_then(|window| window.local_storage().ok().flatten())
        && let Ok(Some(raw)) = storage.get_item(STORAGE_KEY)
        && let Some(settings) = VimSettings::from_json(&raw)
    {
        return settings;
    }
    VimSettings::default()
}

fn save_settings(settings: &VimSettings) {
    #[cfg(target_arch = "wasm32")]
    if let Some(storage) =
        web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    {
        let _ = storage.set_item(STORAGE_KEY, &settings.to_json());
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = settings;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    use egui::{Event, Key, Modifiers, Pos2, RawInput, Rect, vec2};
    use serde_json::json;

    use crate::settings_ui::{PageOutcome, PageState};

    /// Drives complete `SettingsPage::show` frames against the shared Vim state, the way
    /// `Addons::show_settings` does on `addons.html` (`closable = false`).
    struct Harness {
        ctx: Context,
        page: SettingsPage,
        store: SettingsStore,
        platform: Platform,
        dirty: BTreeSet<String>,
        theme: Theme,
        closable: bool,
    }

    impl Harness {
        fn new(vim: bool) -> Self {
            let ctx = Context::default();
            if vim {
                rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
            }
            let mut page = SettingsPage::default();
            // Pretend the persisted settings were already read (native tests must not touch the
            // real settings file).
            page.vim.booted = true;
            page.vim.saved_enabled = Some(vim);
            Self {
                ctx,
                page,
                store: SettingsStore::default(),
                platform: Platform::new(),
                dirty: BTreeSet::new(),
                theme: Theme::default(),
                closable: false,
            }
        }

        fn closable(vim: bool) -> Self {
            let mut harness = Self::new(vim);
            harness.closable = true;
            harness
        }

        fn frame(&mut self, events: Vec<Event>) -> PageOutcome {
            let Self {
                ctx,
                page,
                store,
                platform,
                dirty,
                theme,
                closable,
            } = self;
            let mut outcome = None;
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    // The embedded page relies on `rw-app`'s frame router; the standalone page
                    // runs `begin_frame` itself inside `show`.
                    if *closable {
                        rw_vim::begin_frame(ui.ctx());
                    }
                    outcome = Some(page.show(
                        ui,
                        PageState {
                            store,
                            dirty,
                            reload_required: false,
                            closable: *closable,
                            platform,
                        },
                        theme,
                        "en",
                    ));
                },
            );
            output.textures_delta.clear();
            outcome.expect("the page draws at least one pass")
        }

        fn focus(&self, key: &str) {
            rw_vim::with_focus(&self.ctx, |focus| {
                focus.focus(FocusId::item(Scope::Modal, key));
            });
        }

        fn active(&self) -> Option<String> {
            rw_vim::focus_snapshot(&self.ctx)
                .active_id()
                .map(|id| match id {
                    FocusId::Item { key, .. } => key.clone(),
                    FocusId::Scope(scope) => format!("scope:{scope:?}"),
                })
        }

        fn mode(&self) -> Mode {
            rw_vim::mode(&self.ctx)
        }
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn key_event(code: Key) -> Event {
        key(code)
    }

    fn ctrl_key(code: Key) -> Event {
        Event::Key {
            key: code,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        }
    }

    fn shift_key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::SHIFT,
        }
    }

    #[test]
    fn tab_walks_the_page_in_registration_order_and_wraps() {
        let mut harness = Harness::new(true);
        harness.frame(Vec::new());

        harness.frame(vec![key(Key::Tab)]);
        assert_eq!(harness.active().as_deref(), Some(KEY_SEARCH));
        harness.frame(vec![key(Key::Tab)]);
        assert_eq!(harness.active().as_deref(), Some(KEY_SEARCH_CLEAR));
        harness.frame(vec![key(Key::Tab)]);
        assert_eq!(harness.active().as_deref(), Some(KEY_FEEDBACK));
        harness.frame(vec![shift_key(Key::Tab)]);
        assert_eq!(harness.active().as_deref(), Some(KEY_SEARCH_CLEAR));

        // The list region is registered last; Shift+Tab from the search field wraps to it.
        harness.frame(vec![shift_key(Key::Tab)]);
        assert_eq!(harness.active().as_deref(), Some(KEY_SEARCH));
        harness.frame(vec![shift_key(Key::Tab)]);
        assert_eq!(harness.active().as_deref(), Some(KEY_LIST));
    }

    #[test]
    fn space_toggles_the_focused_addon_switch() {
        let mut harness = Harness::new(true);
        harness.frame(Vec::new());
        let before = harness.store.enabled("block-count");
        harness.focus(&toggle_key("block-count"));

        harness.frame(vec![key(Key::Space)]);
        assert_eq!(
            harness.store.enabled("block-count"),
            !before,
            "Space on the switch must perform the mouse click action"
        );

        // Enter is the same activation.
        harness.frame(vec![key(Key::Enter)]);
        assert_eq!(harness.store.enabled("block-count"), before);
    }

    #[test]
    fn enter_enables_a_card_and_danger_opens_the_confirmation_dialog() {
        let mut harness = Harness::new(true);
        harness.frame(Vec::new());
        harness.focus(&card_key("block-count"));
        harness.frame(vec![key(Key::Enter)]);
        assert!(harness.store.enabled("block-count"));
        assert!(harness.page.dialog.is_none());

        // Enabling a `danger` addon must ask for confirmation, exactly like the click path.
        // The danger group is collapsed by default, so open it like a user would.
        harness.page.open_danger = true;
        harness.frame(Vec::new());
        harness.focus(&toggle_key("tw-remove-backpack"));
        harness.frame(vec![key(Key::Enter)]);
        assert!(!harness.store.enabled("tw-remove-backpack"));
        assert!(matches!(
            harness.page.dialog,
            Some(Dialog::Danger(ref id)) if id == "tw-remove-backpack"
        ));
    }

    #[test]
    fn h_and_l_adjust_the_focused_integer_and_select() {
        let mut harness = Harness::new(true);
        harness.store.set_enabled("vol-slider", Some(true)).unwrap();
        harness
            .store
            .set_enabled("hide-flyout", Some(true))
            .unwrap();
        harness.frame(Vec::new());

        // vol-slider/defVol: default 100, min 0, max 100.
        harness.focus(&setting_key("vol-slider", "defVol"));
        harness.frame(vec![key(Key::H)]);
        assert_eq!(
            harness.store.setting("vol-slider", "defVol"),
            Some(&json!(99))
        );
        harness.frame(vec![key(Key::L)]);
        assert_eq!(
            harness.store.setting("vol-slider", "defVol"),
            Some(&json!(100))
        );
        // Already at max: `l` stays clamped.
        harness.frame(vec![key(Key::L)]);
        assert_eq!(
            harness.store.setting("vol-slider", "defVol"),
            Some(&json!(100))
        );

        // hide-flyout/toggle: select, default `cathover` -> `category`.
        harness.frame(Vec::new());
        harness.focus(&setting_key("hide-flyout", "toggle"));
        harness.frame(vec![key(Key::L)]);
        assert_eq!(
            harness.store.setting("hide-flyout", "toggle"),
            Some(&json!("category"))
        );
        // `-` walks back one option.
        harness.frame(vec![key(Key::Minus)]);
        assert_eq!(
            harness.store.setting("hide-flyout", "toggle"),
            Some(&json!("cathover"))
        );
    }

    #[test]
    fn enter_on_a_boolean_setting_toggles_it() {
        let mut harness = Harness::new(true);
        harness.store.set_enabled("cat-blocks", Some(true)).unwrap();
        harness.frame(Vec::new());
        let before = harness
            .store
            .setting("cat-blocks", "watch")
            .cloned()
            .unwrap_or(json!(false));
        harness.focus(&setting_key("cat-blocks", "watch"));
        harness.frame(vec![key(Key::Enter)]);
        let after = harness
            .store
            .setting("cat-blocks", "watch")
            .cloned()
            .unwrap_or(json!(false));
        assert_ne!(before, after);
    }

    #[test]
    fn g_g_and_shift_g_reach_the_first_and_last_controls() {
        let mut harness = Harness::new(true);
        harness.frame(Vec::new());
        harness.frame(vec![shift_key(Key::G)]);
        assert_eq!(harness.active().as_deref(), Some(KEY_LIST));

        harness.frame(vec![key(Key::G), key(Key::G)]);
        assert_eq!(harness.active().as_deref(), Some(KEY_SEARCH));
    }

    #[test]
    fn typing_filters_and_escape_clears_the_search_before_closing() {
        let mut harness = Harness::new(true);
        harness.frame(Vec::new());
        harness.frame(vec![
            key(Key::P),
            key(Key::A),
            key(Key::U),
            key(Key::S),
            key(Key::E),
        ]);
        assert_eq!(harness.page.search, "pause");
        assert_eq!(harness.mode(), Mode::Insert);

        // First Escape leaves Insert (rw-vim owns it), second clears the search.
        harness.frame(vec![key(Key::Escape)]);
        assert_eq!(harness.mode(), Mode::Normal);
        assert_eq!(harness.page.search, "pause");
        harness.frame(vec![key(Key::Escape)]);
        assert_eq!(harness.page.search, "");
        // The standalone page cannot be closed: no close request.
        assert!(!harness.page.vim.take_requests().1);
    }

    #[test]
    fn slash_focuses_the_search_field_without_changing_the_query() {
        let mut harness = Harness::new(true);
        harness.frame(Vec::new());
        harness.frame(vec![key(Key::Slash)]);
        assert_eq!(harness.mode(), Mode::Insert);
        assert_eq!(harness.page.search, "");
        assert_eq!(harness.active().as_deref(), Some(KEY_SEARCH));
    }

    #[test]
    fn enter_on_a_text_setting_starts_insert_and_escape_commits() {
        let mut harness = Harness::new(true);
        harness
            .store
            .set_enabled("editor-number-arrow-keys", Some(true))
            .unwrap();
        harness
            .store
            .set_setting("editor-number-arrow-keys", "useCustom", json!(true))
            .unwrap();
        harness.frame(Vec::new());

        let key = setting_key("editor-number-arrow-keys", "regularCustom");
        harness.focus(&key);
        harness.frame(vec![key_event(Key::Enter)]);
        assert_eq!(harness.mode(), Mode::Insert);
        let field = harness.page.vim.text_id_for_key.get(&key).copied();
        assert!(field.is_some());
        assert_eq!(harness.ctx.memory(|memory| memory.focused()), field);

        harness.frame(vec![Event::Text("5".to_owned())]);
        harness.frame(vec![key_event(Key::Escape)]);
        assert_eq!(harness.mode(), Mode::Normal);
        // `lost_focus` on the next draw commits the draft through the normal mouse path.
        harness.frame(Vec::new());
        let saved = harness
            .store
            .setting("editor-number-arrow-keys", "regularCustom")
            .cloned()
            .unwrap_or_default();
        assert!(
            saved.as_str().is_some_and(|text| text.contains('5')),
            "edited draft must commit, got {saved:?}"
        );
    }

    #[test]
    fn enter_on_a_color_opens_the_picker_and_focuses_hex() {
        let mut harness = Harness::new(true);
        harness
            .store
            .set_enabled("editor-theme3", Some(true))
            .unwrap();
        harness.frame(Vec::new());
        let key = setting_key("editor-theme3", "motion-color");
        harness.focus(&key);
        harness.frame(vec![key_event(Key::Enter)]);
        assert!(harness.page.open_color_popup.is_some());
        // The popup is drawn on the next frame; it focuses the hex field in Insert mode.
        harness.frame(Vec::new());
        assert_eq!(harness.mode(), Mode::Insert);
        let hex = harness
            .page
            .vim
            .text_id_for_key
            .get(&format!("{key}:hex"))
            .copied();
        assert!(hex.is_some());
        assert_eq!(harness.ctx.memory(|memory| memory.focused()), hex);

        // Esc leaves Insert, the second Esc closes the picker (mouse: click the swatch again).
        harness.frame(vec![key_event(Key::Escape)]);
        assert_eq!(harness.mode(), Mode::Normal);
        harness.frame(vec![key_event(Key::Escape)]);
        assert!(harness.page.open_color_popup.is_none());
    }

    #[test]
    fn escape_closes_the_embedded_page_only_after_clearing_the_search() {
        let mut harness = Harness::closable(true);
        harness.frame(Vec::new());
        harness.page.search = "timer".to_owned();
        let outcome = harness.frame(vec![key_event(Key::Escape)]);
        assert!(!outcome.close);
        assert!(
            harness.page.search.is_empty(),
            "first Esc clears the search"
        );
        let outcome = harness.frame(vec![key_event(Key::Escape)]);
        assert!(
            outcome.close,
            "second Esc closes the page like the Close button"
        );
    }

    #[test]
    fn set_command_toggles_vim_help_and_reports_unknown_commands() {
        let mut harness = Harness::new(true);
        harness.frame(Vec::new());
        harness.page.run_command(&harness.ctx, "set novim");
        assert!(!rw_vim::is_enabled(&harness.ctx));
        harness.page.run_command(&harness.ctx, "set vim");
        assert!(rw_vim::is_enabled(&harness.ctx));
        harness.page.run_command(&harness.ctx, "help");
        assert_eq!(harness.mode(), Mode::Help);
        harness.page.run_command(&harness.ctx, "bogus");
        assert!(rw_vim::with_state(&harness.ctx, |vim| vim
            .message
            .as_ref()
            .is_some_and(|message| message
                .text
                .contains("unknown command"))));
        harness.page.run_command(&harness.ctx, "set scrolloff=0.4");
        assert_eq!(
            rw_vim::with_state(&harness.ctx, |vim| vim.settings.scroll_off),
            0.4
        );
    }

    #[test]
    fn group_headers_collapse_and_expand_with_enter() {
        let mut harness = Harness::new(true);
        harness.frame(Vec::new());
        harness.focus(&group_key("others"));
        harness.frame(vec![key_event(Key::Enter)]);
        assert!(harness.page.closed_groups.contains("others"));
        harness.frame(vec![key_event(Key::Enter)]);
        assert!(!harness.page.closed_groups.contains("others"));
    }

    #[test]
    fn preset_enter_applies_the_mouse_action_and_reset_all_round_trips() {
        let mut harness = Harness::new(true);
        harness
            .store
            .set_enabled("editor-theme3", Some(true))
            .unwrap();
        harness.frame(Vec::new());
        let before = harness
            .store
            .setting("editor-theme3", "motion-color")
            .cloned();
        harness.focus(&preset_key("editor-theme3", "contrast"));
        harness.frame(vec![key_event(Key::Enter)]);
        assert_ne!(
            harness
                .store
                .setting("editor-theme3", "motion-color")
                .cloned(),
            before,
            "the contrast preset must change the motion color"
        );

        // Reset all -> confirmation -> Enter on the accept button.
        harness.frame(Vec::new());
        harness.focus(KEY_FOOTER_RESET_ALL);
        harness.frame(vec![key_event(Key::Enter)]);
        assert!(matches!(harness.page.dialog, Some(Dialog::ResetAll)));
        harness.frame(Vec::new());
        harness.focus("dialog:accept");
        harness.frame(vec![key_event(Key::Enter)]);
        harness.frame(Vec::new());
        assert!(!harness.store.enabled("editor-theme3"));
        assert!(harness.page.dialog.is_none());
    }

    #[test]
    fn control_d_scrolls_the_list_and_gg_returns_to_the_top() {
        let mut harness = Harness::new(true);
        harness.frame(Vec::new());
        harness.frame(vec![ctrl_key(Key::D)]);
        assert!(
            harness.page.vim.scroll_to.is_some(),
            "Ctrl+d queues a half page scroll"
        );
        harness.frame(Vec::new());
        assert!(harness.page.vim.offset > 0.0);

        harness.frame(vec![key(Key::G), key(Key::G)]);
        assert_eq!(harness.page.vim.scroll_to, Some(0.0));
    }

    #[test]
    fn vim_off_registers_nothing_and_consumes_no_keys() {
        let mut harness = Harness::new(false);
        harness.frame(vec![key(Key::Tab)]);
        assert!(rw_vim::focus_snapshot(&harness.ctx).active_id().is_none());
        assert!(harness.page.search.is_empty());
        harness.frame(vec![key(Key::J)]);
        assert!(harness.page.search.is_empty());
        assert_eq!(harness.page.drafts.len(), 0);
    }
}
