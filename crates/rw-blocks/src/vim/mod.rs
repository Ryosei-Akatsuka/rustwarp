//! Vim adapter for the block workspace.
//!
//! The engine is split into pure modules (`buffer`, `motions`, `parser`, `textobjects`, `search`,
//! `marks`, `macros`, `registers`) and the editor-facing `operators` / `insert` modules. This file
//! owns the per-editor state, key dispatch, the overlay UI (block picker, menu picker, search
//! prompt) and cursor painting.
//!
//! One key sequence is one undo transaction: mutations are applied to a clone-free `Workspace`
//! and `Editor::finish(before, rt)` is called exactly once with the pre-command workspace.
//!
//! The overlays here (cursor ring, visual highlight, picker, search prompt) are RustWarp-owned
//! UI, not TurboWarp CSS; Vim is off in every pixel gate.

mod buffer;
mod ex_commands;

mod insert;
mod macros;
mod marks;
mod motions;
mod operators;
mod parser;
mod registers;
mod search;
mod textobjects;

#[cfg(test)]
mod tests;

use egui::{
    Align2, Color32, Context, CornerRadius, Event, Id as EguiId, Key, LayerId, Order, Pos2, Rect,
    RichText, Stroke, StrokeKind, TextEdit, pos2, vec2,
};
use rw_bridge::Runtime;
use rw_core::AppState;
use rw_vim::{CommandKind, CommandLineState, Mode, Navigation, Scope, VimKey, VimState};
use serde_json::json;

use crate::Editor;
use crate::model::{Id, Socket, Workspace};

use insert::{ListPicker, Picker};
use parser::{InsertIntent, Op, Subject};

use buffer::{ArgKind, Buffer, Position};
use motions::Motion;
use parser::{Center, KeyInput, Output, Parser, Simple};
use registers::{Register, Registers};

#[derive(Clone, Debug)]
enum Change {
    Delete {
        subject: Subject,
        count: u32,
    },
    Replace {
        subject: Option<Subject>,
        count: u32,
        register: Option<Register>,
        placement: Option<insert::Placement>,
    },
    Insert {
        register: Register,
        placement: insert::Placement,
        intent: Option<InsertIntent>,
    },
    Paste {
        register: Register,
        before: bool,
        count: u32,
    },
    SetField {
        block: Id,
        field: String,
        value: String,
        id: Option<String>,
    },
    Substitute(ex_commands::Substitute),
}

struct PendingChange {
    before: Option<Workspace>,
    subject: Option<Subject>,
    count: u32,
    placement: insert::Placement,
    inserted: Option<Id>,
    /// Exact template register inserted by the picker (avoids capturing the reconnected follower).
    replacement: Option<Register>,
}

struct FieldSession {
    block: Id,
    field: String,
    old_value: String,
    committed: bool,
    /// Part of a `c` transaction.
    pending: bool,
}

/// Per-editor Vim block state. Lives on [`Editor`] so it survives frames without being part of
/// `AppState` (the core crate stays UI-framework independent).
#[derive(Default)]
pub struct BlockVim {
    cursor: Option<Position>,
    cursor_moved: bool,
    target: Option<String>,
    parser: Parser,
    buffer: Option<std::sync::Arc<Buffer>>,
    buffer_layout: usize,
    visual_anchor: Option<Position>,
    visual_line: bool,
    visual_block: bool,
    last_visual: Option<(Position, Position, bool)>,
    registers: Registers,
    marks: marks::Marks,
    jumps: marks::JumpList,
    changes: Vec<Position>,
    change_index: usize,
    macros: macros::Macros,
    last_change: Option<Change>,
    last_find: Option<(bool, bool, char)>,
    find_arm: Option<(bool, bool)>,
    search: Option<search::SearchState>,
    search_history: Vec<String>,
    text_clipboard: Option<String>,
    picker: Option<Picker>,
    list_picker: Option<ListPicker>,
    pending_change: Option<PendingChange>,
    field_session: Option<FieldSession>,
    /// A field editor could not open because the layout still lacked a just-created literal.
    deferred_field: Option<(String, String)>,
    last_status: String,
}

impl BlockVim {
    fn invalidate(&mut self) {
        self.buffer = None;
    }

    fn set_cursor(&mut self, cursor: Option<Position>) {
        self.cursor = cursor;
        self.cursor_moved = true;
        self.buffer = None;
    }

    fn reveal_cursor(&mut self, editor: &mut Editor) {
        if let Some(cursor) = self.cursor.clone() {
            self.ensure_visible(editor, &cursor);
        }
    }

    fn ensure_cursor(&mut self, editor: &Editor) {
        let valid = self
            .cursor
            .as_ref()
            .is_some_and(|cursor| editor.workspace.blocks.contains_key(cursor.block()));
        if valid {
            return;
        }
        self.cursor = operators::first_root(editor).map(Position::Block);
    }

    fn buffer(&mut self, editor: &Editor) -> std::sync::Arc<Buffer> {
        let layout_key = std::sync::Arc::as_ptr(&editor.layout.solid) as usize;
        if self.buffer.is_none() || self.buffer_layout != layout_key {
            self.buffer = Some(std::sync::Arc::new(Buffer::build(
                &editor.workspace,
                &editor.layout,
                &editor.definitions,
            )));
            self.buffer_layout = layout_key;
        }
        self.buffer
            .clone()
            .unwrap_or_else(|| std::sync::Arc::new(Buffer::default()))
    }

    /// Called by `Editor::commit_field` so a pending `c` transaction spans delete + typed value.
    pub(crate) fn take_change_before(
        &mut self,
        block: &str,
        field: &str,
        fallback: Workspace,
    ) -> Workspace {
        let matches_session = self
            .field_session
            .as_ref()
            .is_some_and(|session| session.block == block && session.field == field);
        if matches_session {
            self.pending_change
                .as_mut()
                .and_then(|pending| pending.before.take())
                .unwrap_or(fallback)
        } else {
            fallback
        }
    }

    pub(crate) fn note_field_commit(&mut self, block: &str, field: &str) {
        if let Some(session) = &mut self.field_session
            && session.block == block
            && session.field == field
        {
            session.committed = true;
        }
    }

    fn reset_transient(&mut self) {
        self.parser.reset();
        self.picker = None;
        self.list_picker = None;
        self.pending_change = None;
        self.deferred_field = None;
        self.field_session = None;
        self.visual_anchor = None;
        self.find_arm = None;
        self.last_status.clear();
    }

    fn record(&mut self, change: Change) {
        self.last_change = Some(change);
    }

    fn note_change(&mut self) {
        if let Some(cursor) = self.cursor.clone() {
            self.changes.push(cursor);
            if self.changes.len() > 100 {
                self.changes.remove(0);
            }
            self.change_index = self.changes.len();
        }
    }

    fn finalize_pending(&mut self, editor: &mut Editor, rt: &mut dyn Runtime, committed: bool) {
        let Some(mut pending) = self.pending_change.take() else {
            return;
        };
        if !committed
            && let Some(inserted) = pending.inserted.clone()
            && editor.workspace.blocks.contains_key(&inserted)
        {
            editor.workspace.remove_tree(&inserted);
        }
        if let Some(before) = pending.before.take() {
            editor.finish(before, rt);
        }
        if committed
            && let Some(register) = pending.replacement.clone().or_else(|| {
                pending
                    .inserted
                    .as_deref()
                    .and_then(|id| operators::capture(editor, id))
            })
        {
            self.record(Change::Replace {
                subject: pending.subject,
                count: pending.count,
                register: Some(register),
                placement: Some(pending.placement),
            });
            self.invalidate();
            return;
        }
        if let Some(subject) = pending.subject {
            self.record(Change::Delete {
                subject,
                count: pending.count,
            });
        }
        self.invalidate();
    }

    fn finish_field_session(&mut self, editor: &mut Editor, rt: &mut dyn Runtime) {
        let Some(session) = self.field_session.take() else {
            return;
        };
        if editor.field.is_none() {
            let committed = session.committed
                || editor
                    .workspace
                    .blocks
                    .get(&session.block)
                    .and_then(|block| block.fields.get(&session.field))
                    .is_some_and(|field| field.text != session.old_value);
            if session.pending {
                self.finalize_pending(editor, rt, committed);
            } else if committed {
                let (value, id) = editor
                    .workspace
                    .blocks
                    .get(&session.block)
                    .and_then(|block| block.fields.get(&session.field))
                    .map(|field| (field.text.clone(), field.id.clone()))
                    .unwrap_or_default();
                self.record(Change::SetField {
                    block: session.block,
                    field: session.field,
                    value,
                    id,
                });
            }
            self.invalidate();
            return;
        }
        // Still open: restore the session (the field editor lives for several frames).
        self.field_session = Some(session);
    }
}

