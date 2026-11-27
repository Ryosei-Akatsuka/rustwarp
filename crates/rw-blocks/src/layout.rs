use std::{collections::BTreeMap, sync::Arc};

use egui::{Color32, Context, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use rw_addons::theme::StackAppearance;
use rw_theme::text::{self, Font, TextStyle, Weight};
use serde_json::Value;

use crate::{
    definitions::{
        Arg, CALLBACK_OPTION_VALUE, Definition, Definitions, Palette, RowAlign, Shape, definition,
        parse_color,
    },
    geometry::{self, *},
    model::{Block, Id, Socket, Workspace},
};

#[derive(Clone, Debug)]
pub(crate) enum Visual {
    Text {
        text: String,
        at: Pos2,
        size: f32,
        color: Color32,
    },
    Image {
        source: String,
        rect: Rect,
    },
    Separator {
        rect: Rect,
        color: Color32,
    },
    DropdownBox {
        rect: Rect,
        fill: Color32,
        border: Color32,
    },
    Matrix {
        at: Pos2,
        cells: [bool; 25],
        off: Color32,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct FieldHit {
    pub arg: Arg,
    pub rect: Rect,
}

#[derive(Clone)]
pub(crate) struct Port {
    pub socket: Socket,
    pub at: Pos2,
    pub statement: bool,
    pub check: Value,
}

pub(crate) struct PlacedBlock {
    pub id: Id,
    pub at: Pos2,
    pub bounds: Rect,
    pub measure: Arc<Measure>,
}

#[derive(Clone)]
pub(crate) struct Measure {
    pub outline: Outline,
    pub path: Vec<Pos2>,
    pub colors: [Color32; 3],
    pub decorations: Vec<Visual>,
    pub fields: Vec<FieldHit>,
    pub ports: Vec<Port>,
    pub children: Vec<(Id, Vec2)>,
    pub empty: Vec<(Outline, Vec2)>,
    pub stack_height: f32,
    pub stack_width: f32,
    pub tail_has_next: bool,
}

pub(crate) struct Script {
    pub root: Id,
    pub blocks: Vec<PlacedBlock>,
    pub bounds: Rect,
    pub mesh: Arc<egui::Mesh>,
    pub opacity: f32,
}

#[derive(Default)]
pub(crate) struct Layout {
    pub scripts: Vec<Script>,
    pub bounds: Option<Rect>,
    pub(crate) block_index: BTreeMap<Id, (usize, usize)>,
}

impl Layout {
    pub fn build(
        ctx: &Context,
        workspace: &Workspace,
        definitions: &Definitions,
        palette: Palette,
        appearance: Option<StackAppearance>,
        choices: impl Fn(&Block, &Arg) -> Vec<(String, String)>,
    ) -> Self {
        Self::build_with_marker(ctx, workspace, definitions, palette, appearance, choices, None)
    }

    pub fn build_with_marker(
        ctx: &Context,
        workspace: &Workspace,
        definitions: &Definitions,
        palette: Palette,
        appearance: Option<StackAppearance>,
        choices: impl Fn(&Block, &Arg) -> Vec<(String, String)>,
        marker: Option<(&str, f32)>,
    ) -> Self {
        let mut result = Self::default();
        let mut measures = BTreeMap::new();
        let settings = rw_addons::Addons::settings_for(ctx);
        for root in &workspace.roots {
            let mut pending = vec![(root, false)];
            while let Some((id, ready)) = pending.pop() {
                if measures.contains_key(id) {
                    continue;
                }
                let Some(block) = workspace.blocks.get(id) else {
                    continue;
                };
                if ready {
                    let home = definition(definitions, &block.opcode)
                        .cloned()
                        .unwrap_or_default();
                    let mut measure = Measure::new(
                        ctx,
                        id,
                        block,
                        home,
                        definitions,
                        palette,
                        settings.as_deref(),
                        &measures,
                        &choices,
                    );
                    if let Some((marker_id, width)) = marker
                        && id == marker_id
                    {
                        measure.outline.size.x = measure.outline.size.x.max(width);
                        measure.stack_width = measure.stack_width.max(width);
                        measure.path = measure.outline.points();
                        measure.decorations.clear();
                        measure.empty.clear();
                    }
                    measures.insert(id.clone(), Arc::new(measure));
                    continue;
                }
                pending.push((id, true));
                pending.extend(
                    block
                        .inputs
                        .values()
                        .filter_map(|i| i.visible())
                        .chain(block.next.iter())
                        .map(|id| (id, false)),
                );
            }
            let Some(block) = workspace.blocks.get(root) else {
                continue;
            };
            let appearance = appearance.unwrap_or_else(|| {
                if block.shape(definitions) == Shape::Hat || block.opcode == "procedures_definition"
                {
                    StackAppearance::Script
                } else {
                    StackAppearance::Orphan
                }
            });
            let opacity = settings
                .as_deref()
                .map_or(1.0, |settings| settings.block_opacity(appearance));
            let zebra = settings.as_deref().filter(|settings| {
                settings.enabled("zebra-striping") && appearance != StackAppearance::Flyout
            });
            let mut script = Script {
                root: root.clone(),
                blocks: Vec::new(),
                bounds: Rect::NOTHING,
                mesh: Arc::new(egui::Mesh::default()),
                opacity,
            };
            let mut mesh = egui::Mesh::default();
            let mut pending = vec![(root, block.at, None, None)];
            while let Some((id, at, parent_stroke, surround)) = pending.pop() {
                let Some(measure) = measures.get(id) else {
                    continue;
                };
                let block = &workspace.blocks[id];
                let original = measure.colors[0];
                let depth = surround.map_or(0, |(color, depth)| {
                    if block.shadow {
                        depth
                    } else if color == original {
                        depth + 1
                    } else {
                        0
                    }
                });
                let mut visual = Arc::clone(measure);
                if let Some(settings) = zebra.filter(|_| depth % 2 != 0) {
                    let visual = Arc::make_mut(&mut visual);
                    let shade = |color| settings.zebra_color(color, depth);
                    visual.colors = visual.colors.map(shade);
                    for decoration in &mut visual.decorations {
                        match decoration {
                            Visual::Text { color, .. } | Visual::Separator { color, .. } => {
                                *color = shade(*color)
                            }
                            Visual::Matrix { off, .. } => *off = shade(*off),
                            Visual::DropdownBox { fill, border, .. } => {
                                *fill = shade(*fill);
                                *border = shade(*border);
                            }
                            Visual::Image { .. } => {}
                        }
                    }
                }
                let item = PlacedBlock {
                    id: id.clone(),
                    at,
                    bounds: measure.outline.bounds().translate(at.to_vec2()),
                    measure: visual,
                };
                script.bounds = script.bounds.union(item.bounds);
                let visual = &item.measure;
                let stroke = if block.opcode == "colour_picker" {
                    palette.get("colourPickerStroke")
                } else if block.shadow && !block.opcode.starts_with("argument_reporter_") {
                    parent_stroke.unwrap_or(visual.colors[2])
                } else {
                    visual.colors[2]
                };
                let is_marker = marker.is_some_and(|(marker_id, _)| id == marker_id);
                tessellate(
                    &mut mesh,
                    &measure.path,
                    at.to_vec2(),
                    if is_marker {
                        palette.get("insertionMarker").gamma_multiply(0.2)
                    } else {
                        visual.colors[0]
                    },
                    if is_marker {
                        Stroke::NONE
                    } else {
                        Stroke::new(1.0, stroke)
                    },
                );
                for (empty, offset) in &measure.empty {
                    tessellate(
                        &mut mesh,
                        &empty.points(),
                        at.to_vec2() + *offset,
                        visual.colors[2],
                        Stroke::NONE,
                    );
                }
                pending.extend(measure.children.iter().rev().map(|(child, offset)| {
                    let surround = if block.next.as_ref() == Some(child) {
                        surround
                    } else {
                        Some((original, depth))
                    };
                    (child, at + *offset, Some(stroke), surround)
                }));
                result
                    .block_index
                    .insert(item.id.clone(), (result.scripts.len(), script.blocks.len()));
                script.blocks.push(item);
            }
            if opacity < 1.0 {
                for vertex in &mut mesh.vertices {
                    vertex.color = vertex.color.gamma_multiply(opacity);
                }
            }
            script.mesh = Arc::new(mesh);
            result.bounds = Some(
                result
                    .bounds
                    .map_or(script.bounds, |bounds| bounds.union(script.bounds)),
            );
            result.scripts.push(script);
        }
        result
    }

    pub fn block(&self, id: &str) -> Option<&PlacedBlock> {
        let &(script, block) = self.block_index.get(id)?;
        self.scripts.get(script)?.blocks.get(block)
    }

    pub fn hit(&self, at: Pos2) -> Option<&PlacedBlock> {
        self.scripts
            .iter()
            .rev()
            .filter(|script| script.bounds.contains(at))
            .flat_map(|script| script.blocks.iter().rev())
            .find(|b| b.bounds.contains(at) && geometry::hit(&b.measure.path, at - b.at.to_vec2()))
    }
}

#[derive(Clone)]
enum Token {
    Label(String),
    Arg(Box<Arg>),
}

#[derive(Default)]
struct Row {
    inline: Vec<Token>,
    statement: Option<String>,
    align: RowAlign,
}

fn interpolate(message: &str, args: &[Arg]) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut rest = message;
    let mut label = String::new();
    while let Some((text, tail)) = rest.split_once('%') {
        label.push_str(text);
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        if let Some(arg) = tail[..digits]
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| args.get(i))
        {
            if !label.trim().is_empty() {
                tokens.push(Token::Label(label.trim().to_owned()));
            }
            label.clear();
            tokens.push(Token::Arg(Box::new(arg.clone())));
            rest = &tail[digits..];
        } else if let Some(tail) = tail.strip_prefix('%') {
            label.push('%');
            rest = tail;
        } else {
            label.push('%');
            rest = tail;
        }
    }
    label.push_str(rest);
    if !label.trim().is_empty() {
        tokens.push(Token::Label(label.trim().to_owned()));
    }
    tokens
}

fn rows(block: &Block, def: &Definition) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut inline = Vec::new();
    let mut inline_align = RowAlign::Left;
    let mut push_tokens = |tokens: Vec<Token>, align: RowAlign, rows: &mut Vec<Row>| {
        for token in tokens {
            match token {
                Token::Arg(arg) if arg.kind == "input_statement" => {
                    // "else %1" is the separator between the two statement inputs.
                    if !inline.is_empty() {
                        rows.push(Row {
                            inline: std::mem::take(&mut inline),
                            statement: None,
                            align: std::mem::take(&mut inline_align),
                        });
                    }
                    rows.push(Row {
                        inline: Vec::new(),
                        statement: Some(arg.name),
                        align: RowAlign::Left,
                    });
                }
                Token::Arg(ref arg) if arg.kind == "input_dummy" => {}
                other => {
                    if align != RowAlign::Left {
                        inline_align = align;
                    }
                    inline.push(other);
                }
            }
        }
    };
    let mut seen_args = Vec::new();
    if matches!(
        block.opcode.as_str(),
        "procedures_call" | "procedures_prototype" | "procedures_declaration"
    ) {
        let mut tokens = Vec::new();
        let code = block
            .mutation
            .as_ref()
            .and_then(|m| m.attr("proccode"))
            .unwrap_or("block");
        let ids = block.argument_ids();
        let mut args = ids.iter();
        let mut rest = code;
        while let Some((label, tail)) = rest.split_once('%') {
            if !label.trim().is_empty() {
                tokens.push(Token::Label(label.trim().to_owned()));
            }
            if let Some(kind) = tail.chars().next().filter(|c| matches!(c, 'n' | 's' | 'b')) {
                if let Some(id) = args.next() {
                    seen_args.push(id.clone());
                    tokens.push(Token::Arg(Box::new(Arg {
                        kind: "input_value".to_owned(),
                        name: id.clone(),
                        check: if kind == 'b' {
                            Value::from("Boolean")
                        } else {
                            Value::Null
                        },
                        ..Arg::default()
                    })));
                }
                rest = &tail[1..];
            } else {
                tokens.push(Token::Label("%".into()));
                rest = tail;
            }
        }
        if !rest.trim().is_empty() {
            tokens.push(Token::Label(rest.trim().to_owned()));
        }
        push_tokens(tokens, RowAlign::Left, &mut rows);
    } else if def.rows.is_empty() {
        let mut tokens = vec![Token::Label(block.opcode.replace('_', " "))];
        for name in block.fields.keys() {
            seen_args.push(name.clone());
            tokens.push(Token::Arg(Box::new(Arg {
                kind: "field_input".into(),
                name: name.clone(),
                ..Arg::default()
            })));
        }
        push_tokens(tokens, RowAlign::Left, &mut rows);
    } else {
        for (message, args, align) in &def.rows {
            let tokens = interpolate(message, args);
            for token in &tokens {
                if let Token::Arg(arg) = token {
                    seen_args.push(arg.name.clone());
                }
            }
            push_tokens(tokens, *align, &mut rows);
        }
    }
    let mut extra = Vec::new();
    for name in block.inputs.keys() {
        if !seen_args.iter().any(|seen| seen == name) {
            extra.push(Token::Arg(Box::new(Arg {
                name: name.clone(),
                kind: if block.inputs[name].statement {
                    "input_statement"
                } else {
                    "input_value"
                }
                .into(),
                ..Arg::default()
            })));
        }
    }
    push_tokens(extra, RowAlign::Left, &mut rows);
    if !inline.is_empty() || rows.is_empty() {
        rows.push(Row {
            inline,
            statement: None,
            align: inline_align,
        });
    }
    rows
}

