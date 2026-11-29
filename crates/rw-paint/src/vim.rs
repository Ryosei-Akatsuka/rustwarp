//! Vim/keyboard adapter for the costume editor.
//!
//! The shared modal state lives in [`rw_vim`] (scope [`Scope::Paint`]). This module owns the
//! paint-specific layer on top of it:
//!
//! * a keyboard cursor in image space (`h`/`j`/`k`/`l`, arrows, `g`/`G`, `zz`),
//! * semantic tool/selection/history/layer commands that reuse [`Editor`]'s existing actions,
//! * the focus overloads for the toolbar controls registered through [`rw_vim::FocusRegistry`].
//!
//! Freehand drawing beyond a single key press is still possible through the shared keyboard
//! pointer (`rw_vim::PointerState`) and through `Space` (start/stop a brush stroke); this module
//! never invents a second paint engine.
//!
//! The adapter is deliberately inactive unless `VimState::enabled` is true **and** the active scope
//! is [`Scope::Paint`]. Focus rectangles are collected while the paint frame runs but only
//! registered into the shared graph by [`Editor::vim_focus`] when Vim is enabled; with Vim off no
//! cursor is drawn and mouse behaviour and pixels are unchanged.
//!
//! Integration order per frame: draw the editor (`show*`, which collects focus rectangles), call
//! [`Editor::vim_focus`], then [`Editor::vim_input`] with the shared state. The HUD/pointer overlay
//! can run before or after; it does not touch paint state.

use std::collections::HashSet;

use egui::{
    Color32, Context, Key, LayerId, Modifiers, Order as LayerOrder, Pos2, Rect, Stroke, pos2, vec2,
};
use kurbo::{Point, Vec2};
use rw_bridge::Runtime;
use rw_core::AppState;
use rw_theme::Theme;
use rw_vim::{Direction, FocusId, FocusKind, FocusNode, Mode, Scope, VimKey, VimState};

use crate::{
    editor::{
        Action, AnchorRef, ColorField, Document, Editor, GestureKind, Mode as Tool, Selection, View,
    },
    fonts, geometry, workspace,
};

const STATE_ID: &str = "rw-paint-vim-state";
const FOCUS_ID: &str = "rw-paint-vim-focus";
const FRAME_ENABLED_ID: &str = "rw-paint-vim-frame";
const CANVAS_ID: &str = "rw-paint-vim-canvas";
const TEXT_EDIT_ID: &str = "rw-paint-vim-text-edit";

/// Cursor step in image pixels. Shift accelerates, Ctrl slows to one image pixel.
const STEP: f64 = 1.0;
const STEP_SHIFT: f64 = 10.0;
const STEP_CTRL: f64 = 1.0;
/// Rotate step for `,`/`.` (scratch-paint's transform tool has no fixed keyboard step; 15° is the
/// conventional editor increment).
const ROTATE_STEP: f64 = std::f64::consts::PI / 12.0;
const SCALE_STEP: f64 = 1.1;
/// Zoom limits, matching the paint editor's scrollable canvas. Minimum is
/// scratch-paint helper/view.js:21 (`OUTERMOST_ZOOM_LEVEL = 0.333`); the upper bound keeps the
/// keyboard cursor usable without rasterising enormous SVGs.
const MIN_ZOOM: f64 = 0.333;
const MAX_ZOOM: f64 = 16.0;
const ZOOM_STEP: f64 = 1.25;
/// scratch-paint helper/view.js:17 (25% padding on each side of the artwork).
const FIT_PADDING: f64 = 1.5;
const FIT_MIN_RATIO: f64 = 0.125;
const DEFAULT_ZOOM: f64 = 0.5;
/// Keep the keyboard cursor at least this many screen pixels inside the canvas.
const VIEW_MARGIN: f32 = 24.0;

/// Palette used by `h`/`l` on the Fill/Outline swatches. These are editor colours, not part of the
/// pixel-parity UI: the TurboWarp colour picker itself uses a full HSB picker.
const PALETTE: [Color32; 12] = [
    Color32::from_rgb(0x00, 0x00, 0x00),
    Color32::from_rgb(0x57, 0x5e, 0x75),
    Color32::from_rgb(0xff, 0xff, 0xff),
    Color32::from_rgb(0xff, 0x66, 0x80),
    Color32::from_rgb(0xff, 0xab, 0x19),
    Color32::from_rgb(0xff, 0xbf, 0x00),
    Color32::from_rgb(0x4c, 0xbf, 0x60),
    Color32::from_rgb(0x0e, 0xbd, 0xc4),
    Color32::from_rgb(0x4c, 0x97, 0xff),
    Color32::from_rgb(0x99, 0x66, 0xff),
    Color32::from_rgb(0xcf, 0x63, 0xc8),
    Color32::from_rgb(0x92, 0xb1, 0xb8),
];

/// Collected focusable rectangle for the current paint frame. Stored in egui temporary data so
/// toolbar code can register controls without threading the Vim state through every helper.
#[derive(Clone, Debug)]
struct PaintFocusNode {
    key: String,
    rect: Rect,
    kind: FocusKind,
    label: String,
    enabled: bool,
}

/// Persisted keyboard-cursor state for the costume editor.
#[derive(Clone, Debug, Default)]
struct PaintVimState {
    /// Cursor in image space (artboard pixels).
    cursor: Option<Point>,
    /// Vim focus navigation is engaged (Tab); otherwise keys drive the canvas.
    focus_engaged: bool,
    /// `z` was pressed and the next key is a view command.
    z_pending: bool,
    /// `m` move-selection mode.
    move_mode: bool,
    /// Visual marquee selection started with `v`.
    visual: bool,
    visual_anchor: Option<Point>,
    /// Selection before `v`, restored by `Esc`.
    saved_selection: Option<Selection>,
    /// The text tool was opened from the keyboard; used to recover when `rw_vim` consumes the Esc
    /// that leaves Insert mode before the canvas TextEdit sees it.
    text_session: bool,
    /// `g` was pressed; the next key may be `gp` (enter the shared keyboard pointer).
    g_pending: bool,
    /// Last paint node paint focus was on. The app-level Tab handler moves the global focus
    /// order before this adapter runs, so Tab inside paint advances from this key instead.
    focus_key: Option<String>,
    /// Theme mode observed this frame, for keyboard activation of the theme button.
    theme_dark: bool,
}

fn state_id() -> egui::Id {
    egui::Id::unique(STATE_ID)
}

fn focus_id() -> egui::Id {
    egui::Id::unique(FOCUS_ID)
}

fn frame_id() -> egui::Id {
    egui::Id::unique(FRAME_ENABLED_ID)
}

fn canvas_id() -> egui::Id {
    egui::Id::unique(CANVAS_ID)
}

fn text_edit_id() -> egui::Id {
    egui::Id::unique(TEXT_EDIT_ID)
}

fn take_state(ctx: &Context) -> PaintVimState {
    ctx.data_mut(|data| data.remove_temp::<PaintVimState>(state_id()))
        .unwrap_or_default()
}

fn put_state(ctx: &Context, state: PaintVimState) {
    ctx.data_mut(|data| data.insert_temp(state_id(), state));
}

/// Cheap "is the paint adapter active this frame" flag. Read by toolbar/canvas notes on every
/// control, so it is cached instead of copying the full Vim state.
fn frame_enabled(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(frame_id()).unwrap_or(false))
}

/// Called once per paint frame (before the toolbar is drawn). Resets the collected focus nodes.
///
/// The shared `VimState` may be taken out of egui storage by the host for the frame, so this must
/// not touch it; [`vim_focus`](Editor::vim_focus) checks `VimState::enabled` before registering.
/// Collection itself paints nothing and changes no mouse behaviour.
pub(crate) fn begin_paint_frame(ctx: &Context) {
    ctx.data_mut(|data| {
        data.insert_temp(frame_id(), true);
        data.insert_temp(focus_id(), Vec::<PaintFocusNode>::new());
    });
}

/// Register one focusable toolbar control for this paint frame. Registration into the shared focus
/// graph only happens in [`Editor::vim_focus`] while Vim is enabled.
pub(crate) fn note_focus(
    ctx: &Context,
    key: impl Into<String>,
    rect: Rect,
    kind: FocusKind,
    label: impl Into<String>,
    enabled: bool,
) {
    if !frame_enabled(ctx) {
        return;
    }
    let key = key.into();
    let node = PaintFocusNode {
        key: key.clone(),
        rect,
        kind,
        label: label.into(),
        enabled,
    };
    ctx.data_mut(|data| {
        let mut nodes = data
            .get_temp::<Vec<PaintFocusNode>>(focus_id())
            .unwrap_or_default();
        if let Some(existing) = nodes.iter_mut().find(|node| node.key == key) {
            *existing = node;
        } else {
            nodes.push(node);
        }
        data.insert_temp(focus_id(), nodes);
    });
}

/// Remember the canvas rectangle so the keyboard cursor can be projected into screen space and
/// scrolled into view.
pub(crate) fn note_canvas_rect(ctx: &Context, rect: Rect) {
    if frame_enabled(ctx) {
        ctx.data_mut(|data| data.insert_temp(canvas_id(), rect));
    }
}

fn canvas_rect(ctx: &Context) -> Option<Rect> {
    ctx.data(|data| data.get_temp::<Rect>(canvas_id()))
        .filter(|rect| rect.is_positive())
}

/// The canvas text editor exists as an egui widget only while the text tool is editing. Store its
/// id so `rw_vim` can surrender focus when `Esc` leaves Insert mode.
pub(crate) fn note_text_edit_id(ctx: &Context, id: egui::Id) {
    if frame_enabled(ctx) {
        ctx.data_mut(|data| data.insert_temp(text_edit_id(), Some(id)));
    }
}

/// Clear the canvas text-editor id when the text tool is not editing.
pub(crate) fn clear_text_edit_id(ctx: &Context) {
    ctx.data_mut(|data| data.insert_temp(text_edit_id(), Option::<egui::Id>::None));
}

fn take_text_edit_id(ctx: &Context) -> Option<egui::Id> {
    ctx.data(|data| data.get_temp::<Option<egui::Id>>(text_edit_id()).flatten())
}

fn take_focus_nodes(ctx: &Context) -> Vec<PaintFocusNode> {
    ctx.data_mut(|data| data.remove_temp::<Vec<PaintFocusNode>>(focus_id()))
        .unwrap_or_default()
}

/// Stable human label for a vector node path (`0`, `0.2`, ...).
pub(crate) fn path_label(path: &crate::vector::NodePath) -> String {
    path.0
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(".")
}

/// Focus key for one reshape anchor. Parsed back by [`Editor::activate_focus`] and the
/// `Ctrl+n`/`Ctrl+p` anchor walk; the path digits are joined with `.` and the anchor index follows
/// the last `:`.
pub(crate) fn anchor_focus_key(path: &crate::vector::NodePath, index: usize) -> String {
    format!("anchor:{}:{}", path_label(path), index)
}