impl Editor {
    /// Run one Vim input frame for the block workspace.
    ///
    /// Reads and drains `vim.keys`. The host must call [`rw_vim::begin_frame`] first. Returns
    /// whether any key (or active overlay) was consumed.
    pub fn vim_input(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        app: &AppState,
        rt: &mut dyn Runtime,
    ) -> bool {
        if !vim.enabled || vim.mode == Mode::StageInput {
            return false;
        }
        if !matches!(vim.scope, Scope::Workspace | Scope::Editor) {
            return false;
        }

        let mut state = std::mem::take(&mut self.vim);
        if let Some(paste) = ctx.input(|input| {
            input.events.iter().rev().find_map(|event| match event {
                Event::Paste(text) => Some(text.clone()),
                _ => None,
            })
        }) {
            state.text_clipboard = Some(paste);
        }
        if state.target != app.editing_target {
            if state.target.is_some() {
                state.reset_transient();
                if self.field.is_some() {
                    self.cancel_field(rt);
                }
                state.cursor = None;
                state.invalidate();
            }
            state.target = app.editing_target.clone();
        }
        let had_overlay = state.picker.is_some()
            || state.list_picker.is_some()
            || state.field_session.is_some()
            || state.deferred_field.is_some();
        // Mode changes owned by `begin_frame`: close the overlays that were waiting for Escape.
        state.sync_modes(vim, self, rt);

        let had_keys = !vim.keys.is_empty() || had_overlay;
        let keys: Vec<VimKey> = std::mem::take(&mut vim.keys);

        if state.picker.is_some() {
            state.show_picker(ctx, vim, self, app, rt);
            state.sync(vim);
            self.vim = state;
            return true;
        }
        if state.list_picker.is_some() {
            state.show_list_picker(ctx, vim, self, app, rt);
            state.sync(vim);
            self.vim = state;
            return true;
        }

        if vim.mode == Mode::Insert {
            self.vim = state;
            return had_keys;
        }

        if !(vim.mode == Mode::Normal || vim.mode.is_visual()) {
            self.vim = state;
            return false;
        }

        state.cursor_moved = false;
        if state.cursor.is_none() {
            state.ensure_cursor(self);
        }
        if let Some(position) = focus_position(vim)
            && state.cursor.as_ref() != Some(&position)
        {
            state.set_cursor(Some(position));
        }

        for key in keys {
            if key.is(Key::Tab) {
                if !vim.focus.nodes().is_empty() {
                    vim.focus
                        .move_order(if key.modifiers.shift { -1 } else { 1 });
                    if let Some(position) = focus_position(vim) {
                        state.set_cursor(Some(position));
                    }
                } else {
                    let motion = if key.modifiers.shift {
                        Motion::Prev
                    } else {
                        Motion::Next
                    };
                    state.motion(self, vim, &motion, 1);
                }
                continue;
            }
            if key.is_escape() {
                state.parser.reset();
                state.find_arm = None;
                if vim.mode.is_visual() {
                    if let (Some(anchor), Some(cursor)) =
                        (state.visual_anchor.clone(), state.cursor.clone())
                    {
                        state.last_visual = Some((anchor, cursor, state.visual_line));
                    }
                    vim.mode = Mode::Normal;
                    state.visual_anchor = None;
                }
                state.sync(vim);
                continue;
            }
            let Some(input) = KeyInput::from_vim(&key) else {
                continue;
            };
            let recording = state.macros.is_recording();
            let stop = input.ch == Some('q') && !input.ctrl;
            if recording && !stop {
                state.macros.record(input);
            }
            state.handle_input(self, vim, app, rt, input);
        }

        // After a mutation the layout is stale; `vim_focus` paints with the fresh one. On an idle
        // frame we paint here so the cursor exists even if the host only forwards input.
        if let Some(cursor) = state.cursor.clone() {
            vim.focus
                .focus(rw_vim::FocusId::item(Scope::Workspace, focus_key(&cursor)));
        }
        if !had_keys {
            state.paint(ctx, self, vim);
        } else if state.cursor_moved {
            ctx.request_repaint();
        }
        self.vim = state;
        had_keys
    }

    /// Register block/field focus nodes for generic Tab/hjkl/Enter navigation and paint the Vim
    /// block cursor with the current (post-`show`) layout.
    pub fn vim_focus(&mut self, ctx: &Context, vim: &mut VimState) {
        if !vim.enabled || !matches!(vim.scope, Scope::Workspace | Scope::Editor) {
            return;
        }
        let mut state = std::mem::take(&mut self.vim);
        if let Some((block, field)) = state.deferred_field.take() {
            state.open_field(self, vim, &block, field, None);
        }
        state.ensure_cursor(self);
        let view = self.view(self.workspace_rect);
        let mut nodes = Vec::new();
        let mut order = 0usize;
        for script in &self.layout.scripts {
            for placed in &script.blocks {
                let label = self
                    .workspace
                    .blocks
                    .get(&placed.id)
                    .map(|block| block.opcode.replace('_', " "))
                    .unwrap_or_else(|| placed.id.clone());
                nodes.push(rw_vim::FocusNode::new(
                    rw_vim::FocusId::item(Scope::Workspace, format!("block:{}", placed.id)),
                    view.rect(placed.bounds),
                    rw_vim::FocusKind::Block,
                    label,
                    order,
                ));
                order += 1;
                for field in &placed.measure.fields {
                    let rect = view.rect(field.rect.translate(placed.at.to_vec2()));
                    nodes.push(rw_vim::FocusNode::new(
                        rw_vim::FocusId::item(
                            Scope::Workspace,
                            format!("field:{}:{}", placed.id, field.arg.name),
                        ),
                        rect,
                        rw_vim::FocusKind::Field,
                        field.arg.name.clone(),
                        order,
                    ));
                    order += 1;
                }
            }
        }
        for node in nodes {
            vim.focus.register(node);
        }
        if let Some(cursor) = state.cursor.clone() {
            let id = rw_vim::FocusId::item(Scope::Workspace, focus_key(&cursor));
            if state.cursor_moved || vim.focus.active().is_none() {
                vim.focus.focus(id);
            }
        }
        state.paint(ctx, self, vim);
        self.vim = state;
    }

    /// Static key table for `:help` / the HUD.
    pub fn vim_help() -> &'static [(&'static str, &'static str)] {
        VIM_HELP
    }
}

fn focus_key(position: &Position) -> String {
    match position {
        Position::Block(block) => format!("block:{block}"),
        Position::Field { block, name } => format!("field:{block}:{name}"),
        Position::Input { block, name } => format!("block:{block}:input:{name}"),
    }
}

fn focus_position(vim: &VimState) -> Option<Position> {
    // Use the live node, not `active_id`: `begin_frame` clears the nodes but leaves the id.
    let node = vim.focus.active()?;
    if node.id.scope() != Scope::Workspace {
        return None;
    }
    let rw_vim::FocusId::Item { key, .. } = &node.id else {
        return None;
    };
    if let Some(block) = key.strip_prefix("block:") {
        return Some(Position::Block(block.to_owned()));
    }
    if let Some(rest) = key.strip_prefix("field:") {
        let (block, name) = rest.rsplit_once(':')?;
        return Some(Position::Field {
            block: block.to_owned(),
            name: name.to_owned(),
        });
    }
    None
}

impl BlockVim {
    fn sync(&mut self, vim: &mut VimState) {
        vim.pending = self.parser.pending_text();
        vim.count = self.parser.count();
        vim.status.clone_from(&self.last_status);
    }

    fn status(&mut self, text: impl Into<String>) {
        self.last_status = text.into();
    }

    fn sync_modes(&mut self, vim: &mut VimState, editor: &mut Editor, rt: &mut dyn Runtime) {
        // A mouse-opened field editor also becomes an Insert-mode Vim session.
        if self.field_session.is_none()
            && (vim.mode == Mode::Normal || vim.mode.is_visual())
            && let Some(field) = editor.field.as_ref()
        {
            let block = field.block.clone();
            let name = field.field.arg.name.clone();
            let old_value = editor
                .workspace
                .blocks
                .get(&block)
                .and_then(|node| node.fields.get(&name))
                .map(|field| field.text.clone())
                .unwrap_or_default();
            self.field_session = Some(FieldSession {
                block,
                field: name,
                old_value,
                committed: false,
                pending: self.pending_change.is_some(),
            });
            vim.mode = Mode::Insert;
        }
        let had_field = self.field_session.is_some();
        self.finish_field_session(editor, rt);
        if had_field && self.field_session.is_none() && vim.mode == Mode::Insert {
            vim.mode = Mode::Normal;
            vim.insert_focus = None;
        }
        if self.picker.is_some() && vim.mode != Mode::Insert {
            self.cancel_picker(editor, rt);
        }
        if self.list_picker.is_some() && vim.mode != Mode::Insert {
            self.list_picker = None;
        }
        if self.field_session.is_some() && vim.mode != Mode::Insert {
            editor.cancel_field(rt);
            self.finish_field_session(editor, rt);
        }
        if self.deferred_field.is_some() && vim.mode != Mode::Insert {
            self.deferred_field = None;
            if self.pending_change.is_some() {
                self.finalize_pending(editor, rt, false);
            }
        }
        if self.visual_anchor.is_some() && !vim.mode.is_visual() {
            self.visual_anchor = None;
        }
        if let Some(session) = &self.field_session
            && editor.field.is_some()
        {
            let edit_id = egui::Id::unique((
                &editor.instance_key,
                "rw_block_field_edit",
                &session.block,
                &session.field,
            ));
            vim.insert_focus = Some(edit_id);
        }
        self.sync(vim);
    }

