//! Scratch text objects: `w` argument, `b` block, `s` stack, `c` C-block, `B` branch, `S` script.
//!
//! Selectors are symmetric with motions: both return a [`Selection`] consumed by the same operator
//! executor. `i` selects the inner unit, `a` the "around" unit with its trailing boundary.

use super::buffer::{ArgKind, Buffer, Position};
use super::motions::{Selection, block_index, statement_ancestor};
use crate::model::Socket;

/// Pre-order end of the subtree rooted at `index` (inclusive).
///
/// A block joins the subtree while its parent (input holder or previous sibling) is already a
/// member. That includes value children, C-block branches and followers at every level.
pub fn subtree_end(buffer: &Buffer, index: usize) -> usize {
    let mut members = std::collections::BTreeSet::new();
    members.insert(index);
    let mut end = index;
    for info in &buffer.blocks[index + 1..] {
        let Some(socket) = &info.parent else {
            break;
        };
        let Some(parent) = buffer.get(socket.parent()) else {
            break;
        };
        if !members.contains(&parent.preorder) {
            break;
        }
        members.insert(info.preorder);
        end = info.preorder;
    }
    end
}

fn subtree(buffer: &Buffer, index: usize) -> Vec<usize> {
    (index..=subtree_end(buffer, index)).collect()
}

fn root_of(buffer: &Buffer, index: usize) -> usize {
    buffer.root_of(index)
}

fn next_sibling(buffer: &Buffer, index: usize) -> Option<usize> {
    buffer.next_index(index)
}

fn following_siblings(buffer: &Buffer, index: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut current = index;
    while let Some(next) = next_sibling(buffer, current) {
        out.push(next);
        current = next;
    }
    out
}

fn input_child(buffer: &Buffer, holder: usize, name: &str) -> Option<usize> {
    let holder_id = &buffer.blocks[holder].id;
    buffer.blocks.iter().find_map(|info| match &info.parent {
        Some(Socket::Input(parent, input)) if parent == holder_id && input == name => {
            Some(info.preorder)
        }
        _ => None,
    })
}

fn current_block(buffer: &Buffer, pos: &Position) -> Option<usize> {
    let index = block_index(buffer, pos)?;
    if matches!(pos, Position::Block(_)) {
        Some(index)
    } else {
        Some(statement_ancestor(buffer, index))
    }
}

fn has_branch(buffer: &Buffer, index: usize) -> bool {
    buffer.blocks[index].args.iter().any(|entry| {
        matches!(
            entry.kind,
            ArgKind::Input {
                statement: true,
                ..
            }
        )
    })
}

fn argument_object(buffer: &Buffer, pos: &Position, _modifier: char, count: usize) -> Selection {
    let Some(index) = block_index(buffer, pos) else {
        return Selection::default();
    };
    let host = statement_ancestor(buffer, index);
    let arg = match pos {
        Position::Field { name, .. } => {
            buffer.blocks[host].arg_index(&ArgKind::Field { name: name.clone() })
        }
        Position::Input { name, .. } => buffer.blocks[host].arg_index(&ArgKind::Input {
            name: name.clone(),
            statement: false,
        }),
        Position::Block(block) => buffer.blocks[host]
            .args
            .iter()
            .position(|entry| entry.occupant.as_deref() == Some(block.as_str()))
            .or(Some(0)),
    };
    let Some(arg) = arg else {
        return Selection::default();
    };
    let mut selected = Vec::new();
    let mut focus = None;
    for step in 0..count.max(1) {
        let Some(entry) = buffer.blocks[host].args.get(arg + step) else {
            break;
        };
        match &entry.kind {
            ArgKind::Input {
                name,
                statement: false,
            } => {
                if let Some(child) = entry
                    .occupant
                    .as_deref()
                    .and_then(|child| buffer.get(child))
                    .map(|info| info.preorder)
                    .or_else(|| input_child(buffer, host, name))
                {
                    focus = Some(Position::Block(buffer.blocks[child].id.clone()));
                    selected.extend(subtree(buffer, child));
                }
            }
            ArgKind::Field { name } => {
                focus = Some(Position::Field {
                    block: buffer.blocks[host].id.clone(),
                    name: name.clone(),
                });
            }
            _ => {}
        }
    }
    Selection {
        blocks: dedupe(selected),
        focus,
        arg: Some(
            super::motions::arg_position(buffer, host, arg)
                .unwrap_or(Position::Block(buffer.blocks[host].id.clone())),
        ),
    }
}

fn block_object(buffer: &Buffer, pos: &Position, modifier: char, count: usize) -> Selection {
    let Some(index) = current_block(buffer, pos) else {
        return Selection::default();
    };
    let mut blocks = vec![index];
    if modifier == 'a' {
        blocks.extend(following_siblings(buffer, index));
    } else {
        for _ in 1..count.max(1) {
            if let Some(next) = next_sibling(buffer, *blocks.last().unwrap()) {
                blocks.push(next);
            }
        }
    }
    Selection {
        blocks,
        focus: Some(Position::Block(buffer.blocks[index].id.clone())),
        arg: None,
    }
}

