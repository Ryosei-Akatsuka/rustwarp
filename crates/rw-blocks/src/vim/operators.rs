//! Delete / yank / paste against the editor's [`Workspace`].
//!
//! Every mutation is performed as a single structural transaction by the caller (`Editor::finish`
//! once per Vim command). Deletes heal the follower into the slot the run occupied, a value slot
//! reveals its shadow, and multi-run registers paste sequentially.

use std::collections::BTreeSet;

use egui::{Pos2, vec2};

use super::buffer::{Buffer, Position};
use super::registers::{Register, Run};
use crate::Editor;
use crate::definitions::Shape;
use crate::model::{Id, Socket, Workspace};

#[derive(Clone, Debug, Default)]
pub struct DeleteOutcome {
    pub anchor: Option<Id>,
    pub register: Option<Register>,
}

pub fn shape(editor: &Editor, id: &str) -> Shape {
    editor
        .workspace
        .blocks
        .get(id)
        .map(|block| block.shape(&editor.definitions))
        .unwrap_or_default()
}

fn can_previous(editor: &Editor, id: &str) -> bool {
    shape(editor, id).previous()
}

fn can_next(editor: &Editor, id: &str) -> bool {
    shape(editor, id).next()
}

fn is_reporter(editor: &Editor, id: &str) -> bool {
    shape(editor, id).reporter()
}

/// Remove ids covered by a selected ancestor (deleting the ancestor removes them too).
fn uncovered(workspace: &Workspace, ids: &BTreeSet<Id>) -> Vec<Id> {
    let mut out: Vec<Id> = ids
        .iter()
        .filter(|id| {
            let mut parent = workspace.parent_of(id);
            while let Some(socket) = parent {
                if ids.contains(socket.parent()) {
                    return false;
                }
                parent = workspace.parent_of(socket.parent());
            }
            true
        })
        .cloned()
        .collect();
    out.sort();
    out
}

fn run_tail(workspace: &Workspace, ids: &BTreeSet<Id>, head: &str) -> Id {
    let mut tail = head.to_owned();
    while let Some(next) = workspace
        .blocks
        .get(&tail)
        .and_then(|block| block.next.clone())
    {
        if !ids.contains(&next) {
            break;
        }
        tail = next;
    }
    tail
}

fn build_fragment(workspace: &Workspace, head: &str, tail: &str, at: Pos2) -> Option<Run> {
    let mut fragment = workspace.single_script(head);
    if let Some(block) = fragment.blocks.get_mut(tail) {
        block.next = None;
    }
    let reachable: BTreeSet<String> = fragment
        .descendants(head)
        .into_iter()
        .map(str::to_owned)
        .collect();
    fragment.blocks.retain(|id, _| reachable.contains(id));
    fragment.comments.retain(|_, comment| {
        comment
            .block
            .as_ref()
            .is_none_or(|id| reachable.contains(id))
    });
    if fragment.blocks.is_empty() {
        return None;
    }
    fragment.roots = vec![head.to_owned()];
    Some(Run {
        workspace: fragment,
        root: head.to_owned(),
        at,
    })
}

/// IDs for a pre-order selection, excluding shadow blocks and duplicates.
pub fn ids_for(buffer: &Buffer, blocks: &[usize]) -> BTreeSet<Id> {
    blocks
        .iter()
        .filter_map(|index| buffer.blocks.get(*index))
        .map(|info| info.id.clone())
        .collect()
}

/// Yank a selection into a register.
pub fn yank(editor: &Editor, buffer: &Buffer, blocks: &[usize]) -> Option<Register> {
    let ids = ids_for(buffer, blocks);
    if ids.is_empty() {
        return None;
    }
    let mut heads = uncovered(&editor.workspace, &ids);
    heads.sort_by_key(|head| buffer.get(head).map(|info| info.preorder).unwrap_or(0));
    let mut register = Register::default();
    for head in heads {
        let tail = run_tail(&editor.workspace, &ids, &head);
        let at = editor
            .workspace
            .blocks
            .get(&head)
            .map(|block| block.at)
            .unwrap_or(Pos2::ZERO);
        if let Some(run) = build_fragment(&editor.workspace, &head, &tail, at) {
            if register.runs.is_empty() {
                register.is_value = is_reporter(editor, &head);
            }
            register.runs.push(run);
        }
    }
    (!register.is_empty()).then_some(register)
}

struct DeletePlan {
    head: Id,
    tail: Id,
    follower: Option<Id>,
    socket: Option<Socket>,
    at: Pos2,
}

