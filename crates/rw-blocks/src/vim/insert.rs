//! Block insertion: structural placement, literal value creation and the Vim block picker.
//!
//! The picker is owned by RustWarp, not by the `middle-click-popup` addon. It reads the same flyout
//! workspace and `BlockChoice` metadata the addon uses, so it works with every addon disabled.

use std::collections::BTreeSet;

use egui::Pos2;
use serde_json::Value;

use super::buffer::{ArgKind, Buffer, Position};
use super::operators;
use super::parser::InsertIntent;
use super::registers::{Register, Run};
use crate::Editor;
use crate::model::{Block, Field as ModelField, Id, Socket, Workspace};

/// Where a new block / register is attached.
#[derive(Clone, Debug, PartialEq)]
pub enum Placement {
    After(Position),
    Before(Position),
    /// A statement branch head/tail.
    InsideTop {
        holder: Id,
        name: String,
    },
    InsideEnd {
        holder: Id,
        name: String,
    },
    /// A value input slot.
    Input {
        holder: Id,
        name: String,
    },
    /// Free stack at a workspace position.
    Loose(Pos2),
}

impl Placement {
    pub fn from_intent(buffer: &Buffer, cursor: &Position, intent: InsertIntent) -> Self {
        match (cursor, intent) {
            (Position::Input { block, name }, _) => {
                let statement = buffer.get(block).is_some_and(|info| {
                    info.args.iter().any(|entry| {
                        matches!(&entry.kind, ArgKind::Input { name: field, statement: true } if field == name)
                    })
                });
                if statement {
                    match intent {
                        InsertIntent::InsideTop | InsertIntent::Above => Self::InsideTop {
                            holder: block.clone(),
                            name: name.clone(),
                        },
                        _ => Self::InsideEnd {
                            holder: block.clone(),
                            name: name.clone(),
                        },
                    }
                } else {
                    // A value argument holds a block: fill the slot when the template matches,
                    // otherwise `place` falls back to inserting below the holder.
                    Self::Input {
                        holder: block.clone(),
                        name: name.clone(),
                    }
                }
            }
            (Position::Field { .. }, _) => Self::After(Position::Block(cursor.block().clone())),
            (Position::Block(block), InsertIntent::InsideTop) => {
                if let Some(name) = branch_of(buffer, block).first() {
                    Self::InsideTop {
                        holder: block.clone(),
                        name: name.clone(),
                    }
                } else {
                    Self::Before(Position::Block(block.clone()))
                }
            }
            (Position::Block(block), InsertIntent::InsideEnd) => {
                if let Some(name) = branch_of(buffer, block).first() {
                    Self::InsideEnd {
                        holder: block.clone(),
                        name: name.clone(),
                    }
                } else {
                    Self::After(Position::Block(block.clone()))
                }
            }
            (Position::Block(block), InsertIntent::Above) => {
                Self::Before(Position::Block(block.clone()))
            }
            (Position::Block(block), _) => Self::After(Position::Block(block.clone())),
        }
    }

    /// Placement after deleting a range: `anchor` is the surviving neighbour.
    pub fn after_delete(
        buffer: &Buffer,
        before: &Workspace,
        head: &str,
        tail: &str,
    ) -> Option<Self> {
        let socket = before.parent_of(head);
        if let Some(socket) = socket {
            match socket {
                Socket::Next(previous) => {
                    return Some(Self::After(Position::Block(previous)));
                }
                Socket::Input(holder, name) => {
                    let statement = before
                        .blocks
                        .get(&holder)
                        .and_then(|block| block.inputs.get(&name))
                        .is_some_and(|input| input.statement);
                    return Some(if statement {
                        Self::InsideTop { holder, name }
                    } else {
                        Self::Input { holder, name }
                    });
                }
            }
        }
        let follower = before.blocks.get(tail).and_then(|block| block.next.clone());
        if let Some(follower) = follower {
            return Some(Self::Before(Position::Block(follower)));
        }
        let at = before
            .blocks
            .get(head)
            .map(|block| block.at)
            .unwrap_or(Pos2::ZERO);
        let _ = buffer;
        Some(Self::Loose(at))
    }
}

