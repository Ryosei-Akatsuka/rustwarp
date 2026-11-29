//! Block-workspace `:` commands.
//!
//! The app shell owns window/tab/theme commands; this module owns commands whose subject is the
//! block workspace: ranges, delete/yank/put, `:normal`, `:s`, `:g`, variables, formatting,
//! custom-block definition, and the runtime shortcuts that are useful while editing blocks.

use egui::Context;
use rw_bridge::Runtime;
use rw_core::{AppState, Command};
use rw_vim::{CommandKind, ExCommand, ExRange, Mode, VimState};

use super::buffer::{Buffer, Position};
use super::{Change, Subject, operators};
use crate::Editor;
use crate::model::{Id, Variable, Workspace};

impl Editor {
    /// Execute one `:` command line for the block workspace.
    ///
    /// Returns `true` only when the command belongs to this surface. App-shell commands return
    /// `false` so the integrator can dispatch them to `rw_app::vim::run_command`.
    pub fn vim_command(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        app: &AppState,
        rt: &mut dyn Runtime,
        line: &str,
    ) -> bool {
        if !vim.enabled || !matches!(vim.scope, rw_vim::Scope::Workspace | rw_vim::Scope::Editor) {
            return false;
        }
        if vim.last_command_kind == Some(CommandKind::Search) {
            let handled = self.finish_search(vim, line);
            if handled {
                ctx.request_repaint();
            }
            return handled;
        }
        let Some(buffer) = self.ex_buffer() else {
            return false;
        };
        let current = self
            .vim
            .cursor
            .as_ref()
            .and_then(|cursor| buffer.get(cursor.block()))
            .map(|block| block.preorder as u32 + 1)
            .unwrap_or(1);
        let Some(mut command) = parse_command(line, buffer.blocks.len() as u32, current) else {
            return false;
        };
        // `$` is not a range token in `rw_vim::ExCommand`; resolve the common leading forms
        // before parsing so `:$d`, `:.,$y`, and `:1,$normal x` work.
        command.args = command.args.trim().to_owned();
        let name = command.name.as_str();
        let handled = match name {
            "d" | "delete" => self.ex_delete(vim, rt, &command),
            "y" | "yank" => self.ex_yank(vim, &command),
            "put" | "pu" => self.ex_put(vim, rt, &command),
            "normal" | "norm" => self.ex_normal(vim, app, rt, &command),
            "s" | "substitute" => self.ex_substitute(vim, rt, &command),
            "g" | "global" | "v" | "vglobal" => self.ex_global(vim, app, rt, &command),
            "mk" | "make" => self.ex_make(vim, rt, &command),
            "rename" => self.ex_rename(vim, rt, &command),
            "format" | "fmt" => {
                self.vim.note_change();
                self.cleanup_plus(None, rt);
                self.vim.status("formatted");
                self.vim_message(vim, "formatted");
                true
            }
            "define" => {
                self.dialog = Some(crate::widgets::Dialog::Procedure(Default::default()));
                self.vim_message(vim, "define");
                true
            }
            "sprite" => self.ex_sprite(vim, app, rt, &command),
            "stage" => self.ex_stage(vim, app, rt),
            "run" => {
                rt.send(Command::GreenFlag);
                self.vim_message(vim, "green flag");
                true
            }
            "stop" => {
                rt.send(Command::StopAll);
                self.vim_message(vim, "stop all");
                true
            }
            "broadcast" => self.ex_broadcast(vim, rt, &command),
            // App/domain commands owned elsewhere: `:set`, `:help`, `:q`, `:theme`, `:addons`, …
            _ => false,
        };
        if handled {
            vim.mode = Mode::Normal;
            vim.command = None;
            vim.last_command_kind = None;
            self.vim.invalidate();
            ctx.request_repaint();
        }
        handled
    }