/// Delete a selection and return the register plus a surviving anchor for the cursor.
pub fn delete(editor: &mut Editor, buffer: &Buffer, blocks: &[usize]) -> DeleteOutcome {
    let ids = ids_for(buffer, blocks);
    if ids.is_empty() {
        return DeleteOutcome::default();
    }
    let register = yank(editor, buffer, blocks);
    let mut heads = uncovered(&editor.workspace, &ids);
    heads.sort_by_key(|head| buffer.get(head).map(|info| info.preorder).unwrap_or(0));

    let plans: Vec<DeletePlan> = heads
        .iter()
        .map(|head| {
            let tail = run_tail(&editor.workspace, &ids, head);
            let follower = editor
                .workspace
                .blocks
                .get(&tail)
                .and_then(|block| block.next.clone())
                .filter(|next| !ids.contains(next));
            let socket = editor.workspace.parent_of(head);
            let at = editor
                .workspace
                .blocks
                .get(head)
                .map(|block| block.at)
                .unwrap_or(Pos2::ZERO);
            DeletePlan {
                head: head.clone(),
                tail,
                follower,
                socket,
                at,
            }
        })
        .collect();

    let mut candidates = Vec::new();
    for plan in &plans {
        if let Some(socket) = &plan.socket {
            candidates.push(socket.parent().clone());
        }
        if let Some(follower) = &plan.follower {
            candidates.push(follower.clone());
        }
    }
    candidates.push(editor.workspace.roots.first().cloned().unwrap_or_default());

    for plan in plans {
        if let Some(block) = editor.workspace.blocks.get_mut(&plan.tail) {
            block.next = None;
        }
        if let Some(follower) = &plan.follower {
            editor.workspace.detach(follower, plan.at);
        }
        editor.workspace.remove_tree(&plan.head);
        if let Some(follower) = &plan.follower
            && let Some(socket) = &plan.socket
            && can_previous(editor, follower)
        {
            editor.workspace.connect(follower, socket, true, plan.at);
        }
    }

    let anchor = candidates.into_iter().find(|id| {
        editor
            .workspace
            .blocks
            .get(id)
            .is_some_and(|block| !block.shadow)
    });
    DeleteOutcome { anchor, register }
}

/// Import one register run as a free root at `at`.
fn import_run(editor: &mut Editor, run: &Run, at: Pos2) -> Option<Id> {
    let mut workspace = std::mem::take(&mut editor.workspace);
    let id = workspace.import(&run.workspace, &run.root, at, true, || editor.new_id());
    editor.workspace = workspace;
    if let Some(id) = &id {
        editor.ensure_imported_variables(&run.workspace, id, false);
    }
    if id.is_some() {
        editor.layout_dirty = true;
    }
    id
}

fn tail_of(editor: &Editor, id: &str) -> Id {
    editor.workspace.stack_tail(id).to_owned()
}

/// Chain all runs after `head`; each additional run is spliced after the previous tail.
fn append_runs(editor: &mut Editor, register: &Register, mut tail: Option<Id>, origin: Pos2) {
    for run in register.runs.iter().skip(1) {
        let at = tail
            .as_deref()
            .and_then(|tail| editor.workspace.blocks.get(tail))
            .map_or(origin + vec2(48.0, 96.0), |block| {
                block.at + vec2(0.0, 48.0)
            });
        let Some(head) = import_run(editor, run, at) else {
            continue;
        };
        let mut attached = false;
        if let Some(tail_id) = tail.clone()
            && can_next(editor, &tail_id)
            && can_previous(editor, &head)
        {
            let at = editor
                .workspace
                .blocks
                .get(&tail_id)
                .map(|block| block.at)
                .unwrap_or(Pos2::ZERO);
            let follower = editor
                .workspace
                .blocks
                .get(&tail_id)
                .and_then(|block| block.next.clone());
            editor
                .workspace
                .connect(&head, &Socket::Next(tail_id.clone()), true, at);
            let new_tail = tail_of(editor, &head);
            if let Some(follower) = follower
                && can_next(editor, &new_tail)
                && can_previous(editor, &follower)
            {
                editor
                    .workspace
                    .connect(&follower, &Socket::Next(new_tail.clone()), true, at);
            }
            tail = Some(new_tail);
            attached = true;
        }
        if !attached {
            tail = Some(head);
        }
    }
}

fn block_height(editor: &Editor, id: &str) -> f32 {
    editor
        .layout
        .block(id)
        .map(|block| block.bounds.height())
        .unwrap_or(48.0)
}