    fn handle_input(
        &mut self,
        editor: &mut Editor,
        vim: &mut VimState,
        app: &AppState,
        rt: &mut dyn Runtime,
        input: KeyInput,
    ) {
        if input.ch == Some('q') && !input.ctrl && self.macros.is_recording() {
            self.macros.stop();
            self.status("macro saved");
            return;
        }
        if vim.mode.is_visual() && !self.parser.is_pending() && !input.ctrl {
            if input.ch == Some('o') {
                if let Some(anchor) = self.visual_anchor.clone()
                    && let Some(cursor) = self.cursor.clone()
                {
                    self.cursor = Some(anchor);
                    self.visual_anchor = Some(cursor);
                }
                return;
            }
            let op = match input.ch {
                Some('d' | 'x' | 'D') => Some(Op::Delete),
                Some('y' | 'Y') => Some(Op::Yank),
                Some('c') => Some(Op::Change),
                _ => None,
            };
            if let Some(op) = op {
                let line = vim.mode == Mode::VisualLine;
                self.operator(
                    editor,
                    vim,
                    app,
                    rt,
                    op,
                    Subject::VisualRange { line, blocks: 0 },
                    1,
                    None,
                );
                self.visual_anchor = None;
                if vim.mode.is_visual() {
                    vim.mode = Mode::Normal;
                }
                self.sync(vim);
                return;
            }
        }
        let find = if input.ctrl {
            None
        } else {
            match input.ch {
                Some('f') => Some((true, false)),
                Some('t') => Some((true, true)),
                Some('F') => Some((false, false)),
                Some('T') => Some((false, true)),
                _ => None,
            }
        };
        if let Some(spec) = find {
            self.find_arm = Some(spec);
        } else if let Some(spec) = self.find_arm.take()
            && let Some(ch) = input.ch
        {
            self.last_find = Some((spec.0, spec.1, ch));
        }
        let output = self.parser.feed(input);
        match output {
            Output::Pending => {}
            Output::Cancel => {
                self.parser.reset();
                self.status(String::new());
            }
            Output::Motion { motion, count } => {
                self.parser.reset();
                let motion = match (motion, vim.settings.navigation) {
                    (Motion::Next, Navigation::Stack) => Motion::NextStack,
                    (Motion::Prev, Navigation::Stack) => Motion::PrevStack,
                    (motion, _) => motion,
                };
                self.motion(editor, vim, &motion, count);
            }
            Output::Operator {
                op,
                subject,
                count,
                register,
            } => {
                self.parser.reset();
                self.operator(editor, vim, app, rt, op, subject, count, register);
            }
            Output::Visual { line, count } => {
                self.parser.reset();
                self.enter_visual(editor, vim, line, count);
            }
            Output::Simple {
                kind,
                count,
                register,
            } => {
                self.parser.reset();
                self.simple(editor, vim, app, rt, kind, count, register);
            }
        }
        self.sync(vim);
    }

    fn motion(&mut self, editor: &mut Editor, vim: &mut VimState, motion: &Motion, count: u32) {
        let buffer = self.buffer(editor);
        let Some(cursor) = self.cursor.clone() else {
            return;
        };
        let view = editor.view(editor.workspace_rect);
        let Some(focus) = motions::navigate(
            &buffer,
            &cursor,
            motion,
            count as usize,
            view,
            editor.workspace_rect,
        ) else {
            self.status("no motion");
            return;
        };
        if matches!(
            motion,
            Motion::Last
                | Motion::NthStack(_)
                | Motion::NextStack
                | Motion::PrevStack
                | Motion::Viewport(_)
                | Motion::Find { .. }
                | Motion::Boundary { .. }
        ) {
            self.jumps.push(cursor.clone());
        }
        self.set_cursor(Some(focus.clone()));
        if vim.mode.is_visual() {
            self.visual_anchor.get_or_insert(cursor);
        }
        self.ensure_visible(editor, &focus);
        self.status(match motion {
            Motion::Next => "j",
            Motion::Prev => "k",
            Motion::ArgNext => "l",
            Motion::ArgPrev => "h",
            _ => "",
        });
    }

    fn ensure_visible(&mut self, editor: &mut Editor, position: &Position) {
        // A mutation marks the layout dirty; block positions are stale until `show` rebuilds it.
        if editor.layout_dirty || !editor.workspace_rect.is_positive() {
            return;
        }
        let buffer = self.buffer(editor);
        let Some(rect) = buffer::world_rect_for(position, &buffer) else {
            return;
        };
        let view = editor.view(editor.workspace_rect);
        let screen = view.rect(rect);
        let workspace = editor.workspace_rect;
        if workspace.contains_rect(screen.shrink(24.0)) {
            return;
        }
        let offset = workspace.center() - screen.center();
        editor.pan += offset;
        // The real editor clamps the pan on the next frame; clamp here too so painting is stable.
        let bounds = editor.layout.bounds.unwrap_or(Rect::from_pos(Pos2::ZERO));
        let (min, max) = crate::input::scroll_limits(bounds * editor.zoom, workspace.size());
        editor.pan = editor.pan.clamp(
            min - editor.hide_flyout_origin_offset,
            max - editor.hide_flyout_origin_offset,
        );
    }

    fn enter_visual(&mut self, editor: &mut Editor, vim: &mut VimState, line: bool, _count: u32) {
        let buffer = self.buffer(editor);
        let Some(cursor) = self.cursor.clone() else {
            return;
        };
        let index = motions::block_index(&buffer, &cursor).map(|index| buffer.root_of(index));
        let anchor = match cursor {
            Position::Block(block) => Position::Block(block),
            Position::Input { block, .. } | Position::Field { block, .. } => {
                // A slot belongs to its statement; visual selection starts on the block.
                if line {
                    index
                        .and_then(|root| buffer.blocks.get(root))
                        .map(|info| Position::Block(info.id.clone()))
                        .unwrap_or(Position::Block(block))
                } else {
                    Position::Block(block)
                }
            }
        };
        self.visual_anchor = Some(anchor.clone());
        self.cursor = Some(anchor);
        self.visual_line = line;
        self.visual_block = false;
        vim.mode = if line { Mode::VisualLine } else { Mode::Visual };
        self.status(if line { "V" } else { "v" });
    }