    fn finish_search(&mut self, vim: &mut VimState, line: &str) -> bool {
        let query = line.trim().to_owned();
        let query = if query.is_empty() {
            self.vim
                .search
                .as_ref()
                .map(|search| search.query.clone())
                .unwrap_or_default()
        } else {
            query
        };
        if !query.is_empty() {
            if self.vim.search_history.last() != Some(&query) {
                self.vim.search_history.push(query.clone());
                if self.vim.search_history.len() > 100 {
                    self.vim.search_history.remove(0);
                }
            }
            let backwards = vim.search_backwards;
            self.vim.search = Some(super::search::SearchState::new(query.clone(), backwards));
            let mut state = std::mem::take(&mut self.vim);
            state.search_move(self, &query, backwards);
            self.vim = state;
            self.vim_message(vim, format!("/{query}"));
        }
        vim.mode = Mode::Normal;
        vim.command = None;
        vim.last_command_kind = None;
        true
    }

    fn ex_delete(&mut self, vim: &mut VimState, rt: &mut dyn Runtime, command: &ExCommand) -> bool {
        let Some(buffer) = self.ex_buffer() else {
            self.vim_message(vim, "empty workspace");
            return true;
        };
        let indices = self.ex_indices(&buffer, command.range.clone());
        if indices.is_empty() {
            self.vim_message(vim, "no blocks");
            return true;
        }
        self.vim.note_change();
        let before = self.workspace.clone();
        let outcome = operators::delete(self, &buffer, &indices);
        self.finish(before, rt);
        if let Some(register) = outcome.register {
            self.vim.registers.store(None, register, false);
        }
        let count = indices.len();
        self.vim.set_cursor(outcome.anchor.map(Position::Block));
        self.ex_ensure_cursor();
        self.vim.record(Change::Delete {
            subject: Subject::VisualRange {
                line: false,
                blocks: count,
            },
            count: 1,
        });
        self.vim_message(vim, format!("deleted {count}"));
        true
    }

    fn ex_yank(&mut self, vim: &mut VimState, command: &ExCommand) -> bool {
        let Some(buffer) = self.ex_buffer() else {
            return true;
        };
        let indices = self.ex_indices(&buffer, command.range.clone());
        if indices.is_empty() {
            self.vim_message(vim, "no blocks");
            return true;
        }
        if let Some(register) = operators::yank(self, &buffer, &indices) {
            self.vim.registers.store(None, register, true);
            self.vim_message(vim, format!("yanked {}", indices.len()));
        }
        true
    }

    fn ex_put(&mut self, vim: &mut VimState, rt: &mut dyn Runtime, _command: &ExCommand) -> bool {
        let Some(register) = self.vim.registers.get(None).cloned() else {
            self.vim_message(vim, "empty register");
            return true;
        };
        let Some(cursor) = self.vim.cursor.clone() else {
            self.vim_message(vim, "no cursor");
            return true;
        };
        self.vim.note_change();
        let before = self.workspace.clone();
        let head = match &cursor {
            Position::Block(block) => operators::paste_after(self, &register, block),
            Position::Input { block, .. } | Position::Field { block, .. } => {
                operators::paste_after(self, &register, block)
            }
        };
        self.finish(before, rt);
        if let Some(head) = head {
            self.vim.set_cursor(Some(Position::Block(head)));
            self.ex_reveal_cursor();
        }
        self.vim.record(Change::Paste {
            register,
            before: false,
            count: 1,
        });
        self.vim_message(vim, "put");
        true
    }

    fn ex_normal(
        &mut self,
        vim: &mut VimState,
        app: &AppState,
        rt: &mut dyn Runtime,
        command: &ExCommand,
    ) -> bool {
        let keys = command.args.trim();
        if keys.is_empty() {
            self.vim_message(vim, "usage: :normal <keys>");
            return true;
        }
        let Some(buffer) = self.ex_buffer() else {
            return true;
        };
        let indices = self.ex_indices(&buffer, command.range.clone());
        if indices.is_empty() {
            self.vim_message(vim, "no blocks");
            return true;
        }
        self.vim.note_change();
        let undo_len = self.history.undo.len();
        let mut state = std::mem::take(&mut self.vim);
        let mut mutated = false;
        for index in indices {
            state.set_cursor(Some(Position::Block(buffer.blocks[index].id.clone())));
            if state.feed_normal_string(self, vim, app, rt, keys) {
                mutated = true;
            }
        }
        self.vim = state;
        // `:normal` is one command: keep the first undo snapshot and drop the per-key ones.
        if self.history.undo.len() > undo_len + 1 {
            self.history.undo.truncate(undo_len + 1);
        }
        self.vim.invalidate();
        self.vim_message(
            vim,
            if mutated {
                format!(":normal {keys}")
            } else {
                "normal: no change".to_owned()
            },
        );
        true
    }

