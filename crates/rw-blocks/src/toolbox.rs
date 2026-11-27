use std::collections::BTreeMap;

use egui::{Color32, Context, Rect, pos2, vec2};
use roxmltree::{Document, Node};
use rw_core::{AppState, Target};

use crate::{
    definitions::{Arg, Definitions, Palette, definition, message, parse_color},
    geometry::HAT_HEIGHT,
    layout::{Layout, is_menu, text_width},
    model::{Field, Id, Variable, Workspace, escape},
};

pub(crate) const CATEGORY_WIDTH: f32 = 60.0;
pub(crate) const FLYOUT_WIDTH: f32 = 250.0;
pub(crate) const START_SCALE: f32 = 0.675;
pub(crate) const MARGIN: f32 = 12.0;

#[derive(Clone)]
pub(crate) enum FlyoutAction {
    Variable(String),
    Procedure,
    Extension(String),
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
        let current_costume = |target: Option<&Target>| {
            target
                .and_then(|t| t.costumes.get(t.current_costume))
                .map(|c| c.name.clone())
                .unwrap_or_default()
        };
        Self {
            target: target.map(|t| t.id.clone()).unwrap_or_default(),
            stage: target.is_some_and(|t| t.is_stage),
            initial: target.is_none(),
            procedure_returns: state.procedure_returns_enabled,
            costume: current_costume(target),
            backdrop: current_costume(state.targets.iter().find(|t| t.is_stage)),
            sound: target
                .and_then(|t| t.sounds.first())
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
        let extension_xml = format!("<xml>{extensions_xml}</xml>");
        let builtins = Document::parse(&xml).expect("generated toolbox XML is valid");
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
            let extension_id = if id == "myBlocks" { "procedures" } else { id };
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
        initialize_fields(&mut result.workspace, project, definitions, state);
        for ((id, name), field) in field_overrides {
            if let Some(block) = result.workspace.blocks.get_mut(id) {
                block.fields.insert(name.clone(), field.clone());
            }
        }
        let choices =
            |block: &crate::model::Block, arg: &Arg| menu_options(project, state, block, arg);
        let mut layout = Layout::build(ctx, &result.workspace, definitions, palette, Some(rw_addons::theme::StackAppearance::Flyout), choices);
        let mut sizes: BTreeMap<_, _> = layout
            .scripts
            .iter()
            .enumerate()
            .map(|(i, s)| (s.root.clone(), i))
            .collect();
        let mut y = MARGIN;
        for cat in &mut result.categories {
            cat.y = y;
            result.labels.push(Label {
                text: cat.name.clone(),
                rect: Rect::from_min_size(pos2(MARGIN, y), vec2(0.0, 40.0)),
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
                            let monitor = monitor_id(&result.workspace, &id, defaults, definitions);
                            if let Some(monitor) = &monitor {
                                result.checkboxes.push(Checkbox {
                                    id: monitor.clone(),
                                    displayed_id: monitored_value_id(
                                        monitor,
                                        &result.workspace.blocks[&id],
                                    ),
                                    source: id.clone(),
                                    rect: Rect::from_center_size(
                                        pos2(MARGIN + 12.5, y_pos + first.stack_height / 2.0),
                                        vec2(25.0, 25.0),
                                    ),
                                });
                            }
                            (
                                y_pos,
                                pos2(MARGIN + if monitor.is_some() { 37.0 } else { 0.0 }, y_pos),
                            )
                        };
                        result
                            .workspace
                            .blocks
                            .get_mut(&id)
                            .expect("flyout script")
                            .at = at;
                        let delta = at - layout.scripts[script_idx].blocks[0].at;
                        layout.translate_script(script_idx, delta);
                        y = y_pos + first_height(&layout.scripts[script_idx]) + gap.unwrap_or(MARGIN);
                    }
                    Entry::Label(text) => {
                        result.labels.push(Label {
                            text,
                            rect: Rect::from_min_size(pos2(MARGIN, y), vec2(0.0, 40.0)),
                            action: None,
                        });
                        y += 40.0 + MARGIN;
                    }
                    Entry::Button(text, action) => {
                        let width = text_width(ctx, &text, 16.0) + 80.0;
                        result.labels.push(Label {
                            text,
                            rect: Rect::from_min_size(pos2(MARGIN, y), vec2(width, 40.0)),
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

    fn add_category(
        &mut self,
        node: Node<'_, '_>,
        palette: Palette,
        project: &Workspace,
        extension: bool,
        procedure_returns: bool,
    ) {
        let id = node.attribute("id").unwrap_or_default().to_owned();
        let name = message(node.attribute("name").unwrap_or(&id));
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
                if procedure_returns || project.blocks.values().any(|block| block.opcode == "procedures_return") {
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
                            if let Some(id) = self.workspace.roots.last() {
                                let gap = child.attribute("gap").and_then(|s| s.parse().ok());
                                entries.push(Entry::Block(id.clone(), gap));
                            }
                        }
                        "label" => entries.push(Entry::Label(message(
                            child.attribute("text").unwrap_or_default(),
                        ))),
                        "button" => {
                            let key = child
                                .attribute("callbackKey")
                                .or_else(|| child.attribute("callbackkey"))
                                .unwrap_or_default()
                                .to_owned();
                            entries.push(Entry::Button(
                                message(child.attribute("text").unwrap_or_default()),
                                FlyoutAction::Extension(key),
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
            y: 0.0,
            entries,
        });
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

fn add_variables(workspace: &mut Workspace, entries: &mut Vec<Entry>, project: &Workspace) {
    for (kind, label, field_name, reporter) in [
        (
            "",
            message("%{BKY_NEW_VARIABLE}"),
            "VARIABLE",
            "data_variable",
        ),
        (
            "list",
            message("%{BKY_NEW_LIST}"),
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
        vars.sort_by_key(|(_, v)| (v.local, v.name.to_lowercase()));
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
            add("data_addtolist", &[("ITEM", "text", "thing")], 36.0);
            add("data_deleteoflist", &[("INDEX", "math_integer", "1")], 10.0);
            add("data_deletealloflist", &[], 10.0);
            add(
                "data_insertatlist",
                &[("INDEX", "math_integer", "1"), ("ITEM", "text", "thing")],
                10.0,
            );
            add(
                "data_replaceitemoflist",
                &[("INDEX", "math_integer", "1"), ("ITEM", "text", "thing")],
                36.0,
            );
            add("data_itemoflist", &[("INDEX", "math_integer", "1")], 10.0);
            add("data_itemnumoflist", &[("ITEM", "text", "thing")], 10.0);
            add("data_lengthoflist", &[], 10.0);
            add("data_listcontainsitem", &[("ITEM", "text", "thing")], 36.0);
            add("data_showlist", &[], 10.0);
            add("data_hidelist", &[], 10.0);
        }
    }
}

fn add_procedures(workspace: &mut Workspace, entries: &mut Vec<Entry>, project: &Workspace) {
    use crate::model::{Block, Input};
    entries.push(Entry::Button(
        message("%{BKY_NEW_PROCEDURE}"),
        FlyoutAction::Procedure,
    ));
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
        let mut block = Block {
            opcode: "procedures_call".into(),
            mutation: proto.mutation.clone(),
            ..Block::default()
        };
        let defaults: Vec<String> = proto
            .mutation
            .as_ref()
            .and_then(|m| m.attr("argumentdefaults"))
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        let kinds = proto
            .mutation
            .as_ref()
            .and_then(|m| m.attr("proccode"))
            .unwrap_or_default()
            .match_indices('%')
            .filter_map(|(i, _)| {
                proto
                    .mutation
                    .as_ref()?
                    .attr("proccode")?
                    .as_bytes()
                    .get(i + 1)
                    .copied()
            })
            .filter(|kind| matches!(kind, b'b' | b's' | b'n'));
        for (i, (arg, kind)) in proto.argument_ids().into_iter().zip(kinds).enumerate() {
            if kind != b'b' {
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
    if arg.kind == "field_variable" {
        let mut options: Vec<_> = project
            .variables
            .iter()
            .filter(|(_, v)| v.kind == variable_kind(arg))
            .map(|(id, var)| (var.name.clone(), id.clone()))
            .collect();
        options.sort_by_key(|(name, _)| name.to_lowercase());
        return options;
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
                choices.extend(
                    ["next backdrop", "previous backdrop", "random backdrop"]
                        .into_iter()
                        .map(pair),
                );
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
            let (props, target) = if object == "_stage_" {
                (&["backdrop #", "backdrop name", "volume"][..], stage)
            } else {
                (
                    &[
                        "x position",
                        "y position",
                        "direction",
                        "costume #",
                        "costume name",
                        "size",
                        "volume",
                    ][..],
                    state.targets.iter().find(|t| t.name == object),
                )
            };
            choices = props
                .iter()
                .map(|s| pair(s))
                .chain(
                    target
                        .into_iter()
                        .flat_map(|t| {
                            project
                                .variables
                                .values()
                                .filter(move |v| v.kind.is_empty() && v.local != t.is_stage)
                        })
                        .map(|v| pair(&v.name)),
                )
                .collect();
        }
        _ => {}
    }
    choices
}

fn monitor_id(
    workspace: &Workspace,
    id: &Id,
    defaults: &Defaults,
    definitions: &Definitions,
) -> Option<Id> {
    let block = &workspace.blocks[id];
    if !definition(definitions, &block.opcode)?.checkbox {
        return None;
    }
    match block.opcode.as_str() {
        "data_variable" => block.fields.get("VARIABLE")?.id.clone(),
        "data_listcontents" => block.fields.get("LIST")?.id.clone(),
        _ if !id.starts_with('@') => Some(id.clone()),
        _ if defaults.target.is_empty() => Some(block.opcode.clone()),
        _ => Some(format!("{}_{}", defaults.target, block.opcode)),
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
