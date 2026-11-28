use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use egui::{Color32, Context, Rect, pos2, vec2};
use roxmltree::{Document, Node};
use rw_bridge::Runtime;
use rw_core::{AppState, Target};

use crate::{
    definitions::{Arg, Definitions, Palette, block_msg_or, definition, message, parse_color},
    geometry::HAT_HEIGHT,
    layout::{Layout, is_menu, text_width},
    model::{Field, Id, ProcPart, Variable, Workspace, escape, is_valid_xml_char, parse_proccode},
};

pub(crate) const CATEGORY_WIDTH: f32 = 60.0;
pub(crate) const FLYOUT_WIDTH: f32 = 250.0;
pub(crate) const START_SCALE: f32 = 0.675;
pub(crate) const MARGIN: f32 = 12.0;

#[derive(Clone)]
pub(crate) enum FlyoutAction {
    Variable(String),
    Procedure,
    Extension { key: String, data: String },
    OpenUrl(String),
}

enum Entry {
    Block(Id, Option<f32>),
    Label(String),
    Button(String, FlyoutAction),
    Gap(f32),
}

pub(crate) struct Category {
    pub id: String,
    pub name: String,
    pub color: [Color32; 2],
    pub icon_uri: Option<String>,
    pub y: f32,
    entries: Vec<Entry>,
}

pub(crate) struct Label {
    pub text: String,
    pub rect: Rect,
    pub action: Option<FlyoutAction>,
}

pub(crate) struct Checkbox {
    pub id: Id,
    pub displayed_id: Id,
    pub source: Id,
    pub rect: Rect,
}

#[derive(Default)]
pub(crate) struct Flyout {
    pub workspace: Workspace,
    pub layout: Layout,
    pub categories: Vec<Category>,
    pub labels: Vec<Label>,
    pub checkboxes: Vec<Checkbox>,
    pub scroll_height: f32,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Defaults {
    target: String,
    stage: bool,
    initial: bool,
    procedure_returns: bool,
    costume: String,
    backdrop: String,
    sound: String,
}

impl Defaults {
    pub fn new(state: &AppState) -> Self {
        let target = state.editing();
        let last_costume = |target: Option<&Target>| {
            target
                .and_then(|t| t.costumes.last())
                .map(|c| c.name.clone())
                .unwrap_or_default()
        };
        Self {
            target: target.map(|t| t.id.clone()).unwrap_or_default(),
            stage: target.is_some_and(|t| t.is_stage),
            initial: target.is_none(),
            procedure_returns: state.procedure_returns_enabled,
            costume: last_costume(target),
            backdrop: last_costume(state.targets.iter().find(|t| t.is_stage)),
            sound: target
                .and_then(|t| t.sounds.last())
                .map(|s| s.name.clone())
                .unwrap_or_default(),
        }
    }

