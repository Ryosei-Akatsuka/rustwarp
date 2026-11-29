//! Pure navigation over the structural [`Buffer`].
//!
//! Everything here is a function of the buffer + a cursor position + a count. No editor state is
//! mutated, which keeps the vim engine testable without egui or wgpu.

use egui::{Pos2, Rect};

use super::buffer::{ArgKind, Buffer, Position};
use crate::render::View;

#[derive(Clone, Debug, PartialEq)]
pub enum Motion {
    Next,
    Prev,
    NextStack,
    PrevStack,
    ArgPrev,
    ArgNext,
    LineStart,
    LineEnd,
    Last,
    NthStack(usize),
    Viewport(Viewport),
    Boundary { forward: bool },
    ParentOrChild,
    Find { forward: bool, till: bool, ch: char },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Viewport {
    Top,
    Middle,
    Bottom,
}

/// Result of resolving a motion. `blocks` is the operator subject (pre-order, deduped);
/// `focus` is where the cursor lands.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub blocks: Vec<usize>,
    #[allow(dead_code)]
    pub focus: Option<Position>,
    pub arg: Option<Position>,
}

impl Selection {
    pub fn cursor(focus: Option<Position>) -> Self {
        Self {
            blocks: Vec::new(),
            focus,
            arg: None,
        }
    }
}

pub fn block_index(buffer: &Buffer, pos: &Position) -> Option<usize> {
    buffer.get(pos.block()).map(|info| info.preorder)
}

/// The statement block a value block belongs to (walk up through reporters).
pub fn statement_ancestor(buffer: &Buffer, mut index: usize) -> usize {
    while buffer.blocks[index].reporter {
        match &buffer.blocks[index].parent {
            Some(socket) => match buffer.get(socket.parent()) {
                Some(parent) => index = parent.preorder,
                None => break,
            },
            None => break,
        }
    }
    index
}

/// Position of the argument stop at `index`.
pub fn arg_position(buffer: &Buffer, block_index: usize, arg: usize) -> Option<Position> {
    let info = &buffer.blocks[block_index];
    let entry = info.args.get(arg)?;
    Some(match &entry.kind {
        ArgKind::Block => Position::Block(info.id.clone()),
        ArgKind::Input { name, .. } => Position::Input {
            block: info.id.clone(),
            name: name.clone(),
        },
        ArgKind::Field { name } => Position::Field {
            block: info.id.clone(),
            name: name.clone(),
        },
    })
}

/// The statement whose argument list `h`/`l` cycles, plus the current stop index.
pub fn argument_host(buffer: &Buffer, pos: &Position) -> Option<(usize, usize)> {
    let index = block_index(buffer, pos)?;
    if let Position::Block(block) = pos {
        if buffer.blocks[index].reporter {
            let statement = statement_ancestor(buffer, index);
            let info = &buffer.blocks[statement];
            let arg = info
                .args
                .iter()
                .position(|entry| entry.occupant.as_deref() == Some(block.as_str()))
                .unwrap_or(0);
            return Some((statement, arg));
        }
        return Some((index, 0));
    }
    let info = &buffer.blocks[index];
    let arg = match pos {
        Position::Field { name, .. } => info.arg_index(&ArgKind::Field { name: name.clone() })?,
        Position::Input { name, .. } => info.args.iter().position(
            |entry| matches!(&entry.kind, ArgKind::Input { name: field, .. } if field == name),
        )?,
        Position::Block(block) if block == &info.id => 0,
        Position::Block(_) => 0,
    };
    Some((index, arg))
}

pub fn arg_move(buffer: &Buffer, pos: &Position, delta: isize, count: usize) -> Option<Position> {
    let (host, current) = argument_host(buffer, pos)?;
    let len = buffer.blocks[host].args.len();
    if len == 0 {
        return None;
    }
    let step = delta * count.max(1) as isize;
    let next = (current as isize + step).rem_euclid(len as isize) as usize;
    arg_position(buffer, host, next)
}

fn position_nearest(buffer: &Buffer, view: View, viewport: Rect, y: f32) -> Option<Position> {
    buffer
        .blocks
        .iter()
        .min_by(|a, b| {
            let da = (a.screen_rect(view).center().y - y).abs()
                + (a.screen_rect(view).center().x - viewport.center().x).abs() * 0.05;
            let db = (b.screen_rect(view).center().y - y).abs()
                + (b.screen_rect(view).center().x - viewport.center().x).abs() * 0.05;
            da.total_cmp(&db)
        })
        .map(|info| Position::Block(info.id.clone()))
}

fn find_block(buffer: &Buffer, from: usize, ch: char, forward: bool, till: bool) -> Option<usize> {
    let needle = ch.to_lowercase().to_string();
    let len = buffer.blocks.len();
    for step in 1..=len {
        let index = if forward {
            (from + step) % len
        } else {
            (from + len - step) % len
        };
        let info = &buffer.blocks[index];
        if info.search.to_lowercase().contains(&needle) {
            if !till {
                return Some(index);
            }
            let back = if forward {
                index.checked_sub(1)?
            } else {
                (index + 1) % len
            };
            return Some(back);
        }
    }
    None
}