/// Paste a register after a statement block. Returns the new head.
pub fn paste_after(editor: &mut Editor, register: &Register, cursor: &str) -> Option<Id> {
    let first = register.runs.first()?;
    let at = editor
        .workspace
        .blocks
        .get(cursor)
        .map(|block| block.at)
        .unwrap_or(Pos2::ZERO);
    let follower = editor
        .workspace
        .blocks
        .get(cursor)
        .and_then(|block| block.next.clone());
    let new_head = import_run(editor, first, at)?;
    if can_previous(editor, &new_head) && can_next(editor, cursor) {
        editor
            .workspace
            .connect(&new_head, &Socket::Next(cursor.to_owned()), true, at);
        let run_tail = tail_of(editor, &new_head);
        if let Some(follower) = follower
            && can_next(editor, &run_tail)
            && can_previous(editor, &follower)
        {
            editor
                .workspace
                .connect(&follower, &Socket::Next(run_tail.clone()), true, at);
        }
        append_runs(editor, register, Some(run_tail), at);
    } else {
        let below = loose_below(editor, cursor);
        if let Some(block) = editor.workspace.blocks.get_mut(&new_head) {
            block.at = below;
        }
        let tail = tail_of(editor, &new_head);
        append_runs(editor, register, Some(tail), below);
    }
    Some(new_head)
}

/// Paste a register before a statement block. Returns the new head.
pub fn paste_before(editor: &mut Editor, register: &Register, cursor: &str) -> Option<Id> {
    let first = register.runs.first()?;
    let socket = editor.workspace.parent_of(cursor);
    let at = editor
        .workspace
        .blocks
        .get(cursor)
        .map(|block| block.at)
        .unwrap_or(Pos2::ZERO);
    let new_head = import_run(editor, first, at)?;
    if !can_previous(editor, &new_head) {
        let above = editor
            .workspace
            .blocks
            .get(&new_head)
            .map(|block| block.at - vec2(0.0, block_height(editor, &new_head) + 16.0))
            .unwrap_or(at);
        if let Some(block) = editor.workspace.blocks.get_mut(&new_head) {
            block.at = above;
        }
        append_runs(editor, register, Some(tail_of(editor, &new_head)), above);
        return Some(new_head);
    }
    if let Some(socket) = socket {
        editor.workspace.connect(&new_head, &socket, true, at);
        let run_tail = tail_of(editor, &new_head);
        if can_next(editor, &run_tail) && can_previous(editor, cursor) {
            editor
                .workspace
                .connect(cursor, &Socket::Next(run_tail.clone()), true, at);
        }
        append_runs(editor, register, Some(run_tail), at);
        Some(new_head)
    } else {
        // A top-level head has nothing above it: place the paste as a loose stack above.
        let above = editor
            .workspace
            .blocks
            .get(&new_head)
            .map(|block| block.at - vec2(0.0, block_height(editor, &new_head) + 16.0))
            .unwrap_or(at);
        if let Some(block) = editor.workspace.blocks.get_mut(&new_head) {
            block.at = above;
        }
        append_runs(editor, register, Some(tail_of(editor, &new_head)), above);
        Some(new_head)
    }
}

/// Paste into a value input (or a statement branch).
pub fn paste_input(
    editor: &mut Editor,
    register: &Register,
    holder: &str,
    name: &str,
) -> Option<Id> {
    let statement = editor
        .workspace
        .blocks
        .get(holder)
        .and_then(|block| block.inputs.get(name))
        .is_some_and(|input| input.statement);
    if statement {
        return paste_inside_end(editor, register, holder, name);
    }
    let first = register.runs.first()?;
    let at = editor
        .workspace
        .blocks
        .get(holder)
        .map(|block| block.at)
        .unwrap_or(Pos2::ZERO);
    let new_head = import_run(editor, first, at)?;
    if is_reporter(editor, &new_head) {
        editor.workspace.connect(
            &new_head,
            &Socket::Input(holder.to_owned(), name.to_owned()),
            false,
            at,
        );
        Some(new_head)
    } else {
        // A statement block cannot fill a value slot: paste below the holder instead.
        paste_after(editor, register, holder)
    }
}

/// Paste as a free stack at `at` (no cursor anchor / field cursor).
pub fn paste_loose(editor: &mut Editor, register: &Register, at: Pos2) -> Option<Id> {
    let first = register.runs.first()?;
    let new_head = import_run(editor, first, at)?;
    append_runs(
        editor,
        register,
        Some(tail_of(editor, &new_head)),
        at + vec2(48.0, 96.0),
    );
    Some(new_head)
}

/// Paste relative to a cursor position. Handles input targets, fields (falls back to the holder),
/// statement branches and plain blocks.
pub fn paste_at(
    editor: &mut Editor,
    buffer: &Buffer,
    register: &Register,
    cursor: &Position,
    before: bool,
) -> Option<Id> {
    match cursor {
        Position::Field { .. } => {
            let block = cursor.block().clone();
            paste_after(editor, register, &block)
        }
        Position::Input { block, name } => {
            let statement = buffer
                .get(block)
                .and_then(|info| {
                    info.args.iter().find_map(|entry| match &entry.kind {
                        super::buffer::ArgKind::Input {
                            name: field,
                            statement,
                        } if field == name => Some(*statement),
                        _ => None,
                    })
                })
                .unwrap_or(false);
            if statement {
                if before {
                    paste_inside_top(editor, register, block, name)
                } else {
                    paste_inside_end(editor, register, block, name)
                }
            } else {
                paste_input(editor, register, block, name)
            }
        }
        Position::Block(block) => {
            if before {
                paste_before(editor, register, block)
            } else {
                paste_after(editor, register, block)
            }
        }
    }
}