    fn ex_substitute(
        &mut self,
        vim: &mut VimState,
        rt: &mut dyn Runtime,
        command: &ExCommand,
    ) -> bool {
        let Some(subst) = parse_substitute(&command.args) else {
            self.vim_message(vim, "usage: :s/old/new/[gi]");
            return true;
        };
        let Some(buffer) = self.ex_buffer() else {
            return true;
        };
        let indices = self.ex_indices(&buffer, command.range.clone());
        let ids: Vec<Id> = indices
            .iter()
            .filter_map(|index| buffer.blocks.get(*index).map(|block| block.id.clone()))
            .collect();
        if ids.is_empty() {
            self.vim_message(vim, "no blocks");
            return true;
        }
        self.vim.note_change();
        let before = self.workspace.clone();
        let count = apply_substitute_ids(&mut self.workspace, &ids, &subst);
        self.finish(before, rt);
        self.vim.record(Change::Substitute(subst.clone()));
        self.vim_message(vim, format!("substituted {count}"));
        true
    }

    fn ex_global(
        &mut self,
        vim: &mut VimState,
        app: &AppState,
        rt: &mut dyn Runtime,
        command: &ExCommand,
    ) -> bool {
        let Some((pattern, subcommand)) = parse_global(&command.args) else {
            self.vim_message(vim, "usage: :g/pat/cmd");
            return true;
        };
        let Some(buffer) = self.ex_buffer() else {
            return true;
        };
        let range = self.ex_indices(&buffer, command.range.clone().or(Some(ExRange::All)));
        let needle = pattern.to_lowercase();
        let ids: Vec<Id> = range
            .into_iter()
            .filter_map(|index| buffer.blocks.get(index))
            .filter(|block| {
                let matched = block.search.contains(&needle);
                if command.is("v") || command.is("vglobal") {
                    !matched
                } else {
                    matched
                }
            })
            .map(|block| block.id.clone())
            .collect();
        if ids.is_empty() {
            self.vim_message(vim, "no matching blocks");
            return true;
        }
        let indices: Vec<usize> = ids
            .iter()
            .filter_map(|id| buffer.get(id).map(|block| block.preorder))
            .collect();
        let sub = subcommand.trim();
        let (sub_name, sub_args) = if sub.starts_with("s")
            && sub
                .chars()
                .nth(1)
                .is_some_and(|ch| !ch.is_ascii_alphanumeric() && !ch.is_whitespace())
        {
            ("s", &sub[1..])
        } else {
            sub.split_once(char::is_whitespace)
                .map_or((sub, ""), |(name, args)| (name, args.trim()))
        };
        let handled = match sub_name {
            "d" | "delete" => {
                self.vim.note_change();
                let before = self.workspace.clone();
                let outcome = operators::delete(self, &buffer, &indices);
                self.finish(before, rt);
                if let Some(register) = outcome.register {
                    self.vim.registers.store(None, register, false);
                }
                self.vim.set_cursor(outcome.anchor.map(Position::Block));
                self.ex_ensure_cursor();
                self.vim.record(Change::Delete {
                    subject: Subject::VisualRange {
                        line: false,
                        blocks: indices.len(),
                    },
                    count: 1,
                });
                self.vim_message(vim, format!("deleted {}", indices.len()));
                true
            }
            "s" | "substitute" => {
                let args = if sub_args.is_empty() {
                    sub.to_owned()
                } else {
                    sub_args.to_owned()
                };
                let Some(subst) = parse_substitute(&args) else {
                    self.vim_message(vim, "usage: :g/pat/s/old/new/");
                    return true;
                };
                self.vim.note_change();
                let before = self.workspace.clone();
                let count = apply_substitute_ids(&mut self.workspace, &ids, &subst);
                self.finish(before, rt);
                self.vim.record(Change::Substitute(subst));
                self.vim_message(vim, format!("substituted {count}"));
                true
            }
            "normal" | "norm" => {
                self.vim.note_change();
                let undo_len = self.history.undo.len();
                let mut state = std::mem::take(&mut self.vim);
                let mut mutated = false;
                for index in &indices {
                    state.set_cursor(Some(Position::Block(buffer.blocks[*index].id.clone())));
                    if state.feed_normal_string(self, vim, app, rt, sub_args) {
                        mutated = true;
                    }
                }
                self.vim = state;
                if self.history.undo.len() > undo_len + 1 {
                    self.history.undo.truncate(undo_len + 1);
                }
                self.vim_message(
                    vim,
                    if mutated {
                        format!("global normal {sub_args}")
                    } else {
                        "global normal: no change".to_owned()
                    },
                );
                true
            }
            _ => {
                self.vim_message(vim, format!("unsupported :g command: {sub_name}"));
                true
            }
        };
        let _ = pattern;
        handled
    }