fn parse_anchor_key(key: &str) -> Option<(crate::vector::NodePath, usize)> {
    let (path, index) = key.strip_prefix("anchor:")?.rsplit_once(':')?;
    let segments = path
        .split('.')
        .map(str::parse::<usize>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if segments.is_empty() {
        return None;
    }
    Some((crate::vector::NodePath(segments), index.parse().ok()?))
}

fn screen_of(canvas: Rect, view: View, point: Point) -> Pos2 {
    let delta = (point - view.center) * view.zoom;
    canvas.center() + vec2(delta.x as f32, delta.y as f32)
}

fn world_of(canvas: Rect, view: View, point: Pos2) -> Point {
    let delta = point - canvas.center();
    view.center + Vec2::new(f64::from(delta.x), f64::from(delta.y)) / view.zoom
}

fn visible_world(canvas: Rect, view: View) -> kurbo::Rect {
    kurbo::Rect::from_points(
        world_of(canvas, view, canvas.min),
        world_of(canvas, view, canvas.max),
    )
}

fn tool_label(mode: Tool) -> String {
    let key = match mode {
        Tool::Select => "paint.selectMode.select",
        Tool::Reshape => "paint.reshapeMode.reshape",
        Tool::Brush => "paint.brushMode.brush",
        Tool::Eraser => "paint.eraserMode.eraser",
        Tool::Fill => "paint.fillMode.fill",
        Tool::Text => "paint.textMode.text",
        Tool::Line => "paint.lineMode.line",
        Tool::Oval => "paint.ovalMode.oval",
        Tool::Rectangle => "paint.rectMode.rect",
    };
    rw_i18n::t(
        key,
        match mode {
            Tool::Select => "Select",
            Tool::Reshape => "Reshape",
            Tool::Brush => "Brush",
            Tool::Eraser => "Eraser",
            Tool::Fill => "Fill",
            Tool::Text => "Text",
            Tool::Line => "Line",
            Tool::Oval => "Circle",
            Tool::Rectangle => "Rectangle",
        },
    )
}

fn tool_for_key(key: &VimKey) -> Option<Tool> {
    if key.modifiers.ctrl || key.modifiers.alt || key.modifiers.command {
        return None;
    }
    let shift = key.modifiers.shift;
    Some(match key.key? {
        Key::S if !shift => Tool::Select,
        Key::A if !shift => Tool::Reshape,
        Key::B if !shift => Tool::Brush,
        Key::E if !shift => Tool::Eraser,
        Key::F if !shift => Tool::Fill,
        Key::T if !shift => Tool::Text,
        // `L`/`l` is the cursor-right motion (Shift = 10px), so the line tool uses `n`.
        Key::N if !shift => Tool::Line,
        Key::C if !shift => Tool::Oval,
        Key::R if !shift => Tool::Rectangle,
        _ => return None,
    })
}

fn movement(key: &VimKey) -> Option<(i8, i8)> {
    if key.modifiers.alt || key.modifiers.mac_cmd {
        return None;
    }
    Some(match key.key? {
        Key::H => (-1, 0),
        Key::J => (0, 1),
        Key::K => (0, -1),
        Key::L | Key::ArrowRight => (1, 0),
        Key::ArrowLeft => (-1, 0),
        Key::ArrowDown => (0, 1),
        Key::ArrowUp => (0, -1),
        _ => return None,
    })
}

/// Keys that extend or finish an active paint stroke instead of finalising it up-front.
fn stroke_control_key(key: &VimKey) -> bool {
    movement(key).is_some() || key.is(Key::Enter) || key.is(Key::Space) || key.is_escape()
}

impl Editor {
    /// Public Vim entry point. Consumes `vim.keys` only when the active scope is [`Scope::Paint`];
    /// returns whether any key was handled.
    pub fn vim_input(
        &mut self,
        ctx: &egui::Context,
        vim: &mut rw_vim::VimState,
        _app: &AppState,
        _rt: &mut dyn Runtime,
        theme: &Theme,
    ) -> bool {
        if !vim.enabled || vim.scope != Scope::Paint {
            return false;
        }

        // The text tool uses a real egui TextEdit. Keep the shared Insert mode in sync with it so
        // `rw_vim::begin_frame` can surrender focus when Escape arrives.
        if vim.mode == Mode::Insert {
            let mut state = take_state(ctx);
            state.theme_dark = theme.mode == rw_theme::Mode::Dark;
            if state.text_session && self.text.is_none() {
                // The TextEdit committed/closed itself; leave Insert with it.
                state.text_session = false;
                vim.mode = Mode::Normal;
                vim.insert_focus = None;
            } else if !state.text_session && !ctx.text_edit_focused() {
                // Focus left a real text field (e.g. the costume name); return to Normal.
                vim.mode = Mode::Normal;
                vim.insert_focus = None;
            } else if let Some(id) = take_text_edit_id(ctx) {
                vim.insert_focus = Some(id);
            }
            state.visual = false;
            self.update_status(vim, &state);
            self.paint_cursor(ctx, vim, &state, theme);
            put_state(ctx, state);
            return false;
        }

        let input_mode = matches!(
            vim.mode,
            Mode::Normal | Mode::Visual | Mode::VisualLine | Mode::VisualBlock
        );
        if !input_mode {
            return false;
        }

        // Vim owns captured keys while the paint surface is active. Take them even if a real text
        // field is about to take over the keyboard, so nothing leaks into hidden widgets.
        let keys = std::mem::take(&mut vim.keys);
        let mut state = take_state(ctx);
        state.theme_dark = theme.mode == rw_theme::Mode::Dark;
        // A mouse click in the Text tool opens a real TextEdit without going through Vim. Hand the
        // keyboard to it (Insert) instead of swallowing typed characters in Normal mode.
        if self.text.is_some() && !state.text_session {
            state.text_session = true;
            vim.mode = Mode::Insert;
            self.update_status(vim, &state);
            self.paint_cursor(ctx, vim, &state, theme);
            put_state(ctx, state);
            return false;
        }
        // Any real egui text field (the costume name, a modal field, ...) owns the keyboard while
        // it is focused. Enter Insert instead of swallowing the user's typing in Normal mode.
        if ctx.text_edit_focused() {
            vim.mode = Mode::Insert;
            if let Some(id) = ctx.memory(|memory| memory.focused()) {
                vim.insert_focus = Some(id);
            }
            self.update_status(vim, &state);
            self.paint_cursor(ctx, vim, &state, theme);
            put_state(ctx, state);
            return false;
        }

        if state.text_session && self.text.is_some() {
            // `rw_vim::begin_frame` consumes Escape before the canvas TextEdit can. If we are back
            // in Normal while the text session is still open, commit it.
            self.commit_text();
            state.text_session = false;
        }
        let canvas = canvas_rect(ctx);
        let Some(cursor) = self.cursor(&state, canvas) else {
            put_state(ctx, state);
            return false;
        };
        state.cursor = Some(cursor);

        let mut handled = false;
        for key in keys {
            // egui reports both a Key and a Text event for ordinary printable keys. Text events are
            // duplicate payloads here; IME text is handled by real text widgets in Insert mode.
            if key.key.is_none() {
                continue;
            }
            handled |= self.handle_key(ctx, vim, &mut state, canvas, &key);
            if matches!(vim.mode, Mode::Insert | Mode::Pointer) {
                break;
            }
        }

        // Keep our visual marquee in sync with the shared mode badge.
        if state.visual {
            vim.mode = Mode::Visual;
        } else if vim.mode.is_visual() {
            vim.mode = Mode::Normal;
        }

        self.update_status(vim, &state);
        if !state.focus_engaged {
            self.ensure_cursor_visible(&state, canvas);
        }
        if state.focus_engaged {
            state.focus_key = active_focus_key(vim).map(str::to_owned);
        } else {
            state.focus_key = None;
        }
        self.paint_cursor(ctx, vim, &state, theme);
        put_state(ctx, state);
        handled
    }

    /// Register the paint toolbar/property/canvas rectangles with the shared focus graph. Only runs
    /// while Vim is enabled; the registration is additive and changes no widgets or pixels.
    pub fn vim_focus(&mut self, ctx: &egui::Context, vim: &mut rw_vim::VimState) {
        if !vim.enabled || vim.scope != Scope::Paint {
            return;
        }
        let existing: HashSet<FocusId> = vim
            .focus
            .nodes()
            .iter()
            .map(|node| node.id.clone())
            .collect();
        let mut order = vim.focus.nodes().len();
        for node in take_focus_nodes(ctx) {
            let id = FocusId::item(Scope::Paint, node.key);
            if existing.contains(&id) {
                order += 1;
                continue;
            }
            let mut focus = FocusNode::new(id, node.rect, node.kind, node.label, order);
            if !node.enabled {
                focus = focus.disabled();
            }
            vim.focus.register(focus);
            order += 1;
        }
    }

    /// Static key reference used by the shared help overlay (`?` / `:help`).
    pub fn vim_help() -> &'static [(&'static str, &'static str)] {
        &[
            (
                "Tools",
                "s select  a reshape  b brush  e eraser  f fill  n line  c circle  r rectangle  t text  i/I eyedropper",
            ),
            (
                "Cursor",
                "hjkl/arrows move (Shift 10px, Ctrl 1px)  g/G corners  Enter/Space click or draw  Space start/stop stroke",
            ),
            (
                "Selection",
                "v marquee  V select all  m move mode  </> scale  ,/. rotate  X/Y flip  d delete  D duplicate  y/p copy/paste",
            ),
            (
                "Reshape",
                "A reshape  Enter pick path  Ctrl+n/Ctrl+p next/prev anchor (Shift add)  Enter toggle anchor in focus  m move  x delete  Ctrl+Shift+C/P curve/pointed",
            ),
            ("History", "u undo  Ctrl+r redo  Esc cancel"),
            (
                "Layers",
                "[ / ] backward/forward  { / } back/front  Ctrl+g group  Ctrl+Shift+g ungroup  C bitmap/vector",
            ),
            (
                "Colour",
                "Tab to Fill/Outline, Enter opens the picker  in the picker: Tab/hjkl move  Enter select  h/l adjust sliders  j/k shade  x clear  i eyedropper  Esc closes  gp pointer for the colour chip",
            ),
            (
                "Addons",
                "Ctrl+Shift+S toggle snapping  Ctrl+Shift+O toggle onion skin  Tab to the addon buttons  Enter toggles or opens settings  gp pointer inside the settings popup",
            ),
            (
                "Overflow",
                "Ctrl+Shift+M opens the More menu  Tab to More then Enter  j/k rows  Enter runs the action  Esc closes",
            ),
            (
                "View",
                "zz center  zt top  zb bottom  zf fit artwork  zi/zo zoom  z0 reset  +/- zoom  Ctrl+u/d page pan  Alt+hjkl pan  gp keyboard pointer",
            ),
            (
                "Focus",
                "Tab/Shift+Tab cycle  hjkl navigate  Enter activate  h/l adjust property  Esc back to canvas",
            ),
        ]
    }

    fn cursor(&self, state: &PaintVimState, canvas: Option<Rect>) -> Option<Point> {
        let point = state
            .cursor
            .or_else(|| self.selection_bounds().map(|rect| rect.center()))
            .or_else(|| self.artwork_bounds().map(|rect| rect.center()))
            .unwrap_or(self.view.center);
        let limit = self.cursor_bounds(canvas);
        Some(Point::new(
            point.x.clamp(limit.x0, limit.x1),
            point.y.clamp(limit.y0, limit.y1),
        ))
    }

    fn cursor_bounds(&self, canvas: Option<Rect>) -> kurbo::Rect {
        let visible = canvas
            .map(|rect| visible_world(rect, self.view))
            .unwrap_or_else(|| workspace(self.board));
        self.action_bounds(visible)
    }

    fn handle_key(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        state: &mut PaintVimState,
        canvas: Option<Rect>,
        key: &VimKey,
    ) -> bool {
        // macOS Command chords belong to the host application. `rw_vim` only forwards a small
        // allow-list, so at least never turn an unlisted Cmd chord into a destructive paint command.
        if key.modifiers.mac_cmd {
            return false;
        }

        // Any non-stroke key finalises an in-progress paint gesture before it can act on the
        // document (otherwise a later `end_gesture` would restore the pre-gesture document and undo
        // the command). Escape is excluded so it can still roll the stroke back.
        if self.gesture.is_some() && !state.visual && !stroke_control_key(key) {
            self.end_gesture();
        }

        // `gp` enters the shared keyboard pointer, matching the app-level pointer prefix. `g` still
        // jumps to the artwork corner first; only the following `p` is intercepted so no existing
        // `g` binding changes.
        if state.g_pending {
            state.g_pending = false;
            if key.lower() == Some('p')
                && !key.modifiers.ctrl
                && !key.modifiers.alt
                && !key.modifiers.shift
                && !key.modifiers.command
            {
                self.enter_pointer(ctx, vim, state, canvas);
                return true;
            }
        }

        // Focus navigation takes precedence; keys that are not focus commands drop back to the
        // canvas so a tool key works without an extra Escape.
        if state.focus_engaged && self.handle_focus_key(ctx, vim, state, key) {
            return true;
        }
        if state.focus_engaged {
            state.focus_engaged = false;
        }

        if state.z_pending {
            state.z_pending = false;
            return self.handle_z(state, canvas, key);
        }

        if key.is_escape() {
            return self.escape(ctx, vim, state);
        }

        // Visual marquee: movement/corners extend it; every other command commits it first.
        if state.visual {
            if key.is(Key::V) && !key.modifiers.shift {
                self.commit_visual(vim, state, canvas);
                return true;
            }
            if movement(key).is_none() && !key.is(Key::G) {
                self.commit_visual(vim, state, canvas);
            }
        }

        if key.modifiers.ctrl && self.handle_ctrl(ctx, vim, key, state, canvas) {
            return true;
        }
        if key.modifiers.ctrl && movement(key).is_none() {
            // Unhandled Ctrl chords belong to the application, not to a plain command.
            return false;
        }
        if key.modifiers.alt {
            return self.handle_alt(key, state, canvas);
        }

        // `z` starts a view prefix.
        if key.is(Key::Z) && !key.modifiers.shift {
            state.z_pending = true;
            return true;
        }

        if key.is(Key::Tab) {
            self.engage_focus(vim, state, key.modifiers.shift);
            return true;
        }

        if key.is(Key::Enter) || key.is(Key::Space) {
            return self.activate_at_cursor(vim, state, key.is(Key::Space));
        }

        if let Some((dx, dy)) = movement(key) {
            self.move_cursor(
                state,
                dx,
                dy,
                key.modifiers.shift,
                key.modifiers.ctrl,
                key.modifiers,
                canvas,
            );
            return true;
        }

        if key.is(Key::G) {
            self.jump_corner(state, key.modifiers.shift, canvas);
            state.g_pending = !key.modifiers.shift;
            return true;
        }

        if key.is(Key::V) && key.modifiers.shift {
            self.select_all_keyboard(vim, state, canvas);
            return true;
        }
        if key.is(Key::V) && !key.modifiers.shift {
            self.start_visual(vim, state);
            return true;
        }

        if key.is(Key::M) && !key.modifiers.shift {
            self.toggle_move(vim, state, canvas);
            return true;
        }

        if let Some(tool) = tool_for_key(key) {
            if tool == Tool::Reshape && self.document.is_bitmap() {
                vim.set_message("Reshape needs a vector costume");
                return true;
            }
            self.set_mode(tool);
            state.focus_engaged = false;
            return true;
        }

        // Eyedropper is not a toolbar mode in scratch-paint; it is a transient colour sampler.
        if key.is(Key::I) {
            let field = if key.modifiers.shift {
                ColorField::Stroke
            } else {
                ColorField::Fill
            };
            self.eyedropper = if self.eyedropper.is_some() {
                None
            } else {
                Some((field, 0))
            };
            return true;
        }

        // Transform/action keys.
        if key.modifiers.shift {
            match key.key {
                Some(Key::D) => return self.duplicate(vim),
                Some(Key::X) => return self.flip(vim, true),
                Some(Key::Y) => return self.flip(vim, false),
                Some(Key::C) => {
                    self.action(Action::Convert);
                    return true;
                }
                Some(Key::Period) | Some(Key::CloseBracket) => {
                    return self.scale_selection(vim, SCALE_STEP);
                }
                Some(Key::Comma) | Some(Key::OpenBracket) => {
                    return self.scale_selection(vim, 1.0 / SCALE_STEP);
                }
                _ => {}
            }
        }

        match key.key {
            Some(Key::D) | Some(Key::X) | Some(Key::Delete) | Some(Key::Backspace) => {
                self.delete_selection(vim)
            }
            Some(Key::Y) => {
                self.action(Action::Copy);
                true
            }
            Some(Key::P) => {
                self.action(Action::Paste);
                true
            }
            Some(Key::U) => {
                self.action(Action::Undo);
                true
            }
            Some(Key::Period) => self.rotate_selection(vim, ROTATE_STEP),
            Some(Key::Comma) => self.rotate_selection(vim, -ROTATE_STEP),
            Some(Key::OpenBracket) => {
                self.action(Action::Order {
                    forward: false,
                    end: false,
                });
                true
            }
            Some(Key::CloseBracket) => {
                self.action(Action::Order {
                    forward: true,
                    end: false,
                });
                true
            }
            Some(Key::OpenCurlyBracket) => {
                self.action(Action::Order {
                    forward: false,
                    end: true,
                });
                true
            }
            Some(Key::CloseCurlyBracket) => {
                self.action(Action::Order {
                    forward: true,
                    end: true,
                });
                true
            }
            Some(Key::Plus) => {
                self.zoom_around(state, ZOOM_STEP);
                true
            }
            Some(Key::Equals) if key.modifiers.shift => {
                self.zoom_around(state, ZOOM_STEP);
                true
            }
            Some(Key::Minus) => {
                self.zoom_around(state, 1.0 / ZOOM_STEP);
                true
            }
            _ => false,
        }
    }

    fn handle_ctrl(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        key: &VimKey,
        state: &mut PaintVimState,
        canvas: Option<Rect>,
    ) -> bool {
        let shift = key.modifiers.shift;
        match key.key {
            Some(Key::R) => {
                self.action(Action::Redo);
                true
            }
            Some(Key::Z) if shift => {
                self.action(Action::Redo);
                true
            }
            Some(Key::Z) => {
                self.action(Action::Undo);
                true
            }
            Some(Key::G) => {
                self.action(if shift {
                    Action::Ungroup
                } else {
                    Action::Group
                });
                true
            }
            // Addon and overflow shortcuts: focus the control and run the same activation path the
            // focus ring uses, so Enter and the shortcut cannot diverge.
            Some(Key::S) if shift => self.activate_named_focus(
                ctx,
                vim,
                state,
                "addon:snap-toggle",
                "enable the paint-snap addon first",
            ),
            Some(Key::O) if shift => self.activate_named_focus(
                ctx,
                vim,
                state,
                "addon:onion-toggle",
                "enable the onion-skinning addon first",
            ),
            Some(Key::M) if shift => self.activate_named_focus(
                ctx,
                vim,
                state,
                "action:more",
                "nothing in the More menu",
            ),
            // Reshape anchors: `Ctrl+Shift+C`/`Ctrl+Shift+P` curve or point the selected anchors;
            // plain `Ctrl+n`/`Ctrl+p` walk the anchors of the current path.
            Some(Key::C) if shift => self.can(Action::Curve(true)) && {
                self.action(Action::Curve(true));
                true
            },
            Some(Key::P) if shift => self.can(Action::Curve(false)) && {
                self.action(Action::Curve(false));
                true
            },
            Some(Key::N) => self.anchor_step(vim, state, 1, shift),
            Some(Key::P) => self.anchor_step(vim, state, -1, shift),
            Some(Key::D) => {
                self.pan_by(state, canvas, Vec2::new(0.0, -0.25));
                true
            }
            Some(Key::U) => {
                self.pan_by(state, canvas, Vec2::new(0.0, 0.25));
                true
            }
            _ => false,
        }
    }

    fn handle_alt(
        &mut self,
        key: &VimKey,
        state: &mut PaintVimState,
        canvas: Option<Rect>,
    ) -> bool {
        match key.key {
            Some(Key::H) => self.pan_by(state, canvas, Vec2::new(-0.125, 0.0)),
            Some(Key::L) => self.pan_by(state, canvas, Vec2::new(0.125, 0.0)),
            Some(Key::J) => self.pan_by(state, canvas, Vec2::new(0.0, 0.125)),
            Some(Key::K) => self.pan_by(state, canvas, Vec2::new(0.0, -0.125)),
            _ => return false,
        }
        true
    }

    fn handle_z(&mut self, state: &PaintVimState, canvas: Option<Rect>, key: &VimKey) -> bool {
        match key.key {
            Some(Key::Z) => {
                if let Some(point) = state.cursor {
                    self.view.center = point;
                }
                true
            }
            Some(Key::T) => {
                let Some(canvas) = canvas else {
                    return true;
                };
                if let Some(point) = state.cursor {
                    let half = f64::from(canvas.height()) / (2.0 * self.view.zoom);
                    self.view.center.y = point.y + (half - f64::from(VIEW_MARGIN) / self.view.zoom);
                }
                true
            }
            Some(Key::B) => {
                let Some(canvas) = canvas else {
                    return true;
                };
                if let Some(point) = state.cursor {
                    let half = f64::from(canvas.height()) / (2.0 * self.view.zoom);
                    self.view.center.y = point.y - (half - f64::from(VIEW_MARGIN) / self.view.zoom);
                }
                true
            }
            Some(Key::F) => {
                if let Some(canvas) = canvas {
                    self.fit_artwork(canvas);
                }
                true
            }
            Some(Key::I) => {
                self.zoom_around(state, ZOOM_STEP);
                true
            }
            Some(Key::O) => {
                self.zoom_around(state, 1.0 / ZOOM_STEP);
                true
            }
            Some(Key::Num0) => {
                self.view.zoom = DEFAULT_ZOOM;
                self.view.center = self.board.center();
                true
            }
            _ => false,
        }
    }

    fn escape(&mut self, ctx: &Context, vim: &mut VimState, state: &mut PaintVimState) -> bool {
        // Escape closes the open picker or overflow menu before it cancels a canvas interaction.
        if self.close_picker(ctx) {
            return true;
        }
        if let Some(id) = self.more_popup
            && egui::Popup::is_id_open(ctx, id)
        {
            egui::Popup::close_id(ctx, id);
            self.popover_open = false;
            return true;
        }
        if state.visual {
            self.cancel_visual(vim, state);
            return true;
        }
        if state.move_mode {
            state.move_mode = false;
            return true;
        }
        // `cancel` commits a floating bitmap selection, rolls back an active gesture/text entry
        // and clears the eyedropper/selection, matching the mouse Escape path in `keys()`.
        self.cancel();
        true
    }

    /// Close the open colour picker from the keyboard. Returns whether one was open.
    fn close_picker(&mut self, ctx: &Context) -> bool {
        let Some(focus) = self.picker_focus.take() else {
            return false;
        };
        egui::Popup::close_id(ctx, focus.popup_id);
        self.picker_command = None;
        self.commit_style();
        true
    }

    fn engage_focus(&mut self, vim: &mut VimState, state: &mut PaintVimState, backwards: bool) {
        if state.focus_engaged {
            let current = state.focus_key.clone();
            if move_focus_order(vim, backwards, current.as_deref()) {
                return;
            }
        }
        state.move_mode = false;
        state.focus_engaged = true;
        // Start with the first (or last, for Shift+Tab) paint node instead of whatever other
        // surface the app-level Tab handler moved to.
        let ids: Vec<FocusId> = vim
            .focus
            .nodes()
            .iter()
            .filter(|node| node.enabled && node.id.scope() == Scope::Paint)
            .map(|node| node.id.clone())
            .collect();
        let first = if backwards {
            ids.last().cloned()
        } else {
            ids.first().cloned()
        };
        if let Some(id) = first {
            vim.focus.focus(id);
        } else {
            vim.set_message("Paint: no focusable controls");
        }
    }

    fn handle_focus_key(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        state: &mut PaintVimState,
        key: &VimKey,
    ) -> bool {
        if key.is_escape() {
            state.focus_engaged = false;
            return true;
        }
        if key.is(Key::Tab) {
            let current = state.focus_key.clone();
            if move_focus_order(vim, key.modifiers.shift, current.as_deref()) {
                return true;
            }
            return false;
        }
        if key.is(Key::Enter) || key.is(Key::Space) {
            self.activate_focus(ctx, vim, state);
            return true;
        }
        if key.modifiers.ctrl || key.modifiers.alt || key.modifiers.command {
            return false;
        }
        let direction = match key.key {
            Some(Key::H) | Some(Key::ArrowLeft) => Some(Direction::Left),
            Some(Key::L) | Some(Key::ArrowRight) => Some(Direction::Right),
            Some(Key::J) | Some(Key::ArrowDown) => Some(Direction::Down),
            Some(Key::K) | Some(Key::ArrowUp) => Some(Direction::Up),
            _ => None,
        };
        if let Some(direction) = direction {
            // The 2D `2d-color-picker` shade handle is two-axis: `h/l` saturation, `j/k`
            // brightness. The numeric sliders keep `h/l` only, so `j/k` stays spatial navigation.
            if active_focus_key(vim) == Some(crate::toolbar::PICKER_SHADE_KEY) {
                let (dx, dy) = match direction {
                    Direction::Left => (-1, 0),
                    Direction::Right => (1, 0),
                    Direction::Up => (0, -1),
                    Direction::Down => (0, 1),
                };
                let step = if key.modifiers.shift { 5 } else { 1 };
                self.picker_command = Some(crate::toolbar::PickerCommand::Shade {
                    dx: dx * step,
                    dy: dy * step,
                });
                ctx.request_repaint();
                return true;
            }
            let adjustable = matches!(direction, Direction::Left | Direction::Right)
                && active_focus_key(vim).is_some_and(adjustable_property);
            if adjustable {
                let delta = if matches!(direction, Direction::Right) {
                    1
                } else {
                    -1
                };
                self.adjust_focus(vim, delta, key.modifiers.shift);
                ctx.request_repaint();
            } else {
                vim.focus.move_spatial(direction);
            }
            return true;
        }
        false
    }

    fn activate_focus(&mut self, ctx: &Context, vim: &mut VimState, state: &mut PaintVimState) {
        let Some(node) = vim.focus.active().map(|node| (node.id.clone(), node.rect)) else {
            return;
        };
        let Some(key) = (match &node.0 {
            FocusId::Item { key, .. } => Some(key.clone()),
            FocusId::Scope(_) => None,
        }) else {
            return;
        };
        let rect = node.1;
        if key == "canvas" {
            state.focus_engaged = false;
            return;
        }
        if let Some(tool) = key.strip_prefix("tool:") {
            cancel_frame_pointer(vim);
            if tool == "reshape" && self.document.is_bitmap() {
                vim.set_message("Reshape needs a vector costume");
                return;
            }
            let mode = match tool {
                "select" => Some(Tool::Select),
                "reshape" => Some(Tool::Reshape),
                "brush" => Some(Tool::Brush),
                "eraser" => Some(Tool::Eraser),
                "fill" => Some(Tool::Fill),
                "text" => Some(Tool::Text),
                "line" => Some(Tool::Line),
                "oval" => Some(Tool::Oval),
                "rectangle" => Some(Tool::Rectangle),
                _ => None,
            };
            if let Some(mode) = mode {
                self.set_mode(mode);
                state.focus_engaged = false;
            }
            return;
        }
        if key == "action:more" {
            cancel_frame_pointer(vim);
            if let Some(id) = self.more_popup {
                egui::Popup::open_id(ctx, id);
                self.popover_open = true;
            }
            return;
        }
        if key.starts_with("action:") {
            cancel_frame_pointer(vim);
            self.perform_focus_action(vim, state, &key);
            return;
        }
        if key == "prop:name" {
            let id = crate::toolbar::name_id();
            vim.mode = Mode::Insert;
            vim.insert_focus = Some(id);
            ctx.memory_mut(|memory| memory.request_focus(id));
            state.focus_engaged = false;
            return;
        }
        if key == "prop:fill" || key == "prop:stroke" {
            cancel_frame_pointer(vim);
            let field = if key == "prop:fill" {
                ColorField::Fill
            } else {
                ColorField::Stroke
            };
            // Toggle: Enter on the already-open picker closes it instead of re-opening.
            if self
                .picker_focus
                .as_ref()
                .is_some_and(|focus| focus.field == field && egui::Popup::is_id_open(ctx, focus.popup_id))
            {
                self.close_picker(ctx);
            } else {
                self.open_picker_once = Some(field);
            }
            return;
        }
        if key.starts_with("anchor:") {
            cancel_frame_pointer(vim);
            if let Some((path, index)) = parse_anchor_key(&key) {
                self.toggle_anchor(state, path, index);
            }
            return;
        }
        if key.starts_with("picker:") {
            self.activate_picker(ctx, vim, state, &key, rect);
            return;
        }
        if key.starts_with("addon:") {
            // The addon buttons live in `rw-addons`; drive the real widget through the shared
            // keyboard pointer so the click path (and its state updates) is identical to a mouse.
            queue_frame_click(vim, rect.center());
            return;
        }
        if let Some(suffix) = key.strip_prefix("more:") {
            cancel_frame_pointer(vim);
            let action = format!("action:{suffix}");
            if self.perform_focus_action(vim, state, &action)
                && let Some(id) = self.more_popup
            {
                egui::Popup::close_id(ctx, id);
            }
            return;
        }
        if key.starts_with("prop:") {
            cancel_frame_pointer(vim);
            self.adjust_focus(vim, 1, false);
        }
    }

    /// Focus a known paint control by key and activate it. Used by the Normal-mode shortcuts for
    /// addon toggles and the overflow menu; reports a HUD message when the control is absent.
    fn activate_named_focus(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        state: &mut PaintVimState,
        key: &str,
        missing: &str,
    ) -> bool {
        let id = FocusId::item(Scope::Paint, key);
        if vim
            .focus
            .nodes()
            .iter()
            .any(|node| node.enabled && node.id == id)
        {
            vim.focus.focus(id);
            self.activate_focus(ctx, vim, state);
        } else {
            vim.set_message(format!("Paint: {missing}"));
        }
        true
    }

    fn perform_focus_action(
        &mut self,
        vim: &mut VimState,
        state: &PaintVimState,
        key: &str,
    ) -> bool {
        match key {
            "action:undo" => {
                self.action(Action::Undo);
                true
            }
            "action:redo" => {
                self.action(Action::Redo);
                true
            }
            "action:group" => {
                self.action(Action::Group);
                true
            }
            "action:ungroup" => {
                self.action(Action::Ungroup);
                true
            }
            "action:forward" => {
                self.action(Action::Order {
                    forward: true,
                    end: false,
                });
                true
            }
            "action:backward" => {
                self.action(Action::Order {
                    forward: false,
                    end: false,
                });
                true
            }
            "action:front" => {
                self.action(Action::Order {
                    forward: true,
                    end: true,
                });
                true
            }
            "action:back" => {
                self.action(Action::Order {
                    forward: false,
                    end: true,
                });
                true
            }
            "action:copy" => {
                self.action(Action::Copy);
                true
            }
            "action:paste" => {
                self.action(Action::Paste);
                true
            }
            "action:delete" => {
                self.action(Action::Delete);
                true
            }
            "action:flip-horizontal" => self.flip(vim, true),
            "action:flip-vertical" => self.flip(vim, false),
            "action:curve" => {
                self.action(Action::Curve(true));
                true
            }
            "action:pointed" => {
                self.action(Action::Curve(false));
                true
            }
            "action:convert" => {
                self.action(Action::Convert);
                true
            }
            "action:zoom-out" => {
                crate::canvas::zoom(self, -1);
                true
            }
            "action:zoom-reset" => {
                crate::canvas::zoom(self, 0);
                true
            }
            "action:zoom-in" => {
                crate::canvas::zoom(self, 1);
                true
            }
            "action:theme" => {
                let dark = self.dark.unwrap_or(state.theme_dark);
                self.dark = Some(!dark);
                true
            }
            _ => false,
        }
    }

    fn adjust_focus(&mut self, vim: &mut VimState, delta: i32, shift: bool) -> bool {
        let Some(key) = active_focus_key(vim) else {
            return false;
        };
        let key = key.to_owned();
        self.adjust_property(&key, delta, shift)
    }

    fn adjust_property(&mut self, key: &str, delta: i32, shift: bool) -> bool {
        let step = if shift { delta * 5 } else { delta };
        match key {
            "prop:fill" | "prop:stroke" => {
                let field = if key == "prop:fill" {
                    ColorField::Fill
                } else {
                    ColorField::Stroke
                };
                self.cycle_color(field, step);
                true
            }
            "prop:fill-opacity" | "prop:stroke-opacity" => {
                let field = if key == "prop:fill-opacity" {
                    ColorField::Fill
                } else {
                    ColorField::Stroke
                };
                self.adjust_opacity(field, if shift { delta * 25 } else { delta * 5 });
                true
            }
            "prop:outline-width" => {
                let next = (self.stroke_width + f64::from(if shift { delta * 10 } else { delta }))
                    .clamp(0.0, 100.0);
                self.outline_width(next);
                true
            }
            "prop:brush-size" => {
                let step = f64::from(if shift { delta * 10 } else { delta });
                let value = match (self.document.is_bitmap(), self.mode) {
                    (false, Tool::Eraser) => &mut self.vector_eraser,
                    (false, _) => &mut self.vector_brush,
                    (true, Tool::Eraser) => &mut self.bitmap_eraser,
                    (true, _) => &mut self.bitmap_brush,
                };
                *value = (*value + step).clamp(1.0, 100.0);
                true
            }
            "prop:filled" => {
                self.set_bitmap_filled(true);
                true
            }
            "prop:outlined" => {
                self.set_bitmap_filled(false);
                true
            }
            "prop:font" => {
                self.cycle_font(step);
                true
            }
            _ if key.starts_with("picker:") => self.queue_picker_adjust(key, step),
            _ => false,
        }
    }

    /// Map a focused picker node to the command the picker applies on its next draw.
    fn queue_picker_adjust(&mut self, key: &str, step: i32) -> bool {
        use crate::toolbar::{
            PICKER_GRADIENT_KEYS, PICKER_SLIDER_KEYS, PICKER_SWAP_KEY, PickerCommand,
        };
        let command = match key {
            PICKER_SWAP_KEY => Some(PickerCommand::Swap),
            _ if PICKER_SLIDER_KEYS.contains(&key) => PICKER_SLIDER_KEYS
                .iter()
                .position(|candidate| *candidate == key)
                .map(|channel| PickerCommand::Adjust {
                    channel,
                    delta: step,
                }),
            _ if PICKER_GRADIENT_KEYS.contains(&key) => {
                let current = PICKER_GRADIENT_KEYS
                    .iter()
                    .position(|candidate| *candidate == key)
                    .unwrap_or(0) as i32;
                let next = (current + step).rem_euclid(PICKER_GRADIENT_KEYS.len() as i32) as usize;
                Some(PickerCommand::Gradient(match next {
                    1 => crate::vector::Gradient::Horizontal,
                    2 => crate::vector::Gradient::Vertical,
                    3 => crate::vector::Gradient::Radial,
                    _ => crate::vector::Gradient::Solid,
                }))
            }
            _ => None,
        };
        if command.is_some() {
            self.picker_command = command;
        }
        command.is_some()
    }

    fn cycle_color(&mut self, field: ColorField, delta: i32) {
        let paint = if field == ColorField::Fill {
            self.fill
        } else {
            self.stroke
        };
        let current = paint.colors[0];
        let len = PALETTE.len() as i32;
        let index = current
            .and_then(|color| PALETTE.iter().position(|&entry| entry == color))
            .map_or(-1, |index| index as i32);
        let next = (index + delta).rem_euclid(len) as usize;
        let mut next_paint = paint;
        next_paint.colors[0] = Some(PALETTE[next]);
        self.style(field, next_paint);
    }

    fn adjust_opacity(&mut self, field: ColorField, delta: i32) {
        let paint = if field == ColorField::Fill {
            self.fill
        } else {
            self.stroke
        };
        let color = paint.colors[0].unwrap_or(Color32::BLACK);
        let [r, g, b, a] = color.to_srgba_unmultiplied();
        let a = (i32::from(a) + delta).clamp(0, 255) as u8;
        let mut next = paint;
        next.colors[0] = (a > 0).then(|| Color32::from_rgba_unmultiplied(r, g, b, a));
        self.style(field, next);
    }

    fn cycle_font(&mut self, delta: i32) {
        let mut options: Vec<String> = fonts::FAMILIES
            .iter()
            .map(|font| (*font).to_owned())
            .collect();
        options.extend(
            fonts::CJK_FAMILIES
                .iter()
                .map(|(_, family)| (*family).to_owned()),
        );
        options.extend(
            self.project_fonts
                .options
                .iter()
                .map(|(_, family)| family.clone()),
        );
        if options.is_empty() {
            return;
        }
        let index = options
            .iter()
            .position(|family| family == &self.font)
            .map_or(0, |index| index as i32);
        let next = (index + delta).rem_euclid(options.len() as i32) as usize;
        self.commit_font(&options[next]);
    }

    // --- reshape anchors ---------------------------------------------------------------------

    /// `Ctrl+n` / `Ctrl+p`: walk the unique anchors of the current reshape paths.
    ///
    /// Without `Shift` the walk replaces the anchor selection; with `Shift` it extends it. The
    /// keyboard cursor follows the anchor so the status line and a following `m`/`x` agree with
    /// what the user sees. Selection changes record no undo step.
    fn anchor_step(
        &mut self,
        vim: &mut VimState,
        state: &mut PaintVimState,
        delta: isize,
        extend: bool,
    ) -> bool {
        if self.mode != Tool::Reshape {
            return false;
        }
        let Document::Vector(vector) = &self.document else {
            return false;
        };
        let paths = crate::canvas::reshape_paths(self, vector);
        let mut anchors = Vec::new();
        for path in paths {
            let Some((bez, transform)) = vector.anchors_at(&path) else {
                continue;
            };
            for (index, point) in geometry::unique_anchors(&bez) {
                anchors.push((AnchorRef {
                    path: path.clone(),
                    index,
                }, transform * point));
            }
        }
        if anchors.is_empty() {
            vim.set_message("Paint: no anchors on this path");
            return true;
        }
        let nearest = state.cursor.map_or(0, |cursor| {
            anchors
                .iter()
                .enumerate()
                .min_by(|(_, (_, a)), (_, (_, b))| a.distance(cursor).total_cmp(&b.distance(cursor)))
                .map_or(0, |(index, _)| index)
        });
        let current = self
            .anchors
            .iter()
            .find_map(|anchor| anchors.iter().position(|(candidate, _)| candidate == anchor))
            .unwrap_or(nearest);
        let next = (current as isize + delta).rem_euclid(anchors.len() as isize) as usize;
        let (anchor, point) = &anchors[next];
        if extend {
            if !self.anchors.contains(anchor) {
                self.anchors.push(anchor.clone());
            }
        } else {
            self.anchors = vec![anchor.clone()];
        }
        if let Some(top) = anchor.path.top() {
            self.selection = Selection::Vector(vec![top]);
        }
        state.cursor = Some(*point);
        true
    }

    /// Toggle one anchor in `Editor::anchors` from a focus node. The owning item stays selected so
    /// `m` (move), `x` (delete) and the Curved/Pointed toolbar buttons keep acting on it.
    fn toggle_anchor(
        &mut self,
        state: &mut PaintVimState,
        path: crate::vector::NodePath,
        index: usize,
    ) -> bool {
        let point = match &self.document {
            Document::Vector(vector) => vector
                .anchors_at(&path)
                .and_then(|(bez, transform)| {
                    let element = bez.elements().get(index).copied()?;
                    let point = geometry::endpoint(element)?;
                    Some(transform * point)
                }),
            Document::Bitmap(_) => None,
        };
        let Some(point) = point else {
            return false;
        };
        let anchor = AnchorRef {
            path: path.clone(),
            index,
        };
        if let Some(position) = self.anchors.iter().position(|candidate| *candidate == anchor) {
            self.anchors.remove(position);
        } else {
            self.anchors.push(anchor);
        }
        if let Some(top) = path.top() {
            self.selection = Selection::Vector(vec![top]);
        }
        state.cursor = Some(point);
        true
    }

    // --- colour picker -----------------------------------------------------------------------

    /// Activate one picker focus node. Discrete edits are queued for `toolbar::picker`; text
    /// fields take real egui focus so IME/clipboard keep working.
    fn activate_picker(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        state: &mut PaintVimState,
        key: &str,
        rect: Rect,
    ) {
        use crate::toolbar::{
            PICKER_CHIP_KEY, PICKER_GRADIENT_KEYS, PICKER_HEX_KEY, PICKER_READOUT_KEYS,
            PICKER_SHADE_KEY, PICKER_SLIDER_KEYS, PICKER_STOP_KEYS, PICKER_SWAP_KEY,
            PICKER_SWATCH_KEYS, PickerCommand,
        };
        // Any semantic activation replaces the app-level synthetic click for this node.
        cancel_frame_pointer(vim);
        if let Some(index) = PICKER_GRADIENT_KEYS.iter().position(|candidate| *candidate == key) {
            self.picker_command = Some(PickerCommand::Gradient(match index {
                1 => crate::vector::Gradient::Horizontal,
                2 => crate::vector::Gradient::Vertical,
                3 => crate::vector::Gradient::Radial,
                _ => crate::vector::Gradient::Solid,
            }));
            ctx.request_repaint();
            return;
        }
        if let Some(index) = PICKER_STOP_KEYS.iter().position(|candidate| *candidate == key) {
            self.picker_command = Some(PickerCommand::SelectStop(index));
            ctx.request_repaint();
            return;
        }
        if key == PICKER_SWAP_KEY {
            self.picker_command = Some(PickerCommand::Swap);
        } else if key == PICKER_SWATCH_KEYS[0] {
            self.picker_command = Some(PickerCommand::Clear);
        } else if key == PICKER_SWATCH_KEYS[1] {
            self.picker_command = Some(PickerCommand::Eyedropper);
        } else if key == PICKER_SHADE_KEY {
            // Enter on the shade handle nudges saturation one step; h/l and j/k do the rest.
            self.picker_command = Some(PickerCommand::Shade { dx: 1, dy: 0 });
        } else if let Some(channel) =
            PICKER_SLIDER_KEYS.iter().position(|candidate| *candidate == key)
        {
            self.picker_command = Some(PickerCommand::Adjust { channel, delta: 1 });
        } else if key == PICKER_CHIP_KEY {
            // The native egui colour chip popup has no focus graph of its own; open it with
            // the shared keyboard pointer (the universal fallback).
            queue_frame_click(vim, rect.center());
            return;
        } else if key == PICKER_HEX_KEY {
            if let Some(focus) = self.picker_focus {
                self.focus_picker_text(ctx, vim, state, focus.hex_id);
            }
            return;
        } else if let Some(index) =
            PICKER_READOUT_KEYS.iter().position(|candidate| *candidate == key)
        {
            if let Some(focus) = self.picker_focus {
                self.focus_picker_text(ctx, vim, state, focus.readout_ids[index]);
            }
            return;
        } else {
            return;
        }
        ctx.request_repaint();
    }

    fn focus_picker_text(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        state: &mut PaintVimState,
        id: egui::Id,
    ) {
        vim.mode = Mode::Insert;
        vim.insert_focus = Some(id);
        ctx.memory_mut(|memory| memory.request_focus(id));
        state.focus_engaged = false;
    }

    // --- keyboard pointer --------------------------------------------------------------------

    /// `gp`: enter the shared keyboard pointer at the focused control or the canvas cursor.
    fn enter_pointer(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        state: &mut PaintVimState,
        canvas: Option<Rect>,
    ) {
        let pos = vim
            .focus
            .active()
            .map(|node| node.rect.center())
            .or_else(|| {
                let canvas = canvas.or_else(|| canvas_rect(ctx))?;
                let cursor = state.cursor?;
                Some(screen_of(canvas, self.view, cursor))
            })
            .or(vim.last_pointer_pos)
            .unwrap_or_else(|| ctx.content_rect().center());
        vim.pointer.enter(pos);
        vim.mode = Mode::Pointer;
        state.focus_engaged = false;
        vim.set_message("Pointer - hjkl move, Enter click, Space drag");
        ctx.request_repaint();
    }

    #[allow(clippy::too_many_arguments)]
    fn move_cursor(
        &mut self,
        state: &mut PaintVimState,
        dx: i8,
        dy: i8,
        shift: bool,
        ctrl: bool,
        modifiers: Modifiers,
        canvas: Option<Rect>,
    ) {
        let step = if shift {
            STEP_SHIFT
        } else if ctrl {
            STEP_CTRL
        } else {
            STEP
        };
        let mut point = state.cursor.unwrap_or(self.view.center);
        point += Vec2::new(f64::from(dx) * step, f64::from(dy) * step);
        let limit = self.cursor_bounds(canvas);
        point = Point::new(
            point.x.clamp(limit.x0, limit.x1),
            point.y.clamp(limit.y0, limit.y1),
        );

        if state.move_mode {
            self.vim_nudge(Vec2::new(f64::from(dx) * step, f64::from(dy) * step), limit);
            if let Some(next) = self.selection_bounds() {
                point = next.center();
            }
        } else if state.visual {
            self.update_visual(state, point, canvas);
        } else if self.gesture.is_some() {
            let screen = canvas
                .map(|canvas| screen_of(canvas, self.view, point))
                .unwrap_or(Pos2::ZERO);
            self.update_gesture(point, screen, modifiers);
        }

        state.cursor = Some(point);
        self.ensure_cursor_visible(state, canvas);
    }

    fn jump_corner(&mut self, state: &mut PaintVimState, far: bool, canvas: Option<Rect>) {
        let bounds = self
            .artwork_bounds()
            .or_else(|| self.selection_bounds())
            .unwrap_or(self.board);
        let point = if far {
            Point::new(bounds.x1, bounds.y1)
        } else {
            Point::new(bounds.x0, bounds.y0)
        };
        state.cursor = Some(point);
        if state.visual {
            self.update_visual(state, point, canvas);
        }
        self.ensure_cursor_visible(state, canvas);
    }

    fn start_visual(&mut self, vim: &mut VimState, state: &mut PaintVimState) {
        let Some(cursor) = state.cursor else {
            return;
        };
        self.commit_text();
        self.commit_floating();
        state.saved_selection = Some(self.selection.clone());
        self.clear_selection();
        state.visual = true;
        state.visual_anchor = Some(cursor);
        self.begin(
            cursor,
            GestureKind::Marquee {
                end: cursor,
                extend: false,
            },
        );
        vim.mode = Mode::Visual;
    }

    fn update_visual(&mut self, state: &mut PaintVimState, point: Point, canvas: Option<Rect>) {
        let Some(anchor) = state.visual_anchor else {
            return;
        };
        let screen = canvas
            .map(|canvas| screen_of(canvas, self.view, point))
            .unwrap_or(Pos2::ZERO);
        self.update_gesture(point, screen, Modifiers::NONE);
        // Marquee selection is only computed on pointer-up in the mouse flow. For keyboard visual
        // mode the selection must be visible while the cursor moves, so finalise and restart the
        // marquee with the same anchor (the document is unchanged, so this records no undo step).
        self.end_gesture();
        self.begin(
            anchor,
            GestureKind::Marquee {
                end: point,
                extend: false,
            },
        );
    }

    fn commit_visual(
        &mut self,
        vim: &mut VimState,
        state: &mut PaintVimState,
        canvas: Option<Rect>,
    ) {
        if self.gesture.is_some() {
            self.end_gesture();
        }
        state.visual = false;
        state.visual_anchor = None;
        state.saved_selection = None;
        vim.mode = Mode::Normal;
        self.sync_cursor_to_selection(state);
        self.ensure_cursor_visible(state, canvas);
    }

    fn cancel_visual(&mut self, vim: &mut VimState, state: &mut PaintVimState) {
        self.cancel();
        if let Some(selection) = state.saved_selection.take() {
            self.selection = selection;
        }
        state.visual = false;
        state.visual_anchor = None;
        vim.mode = Mode::Normal;
    }

    fn select_all_keyboard(
        &mut self,
        vim: &mut VimState,
        state: &mut PaintVimState,
        canvas: Option<Rect>,
    ) {
        self.commit_visual(vim, state, canvas);
        self.select_all();
        self.sync_cursor_to_selection(state);
        self.ensure_cursor_visible(state, canvas);
    }

    fn toggle_move(&mut self, vim: &mut VimState, state: &mut PaintVimState, canvas: Option<Rect>) {
        if state.move_mode {
            state.move_mode = false;
            return;
        }
        if self.selection_bounds().is_none() && self.anchors.is_empty() {
            vim.set_message("Paint: select something first");
            return;
        }
        state.move_mode = true;
        self.sync_cursor_to_selection(state);
        self.ensure_cursor_visible(state, canvas);
    }

    fn duplicate(&mut self, vim: &mut VimState) -> bool {
        if self.selection.is_empty() && self.anchors.is_empty() {
            vim.set_message("Paint: nothing selected");
            return true;
        }
        self.action(Action::Copy);
        self.action(Action::Paste);
        true
    }

    fn delete_selection(&mut self, vim: &mut VimState) -> bool {
        if self.selection.is_empty() && self.anchors.is_empty() {
            vim.set_message("Paint: nothing selected");
            return true;
        }
        self.action(Action::Delete);
        true
    }

    fn flip(&mut self, _vim: &mut VimState, horizontal: bool) -> bool {
        self.action(Action::Flip(horizontal));
        true
    }

    fn scale_selection(&mut self, vim: &mut VimState, factor: f64) -> bool {
        if !self.vim_scale(factor) {
            vim.set_message("Paint: select something first");
            return true;
        }
        true
    }

    fn rotate_selection(&mut self, vim: &mut VimState, radians: f64) -> bool {
        if !self.vim_rotate(radians) {
            vim.set_message("Paint: select something first");
            return true;
        }
        true
    }

    fn activate_at_cursor(
        &mut self,
        vim: &mut VimState,
        state: &mut PaintVimState,
        space: bool,
    ) -> bool {
        let Some(cursor) = state.cursor else {
            return false;
        };
        if state.move_mode {
            state.move_mode = false;
            return true;
        }
        if self.gesture.is_some() {
            self.end_gesture();
            return true;
        }
        if self.eyedropper.is_some() {
            self.sample(cursor);
            return true;
        }

        let drawing = matches!(
            self.mode,
            Tool::Brush | Tool::Eraser | Tool::Line | Tool::Oval | Tool::Rectangle
        );
        if drawing {
            if space {
                // Space starts a continuous stroke; moving the cursor extends it.
                self.begin_stroke(cursor);
                return true;
            }
            if matches!(self.mode, Tool::Brush | Tool::Eraser) {
                // Enter draws a dot for the brush/eraser; line/shape tools start a stroke so the
                // user can move the cursor and press Enter again to finish it.
                self.begin_stroke(cursor);
                self.end_gesture();
            } else {
                self.begin_stroke(cursor);
            }
            return true;
        }

        match self.mode {
            Tool::Fill => {
                if self.document.is_bitmap() {
                    self.begin_bit_fill(cursor, false);
                    self.end_gesture();
                } else {
                    self.fill_at(cursor, false);
                }
                true
            }
            Tool::Text => {
                self.begin_text(cursor);
                if self.text.is_some() {
                    state.text_session = true;
                    vim.mode = Mode::Insert;
                }
                true
            }
            Tool::Select => {
                if let Some(item) = self.hit(cursor) {
                    self.commit_floating();
                    self.select_hit(item, false);
                } else {
                    self.commit_floating();
                    self.clear_selection();
                }
                true
            }
            Tool::Reshape => {
                if let Some(leaf) = self.hit_leaf(cursor) {
                    self.commit_floating();
                    self.reshape_target = Some(leaf.clone());
                    if let Some(top) = leaf.top() {
                        self.select_hit(top, false);
                    }
                } else if let Some(item) = self.hit(cursor) {
                    self.commit_floating();
                    self.select_hit(item, false);
                } else {
                    self.commit_floating();
                    self.anchors.clear();
                    self.reshape_target = None;
                    self.clear_selection();
                }
                true
            }
            _ => false,
        }
    }

    fn begin_stroke(&mut self, world: Point) {
        self.commit_text();
        self.commit_floating();
        if self.mode != Tool::Eraser || self.document.is_bitmap() {
            self.clear_selection();
        }
        let line_start_hit = if self.mode == Tool::Line {
            // scratch-paint containers/line-mode.jsx:21-23 (SNAP_TOLERANCE = 6)
            if let Document::Vector(vector) = &self.document {
                vector.snap_endpoint(world, 6.0 / self.view.zoom, None)
            } else {
                None
            }
        } else {
            None
        };
        let start = line_start_hit.map_or(world, |hit| hit.point);
        let mask_len =
            if self.document.is_bitmap() && matches!(self.mode, Tool::Brush | Tool::Eraser) {
                (self.board.width() as usize) * (self.board.height() as usize)
            } else {
                0
            };
        self.begin(
            start,
            GestureKind::Paint {
                points: vec![start],
                current: start,
                constrain: false,
                centered: false,
                line_start_hit,
                last_bitmap_point: start,
                stroke_mask: vec![0; mask_len],
            },
        );
    }

    fn sync_cursor_to_selection(&mut self, state: &mut PaintVimState) {
        if let Some(bounds) = self.selection_bounds() {
            state.cursor = Some(bounds.center());
        }
    }

    fn ensure_cursor_visible(&mut self, state: &PaintVimState, canvas: Option<Rect>) {
        let (Some(cursor), Some(canvas)) = (state.cursor, canvas) else {
            return;
        };
        let screen = screen_of(canvas, self.view, cursor);
        let margin = VIEW_MARGIN
            .min(canvas.width() * 0.25)
            .min(canvas.height() * 0.25);
        let inner = canvas.shrink(margin);
        let mut push = egui::Vec2::ZERO;
        if screen.x < inner.left() {
            push.x = screen.x - inner.left();
        } else if screen.x > inner.right() {
            push.x = screen.x - inner.right();
        }
        if screen.y < inner.top() {
            push.y = screen.y - inner.top();
        } else if screen.y > inner.bottom() {
            push.y = screen.y - inner.bottom();
        }
        if push != egui::Vec2::ZERO {
            self.view.center += Vec2::new(f64::from(push.x), f64::from(push.y)) / self.view.zoom;
        }
    }

    fn pan_by(&mut self, state: &mut PaintVimState, canvas: Option<Rect>, fraction: Vec2) {
        let canvas = canvas
            .unwrap_or_else(|| egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(960.0, 720.0)));
        let delta = Vec2::new(
            f64::from(canvas.width()) * fraction.x,
            f64::from(canvas.height()) * fraction.y,
        ) / self.view.zoom;
        self.view.center += delta;
        // Keep the keyboard cursor at the same screen position while panning so the next
        // scroll-into-view pass does not undo the pan.
        if let Some(cursor) = &mut state.cursor {
            *cursor += delta;
        }
    }

    fn zoom_around(&mut self, state: &PaintVimState, factor: f64) {
        let anchor = state.cursor.unwrap_or(self.view.center);
        self.zoom_at(anchor, factor);
    }

    fn zoom_at(&mut self, anchor: Point, factor: f64) {
        let next = (self.view.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if (next - self.view.zoom).abs() < f64::EPSILON {
            return;
        }
        self.view.center = anchor - (anchor - self.view.center) * (self.view.zoom / next);
        self.view.zoom = next;
    }

    fn fit_artwork(&mut self, canvas: Rect) {
        let bounds = self
            .artwork_bounds()
            .or_else(|| self.selection_bounds())
            .unwrap_or(self.board);
        if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
            return;
        }
        let ratio = (DEFAULT_ZOOM
            * FIT_PADDING
            * (bounds.width() / f64::from(canvas.width()))
                .max(bounds.height() / f64::from(canvas.height())))
        .clamp(FIT_MIN_RATIO, 1.0);
        self.view.zoom = if ratio < 1.0 {
            DEFAULT_ZOOM / ratio
        } else {
            DEFAULT_ZOOM
        };
        self.view.center = bounds.center();
    }

    fn update_status(&self, vim: &mut VimState, state: &PaintVimState) {
        let tool = tool_label(self.mode);
        let cursor = state.cursor.unwrap_or(self.view.center);
        let mut status = format!(
            "paint: {}  {},{}",
            tool,
            cursor.x.round() as i64,
            cursor.y.round() as i64
        );
        if self.eyedropper.is_some() {
            status.push_str("  eyedropper");
        }
        if state.move_mode {
            status.push_str("  MOVE");
        }
        if state.visual {
            status.push_str("  VISUAL");
        }
        if state.focus_engaged {
            match vim.focus.active() {
                Some(node) => {
                    status.push_str("  | focus: ");
                    status.push_str(&node.label);
                    if active_focus_key(vim).is_some_and(adjustable_property) {
                        status.push_str(" [h/l]");
                    }
                }
                None => status.push_str("  | focus: none"),
            }
        }
        vim.status = status;
    }

    fn paint_cursor(&self, ctx: &Context, vim: &VimState, state: &PaintVimState, theme: &Theme) {
        let (Some(cursor), Some(canvas)) = (state.cursor, canvas_rect(ctx)) else {
            return;
        };
        if !vim.enabled || vim.scope != Scope::Paint {
            return;
        }
        let screen = screen_of(canvas, self.view, cursor);
        if !canvas.expand(8.0).contains(screen) {
            return;
        }
        let painter = ctx.layer_painter(LayerId::new(
            LayerOrder::Foreground,
            egui::Id::unique("rw-paint-vim-cursor"),
        ));
        let accent = if state.move_mode || state.visual {
            theme.looks_secondary
        } else {
            theme.text_primary
        };
        let halo = Color32::WHITE;
        let center = pos2(screen.x.round() + 0.5, screen.y.round() + 0.5);
        // A small crosshair with a contrasting halo stays visible on both light and dark costumes.
        for (color, width, radius) in [(halo, 3.0, 5.0), (accent, 1.5, 4.0)] {
            painter.circle_stroke(center, radius, Stroke::new(width, color));
            painter.line_segment(
                [center - vec2(radius + 3.0, 0.0), center - vec2(radius, 0.0)],
                Stroke::new(width, color),
            );
            painter.line_segment(
                [center + vec2(radius, 0.0), center + vec2(radius + 3.0, 0.0)],
                Stroke::new(width, color),
            );
            painter.line_segment(
                [center - vec2(0.0, radius + 3.0), center - vec2(0.0, radius)],
                Stroke::new(width, color),
            );
            painter.line_segment(
                [center + vec2(0.0, radius), center + vec2(0.0, radius + 3.0)],
                Stroke::new(width, color),
            );
        }
    }
}