fn output_padding(outer: Shape, inner: Option<Shape>, height: f32) -> f32 {
    match (outer, inner) {
        (Shape::Boolean, Some(Shape::Boolean)) => 8.0,
        (Shape::Boolean, None) => 20.0,
        (Shape::Boolean, _) => 20.0 + (height - REPORTER_HEIGHT).max(0.0) / 2.0,
        (Shape::Round, Some(Shape::Round)) => 4.0,
        (Shape::Round, Some(Shape::Square)) => 8.0,
        (Shape::Round, _) => 12.0,
        (Shape::Square, _) => 8.0,
        _ => PADDING,
    }
}

impl Measure {
    #[allow(clippy::too_many_arguments)]
    fn new(
        ctx: &Context,
        id: &str,
        block: &Block,
        def: Definition,
        definitions: &Definitions,
        palette: Palette,
        settings: Option<&rw_addons::SettingsStore>,
        measured: &BTreeMap<Id, Arc<Measure>>,
        choices: &impl Fn(&Block, &Arg) -> Vec<(String, String)>,
    ) -> Self {
        let square_setting = match block.opcode.as_str() {
            "text" | "argument_editor_string_number" => Some("text"),
            "math_number"
            | "math_integer"
            | "math_whole_number"
            | "math_positive_number"
            | "math_angle"
            | "note" => Some("number"),
            "colour_picker" => Some("color"),
            _ => None,
        };
        let square = settings.is_some_and(|settings| {
            settings.enabled("editor-square-inputs")
                && square_setting
                    .is_some_and(|key| settings.bool_setting("editor-square-inputs", key))
        });
        let shape = if square {
            Shape::Square
        } else {
            block.shape(definitions)
        };
        let shadow_field = block.shadow && !block.opcode.starts_with("argument_reporter_");
        let input_text = block.opcode == "text" || block.opcode.starts_with("math_");
        let define_hat = block.opcode == "procedures_definition";
        let mut colors = palette.block(&def);
        let block_colors = settings.and_then(|settings| {
            settings.block_colors(&def.category, def.extension.then_some(colors[0]))
        });
        let field_colors = settings.and_then(rw_addons::SettingsStore::field_colors);
        if let Some(custom) = block_colors {
            colors = [custom.primary, custom.secondary, custom.tertiary];
        }
        if input_text {
            colors
                .fill(field_colors.map_or_else(|| palette.get("textField"), |custom| custom.input));
        } else if block.opcode == "colour_picker" {
            colors[0] = block
                .fields
                .get("COLOUR")
                .and_then(|f| parse_color(&f.text))
                .unwrap_or(Color32::RED);
        } else if shadow_field {
            colors[0] = colors[1];
        }
        let text_color = if input_text {
            field_colors.map_or_else(|| palette.get("textFieldText"), |custom| custom.input_text)
        } else {
            block_colors.map_or_else(|| palette.get("text"), |custom| custom.text)
        };
        let text_style = block_text_style(settings, 16.0);
        let rows = rows(block, &def);
        let has_mouth = rows.iter().any(|row| row.statement.is_some());
        let mut width = if has_mouth {
            MOUTH_WIDTH
        } else if shape == Shape::Hat {
            100.0
        } else if shape.reporter() {
            if shadow_field {
                SHADOW_WIDTH
            } else {
                REPORTER_WIDTH
            }
        } else {
            STACK_WIDTH
        };
        let mut y = 0.0;
        let mut mouths = Vec::new();
        let mut children = Vec::new();
        let mut empty = Vec::new();
        let mut ports = Vec::new();
        let mut fields = Vec::new();
        let mut decorations = Vec::new();
        struct AlignedRow {
            align: RowAlign,
            row_end: f32,
            decorations: std::ops::Range<usize>,
            fields: std::ops::Range<usize>,
            children: std::ops::Range<usize>,
        }
        let mut inherited_width: f32 = 0.0;
        let mut aligned_rows: Vec<AlignedRow> = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let following = rows.get(index + 1);
            if let Some(name) = &row.statement {
                let child = block
                    .inputs
                    .get(name)
                    .and_then(|i| i.visible())
                    .and_then(|id| measured.get(id).map(|m| (id, m)));
                let has_bottom_notch = child.is_none_or(|(_, m)| m.tail_has_next);
                let height = child.map_or(MOUTH_HEIGHT, |(_, m)| {
                    (m.stack_height - if has_bottom_notch { NOTCH_HEIGHT } else { 0.0 })
                        .max(MOUTH_HEIGHT)
                });
                if let Some((child_id, m)) = child {
                    children.push((child_id.clone(), vec2(MOUTH_EDGE, y)));
                    inherited_width = inherited_width.max(MOUTH_EDGE + m.stack_width);
                }
                ports.push(Port {
                    socket: Socket::Input(id.to_owned(), name.clone()),
                    at: pos2(MOUTH_EDGE + NOTCH, y),
                    statement: true,
                    check: Value::Null,
                });
                if define_hat {
                    width = if let Some((_, m)) = child {
                        MOUTH_EDGE + m.stack_width + 8.0
                    } else {
                        width + 8.0
                    };
                    y += height + 16.0;
                } else {
                    mouths.push(Mouth {
                        top: y,
                        height,
                        edge: MOUTH_EDGE,
                        bottom_notch: has_bottom_notch,
                    });
                    y += height;
                    if following.is_none_or(|row| row.statement.is_some()) {
                        y += MOUTH_FOOT;
                    }
                }
                continue;
            }
            let after_mouth = index > 0 && rows[index - 1].statement.is_some();
            let mut height = if shape.reporter() {
                if shadow_field {
                    SHADOW_HEIGHT
                } else if def.extension {
                    REPORTER_HEIGHT + 8.0
                } else {
                    REPORTER_HEIGHT
                }
            } else if after_mouth {
                MOUTH_FOOT
            } else if def.extension && shape.previous() {
                STACK_HEIGHT + 8.0
            } else {
                STACK_HEIGHT
            };
            if !row.inline.is_empty() {
                height = height.max(text_style.size + 2.0 * GRID_UNIT);
            }
            let input = |arg: &Arg| {
                let child = block
                    .inputs
                    .get(&arg.name)
                    .and_then(|i| i.visible())
                    .and_then(|child| measured.get(child).map(|m| (child, m)));
                let shape = child.map_or_else(
                    || {
                        if permits_boolean_only(&arg.check) {
                            Shape::Boolean
                        } else {
                            Shape::Round
                        }
                    },
                    |(_, m)| m.outline.shape,
                );
                let size = child.map_or(vec2(48.0, SOCKET_HEIGHT), |(_, m)| {
                    vec2(m.stack_width, m.stack_height)
                });
                (child, shape, size)
            };
            for token in &row.inline {
                if let Token::Arg(arg) = token {
                    height = height.max(if arg.kind == "input_value" {
                        input(arg).2.y + 2.0 * GRID_UNIT
                    } else {
                        arg.height
                    });
                }
            }
            let padding = |token: Option<&Token>| {
                if !shape.reporter() || shadow_field {
                    return PADDING;
                }
                if let Some(Token::Arg(arg)) =
                    token.filter(|t| matches!(t, Token::Arg(a) if a.kind == "input_value"))
                {
                    let (_, inner, size) = input(arg);
                    output_padding(shape, Some(inner), size.y + 2.0 * GRID_UNIT)
                } else {
                    output_padding(shape, None, height)
                }
            };
            let dec_start = decorations.len();
            let field_start = fields.len();
            let child_start = children.len();
            let port_start = ports.len();
            let empty_start = empty.len();
            let mut x = padding(row.inline.first());
            let cy = y + height / 2.0;
            for (i, token) in row.inline.iter().enumerate() {
                match token {
                    Token::Label(text) => {
                        add_label(
                            ctx,
                            &mut decorations,
                            &mut x,
                            cy,
                            text,
                            text_color,
                            text_style,
                        );
                    }
                    Token::Arg(arg) if arg.kind == "input_value" => {
                        if shape.previous() {
                            x = x.max(48.0);
                        }
                        let (child, slot_shape, size) = input(arg);
                        ports.push(Port {
                            socket: Socket::Input(id.to_owned(), arg.name.clone()),
                            at: pos2(x, cy),
                            statement: false,
                            check: arg.check.clone(),
                        });
                        let offset = vec2(x, cy - size.y / 2.0);
                        if let Some((child, _)) = child {
                            children.push((child.clone(), offset));
                        } else {
                            empty.push((
                                Outline {
                                    size,
                                    shape: slot_shape,
                                    mouths: Vec::new(),
                                    define_hat: false,
                                },
                                offset,
                            ));
                        }
                        x += size.x;
                    }
                    Token::Arg(arg) if arg.kind == "field_image" => {
                        let size = vec2(arg.width, arg.height);
                        decorations.push(Visual::Image {
                            source: arg.src.clone(),
                            rect: Rect::from_min_size(pos2(x, cy - size.y / 2.0), size),
                        });
                        x += size.x;
                    }
                    Token::Arg(arg) if arg.kind == "field_vertical_separator" => {
                        decorations.push(Visual::Separator {
                            rect: Rect::from_center_size(pos2(x, cy), vec2(1.0, 24.0)),
                            color: colors[2],
                        });
                        x += 1.0;
                    }
                    Token::Arg(arg) => {
                        if shape.previous()
                            && !matches!(
                                arg.kind.as_str(),
                                "field_label" | "field_label_serializable"
                            )
                        {
                            x = x.max(48.0);
                        }
                        let start = x;
                        let field = block.fields.get(&arg.name);
                        let value = field
                            .map(|f| f.id.as_ref().unwrap_or(&f.text).clone())
                            .unwrap_or_else(|| arg.default_value());
                        let menu = is_menu(arg);
                        let options = if menu {
                            choices(block, arg)
                        } else {
                            Vec::new()
                        };
                        let text = options
                            .iter()
                            .find(|(_, v)| v != CALLBACK_OPTION_VALUE && v == &value)
                            .map(|(s, _)| s.to_owned())
                            .or_else(|| field.map(|f| f.text.clone()))
                            .or_else(|| {
                                options
                                    .iter()
                                    .find(|(_, v)| v != CALLBACK_OPTION_VALUE)
                                    .map(|(s, _)| s.to_owned())
                            })
                            .unwrap_or(value);
                        if arg.kind == "field_matrix" {
                            let width = crate::special_fields::MATRIX_WIDTH;
                            decorations.push(Visual::Matrix {
                                at: pos2(x + 4.0, cy - 13.0),
                                cells: crate::special_fields::matrix(&text),
                                off: colors[2],
                            });
                            decorations.push(Visual::Image {
                                source: "dropdown-arrow.svg".into(),
                                rect: Rect::from_min_size(
                                    pos2(x + 38.0, cy - 5.0),
                                    Vec2::splat(12.0),
                                ),
                            });
                            fields.push(FieldHit {
                                arg: arg.as_ref().clone(),
                                rect: Rect::from_min_size(pos2(x, cy - 16.0), vec2(width, 32.0)),
                            });
                            x += width
                                + if i + 1 == row.inline.len() {
                                    0.0
                                } else {
                                    PADDING
                                };
                            continue;
                        }
                        let color = arg.kind == "field_colour_slider";
                        let editable = !matches!(
                            arg.kind.as_str(),
                            "field_label"
                                | "field_label_serializable"
                                | "field_variable_getter"
                                | "field_image"
                                | "field_vertical_separator"
                                | "field_colour_slider"
                        );
                        let display = if color { String::new() } else { text };
                        let measured_text = if display.is_empty() && menu {
                            "\u{00A0}"
                        } else {
                            display.as_str()
                        };
                        let text_width = text::measure(ctx, measured_text, text_style).x;
                        let base = text_width + if editable { 6.0 } else { 0.0 };
                        let arrow = if menu { 20.0 } else { 0.0 };
                        let boxed = menu && !block.shadow;
                        let box_padding = if boxed { 16.0 } else { 0.0 };
                        let field_width = if color {
                            24.0
                        } else if input_text {
                            base.max(24.0)
                        } else if menu {
                            base + arrow + box_padding
                        } else {
                            base
                        };
                        if input_text && row.inline.len() == 1 {
                            x = x.max((SHADOW_WIDTH - field_width) / 2.0);
                        }
                        if boxed {
                            decorations.push(Visual::DropdownBox {
                                rect: Rect::from_min_size(
                                    pos2(x, cy - 16.0),
                                    vec2(field_width, 32.0),
                                ),
                                fill: colors[0],
                                border: colors[2],
                            });
                        }
                        decorations.push(Visual::Text {
                            text: display,
                            at: pos2(x + (field_width - text_width - arrow) / 2.0, cy),
                            size: text_style.size,
                            color: text_color,
                        });
                        if menu {
                            decorations.push(Visual::Image {
                                source: "dropdown-arrow.svg".into(),
                                rect: Rect::from_min_size(
                                    pos2(x + base + 4.0 + box_padding / 2.0, cy - 5.0),
                                    vec2(12.0, 12.0),
                                ),
                            });
                        }
                        x += field_width;
                        if arg.kind != "field_variable_getter"
                            && arg.kind != "field_label_serializable"
                        {
                            fields.push(FieldHit {
                                arg: arg.as_ref().clone(),
                                rect: Rect::from_min_max(
                                    pos2(start - 2.0, cy - 16.0),
                                    pos2(x + 2.0, cy + 16.0),
                                ),
                            });
                        }
                    }
                }
                if i + 1 != row.inline.len() {
                    x += PADDING;
                }
            }
            let row_end = x + padding(row.inline.last());
            if row.align != RowAlign::Left {
                aligned_rows.push(AlignedRow {
                    align: row.align,
                    row_end,
                    decorations: dec_start..decorations.len(),
                    fields: field_start..fields.len(),
                    children: child_start..children.len(),
                });
                let _ = (port_start, empty_start);
            }
            width = width.max(row_end);
            y += height;
        }
        if define_hat && y == 0.0 {
            y = STACK_HEIGHT;
        }
        if shape.reporter() {
            width = width.max(y + 2.0);
        }
        for aligned in aligned_rows {
            let extra = (width - aligned.row_end).max(0.0);
            let dx = match aligned.align {
                RowAlign::Right => extra,
                RowAlign::Centre => extra / 2.0,
                RowAlign::Left => 0.0,
            };
            if dx > 0.0 {
                let shift = vec2(dx, 0.0);
                for visual in &mut decorations[aligned.decorations] {
                    match visual {
                        Visual::Text { at, .. } | Visual::Matrix { at, .. } => *at += shift,
                        Visual::Image { rect, .. }
                        | Visual::Separator { rect, .. }
                        | Visual::DropdownBox { rect, .. } => *rect = rect.translate(shift),
                    }
                }
                for field in &mut fields[aligned.fields] {
                    field.rect = field.rect.translate(shift);
                }
                for (_, offset) in &mut children[aligned.children] {
                    *offset += shift;
                }
            }
        }
        if shape.next() {
            ports.push(Port {
                socket: Socket::Next(id.to_owned()),
                at: pos2(NOTCH, y),
                statement: true,
                check: Value::Null,
            });
        }
        let mut stack_height = y + if shape.next() { NOTCH_HEIGHT } else { 0.0 };
        let mut stack_width = width.max(inherited_width);
        let mut tail_has_next = shape.next();
        if let Some((next, m)) = block
            .next
            .as_ref()
            .and_then(|id| measured.get(id).map(|m| (id, m)))
        {
            children.push((next.clone(), vec2(0.0, y)));
            stack_height = y + m.stack_height;
            stack_width = stack_width.max(m.stack_width);
            tail_has_next = m.tail_has_next;
        }
        let outline = Outline {
            size: vec2(width, y),
            shape,
            mouths,
            define_hat,
        };
        let path = outline.points();
        Self {
            outline,
            path,
            colors,
            decorations,
            fields,
            ports,
            children,
            empty,
            stack_height,
            stack_width,
            tail_has_next,
        }
    }
}