    fn xml(&self) -> String {
        let template = if self.initial && cfg!(target_arch = "wasm32") {
            include_str!("../data/toolbox-initial.xml")
        } else if self.stage {
            include_str!("../data/toolbox-stage.xml")
        } else {
            include_str!("../data/toolbox-sprite.xml")
        };
        let mut xml = template.to_owned();
        for (token, value) in [
            ("@TARGET@", &self.target),
            ("@COSTUME@", &self.costume),
            ("@BACKDROP@", &self.backdrop),
            ("@SOUND@", &self.sound),
        ] {
            let mut escaped = String::new();
            escape(&mut escaped, value);
            xml = xml.replace(token, &escaped);
        }
        xml
    }
}

impl Flyout {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        ctx: &Context,
        defaults: &Defaults,
        extensions_xml: &str,
        project: &Workspace,
        definitions: &Definitions,
        palette: Palette,
        state: &AppState,
        field_overrides: &BTreeMap<(Id, String), Field>,
    ) -> Self {
        let mut result = Self::default();
        let xml = defaults.xml();
        let safe_ext: String = extensions_xml
            .chars()
            .filter(|&c| is_valid_xml_char(c))
            .collect();
        let extension_xml = format!("<xml>{safe_ext}</xml>");
        let Ok(builtins) = Document::parse(&xml) else {
            return result;
        };
        let extensions = Document::parse(&extension_xml).ok();
        let extended = extensions
            .as_ref()
            .map(|xml| {
                let inner = xml
                    .root_element()
                    .children()
                    .find(|node| node.has_tag_name("xml"));
                inner
                    .unwrap_or_else(|| xml.root_element())
                    .children()
                    .filter(|n| n.has_tag_name("category"))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut used = Vec::new();
        for node in builtins
            .root_element()
            .children()
            .filter(|n| n.has_tag_name("category"))
        {
            let id = node.attribute("id").unwrap_or_default();
            let extension_id = match id {
                "myBlocks" => "procedures",
                "events" => "event",
                "variables" => "data",
                other => other,
            };
            if let Some(ext) = extended
                .iter()
                .find(|n| n.attribute("id") == Some(extension_id))
            {
                result.add_category(*ext, palette, project, true, defaults.procedure_returns);
                used.push(extension_id);
            } else {
                result.add_category(node, palette, project, false, defaults.procedure_returns);
            }
        }
        if let Some(turbo) = extended.iter().find(|n| n.attribute("id") == Some("tw")) {
            result.add_category(*turbo, palette, project, true, defaults.procedure_returns);
            used.push("tw");
        }
        for ext in extended
            .iter()
            .filter(|node| !used.contains(&node.attribute("id").unwrap_or_default()))
        {
            result.add_category(*ext, palette, project, true, defaults.procedure_returns);
        }
        if let Some(target) = state.editing().filter(|t| !t.is_stage) {
            result.set_motion_xy(target.x.round() as i32, target.y.round() as i32);
        }
        initialize_fields(&mut result.workspace, project, definitions, state);
        for ((id, name), field) in field_overrides {
            if let Some(block) = result.workspace.blocks.get_mut(id) {
                block.fields.insert(name.clone(), field.clone());
            }
        }
        let choices =
            |block: &crate::model::Block, arg: &Arg| menu_options(project, state, block, arg);
        let mut layout = Layout::build(
            ctx,
            &result.workspace,
            definitions,
            palette,
            Some(rw_addons::theme::StackAppearance::Flyout),
            choices,
        );
        let rtl = rw_i18n::is_rtl();
        let flyout_world_w = (FLYOUT_WIDTH - 14.0) / START_SCALE;
        let mut sizes: BTreeMap<_, _> = layout
            .scripts
            .iter()
            .enumerate()
            .map(|(i, s)| (s.root.clone(), i))
            .collect();
        let mut y = MARGIN;
        for cat in &mut result.categories {
            cat.y = y;
            let label_x = if rtl { flyout_world_w - MARGIN } else { MARGIN };
            result.labels.push(Label {
                text: cat.name.clone(),
                rect: Rect::from_min_size(pos2(label_x, y), vec2(0.0, 40.0)),
                action: None,
            });
            y += 40.0 + MARGIN;
            for entry in std::mem::take(&mut cat.entries) {
                match entry {
                    Entry::Block(id, gap) => {
                        let Some(script_idx) = sizes.remove(&id) else {
                            continue;
                        };
                        let (y_pos, at) = {
                            let script = &layout.scripts[script_idx];
                            let first = &script.blocks[0].measure;
                            let y_pos = y + if first.outline.shape == crate::definitions::Shape::Hat {
                                HAT_HEIGHT
                            } else {
                                0.0
                            };
                            let monitor = monitor_id(&result.workspace, &id, definitions);
                            if let Some(monitor) = &monitor
                                && let Some(block) = result.workspace.blocks.get(&id)
                            {
                                let cb_x = if rtl {
                                    flyout_world_w - MARGIN - 12.5
                                } else {
                                    MARGIN + 12.5
                                };
                                result.checkboxes.push(Checkbox {
                                    id: monitor.clone(),
                                    displayed_id: monitored_value_id(monitor, block),
                                    source: id.clone(),
                                    rect: Rect::from_center_size(
                                        pos2(cb_x, y_pos + first.stack_height / 2.0),
                                        vec2(25.0, 25.0),
                                    ),
                                });
                            }
                            let x_pos = if rtl {
                                (flyout_world_w
                                    - MARGIN
                                    - if monitor.is_some() { 37.0 } else { 0.0 }
                                    - first.stack_width)
                                    .max(MARGIN)
                            } else {
                                MARGIN + if monitor.is_some() { 37.0 } else { 0.0 }
                            };
                            (y_pos, pos2(x_pos, y_pos))
                        };
                        if let Some(block) = result.workspace.blocks.get_mut(&id) {
                            block.at = at;
                        }
                        let delta = at - layout.scripts[script_idx].blocks[0].at;
                        layout.translate_script(script_idx, delta);
                        y = y_pos + first_height(&layout.scripts[script_idx]) + gap.unwrap_or(MARGIN);
                    }
                    Entry::Label(text) => {
                        let lx = if rtl { flyout_world_w - MARGIN } else { MARGIN };
                        result.labels.push(Label {
                            text,
                            rect: Rect::from_min_size(pos2(lx, y), vec2(0.0, 40.0)),
                            action: None,
                        });
                        y += 40.0 + MARGIN;
                    }
                    Entry::Button(text, action) => {
                        let width = text_width(ctx, &text, 16.0) + 80.0;
                        let bx = if rtl {
                            (flyout_world_w - MARGIN - width).max(MARGIN)
                        } else {
                            MARGIN
                        };
                        result.labels.push(Label {
                            text,
                            rect: Rect::from_min_size(pos2(bx, y), vec2(width, 40.0)),
                            action: Some(action),
                        });
                        y += 40.0 + MARGIN;
                    }
                    Entry::Gap(gap) => y += gap,
                }
            }
        }
        layout.rebuild_spatial_index();
        result.scroll_height = y;
        result.layout = layout;
        result
    }

    pub(crate) fn set_motion_xy(&mut self, x: i32, y: i32) -> bool {
        let xs = x.to_string();
        let ys = y.to_string();
        let mut changed = false;
        for (id, val) in [
            ("movex", &xs),
            ("movey", &ys),
            ("glidex", &xs),
            ("glidey", &ys),
            ("setx", &xs),
            ("sety", &ys),
        ] {
            if let Some(block) = self.workspace.blocks.get_mut(id)
                && let Some(field) = block.fields.get_mut("NUM")
                && field.text != *val
            {
                field.text.clone_from(val);
                changed = true;
            }
        }
        changed
    }

    fn add_category(
        &mut self,
        node: Node<'_, '_>,
        palette: Palette,
        project: &Workspace,
        extension: bool,
        procedure_returns: bool,
    ) {
        let id = node.attribute("id").unwrap_or_default().to_owned();
        let name = message(node.attribute("name").unwrap_or(&id)).into_owned();
        let icon_uri = node
            .attribute("iconURI")
            .or_else(|| node.attribute("iconuri"))
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let colors = palette.category(&id);
        let mut entries = Vec::new();
        if id == "tw" {
            for label in ["is compiled?", "is TurboWarp?"] {
                add_block(
                    &mut self.workspace,
                    &mut entries,
                    "argument_reporter_boolean",
                    "VALUE",
                    Field {
                        text: label.to_owned(),
                        ..Field::default()
                    },
                    &[],
                );
            }
        }
        match node.attribute("custom") {
            Some("VARIABLE") => add_variables(&mut self.workspace, &mut entries, project),
            Some("PROCEDURE") => {
                let returns_active = procedure_returns
                    || project.blocks.values().any(|block| {
                        block.opcode == "procedures_return"
                            || (block.opcode == "procedures_call"
                                && block
                                    .mutation
                                    .as_ref()
                                    .and_then(|m| m.attr("return"))
                                    .is_some())
                    });
                if returns_active {
                    entries.push(Entry::Button(
                        block_msg_or("PROCEDURES_DOCS", "How to use return").into_owned(),
                        FlyoutAction::OpenUrl("https://docs.turbowarp.org/return".into()),
                    ));
                    add_block(
                        &mut self.workspace,
                        &mut entries,
                        "procedures_return",
                        "",
                        Field::default(),
                        &[("VALUE", "text", "")],
                    );
                }
                add_procedures(&mut self.workspace, &mut entries, project);
            }
            _ => {
                for child in node.children().filter(Node::is_element) {
                    match child.tag_name().name() {
                        "block" | "shadow" => {
                            self.workspace.add_root(child);
                            if let Some(id) = self.workspace.roots.last().cloned() {
                                if !extension {
                                    localize_toolbox_text_fields(&mut self.workspace, &id);
                                }
                                let gap = child.attribute("gap").and_then(|s| s.parse().ok());
                                entries.push(Entry::Block(id, gap));
                            }
                        }
                        "label" => entries.push(Entry::Label(
                            message(child.attribute("text").unwrap_or_default()).into_owned(),
                        )),
                        "button" => {
                            let key = child
                                .attribute("callbackKey")
                                .or_else(|| child.attribute("callbackkey"))
                                .unwrap_or_default()
                                .to_owned();
                            let data = child
                                .attribute("callbackData")
                                .or_else(|| child.attribute("callbackdata"))
                                .unwrap_or_default()
                                .to_owned();
                            let action = match key.as_str() {
                                "MAKE_A_VARIABLE" => FlyoutAction::Variable(String::new()),
                                "MAKE_A_LIST" => FlyoutAction::Variable("list".into()),
                                "MAKE_A_PROCEDURE" => FlyoutAction::Procedure,
                                "OPEN_EXTENSION_DOCS" => FlyoutAction::OpenUrl(data),
                                "OPEN_RETURN_DOCS" => {
                                    FlyoutAction::OpenUrl("https://docs.turbowarp.org/return".into())
                                }
                                _ => FlyoutAction::Extension { key, data },
                            };
                            entries.push(Entry::Button(
                                message(child.attribute("text").unwrap_or_default()).into_owned(),
                                action,
                            ));
                        }
                        "sep" => {
                            let gap = child
                                .attribute("gap")
                                .and_then(|s| s.parse().ok())
                                .unwrap_or(36.0);
                            if let Some(Entry::Block(_, previous)) = entries.last_mut() {
                                *previous = Some(gap);
                            } else {
                                entries.push(Entry::Gap(gap));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        // A trailing category separator already provides room for this category's next heading.
        let color = if extension {
            [
                node.attribute("colour")
                    .and_then(parse_color)
                    .unwrap_or(colors[0]),
                node.attribute("secondaryColour")
                    .and_then(parse_color)
                    .unwrap_or(colors[2]),
            ]
        } else {
            [colors[0], colors[2]]
        };
        self.categories.push(Category {
            id,
            name,
            color,
            icon_uri,
            y: 0.0,
            entries,
        });
    }
}

fn localize_toolbox_text_fields(workspace: &mut Workspace, root: &str) {
    let mut stack = vec![root.to_owned()];
    let mut visited = BTreeSet::new();
    while let Some(id) = stack.pop() {
        if !visited.insert(id.clone()) {
            continue;
        }
        let Some(block) = workspace.blocks.get_mut(&id) else {
            continue;
        };
        if block.opcode == "text"
            && let Some(field) = block.fields.get_mut("TEXT")
            && field.text.contains("%{BKY_")
        {
            field.text = message(&field.text).into_owned();
        }
        for input in block.inputs.values() {
            if let Some(child) = &input.active {
                stack.push(child.clone());
            }
            if let Some(shadow) = &input.shadow {
                stack.push(shadow.clone());
            }
        }
        if let Some(next) = &block.next {
            stack.push(next.clone());
        }
    }
}

fn add_block_with_gap(
    workspace: &mut Workspace,
    entries: &mut Vec<Entry>,
    opcode: &str,
    name: &str,
    field: Field,
    inputs: &[(&str, &str, &str)],
    gap: Option<f32>,
) {
    use crate::model::{Block, Input};
    let id = format!("@dynamic-{}", workspace.roots.len());
    let mut block = Block {
        opcode: opcode.into(),
        ..Block::default()
    };
    if !name.is_empty() {
        block.fields.insert(name.into(), field);
    }
    for (i, &(name, opcode, value)) in inputs.iter().enumerate() {
        let child_id = format!("{id}-shadow-{i}");
        let mut child = Block {
            opcode: opcode.into(),
            shadow: true,
            ..Block::default()
        };
        child.fields.insert(
            if opcode == "text" { "TEXT" } else { "NUM" }.into(),
            Field {
                text: value.into(),
                ..Field::default()
            },
        );
        workspace.blocks.insert(child_id.clone(), child);
        block.inputs.insert(
            name.into(),
            Input {
                shadow: Some(child_id),
                ..Input::default()
            },
        );
    }
    workspace.blocks.insert(id.clone(), block);
    workspace.roots.push(id.clone());
    entries.push(Entry::Block(id, gap));
}

fn add_block(
    workspace: &mut Workspace,
    entries: &mut Vec<Entry>,
    opcode: &str,
    name: &str,
    field: Field,
    inputs: &[(&str, &str, &str)],
) {
    add_block_with_gap(workspace, entries, opcode, name, field, inputs, None);
}

pub(crate) fn compare_var_names(
    a_cloud: bool,
    a_name: &str,
    b_cloud: bool,
    b_name: &str,
) -> Ordering {
    let ac = a_cloud || a_name.starts_with('☁');
    let bc = b_cloud || b_name.starts_with('☁');
    bc.cmp(&ac)
        .then_with(|| compare_natural_ci(a_name, b_name))
        .then_with(|| a_name.cmp(b_name))
}

fn compare_natural_ci(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ac), Some(bc)) if ac.is_ascii_digit() && bc.is_ascii_digit() => {
                let mut an = String::new();
                while let Some(&c) = ai.peek() {
                    if c.is_ascii_digit() {
                        an.push(c);
                        ai.next();
                    } else {
                        break;
                    }
                }
                let mut bn = String::new();
                while let Some(&c) = bi.peek() {
                    if c.is_ascii_digit() {
                        bn.push(c);
                        bi.next();
                    } else {
                        break;
                    }
                }
                let at = an.trim_start_matches('0');
                let bt = bn.trim_start_matches('0');
                let ord = at.len().cmp(&bt.len()).then_with(|| at.cmp(bt));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(ac), Some(bc)) => {
                ai.next();
                bi.next();
                let ord = ac.to_lowercase().cmp(bc.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

fn add_variables(workspace: &mut Workspace, entries: &mut Vec<Entry>, project: &Workspace) {
    let default_item = block_msg_or("DEFAULT_LIST_ITEM", "thing").into_owned();
    for (kind, label, field_name, reporter) in [
        (
            "",
            message("%{BKY_NEW_VARIABLE}").into_owned(),
            "VARIABLE",
            "data_variable",
        ),
        (
            "list",
            message("%{BKY_NEW_LIST}").into_owned(),
            "LIST",
            "data_listcontents",
        ),
    ] {
        entries.push(Entry::Button(label, FlyoutAction::Variable(kind.into())));
        let mut vars: Vec<_> = project
            .variables
            .iter()
            .filter(|(_, v)| v.kind == kind)
            .collect();
        vars.sort_by(|(id_a, a), (id_b, b)| {
            compare_var_names(a.cloud, &a.name, b.cloud, &b.name).then_with(|| id_a.cmp(id_b))
        });
        let field = |id: &Id, var: &Variable| Field {
            text: var.name.clone(),
            id: Some(id.clone()),
            variable_type: Some(kind.into()),
        };
        for (idx, (id, var)) in vars.iter().enumerate() {
            let gap = if idx + 1 == vars.len() { 28.0 } else { 10.0 };
            add_block_with_gap(
                workspace,
                entries,
                reporter,
                field_name,
                field(id, var),
                &[],
                Some(gap),
            );
        }
        let Some((id, first)) = vars.first() else {
            continue;
        };
        let mut add = |opcode, inputs: &[(&str, &str, &str)], gap: f32| {
            add_block_with_gap(
                workspace,
                entries,
                opcode,
                field_name,
                field(id, first),
                inputs,
                Some(gap),
            );
        };
        if kind.is_empty() {
            add("data_setvariableto", &[("VALUE", "text", "0")], 10.0);
            add("data_changevariableby", &[("VALUE", "math_number", "1")], 10.0);
            add("data_showvariable", &[], 10.0);
            add("data_hidevariable", &[], 10.0);
        } else {
            let item = default_item.as_str();
            add("data_addtolist", &[("ITEM", "text", item)], 36.0);
            add("data_deleteoflist", &[("INDEX", "math_integer", "1")], 10.0);
            add("data_deletealloflist", &[], 10.0);
            add(
                "data_insertatlist",
                &[("INDEX", "math_integer", "1"), ("ITEM", "text", item)],
                10.0,
            );
            add(
                "data_replaceitemoflist",
                &[("INDEX", "math_integer", "1"), ("ITEM", "text", item)],
                36.0,
            );
            add("data_itemoflist", &[("INDEX", "math_integer", "1")], 10.0);
            add("data_itemnumoflist", &[("ITEM", "text", item)], 10.0);
            add("data_lengthoflist", &[], 10.0);
            add("data_listcontainsitem", &[("ITEM", "text", item)], 36.0);
            add("data_showlist", &[], 10.0);
            add("data_hidelist", &[], 10.0);
        }
    }
}

fn add_procedures(workspace: &mut Workspace, entries: &mut Vec<Entry>, project: &Workspace) {
    use crate::model::{Block, Input};
    entries.push(Entry::Button(
        message("%{BKY_NEW_PROCEDURE}").into_owned(),
        FlyoutAction::Procedure,
    ));
    let mut returning_codes: BTreeSet<&str> = BTreeSet::new();
    for (def_id, block) in &project.blocks {
        if block.opcode != "procedures_definition" {
            continue;
        }
        let has_return = project.descendants(def_id).into_iter().any(|desc_id| {
            project
                .blocks
                .get(desc_id)
                .is_some_and(|b| b.opcode == "procedures_return")
        });
        if has_return
            && let Some(proto_id) = block
                .inputs
                .get("custom_block")
                .and_then(crate::model::Input::visible)
            && let Some(code) = project
                .blocks
                .get(proto_id)
                .and_then(|p| p.mutation.as_ref())
                .and_then(|m| m.attr("proccode"))
        {
            returning_codes.insert(code);
        }
    }
    let mut prototypes: Vec<_> = project
        .blocks
        .values()
        .filter(|b| b.opcode == "procedures_prototype")
        .collect();
    prototypes.sort_by(|a, b| {
        a.mutation
            .as_ref()
            .and_then(|m| m.attr("proccode"))
            .cmp(&b.mutation.as_ref().and_then(|m| m.attr("proccode")))
    });
    for proto in prototypes {
        let id = format!("@procedure-{}", workspace.roots.len());
        let mut mutation = proto.mutation.clone();
        if let Some(m) = mutation.as_mut()
            && let Some(code) = m.attr("proccode")
            && returning_codes.contains(code)
            && !m.attrs.contains_key("return")
        {
            m.attrs.insert("return".into(), "1".into());
        }
        let mut block = Block {
            opcode: "procedures_call".into(),
            mutation,
            ..Block::default()
        };
        let defaults: Vec<String> = proto
            .mutation
            .as_ref()
            .and_then(|m| m.attr("argumentdefaults"))
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        let kinds = parse_proccode(
            proto
                .mutation
                .as_ref()
                .and_then(|m| m.attr("proccode"))
                .unwrap_or_default(),
        )
        .into_iter()
        .filter_map(|p| match p {
            ProcPart::Arg(c) => Some(c),
            ProcPart::Label(_) => None,
        });
        for (i, (arg, kind)) in proto.argument_ids().into_iter().zip(kinds).enumerate() {
            if kind != 'b' {
                let child_id = format!("{id}-shadow-{i}");
                let text = defaults.get(i).cloned().unwrap_or_default();
                let child = Block {
                    opcode: "text".into(),
                    shadow: true,
                    fields: BTreeMap::from([(
                        "TEXT".into(),
                        Field {
                            text,
                            ..Field::default()
                        },
                    )]),
                    ..Block::default()
                };
                workspace.blocks.insert(child_id.clone(), child);
                block.inputs.insert(
                    arg,
                    Input {
                        shadow: Some(child_id),
                        ..Input::default()
                    },
                );
            }
        }
        workspace.blocks.insert(id.clone(), block);
        workspace.roots.push(id.clone());
        entries.push(Entry::Block(id, None));
    }
}

pub(crate) fn initialize_fields(
    workspace: &mut Workspace,
    project: &Workspace,
    defs: &Definitions,
    state: &AppState,
) {
    for block in workspace.blocks.values_mut() {
        let Some(def) = definition(defs, &block.opcode) else {
            continue;
        };
        for arg in def.rows.iter().flat_map(|(_, args, _)| args) {
            if arg.name.is_empty()
                || !arg.kind.starts_with("field_")
                || block.fields.contains_key(&arg.name)
            {
                continue;
            }
            let first_choice = if is_menu(arg) {
                first_menu_option(project, state, block, arg)
            } else {
                None
            };
            let field = if let Some((label, value)) = first_choice {
                if arg.kind == "field_variable" {
                    Field {
                        text: label,
                        id: Some(value),
                        variable_type: Some(variable_kind(arg).into()),
                    }
                } else {
                    Field {
                        text: value,
                        ..Field::default()
                    }
                }
            } else {
                Field {
                    text: arg.default_value(),
                    ..Field::default()
                }
            };
            block.fields.insert(arg.name.clone(), field);
        }
    }
}

pub(crate) fn variable_kind(arg: &Arg) -> &str {
    if arg.name == "BROADCAST_OPTION" {
        "broadcast_msg"
    } else if arg.name == "LIST" {
        "list"
    } else {
        arg.variable_types
            .first()
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
    }
}

pub(crate) fn first_menu_option(
    project: &Workspace,
    state: &AppState,
    block: &crate::model::Block,
    arg: &Arg,
) -> Option<(String, String)> {
    if arg.kind != "field_variable" {
        if let Some(first) = arg.choices().into_iter().next()
            && arg.dynamic_menu != "soundsMenu"
            && arg.dynamic_menu != "cloneMenu"
            && arg.dynamic_menu != "properties"
        {
            return Some(first);
        }
        match arg.dynamic_menu.as_str() {
            "costumesMenu" => {
                if let Some(c) = state.editing().and_then(|t| t.costumes.first()) {
                    return Some((c.name.clone(), c.name.clone()));
                }
            }
            "soundsMenu" => {
                if let Some(s) = state.editing().and_then(|t| t.sounds.first()) {
                    return Some((s.name.clone(), s.name.clone()));
                }
            }
            "backdropNamesMenu" | "backdropsMenu" => {
                if let Some(c) = state
                    .targets
                    .iter()
                    .find(|t| t.is_stage)
                    .and_then(|t| t.costumes.first())
                {
                    return Some((c.name.clone(), c.name.clone()));
                }
            }
            _ => {}
        }
    }
    menu_options(project, state, block, arg).into_iter().next()
}

pub(crate) fn menu_options(
    project: &Workspace,
    state: &AppState,
    block: &crate::model::Block,
    arg: &Arg,
) -> Vec<(String, String)> {
    menu_options_with_runtime(project, state, block, arg, None)
}

pub(crate) fn menu_options_with_runtime(
    project: &Workspace,
    state: &AppState,
    block: &crate::model::Block,
    arg: &Arg,
    rt: Option<&dyn Runtime>,
) -> Vec<(String, String)> {
    if arg.kind == "field_variable" {
        let mut options: Vec<_> = project
            .variables
            .iter()
            .filter(|(_, v)| v.kind == variable_kind(arg))
            .map(|(id, var)| (var.cloud, var.name.clone(), id.clone()))
            .collect();
        options.sort_by(|(ca, na, ia), (cb, nb, ib)| {
            compare_var_names(*ca, na, *cb, nb).then_with(|| ia.cmp(ib))
        });
        return options.into_iter().map(|(_, name, id)| (name, id)).collect();
    }
    if arg.dynamic_menu.contains('\0')
        && let Some(rt) = rt
        && let Some(dynamic) = rt.extension_menu_options(&block.opcode, &arg.name)
    {
        return dynamic;
    }
    let mut choices = arg.choices();
    let pair = |s: &str| (s.to_owned(), s.to_owned());
    let stage = state.targets.iter().find(|t| t.is_stage);
    let sprites = state
        .targets
        .iter()
        .filter(|t| !t.is_stage && Some(&t.id) != state.editing_target.as_ref())
        .map(|t| pair(&t.name));
    match arg.dynamic_menu.as_str() {
        "spriteMenu" => choices.extend(sprites),
        "cloneMenu" => {
            if state.editing().is_some_and(|t| t.is_stage) {
                choices.clear();
            }
            choices.extend(sprites);
        }
        "soundsMenu" => {
            let record = std::mem::take(&mut choices);
            choices.extend(
                state
                    .editing()
                    .into_iter()
                    .flat_map(|t| &t.sounds)
                    .map(|s| pair(&s.name)),
            );
            choices.extend(record);
        }
        "costumesMenu" => choices.extend(
            state
                .editing()
                .into_iter()
                .flat_map(|t| &t.costumes)
                .map(|c| pair(&c.name)),
        ),
        "backdropNamesMenu" | "backdropsMenu" => {
            choices.extend(
                stage
                    .into_iter()
                    .flat_map(|t| &t.costumes)
                    .map(|c| pair(&c.name)),
            );
            if arg.dynamic_menu == "backdropsMenu" {
                choices.extend([
                    (
                        block_msg_or("LOOKS_NEXTBACKDROP", "next backdrop").into_owned(),
                        "next backdrop".to_owned(),
                    ),
                    (
                        block_msg_or("LOOKS_PREVIOUSBACKDROP", "previous backdrop").into_owned(),
                        "previous backdrop".to_owned(),
                    ),
                    (
                        block_msg_or("LOOKS_RANDOMBACKDROP", "random backdrop").into_owned(),
                        "random backdrop".to_owned(),
                    ),
                ]);
            }
        }
        "properties" => {
            let object = block
                .inputs
                .get("OBJECT")
                .and_then(|i| i.visible())
                .and_then(|id| project.blocks.get(id))
                .and_then(|b| b.fields.get("OBJECT"))
                .map(|f| f.text.as_str())
                .unwrap_or("_stage_");
            let (props, target): (&[(&str, &str)], Option<&Target>) = if object == "_stage_" {
                (
                    &[
                        ("SENSING_OF_BACKDROPNUMBER", "backdrop #"),
                        ("SENSING_OF_BACKDROPNAME", "backdrop name"),
                        ("SENSING_OF_VOLUME", "volume"),
                    ],
                    stage,
                )
            } else {
                (
                    &[
                        ("SENSING_OF_XPOSITION", "x position"),
                        ("SENSING_OF_YPOSITION", "y position"),
                        ("SENSING_OF_DIRECTION", "direction"),
                        ("SENSING_OF_COSTUMENUMBER", "costume #"),
                        ("SENSING_OF_COSTUMENAME", "costume name"),
                        ("SENSING_OF_SIZE", "size"),
                        ("SENSING_OF_VOLUME", "volume"),
                    ],
                    state.targets.iter().find(|t| t.name == object),
                )
            };
            choices = props
                .iter()
                .map(|&(msg_key, canonical)| {
                    (
                        block_msg_or(msg_key, canonical).into_owned(),
                        canonical.to_owned(),
                    )
                })
                .collect();
            if let Some(t) = target {
                if !t.variables.is_empty() {
                    let mut target_vars: Vec<_> = t
                        .variables
                        .iter()
                        .filter(|v| v.kind.is_empty())
                        .collect();
                    target_vars.sort_by(|a, b| {
                        compare_var_names(a.is_cloud, &a.name, b.is_cloud, &b.name)
                    });
                    choices.extend(target_vars.into_iter().map(|v| pair(&v.name)));
                } else if state.editing_target.as_deref() == Some(t.id.as_str()) {
                    choices.extend(
                        project
                            .variables
                            .values()
                            .filter(|v| v.kind.is_empty() && v.local != t.is_stage)
                            .map(|v| pair(&v.name)),
                    );
                }
            }
        }
        _ => {}
    }
    choices
}

pub(crate) fn canonical_flyout_id(workspace: &Workspace, id: &Id, definitions: &Definitions) -> Id {
    if let Some(mon) = monitor_id(workspace, id, definitions) {
        return mon;
    }
    if !id.starts_with('@') {
        return id.clone();
    }
    workspace
        .blocks
        .get(id)
        .map_or_else(|| id.clone(), |b| b.opcode.clone())
}

fn monitor_id(workspace: &Workspace, id: &Id, definitions: &Definitions) -> Option<Id> {
    let block = workspace.blocks.get(id)?;
    if !definition(definitions, &block.opcode)?.checkbox {
        return None;
    }
    match block.opcode.as_str() {
        "data_variable" => block.fields.get("VARIABLE")?.id.clone(),
        "data_listcontents" => block.fields.get("LIST")?.id.clone(),
        _ if !id.starts_with('@') => Some(id.clone()),
        _ => Some(block.opcode.clone()),
    }
}

fn monitored_value_id(base: &str, block: &crate::model::Block) -> String {
    let mut id = base.to_owned();
    if matches!(block.opcode.as_str(), "data_variable" | "data_listcontents") {
        return id;
    }
    for (name, field) in &block.fields {
        id.push('_');
        if name == "CURRENTMENU" {
            id.push_str(&field.text.to_lowercase());
        } else {
            id.push_str(&field.text);
        }
    }
    id
}

fn first_height(script: &crate::layout::Script) -> f32 {
    script.blocks[0].measure.stack_height
}