    fn ex_make(&mut self, vim: &mut VimState, rt: &mut dyn Runtime, command: &ExCommand) -> bool {
        let words = split_words(&command.args);
        let Some(kind_word) = words.first() else {
            self.vim_message(vim, "usage: :mk var|list <name>");
            return true;
        };
        let kind = match kind_word.as_str() {
            "var" | "variable" => "",
            "list" => "list",
            _ => {
                self.vim_message(vim, "usage: :mk var|list <name>");
                return true;
            }
        };
        let mut name_parts = Vec::new();
        let mut local = false;
        let mut cloud = false;
        for word in words.iter().skip(1) {
            match word.as_str() {
                "-l" | "--local" => local = true,
                "-c" | "--cloud" => cloud = true,
                _ => name_parts.push(word.clone()),
            }
        }
        let name = name_parts.join(" ");
        if name.is_empty() {
            self.vim_message(vim, "usage: :mk var|list <name>");
            return true;
        }
        if self
            .workspace
            .variables
            .values()
            .any(|variable| variable.kind == kind && variable.name == name)
        {
            self.vim_message(vim, format!("{name} already exists"));
            return true;
        }
        let id = self.new_id();
        self.vim.note_change();
        let before = self.workspace.clone();
        self.workspace.variables.insert(
            id,
            Variable {
                name: name.clone(),
                kind: kind.to_owned(),
                local,
                cloud: kind.is_empty() && cloud && !local,
            },
        );
        self.finish(before, rt);
        self.vim_message(
            vim,
            format!("made {}", if kind == "list" { "list" } else { "variable" }),
        );
        true
    }

    fn ex_rename(&mut self, vim: &mut VimState, rt: &mut dyn Runtime, command: &ExCommand) -> bool {
        let words = split_words(&command.args);
        if words.len() < 3 {
            self.vim_message(vim, "usage: :rename var|list <old> <new>");
            return true;
        }
        let kind = match words[0].as_str() {
            "var" | "variable" => "",
            "list" => "list",
            _ => {
                self.vim_message(vim, "usage: :rename var|list <old> <new>");
                return true;
            }
        };
        let old = words[1..words.len() - 1].join(" ");
        let new = words.last().cloned().unwrap_or_default();
        let Some((id, _)) = self
            .workspace
            .variables
            .iter()
            .find(|(_, variable)| variable.kind == kind && variable.name == old)
            .map(|(id, variable)| (id.clone(), variable.name.clone()))
        else {
            self.vim_message(vim, format!("no such variable: {old}"));
            return true;
        };
        if self
            .workspace
            .variables
            .values()
            .any(|variable| variable.kind == kind && variable.name == new)
        {
            self.vim_message(vim, format!("{new} already exists"));
            return true;
        }
        self.vim.note_change();
        let before = self.workspace.clone();
        if let Some(variable) = self.workspace.variables.get_mut(&id) {
            variable.name.clone_from(&new);
        }
        for field in self
            .workspace
            .blocks
            .values_mut()
            .flat_map(|block| block.fields.values_mut())
        {
            if field.id.as_ref() == Some(&id) {
                field.text.clone_from(&new);
            }
        }
        self.finish(before, rt);
        self.vim_message(vim, format!("renamed {old} -> {new}"));
        true
    }