    fn visual_selection(&self, buffer: &Buffer) -> Option<motions::Selection> {
        let anchor = self.visual_anchor.as_ref()?;
        let cursor = self.cursor.as_ref()?;
        let a = motions::block_index(buffer, anchor)?;
        let c = motions::block_index(buffer, cursor)?;
        let mut blocks = if self.visual_line || self.visual_block {
            let first_stack = buffer.blocks[a.min(c)].stack;
            let last_stack = buffer.blocks[a.max(c)].stack;
            let first = buffer.roots[first_stack];
            let last = buffer
                .stacks
                .get(last_stack)
                .and_then(|stack| stack.last().copied())
                .unwrap_or(buffer.blocks.len().saturating_sub(1));
            buffer.between(first, last)
        } else {
            buffer.between(a, c)
        };
        blocks.sort_unstable();
        Some(motions::Selection {
            blocks,
            focus: Some(cursor.clone()),
            arg: None,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn operator(
        &mut self,
        editor: &mut Editor,
        vim: &mut VimState,
        app: &AppState,
        rt: &mut dyn Runtime,
        op: Op,
        subject: Subject,
        count: u32,
        register: Option<char>,
    ) {
        let buffer = self.buffer(editor);
        let Some(cursor) = self.cursor.clone() else {
            return;
        };
        if let (Some(anchor), true) = (
            self.visual_anchor.clone(),
            matches!(subject, Subject::VisualRange { .. }),
        ) {
            self.last_visual = Some((anchor, cursor.clone(), self.visual_line));
        }
        let mut subject = subject;
        let selection = match &subject {
            Subject::VisualRange { line, .. } => {
                if let Some(selection) = self.visual_selection(&buffer) {
                    selection
                } else {
                    motions::Selection::cursor(Some(cursor.clone()))
                }
                .tap_line(*line)
            }
            other => self.selection(editor, &buffer, &cursor, other, count),
        };
        if let Subject::VisualRange { line, blocks } = &mut subject
            && *blocks == 0
        {
            *blocks = selection.blocks.len();
            let _ = line;
        }

        if op == Op::Change {
            vim.mode = Mode::Normal;
            self.visual_anchor = None;
            self.change(
                editor, vim, app, rt, &buffer, &cursor, subject, count, selection,
            );
            return;
        }

        if op == Op::Yank
            && matches!(register, Some('+' | '*'))
            && let Some((block, name)) = cursor.field()
        {
            let text = editor
                .workspace
                .blocks
                .get(block)
                .and_then(|block| block.fields.get(name))
                .map(|field| field.text.clone())
                .unwrap_or_default();
            if !text.is_empty() {
                editor.pending_clipboard_text = Some(text.clone());
                self.text_clipboard = Some(text);
                self.status("copied field");
            }
            return;
        }

        if selection.blocks.is_empty() {
            // A bare value slot / field: delete its real occupant if any.
            if let Some((block, name)) = selection.arg.as_ref().and_then(Position::input) {
                let occupant = editor
                    .workspace
                    .blocks
                    .get(block)
                    .and_then(|node| node.inputs.get(name))
                    .and_then(|input| input.active.clone());
                if let Some(occupant) = occupant {
                    let index = buffer.get(&occupant).map(|info| info.preorder);
                    if let Some(index) = index {
                        self.delete_blocks(
                            editor,
                            rt,
                            &buffer,
                            &[index],
                            op,
                            &subject,
                            count,
                            register,
                        );
                    }
                }
            }
            return;
        }

        if op == Op::Yank {
            if let Some(value) = operators::yank(editor, &buffer, &selection.blocks) {
                self.registers.store(register, value, true);
                self.status(format!("yanked {}", selection.blocks.len()));
            }
            return;
        }

        self.delete_blocks(
            editor,
            rt,
            &buffer,
            &selection.blocks,
            op,
            &subject,
            count,
            register,
        );
        vim.mode = Mode::Normal;
        self.visual_anchor = None;
    }

    #[allow(clippy::too_many_arguments)]
    fn delete_blocks(
        &mut self,
        editor: &mut Editor,
        rt: &mut dyn Runtime,
        buffer: &Buffer,
        blocks: &[usize],
        _op: Op,
        subject: &Subject,
        count: u32,
        register: Option<char>,
    ) {
        self.note_change();
        let before = editor.workspace.clone();
        let outcome = operators::delete(editor, buffer, blocks);
        editor.finish(before, rt);
        if let Some(value) = outcome.register {
            self.registers.store(register, value, false);
        }
        self.set_cursor(outcome.anchor.map(Position::Block));
        self.ensure_cursor(editor);
        self.reveal_cursor(editor);
        self.record(Change::Delete {
            subject: subject.clone(),
            count,
        });
        self.status(format!("deleted {}", blocks.len()));
    }

    #[allow(clippy::too_many_arguments)]
    fn change(
        &mut self,
        editor: &mut Editor,
        vim: &mut VimState,
        app: &AppState,
        _rt: &mut dyn Runtime,
        buffer: &Buffer,
        cursor: &Position,
        subject: Subject,
        count: u32,
        selection: motions::Selection,
    ) {
        // `c` on a field: change the value in place.
        if let Position::Field { block, name } = cursor {
            if !self.try_list_picker(editor, vim, app, block, name) {
                self.open_field(editor, vim, block, name.clone(), None);
            }
            return;
        }

        // `c` on a value input: edit the occupant / create a literal.
        if let Position::Input { block, name } = cursor {
            let statement = buffer.get(block).is_some_and(|info| {
                info.args.iter().any(|entry| {
                    matches!(&entry.kind, ArgKind::Input { name: field, statement: true } if field == name)
                })
            });
            if !statement {
                self.change_input(editor, vim, app, block, name);
                return;
            }
            // A branch: clear it and open the picker at its top.
            let occupant = editor
                .workspace
                .blocks
                .get(block)
                .and_then(|node| node.inputs.get(name))
                .and_then(|input| input.visible().cloned());
            let placement = insert::Placement::InsideTop {
                holder: block.clone(),
                name: name.clone(),
            };
            self.note_change();
            let before = editor.workspace.clone();
            if let Some(occupant) = occupant
                && let Some(info) = buffer.get(&occupant)
            {
                if let Some(value) = operators::yank(editor, buffer, &[info.preorder]) {
                    self.registers.store(None, value, false);
                }
                operators::delete(editor, buffer, &[info.preorder]);
            }
            self.pending_change = Some(PendingChange {
                before: Some(before),
                subject: Some(subject),
                count,
                placement: placement.clone(),
                inserted: None,
                replacement: None,
            });
            self.picker = Some(Picker::new(editor, placement, true));
            vim.mode = Mode::Insert;
            return;
        }

        if selection.blocks.is_empty() {
            return;
        }
        let head = buffer.blocks[selection.blocks[0]].id.clone();
        let tail = buffer.blocks[*selection.blocks.last().unwrap()].id.clone();
        let before = editor.workspace.clone();
        let placement = insert::Placement::after_delete(buffer, &before, &head, &tail)
            .unwrap_or(insert::Placement::Loose(Pos2::ZERO));
        let outcome = operators::delete(editor, buffer, &selection.blocks);
        if let Some(value) = outcome.register {
            self.registers.store(None, value, false);
        }
        self.set_cursor(outcome.anchor.map(Position::Block));
        self.ensure_cursor(editor);
        self.reveal_cursor(editor);
        self.pending_change = Some(PendingChange {
            before: Some(before),
            subject: Some(subject),
            count,
            placement: placement.clone(),
            inserted: None,
            replacement: None,
        });
        self.picker = Some(Picker::new(editor, placement, true));
        vim.mode = Mode::Insert;
    }

    fn change_input(
        &mut self,
        editor: &mut Editor,
        vim: &mut VimState,
        app: &AppState,
        block: &str,
        name: &str,
    ) {
        let buffer = self.buffer(editor);
        let cursor = Position::Input {
            block: block.to_owned(),
            name: name.to_owned(),
        };
        let before = editor.workspace.clone();
        self.note_change();
        let Some((replacement, field)) = insert::value_at(editor, &buffer, &cursor, false) else {
            self.status("boolean slot");
            return;
        };
        let created = !before.blocks.contains_key(&replacement);
        if !created && self.try_list_picker(editor, vim, app, &replacement, &field) {
            return;
        }
        let pending = created.then(|| {
            let placement = match editor.workspace.parent_of(&replacement) {
                Some(Socket::Input(holder, input)) => insert::Placement::Input {
                    holder,
                    name: input,
                },
                Some(Socket::Next(previous)) => insert::Placement::After(Position::Block(previous)),
                None => insert::Placement::Loose(
                    editor
                        .workspace
                        .blocks
                        .get(&replacement)
                        .map(|block| block.at)
                        .unwrap_or(Pos2::ZERO),
                ),
            };
            PendingChange {
                before: Some(before),
                subject: None,
                count: 1,
                placement,
                inserted: Some(replacement.clone()),
                replacement: None,
            }
        });
        self.open_field(editor, vim, &replacement, field, pending);
    }

    /// Menu/dropdown fields get a keyboard list picker instead of the inline text editor.
    fn try_list_picker(
        &mut self,
        editor: &Editor,
        vim: &mut VimState,
        app: &AppState,
        block: &str,
        field: &str,
    ) -> bool {
        let Some(node) = editor.workspace.blocks.get(block) else {
            return false;
        };
        let Some(arg) = crate::definitions::definition(&editor.definitions, &node.opcode).and_then(
            |definition| {
                definition
                    .rows
                    .iter()
                    .find_map(|(_, args, _)| args.iter().find(|arg| arg.name == field))
            },
        ) else {
            return false;
        };
        if arg.kind == "field_variable" {
            return false;
        }
        let menu = !arg.choices().is_empty()
            || !arg.dynamic_menu.is_empty()
            || arg.kind.contains("dropdown");
        if !menu {
            return false;
        }
        let options = crate::toolbox::menu_options(&editor.workspace, app, node, arg);
        if options.is_empty() {
            return false;
        }
        let (current, label) = node
            .fields
            .get(field)
            .map(|field| {
                (
                    field.id.as_ref().unwrap_or(&field.text).clone(),
                    field.text.clone(),
                )
            })
            .unwrap_or_default();
        let mut picker = ListPicker::new(
            block.to_owned(),
            field.to_owned(),
            options,
            self.pending_change.is_some(),
        );
        picker.select_current(&current, &label);
        self.list_picker = Some(picker);
        vim.mode = Mode::Insert;
        true
    }

    fn open_search_line(&mut self, vim: &mut VimState, backwards: bool) {
        vim.mode = Mode::Search;
        vim.search_backwards = backwards;
        vim.search_text.clear();
        let mut line = CommandLineState::new(CommandKind::Search);
        line.history = self.search_history.clone();
        line.request_focus = true;
        vim.command = Some(line);
        vim.last_command_kind = Some(CommandKind::Search);
        self.status(if backwards { "?" } else { "/" });
    }

    fn open_field(
        &mut self,
        editor: &mut Editor,
        vim: &mut VimState,
        block: &str,
        field: String,
        pending: Option<PendingChange>,
    ) {
        self.ensure_visible(editor, &Position::Block(block.to_owned()));
        if self.field_session.is_none() {
            self.note_change();
        }
        let old_value = editor
            .workspace
            .blocks
            .get(block)
            .and_then(|node| node.fields.get(&field))
            .map(|field| field.text.clone())
            .unwrap_or_default();
        if let Some(pending) = pending {
            self.pending_change = Some(pending);
        }
        if !editor.begin_field_edit_named(block, &field) {
            // The literal was created after the last layout build. Retry next frame once `show`
            // has rebuilt it, instead of dropping the edit or crashing.
            self.deferred_field = Some((block.to_owned(), field));
            vim.mode = Mode::Insert;
            return;
        }
        let has_pending = self.pending_change.is_some();
        self.field_session = Some(FieldSession {
            block: block.to_owned(),
            field,
            old_value,
            committed: false,
            pending: has_pending,
        });
        vim.mode = Mode::Insert;
    }

    fn selection(
        &self,
        editor: &Editor,
        buffer: &Buffer,
        cursor: &Position,
        subject: &Subject,
        count: u32,
    ) -> motions::Selection {
        let view = editor.view(editor.workspace_rect);
        let count = count.max(1) as usize;
        match subject {
            Subject::Current => {
                let Some(index) = motions::block_index(buffer, cursor) else {
                    return motions::Selection::default();
                };
                if matches!(cursor, Position::Block(_)) {
                    let mut blocks = vec![index];
                    let mut current = index;
                    for _ in 1..count {
                        let Some(next) = buffer.next_index(current) else {
                            break;
                        };
                        current = next;
                        blocks.push(next);
                    }
                    motions::Selection {
                        blocks,
                        focus: Some(Position::Block(buffer.blocks[current].id.clone())),
                        arg: None,
                    }
                } else {
                    motions::Selection {
                        blocks: Vec::new(),
                        focus: Some(cursor.clone()),
                        arg: Some(cursor.clone()),
                    }
                }
            }
            Subject::ToEnd => {
                let Some(index) = motions::block_index(buffer, cursor) else {
                    return motions::Selection::default();
                };
                let tail = buffer.spine_tail(index);
                motions::Selection {
                    blocks: (index..=tail).collect(),
                    focus: Some(Position::Block(buffer.blocks[tail].id.clone())),
                    arg: None,
                }
            }
            Subject::Motion(motion) => {
                motions::select(buffer, cursor, motion, count, view, editor.workspace_rect)
            }
            Subject::TextObject { modifier, selector } => {
                textobjects::select(buffer, cursor, *modifier, *selector, count)
            }
            Subject::VisualRange { line, blocks } => {
                let Some(index) = motions::block_index(buffer, cursor) else {
                    return motions::Selection::default();
                };
                if let Some(selection) = self.visual_selection(buffer) {
                    return selection;
                }
                let len = buffer.blocks.len();
                let end = (index + blocks.saturating_sub(1)).min(len.saturating_sub(1));
                let mut blocks = if *line {
                    let first = buffer.root_of(index);
                    let last_stack = buffer.blocks[end].stack;
                    let last = buffer
                        .stacks
                        .get(last_stack)
                        .and_then(|stack| stack.last().copied())
                        .unwrap_or(end);
                    buffer.between(first, last)
                } else {
                    buffer.between(index, end)
                };
                blocks.sort_unstable();
                motions::Selection {
                    blocks,
                    focus: Some(cursor.clone()),
                    arg: None,
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn simple(
        &mut self,
        editor: &mut Editor,
        vim: &mut VimState,
        app: &AppState,
        rt: &mut dyn Runtime,
        kind: Simple,
        count: u32,
        register: Option<char>,
    ) {
        match kind {
            Simple::DeleteCurrent => {
                let buffer = self.buffer(editor);
                if let Some(cursor) = self.cursor.clone() {
                    let selection =
                        self.selection(editor, &buffer, &cursor, &Subject::Current, count);
                    self.delete_blocks(
                        editor,
                        rt,
                        &buffer,
                        &selection.blocks,
                        Op::Delete,
                        &Subject::Current,
                        count,
                        register,
                    );
                }
            }
            Simple::DeleteToEnd => {
                let buffer = self.buffer(editor);
                if let Some(cursor) = self.cursor.clone() {
                    let selection = self.selection(editor, &buffer, &cursor, &Subject::ToEnd, 1);
                    self.delete_blocks(
                        editor,
                        rt,
                        &buffer,
                        &selection.blocks,
                        Op::Delete,
                        &Subject::ToEnd,
                        1,
                        register,
                    );
                }
            }
            Simple::YankCurrent => {
                let buffer = self.buffer(editor);
                if let Some(cursor) = self.cursor.clone() {
                    let selection =
                        self.selection(editor, &buffer, &cursor, &Subject::Current, count);
                    if let Some(value) = operators::yank(editor, &buffer, &selection.blocks) {
                        self.registers.store(register, value, true);
                        self.status(format!("yanked {}", selection.blocks.len()));
                    }
                }
            }
            Simple::Paste { before } => {
                if matches!(register, Some('+' | '*'))
                    && let Some((block, name)) = self
                        .cursor
                        .as_ref()
                        .and_then(Position::field)
                        .map(|(block, name)| (block.to_owned(), name.to_owned()))
                {
                    let Some(text) = self.text_clipboard.clone() else {
                        self.status("text clipboard empty");
                        return;
                    };
                    let is_variable = editor
                        .workspace
                        .blocks
                        .get(&block)
                        .and_then(|block| block.fields.get(&name))
                        .is_some_and(|field| field.id.is_some());
                    if is_variable {
                        self.status("variable field");
                        return;
                    }
                    self.note_change();
                    let before_workspace = editor.workspace.clone();
                    if let Some(field) = editor
                        .workspace
                        .blocks
                        .get_mut(&block)
                        .and_then(|node| node.fields.get_mut(&name))
                    {
                        field.text.clone_from(&text);
                    }
                    editor.finish(before_workspace, rt);
                    self.invalidate();
                    self.record(Change::SetField {
                        block: block.clone(),
                        field: name.clone(),
                        value: text,
                        id: None,
                    });
                    self.status("pasted field");
                    return;
                }
                let Some(value) = self.registers.get(register).cloned() else {
                    self.status("empty register");
                    return;
                };
                let buffer = self.buffer(editor);
                let Some(cursor) = self.cursor.clone() else {
                    return;
                };
                let pre = editor.workspace.clone();
                let head =
                    operators::paste_at_count(editor, &buffer, &value, &cursor, before, count);
                editor.finish(pre, rt);
                if let Some(head) = head {
                    self.set_cursor(Some(Position::Block(head)));
                    self.reveal_cursor(editor);
                }
                self.record(Change::Paste {
                    register: value,
                    before,
                    count,
                });
                self.status("pasted");
            }
            Simple::Undo => {
                for _ in 0..count.max(1) {
                    editor.history(false, rt);
                }
                self.invalidate();
                self.ensure_cursor(editor);
                self.reveal_cursor(editor);
            }
            Simple::Redo => {
                for _ in 0..count.max(1) {
                    editor.history(true, rt);
                }
                self.invalidate();
                self.ensure_cursor(editor);
                self.reveal_cursor(editor);
            }
            Simple::Dot => {
                for _ in 0..count.max(1) {
                    self.replay_dot(editor, rt);
                }
            }
            Simple::InsertBlock(intent) => {
                if let Some((block, name)) = self
                    .cursor
                    .as_ref()
                    .and_then(Position::field)
                    .map(|(block, name)| (block.to_owned(), name.to_owned()))
                {
                    self.open_field(editor, vim, &block, name, None);
                    return;
                }
                let buffer = self.buffer(editor);
                let Some(cursor) = self.cursor.clone() else {
                    return;
                };
                let placement = insert::Placement::from_intent(&buffer, &cursor, intent);
                self.picker = Some(Picker::new_with_intent(
                    editor,
                    placement,
                    false,
                    Some(intent),
                ));
                vim.mode = Mode::Insert;
            }
            Simple::EditValue { last } => {
                let buffer = self.buffer(editor);
                let Some(cursor) = self.cursor.clone() else {
                    return;
                };
                let before = editor.workspace.clone();
                let Some((block, field)) = insert::value_at(editor, &buffer, &cursor, last) else {
                    self.status("no argument");
                    return;
                };
                let created = !before.blocks.contains_key(&block);
                if !created && self.try_list_picker(editor, vim, app, &block, &field) {
                    return;
                }
                let pending = created.then(|| PendingChange {
                    before: Some(before),
                    subject: None,
                    count: 1,
                    placement: input_placement(editor, &block),
                    inserted: Some(block.clone()),
                    replacement: None,
                });
                self.open_field(editor, vim, &block, field, pending);
            }
            Simple::EditField => {
                let buffer = self.buffer(editor);
                let workspace = editor.workspace.clone();
                let Some(cursor) = self.cursor.clone() else {
                    return;
                };
                let Some((block, field)) = insert::enter_field(&buffer, &workspace, &cursor) else {
                    self.status("no field");
                    return;
                };
                if !self.try_list_picker(editor, vim, app, &block, &field) {
                    self.open_field(editor, vim, &block, field, None);
                }
            }
            Simple::Search { forward } => {
                self.open_search_line(vim, !forward);
            }
            Simple::SearchRepeat { forward } => {
                let Some(search) = self.search.clone() else {
                    self.status("no search");
                    return;
                };
                let backwards = if forward {
                    search.backwards
                } else {
                    !search.backwards
                };
                for _ in 0..count.max(1) {
                    self.search_move(editor, &search.query, backwards);
                }
            }
            Simple::SearchWord { forward } => {
                let buffer = self.buffer(editor);
                let Some(cursor) = self.cursor.clone() else {
                    return;
                };
                let Some(index) = motions::block_index(&buffer, &cursor) else {
                    return;
                };
                let query = motions::star_query(&buffer, index);
                self.search = Some(search::SearchState::new(query.clone(), !forward));
                for _ in 0..count.max(1) {
                    self.search_move(editor, &query, !forward);
                }
            }
            Simple::GotoDefinition => self.goto_definition(editor),
            Simple::JumpBack => {
                for _ in 0..count.max(1) {
                    if let Some(position) = self.jumps.back() {
                        self.set_cursor(Some(position));
                    }
                }
                if let Some(cursor) = self.cursor.clone() {
                    self.ensure_visible(editor, &cursor);
                }
            }
            Simple::JumpForward => {
                for _ in 0..count.max(1) {
                    if let Some(position) = self.jumps.forward() {
                        self.set_cursor(Some(position));
                    }
                }
                if let Some(cursor) = self.cursor.clone() {
                    self.ensure_visible(editor, &cursor);
                }
            }
            Simple::Center(where_) => self.center(editor, where_),
            Simple::ScrollHalf { down } => {
                let amount = editor.workspace_rect.height()
                    * 0.5
                    * count.max(1) as f32
                    * if down { 1.0 } else { -1.0 };
                self.scroll(editor, amount, true);
            }
            Simple::ScrollPage { down } => {
                let amount = editor.workspace_rect.height()
                    * 0.9
                    * count.max(1) as f32
                    * if down { 1.0 } else { -1.0 };
                self.scroll(editor, amount, true);
            }
            Simple::ScrollLine { down } => {
                let buffer = self.buffer(editor);
                let view = editor.view(editor.workspace_rect);
                let row = motions::row_height(&buffer, view) * count.max(1) as f32;
                self.scroll(editor, row * if down { 1.0 } else { -1.0 }, false);
            }
            Simple::Zoom(direction) => {
                let step = editor.options.zoom_step;
                let zoom = if direction > 0 {
                    editor.zoom * step
                } else {
                    editor.zoom / step
                };
                editor.zoom_to(editor.workspace_rect.center(), editor.workspace_rect, zoom);
            }
            Simple::RunStack => {
                let buffer = self.buffer(editor);
                if let Some(cursor) = self.cursor.as_ref()
                    && let Some(index) = motions::block_index(&buffer, cursor)
                {
                    let root = &buffer.blocks[buffer.root_of(index)].id;
                    crate::send(
                        rt,
                        json!({
                            "type": "ui",
                            "element": "stackclick",
                            "blockId": root,
                        }),
                    );
                    self.status("run");
                }
            }
            Simple::TabPayload { forward } => {
                vim.command_payload = Some(if forward { "gt" } else { "gT" }.into());
                self.status(if forward { "gt" } else { "gT" });
            }
            Simple::ChangeOlder => {
                if self.change_index > 0 {
                    self.change_index -= 1;
                }
                if let Some(position) = self.changes.get(self.change_index).cloned() {
                    self.set_cursor(Some(position));
                    self.reveal_cursor(editor);
                } else {
                    self.status("no older change");
                }
            }
            Simple::ChangeNewer => {
                if self.change_index + 1 < self.changes.len() {
                    self.change_index += 1;
                }
                if let Some(position) = self.changes.get(self.change_index).cloned() {
                    self.set_cursor(Some(position));
                    self.reveal_cursor(editor);
                } else {
                    self.status("no newer change");
                }
            }
            Simple::ReselectVisual => {
                if let Some((anchor, cursor, line)) = self.last_visual.clone() {
                    self.visual_anchor = Some(anchor);
                    self.set_cursor(Some(cursor));
                    self.visual_block = false;
                    vim.mode = if line { Mode::VisualLine } else { Mode::Visual };
                    self.status("gv");
                } else {
                    self.status("no visual selection");
                }
            }
            Simple::PasteSelect => {
                let Some(value) = self.registers.get(register).cloned() else {
                    self.status("empty register");
                    return;
                };
                let buffer = self.buffer(editor);
                let Some(cursor) = self.cursor.clone() else {
                    return;
                };
                self.note_change();
                let pre = editor.workspace.clone();
                let head =
                    operators::paste_at_count(editor, &buffer, &value, &cursor, false, count);
                editor.finish(pre, rt);
                if let Some(head) = head {
                    self.note_change();
                    self.set_cursor(Some(Position::Block(head.clone())));
                    if let Some(next) = editor
                        .workspace
                        .blocks
                        .get(&head)
                        .and_then(|b| b.next.clone())
                    {
                        self.set_cursor(Some(Position::Block(next)));
                    }
                    self.reveal_cursor(editor);
                }
                self.record(Change::Paste {
                    register: value,
                    before: false,
                    count,
                });
                self.status("gp");
            }
            Simple::VisualBlock => {
                self.enter_visual(editor, vim, false, count);
                vim.mode = Mode::VisualBlock;
                self.visual_block = true;
            }
            Simple::FlashJump(ch) => {
                let buffer = self.buffer(editor);
                let Some(cursor) = self.cursor.clone() else {
                    return;
                };
                let from = motions::block_index(&buffer, &cursor).unwrap_or(0);
                let needle = ch.to_lowercase().to_string();
                let len = buffer.blocks.len();
                let target = (1..=len)
                    .map(|offset| (from + offset) % len.max(1))
                    .find(|index| buffer.blocks[*index].search.contains(&needle));
                if let Some(target) = target {
                    let position = Position::Block(buffer.blocks[target].id.clone());
                    self.set_cursor(Some(position.clone()));
                    self.reveal_cursor(editor);
                    self.status(format!("flash {ch}"));
                } else {
                    self.status(format!("no label with {ch}"));
                }
            }
            Simple::SetMark(name) => {
                if let Some(cursor) = self.cursor.clone() {
                    self.marks.set(name, cursor);
                    self.status(format!("mark {name}"));
                }
            }
            Simple::JumpMark(name) => {
                if let Some(position) = self.marks.get(name).cloned() {
                    if editor.workspace.blocks.contains_key(position.block()) {
                        self.set_cursor(Some(position));
                        self.ensure_visible(editor, &self.cursor.clone().unwrap());
                    } else {
                        self.marks.remove(name);
                        self.status("mark gone");
                    }
                } else {
                    self.status("mark missing");
                }
            }
            Simple::RecordMacro(name) => {
                if self.macros.is_recording() {
                    self.macros.stop();
                    self.status("macro saved");
                } else {
                    self.macros.start(name);
                    self.status(format!("recording q{name}"));
                }
            }
            Simple::PlayMacro(name) => {
                let name = name.or_else(|| self.macros.last());
                let Some(name) = name else {
                    self.status("no macro");
                    return;
                };
                let Some(keys) = self.macros.get(name).map(<[KeyInput]>::to_vec) else {
                    self.status("no macro");
                    return;
                };
                self.macros.set_last(name);
                if !self.macros.enter_replay() {
                    self.status("macro recursion");
                    return;
                }
                for _ in 0..count.max(1) {
                    for key in &keys {
                        let output = self.parser.feed(*key);
                        match output {
                            Output::Pending | Output::Cancel => {}
                            Output::Motion { motion, count } => {
                                self.parser.reset();
                                let motion = match (motion, vim.settings.navigation) {
                                    (Motion::Next, Navigation::Stack) => Motion::NextStack,
                                    (Motion::Prev, Navigation::Stack) => Motion::PrevStack,
                                    (motion, _) => motion,
                                };
                                self.motion(editor, vim, &motion, count);
                            }
                            Output::Operator {
                                op,
                                subject,
                                count,
                                register,
                            } => {
                                self.parser.reset();
                                self.operator(editor, vim, app, rt, op, subject, count, register);
                            }
                            Output::Visual { line, count } => {
                                self.parser.reset();
                                self.enter_visual(editor, vim, line, count);
                            }
                            Output::Simple {
                                kind,
                                count,
                                register,
                            } => {
                                self.parser.reset();
                                self.simple(editor, vim, app, rt, kind, count, register);
                            }
                        }
                    }
                }
                self.macros.leave_replay();
            }
            Simple::RepeatFind { forward } => {
                if let Some((fwd, till, ch)) = self.last_find {
                    let motion = Motion::Find {
                        forward: if forward { fwd } else { !fwd },
                        till,
                        ch,
                    };
                    self.motion(editor, vim, &motion, count);
                }
            }
            Simple::Command => {
                vim.mode = Mode::Command;
                vim.command = Some(rw_vim::CommandLineState::new(rw_vim::CommandKind::Command));
            }
        }
    }

    fn replay_dot(&mut self, editor: &mut Editor, rt: &mut dyn Runtime) {
        let Some(change) = self.last_change.clone() else {
            return;
        };
        match change {
            Change::Delete { subject, count } => {
                let buffer = self.buffer(editor);
                let Some(cursor) = self.cursor.clone() else {
                    return;
                };
                let selection = self.selection(editor, &buffer, &cursor, &subject, count);
                self.delete_blocks(
                    editor,
                    rt,
                    &buffer,
                    &selection.blocks,
                    Op::Delete,
                    &subject,
                    count,
                    None,
                );
            }
            Change::Paste {
                register,
                before,
                count,
            } => {
                let buffer = self.buffer(editor);
                let Some(cursor) = self.cursor.clone() else {
                    return;
                };
                let pre = editor.workspace.clone();
                let head =
                    operators::paste_at_count(editor, &buffer, &register, &cursor, before, count);
                editor.finish(pre, rt);
                if let Some(head) = head {
                    self.set_cursor(Some(Position::Block(head)));
                }
            }
            Change::Insert {
                register,
                placement,
                intent,
            } => {
                let buffer = self.buffer(editor);
                let Some(cursor) = self.cursor.clone() else {
                    return;
                };
                let placement = intent
                    .map(|intent| insert::Placement::from_intent(&buffer, &cursor, intent))
                    .unwrap_or(placement);
                let pre = editor.workspace.clone();
                let head = insert::place(editor, &register, &placement);
                editor.finish(pre, rt);
                if let Some(head) = head {
                    self.set_cursor(Some(Position::Block(head)));
                }
            }
            Change::Replace {
                subject,
                count,
                register,
                placement,
            } => {
                let buffer = self.buffer(editor);
                let Some(cursor) = self.cursor.clone() else {
                    return;
                };
                let pre = editor.workspace.clone();
                if let Some(subject) = subject.clone() {
                    let selection = self.selection(editor, &buffer, &cursor, &subject, count);
                    if !selection.blocks.is_empty() {
                        operators::delete(editor, &buffer, &selection.blocks);
                    }
                }
                if let Some(register) = register {
                    let placement = placement
                        .clone()
                        .unwrap_or(insert::Placement::After(cursor.clone()));
                    insert::place(editor, &register, &placement);
                }
                editor.finish(pre, rt);
                self.ensure_cursor(editor);
                self.reveal_cursor(editor);
            }
            Change::Substitute(subst) => {
                let Some(cursor) = self.cursor.clone() else {
                    return;
                };
                self.note_change();
                let before = editor.workspace.clone();
                ex_commands::apply_substitute_ids(
                    &mut editor.workspace,
                    &[cursor.block().clone()],
                    &subst,
                );
                editor.finish(before, rt);
                self.invalidate();
            }
            Change::SetField {
                block,
                field,
                value,
                id,
            } => {
                let cursor_block = self.cursor.as_ref().map(|cursor| cursor.block().clone());
                let target = cursor_block
                    .filter(|cursor| {
                        editor
                            .workspace
                            .blocks
                            .get(cursor)
                            .is_some_and(|node| node.fields.contains_key(&field))
                    })
                    .unwrap_or(block);
                let before = editor.workspace.clone();
                let mut changed = false;
                if let Some(node) = editor.workspace.blocks.get_mut(&target)
                    && let Some(entry) = node.fields.get_mut(&field)
                {
                    entry.text.clone_from(&value);
                    entry.id.clone_from(&id);
                    changed = true;
                }
                if changed {
                    editor.layout_dirty = true;
                    editor.finish(before, rt);
                    self.invalidate();
                }
            }
        }
    }

    fn search_move(&mut self, editor: &mut Editor, query: &str, backwards: bool) {
        let buffer = self.buffer(editor);
        let from = self
            .cursor
            .as_ref()
            .and_then(|cursor| motions::block_index(&buffer, cursor));
        let Some(index) = search::find(&buffer, from, query, backwards) else {
            self.status("not found");
            return;
        };
        self.jumps.push(
            self.cursor
                .clone()
                .unwrap_or_else(|| Position::Block(buffer.blocks[index].id.clone())),
        );
        self.set_cursor(Some(Position::Block(buffer.blocks[index].id.clone())));
        self.ensure_visible(editor, &self.cursor.clone().unwrap());
    }

    fn goto_definition(&mut self, editor: &mut Editor) {
        let buffer = self.buffer(editor);
        let Some(cursor) = self.cursor.clone() else {
            return;
        };
        let Some(index) = motions::block_index(&buffer, &cursor) else {
            return;
        };
        let mut current = Some(index);
        let mut code = None;
        while let Some(index) = current {
            let info = &buffer.blocks[index];
            if info.opcode == "procedures_call" {
                code = editor
                    .workspace
                    .blocks
                    .get(&info.id)
                    .and_then(|block| block.mutation.as_ref())
                    .and_then(|mutation| mutation.attr("proccode"))
                    .map(str::to_owned);
                break;
            }
            current = info
                .parent
                .as_ref()
                .and_then(|socket| buffer.get(socket.parent()))
                .map(|parent| parent.preorder);
        }
        let Some(code) = code else {
            self.status("not a call");
            return;
        };
        let target = editor.workspace.blocks.iter().find_map(|(id, block)| {
            if block.opcode != "procedures_definition" {
                return None;
            }
            let proto = block.inputs.get("custom_block")?.visible()?;
            let proccode = editor
                .workspace
                .blocks
                .get(proto)?
                .mutation
                .as_ref()?
                .attr("proccode")?;
            (proccode == code).then_some(id.clone())
        });
        if let Some(target) = target {
            self.jumps.push(cursor);
            self.set_cursor(Some(Position::Block(target.clone())));
            self.ensure_visible(editor, &Position::Block(target));
            self.status("definition");
        } else {
            self.status("definition not found");
        }
    }

    fn center(&mut self, editor: &mut Editor, where_: Center) {
        let buffer = self.buffer(editor);
        let Some(cursor) = self.cursor.clone() else {
            return;
        };
        let Some(rect) = buffer::world_rect_for(&cursor, &buffer) else {
            return;
        };
        let target = match where_ {
            Center::Middle => editor.workspace_rect.center(),
            Center::Top => pos2(
                editor.workspace_rect.center().x,
                editor.workspace_rect.top() + 80.0,
            ),
            Center::Bottom => pos2(
                editor.workspace_rect.center().x,
                editor.workspace_rect.bottom() - 80.0,
            ),
        };
        let view = editor.view(editor.workspace_rect);
        let current = view.point(rect.center());
        editor.pan += target - current;
        self.clamp_pan(editor);
    }

    fn scroll(&mut self, editor: &mut Editor, amount: f32, move_cursor: bool) {
        editor.pan.y += amount;
        self.clamp_pan(editor);
        if move_cursor {
            let buffer = self.buffer(editor);
            let view = editor.view(editor.workspace_rect);
            if let Some(index) =
                motions::nearest_to_point(&buffer, view, editor.workspace_rect.center())
            {
                self.set_cursor(Some(Position::Block(buffer.blocks[index].id.clone())));
            }
        }
    }

    fn clamp_pan(&self, editor: &mut Editor) {
        let bounds = editor.layout.bounds.unwrap_or(Rect::from_pos(Pos2::ZERO));
        let (min, max) =
            crate::input::scroll_limits(bounds * editor.zoom, editor.workspace_rect.size());
        editor.pan = editor.pan.clamp(
            min - editor.hide_flyout_origin_offset,
            max - editor.hide_flyout_origin_offset,
        );
    }

    fn paint(&mut self, ctx: &Context, editor: &Editor, vim: &VimState) {
        let Some(cursor) = self.cursor.clone() else {
            return;
        };
        // `vim_input` and `vim_focus` may both run in one frame; paint the cursor once.
        let frame = ctx.cumulative_frame_nr();
        let guard = EguiId::unique("rw-vim-block-cursor-frame");
        if ctx.data(|data| data.get_temp::<u64>(guard)) == Some(frame) {
            return;
        }
        ctx.data_mut(|data| data.insert_temp(guard, frame));
        let buffer = self.buffer(editor);
        let view = editor.view(editor.workspace_rect);
        let layer = LayerId::new(Order::Foreground, EguiId::unique("rw-vim-block-cursor"));
        let painter = ctx.layer_painter(layer);
        let color = if vim.mode.is_visual() {
            Color32::from_rgb(0x60, 0xA5, 0xFA)
        } else {
            Color32::from_rgb(0xFF, 0x5C, 0x5C)
        };
        if let Some(selection) = self.visual_selection(&buffer) {
            for index in selection.blocks {
                let rect = view.rect(buffer.blocks[index].rect);
                painter.rect_filled(rect, CornerRadius::same(4), color.gamma_multiply(0.16));
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(4),
                    Stroke::new(1.0, color.gamma_multiply(0.5)),
                    StrokeKind::Inside,
                );
            }
        }
        if let Some(rect) = buffer::position_rect(&cursor, &buffer, view) {
            let rect = rect.expand(2.0);
            painter.rect_stroke(
                rect,
                CornerRadius::same(4),
                Stroke::new(2.5, color),
                StrokeKind::Outside,
            );
        }
        if !self.last_status.is_empty() {
            painter.text(
                editor.workspace_rect.left_top() + vec2(8.0, 8.0),
                Align2::LEFT_TOP,
                &self.last_status,
                egui::FontId::monospace(12.0),
                color,
            );
        }
    }

    fn show_picker(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        editor: &mut Editor,
        app: &AppState,
        rt: &mut dyn Runtime,
    ) {
        let Some(mut picker) = self.picker.take() else {
            return;
        };
        if picker.choices.is_empty() {
            picker.choices = insert::choices(editor);
        }
        let mut commit = false;
        let mut cancel = false;
        let id = EguiId::unique("rw-vim-block-picker");
        let cursor = self.cursor.clone();
        let buffer = self.buffer(editor);
        let anchor = cursor
            .as_ref()
            .and_then(|cursor| {
                buffer::position_rect(cursor, &buffer, editor.view(editor.workspace_rect))
            })
            .map_or(editor.workspace_rect.center(), |rect| {
                rect.left_bottom() + vec2(0.0, 8.0)
            });
        let width = 360.0_f32
            .min(editor.workspace_rect.width() - 16.0)
            .max(200.0);
        let visible: Vec<insert::PickerChoice> = picker.visible().into_iter().cloned().collect();
        egui::Area::new(id)
            .order(Order::Foreground)
            .fixed_pos(pos2(
                anchor.x.clamp(
                    editor.workspace_rect.left() + 8.0,
                    (editor.workspace_rect.right() - width - 8.0)
                        .max(editor.workspace_rect.left() + 8.0),
                ),
                anchor.y.clamp(
                    editor.workspace_rect.top() + 8.0,
                    (editor.workspace_rect.bottom() - 260.0).max(editor.workspace_rect.top() + 8.0),
                ),
            ))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width);
                    // Consume navigation before the text edit sees the events.
                    let (down, up, enter, escape) = ui.input_mut(|input| {
                        (
                            input.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                            input.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                            input.consume_key(egui::Modifiers::NONE, Key::Enter),
                            input.consume_key(egui::Modifiers::NONE, Key::Escape),
                        )
                    });
                    let response = ui.add(
                        TextEdit::singleline(&mut picker.query)
                            .id(id.with("query"))
                            .hint_text("block name")
                            .desired_width(width)
                            .lock_focus(true)
                            .return_key(None),
                    );
                    if picker.focus || !ui.memory(|memory| memory.has_focus(id.with("query"))) {
                        response.request_focus();
                        picker.focus = false;
                    }
                    if response.changed() {
                        picker.selected = 0;
                    }
                    if down {
                        picker.move_selection(1);
                    }
                    if up {
                        picker.move_selection(-1);
                    }
                    if escape {
                        cancel = true;
                    }
                    if enter {
                        commit = true;
                    }
                    egui::ScrollArea::vertical()
                        .max_height(240.0)
                        .show(ui, |ui| {
                            for (index, choice) in visible.iter().take(80).enumerate() {
                                let selected = index == picker.selected;
                                let text = if choice.category.is_empty() {
                                    format!("{}   ·   {}", choice.label, choice.opcode)
                                } else {
                                    format!(
                                        "{}   ·   {}  [{}]",
                                        choice.label, choice.opcode, choice.category
                                    )
                                };
                                let label = RichText::new(text).monospace().color(if selected {
                                    ui.visuals().strong_text_color()
                                } else {
                                    ui.visuals().text_color()
                                });
                                let response = ui.selectable_label(selected, label);
                                if response.clicked() {
                                    picker.selected = index;
                                    commit = true;
                                }
                            }
                        });
                });
            });
        if commit {
            if let Some(choice) = picker.selected_choice() {
                self.commit_picker(editor, vim, app, rt, picker, choice);
            } else {
                self.cancel_picker(editor, rt);
            }
            vim.mode = Mode::Normal;
        } else if cancel {
            self.cancel_picker(editor, rt);
            vim.mode = Mode::Normal;
        } else {
            self.picker = Some(picker);
        }
    }

    fn commit_picker(
        &mut self,
        editor: &mut Editor,
        vim: &mut VimState,
        app: &AppState,
        rt: &mut dyn Runtime,
        picker: Picker,
        choice: insert::PickerChoice,
    ) {
        let _ = (vim, app);
        let before = self
            .pending_change
            .as_mut()
            .and_then(|pending| pending.before.take())
            .unwrap_or_else(|| editor.workspace.clone());
        self.note_change();
        let pre_insert = editor.workspace.clone();
        let head = insert::insert_choice(editor, &choice, &picker.placement);
        editor.finish(before, rt);
        let inserted_register = head
            .as_ref()
            .and_then(|_| insert::register_from(&editor.flyout.workspace, &choice.root, editor));
        if let Some(pending) = &mut self.pending_change {
            pending.inserted = head.clone();
            pending.replacement = inserted_register.clone();
        }
        if let Some(head) = head.clone() {
            self.set_cursor(Some(Position::Block(head)));
            self.reveal_cursor(editor);
        }
        if self.pending_change.is_some() {
            self.finalize_pending(editor, rt, true);
        } else {
            let register = inserted_register.clone();
            if let Some(register) = register {
                self.record(Change::Insert {
                    register,
                    placement: picker.placement,
                    intent: picker.intent,
                });
            }
        }
        self.invalidate();
        let _ = pre_insert;
        self.status(format!("inserted {}", choice.opcode));
    }

    fn cancel_picker(&mut self, editor: &mut Editor, rt: &mut dyn Runtime) {
        let Some(pending) = self.pending_change.take() else {
            return;
        };
        if let Some(before) = pending.before {
            editor.finish(before, rt);
        }
        if let Some(subject) = pending.subject {
            self.record(Change::Delete {
                subject,
                count: pending.count,
            });
        }
        self.invalidate();
    }

    fn show_list_picker(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        editor: &mut Editor,
        _app: &AppState,
        rt: &mut dyn Runtime,
    ) {
        let Some(mut picker) = self.list_picker.take() else {
            return;
        };
        let mut commit = false;
        let mut cancel = false;
        let anchor = editor
            .layout
            .block(&picker.block)
            .map(|placed| {
                editor
                    .view(editor.workspace_rect)
                    .rect(placed.bounds)
                    .right_top()
            })
            .unwrap_or_else(|| editor.workspace_rect.center());
        let width = picker
            .options
            .iter()
            .map(|(label, _)| label.chars().count())
            .max()
            .unwrap_or(8)
            .clamp(8, 48) as f32
            * 8.0;
        egui::Area::new(EguiId::unique("rw-vim-list-picker"))
            .order(Order::Foreground)
            .fixed_pos(pos2(
                anchor.x.min(editor.workspace_rect.right() - width - 16.0),
                anchor.y,
            ))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width.max(160.0));
                    let (down, up, enter, escape) = ui.input_mut(|input| {
                        (
                            input.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                            input.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                            input.consume_key(egui::Modifiers::NONE, Key::Enter),
                            input.consume_key(egui::Modifiers::NONE, Key::Escape),
                        )
                    });
                    if down {
                        picker.move_selection(1);
                    }
                    if up {
                        picker.move_selection(-1);
                    }
                    if escape {
                        cancel = true;
                    }
                    if enter {
                        commit = true;
                    }
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for (index, (label, _)) in picker.options.iter().enumerate() {
                                if ui
                                    .selectable_label(index == picker.selected, label)
                                    .clicked()
                                {
                                    picker.selected = index;
                                    commit = true;
                                }
                            }
                        });
                });
            });
        if commit {
            if let Some((label, value)) = picker.current() {
                if value == crate::definitions::CALLBACK_OPTION_VALUE {
                    crate::raw(rt, "recordSound", json!([]));
                    vim.mode = Mode::Normal;
                    return;
                }
                self.note_change();
                let before = editor.workspace.clone();
                if insert::apply_menu(editor, &picker.block, &picker.field, &label, &value) {
                    if let Some(pending) = self.pending_change.take()
                        && let Some(pre_delete) = pending.before
                    {
                        editor.finish(pre_delete, rt);
                    } else {
                        editor.finish(before, rt);
                    }
                    self.invalidate();
                    let (updated, id) = editor
                        .workspace
                        .blocks
                        .get(&picker.block)
                        .and_then(|block| block.fields.get(&picker.field))
                        .map(|field| (field.text.clone(), field.id.clone()))
                        .unwrap_or_default();
                    self.record(Change::SetField {
                        block: picker.block.clone(),
                        field: picker.field.clone(),
                        value: updated,
                        id,
                    });
                }
            }
            vim.mode = Mode::Normal;
        } else if cancel {
            vim.mode = Mode::Normal;
        } else {
            self.list_picker = Some(picker);
        }
        let _ = rt;
    }
}