fn branch_of(buffer: &Buffer, block: &str) -> Vec<String> {
    buffer
        .get(block)
        .map(|info| {
            info.args
                .iter()
                .filter_map(|entry| match &entry.kind {
                    ArgKind::Input {
                        name,
                        statement: true,
                    } => Some(name.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Build a one-run register from a source workspace root (flyout template).
pub fn register_from(source: &Workspace, root: &str, editor: &Editor) -> Option<Register> {
    let mut fragment = source.single_script(root);
    fragment.roots = vec![root.to_owned()];
    let at = source
        .blocks
        .get(root)
        .map(|block| block.at)
        .unwrap_or(Pos2::ZERO);
    let is_value = source
        .blocks
        .get(root)
        .is_some_and(|block| block.shape(&editor.definitions).reporter());
    Some(Register {
        runs: vec![Run {
            workspace: fragment,
            root: root.to_owned(),
            at,
        }],
        is_value,
    })
}

/// Place a register with a placement. Returns the new head block id.
pub fn place(editor: &mut Editor, register: &Register, placement: &Placement) -> Option<Id> {
    match placement {
        Placement::After(position) => {
            let block = match position {
                Position::Block(block) => block.clone(),
                Position::Input { block, .. } => block.clone(),
                Position::Field { block, .. } => block.clone(),
            };
            if let Position::Input { name, .. } = position {
                let statement = editor
                    .workspace
                    .blocks
                    .get(&block)
                    .and_then(|node| node.inputs.get(name))
                    .is_some_and(|input| input.statement);
                if statement {
                    return operators::paste_inside_end(editor, register, &block, name);
                }
                if register.is_value {
                    return operators::paste_input(editor, register, &block, name);
                }
                return operators::paste_after(editor, register, &block);
            }
            operators::paste_after(editor, register, &block)
        }
        Placement::Before(position) => {
            let block = match position {
                Position::Block(block) => block.clone(),
                Position::Input { block, .. } => block.clone(),
                Position::Field { block, .. } => block.clone(),
            };
            operators::paste_before(editor, register, &block)
        }
        Placement::InsideTop { holder, name } => {
            if register.is_value {
                operators::paste_input(editor, register, holder, name)
            } else {
                operators::paste_inside_top(editor, register, holder, name)
            }
        }
        Placement::InsideEnd { holder, name } => {
            if register.is_value {
                operators::paste_input(editor, register, holder, name)
            } else {
                operators::paste_inside_end(editor, register, holder, name)
            }
        }
        Placement::Input { holder, name } => operators::paste_input(editor, register, holder, name),
        Placement::Loose(at) => operators::paste_loose(editor, register, *at),
    }
}

/// The value check of an input from the block definitions.
fn input_check(editor: &Editor, holder: &str, name: &str) -> Value {
    let Some(block) = editor.workspace.blocks.get(holder) else {
        return Value::Null;
    };
    crate::definitions::definition(&editor.definitions, &block.opcode)
        .and_then(|definition| {
            definition.rows.iter().find_map(|(_, args, _)| {
                args.iter()
                    .find(|arg| arg.name == name)
                    .map(|arg| arg.check.clone())
            })
        })
        .unwrap_or(Value::Null)
}

fn literal_opcode(check: &Value) -> Option<&'static str> {
    let text = match check {
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    };
    if text.contains("Boolean") && !text.contains("Number") && !text.contains("String") {
        return None;
    }
    if text.contains("Number") && !text.contains("String") {
        Some("math_number")
    } else {
        Some("text")
    }
}

/// Ensure a real literal block occupies `holder`'s value input and return its id.
///
/// Existing shadows are returned as-is so their field can be edited directly.
pub fn ensure_literal(editor: &mut Editor, holder: &str, name: &str) -> Option<Id> {
    let visible = editor
        .workspace
        .blocks
        .get(holder)
        .and_then(|block| block.inputs.get(name))
        .and_then(|input| input.visible().cloned());
    if let Some(id) = visible {
        return Some(id);
    }
    let opcode = literal_opcode(&input_check(editor, holder, name))?;
    let at = editor
        .workspace
        .blocks
        .get(holder)
        .map(|block| block.at)
        .unwrap_or(Pos2::ZERO);
    let id = editor.new_id();
    let mut block = Block {
        opcode: opcode.to_owned(),
        at,
        ..Block::default()
    };
    if opcode == "math_number" {
        block.fields.insert(
            "NUM".into(),
            ModelField {
                text: "0".into(),
                ..ModelField::default()
            },
        );
    } else {
        block.fields.insert(
            "TEXT".into(),
            ModelField {
                text: String::new(),
                ..ModelField::default()
            },
        );
    }
    editor.workspace.blocks.insert(id.clone(), block);
    editor.workspace.connect(
        &id,
        &Socket::Input(holder.to_owned(), name.to_owned()),
        false,
        at,
    );
    editor.layout_dirty = true;
    Some(id)
}

/// First editable field of a block (its own fields, then a shadow occupant's fields).
pub fn first_field(editor: &Editor, block: &str) -> Option<String> {
    if let Some(placed) = editor.layout.block(block)
        && let Some(field) = placed.measure.fields.first()
    {
        return Some(field.arg.name.clone());
    }
    if let Some(field) = editor
        .workspace
        .blocks
        .get(block)
        .and_then(|node| node.fields.keys().next())
    {
        return Some(field.clone());
    }
    let occupant = editor.workspace.blocks.get(block).and_then(|node| {
        node.inputs
            .values()
            .find_map(|input| input.shadow.as_ref().filter(|_| input.active.is_none()))
    });
    occupant.and_then(|shadow| {
        editor
            .workspace
            .blocks
            .get(shadow)
            .and_then(|node| node.fields.keys().next().cloned())
    })
}

/// Descend into a reporter's first editable field (max depth 3).
fn first_field_deep(editor: &Editor, block: &str, depth: usize) -> Option<(Id, String)> {
    if depth > 3 {
        return None;
    }
    if let Some(field) = first_field(editor, block) {
        return Some((block.to_owned(), field));
    }
    let child = editor.workspace.blocks.get(block).and_then(|node| {
        node.inputs
            .values()
            .find_map(|input| input.visible().cloned())
    })?;
    first_field_deep(editor, &child, depth + 1)
}

/// Edit the value at the cursor: the targeted argument, or the first/last value argument.
/// Returns the literal/occupant block and field name to open.
pub fn value_at(
    editor: &mut Editor,
    buffer: &Buffer,
    cursor: &Position,
    last: bool,
) -> Option<(Id, String)> {
    let (holder, name) = match cursor {
        Position::Field { .. } => {
            let block = cursor.block().clone();
            let field = cursor.field()?.1.to_owned();
            return Some((block, field));
        }
        Position::Input { block, name } => {
            let statement = buffer.get(block).is_some_and(|info| {
                info.args.iter().any(|entry| {
                    matches!(&entry.kind, ArgKind::Input { name: field, statement: true } if field == name)
                })
            });
            if statement {
                return None;
            }
            (block.clone(), name.clone())
        }
        Position::Block(block) => {
            let info = buffer.get(block)?;
            let names: Vec<String> = info
                .args
                .iter()
                .filter_map(|entry| match &entry.kind {
                    ArgKind::Input {
                        name,
                        statement: false,
                    } => Some(name.clone()),
                    _ => None,
                })
                .collect();
            let name = if last { names.last() } else { names.first() }?;
            (block.clone(), name.clone())
        }
    };
    let literal = ensure_literal(editor, &holder, &name)?;
    first_field_deep(editor, &literal, 0)
}

/// First editable field under the cursor (Enter).
pub fn enter_field(
    buffer: &Buffer,
    workspace: &Workspace,
    cursor: &Position,
) -> Option<(Id, String)> {
    match cursor {
        Position::Field { block, name } => Some((block.clone(), name.clone())),
        Position::Input { block, name } => {
            let occupant = workspace
                .blocks
                .get(block)?
                .inputs
                .get(name)?
                .visible()
                .cloned()?;
            workspace
                .blocks
                .get(&occupant)?
                .fields
                .keys()
                .next()
                .map(|field| (occupant, field.clone()))
        }
        Position::Block(block) => {
            let info = buffer.get(block)?;
            if let Some(ArgKind::Field { name }) = info
                .args
                .iter()
                .map(|entry| &entry.kind)
                .find(|kind| matches!(kind, ArgKind::Field { .. }))
            {
                return Some((block.clone(), name.clone()));
            }
            let node = workspace.blocks.get(block)?;
            node.fields
                .keys()
                .next()
                .map(|field| (block.clone(), field.clone()))
                .or_else(|| {
                    node.inputs
                        .values()
                        .filter_map(|input| input.shadow.as_ref().or(input.active.as_ref()))
                        .find_map(|child| {
                            workspace
                                .blocks
                                .get(child)
                                .and_then(|child| child.fields.keys().next())
                                .map(|field| (child.clone(), field.clone()))
                        })
                })
        }
    }
}

/// Apply a menu option to a field. `value` is the Scratch value, `label` the rendered option.
pub fn apply_menu(editor: &mut Editor, block: &str, field: &str, label: &str, value: &str) -> bool {
    let Some(opcode) = editor
        .workspace
        .blocks
        .get(block)
        .map(|node| node.opcode.clone())
    else {
        return false;
    };
    let variable = crate::definitions::definition(&editor.definitions, &opcode)
        .and_then(|definition| {
            definition.rows.iter().find_map(|(_, args, _)| {
                args.iter()
                    .find(|arg| arg.name == field)
                    .map(|arg| arg.kind == "field_variable")
            })
        })
        .unwrap_or(false);
    let variable_type = variable.then(|| {
        editor
            .workspace
            .variables
            .get(value)
            .map(|variable| variable.kind.clone())
            .unwrap_or_default()
    });
    let mut detached = None;
    if let Some(node) = editor.workspace.blocks.get_mut(block) {
        if opcode == "control_stop" && field == "STOP_OPTION" {
            let has_next = value.starts_with("other scripts");
            let mut mutation = crate::model::Xml::new("mutation");
            mutation
                .attrs
                .insert("hasnext".into(), has_next.to_string());
            node.mutation = Some(mutation);
            if !has_next {
                detached = node.next.clone();
            }
        }
        node.fields.insert(
            field.to_owned(),
            ModelField {
                text: if variable { label } else { value }.to_owned(),
                id: variable.then(|| value.to_owned()),
                variable_type,
            },
        );
    }
    if let Some(next) = detached {
        let at = editor
            .workspace
            .blocks
            .get(&next)
            .map(|block| block.at + egui::vec2(48.0, 0.0))
            .unwrap_or(Pos2::ZERO);
        editor.workspace.detach(&next, at);
    }
    editor.layout_dirty = true;
    true
}

/// One entry of the Vim block picker.
#[derive(Clone, Debug)]
pub struct PickerChoice {
    pub label: String,
    pub opcode: String,
    pub category: String,
    pub root: Id,
    pub search: String,
}

/// Build the picker list from the flyout templates (works with every addon disabled).
pub fn choices(editor: &Editor) -> Vec<PickerChoice> {
    let mut seen = BTreeSet::new();
    editor
        .flyout
        .workspace
        .roots
        .iter()
        .filter_map(|root| {
            let block = editor.flyout.workspace.blocks.get(root)?;
            let key = crate::addon_hooks::flyout_key(block);
            if !seen.insert(key.clone()) {
                return None;
            }
            let definition = crate::definitions::definition(&editor.definitions, &block.opcode);
            let (_, label, aliases) = crate::addon_hooks::build_block_choice(
                &editor.flyout.workspace,
                &editor.flyout.layout,
                root,
                definition,
                &key,
            );
            let mut search = format!("{key} {label} {}", aliases.join(" ")).to_lowercase();
            if let Some(definition) = definition {
                search.push(' ');
                search.push_str(&definition.category.to_lowercase());
            }
            Some(PickerChoice {
                label,
                opcode: key,
                category: definition
                    .map(|definition| definition.category.clone())
                    .unwrap_or_default(),
                root: root.clone(),
                search,
            })
        })
        .collect()
}

/// Filter and rank picker choices for a query.
pub fn filter<'a>(choices: &'a [PickerChoice], query: &str) -> Vec<&'a PickerChoice> {
    let tokens: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    if tokens.is_empty() {
        return choices.iter().collect();
    }
    let mut matched: Vec<(usize, &PickerChoice)> = choices
        .iter()
        .filter_map(|choice| {
            let hay = choice.search.as_str();
            tokens.iter().all(|token| hay.contains(token)).then(|| {
                let score = if hay.starts_with(&tokens[0]) {
                    0
                } else if choice.opcode.to_lowercase().contains(&tokens[0]) {
                    1
                } else {
                    2
                };
                (score, choice)
            })
        })
        .collect();
    matched.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.label.cmp(&b.1.label)));
    matched.into_iter().map(|(_, choice)| choice).collect()
}

/// Insert a picker choice at a placement. Returns the new head.
pub fn insert_choice(
    editor: &mut Editor,
    choice: &PickerChoice,
    placement: &Placement,
) -> Option<Id> {
    let register = register_from(&editor.flyout.workspace, &choice.root, editor)?;
    place(editor, &register, placement)
}

/// Open state for the Vim block picker.
#[derive(Clone, Debug)]
pub struct Picker {
    pub placement: Placement,
    pub query: String,
    pub selected: usize,
    pub focus: bool,
    pub choices: Vec<PickerChoice>,
    /// Original i/a/o/O intent, kept so `.` can repeat the insertion at a new cursor.
    pub intent: Option<InsertIntent>,
}

impl Picker {
    pub fn new(editor: &Editor, placement: Placement, change: bool) -> Self {
        Self::new_with_intent(editor, placement, change, None)
    }

    pub fn new_with_intent(
        editor: &Editor,
        placement: Placement,
        _change: bool,
        intent: Option<InsertIntent>,
    ) -> Self {
        Self {
            placement,
            query: String::new(),
            selected: 0,
            focus: true,
            choices: choices(editor),
            intent,
        }
    }

    pub fn visible(&self) -> Vec<&PickerChoice> {
        filter(&self.choices, &self.query)
    }

    pub fn move_selection(&mut self, delta: isize) {
        let len = self.visible().len();
        if len == 0 {
            self.selected = 0;
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(len as isize) as usize;
    }

    pub fn selected_choice(&self) -> Option<PickerChoice> {
        let visible = self.visible();
        let index = self.selected.min(visible.len().saturating_sub(1));
        visible.get(index).map(|choice| (*choice).clone())
    }
}

/// Open state for a keyboard menu-field picker.
#[derive(Clone, Debug)]
pub struct ListPicker {
    pub block: Id,
    pub field: String,
    pub options: Vec<(String, String)>,
    pub selected: usize,
}

impl ListPicker {
    pub fn new(block: Id, field: String, options: Vec<(String, String)>, _change: bool) -> Self {
        let selected = 0;
        Self {
            block,
            field,
            options,
            selected,
        }
    }

    pub fn select_current(&mut self, value: &str, label: &str) {
        if let Some(index) = self
            .options
            .iter()
            .position(|(option, id)| id == value || option == label)
        {
            self.selected = index;
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.options.is_empty() {
            return;
        }
        let len = self.options.len() as isize;
        self.selected = (self.selected as isize + delta).rem_euclid(len) as usize;
    }

    pub fn current(&self) -> Option<(String, String)> {
        self.options.get(self.selected).cloned()
    }
}