/// Crate-level access to the paint key reference (the same table as [`Editor::vim_help`]).
pub fn vim_help() -> &'static [(&'static str, &'static str)] {
    Editor::vim_help()
}

fn active_focus_key(vim: &VimState) -> Option<&str> {
    match vim.focus.active_id()? {
        FocusId::Item { key, .. } => Some(key.as_str()),
        FocusId::Scope(_) => None,
    }
}

/// Drop the synthetic pointer click the app-level Enter/Space handler queued for the active node.
///
/// `vim::dispatch` runs before the paint adapter and falls back to `pointer::click_at` for every
/// non-chrome focus node. When paint handles the key itself (tool, action, property, anchor,
/// picker, menu row) that click would run the command twice, so remove it first.
fn cancel_frame_pointer(vim: &mut VimState) {
    if vim.mode == Mode::Pointer {
        return;
    }
    vim.pointer.pending.clear();
    if vim.pointer.down {
        vim.pointer.down = false;
    }
    vim.pointer.visible = false;
}

/// Click a rect through the shared keyboard pointer. Used only where the widget lives outside this
/// crate (`rw-addons`) or owns a pointer-only egui popup (the native colour chip).
fn queue_frame_click(vim: &mut VimState, pos: Pos2) {
    vim.pointer.enter(pos);
    vim.pointer.click();
    // The host injects the queued events before the next pass; hide the crosshair again so a
    // one-shot activation does not leave the pointer parked on screen.
    if vim.mode != Mode::Pointer {
        vim.pointer.visible = false;
    }
}

