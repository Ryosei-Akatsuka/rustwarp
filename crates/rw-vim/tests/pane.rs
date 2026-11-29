use egui::{Context, Rect, pos2, vec2};
use rw_vim::{
    Direction, FocusId, FocusKind, FocusNode, Scope, VimState, focus_scope, move_scope,
    register_focus, register_scope, set_state, with_focus,
};

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

fn item(scope: Scope, key: &str, rect: Rect) -> FocusNode {
    FocusNode::new(FocusId::item(scope, key), rect, FocusKind::Button, key, 0)
}

#[test]
fn focus_scope_selects_the_first_item_in_a_pane() {
    let ctx = Context::default();
    set_state(
        &ctx,
        VimState {
            enabled: true,
            ..Default::default()
        },
    );
    register_scope(&ctx, Scope::Workspace, rect(400.0, 100.0, 600.0, 500.0));
    register_scope(&ctx, Scope::MenuBar, rect(0.0, 0.0, 1280.0, 48.0));
    register_focus(
        &ctx,
        item(Scope::MenuBar, "file", rect(10.0, 10.0, 40.0, 28.0)),
    );
    register_focus(
        &ctx,
        item(Scope::Workspace, "block:1", rect(450.0, 150.0, 100.0, 40.0)),
    );

    assert!(focus_scope(&ctx, Scope::Workspace));
    let active = with_focus(&ctx, |focus| focus.active_id().cloned());
    assert_eq!(active, Some(FocusId::item(Scope::Workspace, "block:1")));
}

#[test]
fn move_scope_uses_registered_pane_rectangles() {
    let ctx = Context::default();
    set_state(
        &ctx,
        VimState {
            enabled: true,
            ..Default::default()
        },
    );
    register_scope(&ctx, Scope::MenuBar, rect(0.0, 0.0, 1280.0, 48.0));
    register_scope(&ctx, Scope::Workspace, rect(0.0, 92.0, 782.0, 592.0));
    register_scope(&ctx, Scope::AssetList, rect(782.0, 92.0, 498.0, 300.0));
    register_focus(
        &ctx,
        item(Scope::Workspace, "block:1", rect(100.0, 150.0, 80.0, 40.0)),
    );
    register_focus(
        &ctx,
        item(
            Scope::AssetList,
            "costume:1",
            rect(900.0, 150.0, 80.0, 40.0),
        ),
    );

    assert!(focus_scope(&ctx, Scope::Workspace));
    assert!(move_scope(&ctx, Direction::Right));
    let active = with_focus(&ctx, |focus| focus.active_id().cloned());
    assert_eq!(active, Some(FocusId::item(Scope::AssetList, "costume:1")));

    assert!(move_scope(&ctx, Direction::Left));
    let active = with_focus(&ctx, |focus| focus.active_id().cloned());
    assert_eq!(active, Some(FocusId::item(Scope::Workspace, "block:1")));
}

#[test]
fn cycle_scope_wraps_and_skips_missing_panes() {
    let ctx = Context::default();
    set_state(
        &ctx,
        VimState {
            enabled: true,
            ..Default::default()
        },
    );
    // Only two panes exist; the cycle must skip every empty pane and wrap.
    register_scope(&ctx, Scope::MenuBar, rect(0.0, 0.0, 1280.0, 48.0));
    register_scope(&ctx, Scope::Workspace, rect(0.0, 92.0, 782.0, 592.0));
    register_focus(
        &ctx,
        item(Scope::MenuBar, "file", rect(10.0, 10.0, 40.0, 28.0)),
    );
    register_focus(
        &ctx,
        item(Scope::Workspace, "block:1", rect(100.0, 150.0, 80.0, 40.0)),
    );

    assert!(focus_scope(&ctx, Scope::Workspace));
    assert!(rw_vim::cycle_scope(&ctx, 1));
    let active = with_focus(&ctx, |focus| focus.active_id().cloned());
    assert_eq!(active, Some(FocusId::item(Scope::MenuBar, "file")));
    assert!(rw_vim::cycle_scope(&ctx, 1));
    let active = with_focus(&ctx, |focus| focus.active_id().cloned());
    assert_eq!(active, Some(FocusId::item(Scope::Workspace, "block:1")));
}
