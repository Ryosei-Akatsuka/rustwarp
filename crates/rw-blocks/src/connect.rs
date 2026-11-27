use egui::{Pos2, Rect, Vec2, vec2};
use serde_json::Value;

use crate::{
    definitions::{Definitions, Shape, definition},
    geometry::NOTCH,
    layout::{Layout, permits_boolean_only},
    model::{Id, Socket, Workspace},
};

// scratch-blocks/core/constants.js
pub(crate) const SNAP_RADIUS: f32 = 48.0;
const CONNECTING_RADIUS: f32 = 68.0;
const CONNECTION_PREFERENCE: f32 = 20.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Dock {
    At(Socket, bool),
    Before(Id),
    Surround { target: Id, input: String },
}

#[derive(Clone)]
pub(crate) struct Snap {
    pub dock: Dock,
    pub at: Pos2,
}

fn types_match(check: &Value, output: &Value, shape: Shape) -> bool {
    if permits_boolean_only(check) {
        return shape == Shape::Boolean;
    }
    if check.is_null() || output.is_null() || output.is_boolean() {
        return true;
    }
    let matches = |required: &Value| {
        required == output
            || output
                .as_array()
                .is_some_and(|values| values.contains(required))
    };
    check
        .as_array()
        .map_or_else(|| matches(check), |values| values.iter().any(matches))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn find(
    layout: &Layout,
    drag: &Layout,
    workspace: &Workspace,
    floating: &Workspace,
    definitions: &Definitions,
    source: &str,
    at: Pos2,
    previous: Option<&Snap>,
) -> Option<Snap> {
    let root = drag.block(source)?;
    let shape = root.measure.outline.shape;
    let tail = drag.block(floating.stack_tail(source))?;
    let tail_offset = (tail.at - root.at) + vec2(NOTCH, tail.measure.outline.size.y);
    let leading = if shape.reporter() {
        vec2(0.0, root.measure.outline.size.y / 2.0)
    } else {
        vec2(NOTCH, 0.0)
    };
    let first_mouth = root
        .measure
        .ports
        .iter()
        .find_map(|port| {
            if let Socket::Input(_, name) = &port.socket
                && port.statement
                && shape.previous()
            {
                return Some((name, port.at));
            }
            None
        })
        .filter(|(name, _)| {
            floating.blocks[source]
                .inputs
                .get(*name)
                .and_then(crate::model::Input::visible)
                .is_none()
        });
    let output = definition(definitions, &floating.blocks[source].opcode)
        .map_or(&Value::Null, |def| &def.output);
    let mut best = None;
    let limit = if previous.is_some() {
        CONNECTING_RADIUS
    } else {
        SNAP_RADIUS
    };
    let mut score = limit;
    let mut consider = |dock, destination: Pos2, offset: Vec2| {
        let distance = (at + offset).distance(destination);
        let retained = !shape.reporter() && previous.is_some_and(|previous| previous.dock == dock);
        let rank = distance - if retained { CONNECTION_PREFERENCE } else { 0.0 };
        if distance <= limit && rank <= score {
            score = rank;
            best = Some(Snap {
                dock,
                at: destination - offset,
            });
        }
    };
    let mut bounds = Rect::from_two_pos(at + leading, at + tail_offset);
    if let Some((_, mouth)) = first_mouth {
        bounds = bounds.union(Rect::from_pos(at + mouth.to_vec2()));
    }
    let bounds = bounds.expand(CONNECTING_RADIUS);
    let nearby = layout
        .scripts
        .iter()
        .filter(|s| s.bounds.intersects(bounds))
        .flat_map(|s| {
            s.blocks
                .iter()
                .filter(|b| b.bounds.intersects(bounds))
                .map(|b| (&s.root, b))
        });
    for (root_id, target) in nearby {
        if workspace.blocks[&target.id].shadow {
            continue;
        }
        for port in &target.measure.ports {
            let connected = occupant(workspace, &port.socket)
                .and_then(|id| workspace.blocks.get(id))
                .filter(|block| !block.shadow);
            if port.statement {
                if !shape.previous()
                    || connected.is_some_and(|block| {
                        first_mouth.is_some() || !shape.next() && block.shape(definitions).next()
                    })
                {
                    continue;
                }
            } else if !shape.reporter()
                || !types_match(&port.check, output, shape)
                || connected.is_some_and(|block| {
                    block
                        .attrs
                        .get("movable")
                        .is_some_and(|value| value == "false")
                })
            {
                continue;
            }
            consider(
                Dock::At(port.socket.clone(), port.statement),
                target.at + port.at.to_vec2(),
                leading,
            );
        }
        if tail.measure.outline.shape.next()
            && target.measure.outline.shape.previous()
            && *root_id == target.id
        {
            consider(
                Dock::Before(target.id.clone()),
                target.at + vec2(NOTCH, 0.0),
                tail_offset,
            );
        }
        if target.measure.outline.shape.previous()
            && let Some((input, mouth)) = first_mouth
        {
            consider(
                Dock::Surround {
                    target: target.id.clone(),
                    input: input.clone(),
                },
                target.at + vec2(NOTCH, 0.0),
                mouth.to_vec2(),
            );
        }
    }
    best
}

/// Lay out the stationary workspace with a temporary marker connected. The real
/// workspace and VM event group are untouched until the user releases the drag.
#[allow(clippy::too_many_arguments)]
pub(crate) fn preview(
    ctx: &egui::Context,
    workspace: &Workspace,
    layout: &Layout,
    drag: &crate::Drag,
    snap: &Snap,
    definitions: &Definitions,
    palette: crate::Palette,
    state: &rw_core::AppState,
) -> Option<Layout> {
    let (id, at) = match &snap.dock {
        Dock::At(_, false) => return None,
        Dock::At(socket, true) => {
            let root = &drag.workspace.blocks[&drag.root];
            if !root.shape(definitions).next() && occupant(workspace, socket).is_some() {
                return None;
            }
            (&drag.root, snap.at)
        }
        Dock::Before(_) => {
            let tail = drag.workspace.stack_tail(&drag.root);
            let block = drag.layout.block(tail)?;
            (&block.id, snap.at + block.at.to_vec2())
        }
        Dock::Surround { .. } => (&drag.root, snap.at),
    };
    let width = drag.layout.block(id)?.measure.outline.size.x;
    let mut block = drag.workspace.blocks[id].clone();
    block.next = None;
    block.inputs.clear();
    let mut floating = Workspace::default();
    floating.blocks.insert(id.clone(), block);
    floating.roots.push(id.clone());
    let mut placement = snap.clone();
    placement.at = at;
    let mut workspace = workspace.clone();
    drop(
        &mut workspace,
        floating,
        id,
        at,
        Some(placement),
        layout,
        definitions,
    );
    Some(Layout::build_with_marker(
        ctx,
        &workspace,
        definitions,
        palette,
        |block, arg| crate::toolbox::menu_options(&workspace, state, block, arg),
        Some((id, width)),
    ))
}

pub(crate) fn occupant<'a>(workspace: &'a Workspace, socket: &Socket) -> Option<&'a Id> {
    match socket {
        Socket::Input(parent, name) => workspace.blocks.get(parent)?.inputs.get(name)?.visible(),
        Socket::Next(parent) => workspace.blocks.get(parent)?.next.as_ref(),
    }
}

