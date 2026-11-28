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
    let root_block = floating.blocks.get(source)?;
    let shape = root.measure.outline.shape;
    let tail = drag.block(floating.stack_tail(source))?;
    let tail_has_next = tail.measure.outline.shape.next();
    let notch_x = |outline: &crate::geometry::Outline| {
        if outline.rtl {
            outline.size.x - NOTCH
        } else {
            NOTCH
        }
    };
    let reporter_x = |outline: &crate::geometry::Outline| {
        if outline.rtl { outline.size.x } else { 0.0 }
    };
    let tail_offset =
        (tail.at - root.at) + vec2(notch_x(&tail.measure.outline), tail.measure.outline.size.y);
    let leading = if shape.reporter() {
        vec2(
            reporter_x(&root.measure.outline),
            root.measure.outline.size.y / 2.0,
        )
    } else {
        vec2(notch_x(&root.measure.outline), 0.0)
    };
    let first_mouth = root
        .measure
        .ports
        .iter()
        .find_map(|port| {
            if let Socket::Input(_, name) = &port.socket
                && port.statement
            {
                return Some((name, port.at));
            }
            None
        })
        .filter(|(name, _)| {
            root_block
                .inputs
                .get(*name)
                .and_then(crate::model::Input::visible)
                .is_none()
        });
    let output = definition(definitions, &root_block.opcode)
        .map_or(&Value::Null, |def| &def.output);
    let mut best = None;
    let limit = if previous.is_some() {
        CONNECTING_RADIUS
    } else {
        SNAP_RADIUS
    };
    let mut score = limit;
    let mut consider_probe = |dock, destination: Pos2, offset: Vec2, probe: Vec2| {
        let distance = (at + probe).distance(destination);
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
    let nearby = layout.query_rect(bounds);
    for (root_id, target) in nearby {
        let Some(target_block) = workspace.blocks.get(&target.id) else {
            continue;
        };
        if target_block.shadow || target_block.opcode == "procedures_prototype" {
            continue;
        }
        let target_notch = vec2(notch_x(&target.measure.outline), 0.0);
        for port in &target.measure.ports {
            // Never allow normal statement/reporter blocks to snap into `procedures_definition`'s
            // `custom_block` slot, which holds the immutable `procedures_prototype` shadow.
            if matches!(&port.socket, Socket::Input(_, name) if name == "custom_block") {
                continue;
            }
            let connected = occupant(workspace, &port.socket)
                .and_then(|id| workspace.blocks.get(id))
                .filter(|block| !block.shadow);
            if port.statement {
                if !shape.previous()
                    || connected.is_some_and(|block| {
                        first_mouth.is_some() || !tail_has_next && block.shape(definitions).next()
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
            consider_probe(
                Dock::At(port.socket.clone(), port.statement),
                target.at + port.at.to_vec2(),
                leading,
                leading,
            );
        }
        if tail.measure.outline.shape.next()
            && target.measure.outline.shape.previous()
            && *root_id == target.id
        {
            consider_probe(
                Dock::Before(target.id.clone()),
                target.at + target_notch,
                tail_offset,
                tail_offset,
            );
        }
        if target.measure.outline.shape.previous()
            && let Some((input, mouth)) = first_mouth
            && (shape.previous() || *root_id == target.id)
        {
            let dock = Dock::Surround {
                target: target.id.clone(),
                input: input.clone(),
            };
            let dest = target.at + target_notch;
            let mouth_vec = mouth.to_vec2();
            // Standard mouth-to-previous-notch snap.
            consider_probe(dock.clone(), dest, mouth_vec, mouth_vec);
            // GAP-6: When dragging a C-block directly onto a standalone stack's body
            // (where the C-block's top bar overlaps the target, placing the mouth 48 wu below),
            // allow wrapping the standalone stack into the C-block's first SUBSTACK input.
            if *root_id == target.id {
                let wrap_probe = vec2(mouth_vec.x, (mouth_vec.y - 12.0).max(0.0));
                consider_probe(dock, dest, mouth_vec, wrap_probe);
            }
        }
    }
    best
}

/// Single-script drag insertion preview overlay (O(single script) instead of rebuilding all blocks).
pub(crate) struct DragPreview {
    pub hidden_script: Option<usize>,
    pub overlay: Layout,
}

/// Lay out ONLY the affected stationary script with a temporary marker connected. The real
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
) -> Option<DragPreview> {
    let (id, at, target_block) = match &snap.dock {
        Dock::At(_, false) => return None,
        Dock::At(socket, true) => {
            let tail = drag.workspace.blocks.get(drag.workspace.stack_tail(&drag.root))?;
            if !tail.shape(definitions).next() && occupant(workspace, socket).is_some() {
                return None;
            }
            (&drag.root, snap.at, socket.parent().as_str())
        }
        Dock::Before(target) => {
            let tail = drag.workspace.stack_tail(&drag.root);
            let block = drag.layout.block(tail)?;
            (&block.id, snap.at + block.at.to_vec2(), target.as_str())
        }
        Dock::Surround { target, .. } => (&drag.root, snap.at, target.as_str()),
    };
    let width = drag.layout.block(id)?.measure.outline.size.x;
    let mut block = drag.workspace.blocks.get(id)?.clone();
    block.next = None;
    block.inputs.clear();
    let mut floating = Workspace::default();
    floating.blocks.insert(id.clone(), block);
    floating.roots.push(id.clone());
    let mut placement = snap.clone();
    placement.at = at;

    let hidden_script = layout.script_index_of(target_block);
    let mut sub_workspace = if let Some(s_idx) = hidden_script {
        workspace.single_script(&layout.scripts[s_idx].root)
    } else {
        workspace.clone()
    };
    drop(
        &mut sub_workspace,
        floating,
        id,
        at,
        Some(placement),
        layout,
        definitions,
    );
    let overlay = Layout::build_with_marker(
        ctx,
        &sub_workspace,
        definitions,
        palette,
        None,
        |block, arg| crate::toolbox::menu_options(&sub_workspace, state, block, arg),
        Some((id, width)),
    );
    Some(DragPreview {
        hidden_script,
        overlay,
    })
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
    let has_next = floating
        .blocks
        .get(&tail)
        .is_some_and(|b| b.shape(definitions).next());
    workspace.blocks.extend(floating.blocks);
    workspace.comments.extend(floating.comments);
    if !workspace.roots.iter().any(|r| r == root) {
        workspace.roots.push(root.to_owned());
    }
    let Some(root_blk) = workspace.blocks.get_mut(root) else {
        return;
    };
    root_blk.at = at;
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
                        vec2(
                            if old.measure.outline.rtl {
                                old.measure.outline.size.x - NOTCH
                            } else {
                                NOTCH
                            },
                            0.0,
                        )
                    } else {
                        vec2(
                            if old.measure.outline.rtl {
                                old.measure.outline.size.x
                            } else {
                                0.0
                            },
                            old.measure.outline.size.y / 2.0,
                        )
                    };
                    if let Some(block) = workspace.blocks.get_mut(&replaced) {
                        block.at =
                            port.map_or(old.at, |port| port - offset) + Vec2::splat(SNAP_RADIUS);
                    }
                }
            }
        }
        Dock::Before(block) => {
            if let Some(root_blk) = workspace.blocks.get_mut(root) {
                root_blk.at = snap.at;
            }
            workspace.connect(&block, &Socket::Next(tail), true, snap.at);
        }
        Dock::Surround { target, input } => {
            let parent = workspace.parent_of(target.as_str());
            workspace.connect(
                &target,
                &Socket::Input(root.to_owned(), input),
                true,
                snap.at,
            );
            if let Some(parent) = parent {
                workspace.connect(root, &parent, true, snap.at);
            } else if let Some(root_blk) = workspace.blocks.get_mut(root) {
                root_blk.at = snap.at;
            }
        }
    }
}