    fn ex_sprite(
        &mut self,
        vim: &mut VimState,
        app: &AppState,
        rt: &mut dyn Runtime,
        command: &ExCommand,
    ) -> bool {
        let query = command.args.trim().trim_matches(['\'', '"']).to_lowercase();
        if query.is_empty() {
            self.vim_message(vim, "usage: :sprite <name>");
            return true;
        }
        let target = app
            .targets
            .iter()
            .find(|target| !target.is_stage && target.name.to_lowercase().starts_with(&query));
        if let Some(target) = target {
            rt.send(Command::SetEditingTarget {
                id: target.id.clone(),
            });
            self.vim_message(vim, format!("sprite {}", target.name));
        } else {
            self.vim_message(vim, format!("no sprite: {}", command.args.trim()));
        }
        true
    }

    fn ex_stage(&mut self, vim: &mut VimState, app: &AppState, rt: &mut dyn Runtime) -> bool {
        if let Some(target) = app.targets.iter().find(|target| target.is_stage) {
            rt.send(Command::SetEditingTarget {
                id: target.id.clone(),
            });
            self.vim_message(vim, "stage");
        } else {
            self.vim_message(vim, "no stage");
        }
        true
    }

    fn ex_broadcast(
        &mut self,
        vim: &mut VimState,
        rt: &mut dyn Runtime,
        command: &ExCommand,
    ) -> bool {
        let name = command.args.trim().trim_matches(['\'', '"']);
        if name.is_empty() {
            self.vim_message(vim, "usage: :broadcast <name>");
            return true;
        }
        let args = serde_json::json!([
            "event_whenbroadcastreceived",
            { "BROADCAST_OPTION": name }
        ]);
        rt.send(Command::Raw {
            method: "startHats".into(),
            args_json: args.to_string(),
        });
        self.vim_message(vim, format!("broadcast \"{name}\""));
        true
    }

    fn ex_ensure_cursor(&mut self) {
        let mut state = std::mem::take(&mut self.vim);
        state.ensure_cursor(self);
        self.vim = state;
    }

    fn ex_reveal_cursor(&mut self) {
        let mut state = std::mem::take(&mut self.vim);
        state.reveal_cursor(self);
        self.vim = state;
    }

    fn ex_buffer(&mut self) -> Option<std::sync::Arc<Buffer>> {
        let mut state = std::mem::take(&mut self.vim);
        let buffer = state.buffer(self);
        self.vim = state;
        Some(buffer)
    }

    fn ex_indices(&self, buffer: &Buffer, range: Option<ExRange>) -> Vec<usize> {
        if buffer.blocks.is_empty() {
            return Vec::new();
        }
        let current = self
            .vim
            .cursor
            .as_ref()
            .and_then(|cursor| buffer.get(cursor.block()))
            .map(|block| block.preorder)
            .unwrap_or(0);
        let len = buffer.blocks.len();
        let clamp = |line: u32| -> usize {
            let index = line.saturating_sub(1) as usize;
            index.min(len.saturating_sub(1))
        };
        let mut indices: Vec<usize> = match range {
            Some(ExRange::All) => (0..len).collect(),
            Some(ExRange::Selection) => self
                .vim
                .last_visual
                .as_ref()
                .map(|(anchor, cursor, _)| {
                    let a = buffer
                        .get(anchor.block())
                        .map(|block| block.preorder)
                        .unwrap_or(current);
                    let b = buffer
                        .get(cursor.block())
                        .map(|block| block.preorder)
                        .unwrap_or(current);
                    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                    (lo..=hi).collect()
                })
                .unwrap_or_else(|| vec![current]),
            Some(ExRange::Current) | None => vec![current],
            Some(ExRange::Line(line)) => vec![clamp(line)],
            Some(ExRange::Lines(first, second)) => {
                let a = clamp(first);
                let b = if second == u32::MAX {
                    len - 1
                } else {
                    clamp(second)
                };
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                (lo..=hi).collect()
            }
        };
        indices.retain(|index| *index < len);
        indices
    }