pub(crate) fn permits_boolean_only(check: &Value) -> bool {
    check == "Boolean"
        || check
            .as_array()
            .is_some_and(|values| values.as_slice() == [Value::from("Boolean")])
}

pub(crate) fn is_menu(arg: &Arg) -> bool {
    matches!(
        arg.kind.as_str(),
        "field_dropdown" | "field_numberdropdown" | "field_variable"
    )
}

fn add_label(
    ctx: &Context,
    visuals: &mut Vec<Visual>,
    x: &mut f32,
    cy: f32,
    text: &str,
    color: Color32,
    style: TextStyle,
) {
    visuals.push(Visual::Text {
        text: text.to_owned(),
        at: pos2(*x, cy),
        size: style.size,
        color,
    });
    *x += text::measure(ctx, text, style).x;
}

pub(crate) fn block_text_style(
    settings: Option<&rw_addons::SettingsStore>,
    size: f32,
) -> TextStyle {
    let Some(settings) = settings.filter(|settings| settings.enabled("custom-block-text")) else {
        return TextStyle::new(Font::Blocks, size).weight(Weight::Medium);
    };
    let size = size * settings.number_setting("custom-block-text", "size") as f32 / 100.0;
    let weight = if settings.bool_setting("custom-block-text", "bold") {
        Weight::Bold
    } else {
        Weight::Medium
    };
    TextStyle::new(Font::Blocks, size).weight(weight)
}