/// Tab order restricted to paint nodes, so focus never wanders into another surface's controls.
///
/// `current` is the paint node focus was on before the app-level Tab handler moved the global
/// order; falling back to the active id keeps the function usable from tests and one-shot calls.
fn move_focus_order(vim: &mut VimState, backwards: bool, current: Option<&str>) -> bool {
    let ids: Vec<FocusId> = vim
        .focus
        .nodes()
        .iter()
        .filter(|node| node.enabled && node.id.scope() == Scope::Paint)
        .map(|node| node.id.clone())
        .collect();
    if ids.is_empty() {
        return false;
    }
    let current = current
        .and_then(|key| {
            ids.iter().position(|id| {
                matches!(id, FocusId::Item { key: id_key, .. } if id_key == key)
            })
        })
        .or_else(|| {
            vim.focus
                .active_id()
                .and_then(|active| ids.iter().position(|id| id == active))
        });
    let next = match current {
        Some(index) => {
            let len = ids.len() as isize;
            (index as isize + if backwards { -1 } else { 1 }).rem_euclid(len) as usize
        }
        None if backwards => ids.len() - 1,
        None => 0,
    };
    vim.focus.focus(ids[next].clone());
    true
}

fn adjustable_property(key: &str) -> bool {
    matches!(
        key,
        "prop:fill"
            | "prop:stroke"
            | "prop:fill-opacity"
            | "prop:stroke-opacity"
            | "prop:outline-width"
            | "prop:brush-size"
            | "prop:filled"
            | "prop:outlined"
            | "prop:font"
    ) || crate::toolbar::PICKER_SLIDER_KEYS.contains(&key)
        || crate::toolbar::PICKER_GRADIENT_KEYS.contains(&key)
        || key == crate::toolbar::PICKER_SWAP_KEY
}