fn stack_object(buffer: &Buffer, pos: &Position, modifier: char) -> Selection {
    let Some(index) = current_block(buffer, pos) else {
        return Selection::default();
    };
    let mut blocks = buffer.spine(index);
    let focus = blocks.last().copied();
    if modifier == 'a'
        && let Some(root) = focus
    {
        let stack = buffer.blocks[root].stack + 1;
        if let Some(next) = buffer.roots.get(stack) {
            blocks.push(*next);
        }
    }
    Selection {
        blocks,
        focus: focus.map(|index| Position::Block(buffer.blocks[index].id.clone())),
        arg: None,
    }
}

fn script_object(buffer: &Buffer, pos: &Position, modifier: char) -> Selection {
    let Some(index) = current_block(buffer, pos) else {
        return Selection::default();
    };
    let root = root_of(buffer, index);
    let mut blocks = subtree(buffer, root);
    if modifier == 'a'
        && let Some(next) = buffer.blocks.get(root + blocks.len())
        && next.stack != buffer.blocks[root].stack
    {
        blocks.push(next.preorder);
    }
    Selection {
        blocks,
        focus: Some(Position::Block(buffer.blocks[root].id.clone())),
        arg: None,
    }
}

fn c_block_object(buffer: &Buffer, pos: &Position, modifier: char) -> Selection {
    let Some(mut index) = current_block(buffer, pos) else {
        return Selection::default();
    };
    while !has_branch(buffer, index) {
        let Some(socket) = &buffer.blocks[index].parent else {
            return Selection::default();
        };
        let Some(parent) = buffer.get(socket.parent()) else {
            return Selection::default();
        };
        index = parent.preorder;
    }
    let mut blocks = subtree(buffer, index);
    if modifier == 'a' {
        blocks.extend(following_siblings(buffer, index));
        // Following siblings include their whole subtrees in pre-order.
        let mut out = Vec::new();
        for block in blocks {
            out.extend(block..=subtree_end(buffer, block));
        }
        blocks = out;
    }
    Selection {
        blocks: dedupe(blocks),
        focus: Some(Position::Block(buffer.blocks[index].id.clone())),
        arg: None,
    }
}

fn branch_object(buffer: &Buffer, pos: &Position, modifier: char) -> Selection {
    if let Position::Input { block, name } = pos
        && let Some(info) = buffer.get(block)
        && info.args.iter().any(|entry| {
            matches!(&entry.kind, ArgKind::Input { name: field, statement: true } if field == name)
        })
    {
        let head = info.args.iter().find_map(|entry| match &entry.kind {
            ArgKind::Input { name: field, .. } if field == name => entry.occupant.as_deref(),
            _ => None,
        });
        let mut blocks = head
            .and_then(|head| buffer.get(head))
            .map(|head| subtree(buffer, head.preorder))
            .unwrap_or_default();
        if modifier == 'a' {
            blocks.push(info.preorder);
        }
        return Selection {
            blocks: dedupe(blocks),
            focus: head
                .and_then(|head| buffer.get(head))
                .map(|info| Position::Block(info.id.clone()))
                .or_else(|| Some(pos.clone())),
            arg: Some(pos.clone()),
        };
    }
    let Some(mut index) = current_block(buffer, pos) else {
        return Selection::default();
    };
    let mut owner = None;
    let mut branch_head = None;
    while let Some(socket) = &buffer.blocks[index].parent {
        match socket {
            Socket::Input(parent, name) => {
                let Some(parent) = buffer.get(parent) else {
                    break;
                };
                let is_branch = parent.args.iter().any(|entry| {
                    matches!(&entry.kind, ArgKind::Input { name: arg, statement: true } if arg == name)
                });
                if is_branch {
                    owner = Some(parent.preorder);
                    branch_head = Some(index);
                    break;
                }
                index = parent.preorder;
            }
            Socket::Next(parent) => {
                let Some(parent) = buffer.get(parent) else {
                    break;
                };
                index = parent.preorder;
            }
        }
    }
    let (Some(owner), Some(head)) = (owner, branch_head) else {
        return Selection::default();
    };
    let mut blocks = subtree(buffer, head);
    if modifier == 'a' {
        blocks.push(owner);
    }
    Selection {
        blocks: dedupe(blocks),
        focus: Some(Position::Block(buffer.blocks[head].id.clone())),
        arg: None,
    }
}

fn dedupe(blocks: Vec<usize>) -> Vec<usize> {
    let mut out = Vec::with_capacity(blocks.len());
    for block in blocks {
        if !out.contains(&block) {
            out.push(block);
        }
    }
    out
}

pub fn select(
    buffer: &Buffer,
    pos: &Position,
    modifier: char,
    selector: char,
    count: usize,
) -> Selection {
    match selector {
        'w' => argument_object(buffer, pos, modifier, count),
        'b' => block_object(buffer, pos, modifier, count),
        's' => stack_object(buffer, pos, modifier),
        'c' => c_block_object(buffer, pos, modifier),
        'B' => branch_object(buffer, pos, modifier),
        'S' => script_object(buffer, pos, modifier),
        _ => Selection::default(),
    }
}
