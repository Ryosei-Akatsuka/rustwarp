//! Structural buffer for the block workspace.
//!
//! The block editor is a graph, not a text document. This module projects it into a stable
//! pre-order sequence of real blocks plus, per block, the ordered "argument" entries that `h`/`l`
//! cycles through: the block itself, its editable fields, its value inputs and its C-block
//! branches. Geometry comes from [`Layout`] so every cursor target has a rect to draw and scroll
//! to.

use std::collections::{BTreeMap, HashMap};

use egui::{Pos2, Rect, Vec2, vec2};

use crate::definitions::{Definitions, Shape};
use crate::layout::Layout;
use crate::model::{Block, Id, Socket, Workspace};
use crate::render::View;

/// One h/l-stop on a block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArgKind {
    /// The block itself.
    Block,
    /// A value or statement input. Empty slots are included.
    Input { name: String, statement: bool },
    /// An editable field.
    Field { name: String },
}

#[derive(Clone, Debug)]
pub struct ArgEntry {
    pub kind: ArgKind,
    /// World-space rect of the stop (the whole block for [`ArgKind::Block`]).
    pub rect: Rect,
    /// Real occupant of an input slot, if any.
    pub occupant: Option<Id>,
}

/// A real (non-shadow) block in the workspace.
#[derive(Clone, Debug)]
pub struct BlockInfo {
    pub id: Id,
    pub opcode: String,
    /// Rendered / resolved label used by the HUD and `*`/`#`.
    pub label: String,
    /// Lower-cased haystack used by `/`, `n`, `N` and the block picker.
    pub search: String,
    /// World-space bounds of the block itself (not its stack).
    pub rect: Rect,
    /// True for round/boolean/square blocks (they occupy value inputs).
    pub reporter: bool,
    /// Ordered h/l stops. Index 0 is always [`ArgKind::Block`].
    pub args: Vec<ArgEntry>,
    pub parent: Option<Socket>,
    /// Index into [`Buffer::roots`].
    pub stack: usize,
    /// Index into [`Buffer::blocks`] (pre-order).
    pub preorder: usize,
    /// Nesting depth (C-block / argument level); kept for adapters and debugging.
    #[allow(dead_code)]
    pub depth: usize,
}

impl BlockInfo {
    pub fn arg_index(&self, kind: &ArgKind) -> Option<usize> {
        self.args.iter().position(|entry| &entry.kind == kind)
    }

    pub fn screen_rect(&self, view: View) -> Rect {
        view.rect(self.rect)
    }
}

/// Cursor target. Every variant names a block; inputs and fields additionally name their stop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Position {
    Block(Id),
    Input { block: Id, name: String },
    Field { block: Id, name: String },
}

impl Position {
    pub fn block(&self) -> &Id {
        match self {
            Self::Block(id) | Self::Input { block: id, .. } | Self::Field { block: id, .. } => id,
        }
    }

    pub fn input(&self) -> Option<(&str, &str)> {
        match self {
            Self::Input { block, name } => Some((block, name)),
            _ => None,
        }
    }

    pub fn field(&self) -> Option<(&str, &str)> {
        match self {
            Self::Field { block, name } => Some((block, name)),
            _ => None,
        }
    }
}

/// The projected workspace. Rebuild it whenever the model changes.
#[derive(Clone, Debug, Default)]
pub struct Buffer {
    /// Real blocks in pre-order.
    pub blocks: Vec<BlockInfo>,
    pub index: HashMap<Id, usize>,
    /// Pre-order indices of the first block of every top-level stack, in reading order.
    pub roots: Vec<usize>,
    /// Every stack's pre-order indices (all descendants, fields excluded).
    pub stacks: Vec<Vec<usize>>,
    /// `id -> next block` for the blocks in the buffer.
    pub next: HashMap<Id, usize>,
    /// `id -> input names that are C-block branches`.
    pub branches: BTreeMap<Id, Vec<String>>,
}