/// Resolve a motion to the cursor's new position.
pub fn navigate(
    buffer: &Buffer,
    pos: &Position,
    motion: &Motion,
    count: usize,
    view: View,
    viewport: Rect,
) -> Option<Position> {
    if buffer.blocks.is_empty() {
        return None;
    }
    let index = block_index(buffer, pos)?;
    let count = count.max(1);
    let target = match motion {
        Motion::Next | Motion::Prev => {
            let forward = matches!(motion, Motion::Next);
            let mut current = index;
            for _ in 0..count {
                let Some(next) = preorder_step(buffer, current, forward) else {
                    break;
                };
                current = next;
            }
            current
        }
        Motion::NextStack => {
            let stack = buffer.blocks[index].stack.checked_add(count)?;
            *buffer.roots.get(stack)?
        }
        Motion::PrevStack => {
            let stack = buffer.blocks[index].stack.checked_sub(count)?;
            buffer.roots[stack]
        }
        Motion::ArgPrev => return arg_move(buffer, pos, -1, count),
        Motion::ArgNext => return arg_move(buffer, pos, 1, count),
        Motion::LineStart => buffer.spine_head(index),
        Motion::LineEnd => buffer.spine_tail(index),
        Motion::Last => buffer.blocks.len().saturating_sub(1),
        Motion::NthStack(n) => *buffer.roots.get(
            n.saturating_sub(1)
                .min(buffer.roots.len().saturating_sub(1)),
        )?,
        Motion::Viewport(which) => {
            let y = match which {
                Viewport::Top => viewport.top() + 8.0,
                Viewport::Middle => viewport.center().y,
                Viewport::Bottom => viewport.bottom() - 8.0,
            };
            return position_nearest(buffer, view, viewport, y);
        }
        Motion::Boundary { forward } => buffer.block_boundary(index, *forward)?,
        Motion::ParentOrChild => {
            if let Some(socket) = &buffer.blocks[index].parent {
                buffer.get(socket.parent())?.preorder
            } else {
                buffer.blocks[index + 1..]
                    .iter()
                    .find(|info| is_descendant(buffer, info.preorder, index))
                    .map(|info| info.preorder)?
            }
        }
        Motion::Find { forward, till, ch } => find_block(buffer, index, *ch, *forward, *till)?,
    };
    Some(Position::Block(buffer.blocks[target].id.clone()))
}

fn is_descendant(buffer: &Buffer, mut index: usize, ancestor: usize) -> bool {
    while let Some(socket) = &buffer.blocks[index].parent {
        let Some(parent) = buffer.get(socket.parent()) else {
            return false;
        };
        if parent.preorder == ancestor {
            return true;
        }
        index = parent.preorder;
    }
    false
}

fn preorder_step(buffer: &Buffer, index: usize, forward: bool) -> Option<usize> {
    if forward {
        (index + 1 < buffer.blocks.len()).then_some(index + 1)
    } else {
        index.checked_sub(1)
    }
}

/// Resolve a motion for an operator: the cursor endpoint plus the inclusive block subject.
pub fn select(
    buffer: &Buffer,
    pos: &Position,
    motion: &Motion,
    count: usize,
    view: View,
    viewport: Rect,
) -> Selection {
    let Some(index) = block_index(buffer, pos) else {
        return Selection::default();
    };
    match motion {
        Motion::ArgPrev | Motion::ArgNext => {
            let target = navigate(buffer, pos, motion, count, view, viewport);
            let blocks = target
                .as_ref()
                .and_then(|target| {
                    let info = buffer.get(target.block())?;
                    if matches!(target, Position::Block(_)) {
                        Some(vec![info.preorder])
                    } else {
                        None
                    }
                })
                .unwrap_or_default();
            Selection {
                blocks,
                focus: target.clone(),
                arg: target,
            }
        }
        Motion::LineStart => {
            let head = buffer.spine_head(index);
            let blocks = (head..index).collect();
            Selection {
                blocks,
                focus: Some(Position::Block(buffer.blocks[head].id.clone())),
                arg: None,
            }
        }
        Motion::LineEnd => {
            let tail = buffer.spine_tail(index);
            Selection {
                blocks: (index..=tail).collect(),
                focus: Some(Position::Block(buffer.blocks[tail].id.clone())),
                arg: None,
            }
        }
        Motion::Next | Motion::Prev => {
            let focus = navigate(buffer, pos, motion, count, view, viewport);
            let end = focus
                .as_ref()
                .and_then(|focus| block_index(buffer, focus))
                .unwrap_or(index);
            let (lo, hi) = if index <= end {
                (index, end)
            } else {
                (end, index)
            };
            let mut blocks: Vec<usize> = (lo..=hi).collect();
            if matches!(motion, Motion::Prev) {
                blocks.reverse();
            }
            Selection {
                blocks,
                focus,
                arg: None,
            }
        }
        _ => {
            let focus = navigate(buffer, pos, motion, count, view, viewport);
            let end = focus
                .as_ref()
                .and_then(|focus| block_index(buffer, focus))
                .unwrap_or(index);
            Selection {
                blocks: buffer.between(index, end),
                focus,
                arg: None,
            }
        }
    }
}

/// Screen-space row height used by Ctrl+e/y scrolling (one block row).
pub fn row_height(buffer: &Buffer, view: View) -> f32 {
    buffer
        .blocks
        .iter()
        .map(|info| info.screen_rect(view).height())
        .fold(32.0_f32, f32::max)
        .clamp(24.0, 96.0)
}

/// Block nearest to a screen point (used after scrolling).
pub fn nearest_to_point(buffer: &Buffer, view: View, point: Pos2) -> Option<usize> {
    buffer
        .blocks
        .iter()
        .min_by(|a, b| {
            a.screen_rect(view)
                .center()
                .distance(point)
                .total_cmp(&b.screen_rect(view).center().distance(point))
        })
        .map(|info| info.preorder)
}

/// Label text of a block (used by `*`/`#`).
pub fn search_label(buffer: &Buffer, index: usize) -> &str {
    &buffer.blocks[index].label
}

/// Longest word of the block's label (a useful `*` query).
pub fn star_query(buffer: &Buffer, index: usize) -> String {
    let label = search_label(buffer, index);
    label
        .split_whitespace()
        .max_by_key(|word| word.len())
        .unwrap_or(label)
        .to_lowercase()
}