/// Match `BlockSvg.prototype.bumpNeighbours_` and `RenderedConnection.prototype.bumpAwayFrom_`:
/// push unconnected overlapping connections from nearby trees out of `SNAP_RADIUS`.
/// Returns `(script_idx, shift)` pairs so callers can translate scripts in-place without rebuilding.
pub(crate) fn bump_neighbours(
    workspace: &mut Workspace,
    layout: &Layout,
    definitions: &Definitions,
    target_root: &str,
) -> Vec<(usize, Vec2)> {
    use rustc_hash::{FxHashMap, FxHashSet};

    let Some(my_idx) = layout.script_index_of(target_root) else {
        return Vec::new();
    };
    let my_script = &layout.scripts[my_idx];
    let search_bounds = my_script.bounds.expand(SNAP_RADIUS * 2.0);

    // Collect only scripts within bump range via the O(1) spatial grid.
    let mut candidate_scripts: FxHashSet<usize> = FxHashSet::default();
    candidate_scripts.insert(my_idx);
    for (root_id, _) in layout.query_rect(search_bounds) {
        if let Some(idx) = layout.script_index_of(root_id) {
            candidate_scripts.insert(idx);
        }
    }
    if candidate_scripts.len() <= 1 {
        return Vec::new();
    }

    #[derive(Clone, Copy)]
    struct Conn {
        script_idx: usize,
        pos: Pos2,
        superior: bool,
        statement: bool,
        connected: bool,
    }

    let collect_script = |script_idx: usize, out: &mut Vec<Conn>| {
        let script = &layout.scripts[script_idx];
        for block in &script.blocks {
            if script_idx != my_idx && !block.bounds.intersects(search_bounds) {
                continue;
            }
            let Some(model) = workspace.blocks.get(&block.id) else {
                continue;
            };
            if model.shadow {
                continue;
            }
            let shape = model.shape(definitions);
            for port in &block.measure.ports {
                let connected = occupant(workspace, &port.socket)
                    .and_then(|id| workspace.blocks.get(id))
                    .is_some_and(|child| !child.shadow);
                out.push(Conn {
                    script_idx,
                    pos: block.at + port.at.to_vec2(),
                    superior: true,
                    statement: port.statement,
                    connected,
                });
            }
            let inferior_connected = script.root != block.id;
            if shape.previous() {
                out.push(Conn {
                    script_idx,
                    pos: block.at + vec2(NOTCH, 0.0),
                    superior: false,
                    statement: true,
                    connected: inferior_connected,
                });
            } else if shape.reporter() {
                out.push(Conn {
                    script_idx,
                    pos: block.at + vec2(0.0, block.measure.outline.size.y / 2.0),
                    superior: false,
                    statement: false,
                    connected: inferior_connected,
                });
            }
        }
    };

    let mut mine_conns = Vec::new();
    collect_script(my_idx, &mut mine_conns);
    let mut other_conns = Vec::new();
    let mut other_scripts: Vec<usize> = candidate_scripts
        .into_iter()
        .filter(|&idx| idx != my_idx)
        .collect();
    other_scripts.sort_unstable();
    for idx in other_scripts {
        collect_script(idx, &mut other_conns);
    }

    let is_movable = |ws: &Workspace, root: &str| {
        ws.blocks
            .get(root)
            .is_some_and(|b| b.attrs.get("movable").is_none_or(|v| v != "false"))
    };

    let mut shifts: FxHashMap<usize, Vec2> = FxHashMap::default();
    for mine in &mine_conns {
        for other in &other_conns {
            if mine.superior == other.superior || mine.statement != other.statement {
                continue;
            }
            if mine.connected && other.connected {
                continue;
            }
            let my_pos = mine.pos + shifts.get(&mine.script_idx).copied().unwrap_or(Vec2::ZERO);
            let other_pos =
                other.pos + shifts.get(&other.script_idx).copied().unwrap_or(Vec2::ZERO);
            if my_pos.distance(other_pos) > SNAP_RADIUS {
                continue;
            }
            let (static_idx, static_pos, inferior_idx, inferior_pos) = if mine.superior {
                (mine.script_idx, my_pos, other.script_idx, other_pos)
            } else {
                (other.script_idx, other_pos, mine.script_idx, my_pos)
            };
            let inferior_root = layout.scripts[inferior_idx].root.as_str();
            let static_root = layout.scripts[static_idx].root.as_str();
            let (moved_idx, dx, dy) = if is_movable(workspace, inferior_root) {
                (
                    inferior_idx,
                    (static_pos.x + SNAP_RADIUS) - inferior_pos.x,
                    (static_pos.y + SNAP_RADIUS) - inferior_pos.y,
                )
            } else if is_movable(workspace, static_root) {
                (
                    static_idx,
                    (inferior_pos.x + SNAP_RADIUS) - static_pos.x,
                    -((inferior_pos.y + SNAP_RADIUS) - static_pos.y),
                )
            } else {
                continue;
            };
            let delta = vec2(dx, dy);
            *shifts.entry(moved_idx).or_insert(Vec2::ZERO) += delta;
            let moved_root = layout.scripts[moved_idx].root.as_str();
            if let Some(block) = workspace.blocks.get_mut(moved_root) {
                block.at += delta;
            }
        }
    }
    shifts.into_iter().collect()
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
            |workspace| Layout::build(&ctx, workspace, &definitions, palette, None, |_, _| Vec::new());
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
                origin_at: at,
                hidden_script: None,
                click_to_drop: false,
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
            assert_eq!(marker.overlay.block("insert").unwrap().at, at);
            assert!(marker.overlay.block("after").unwrap().at.y > at.y);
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

    #[test]
    fn bumps_overlapping_unconnected_neighbours_and_reverses_for_immovable() {
        let mut workspace = Workspace::parse(
            r#"<xml>
            <block id="a" type="event_whenflagclicked" x="0" y="0"/>
            <block id="b" type="motion_movesteps" x="10" y="50"/>
            </xml>"#,
        )
        .unwrap();
        let ctx = egui::Context::default();
        let theme = rw_theme::Theme::default();
        theme.install(&ctx);
        let palette = crate::Palette::new(&theme, false, false);
        let definitions = Definitions::default();
        ctx.run_ui(Default::default(), |_| {
            let layout = Layout::build(&ctx, &workspace, &definitions, palette, None, |_, _| Vec::new());
            bump_neighbours(&mut workspace, &layout, &definitions, "b");
            // `b`'s previous notch at (10+32, 50) was within SNAP_RADIUS of `a`'s next notch at (32, 48).
            // Inferior root `b` should bump to (a_next + SNAP_RADIUS) - b_notch_offset = (48, 96).
            assert!((workspace.blocks["b"].at.x - 48.0).abs() < 0.01);
            assert!((workspace.blocks["b"].at.y - 96.0).abs() < 0.01);

            // If `b` is immovable, bumping reverses and moves `a` upward instead.
            workspace.blocks.get_mut("b").unwrap().at = pos2(10.0, 50.0);
            workspace
                .blocks
                .get_mut("b")
                .unwrap()
                .attrs
                .insert("movable".into(), "false".into());
            let layout = Layout::build(&ctx, &workspace, &definitions, palette, None, |_, _| Vec::new());
            bump_neighbours(&mut workspace, &layout, &definitions, "a");
            assert_eq!(workspace.blocks["b"].at, pos2(10.0, 50.0));
            assert!(workspace.blocks["a"].at.y < 0.0);
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn terminal_tail_stack_does_not_insert_before_non_terminal_statement() {
        let workspace = Workspace::parse(
            r#"<xml><block id="hat" type="event_whenflagclicked"><next>
            <block id="after" type="motion_movesteps"/></next></block></xml>"#,
        )
        .unwrap();
        // A two-block stack whose tail is terminal (`control_forever` has no next notch).
        let floating = Workspace::parse(
            r#"<xml><block id="head" type="motion_movesteps"><next>
            <block id="cap" type="control_forever"/></next></block></xml>"#,
        )
        .unwrap();
        let ctx = egui::Context::default();
        let theme = rw_theme::Theme::default();
        theme.install(&ctx);
        let palette = crate::Palette::new(&theme, false, false);
        let definitions = Definitions::default();
        ctx.run_ui(Default::default(), |_| {
            let ws_layout =
                Layout::build(&ctx, &workspace, &definitions, palette, None, |_, _| Vec::new());
            let drag_layout =
                Layout::build(&ctx, &floating, &definitions, palette, None, |_, _| Vec::new());
            let at = ws_layout.block("after").unwrap().at;
            let snap = find(
                &ws_layout,
                &drag_layout,
                &workspace,
                &floating,
                &definitions,
                "head",
                at,
                None,
            );
            // Must NOT insert between `hat` and `after` since `floating`'s tail is terminal.
            assert_ne!(
                snap.as_ref().map(|s| &s.dock),
                Some(&Dock::At(Socket::Next("hat".into()), true))
            );
            // When `after` is also terminal, replacing it IS allowed and uses replacement glow
            // (no insertion marker preview).
            let terminal_ws = Workspace::parse(
                r#"<xml><block id="hat" type="event_whenflagclicked"><next>
                <block id="after" type="control_forever"/></next></block></xml>"#,
            )
            .unwrap();
            let terminal_layout =
                Layout::build(&ctx, &terminal_ws, &definitions, palette, None, |_, _| Vec::new());
            let snap = find(
                &terminal_layout,
                &drag_layout,
                &terminal_ws,
                &floating,
                &definitions,
                "head",
                at,
                None,
            )
            .expect("terminal tail replaces connected terminal block");
            assert_eq!(snap.dock, Dock::At(Socket::Next("hat".into()), true));
            let drag = crate::Drag {
                root: "head".into(),
                layout: drag_layout,
                workspace: floating.clone(),
                before: None,
                offset: Vec2::ZERO,
                at,
                origin_at: at,
                hidden_script: None,
                click_to_drop: false,
                snap: None,
                preview: None,
            };
            assert!(
                preview(
                    &ctx,
                    &terminal_ws,
                    &terminal_layout,
                    &drag,
                    &snap,
                    &definitions,
                    palette,
                    &rw_core::AppState::default(),
                )
                .is_none()
            );
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn c_block_auto_wraps_standalone_stack_into_substack() {
        let workspace = Workspace::parse(
            r#"<xml><block id="standalone" type="motion_movesteps" x="100" y="100"/></xml>"#,
        )
        .unwrap();
        let floating =
            Workspace::parse(r#"<xml><block id="loop" type="control_forever"/></xml>"#).unwrap();
        let ctx = egui::Context::default();
        let theme = rw_theme::Theme::default();
        theme.install(&ctx);
        let palette = crate::Palette::new(&theme, false, false);
        let definitions = Definitions::default();
        ctx.run_ui(Default::default(), |_| {
            let ws_layout =
                Layout::build(&ctx, &workspace, &definitions, palette, None, |_, _| Vec::new());
            let drag_layout =
                Layout::build(&ctx, &floating, &definitions, palette, None, |_, _| Vec::new());
            // Drop C-block slightly above/overlapping the standalone block's top bar.
            let target_at = ws_layout.block("standalone").unwrap().at;
            let drop_at = target_at - vec2(12.0, 36.0);
            let snap = find(
                &ws_layout,
                &drag_layout,
                &workspace,
                &floating,
                &definitions,
                "loop",
                drop_at,
                None,
            )
            .expect("C-block snaps to wrap standalone stack");
            assert_eq!(
                snap.dock,
                Dock::Surround {
                    target: "standalone".into(),
                    input: "SUBSTACK".into(),
                }
            );
            let mut next = workspace.clone();
            drop(&mut next, floating.clone(), "loop", drop_at, Some(snap), &ws_layout, &definitions);
            assert_eq!(next.roots, ["loop"]);
            assert_eq!(
                next.blocks["loop"].inputs["SUBSTACK"].active.as_deref(),
                Some("standalone")
            );
        })
        .drop_without_applying_deltas();
    }
}