#[cfg(test)]
mod tests {
    use super::*;
    use rw_vim::VimSettings;

    fn enabled_vim() -> VimState {
        VimState {
            enabled: true,
            settings: VimSettings::default().with_enabled(true),
            scope: Scope::Paint,
            ..VimState::default()
        }
    }

    fn key(key: Key, modifiers: Modifiers) -> VimKey {
        VimKey::from_key(key, modifiers, false)
    }

    fn editor() -> Editor {
        Editor::default()
    }

    fn cursor(ctx: &Context) -> Point {
        ctx.data(|data| data.get_temp::<PaintVimState>(state_id()))
            .and_then(|state| state.cursor)
            .expect("cursor")
    }

    #[test]
    fn tool_keys_select_the_toolbar_modes() {
        let ctx = Context::default();
        let mut editor = editor();
        let mut vim = enabled_vim();
        for (code, mode) in [
            (Key::S, Tool::Select),
            (Key::A, Tool::Reshape),
            (Key::B, Tool::Brush),
            (Key::E, Tool::Eraser),
            (Key::F, Tool::Fill),
            (Key::T, Tool::Text),
            (Key::N, Tool::Line),
            (Key::C, Tool::Oval),
            (Key::R, Tool::Rectangle),
        ] {
            vim.keys = vec![key(code, Modifiers::NONE)];
            assert!(editor.vim_input(
                &ctx,
                &mut vim,
                &AppState::default(),
                &mut rw_bridge::NullRuntime::default(),
                &Theme::default()
            ));
            assert_eq!(editor.mode, mode, "{code:?}");
        }
    }