pub(crate) fn drop(
    workspace: &mut Workspace,
    floating: Workspace,
    root: &str,
    at: Pos2,
    snap: Option<Snap>,
    layout: &Layout,
    definitions: &Definitions,
) {
    let tail = floating.stack_tail(root).to_owned();
    let has_next = floating.blocks[&tail].shape(definitions).next();
    workspace.blocks.extend(floating.blocks);
    workspace.comments.extend(floating.comments);
    workspace.roots.push(root.to_owned());
    workspace
        .blocks
        .get_mut(root)
        .expect("dragged block exists")
        .at = at;
    let Some(snap) = snap else { return };
    match snap.dock {
        Dock::At(socket, statement) => {
            if let Some(replaced) = workspace.connect(root, &socket, statement, snap.at) {
                if statement && has_next {
                    workspace.connect(&replaced, &Socket::Next(tail), true, snap.at);
                } else if let Some(old) = layout.block(&replaced) {
                    let port = layout.block(socket.parent()).and_then(|parent| {
                        parent
                            .measure
                            .ports
                            .iter()
                            .find(|port| port.socket == socket)
                            .map(|port| parent.at + port.at.to_vec2())
                    });
                    let offset = if statement {
                        vec2(NOTCH, 0.0)
                    } else {
                        vec2(0.0, old.measure.outline.size.y / 2.0)
                    };
                    if let Some(block) = workspace.blocks.get_mut(&replaced) {
                        block.at =
                            port.map_or(old.at, |port| port - offset) + Vec2::splat(SNAP_RADIUS);
                    }
                }
            }
        }
        Dock::Before(block) => {
            workspace
                .blocks
                .get_mut(root)
                .expect("dragged block exists")
                .at = snap.at;
            workspace.connect(&block, &Socket::Next(tail), true, snap.at);
        }
        Dock::Surround { target, input } => {
            let parent = workspace.parents().get(target.as_str()).cloned();
            workspace.connect(
                &target,
                &Socket::Input(root.to_owned(), input),
                true,
                snap.at,
            );
            if let Some(parent) = parent {
                workspace.connect(root, &parent, true, snap.at);
            } else {
                workspace
                    .blocks
                    .get_mut(root)
                    .expect("dragged block exists")
                    .at = snap.at;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::changes;
    use egui::pos2;

    #[test]
    fn checks_keep_booleans_out_of_typed_number_inputs() {
        assert!(!types_match(
            &Value::from("Boolean"),
            &Value::from("Number"),
            Shape::Round
        ));
        assert!(types_match(
            &Value::from("Boolean"),
            &Value::from("Boolean"),
            Shape::Boolean
        ));
        assert!(types_match(
            &Value::Null,
            &Value::from("Boolean"),
            Shape::Boolean
        ));
        assert!(!types_match(
            &Value::from("Number"),
            &Value::from("Boolean"),
            Shape::Boolean
        ));
    }

    #[test]
    fn inserts_between_statements_and_moves_existing_children() {
        let before = Workspace::parse(
            r#"<xml><block id="hat" type="event_whenflagclicked"><next>
            <block id="after" type="motion_movesteps"/></next></block></xml>"#,
        )
        .unwrap();
        let mut workspace = before.clone();
        let floating =
            Workspace::parse(r#"<xml><block id="insert" type="motion_movesteps"/></xml>"#).unwrap();
        drop(
            &mut workspace,
            floating,
            "insert",
            Pos2::ZERO,
            Some(Snap {
                dock: Dock::At(Socket::Next("hat".to_owned()), true),
                at: pos2(0.0, 48.0),
            }),
            &Layout::default(),
            &Definitions::default(),
        );
        assert_eq!(workspace.blocks["hat"].next.as_deref(), Some("insert"));
        assert_eq!(workspace.blocks["insert"].next.as_deref(), Some("after"));
        assert_eq!(workspace.roots, ["hat"]);
        let events = changes(&before, &workspace);
        assert_eq!(events[0]["oldParentId"], "hat");
        assert_eq!(events[1]["type"], "create");
        assert!(
            events
                .iter()
                .any(|ev| ev["blockId"] == "after" && ev["newParentId"] == "insert")
        );
    }

    #[test]
    fn statement_preview_moves_the_following_block_without_editing_the_workspace() {
        let workspace = Workspace::parse(
            r#"<xml><block id="hat" type="event_whenflagclicked"><next>
            <block id="after" type="motion_movesteps"/></next></block></xml>"#,
        )
        .unwrap();
        let floating =
            Workspace::parse(r#"<xml><block id="insert" type="motion_movesteps"/></xml>"#).unwrap();
        let ctx = egui::Context::default();
        let theme = rw_theme::Theme::default();
        theme.install(&ctx);
        let palette = crate::Palette::new(&theme, false, false);
        let definitions = Definitions::default();
        let build =
            |workspace| Layout::build(&ctx, workspace, &definitions, palette, |_, _| Vec::new());
        ctx.run_ui(Default::default(), |_| {
            let layout = build(&workspace);
            let at = layout.block("after").unwrap().at;
            let snap = Snap {
                dock: Dock::At(Socket::Next("hat".into()), true),
                at,
            };
            let drag = crate::Drag {
                root: "insert".into(),
                layout: build(&floating),
                workspace: floating.clone(),
                before: None,
                offset: Vec2::ZERO,
                at,
                snap: None,
                preview: None,
            };

            let marker = preview(
                &ctx,
                &workspace,
                &layout,
                &drag,
                &snap,
                &definitions,
                palette,
                &rw_core::AppState::default(),
            )
            .unwrap();
            assert_eq!(marker.block("insert").unwrap().at, at);
            assert!(marker.block("after").unwrap().at.y > at.y);
            assert_eq!(layout.block("after").unwrap().at, at);
            assert!(!workspace.blocks.contains_key("insert"));
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn surrounds_existing_statement_stack_and_keeps_its_previous_link() {
        let mut workspace = Workspace::parse(
            r#"<xml><block id="hat" type="event_whenflagclicked"><next>
            <block id="stack" type="motion_movesteps"/></next></block></xml>"#,
        )
        .unwrap();
        let floating =
            Workspace::parse(r#"<xml><block id="wrapper" type="control_repeat"/></xml>"#).unwrap();
        drop(
            &mut workspace,
            floating,
            "wrapper",
            Pos2::ZERO,
            Some(Snap {
                dock: Dock::Surround {
                    target: "stack".into(),
                    input: "SUBSTACK".into(),
                },
                at: Pos2::ZERO,
            }),
            &Layout::default(),
            &Definitions::default(),
        );
        assert_eq!(workspace.roots, ["hat"]);
        assert_eq!(workspace.blocks["hat"].next.as_deref(), Some("wrapper"));
        assert_eq!(
            workspace.blocks["wrapper"].inputs["SUBSTACK"]
                .active
                .as_deref(),
            Some("stack")
        );
    }

    #[test]
    fn moving_a_reporter_restores_the_original_shadow_and_rejects_cycles() {
        let mut workspace = Workspace::parse(r#"<xml><block id="a" type="motion_movesteps">
            <value name="STEPS"><shadow id="default" type="math_number"/><block id="b" type="operator_add"/></value>
            </block></xml>"#).unwrap();
        let socket = Socket::Input("b".into(), "NUM1".into());
        workspace.connect("a", &socket, false, Pos2::ZERO);
        assert_eq!(workspace.roots, ["a"]);
        workspace.detach("b", pos2(50.0, 100.0));
        assert_eq!(
            workspace.blocks["a"].inputs["STEPS"]
                .visible()
                .map(String::as_str),
            Some("default")
        );
        assert_eq!(workspace.roots, ["a", "b"]);
    }
}