impl Buffer {
    pub fn build(workspace: &Workspace, layout: &Layout, definitions: &Definitions) -> Self {
        let mut buffer = Self::default();
        let mut ordered: Vec<(f32, f32, &Id)> = workspace
            .roots
            .iter()
            .filter(|id| is_real(workspace, id))
            .map(|id| {
                let at = layout
                    .block(id)
                    .map(|placed| placed.at)
                    .or_else(|| workspace.blocks.get(id).map(|block| block.at))
                    .unwrap_or(Pos2::ZERO);
                (at.y, at.x, id)
            })
            .collect();
        ordered.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        buffer.roots.reserve(ordered.len());
        buffer.stacks.resize_with(ordered.len(), Vec::new);

        for (stack, (_, _, root)) in ordered.into_iter().enumerate() {
            let branch_names = branch_names(workspace, root);
            if !branch_names.is_empty() {
                buffer.branches.insert(root.clone(), branch_names);
            }
            buffer.push_tree(workspace, layout, definitions, root, stack, None, 0);
        }
        // Resolve the next links after pre-order indices are known.
        let next: Vec<(Id, Id)> = workspace
            .blocks
            .iter()
            .filter_map(|(id, block)| Some((id.clone(), block.next.clone()?)))
            .filter(|(_, next)| buffer.index.contains_key(next))
            .collect();
        for (id, next) in next {
            if let Some(index) = buffer.index.get(&next).copied() {
                buffer.next.insert(id, index);
            }
        }
        buffer
    }

    #[allow(clippy::too_many_arguments)]
    fn push_tree(
        &mut self,
        workspace: &Workspace,
        layout: &Layout,
        definitions: &Definitions,
        id: &Id,
        stack: usize,
        parent: Option<Socket>,
        depth: usize,
    ) {
        if !is_real(workspace, id) || self.index.contains_key(id) {
            return;
        }
        let Some(block) = workspace.blocks.get(id) else {
            return;
        };
        let preorder = self.blocks.len();
        let is_root = parent.is_none();
        let args = argument_entries(workspace, layout, id, block);
        let info = BlockInfo {
            id: id.clone(),
            opcode: block.opcode.clone(),
            label: block_label(layout, block, id),
            search: search_text(workspace, layout, block, id),
            rect: block_rect(layout, id, block),
            reporter: matches!(
                block.shape(definitions),
                Shape::Round | Shape::Boolean | Shape::Square
            ),
            args,
            parent,
            stack,
            preorder,
            depth,
        };
        self.index.insert(id.clone(), preorder);
        self.blocks.push(info);
        self.stacks[stack].push(preorder);
        if is_root {
            self.roots.push(preorder);
        }

        // Children in visual argument order: value inputs in row order, then C-block branches.
        for (socket, child) in ordered_children(workspace, layout, id, block) {
            self.push_tree(
                workspace,
                layout,
                definitions,
                &child,
                stack,
                Some(socket),
                depth + 1,
            );
        }
        if let Some(next) = block.next.clone().filter(|next| is_real(workspace, next)) {
            self.push_tree(
                workspace,
                layout,
                definitions,
                &next,
                stack,
                Some(Socket::Next(id.clone())),
                depth,
            );
        }
    }

    pub fn get(&self, id: &str) -> Option<&BlockInfo> {
        self.index.get(id).and_then(|index| self.blocks.get(*index))
    }

    pub fn root_of(&self, index: usize) -> usize {
        let stack = self.blocks[index].stack;
        self.roots[stack]
    }

    /// First block of the immediate chain (`next` spine) containing `index`.
    pub fn spine_head(&self, index: usize) -> usize {
        let mut current = index;
        let mut seen = std::collections::BTreeSet::new();
        while seen.insert(current) {
            let Some(Socket::Next(previous)) = self.blocks[current].parent.clone() else {
                break;
            };
            match self.get(&previous) {
                Some(info) => current = info.preorder,
                None => break,
            }
        }
        current
    }

    /// Last block of the immediate chain containing `index`.
    pub fn spine_tail(&self, index: usize) -> usize {
        let mut current = index;
        let mut seen = std::collections::BTreeSet::new();
        while seen.insert(current) {
            match self.next.get(&self.blocks[current].id).copied() {
                Some(next) => current = next,
                None => break,
            }
        }
        current
    }

    pub fn next_index(&self, index: usize) -> Option<usize> {
        self.next.get(&self.blocks[index].id).copied()
    }

    /// Every block of `index`'s immediate chain, head first.
    pub fn spine(&self, index: usize) -> Vec<usize> {
        let head = self.spine_head(index);
        let mut out = Vec::new();
        let mut current = Some(head);
        while let Some(index) = current {
            out.push(index);
            current = self.next_index(index);
        }
        out
    }

