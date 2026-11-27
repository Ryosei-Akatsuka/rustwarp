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
    let mut score = SNAP_RADIUS;
    let mut consider = |dock, destination: Pos2, offset: Vec2| {
        let distance = (at + offset).distance(destination);
        let retained = previous.is_some_and(|previous| previous.dock == dock);
        let limit = if retained {
            CONNECTING_RADIUS
        } else {
            SNAP_RADIUS
        };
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
            if port.statement {
                if !shape.previous() {
                    continue;
                }
            } else if !shape.reporter() || !types_match(&port.check, output, shape) {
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
                    workspace
                        .blocks
                        .get_mut(&replaced)
                        .expect("displaced block exists")
                        .at = old.at + vec2(SNAP_RADIUS, SNAP_RADIUS);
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