/// Paste at the end of a statement branch.
pub fn paste_inside_end(
    editor: &mut Editor,
    register: &Register,
    holder: &str,
    name: &str,
) -> Option<Id> {
    let first = register.runs.first()?;
    let at = editor
        .workspace
        .blocks
        .get(holder)
        .map(|block| block.at)
        .unwrap_or(Pos2::ZERO);
    let head = import_run(editor, first, at)?;
    let current = editor
        .workspace
        .blocks
        .get(holder)
        .and_then(|block| block.inputs.get(name))
        .and_then(|input| input.visible().cloned());
    if let Some(current) = current {
        let tail = tail_of(editor, &current);
        if can_next(editor, &tail) && can_previous(editor, &head) {
            editor
                .workspace
                .connect(&head, &Socket::Next(tail), true, at);
            let tail = tail_of(editor, &head);
            append_runs(editor, register, Some(tail), at);
            return Some(head);
        }
        // The branch ends in a cap (or the template has no previous connection): do not
        // replace the existing branch head, place the paste beside the C-block instead.
        let below = loose_below(editor, holder);
        if let Some(block) = editor.workspace.blocks.get_mut(&head) {
            block.at = below;
        }
        append_runs(editor, register, Some(tail_of(editor, &head)), below);
        return Some(head);
    }
    editor.workspace.connect(
        &head,
        &Socket::Input(holder.to_owned(), name.to_owned()),
        true,
        at,
    );
    let tail = tail_of(editor, &head);
    append_runs(editor, register, Some(tail), at);
    Some(head)
}

/// Paste at the top of a statement branch.
pub fn paste_inside_top(
    editor: &mut Editor,
    register: &Register,
    holder: &str,
    name: &str,
) -> Option<Id> {
    let first = register.runs.first()?;
    let at = editor
        .workspace
        .blocks
        .get(holder)
        .map(|block| block.at)
        .unwrap_or(Pos2::ZERO);
    let head = import_run(editor, first, at)?;
    if !can_previous(editor, &head) {
        let below = loose_below(editor, holder);
        if let Some(block) = editor.workspace.blocks.get_mut(&head) {
            block.at = below;
        }
        append_runs(editor, register, Some(tail_of(editor, &head)), below);
        return Some(head);
    }
    let displaced = editor
        .workspace
        .blocks
        .get(holder)
        .and_then(|block| block.inputs.get(name))
        .and_then(|input| input.visible().cloned());
    editor.workspace.connect(
        &head,
        &Socket::Input(holder.to_owned(), name.to_owned()),
        true,
        at,
    );
    let run_tail = tail_of(editor, &head);
    if let Some(displaced) = displaced
        && can_next(editor, &run_tail)
        && can_previous(editor, &displaced)
    {
        editor
            .workspace
            .connect(&displaced, &Socket::Next(run_tail.clone()), true, at);
    }
    append_runs(editor, register, Some(run_tail), at);
    Some(head)
}

/// `p` / `P` count times. Returns the first newly placed head.
pub fn paste_at_count(
    editor: &mut Editor,
    buffer: &Buffer,
    register: &Register,
    cursor: &Position,
    before: bool,
    count: u32,
) -> Option<Id> {
    let mut first = None;
    let mut position = cursor.clone();
    for _ in 0..count.max(1) {
        let Some(head) = paste_at(editor, buffer, register, &position, before) else {
            break;
        };
        first.get_or_insert_with(|| head.clone());
        position = Position::Block(head);
    }
    first
}

/// Capture a single block (and its value subtrees) as a one-run register.
pub fn capture(editor: &Editor, id: &str) -> Option<Register> {
    let block = editor.workspace.blocks.get(id)?;
    let tail = editor.workspace.stack_tail(id);
    let run = build_fragment(&editor.workspace, id, tail, block.at)?;
    Some(Register {
        runs: vec![run],
        is_value: block.shape(&editor.definitions).reporter(),
    })
}

/// First real block of a workspace (used when the cursor disappears).
pub fn first_root(editor: &Editor) -> Option<Id> {
    editor
        .workspace
        .roots
        .iter()
        .find(|id| {
            editor
                .workspace
                .blocks
                .get(*id)
                .is_some_and(|block| !block.shadow)
        })
        .cloned()
}

pub fn loose_below(editor: &Editor, id: &str) -> Pos2 {
    editor
        .workspace
        .blocks
        .get(id)
        .map(|block| block.at + vec2(24.0, block_height(editor, id) + 16.0))
        .unwrap_or(Pos2::ZERO)
}