    #[test]
    fn cursor_moves_in_image_space_with_modifier_steps() {
        let ctx = Context::default();
        let mut editor = editor();
        let mut vim = enabled_vim();
        vim.keys = vec![key(Key::L, Modifiers::NONE)];
        editor.vim_input(
            &ctx,
            &mut vim,
            &AppState::default(),
            &mut rw_bridge::NullRuntime::default(),
            &Theme::default(),
        );
        let start = cursor(&ctx);
        vim.keys = vec![key(Key::L, Modifiers::SHIFT)];
        editor.vim_input(
            &ctx,
            &mut vim,
            &AppState::default(),
            &mut rw_bridge::NullRuntime::default(),
            &Theme::default(),
        );
        let shifted = cursor(&ctx);
        assert!((shifted.x - start.x - 10.0).abs() < 1e-6);
        vim.keys = vec![key(Key::L, Modifiers::CTRL)];
        editor.vim_input(
            &ctx,
            &mut vim,
            &AppState::default(),
            &mut rw_bridge::NullRuntime::default(),
            &Theme::default(),
        );
        let ctrl = cursor(&ctx);
        assert!((ctrl.x - shifted.x - 1.0).abs() < 1e-6);
    }

    #[test]
    fn vim_help_documents_the_core_bindings() {
        let help = Editor::vim_help();
        assert!(help.iter().any(|(_, body)| body.contains("hjkl")));
        assert!(help.iter().any(|(_, body)| body.contains("zz")));
        assert!(help.iter().any(|(_, body)| body.contains("undo")));
    }