pub(crate) fn text_width(ctx: &Context, value: &str, size: f32) -> f32 {
    text::measure(
        ctx,
        value,
        TextStyle::new(Font::Blocks, size).weight(Weight::Medium),
    )
    .x
}

pub(crate) fn tessellate(
    mesh: &mut egui::Mesh,
    path: &[Pos2],
    offset: Vec2,
    fill: Color32,
    stroke: Stroke,
) {
    use lyon_tessellation::{
        BuffersBuilder, FillOptions, FillTessellator, FillVertex, VertexBuffers, math::point,
        path::Path,
    };
    let Some(first) = path.first() else { return };
    let mut builder = Path::builder();
    builder.begin(point(first.x, first.y));
    for p in &path[1..] {
        builder.line_to(point(p.x, p.y));
    }
    builder.close();
    let fill_path = builder.build();
    let vertex = |x, y, color| egui::epaint::Vertex {
        pos: pos2(x, y) + offset,
        uv: egui::epaint::WHITE_UV,
        color,
    };
    let mut geometry: VertexBuffers<_, u32> = VertexBuffers::new();
    if fill != Color32::TRANSPARENT {
        let mut buffers = BuffersBuilder::new(&mut geometry, |v: FillVertex<'_>| {
            vertex(v.position().x, v.position().y, fill)
        });
        let _ = FillTessellator::new().tessellate_path(
            &fill_path,
            &FillOptions::default(),
            &mut buffers,
        );
    }
    let base = mesh.vertices.len() as u32;
    mesh.vertices.extend(geometry.vertices);
    mesh.indices
        .extend(geometry.indices.into_iter().map(|index| base + index));
    if !stroke.is_empty() && path.len() >= 3 {
        let points: Vec<_> = path.iter().map(|point| *point + offset).collect();
        let mut outline = egui::epaint::tessellator::Path::default();
        outline.add_line_loop(&points);
        outline.stroke_closed(1.0, &stroke.into(), mesh);
    }
}