    /// Pre-order slice between two blocks (inclusive, direction agnostic).
    ///
    /// Within one stack this is the plain pre-order slice. Across stacks it is the suffix of the
    /// earlier stack followed by the prefix of the later one, matching visual line selection.
    pub fn between(&self, a: usize, b: usize) -> Vec<usize> {
        if a == b {
            return vec![a];
        }
        let (first, second) = if a <= b { (a, b) } else { (b, a) };
        if self.blocks[first].stack == self.blocks[second].stack {
            return (first..=second).collect();
        }
        let first_stack = self.blocks[first].stack;
        let second_stack = self.blocks[second].stack;
        let stack_end = |stack: usize| {
            self.roots
                .get(stack + 1)
                .copied()
                .unwrap_or(self.blocks.len())
        };
        let mut out: Vec<usize> = (first..stack_end(first_stack)).collect();
        out.extend(self.roots[second_stack]..=second);
        out
    }

    /// Blocks of a stack belonging to the same C-block boundary as `index`.
    pub fn block_boundary(&self, index: usize, forward: bool) -> Option<usize> {
        let info = &self.blocks[index];
        let parent = info.parent.clone();
        match parent {
            Some(Socket::Input(holder, _)) => {
                let holder_info = self.get(&holder)?;
                if forward {
                    // Last pre-order descendant of the holder before its next sibling.
                    let end = holder_info.preorder + self.subtree_len(holder_info.preorder);
                    Some(end.saturating_sub(1).max(holder_info.preorder))
                } else {
                    Some(holder_info.preorder)
                }
            }
            Some(Socket::Next(previous)) => {
                let previous = self.get(&previous)?;
                if forward {
                    let end = previous.preorder + self.subtree_len(previous.preorder);
                    Some(end.saturating_sub(1))
                } else {
                    Some(previous.preorder)
                }
            }
            None => {
                if forward {
                    let stack = info.stack;
                    self.stacks[stack].last().copied()
                } else {
                    Some(self.roots[info.stack])
                }
            }
        }
    }

    fn subtree_len(&self, index: usize) -> usize {
        let id = &self.blocks[index].id;
        let mut count = 1;
        for other in &self.blocks[index + 1..] {
            if !descends_from(&self.blocks, other, id) {
                break;
            }
            count += 1;
        }
        count
    }
}

fn descends_from(blocks: &[BlockInfo], info: &BlockInfo, ancestor: &str) -> bool {
    let mut parent = info.parent.as_ref();
    let mut seen = std::collections::BTreeSet::new();
    while let Some(socket) = parent {
        if !seen.insert(socket.parent().clone()) {
            return false;
        }
        if socket.parent() == ancestor {
            return true;
        }
        let Some(index) = blocks.iter().position(|block| &block.id == socket.parent()) else {
            return false;
        };
        parent = blocks[index].parent.as_ref();
    }
    false
}

pub fn is_real(workspace: &Workspace, id: &str) -> bool {
    workspace
        .blocks
        .get(id)
        .is_some_and(|block| !block.shadow && block.opcode != "procedures_prototype")
}

fn block_rect(layout: &Layout, id: &str, block: &Block) -> Rect {
    layout
        .block(id)
        .map(|placed| placed.bounds)
        .unwrap_or_else(|| Rect::from_min_size(block.at, vec2(48.0, 32.0)))
}

/// Rendered text of the block (labels, resolved dropdown values, images-as-text).
fn block_label(layout: &Layout, block: &Block, id: &str) -> String {
    if let Some(placed) = layout.block(id) {
        let mut parts = Vec::new();
        for decoration in &placed.measure.decorations {
            match decoration {
                crate::layout::Visual::Text { text, .. } if !text.is_empty() => {
                    parts.push(text.as_str())
                }
                crate::layout::Visual::Image { source, .. } => {
                    if let Some(token) = image_token(source) {
                        parts.push(token);
                    }
                }
                _ => {}
            }
        }
        if !parts.is_empty() {
            return parts
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
        }
    }
    let mut parts = Vec::new();
    for field in block.fields.values() {
        if !field.text.is_empty() {
            parts.push(field.text.as_str());
        }
    }
    if parts.is_empty() {
        block.opcode.replace('_', " ")
    } else {
        parts.join(" ")
    }
}

fn image_token(source: &str) -> Option<&'static str> {
    if source.ends_with("rotate-right.svg") {
        Some("clockwise")
    } else if source.ends_with("rotate-left.svg") {
        Some("anti-clockwise")
    } else if source.ends_with("green-flag.svg") {
        Some("flag")
    } else {
        None
    }
}

