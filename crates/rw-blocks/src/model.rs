use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

use egui::{Pos2, Vec2, pos2};
use roxmltree::{Document, Node};
use serde_json::{Value, json};

use crate::definitions::{Definitions, Shape, definition};

pub(crate) type Id = String;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Field {
    pub text: String,
    pub id: Option<Id>,
    pub variable_type: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Input {
    pub statement: bool,
    pub active: Option<Id>,
    pub shadow: Option<Id>,
}

impl Input {
    pub fn visible(&self) -> Option<&Id> {
        self.active.as_ref().or(self.shadow.as_ref())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Block {
    pub opcode: String,
    pub at: Pos2,
    pub shadow: bool,
    pub fields: BTreeMap<String, Field>,
    pub inputs: BTreeMap<String, Input>,
    pub next: Option<Id>,
    pub mutation: Option<Xml>,
    pub attrs: BTreeMap<String, String>,
}

impl Block {
    pub fn shape(&self, definitions: &Definitions) -> Shape {
        match self.opcode.as_str() {
            "control_stop"
                if self
                    .fields
                    .get("STOP_OPTION")
                    .is_some_and(|f| f.text.starts_with("other scripts")) =>
            {
                Shape::Stack
            }
            "procedures_call" => match self.mutation.as_ref().and_then(|m| m.attr("return")) {
                Some("1" | "true") => Shape::Round,
                Some("2") => Shape::Boolean,
                _ => Shape::Stack,
            },
            _ => definition(definitions, &self.opcode)
                .map(|d| d.shape)
                .unwrap_or_default(),
        }
    }

    pub fn children(&self) -> impl Iterator<Item = &Id> {
        self.inputs
            .values()
            .flat_map(|i| i.active.iter().chain(i.shadow.iter()))
            .chain(self.next.iter())
    }

    pub fn argument_ids(&self) -> Vec<String> {
        self.mutation
            .as_ref()
            .and_then(|m| m.attr("argumentids"))
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Xml {
    pub tag: String,
    pub attrs: BTreeMap<String, String>,
    pub children: Vec<Xml>,
    pub text: String,
}

impl Xml {
    pub fn new(tag: &str) -> Self {
        Self {
            tag: tag.to_owned(),
            ..Self::default()
        }
    }

    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.get(key).map(String::as_str)
    }

    fn parse(node: Node<'_, '_>) -> Self {
        Self {
            tag: node.tag_name().name().to_owned(),
            attrs: attributes(node),
            children: node
                .children()
                .filter(Node::is_element)
                .map(Self::parse)
                .collect(),
            text: node
                .children()
                .filter(Node::is_text)
                .filter_map(|n| n.text())
                .collect(),
        }
    }

    fn write(&self, out: &mut String) {
        let _ = write!(out, "<{}", self.tag);
        for (key, value) in &self.attrs {
            attr(out, key, value);
        }
        out.push('>');
        escape(out, &self.text);
        for child in &self.children {
            child.write(out);
        }
        let _ = write!(out, "</{}>", self.tag);
    }

    pub fn to_xml(&self) -> String {
        let mut xml = String::new();
        self.write(&mut xml);
        xml
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Variable {
    pub name: String,
    pub kind: String,
    pub local: bool,
    pub cloud: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Comment {
    pub block: Option<Id>,
    pub text: String,
    pub at: Pos2,
    pub size: Vec2,
    pub minimized: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Workspace {
    pub blocks: BTreeMap<Id, Block>,
    pub roots: Vec<Id>,
    pub variables: BTreeMap<Id, Variable>,
    pub comments: BTreeMap<Id, Comment>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Socket {
    Next(Id),
    Input(Id, String),
}

impl Socket {
    pub fn parent(&self) -> &Id {
        match self {
            Self::Next(id) | Self::Input(id, _) => id,
        }
    }

    fn event(&self, event: &mut Value, parent: &str, input: &str) {
        event[parent] = json!(self.parent());
        if let Self::Input(_, name) = self {
            event[input] = json!(name);
        }
    }
}

fn attributes(node: Node<'_, '_>) -> BTreeMap<String, String> {
    node.attributes()
        .map(|a| (a.name().to_owned(), a.value().to_owned()))
        .collect()
}

fn number(node: Node<'_, '_>, key: &str, fallback: f32) -> f32 {
    node.attribute(key)
        .and_then(|value| value.parse::<f32>().ok())
        .filter(|x| x.is_finite())
        .unwrap_or(fallback)
}

fn parse_comment(node: Node<'_, '_>, block: Option<Id>) -> Comment {
    Comment {
        block,
        text: node.text().unwrap_or_default().to_owned(),
        at: pos2(number(node, "x", 0.0), number(node, "y", 0.0)),
        size: egui::vec2(number(node, "w", 160.0), number(node, "h", 80.0)),
        minimized: node.attribute("minimized") == Some("true"),
    }
}

impl Workspace {
    pub fn parse(xml: &str) -> Result<Self, roxmltree::Error> {
        let document = Document::parse(xml)?;
        let mut workspace = Self::default();
        for node in document.root_element().children().filter(Node::is_element) {
            match node.tag_name().name() {
                "block" | "shadow" => workspace.add_root(node),
                "variables" => {
                    for var in node.children().filter(|n| n.has_tag_name("variable")) {
                        if let Some(id) = var.attribute("id") {
                            workspace.variables.insert(
                                id.to_owned(),
                                Variable {
                                    name: var.text().unwrap_or_default().to_owned(),
                                    kind: var.attribute("type").unwrap_or_default().to_owned(),
                                    local: var.attribute("islocal") == Some("true"),
                                    cloud: var.attribute("iscloud") == Some("true"),
                                },
                            );
                        }
                    }
                }
                "comment" => {
                    let id = node
                        .attribute("id")
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("comment-{}", workspace.comments.len()));
                    workspace.comments.insert(id, parse_comment(node, None));
                }
                _ => {}
            }
        }
        let mut seen_roots = BTreeSet::new();
        workspace
            .roots
            .retain(|id| workspace.blocks.contains_key(id) && seen_roots.insert(id.clone()));
        Ok(workspace)
    }

    /// Decode the compact "RWB1" binary workspace payload produced by `web/workspace-binary.js`.
    pub fn from_binary(data: &[u8]) -> Option<Self> {
        const MAGIC: u32 = 0x5257_4231; // "RWB1"
        const NONE: u32 = u32::MAX;

        struct Reader<'a> {
            buf: &'a [u8],
            pos: usize,
        }
        impl<'a> Reader<'a> {
            fn remaining(&self) -> usize {
                self.buf.len().saturating_sub(self.pos)
            }
            fn u8(&mut self) -> Option<u8> {
                let v = *self.buf.get(self.pos)?;
                self.pos += 1;
                Some(v)
            }
            fn u16(&mut self) -> Option<u16> {
                let end = self.pos.checked_add(2)?;
                let s = self.buf.get(self.pos..end)?;
                self.pos = end;
                Some(u16::from_le_bytes([s[0], s[1]]))
            }
            fn u32(&mut self) -> Option<u32> {
                let end = self.pos.checked_add(4)?;
                let s = self.buf.get(self.pos..end)?;
                self.pos = end;
                Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
            }
            fn f32(&mut self) -> Option<f32> {
                let v = f32::from_bits(self.u32()?);
                Some(if v.is_finite() { v } else { 0.0 })
            }
            fn str_raw(&mut self) -> Option<String> {
                let len = self.u32()? as usize;
                let end = self.pos.checked_add(len)?;
                let s = self.buf.get(self.pos..end)?;
                self.pos = end;
                Some(String::from_utf8_lossy(s).into_owned())
            }
        }

        const MAX_PREALLOC: usize = 65_536;
        const MAX_XML_DEPTH: usize = 64;

        fn read_xml(r: &mut Reader<'_>, strings: &[String], depth: usize) -> Option<Xml> {
            if depth > MAX_XML_DEPTH {
                return None;
            }
            let tag = strings.get(r.u32()? as usize)?.clone();
            let attr_count = r.u16()? as usize;
            let mut attrs = BTreeMap::new();
            for _ in 0..attr_count {
                let k = strings.get(r.u32()? as usize)?.clone();
                let v = strings.get(r.u32()? as usize)?.clone();
                attrs.insert(k, v);
            }
            let text = strings.get(r.u32()? as usize)?.clone();
            let child_count = r.u16()? as usize;
            let mut children = Vec::with_capacity(child_count.min(r.remaining() / 8).min(MAX_PREALLOC));
            for _ in 0..child_count {
                children.push(read_xml(r, strings, depth + 1)?);
            }
            Some(Xml {
                tag,
                attrs,
                children,
                text,
            })
        }

        let mut r = Reader { buf: data, pos: 0 };
        if r.u32()? != MAGIC {
            return None;
        }
        let str_count = r.u32()? as usize;
        let mut strings = Vec::with_capacity(str_count.min(r.remaining() / 4).min(MAX_PREALLOC));
        for _ in 0..str_count {
            strings.push(r.str_raw()?);
        }
        let get_str = |idx: u32| -> Option<String> { strings.get(idx as usize).cloned() };
        let get_opt_str = |idx: u32| -> Option<Option<String>> {
            if idx == NONE {
                Some(None)
            } else {
                Some(Some(strings.get(idx as usize)?.clone()))
            }
        };

        let mut workspace = Self::default();

        let var_count = r.u32()? as usize;
        for _ in 0..var_count {
            let id = get_str(r.u32()?)?;
            let name = get_str(r.u32()?)?;
            let kind = get_str(r.u32()?)?;
            let flags = r.u8()?;
            workspace.variables.insert(
                id,
                Variable {
                    name,
                    kind,
                    local: (flags & 1) != 0,
                    cloud: (flags & 2) != 0,
                },
            );
        }

        let comment_count = r.u32()? as usize;
        for _ in 0..comment_count {
            let id = get_str(r.u32()?)?;
            let block = get_opt_str(r.u32()?)?;
            let text = get_str(r.u32()?)?;
            let x = r.f32()?;
            let y = r.f32()?;
            let w = r.f32()?;
            let h = r.f32()?;
            let minimized = r.u8()? != 0;
            workspace.comments.insert(
                id,
                Comment {
                    block,
                    text,
                    at: pos2(x, y),
                    size: egui::vec2(w, h),
                    minimized,
                },
            );
        }

        let root_count = r.u32()? as usize;
        workspace
            .roots
            .reserve(root_count.min(r.remaining() / 4).min(MAX_PREALLOC));
        for _ in 0..root_count {
            workspace.roots.push(get_str(r.u32()?)?);
        }

        let block_count = r.u32()? as usize;
        for _ in 0..block_count {
            let id = get_str(r.u32()?)?;
            let opcode = get_str(r.u32()?)?;
            let x = r.f32()?;
            let y = r.f32()?;
            let flags = r.u8()?;
            let shadow = (flags & 1) != 0;
            let has_next = (flags & 2) != 0;
            let has_mutation = (flags & 4) != 0;
            let next = if has_next { Some(get_str(r.u32()?)?) } else { None };

            let field_count = r.u16()? as usize;
            let mut fields = BTreeMap::new();
            for _ in 0..field_count {
                let name = get_str(r.u32()?)?;
                let text = get_str(r.u32()?)?;
                let fid = get_opt_str(r.u32()?)?;
                let variable_type = get_opt_str(r.u32()?)?;
                fields.insert(
                    name,
                    Field {
                        text,
                        id: fid,
                        variable_type,
                    },
                );
            }

            let input_count = r.u16()? as usize;
            let mut inputs = BTreeMap::new();
            for _ in 0..input_count {
                let name = get_str(r.u32()?)?;
                let active = get_opt_str(r.u32()?)?;
                let shadow_id = get_opt_str(r.u32()?)?;
                let statement = r.u8()? != 0;
                inputs.insert(
                    name,
                    Input {
                        statement,
                        active,
                        shadow: shadow_id,
                    },
                );
            }

            let mutation = if has_mutation {
                Some(read_xml(&mut r, &strings, 0)?)
            } else {
                None
            };

            workspace.blocks.insert(
                id,
                Block {
                    opcode,
                    at: pos2(x, y),
                    shadow,
                    fields,
                    inputs,
                    next,
                    mutation,
                    attrs: BTreeMap::new(),
                },
            );
        }

        let mut seen_roots = BTreeSet::new();
        workspace
            .roots
            .retain(|id| workspace.blocks.contains_key(id) && seen_roots.insert(id.clone()));
        Some(workspace)
    }

    pub fn add_root(&mut self, node: Node<'_, '_>) {
        let mut seen = BTreeSet::new();
        let ids: HashMap<_, _> = node
            .descendants()
            .filter(|n| n.has_tag_name("block") || n.has_tag_name("shadow"))
            .enumerate()
            .map(|(i, node)| {
                let mut id = node
                    .attribute("id")
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("@{}-{i}", self.roots.len()));
                while self.blocks.contains_key(&id) || !seen.insert(id.clone()) {
                    id.push('@');
                }
                (node.id(), id)
            })
            .collect();
        for node in node
            .descendants()
            .filter(|node| ids.contains_key(&node.id()))
        {
            let id = ids[&node.id()].clone();
            let mut block = Block {
                opcode: node.attribute("type").unwrap_or_default().to_owned(),
                at: pos2(number(node, "x", 0.0), number(node, "y", 0.0)),
                shadow: node.has_tag_name("shadow"),
                attrs: attributes(node),
                ..Block::default()
            };
            for key in ["x", "y", "id", "type"] {
                block.attrs.remove(key);
            }
            for c in node.children().filter(Node::is_element) {
                match c.tag_name().name() {
                    "field" => {
                        if let Some(name) = c.attribute("name") {
                            block.fields.insert(
                                name.to_owned(),
                                Field {
                                    text: c.text().unwrap_or_default().to_owned(),
                                    id: c.attribute("id").map(str::to_owned),
                                    variable_type: c.attribute("variabletype").map(str::to_owned),
                                },
                            );
                        }
                    }
                    "mutation" => block.mutation = Some(Xml::parse(c)),
                    "value" | "statement" => {
                        if let Some(name) = c.attribute("name") {
                            let child = |tag| {
                                c.children()
                                    .find(|n| n.has_tag_name(tag))
                                    .and_then(|n| ids.get(&n.id()))
                                    .cloned()
                            };
                            block.inputs.insert(
                                name.to_owned(),
                                Input {
                                    statement: c.has_tag_name("statement"),
                                    active: child("block"),
                                    shadow: child("shadow"),
                                },
                            );
                        }
                    }
                    "next" => block.next = c.children().find_map(|n| ids.get(&n.id())).cloned(),
                    "comment" => {
                        let comment_id = c
                            .attribute("id")
                            .map(str::to_owned)
                            .unwrap_or_else(|| format!("comment-{id}"));
                        self.comments
                            .insert(comment_id, parse_comment(c, Some(id.clone())));
                    }
                    _ => {}
                }
            }
            self.blocks.insert(id, block);
        }
        if let Some(root) = ids.get(&node.id()) {
            self.roots.push(root.clone());
        }
    }

    pub fn parents(&self) -> BTreeMap<&str, Socket> {
        let mut parents = BTreeMap::new();
        for (id, block) in &self.blocks {
            if let Some(next) = &block.next {
                parents.insert(next.as_str(), Socket::Next(id.clone()));
            }
            for (name, input) in &block.inputs {
                for child in input.active.iter().chain(input.shadow.iter()) {
                    parents.insert(child.as_str(), Socket::Input(id.clone(), name.clone()));
                }
            }
        }
        parents
    }

    pub fn descendants<'a>(&'a self, root: &'a str) -> BTreeSet<&'a str> {
        let mut ids = BTreeSet::new();
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            if let Some(block) = self.blocks.get(id).filter(|_| ids.insert(id)) {
                pending.extend(block.children().map(String::as_str));
            }
        }
        ids
    }

    pub fn stack_tail<'a>(&'a self, root: &'a str) -> &'a str {
        let mut id = root;
        let mut visited = BTreeSet::new();
        visited.insert(id);
        while let Some(next) = self.blocks.get(id).and_then(|b| b.next.as_deref()) {
            if !visited.insert(next) {
                break;
            }
            id = next;
        }
        id
    }

    /// Zero-allocation single-block parent lookup (avoids building a full workspace parent map).
    pub fn parent_of(&self, target: &str) -> Option<Socket> {
        for (parent, block) in &self.blocks {
            if block.next.as_deref() == Some(target) {
                return Some(Socket::Next(parent.clone()));
            }
            for (name, input) in &block.inputs {
                if input.active.as_deref() == Some(target)
                    || input.shadow.as_deref() == Some(target)
                {
                    return Some(Socket::Input(parent.clone(), name.clone()));
                }
            }
        }
        None
    }

    /// Extract a minimal workspace containing only the single script rooted at `root`
    /// plus variable metadata (used for O(1) drag snap previews).
    pub fn single_script(&self, root: &str) -> Self {
        let ids = self.descendants(root);
        let mut ws = Self {
            variables: self.variables.clone(),
            ..Self::default()
        };
        if self.blocks.contains_key(root) {
            ws.roots.push(root.to_owned());
        }
        for id in ids {
            if let Some(block) = self.blocks.get(id) {
                ws.blocks.insert(id.to_owned(), block.clone());
            }
        }
        ws
    }

    pub fn duplicate_source(&self, root: &str) -> Self {
        let mut source = self.single_script(root);
        // The context-menu duplicate clones block XML, which omits empty comment text.
        // scratch-blocks core/scratch_blocks_utils.js:184–197, core/xml.js:194–196,276–281,
        // core/block_svg.js:916–922 (trailing whitespace is trimmed).
        source.comments.extend(
            self.comments
                .iter()
                .filter(|(_, comment)| {
                    comment
                        .block
                        .as_ref()
                        .is_some_and(|id| source.blocks.contains_key(id))
                        && !comment.text.trim_end().is_empty()
                })
                .map(|(id, comment)| (id.clone(), comment.clone())),
        );
        source
    }

    pub fn delete_count(&self, id: &str, heal: bool) -> usize {
        let Some(root) = self.blocks.get(id) else {
            return 0;
        };
        let mut deleted = self.descendants(id);
        if heal && let Some(next) = root.next.as_deref() {
            let kept = self.descendants(next);
            deleted.retain(|block_id| !kept.contains(block_id));
        }
        deleted
            .into_iter()
            .filter(|block_id| self.blocks.get(*block_id).is_some_and(|b| !b.shadow))
            .count()
    }

    pub fn detach(&mut self, id: &str, at: Pos2) {
        let parent = self.parent_of(id);
        if let Some(socket) = parent
            && let Some(old_parent) = self.blocks.get_mut(socket.parent())
        {
            match socket {
                Socket::Next(_) => old_parent.next = None,
                Socket::Input(_, name) => {
                    if let Some(input) = old_parent.inputs.get_mut(&name) {
                        input.active = None;
                    }
                }
            }
        }
        if let Some(block) = self.blocks.get_mut(id) {
            block.at = at;
            if !self.roots.iter().any(|root| root == id) {
                self.roots.push(id.to_owned());
            }
        }
    }

    pub fn connect(&mut self, id: &str, socket: &Socket, statement: bool, at: Pos2) -> Option<Id> {
        if id == socket.parent()
            || !self.blocks.contains_key(socket.parent())
            || !self.blocks.contains_key(id)
            || self.descendants(id).contains(socket.parent().as_str())
        {
            return None;
        }

        self.detach(id, at);
        let parent = self.blocks.get_mut(socket.parent())?;
        let replaced = match socket {
            Socket::Next(_) => parent.next.replace(id.to_owned()),
            Socket::Input(_, name) => {
                let input = parent.inputs.entry(name.clone()).or_default();
                input.statement = statement;
                input.active.replace(id.to_owned())
            }
        };
        self.roots.retain(|root| root != id);
        if let Some(block) = self.blocks.get_mut(id) {
            block.at = Pos2::ZERO;
        }
        if let Some(replaced) = &replaced {
            if !self.roots.iter().any(|root| root == replaced) {
                self.roots.push(replaced.clone());
            }
            if let Some(block) = self.blocks.get_mut(replaced) {
                block.at = at + egui::vec2(48.0, 48.0);
            }
        }
        replaced
    }

    pub fn remove_tree(&mut self, id: &str) {
        let ids: BTreeSet<_> = self
            .descendants(id)
            .into_iter()
            .map(str::to_owned)
            .collect();
        if ids.is_empty() {
            return;
        }
        self.detach(id, Pos2::ZERO);
        self.roots.retain(|root| root != id);
        self.blocks.retain(|id, _| !ids.contains(id));
        self.comments
            .retain(|_, c| c.block.as_ref().is_none_or(|id| !ids.contains(id)));
    }

    pub fn import(
        &mut self,
        source: &Self,
        root: &str,
        at: Pos2,
        include_next: bool,
        mut key: impl FnMut() -> Id,
    ) -> Option<Id> {
        let first = source.blocks.get(root)?;
        let mut ids = source.descendants(root);
        if !include_next && let Some(next) = &first.next {
            for id in source.descendants(next) {
                ids.remove(id);
            }
        }
        let mapping: BTreeMap<_, _> = ids.into_iter().map(|id| (id, key())).collect();
        for (&id, new_id) in &mapping {
            let Some(orig) = source.blocks.get(id) else {
                continue;
            };
            let mut block = orig.clone();
            block.next = block
                .next
                .as_deref()
                .and_then(|id| mapping.get(id))
                .cloned();
            for input in block.inputs.values_mut() {
                input.active = input
                    .active
                    .as_deref()
                    .and_then(|id| mapping.get(id))
                    .cloned();
                input.shadow = input
                    .shadow
                    .as_deref()
                    .and_then(|id| mapping.get(id))
                    .cloned();
            }
            self.blocks.insert(new_id.clone(), block);
        }
        for comment in source.comments.values() {
            if let Some(id) = comment.block.as_deref().and_then(|id| mapping.get(id)) {
                let mut comment = comment.clone();
                comment.block = Some(id.clone());
                comment.at += at - first.at;
                self.comments.insert(key(), comment);
            }
        }
        let root = mapping.get(root)?.clone();
        let block = self.blocks.get_mut(&root)?;
        block.at = at;
        block.shadow = false;
        self.roots.push(root.clone());
        Some(root)
    }

    pub fn block_xml(&self, root: &str, include: impl Fn(&str) -> bool) -> (String, Vec<String>) {
        enum Item<'a> {
            Block(&'a str, bool),
            Open(&'a str, Option<&'a str>),
            Close(&'a str),
        }
        let mut out = String::new();
        let mut ids = Vec::new();
        let mut visited: BTreeSet<&str> = BTreeSet::new();
        let mut stack = vec![Item::Block(root, true)];
        while let Some(item) = stack.pop() {
            match item {
                Item::Open(tag, name) => {
                    let _ = write!(out, "<{tag}");
                    if let Some(name) = name {
                        attr(&mut out, "name", name);
                    }
                    out.push('>');
                }
                Item::Close(tag) => {
                    let _ = write!(out, "</{tag}>");
                }
                Item::Block(id, top) => {
                    if !visited.insert(id) {
                        continue;
                    }
                    let Some(block) = self.blocks.get(id).filter(|_| include(id)) else {
                        continue;
                    };
                    let tag = if block.shadow { "shadow" } else { "block" };
                    ids.push(id.to_owned());
                    let _ = write!(out, "<{tag}");
                    attr(&mut out, "id", id);
                    attr(&mut out, "type", &block.opcode);
                    if top {
                        attr(&mut out, "x", &rounded(block.at.x).to_string());
                        attr(&mut out, "y", &rounded(block.at.y).to_string());
                    }
                    for (key, value) in &block.attrs {
                        attr(&mut out, key, value);
                    }
                    out.push('>');
                    if let Some(mutation) = &block.mutation {
                        mutation.write(&mut out);
                    }
                    for (name, field) in &block.fields {
                        out.push_str("<field");
                        attr(&mut out, "name", name);
                        if let Some(id) = &field.id {
                            attr(&mut out, "id", id);
                        }
                        if let Some(kind) = &field.variable_type {
                            attr(&mut out, "variabletype", kind);
                        }
                        out.push('>');
                        escape(&mut out, &field.text);
                        out.push_str("</field>");
                    }
                    stack.push(Item::Close(tag));
                    if let Some(next) = block.next.as_deref().filter(|id| include(id)) {
                        stack.extend([
                            Item::Close("next"),
                            Item::Block(next, false),
                            Item::Open("next", None),
                        ]);
                    }
                    for (name, input) in block.inputs.iter().rev() {
                        let active = input.active.as_deref().filter(|id| include(id));
                        let shadow = input.shadow.as_deref().filter(|id| include(id));
                        if active.is_none() && shadow.is_none() {
                            continue;
                        }
                        let tag = if input.statement {
                            "statement"
                        } else {
                            "value"
                        };
                        stack.push(Item::Close(tag));
                        if let Some(id) = active {
                            stack.push(Item::Block(id, false));
                        }
                        if let Some(id) = shadow {
                            stack.push(Item::Block(id, false));
                        }
                        stack.push(Item::Open(tag, Some(name)));
                    }
                }
            }
        }
        (out, ids)
    }
}

#[inline]
pub(crate) fn is_valid_xml_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x09 | 0x0A | 0x0D | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF
    )
}

pub(crate) fn escape(out: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ if is_valid_xml_char(ch) => out.push(ch),
            _ => {}
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProcPart {
    Label(String),
    Arg(char),
}

/// Parse a Scratch procedure `proccode` while honoring escaped `\%s`, `\%b`, `\%n`.
pub(crate) fn parse_proccode(proccode: &str) -> Vec<ProcPart> {
    let mut parts = Vec::new();
    let mut label = String::new();
    let bytes = proccode.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 2 < bytes.len() && bytes[i + 1] == b'%' {
            let next = bytes[i + 2];
            if matches!(next, b's' | b'b' | b'n') {
                label.push('%');
                label.push(next as char);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'%' && i + 1 < bytes.len() && matches!(bytes[i + 1], b's' | b'b' | b'n') {
            if !label.trim().is_empty() {
                parts.push(ProcPart::Label(label.trim().to_owned()));
            }
            label.clear();
            parts.push(ProcPart::Arg(bytes[i + 1] as char));
            i += 2;
            continue;
        }
        let ch = proccode[i..].chars().next().unwrap();
        label.push(ch);
        i += ch.len_utf8();
    }
    if !label.trim().is_empty() {
        parts.push(ProcPart::Label(label.trim().to_owned()));
    }
    parts
}

/// Escape literal `%s` / `%b` / `%n` inside a procedure label segment.
pub(crate) fn escape_proccode_label(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let bytes = label.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 1 < bytes.len() && matches!(bytes[i + 1], b's' | b'b' | b'n') {
            out.push('\\');
            out.push('%');
            out.push(bytes[i + 1] as char);
            i += 2;
        } else {
            let ch = label[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn attr(out: &mut String, key: &str, value: &str) {
    let _ = write!(out, " {key}=\"");
    escape(out, value);
    out.push('"');
}

fn rounded(value: f32) -> i64 {
    (value + 0.5).floor() as i64
}

fn coordinates(at: Pos2) -> String {
    format!("{},{}", rounded(at.x), rounded(at.y))
}

pub(crate) fn changes(before: &Workspace, after: &Workspace) -> Vec<Value> {
    let mut events = Vec::new();
    let old_parents = before.parents();
    let new_parents = after.parents();
    for (id, var) in &after.variables {
        if let Some(old) = before.variables.get(id) {
            if old.name != var.name {
                events.push(
                    json!({"type":"var_rename","varId":id,"oldName":old.name,"newName":var.name}),
                );
            }
        } else {
            events.push(json!({"type":"var_create","varId":id,"varType":var.kind,"varName":var.name,"isLocal":var.local,"isCloud":var.cloud}));
        }
    }
    for (id, block) in &before.blocks {
        let parent = old_parents.get(id.as_str());
        let Some(new) = after.blocks.get(id) else {
            if let Some(parent) = parent.filter(|p| after.blocks.contains_key(p.parent())) {
                let mut event = json!({"type":"move","blockId":id});
                parent.event(&mut event, "oldParentId", "oldInputName");
                events.push(event);
            }
            continue;
        };
        if let Some(parent) = parent.filter(|p| Some(*p) != new_parents.get(id.as_str())) {
            let mut event = json!({"type":"move","blockId":id,"newCoordinate":coordinates(new.at)});
            parent.event(&mut event, "oldParentId", "oldInputName");
            events.push(event);
        } else if parent.is_none() && !new_parents.contains_key(id.as_str()) && new.at != block.at {
            events.push(json!({"type":"move","blockId":id,"newCoordinate":coordinates(new.at)}));
        }
    }
    for (id, comment) in &before.comments {
        if !after.comments.contains_key(id) {
            events.push(json!({"type":"comment_delete","commentId":id,"blockId":comment.block,"text":comment.text,
                "xy":{"x":comment.at.x,"y":comment.at.y},"width":comment.size.x,"height":comment.size.y,"minimized":comment.minimized}));
        }
    }
    for id in before
        .blocks
        .keys()
        .filter(|id| !after.blocks.contains_key(*id))
    {
        if old_parents
            .get(id.as_str())
            .is_none_or(|p| after.blocks.contains_key(p.parent()))
        {
            let (_, ids) = before.block_xml(id, |id| !after.blocks.contains_key(id));
            events.push(json!({"type":"delete","blockId":id,"ids":ids}));
        }
    }
    for id in after
        .blocks
        .keys()
        .filter(|id| !before.blocks.contains_key(*id))
    {
        if new_parents
            .get(id.as_str())
            .is_none_or(|p| before.blocks.contains_key(p.parent()))
        {
            let (xml, ids) = after.block_xml(id, |id| !before.blocks.contains_key(id));
            events.push(json!({"type":"create","blockId":id,"ids":ids,"xml":xml}));
        }
    }
    for (id, parent) in &new_parents {
        if old_parents.get(id) == Some(parent) {
            continue;
        }
        if before.blocks.contains_key(*id) || before.blocks.contains_key(parent.parent()) {
            let mut event = json!({"type":"move","blockId":id});
            parent.event(&mut event, "newParentId", "newInputName");
            events.push(event);
        }
    }
    // Scratch VM clears the old port's active block on detach. Re-attach the
    // preserved shadow when the input becomes empty so it still runs its default.
    for (parent_id, block) in &after.blocks {
        let Some(old) = before.blocks.get(parent_id) else {
            continue;
        };
        for (name, input) in &block.inputs {
            let Some(shadow) = &input.shadow else {
                continue;
            };
            if input.active.is_none()
                && old
                    .inputs
                    .get(name)
                    .is_some_and(|old| old.active.is_some() && old.shadow.as_ref() == Some(shadow))
            {
                events.push(json!({"type":"move","blockId":shadow,"newParentId":parent_id,"newInputName":name}));
            }
        }
    }
    for (id, new) in &after.blocks {
        let Some(old) = before.blocks.get(id) else {
            continue;
        };
        if old.mutation != new.mutation {
            events.push(json!({"type":"change","blockId":id,"element":"mutation",
                "oldValue":old.mutation.as_ref().map(Xml::to_xml),"newValue":new.mutation.as_ref().map(Xml::to_xml)}));
        }
        for (name, field) in &new.fields {
            let old_value = old
                .fields
                .get(name)
                .map(|f| f.id.as_ref().unwrap_or(&f.text));
            if old_value != Some(field.id.as_ref().unwrap_or(&field.text)) {
                events.push(
                    json!({"type":"change","blockId":id,"element":"field","name":name,
                    "oldValue":old_value,
                    "newValue":field.id.as_ref().unwrap_or(&field.text)}),
                );
            }
        }
    }
    for (id, comment) in &after.comments {
        if let Some(old) = before.comments.get(id) {
            if comment.at != old.at {
                events.push(json!({"type":"comment_move","commentId":id,"blockId":comment.block,
                    "oldCoordinate_":{"x":old.at.x,"y":old.at.y},"newCoordinate_":{"x":comment.at.x,"y":comment.at.y}}));
            }
            if (comment.size, comment.minimized, &comment.text)
                != (old.size, old.minimized, &old.text)
            {
                events.push(json!({"type":"comment_change","commentId":id,"blockId":comment.block,
                    "newContents_":{"width":comment.size.x,"height":comment.size.y,"minimized":comment.minimized,"text":comment.text}}));
            }
        } else {
            events.push(json!({"type":"comment_create","commentId":id,"blockId":comment.block,"text":comment.text,
                "xy":{"x":comment.at.x,"y":comment.at.y},"width":comment.size.x,"height":comment.size.y,"minimized":comment.minimized}));
        }
    }
    for (id, var) in &before.variables {
        if !after.variables.contains_key(id) {
            events.push(json!({"type":"var_delete","varId":id,"varType":var.kind,"varName":var.name,"isLocal":var.local,"isCloud":var.cloud}));
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_omits_blank_comments_and_keeps_written_comments_on_their_blocks() {
        let original = Workspace::parse(
            r#"<xml>
            <block type="event_whenflagclicked" id="hat"><comment id="blank"></comment>
                <next><block type="motion_movesteps" id="move"><comment id="written">Walk</comment>
                    <next><block type="motion_turnright" id="turn"><comment id="space">   </comment></block></next>
                </block></next>
            </block>
            <comment id="loose">Independent note</comment>
            </xml>"#,
        )
        .unwrap();
        let source = original.duplicate_source("hat");
        let mut destination = original.clone();
        let mut keys = ["hat-copy", "move-copy", "turn-copy", "note-copy"].into_iter();
        let root = destination
            .import(&source, "hat", Pos2::ZERO, true, || {
                keys.next().unwrap().to_owned()
            })
            .unwrap();

        assert_eq!(destination.blocks[&root].next.as_deref(), Some("move-copy"));
        assert_eq!(
            destination.blocks["move-copy"].next.as_deref(),
            Some("turn-copy")
        );
        assert_eq!(
            destination.comments["note-copy"].block.as_deref(),
            Some("move-copy")
        );
        assert_eq!(destination.comments["note-copy"].text, "Walk");
        let mut expected = original.comments;
        expected.insert("note-copy".into(), destination.comments["note-copy"].clone());
        assert_eq!(destination.comments, expected);
    }

    #[test]
    fn carries_project_xml_fields_shadows_mutations_and_comments() {
        let workspace = Workspace::parse(r#"<xml xmlns="http://www.w3.org/1999/xhtml">
            <variables><variable type="list" id="v" islocal="true">a &amp; b</variable></variables>
            <comment id="c" x="12" y="8" w="200" h="100">hello &lt;world&gt;</comment>
            <block type="motion_movesteps" id="id with &quot;quotes&quot;" x="40" y="-20">
                <mutation test="&amp;&quot;">&lt;x&gt;</mutation>
                <value name="STEPS">
                    <shadow type="math_number" id="s"><field name="NUM">10</field></shadow>
                    <block type="data_listcontents" id="r"><field name="LIST" id="v" variabletype="list">a &amp; b</field></block>
                </value>
            </block>
        </xml>"#).unwrap();
        assert!(workspace.variables["v"].local);
        assert_eq!(workspace.comments["c"].text, "hello <world>");
        let id = &workspace.roots[0];
        assert_eq!(workspace.blocks[id].at, pos2(40.0, -20.0));
        let (xml, ids) = workspace.block_xml(id, |_| true);
        assert_eq!(ids, [id.as_str(), "s", "r"]);
        let round_trip = Workspace::parse(&format!("<xml>{xml}</xml>")).unwrap();
        assert_eq!(workspace.blocks, round_trip.blocks);
    }

    #[test]
    fn removing_an_attached_reporter_disconnects_it_and_reveals_its_shadow_in_the_vm() {
        let before = Workspace::parse(
            r#"<xml>
            <block type="motion_movesteps" id="parent"><value name="STEPS">
                <shadow type="math_number" id="shadow"/><block type="operator_add" id="reporter"/>
            </value></block></xml>"#,
        )
        .unwrap();
        let mut after = before.clone();
        after.remove_tree("reporter");
        let events = changes(&before, &after);
        assert_eq!(
            events[0],
            json!({"type":"move","blockId":"reporter","oldParentId":"parent","oldInputName":"STEPS"})
        );
        assert_eq!(events[1]["type"], "delete");
        assert_eq!(
            events[2],
            json!({"type":"move","blockId":"shadow","newParentId":"parent","newInputName":"STEPS"})
        );
    }
}