fn input_placement(editor: &Editor, block: &str) -> insert::Placement {
    if let Some(socket) = editor.workspace.parent_of(block)
        && let Socket::Input(holder, name) = socket
    {
        return insert::Placement::Input { holder, name };
    }
    insert::Placement::After(Position::Block(block.to_owned()))
}

trait TapLine {
    fn tap_line(self, line: bool) -> Self;
}

impl TapLine for motions::Selection {
    fn tap_line(self, _line: bool) -> Self {
        self
    }
}

const VIM_HELP: &[(&str, &str)] = &[
    ("h / l", "previous / next argument, field or empty slot"),
    ("j / k", "next / previous block (pre-order)"),
    ("w / b", "next / previous stack head"),
    ("0 / $", "first / last block of the current stack"),
    ("gg / G / {n}gg", "first / last / nth stack"),
    ("H / M / L", "viewport top / middle / bottom"),
    ("Ctrl+d/u/f/b/e/y", "scroll half page / page / line"),
    ("x / dd / D", "delete block / line / to end"),
    ("yy / Y", "yank current block / line"),
    ("p / P", "paste after / before"),
    ("u / Ctrl+r", "undo / redo"),
    ("d/y/c {motion}", "operator + motion"),
    ("iw aw ib ab is as ic ac iB aB iS aS", "text objects"),
    (
        "i / a / o / O",
        "insert before / inside-end / below / above",
    ),
    ("I / A", "edit first / last argument"),
    ("Enter", "edit field"),
    (
        "v / V / Ctrl+v / o",
        "visual / line visual / block visual / swap ends",
    ),
    ("gv", "reselect last visual range"),
    ("g; / g,", "older / newer change"),
    ("gp", "paste and select"),
    ("/ ? n N * #", "search"),
    ("m{a-z} / '{a-z}", "set / jump mark"),
    ("q{a-z} / @{a-z} / @@", "record / replay macro"),
    ("gd", "go to custom-block definition"),
    ("Ctrl+o / Ctrl+i", "jump back / forward"),
    ("zz / zt / zb", "center / top / bottom"),
    ("+ / -", "zoom in / out"),
    ("r", "run the script under the cursor"),
    ("f/t/F/T ;/,", "label search / repeat"),
    ("s{char}", "flash jump to a matching label"),
    ("gt / gT", "next / previous editor tab"),
    ("%", "parent / first child"),
    ("{ } ( )", "C-block / argument boundary"),
    (".", "repeat last change"),
];