    #[test]
    fn focus_registration_collects_paint_controls() {
        let ctx = Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(20.0, 20.0));
        begin_paint_frame(&ctx);
        note_focus(&ctx, "tool:brush", rect, FocusKind::Tab, "Brush", true);
        note_focus(&ctx, "prop:fill", rect, FocusKind::Range, "Fill", true);
        let mut vim = enabled_vim();
        Editor::default().vim_focus(&ctx, &mut vim);
        assert_eq!(vim.focus.nodes().len(), 2);
        assert!(
            vim.focus
                .nodes()
                .iter()
                .any(|node| node.id == FocusId::item(Scope::Paint, "tool:brush"))
        );
        // A second call must not duplicate nodes.
        Editor::default().vim_focus(&ctx, &mut vim);
        assert_eq!(vim.focus.nodes().len(), 2);
    }

    #[test]
    fn disabled_vim_registers_no_paint_focus() {
        let ctx = Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(20.0, 20.0));
        begin_paint_frame(&ctx);
        note_focus(&ctx, "tool:brush", rect, FocusKind::Tab, "Brush", true);
        let mut vim = VimState::default();
        Editor::default().vim_focus(&ctx, &mut vim);
        assert!(vim.focus.nodes().is_empty());
    }

    #[test]
    fn g_and_shift_g_jump_to_artwork_corners() {
        let ctx = Context::default();
        let mut editor = editor();
        let mut vim = enabled_vim();
        vim.keys = vec![key(Key::G, Modifiers::NONE)];
        editor.vim_input(
            &ctx,
            &mut vim,
            &AppState::default(),
            &mut rw_bridge::NullRuntime::default(),
            &Theme::default(),
        );
        let top_left = cursor(&ctx);
        assert!(top_left.x.abs() < 1e-6 && top_left.y.abs() < 1e-6);
        vim.keys = vec![key(Key::G, Modifiers::SHIFT)];
        editor.vim_input(
            &ctx,
            &mut vim,
            &AppState::default(),
            &mut rw_bridge::NullRuntime::default(),
            &Theme::default(),
        );
        let bottom_right = cursor(&ctx);
        assert!((bottom_right.x - editor.board.x1).abs() < 1e-6);
        assert!((bottom_right.y - editor.board.y1).abs() < 1e-6);
    }

    #[test]
    fn focus_adjusts_the_active_property() {
        let ctx = Context::default();
        let mut editor = editor();
        let mut vim = enabled_vim();
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(20.0, 20.0));
        vim.focus.register(FocusNode::new(
            FocusId::item(Scope::Paint, "prop:brush-size"),
            rect,
            FocusKind::Range,
            "Brush",
            0,
        ));
        vim.focus
            .focus(FocusId::item(Scope::Paint, "prop:brush-size"));
        let start = editor.vector_brush;
        vim.keys = vec![key(Key::L, Modifiers::NONE)];
        // Focus navigation is only engaged through Tab; simulate the engaged state.
        let mut state = take_state(&ctx);
        state.focus_engaged = true;
        put_state(&ctx, state);
        editor.vim_input(
            &ctx,
            &mut vim,
            &AppState::default(),
            &mut rw_bridge::NullRuntime::default(),
            &Theme::default(),
        );
        assert!(editor.vector_brush > start);
    }

    #[test]
    fn enter_activates_the_focused_tool_and_returns_to_canvas() {
        let ctx = Context::default();
        let mut editor = editor();
        let mut vim = enabled_vim();
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(20.0, 20.0));
        vim.focus.register(FocusNode::new(
            FocusId::item(Scope::Paint, "tool:brush"),
            rect,
            FocusKind::Tab,
            "Brush",
            0,
        ));
        vim.focus.focus(FocusId::item(Scope::Paint, "tool:brush"));
        let mut state = take_state(&ctx);
        state.focus_engaged = true;
        put_state(&ctx, state);
        vim.keys = vec![key(Key::Enter, Modifiers::NONE)];
        editor.vim_input(
            &ctx,
            &mut vim,
            &AppState::default(),
            &mut rw_bridge::NullRuntime::default(),
            &Theme::default(),
        );
        assert_eq!(editor.mode, Tool::Brush);
        assert!(!take_state(&ctx).focus_engaged);
    }

    // --- reshape anchor / picker / addon / overflow coverage --------------------------------

    use crate::{
        editor::AnchorRef,
        toolbar::{PickerCommand, PickerFocus},
        vector::{Gradient, NodePath, Vector},
    };
    use rw_vim::PointerEvent;

    fn vector_editor() -> Editor {
        let mut editor = editor();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path d="M10 10 L50 10 L50 50 Z" fill="#ff0000"/><path d="M60 60 L90 60 L90 90 Z" fill="#00ff00"/></svg>"##;
        let vector =
            Vector::import(svg, Point::new(50.0, 50.0), editor.board).expect("vector import");
        editor.document = Document::Vector(vector);
        editor.invalidate();
        editor.mode = Tool::Reshape;
        editor.selection = Selection::Vector(vec![0]);
        editor.reshape_target = Some(NodePath(vec![0]));
        editor
    }

    fn engage(vim: &mut VimState, ctx: &Context, key: &str, rect: Rect, kind: FocusKind) {
        vim.focus.register(FocusNode::new(
            FocusId::item(Scope::Paint, key),
            rect,
            kind,
            key,
            0,
        ));
        vim.focus.focus(FocusId::item(Scope::Paint, key));
        let mut state = take_state(ctx);
        state.focus_engaged = true;
        put_state(ctx, state);
    }

    fn run(editor: &mut Editor, ctx: &Context, vim: &mut VimState, keys: Vec<VimKey>) -> bool {
        vim.keys = keys;
        editor.vim_input(
            ctx,
            vim,
            &AppState::default(),
            &mut rw_bridge::NullRuntime::default(),
            &Theme::default(),
        )
    }

    #[test]
    fn enter_on_an_anchor_focus_node_toggles_it_without_an_undo_step() {
        let ctx = Context::default();
        let mut editor = vector_editor();
        let mut vim = enabled_vim();
        let path = NodePath(vec![0]);
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(20.0, 20.0));
        engage(
            &mut vim,
            &ctx,
            &anchor_focus_key(&path, 1),
            rect,
            FocusKind::Custom,
        );
        let undo = editor.undo_depth();
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::Enter, Modifiers::NONE)]
        ));
        assert_eq!(
            editor.anchors,
            vec![AnchorRef {
                path: path.clone(),
                index: 1
            }]
        );
        assert_eq!(editor.undo_depth(), undo, "selection must not record undo");
        // Enter again on the same node deselects it again.
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::Enter, Modifiers::NONE)]
        ));
        assert!(editor.anchors.is_empty());
    }

    #[test]
    fn ctrl_n_walks_anchors_and_move_mode_records_one_step_per_nudge() {
        let ctx = Context::default();
        let mut editor = vector_editor();
        let mut vim = enabled_vim();
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::N, Modifiers::CTRL)]
        ));
        assert_eq!(editor.anchors.len(), 1, "Ctrl+n selects one anchor");
        let start = editor.anchors.clone();
        // `m` enters move mode, `l` nudges the selected anchor by one image pixel.
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![
                key(Key::M, Modifiers::NONE),
                key(Key::L, Modifiers::NONE)
            ]
        ));
        assert_eq!(editor.anchors, start);
        assert!(take_state(&ctx).move_mode);
        assert_eq!(editor.undo_depth(), 1, "one nudge, one undo step");
        // Ctrl+n again moves to the next anchor.
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::N, Modifiers::CTRL)]
        ));
        assert_ne!(editor.anchors, start);
    }

    #[test]
    fn ctrl_shift_c_and_p_curve_the_selected_anchors() {
        let ctx = Context::default();
        let mut editor = vector_editor();
        let mut vim = enabled_vim();
        run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::N, Modifiers::CTRL)],
        );
        let undo = editor.undo_depth();
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::C, Modifiers::CTRL | Modifiers::SHIFT)]
        ));
        assert_eq!(editor.undo_depth(), undo + 1);
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::P, Modifiers::CTRL | Modifiers::SHIFT)]
        ));
        assert_eq!(editor.undo_depth(), undo + 2);
    }

    #[test]
    fn picker_focus_nodes_queue_commands_for_the_picker() {
        let ctx = Context::default();
        let mut editor = editor();
        let mut vim = enabled_vim();
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(40.0, 20.0));
        engage(
            &mut vim,
            &ctx,
            crate::toolbar::PICKER_GRADIENT_KEYS[1],
            rect,
            FocusKind::Toggle,
        );
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::Enter, Modifiers::NONE)]
        ));
        assert_eq!(
            editor.picker_command,
            Some(PickerCommand::Gradient(Gradient::Horizontal))
        );
        editor.picker_command = None;
        // `h`/`l` adjust the focused numeric slider.
        let mut vim = enabled_vim();
        engage(
            &mut vim,
            &ctx,
            crate::toolbar::PICKER_SLIDER_KEYS[0],
            rect,
            FocusKind::Range,
        );
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::L, Modifiers::SHIFT)]
        ));
        assert_eq!(
            editor.picker_command,
            Some(PickerCommand::Adjust {
                channel: 0,
                delta: 5
            })
        );
        // Enter on a slider steps it by one percent.
        editor.picker_command = None;
        let mut vim = enabled_vim();
        engage(
            &mut vim,
            &ctx,
            crate::toolbar::PICKER_SLIDER_KEYS[1],
            rect,
            FocusKind::Range,
        );
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::Enter, Modifiers::NONE)]
        ));
        assert_eq!(
            editor.picker_command,
            Some(PickerCommand::Adjust {
                channel: 1,
                delta: 1
            })
        );
    }

    #[test]
    fn escape_closes_the_open_picker_before_clearing_the_selection() {
        let ctx = Context::default();
        let mut editor = editor();
        let mut vim = enabled_vim();
        let popup_id = egui::Id::unique("test-picker-popup");
        egui::Popup::open_id(&ctx, popup_id);
        editor.picker_focus = Some(PickerFocus {
            field: ColorField::Fill,
            popup_id,
            hex_id: egui::Id::NULL,
            readout_ids: [egui::Id::NULL; 4],
        });
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::Escape, Modifiers::NONE)]
        ));
        assert!(!egui::Popup::is_id_open(&ctx, popup_id));
        assert!(editor.picker_focus.is_none());
    }

    #[test]
    fn addon_focus_activation_clicks_the_real_widget_once() {
        let ctx = Context::default();
        let mut editor = editor();
        let mut vim = enabled_vim();
        let rect = Rect::from_min_size(pos2(100.0, 50.0), egui::vec2(33.0, 33.0));
        engage(
            &mut vim,
            &ctx,
            "addon:snap-toggle",
            rect,
            FocusKind::Toggle,
        );
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::Enter, Modifiers::NONE)]
        ));
        let clicks: Vec<_> = vim
            .pointer
            .pending
            .iter()
            .filter(|event| matches!(event, PointerEvent::Button { .. }))
            .collect();
        assert_eq!(clicks.len(), 2, "one press and one release");
        assert!(matches!(
            clicks[0],
            PointerEvent::Button {
                pos,
                pressed: true,
                ..
            } if *pos == rect.center()
        ));
        assert!(!vim.pointer.visible);
    }

    #[test]
    fn more_menu_opens_and_runs_the_focused_row() {
        let ctx = Context::default();
        let mut editor = vector_editor();
        let mut vim = enabled_vim();
        let popup_id = egui::Id::unique("test-more-popup");
        editor.more_popup = Some(popup_id);
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(65.0, 32.0));
        engage(&mut vim, &ctx, "action:more", rect, FocusKind::Button);
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::Enter, Modifiers::NONE)]
        ));
        assert!(egui::Popup::is_id_open(&ctx, popup_id));
        let undo = editor.undo_depth();
        let mut vim = enabled_vim();
        engage(&mut vim, &ctx, "more:front", rect, FocusKind::MenuItem);
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::Enter, Modifiers::NONE)]
        ));
        assert_eq!(editor.undo_depth(), undo + 1);
        assert!(!egui::Popup::is_id_open(&ctx, popup_id));
    }

    #[test]
    fn gp_enters_the_shared_keyboard_pointer() {
        let ctx = Context::default();
        let mut editor = editor();
        let mut vim = enabled_vim();
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![
                key(Key::G, Modifiers::NONE),
                key(Key::P, Modifiers::NONE)
            ]
        ));
        assert_eq!(vim.mode, Mode::Pointer);
        assert!(vim.pointer.visible);
    }

    /// Draw the paint toolbar + canvas into a headless context. Used to verify that focus
    /// registration happens in the real draw code (picker popup and reshape anchors).
    fn draw_paint(editor: &mut Editor, ctx: &Context, width: f32) {
        crate::vim::begin_paint_frame(ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 720.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            crate::toolbar::show(editor, ui, &Theme::default(), None);
        });
        output.textures_delta.clear();
    }

    #[test]
    fn reshape_canvas_registers_anchor_focus_nodes() {
        let ctx = Context::default();
        let mut editor = vector_editor();
        draw_paint(&mut editor, &ctx, 1280.0);
        let mut vim = enabled_vim();
        editor.vim_focus(&ctx, &mut vim);
        let path = NodePath(vec![0]);
        assert!(
            vim.focus
                .nodes()
                .iter()
                .any(|node| node.id == FocusId::item(Scope::Paint, anchor_focus_key(&path, 1))),
            "anchor focus node missing: {:?}",
            vim.focus
                .nodes()
                .iter()
                .map(|node| node.id.clone())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn drawing_the_picker_registers_its_controls_and_applies_a_command() {
        let ctx = Context::default();
        let mut editor = editor();
        editor.open_picker_once = Some(ColorField::Fill);
        editor.picker_command = Some(PickerCommand::Gradient(Gradient::Horizontal));
        draw_paint(&mut editor, &ctx, 1280.0);
        assert!(editor.picker_focus.is_some(), "keyboard picker did not stay open");
        assert_eq!(editor.fill.gradient, Gradient::Horizontal);
        // A second frame: the popup must still be open and apply the queued slider command.
        let before = editor.fill.colors[0];
        editor.picker_command = Some(PickerCommand::Adjust {
            channel: 0,
            delta: 10,
        });
        draw_paint(&mut editor, &ctx, 1280.0);
        assert!(
            editor.picker_focus.is_some(),
            "picker closed between frames"
        );
        assert_ne!(editor.fill.colors[0], before, "hue command was not applied");

        let mut vim = enabled_vim();
        editor.vim_focus(&ctx, &mut vim);
        for key in [
            crate::toolbar::PICKER_GRADIENT_KEYS[0],
            crate::toolbar::PICKER_SLIDER_KEYS[0],
            crate::toolbar::PICKER_HEX_KEY,
            crate::toolbar::PICKER_SWATCH_KEYS[1],
        ] {
            assert!(
                vim.focus
                    .nodes()
                    .iter()
                    .any(|node| node.id == FocusId::item(Scope::Paint, key)),
                "picker focus node missing: {key}"
            );
        }
    }

    #[test]
    fn tab_advances_from_the_previous_paint_node_despite_the_app_handler() {
        let ctx = Context::default();
        let mut editor = editor();
        let mut vim = enabled_vim();
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(20.0, 20.0));
        for (order, key) in ["tool:select", "tool:brush", "tool:eraser"]
            .into_iter()
            .enumerate()
        {
            vim.focus.register(FocusNode::new(
                FocusId::item(Scope::Paint, key),
                rect,
                FocusKind::Tab,
                key,
                order,
            ));
        }
        vim.focus.register(FocusNode::new(
            FocusId::item(Scope::SpriteList, "sprite:s"),
            rect,
            FocusKind::ListItem,
            "sprite",
            3,
        ));
        let mut state = take_state(&ctx);
        state.focus_engaged = true;
        state.focus_key = Some("tool:select".into());
        put_state(&ctx, state);
        // The app-level Tab handler moved the global focus order to another surface first.
        vim.focus.focus(FocusId::item(Scope::SpriteList, "sprite:s"));
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::Tab, Modifiers::NONE)]
        ));
        assert_eq!(
            vim.focus.active_id().cloned(),
            Some(FocusId::item(Scope::Paint, "tool:brush")),
            "Tab must continue in paint order, not restart"
        );
    }

    #[test]
    fn narrow_toolbar_registers_and_opens_the_more_menu() {
        let ctx = Context::default();
        let mut editor = vector_editor();
        draw_paint(&mut editor, &ctx, 700.0);
        let mut vim = enabled_vim();
        editor.vim_focus(&ctx, &mut vim);
        let more_id = FocusId::item(Scope::Paint, "action:more");
        assert!(
            vim.focus.nodes().iter().any(|node| node.id == more_id),
            "More button missing: {:?}",
            vim.focus
                .nodes()
                .iter()
                .map(|node| node.id.clone())
                .collect::<Vec<_>>()
        );
        vim.focus.focus(more_id);
        let mut state = take_state(&ctx);
        state.focus_engaged = true;
        put_state(&ctx, state);
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::Enter, Modifiers::NONE)]
        ));
        // Next frame the popup is open and registers one node per overflow row.
        draw_paint(&mut editor, &ctx, 700.0);
        editor.vim_focus(&ctx, &mut vim);
        assert!(
            vim.focus.nodes().iter().any(|node| {
                matches!(&node.id, FocusId::Item { key, .. } if key.starts_with("more:"))
            }),
            "overflow rows missing"
        );
    }

    #[test]
    fn ctrl_shift_addon_and_more_shortcuts_use_the_focus_path() {
        let ctx = Context::default();
        let mut editor = editor();
        let mut vim = enabled_vim();
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(33.0, 33.0));
        vim.focus.register(FocusNode::new(
            FocusId::item(Scope::Paint, "addon:snap-toggle"),
            rect,
            FocusKind::Toggle,
            "Snap",
            0,
        ));
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::S, Modifiers::CTRL | Modifiers::SHIFT)]
        ));
        assert!(vim
            .pointer
            .pending
            .iter()
            .any(|event| matches!(event, PointerEvent::Button { pressed: true, .. })));

        let popup_id = egui::Id::unique("test-more-shortcut");
        editor.more_popup = Some(popup_id);
        vim.focus.register(FocusNode::new(
            FocusId::item(Scope::Paint, "action:more"),
            rect,
            FocusKind::Button,
            "More",
            1,
        ));
        assert!(run(
            &mut editor,
            &ctx,
            &mut vim,
            vec![key(Key::M, Modifiers::CTRL | Modifiers::SHIFT)]
        ));
        assert!(egui::Popup::is_id_open(&ctx, popup_id));
    }

    #[test]
    fn vim_help_documents_the_new_surfaces() {
        let help = Editor::vim_help();
        for needle in ["anchor", "picker", "More", "onion", "gp"] {
            assert!(
                help.iter().any(|(_, body)| body.contains(needle)),
                "missing {needle}"
            );
        }
    }
}