/// Lower-cased haystack: opcode words, rendered label, resolved field text, variable names,
/// custom-block proccode and attached comment text.
fn search_text(workspace: &Workspace, layout: &Layout, block: &Block, id: &str) -> String {
    let mut out = String::new();
    out.push_str(&block.opcode.to_lowercase());
    out.push(' ');
    out.push_str(&block.opcode.replace('_', " ").to_lowercase());
    if let Some(alias) = opcode_aliases(&block.opcode) {
        out.push(' ');
        out.push_str(alias);
    }
    let label = block_label(layout, block, id);
    if !label.is_empty() {
        out.push(' ');
        out.push_str(&label.to_lowercase());
    }
    for field in block.fields.values() {
        if !field.text.is_empty() {
            out.push(' ');
            out.push_str(&field.text.to_lowercase());
        }
        if let Some(var_id) = &field.id
            && let Some(variable) = workspace.variables.get(var_id)
        {
            out.push(' ');
            out.push_str(&variable.name.to_lowercase());
        }
    }
    if let Some(mutation) = &block.mutation
        && let Some(code) = mutation.attr("proccode")
    {
        out.push(' ');
        out.push_str(
            &code
                .replace("%s", " ")
                .replace("%b", " ")
                .replace("%n", " ")
                .to_lowercase(),
        );
    }
    for child in block
        .inputs
        .values()
        .filter_map(|input| input.visible())
        .filter_map(|child| workspace.blocks.get(child))
    {
        for field in child.fields.values() {
            if !field.text.is_empty() {
                out.push(' ');
                out.push_str(&field.text.to_lowercase());
            }
        }
    }
    for comment in workspace
        .comments
        .values()
        .filter(|comment| comment.block.as_deref() == Some(id))
    {
        out.push(' ');
        out.push_str(&comment.text.to_lowercase());
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Human aliases that are not derivable from the opcode words.
fn opcode_aliases(opcode: &str) -> Option<&'static str> {
    Some(match opcode {
        "event_whenflagclicked" => "flag green flag start",
        "event_whenkeypressed" => "key press",
        "event_whenbroadcastreceived" => "broadcast receive message",
        "control_start_as_clone" => "clone start",
        "motion_turnright" => "right cw clockwise",
        "motion_turnleft" => "left ccw counterclockwise",
        "motion_goto" => "go to",
        "motion_glidesecstoxy" => "glide",
        "looks_say" => "say speak",
        "looks_sayforsecs" => "say speak wait",
        "looks_think" => "think",
        "looks_switchcostumeto" => "costume",
        "looks_switchbackdropto" => "backdrop background",
        "sound_play" => "sound audio",
        "sound_playuntildone" => "sound audio wait",
        "control_wait" => "delay",
        "control_repeat" => "loop",
        "control_forever" => "loop",
        "control_if" => "if",
        "control_if_else" => "if else",
        "data_setvariableto" => "set variable",
        "data_changevariableby" => "change variable",
        "procedures_call" => "custom block",
        "procedures_definition" => "define custom block",
        _ => return None,
    })
}

/// Ordered value/statement children (value inputs first, then statement branches).
fn ordered_children(
    workspace: &Workspace,
    layout: &Layout,
    id: &str,
    block: &Block,
) -> Vec<(Socket, Id)> {
    let mut value = Vec::new();
    let mut statements = Vec::new();
    for (name, input) in &block.inputs {
        let Some(child) = input.active.as_ref().or(input.shadow.as_ref()) else {
            continue;
        };
        if !is_real(workspace, child) {
            continue;
        }
        let socket = Socket::Input(id.to_owned(), name.clone());
        if input.statement {
            statements.push((socket, child.clone()));
        } else {
            value.push((socket, child.clone()));
        }
    }
    value.sort_by(|a, b| input_x(layout, id, &a.0).total_cmp(&input_x(layout, id, &b.0)));
    statements.sort_by(|a, b| input_y(layout, id, &a.0).total_cmp(&input_y(layout, id, &b.0)));
    value.extend(statements);
    value
}

fn branch_names(workspace: &Workspace, id: &str) -> Vec<String> {
    workspace
        .blocks
        .get(id)
        .map(|block| {
            block
                .inputs
                .iter()
                .filter(|(_, input)| input.statement)
                .map(|(name, _)| name.clone())
                .collect()
        })
        .unwrap_or_default()
}

fn argument_entries(
    workspace: &Workspace,
    layout: &Layout,
    id: &str,
    block: &Block,
) -> Vec<ArgEntry> {
    let mut rows: Vec<(f32, f32, ArgEntry)> = Vec::new();
    if let Some(placed) = layout.block(id) {
        rows.push((
            placed.bounds.min.y,
            placed.bounds.min.x,
            ArgEntry {
                kind: ArgKind::Block,
                rect: placed.bounds,
                occupant: None,
            },
        ));
        for field in &placed.measure.fields {
            let world = field.rect.translate(placed.at.to_vec2());
            rows.push((
                world.min.y,
                world.min.x,
                ArgEntry {
                    kind: ArgKind::Field {
                        name: field.arg.name.clone(),
                    },
                    rect: world,
                    occupant: None,
                },
            ));
        }
        for port in &placed.measure.ports {
            let name = match &port.socket {
                Socket::Input(_, name) => name.clone(),
                Socket::Next(_) => continue,
            };
            let world = if let Some(child) = block
                .inputs
                .get(&name)
                .and_then(|input| input.active.as_ref().or(input.shadow.as_ref()))
                .and_then(|child| layout.block(child))
            {
                child.bounds
            } else {
                Rect::from_center_size(port.at + placed.at.to_vec2(), Vec2::splat(18.0))
            };
            let occupant = block
                .inputs
                .get(&name)
                .and_then(|input| input.active.as_ref().or(input.shadow.as_ref()))
                .filter(|id| is_real(workspace, id))
                .cloned();
            rows.push((
                world.min.y,
                world.min.x,
                ArgEntry {
                    kind: ArgKind::Input {
                        name,
                        statement: port.statement,
                    },
                    rect: world,
                    occupant,
                },
            ));
        }
    }
    if rows.is_empty() {
        let rect = block_rect(layout, id, block);
        rows.push((
            0.0,
            0.0,
            ArgEntry {
                kind: ArgKind::Block,
                rect,
                occupant: None,
            },
        ));
        for name in block.fields.keys() {
            rows.push((
                0.0,
                0.0,
                ArgEntry {
                    kind: ArgKind::Field { name: name.clone() },
                    rect,
                    occupant: None,
                },
            ));
        }
        for (name, input) in &block.inputs {
            rows.push((
                input.statement as u8 as f32,
                0.0,
                ArgEntry {
                    kind: ArgKind::Input {
                        name: name.clone(),
                        statement: input.statement,
                    },
                    rect,
                    occupant: input
                        .active
                        .as_ref()
                        .or(input.shadow.as_ref())
                        .filter(|id| is_real(workspace, id))
                        .cloned(),
                },
            ));
        }
    }
    // Sort by row, then x. Rounding y keeps fields on the same visual row together.
    rows.sort_by(|a, b| {
        (a.0 / 4.0)
            .round()
            .total_cmp(&(b.0 / 4.0).round())
            .then(a.1.total_cmp(&b.1))
    });
    // The block itself is always the first stop even if a decoration has a negative y.
    if let Some(index) = rows
        .iter()
        .position(|(_, _, entry)| entry.kind == ArgKind::Block)
    {
        let block_entry = rows.remove(index);
        rows.insert(0, block_entry);
    }
    rows.into_iter().map(|(_, _, entry)| entry).collect()
}

fn input_x(layout: &Layout, id: &str, socket: &Socket) -> f32 {
    input_port(layout, id, socket).map_or(0.0, |port| port.at.x)
}

fn input_y(layout: &Layout, id: &str, socket: &Socket) -> f32 {
    input_port(layout, id, socket).map_or(0.0, |port| port.at.y)
}

fn input_port<'a>(
    layout: &'a Layout,
    id: &str,
    socket: &Socket,
) -> Option<&'a crate::layout::Port> {
    let Socket::Input(_, name) = socket else {
        return None;
    };
    layout
        .block(id)?
        .measure
        .ports
        .iter()
        .find(|port| matches!(&port.socket, Socket::Input(_, other) if other == name))
}

/// World-space rect for a position.
pub fn world_rect_for(position: &Position, buffer: &Buffer) -> Option<Rect> {
    let info = buffer.get(position.block())?;
    match position {
        Position::Block(_) => Some(info.rect),
        Position::Field { name, .. } => info
            .args
            .iter()
            .find(|entry| matches!(&entry.kind, ArgKind::Field { name: field } if field == name))
            .map(|entry| entry.rect),
        Position::Input { name, .. } => info
            .args
            .iter()
            .find(
                |entry| matches!(&entry.kind, ArgKind::Input { name: field, .. } if field == name),
            )
            .map(|entry| entry.rect),
    }
}

/// Screen-space rect for a position. Inputs that are hidden fall back to the holder.
pub fn position_rect(position: &Position, buffer: &Buffer, view: View) -> Option<Rect> {
    let info = buffer.get(position.block())?;
    Some(view.rect(world_rect_for(position, buffer).unwrap_or(info.rect)))
}