    fn vim_message(&mut self, vim: &mut VimState, text: impl Into<String>) {
        let text = text.into();
        self.vim.status(text.clone());
        vim.set_message(text);
    }
}

impl super::BlockVim {
    /// Parse and replay a `:normal` key string. Returns whether the workspace changed.
    pub(super) fn feed_normal_string(
        &mut self,
        editor: &mut Editor,
        vim: &mut VimState,
        app: &AppState,
        rt: &mut dyn Runtime,
        keys: &str,
    ) -> bool {
        let mut mutated = false;
        for ch in keys.chars() {
            let input = if ch.is_ascii_uppercase() {
                super::parser::KeyInput::upper(ch)
            } else {
                super::parser::KeyInput::ch(ch)
            };
            let undo_len = editor.history.undo.len();
            self.handle_input(editor, vim, app, rt, input);
            if editor.history.undo.len() != undo_len {
                mutated = true;
            }
            if vim.mode == Mode::Insert || vim.mode == Mode::Command || vim.mode == Mode::Search {
                break;
            }
        }
        self.parser.reset();
        mutated
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Substitute {
    pub pattern: String,
    pub replacement: String,
    pub global: bool,
    pub case_insensitive: bool,
}

pub(super) fn apply_substitute_ids(
    workspace: &mut Workspace,
    ids: &[Id],
    subst: &Substitute,
) -> usize {
    ids.iter()
        .map(|id| apply_substitute_id(workspace, id, subst))
        .sum()
}

pub(super) fn apply_substitute_id(workspace: &mut Workspace, id: &Id, subst: &Substitute) -> usize {
    // A block's rendered labels live on itself and on its shadow/value occupants (`say [Hi]`),
    // so a range substitution covers the whole subtree rooted at the selected block.
    let ids: Vec<Id> = workspace
        .descendants(id)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut count = 0;
    for block_id in &ids {
        if let Some(block) = workspace.blocks.get_mut(block_id) {
            for field in block.fields.values_mut() {
                if field.id.is_some() {
                    continue;
                }
                let (next, hits) = substitute_text(
                    &field.text,
                    &subst.pattern,
                    &subst.replacement,
                    subst.global,
                    subst.case_insensitive,
                );
                if hits > 0 {
                    field.text = next;
                    count += hits;
                }
            }
        }
    }
    for comment in workspace.comments.values_mut().filter(|comment| {
        comment
            .block
            .as_ref()
            .is_some_and(|block| ids.contains(block))
    }) {
        let (next, hits) = substitute_text(
            &comment.text,
            &subst.pattern,
            &subst.replacement,
            subst.global,
            subst.case_insensitive,
        );
        if hits > 0 {
            comment.text = next;
            count += hits;
        }
    }
    count
}

fn resolve_range_prefix(line: &str, last: u32, current: u32) -> String {
    if line.starts_with('%') || line.starts_with("'<,'>") {
        return line.to_owned();
    }
    let mut out = String::with_capacity(line.len() + 8);
    let mut rest = line;
    for (index, ch) in line.char_indices() {
        if matches!(ch, '0'..='9' | '.' | ',' | ';' | '$') {
            match ch {
                '.' => out.push_str(&current.to_string()),
                '$' => out.push_str(&last.to_string()),
                _ => out.push(ch),
            }
            rest = &line[index + ch.len_utf8()..];
        } else {
            break;
        }
    }
    out.push_str(rest);
    out
}

fn parse_command(text: &str, last: u32, current: u32) -> Option<ExCommand> {
    let line = text.trim().trim_start_matches(':').trim();
    if line.is_empty() {
        return None;
    }
    ExCommand::parse(&resolve_range_prefix(line, last, current))
}

fn split_words(args: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    for ch in args.chars() {
        match ch {
            '"' | '\'' if quote.is_none() => {
                quote = Some(ch);
            }
            '"' | '\'' if quote == Some(ch) => {
                quote = None;
            }
            ch if ch.is_whitespace() && quote.is_none() => {
                if !current.is_empty() {
                    words.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn parse_substitute(args: &str) -> Option<Substitute> {
    let args = args.trim();
    let delim = args.chars().next()?;
    if delim.is_ascii_alphanumeric() || delim.is_whitespace() {
        return None;
    }
    let body = &args[delim.len_utf8()..];
    let parts = split_delimited(body, delim);
    let pattern = parts.first()?.clone();
    let replacement = parts.get(1).cloned().unwrap_or_default();
    let flags = parts.get(2).cloned().unwrap_or_default();
    if pattern.is_empty() {
        return None;
    }
    Some(Substitute {
        pattern,
        replacement,
        global: flags.contains('g'),
        case_insensitive: flags.contains('i'),
    })
}

fn parse_global(args: &str) -> Option<(String, String)> {
    let args = args.trim();
    let delim = args.chars().next()?;
    if delim.is_ascii_alphanumeric() || delim.is_whitespace() {
        return None;
    }
    let body = &args[delim.len_utf8()..];
    let split = find_unescaped(body, delim)?;
    let pattern = unescape(&body[..split]);
    let command = body[split + delim.len_utf8()..].trim().to_owned();
    Some((pattern, command))
}

fn split_delimited(body: &str, delim: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut escaped = false;
    for ch in body.chars() {
        if escaped {
            match ch {
                'n' => current.push('\n'),
                't' => current.push('\t'),
                ch if ch == delim => current.push(ch),
                ch => {
                    current.push('\\');
                    current.push(ch);
                }
            }
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == delim {
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    parts.push(current);
    parts
}

fn find_unescaped(text: &str, delim: char) -> Option<usize> {
    let mut escaped = false;
    for (index, ch) in text.char_indices() {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == delim {
            return Some(index);
        }
    }
    None
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut escaped = false;
    for ch in text.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else {
            out.push(ch);
        }
    }
    out
}

fn substitute_text(
    text: &str,
    pattern: &str,
    replacement: &str,
    global: bool,
    case_insensitive: bool,
) -> (String, usize) {
    if pattern.is_empty() {
        return (text.to_owned(), 0);
    }
    if case_insensitive {
        let lower_text = text.to_lowercase();
        let lower_pattern = pattern.to_lowercase();
        if lower_text.len() != text.len() || lower_pattern.len() != pattern.len() {
            // Multi-byte case folding changes offsets; fall back to a case-sensitive match
            // rather than slicing inside a UTF-8 character.
            return substitute_text(text, pattern, replacement, global, false);
        }
        let mut hits = 0;
        let mut out = String::new();
        let mut cursor = 0;
        while let Some(offset) = lower_text[cursor..].find(&lower_pattern) {
            let start = cursor + offset;
            let end = start + lower_pattern.len();
            out.push_str(&text[cursor..start]);
            out.push_str(replacement);
            hits += 1;
            cursor = end;
            if !global {
                break;
            }
        }
        out.push_str(&text[cursor..]);
        return (out, hits);
    }
    if global {
        let count = text.matches(pattern).count();
        (text.replace(pattern, replacement), count)
    } else {
        let mut hits = 0;
        let next = text.replacen(pattern, replacement, 1);
        if next != text {
            hits = 1;
        }
        (next, hits)
    }
}
