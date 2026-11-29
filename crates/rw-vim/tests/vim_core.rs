//! Integration tests for the `rw-vim` core: focus graph, key capture, settings, pointer and the
//! shared state helpers.
//!
//! These tests drive a real [`egui::Context`] with [`egui::RawInput`] so they exercise the same
//! event queue the editor uses, not a private copy of the logic.

use std::cell::RefCell;

use egui::{Context, Event, Key, Modifiers, Pos2, RawInput, Rect, pos2, vec2};
use rw_vim::command::{CommandKind, CommandLineState};
use rw_vim::focus::{Direction, FocusId, FocusKind, FocusNode, FocusRegistry};
use rw_vim::key::VimKey;
use rw_vim::pointer::{PointerEvent, PointerState};
use rw_vim::settings::{Navigation, VimSettings};
use rw_vim::state::{Message, Mode, Scope, VimState};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn key_event(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn key_release(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers,
    }
}

fn press(key: Key) -> Event {
    key_event(key, Modifiers::NONE)
}

fn text(value: &str) -> Event {
    Event::Text(value.to_owned())
}

/// Run one egui pass with `events` queued and call `f` while the pass is active.
fn with_input<R>(ctx: &Context, events: Vec<Event>, f: impl FnOnce(&Context) -> R) -> R {
    let output = RefCell::new(None);
    let f = RefCell::new(Some(f));
    let ctx_for_ui = ctx.clone();
    let full_output = ctx.run_ui(
        RawInput {
            events,
            ..Default::default()
        },
        |_ui| {
            if let Some(f) = f.borrow_mut().take() {
                output.replace(Some(f(&ctx_for_ui)));
            }
        },
    );
    // Nothing in these tests paints, so the font atlas delta is intentionally discarded.
    full_output.drop_without_applying_deltas();
    output
        .into_inner()
        .expect("the egui pass must invoke the closure exactly once")
}

fn drain(events: Vec<Event>, capture_all: bool, escape_only: bool) -> (Vec<VimKey>, Vec<Event>) {
    let ctx = Context::default();
    with_input(&ctx, events, |ctx| {
        let captured = rw_vim::key::drain(ctx, capture_all, escape_only);
        let remaining = ctx.input(|input| input.events.clone());
        (captured, remaining)
    })
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

fn node(key: &str, rect: Rect, order: usize) -> FocusNode {
    FocusNode::new(
        FocusId::item(Scope::SpriteList, key),
        rect,
        FocusKind::ListItem,
        key,
        order,
    )
}

fn active_key(registry: &FocusRegistry) -> Option<&str> {
    match registry.active_id()? {
        FocusId::Item { key, .. } => Some(key.as_str()),
        FocusId::Scope(_) => None,
    }
}

// ---------------------------------------------------------------------------
// Focus registry: registration order
// ---------------------------------------------------------------------------

#[test]
fn focus_registry_keeps_registration_order() {
    let mut registry = FocusRegistry::default();
    for (order, key) in ["a", "b", "c"].iter().enumerate() {
        registry.register(node(key, rect(order as f32 * 50.0, 0.0, 40.0, 20.0), order));
    }

    let order: Vec<_> = registry
        .nodes()
        .iter()
        .map(|node| node.label.as_str())
        .collect();
    assert_eq!(order, ["a", "b", "c"]);

    assert!(registry.active_id().is_none());
    assert!(registry.move_order(1));
    assert_eq!(active_key(&registry), Some("a"));
    assert!(registry.move_order(1));
    assert_eq!(active_key(&registry), Some("b"));
    assert!(registry.move_order(1));
    assert_eq!(active_key(&registry), Some("c"));
    // Wraps around.
    assert!(registry.move_order(1));
    assert_eq!(active_key(&registry), Some("a"));
    assert!(registry.move_order(-1));
    assert_eq!(active_key(&registry), Some("c"));
}

#[test]
fn focus_registry_negative_order_starts_at_last_enabled_node() {
    let mut registry = FocusRegistry::default();
    registry.register(node("a", rect(0.0, 0.0, 40.0, 20.0), 0));
    registry.register(node("b", rect(50.0, 0.0, 40.0, 20.0), 1).disabled());
    registry.register(node("c", rect(100.0, 0.0, 40.0, 20.0), 2));

    assert!(registry.move_order(-1));
    assert_eq!(active_key(&registry), Some("c"));
}

#[test]
fn focus_registry_skips_disabled_nodes_in_order() {
    let mut registry = FocusRegistry::default();
    registry.register(node("a", rect(0.0, 0.0, 40.0, 20.0), 0));
    registry.register(node("b", rect(50.0, 0.0, 40.0, 20.0), 1).disabled());
    registry.register(node("c", rect(100.0, 0.0, 40.0, 20.0), 2));

    registry.move_order(1);
    assert_eq!(active_key(&registry), Some("a"));
    registry.move_order(1);
    assert_eq!(
        active_key(&registry),
        Some("c"),
        "disabled b must be skipped"
    );
    registry.move_order(1);
    assert_eq!(active_key(&registry), Some("a"));

    // Focusing a disabled node is a no-op.
    registry.focus(FocusId::item(Scope::SpriteList, "b"));
    assert_eq!(active_key(&registry), Some("a"));
}

#[test]
fn focus_registry_first_and_validate_fall_back_to_enabled_nodes() {
    let mut registry = FocusRegistry::default();
    registry.register(node("a", rect(0.0, 0.0, 40.0, 20.0), 0).disabled());
    registry.register(node("b", rect(50.0, 0.0, 40.0, 20.0), 1));

    registry.focus_first();
    assert_eq!(active_key(&registry), Some("b"));

    // Stale active id (node disappeared) is replaced by the first enabled node.
    let mut registry = FocusRegistry::default();
    registry.register(node("a", rect(0.0, 0.0, 40.0, 20.0), 0));
    registry.register(node("b", rect(50.0, 0.0, 40.0, 20.0), 1));
    registry.focus(FocusId::item(Scope::SpriteList, "b"));
    registry.clear();
    registry.register(node("c", rect(100.0, 0.0, 40.0, 20.0), 0));
    assert!(registry.active().is_none());
    registry.validate();
    assert_eq!(active_key(&registry), Some("c"));
}

#[test]
fn focus_registry_activate_returns_the_active_id() {
    let mut registry = FocusRegistry::default();
    assert!(
        registry.activate().is_none(),
        "empty registry activates nothing"
    );

    registry.register(node("a", rect(0.0, 0.0, 40.0, 20.0), 0));
    registry.register(node("b", rect(50.0, 0.0, 40.0, 20.0), 1));
    assert_eq!(
        registry.activate(),
        Some(FocusId::item(Scope::SpriteList, "a")),
        "activate validates and falls back to the first node"
    );
    registry.focus(FocusId::item(Scope::SpriteList, "b"));
    assert_eq!(
        registry.activate(),
        Some(FocusId::item(Scope::SpriteList, "b"))
    );
}

#[test]
fn focus_registry_all_disabled_has_no_navigation() {
    let mut registry = FocusRegistry::default();
    registry.register(node("a", rect(0.0, 0.0, 40.0, 20.0), 0).disabled());
    registry.register(node("b", rect(50.0, 0.0, 40.0, 20.0), 1).disabled());

    assert!(!registry.move_order(1));
    assert!(!registry.move_order(-1));
    assert!(registry.active_id().is_none());
    assert!(registry.activate().is_none());
    assert!(!registry.move_spatial(Direction::Down));
}

// ---------------------------------------------------------------------------
// Focus registry: spatial navigation
// ---------------------------------------------------------------------------

fn grid() -> FocusRegistry {
    // 3x2 grid of 40x20 nodes. Centers: a(20,10) b(80,10) c(140,10) / d(20,70) e(80,70) f(140,70).
    let mut registry = FocusRegistry::default();
    let cells = [
        ("a", 0.0, 0.0),
        ("b", 60.0, 0.0),
        ("c", 120.0, 0.0),
        ("d", 0.0, 60.0),
        ("e", 60.0, 60.0),
        ("f", 120.0, 60.0),
    ];
    for (order, (key, x, y)) in cells.into_iter().enumerate() {
        registry.register(node(key, rect(x, y, 40.0, 20.0), order));
    }
    registry
}

#[test]
fn focus_registry_moves_spatially_in_four_directions() {
    let mut registry = grid();
    registry.focus(FocusId::item(Scope::SpriteList, "e"));

    assert!(registry.move_spatial(Direction::Up));
    assert_eq!(active_key(&registry), Some("b"));
    registry.focus(FocusId::item(Scope::SpriteList, "e"));
    assert!(registry.move_spatial(Direction::Left));
    assert_eq!(active_key(&registry), Some("d"));
    registry.focus(FocusId::item(Scope::SpriteList, "e"));
    assert!(registry.move_spatial(Direction::Right));
    assert_eq!(active_key(&registry), Some("f"));
    registry.focus(FocusId::item(Scope::SpriteList, "b"));
    assert!(registry.move_spatial(Direction::Down));
    assert_eq!(
        active_key(&registry),
        Some("e"),
        "the aligned node wins over the diagonal one"
    );
}

#[test]
fn focus_registry_spatial_navigation_stops_at_edges() {
    let mut registry = grid();
    registry.focus(FocusId::item(Scope::SpriteList, "a"));
    assert!(!registry.move_spatial(Direction::Up), "no node above a");
    assert!(!registry.move_spatial(Direction::Left), "no node left of a");
    assert_eq!(active_key(&registry), Some("a"));

    registry.focus(FocusId::item(Scope::SpriteList, "f"));
    assert!(!registry.move_spatial(Direction::Down));
    assert!(!registry.move_spatial(Direction::Right));
    assert_eq!(active_key(&registry), Some("f"));
}

#[test]
fn focus_registry_spatial_navigation_skips_disabled_neighbours() {
    // Rebuild the grid with the middle node of the bottom row disabled.
    let mut registry2 = FocusRegistry::default();
    for (order, (key, x, y)) in [
        ("a", 0.0, 0.0),
        ("b", 60.0, 0.0),
        ("c", 120.0, 0.0),
        ("d", 0.0, 60.0),
        ("e", 60.0, 60.0),
        ("f", 120.0, 60.0),
    ]
    .into_iter()
    .enumerate()
    {
        let node = node(key, rect(x, y, 40.0, 20.0), order);
        registry2.register(if key == "e" { node.disabled() } else { node });
    }
    registry2.focus(FocusId::item(Scope::SpriteList, "b"));
    assert!(registry2.move_spatial(Direction::Down));
    assert_eq!(
        active_key(&registry2),
        Some("d"),
        "the aligned disabled e is skipped; d/f tie and registration order wins"
    );
}

#[test]
fn focus_registry_spatial_navigation_without_active_falls_back_to_order() {
    let mut registry = grid();
    // `move_spatial` validates first, so the first move starts from the first enabled node (a)
    // and then performs the requested spatial step.
    assert!(registry.move_spatial(Direction::Right));
    assert_eq!(active_key(&registry), Some("b"));
    assert!(registry.move_spatial(Direction::Right));
    assert_eq!(active_key(&registry), Some("c"));
}

// ---------------------------------------------------------------------------
// Focus registry: mouse sync
// ---------------------------------------------------------------------------

#[test]
fn focus_registry_nearest_finds_the_clicked_node() {
    let mut registry = grid();
    assert_eq!(
        active_key(&registry),
        None,
        "hovering/nearest must not move focus by itself"
    );

    let hit = registry.nearest(pos2(70.0, 65.0), 0.0).unwrap();
    assert_eq!(hit.id, FocusId::item(Scope::SpriteList, "e"));

    // Clicking a node syncs the active node explicitly.
    registry.focus(hit.id.clone());
    assert_eq!(active_key(&registry), Some("e"));

    assert!(registry.nearest(pos2(500.0, 500.0), 8.0).is_none());
}

#[test]
fn focus_registry_nearest_prefers_the_closest_enabled_node() {
    let mut registry = FocusRegistry::default();
    registry.register(node("a", rect(0.0, 0.0, 40.0, 20.0), 0));
    registry.register(node("b", rect(30.0, 0.0, 40.0, 20.0), 1));
    registry.register(node("c", rect(15.0, 0.0, 40.0, 20.0), 2).disabled());

    // (40,10) is inside a, b and the expanded disabled c; b's center (50,10) is closer.
    assert_eq!(
        registry
            .nearest(pos2(40.0, 10.0), 0.0)
            .map(|node| node.label.as_str()),
        Some("b")
    );
}

#[test]
fn focus_id_and_kind_serialize_with_camel_case_names() {
    assert_eq!(
        serde_json::to_string(&FocusKind::ListItem).unwrap(),
        "\"listItem\""
    );
    assert_eq!(
        serde_json::to_string(&FocusKind::MenuItem).unwrap(),
        "\"menuItem\""
    );
    assert_eq!(
        serde_json::to_string(&Scope::SpriteList).unwrap(),
        "\"spriteList\""
    );

    let id = FocusId::item(Scope::Workspace, "abc");
    let json = serde_json::to_string(&id).unwrap();
    assert_eq!(json, "{\"item\":{\"scope\":\"workspace\",\"key\":\"abc\"}}");
    let decoded: FocusId = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, id);
    assert_eq!(decoded.scope(), Scope::Workspace);
    assert_eq!(FocusId::Scope(Scope::Modal).scope(), Scope::Modal);

    assert!(FocusKind::Text.is_text());
    assert!(!FocusKind::Text.is_range());
    assert!(FocusKind::Range.is_range());
}

// ---------------------------------------------------------------------------
// Key capture
// ---------------------------------------------------------------------------

#[test]
fn normal_mode_captures_printable_keys_and_text() {
    let (captured, remaining) = drain(
        vec![
            key_event(Key::J, Modifiers::NONE),
            text("j"),
            key_event(Key::Num1, Modifiers::NONE),
        ],
        true,
        false,
    );

    assert_eq!(captured.len(), 3);
    assert!(captured[0].is(Key::J));
    assert_eq!(captured[0].lower(), Some('j'));
    assert_eq!(captured[1].text, "j");
    assert_eq!(captured[1].char(), Some('j'));
    assert_eq!(captured[2].is_digit(), Some(1));
    assert!(
        remaining.is_empty(),
        "captured events must not leak to widgets"
    );
}

#[test]
fn normal_mode_drops_key_releases_and_keeps_app_shortcuts() {
    let (captured, remaining) = drain(
        vec![
            key_event(Key::J, Modifiers::NONE),
            key_release(Key::J, Modifiers::NONE),
            key_event(Key::S, Modifiers::COMMAND),
            key_release(Key::S, Modifiers::COMMAND),
        ],
        true,
        false,
    );

    assert_eq!(captured.len(), 1);
    assert!(captured[0].is(Key::J));
    assert_eq!(remaining.len(), 1, "Cmd+S stays in the queue");
    assert!(matches!(
        remaining[0],
        Event::Key {
            key: Key::S,
            pressed: true,
            modifiers,
            ..
        } if modifiers.command
    ));
}

#[test]
fn insert_mode_only_captures_escape() {
    let (captured, remaining) = drain(
        vec![
            key_event(Key::J, Modifiers::NONE),
            text("j"),
            key_event(Key::Escape, Modifiers::NONE),
        ],
        false,
        true,
    );

    assert_eq!(captured.len(), 1);
    assert!(captured[0].is_escape());
    assert_eq!(remaining.len(), 2);
    assert!(matches!(remaining[0], Event::Key { key: Key::J, .. }));
    assert!(matches!(&remaining[1], Event::Text(value) if value == "j"));
}

#[test]
fn ctrl_open_bracket_is_escape() {
    let (captured, remaining) = drain(
        vec![key_event(Key::OpenBracket, Modifiers::CTRL)],
        false,
        true,
    );
    assert_eq!(captured.len(), 1);
    assert!(captured[0].is_escape());
    assert!(remaining.is_empty());

    // A bare `[` is not an escape and stays available to the text widget.
    let (captured, remaining) = drain(vec![press(Key::OpenBracket)], false, true);
    assert!(captured.is_empty());
    assert_eq!(remaining.len(), 1);
}

#[test]
fn no_capture_flags_leave_every_event_untouched() {
    let events = vec![
        press(Key::J),
        text("j"),
        key_event(Key::Escape, Modifiers::NONE),
    ];
    let (captured, remaining) = drain(events.clone(), false, false);
    assert!(captured.is_empty());
    assert_eq!(remaining, events);
}

#[test]
fn normal_mode_keeps_clipboard_and_pointer_events() {
    let events = vec![
        Event::Copy,
        Event::Paste("move 10".to_owned()),
        Event::PointerMoved(pos2(12.0, 34.0)),
    ];
    let (captured, remaining) = drain(events.clone(), true, false);
    assert!(
        captured.is_empty(),
        "clipboard and pointer events are not Vim keys"
    );
    assert_eq!(
        remaining, events,
        "only key/text events may be removed from the queue"
    );
}

#[test]
fn shift_tab_is_captured_with_its_modifier() {
    let (captured, remaining) = drain(vec![key_event(Key::Tab, Modifiers::SHIFT)], true, false);
    assert_eq!(captured.len(), 1);
    assert!(captured[0].is(Key::Tab));
    assert!(captured[0].is_shift());
    assert!(!captured[0].is_ctrl());
    assert!(remaining.is_empty());
}

#[test]
fn app_shortcut_predicate_matches_the_documented_set() {
    for key in [
        Key::S,
        Key::O,
        Key::Z,
        Key::Y,
        Key::C,
        Key::X,
        Key::V,
        Key::A,
        Key::F,
    ] {
        assert!(
            rw_vim::is_app_shortcut(key, Modifiers::COMMAND),
            "{key:?} must pass through with Cmd"
        );
    }

    assert!(!rw_vim::is_app_shortcut(Key::S, Modifiers::CTRL));
    assert!(!rw_vim::is_app_shortcut(Key::S, Modifiers::NONE));
    assert!(!rw_vim::is_app_shortcut(
        Key::S,
        Modifiers::COMMAND | Modifiers::ALT
    ));
    assert!(!rw_vim::is_app_shortcut(Key::W, Modifiers::COMMAND));
    // Ctrl+R is redo, not an app shortcut.
    assert!(!rw_vim::is_app_shortcut(Key::R, Modifiers::CTRL));
}

#[test]
fn vim_key_helpers() {
    let shifted = VimKey::from_key(Key::G, Modifiers::SHIFT, false);
    assert!(shifted.is_shift());
    assert!(!shifted.is_ctrl());
    assert_eq!(shifted.lower(), Some('g'), "lower() ignores shift");
    assert!(!shifted.is_escape());

    let ctrl = VimKey::from_key(Key::R, Modifiers::CTRL, true);
    assert!(ctrl.is_ctrl());
    assert!(ctrl.repeat);
    assert_eq!(ctrl.lower(), Some('r'));

    let enter = VimKey::from_key(Key::Enter, Modifiers::NONE, false);
    assert!(enter.is_enter());
    assert_eq!(enter.char(), None);

    let ime = VimKey::from_text("日".to_owned());
    assert_eq!(ime.char(), Some('日'));
    assert_eq!(ime.lower(), Some('日'));
    assert_eq!(ime.is_digit(), None);
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

fn settings_value(settings: &VimSettings) -> serde_json::Value {
    serde_json::to_value(settings).expect("VimSettings serializes")
}

#[test]
fn settings_defaults_are_conservative() {
    let settings = VimSettings::default();
    assert!(!settings.enabled, "Vim must be off by default");
    assert_eq!(settings.start_mode, Mode::Normal);
    assert!(settings.hud);
    assert!(settings.which_key);
    assert_eq!(settings.scroll_off, 0.25);
    assert_eq!(settings.navigation, Navigation::PreOrder);
    assert!(settings.status_line);
    assert!(settings.toggle_shortcut);
    assert_eq!(settings.command_history, 100);
    assert!(settings.pointer_fallback);
}

#[test]
fn settings_json_round_trips_with_camel_case_keys() {
    let settings = VimSettings {
        enabled: true,
        start_mode: Mode::VisualLine,
        hud: false,
        which_key: false,
        scroll_off: 0.4,
        navigation: Navigation::Stack,
        status_line: false,
        toggle_shortcut: false,
        command_history: 42,
        pointer_fallback: false,
    };

    let json = settings.to_json();
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["enabled"], true);
    assert_eq!(value["startMode"], "visualLine");
    assert_eq!(value["whichKey"], false);
    assert_eq!(value["scrollOff"], 0.4);
    assert_eq!(value["navigation"], "stack");
    assert_eq!(value["statusLine"], false);
    assert_eq!(value["toggleShortcut"], false);
    assert_eq!(value["commandHistory"], 42);
    assert_eq!(value["pointerFallback"], false);

    let decoded = VimSettings::from_json(&json).expect("valid settings");
    assert_eq!(settings_value(&decoded), settings_value(&settings));
    assert_eq!(decoded.start_mode, Mode::VisualLine);
    assert_eq!(decoded.navigation, Navigation::Stack);
}

#[test]
fn settings_missing_and_unknown_fields_use_defaults() {
    let decoded =
        VimSettings::from_json(r#"{"enabled":true,"navigation":"stack","futureField":7}"#)
            .expect("unknown fields are ignored");
    assert!(decoded.enabled);
    assert_eq!(decoded.navigation, Navigation::Stack);
    assert_eq!(decoded.hud, VimSettings::default().hud);
    assert_eq!(decoded.command_history, 100);

    let decoded = VimSettings::from_json("{}").expect("empty object is valid");
    assert_eq!(
        settings_value(&decoded),
        settings_value(&VimSettings::default())
    );
}

#[test]
fn settings_reject_invalid_json_and_values() {
    assert!(VimSettings::from_json("").is_none());
    assert!(VimSettings::from_json("{").is_none());
    assert!(VimSettings::from_json(r#"{"startMode":"warp"}"#).is_none());
    assert!(VimSettings::from_json(r#"{"navigation":"diagonal"}"#).is_none());
}

#[test]
fn settings_with_enabled_is_a_builder() {
    let settings = VimSettings::default().with_enabled(true);
    assert!(settings.enabled);
    assert!(!VimSettings::default().enabled);
}

#[test]
fn navigation_and_mode_serialize_as_camel_case() {
    assert_eq!(
        serde_json::to_string(&Navigation::PreOrder).unwrap(),
        "\"preOrder\""
    );
    assert_eq!(
        serde_json::to_string(&Navigation::Stack).unwrap(),
        "\"stack\""
    );
    assert_eq!(
        serde_json::to_string(&Mode::VisualBlock).unwrap(),
        "\"visualBlock\""
    );
    assert_eq!(
        serde_json::to_string(&Mode::StageInput).unwrap(),
        "\"stageInput\""
    );
}

// ---------------------------------------------------------------------------
// Pointer state
// ---------------------------------------------------------------------------

#[test]
fn pointer_starts_hidden_and_ignores_input() {
    let mut pointer = PointerState::default();
    assert!(!pointer.visible);
    assert!(!pointer.down);
    assert_eq!(pointer.pos, Pos2::ZERO);
    assert!(pointer.pending.is_empty());

    pointer.move_by(vec2(10.0, 0.0));
    pointer.move_to(pos2(5.0, 5.0));
    pointer.press();
    pointer.release();
    assert_eq!(pointer.pos, Pos2::ZERO);
    assert!(pointer.pending.is_empty());
}

#[test]
fn pointer_enter_and_move_emit_move_events() {
    let mut pointer = PointerState::default();
    pointer.enter(pos2(100.0, 50.0));
    assert!(pointer.visible);
    assert_eq!(pointer.pos, pos2(100.0, 50.0));
    assert_eq!(pointer.pending, vec![PointerEvent::Move(pos2(100.0, 50.0))]);

    pointer.move_by(vec2(5.0, -2.0));
    assert_eq!(pointer.pos, pos2(105.0, 48.0));
    pointer.move_to(pos2(10.0, 10.0));
    assert_eq!(
        pointer.take_events(),
        vec![
            PointerEvent::Move(pos2(100.0, 50.0)),
            PointerEvent::Move(pos2(105.0, 48.0)),
            PointerEvent::Move(pos2(10.0, 10.0)),
        ]
    );
    assert!(pointer.pending.is_empty(), "take_events drains the queue");
}

#[test]
fn pointer_press_release_and_click_emit_button_events() {
    let mut pointer = PointerState::default();
    pointer.enter(pos2(20.0, 20.0));
    pointer.take_events();

    pointer.press();
    assert!(pointer.down);
    pointer.press(); // already down: ignored
    assert_eq!(
        pointer.take_events(),
        vec![PointerEvent::Button {
            pos: pos2(20.0, 20.0),
            button: egui::PointerButton::Primary,
            pressed: true,
        }]
    );

    pointer.release();
    assert!(!pointer.down);
    pointer.release(); // already up: ignored
    assert_eq!(
        pointer.take_events(),
        vec![PointerEvent::Button {
            pos: pos2(20.0, 20.0),
            button: egui::PointerButton::Primary,
            pressed: false,
        }]
    );

    pointer.click();
    assert!(!pointer.down);
    assert_eq!(pointer.take_events().len(), 2, "click is press + release");
}

#[test]
fn pointer_exit_releases_and_hides() {
    let mut pointer = PointerState::default();
    pointer.enter(pos2(1.0, 2.0));
    pointer.press();
    pointer.exit();

    assert!(!pointer.visible);
    assert!(!pointer.down);
    // `exit` releases and then clears the queue: the release is intentionally not delivered
    // because the pointer is gone.
    assert!(pointer.pending.is_empty());
}

#[test]
fn pointer_scroll_is_queued_even_when_hidden() {
    let mut pointer = PointerState::default();
    pointer.scroll(vec2(0.0, 3.0));
    assert_eq!(
        pointer.take_events(),
        vec![PointerEvent::Scroll(vec2(0.0, 3.0))]
    );
}

#[test]
fn pointer_step_follows_modifiers() {
    let mut pointer = PointerState::default();
    assert_eq!(pointer.step_for(false, false), 1.0);
    assert_eq!(pointer.step_for(true, false), 10.0);
    assert_eq!(pointer.step_for(false, true), 0.1);
    assert_eq!(pointer.step_for(true, true), 0.1, "Ctrl wins over Shift");

    pointer.step = 4.0;
    assert_eq!(pointer.step_for(false, false), 4.0);
    pointer.step = 0.25;
    assert_eq!(
        pointer.step_for(false, false),
        1.0,
        "sub-pixel steps clamp to 1px"
    );
}

// ---------------------------------------------------------------------------
// Shared state helpers and begin_frame
// ---------------------------------------------------------------------------

#[test]
fn state_round_trips_through_egui_storage() {
    let ctx = Context::default();

    let initial = rw_vim::take_state(&ctx);
    assert!(!initial.enabled);
    assert_eq!(initial.mode, Mode::Normal);
    assert_eq!(initial.scope, Scope::Editor);

    let mut state = VimState {
        enabled: true,
        mode: Mode::Visual,
        scope: Scope::Workspace,
        ..VimState::default()
    };
    state.set_message("hello");
    rw_vim::set_state(&ctx, state);

    let restored = rw_vim::take_state(&ctx);
    assert!(restored.enabled);
    assert_eq!(restored.mode, Mode::Visual);
    assert_eq!(restored.scope, Scope::Workspace);
    assert_eq!(
        restored
            .message
            .as_ref()
            .map(|message| message.text.as_str()),
        Some("hello")
    );

    // take_state removes the value; the next call returns defaults.
    assert!(!rw_vim::take_state(&ctx).enabled);
}

#[test]
fn with_state_mutates_in_place() {
    let ctx = Context::default();
    rw_vim::with_state(&ctx, |state| {
        state.mode = Mode::Insert;
        state.count = Some(3);
    });
    let state = rw_vim::take_state(&ctx);
    assert_eq!(state.mode, Mode::Insert);
    assert_eq!(state.count, Some(3));
}

#[test]
fn begin_frame_captures_normal_keys_and_publishes_capture() {
    let ctx = Context::default();
    rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));

    assert!(!rw_vim::is_capturing(&ctx));
    let remaining = with_input(&ctx, vec![press(Key::J)], |ctx| {
        rw_vim::begin_frame(ctx);
        assert!(rw_vim::is_capturing(ctx));
        ctx.input(|input| input.events.clone())
    });

    let state = rw_vim::take_state(&ctx);
    assert!(state.enabled);
    assert!(state.capturing);
    assert_eq!(state.keys.len(), 1);
    assert!(state.keys[0].is(Key::J));
    assert!(remaining.is_empty());
}

#[test]
fn begin_frame_leaves_events_alone_when_disabled() {
    let ctx = Context::default();
    rw_vim::apply_settings(&ctx, VimSettings::default());

    let remaining = with_input(&ctx, vec![press(Key::J), text("j")], |ctx| {
        rw_vim::begin_frame(ctx);
        assert!(!rw_vim::is_capturing(ctx));
        ctx.input(|input| input.events.clone())
    });

    let state = rw_vim::take_state(&ctx);
    assert!(!state.enabled);
    assert!(!state.capturing);
    assert!(state.keys.is_empty());
    assert_eq!(remaining.len(), 2);
}

#[test]
fn begin_frame_stage_input_releases_the_keyboard() {
    let ctx = Context::default();
    rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
    rw_vim::with_state(&ctx, |state| state.mode = Mode::StageInput);

    let remaining = with_input(&ctx, vec![press(Key::J)], |ctx| {
        rw_vim::begin_frame(ctx);
        assert!(!rw_vim::is_capturing(ctx));
        ctx.input(|input| input.events.clone())
    });

    let state = rw_vim::take_state(&ctx);
    assert_eq!(state.mode, Mode::StageInput);
    assert!(state.keys.is_empty());
    assert_eq!(remaining.len(), 1, "the project receives the key");
}

#[test]
fn escape_leaves_insert_mode_and_surrenders_the_text_focus() {
    let ctx = Context::default();
    rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
    let edit_id = egui::Id::unique("vim-test-insert");
    rw_vim::with_state(&ctx, |state| {
        state.mode = Mode::Insert;
        state.insert_focus = Some(edit_id);
    });
    ctx.memory_mut(|memory| memory.request_focus(edit_id));

    with_input(&ctx, vec![press(Key::Escape)], |ctx| {
        rw_vim::begin_frame(ctx);
        assert!(!rw_vim::is_capturing(ctx));
        assert_eq!(ctx.memory(|memory| memory.focused()), None);
    });

    let state = rw_vim::take_state(&ctx);
    assert_eq!(state.mode, Mode::Normal);
    assert!(state.insert_focus.is_none());
    assert!(
        state.keys.is_empty(),
        "Escape is consumed by the mode change"
    );
}

#[test]
fn escape_cancels_the_command_line() {
    let ctx = Context::default();
    rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
    rw_vim::open_command(&ctx);
    rw_vim::with_state(&ctx, |state| state.search_text = "move".into());

    with_input(&ctx, vec![press(Key::Escape)], |ctx| {
        rw_vim::begin_frame(ctx);
        assert!(!rw_vim::is_capturing(ctx), "Command only captures Escape");
    });

    let state = rw_vim::take_state(&ctx);
    assert_eq!(state.mode, Mode::Normal);
    assert!(state.command.is_none());
    assert!(state.search_text.is_empty());
}

#[test]
fn escape_leaves_pointer_and_help_modes() {
    let ctx = Context::default();
    rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));

    rw_vim::with_state(&ctx, |state| {
        state.mode = Mode::Pointer;
        state.pointer.visible = true;
    });
    with_input(&ctx, vec![press(Key::Escape)], |ctx| {
        rw_vim::begin_frame(ctx)
    });
    assert_eq!(rw_vim::with_state(&ctx, |state| state.mode), Mode::Normal);
    assert!(!rw_vim::with_state(&ctx, |state| state.pointer.visible));

    rw_vim::open_help(&ctx);
    with_input(&ctx, vec![press(Key::Escape)], |ctx| {
        rw_vim::begin_frame(ctx)
    });
    assert_eq!(rw_vim::with_state(&ctx, |state| state.mode), Mode::Normal);
    assert!(!rw_vim::with_state(&ctx, |state| state.help));
}

#[test]
fn ctrl_alt_v_disables_vim() {
    let ctx = Context::default();
    rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));

    let toggle = vec![key_event(Key::V, Modifiers::CTRL | Modifiers::ALT)];
    with_input(&ctx, toggle, rw_vim::begin_frame);

    let state = rw_vim::take_state(&ctx);
    assert!(!state.enabled);
    assert!(!state.settings.enabled);
    assert_eq!(state.mode, Mode::Normal);
    assert_eq!(
        state.message.as_ref().map(|message| message.text.as_str()),
        Some("Vim disabled")
    );
    assert!(!rw_vim::is_capturing(&ctx));
}

#[test]
fn disabling_vim_resets_transient_overlays() {
    let ctx = Context::default();
    rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
    rw_vim::with_state(&ctx, |state| {
        state.mode = Mode::Help;
        state.help = true;
        state.pointer.visible = true;
        state.command = Some(CommandLineState::new(CommandKind::Command));
    });

    rw_vim::set_enabled(&ctx, false);
    let state = rw_vim::take_state(&ctx);
    assert!(!state.enabled);
    assert_eq!(state.mode, Mode::Normal);
    assert!(state.command.is_none());
    assert!(!state.help);
    assert!(!state.pointer.visible);
}

#[test]
fn set_enabled_and_apply_settings_update_the_shared_state() {
    let ctx = Context::default();
    rw_vim::set_enabled(&ctx, true);
    let state = rw_vim::take_state(&ctx);
    assert!(state.enabled);
    assert!(state.settings.enabled);

    rw_vim::apply_settings(
        &ctx,
        VimSettings {
            enabled: false,
            navigation: Navigation::Stack,
            ..VimSettings::default()
        },
    );
    let state = rw_vim::take_state(&ctx);
    assert!(!state.enabled);
    assert_eq!(state.settings.navigation, Navigation::Stack);
}

#[test]
fn scope_stack_pushes_and_pops() {
    let ctx = Context::default();
    rw_vim::set_scope(&ctx, Scope::Workspace);
    assert_eq!(
        rw_vim::with_state(&ctx, |state| state.scope),
        Scope::Workspace
    );

    rw_vim::set_scope(&ctx, Scope::SpriteList);
    let (scope, stack) = rw_vim::with_state(&ctx, |state| (state.scope, state.scope_stack.clone()));
    assert_eq!(scope, Scope::SpriteList);
    assert_eq!(stack, vec![Scope::Editor, Scope::Workspace]);

    assert_eq!(rw_vim::pop_scope(&ctx), Scope::Workspace);
    assert_eq!(rw_vim::pop_scope(&ctx), Scope::Editor);
    assert_eq!(
        rw_vim::pop_scope(&ctx),
        Scope::Editor,
        "popping an empty stack falls back to Editor"
    );

    // Setting the same scope again must not grow the stack.
    rw_vim::set_scope(&ctx, Scope::Tabs);
    rw_vim::set_scope(&ctx, Scope::Tabs);
    assert_eq!(
        rw_vim::with_state(&ctx, |state| state.scope_stack.clone()),
        vec![Scope::Editor]
    );
}

#[test]
fn open_command_search_and_help_set_the_mode() {
    let ctx = Context::default();

    rw_vim::open_command(&ctx);
    let (mode, kind, focus) = rw_vim::with_state(&ctx, |state| {
        let command = state.command.as_ref().expect("command line state");
        (state.mode, command.kind, command.request_focus)
    });
    assert_eq!(mode, Mode::Command);
    assert_eq!(kind, CommandKind::Command);
    assert!(focus);
    assert_eq!(
        rw_vim::with_state(&ctx, |state| state
            .command
            .as_ref()
            .map(|line| line.text.clone())),
        Some(String::new())
    );

    rw_vim::open_search(&ctx, true);
    let (mode, backwards, kind) = rw_vim::with_state(&ctx, |state| {
        (
            state.mode,
            state.search_backwards,
            state.command.as_ref().map(|command| command.kind),
        )
    });
    assert_eq!(mode, Mode::Search);
    assert!(backwards);
    assert_eq!(kind, Some(CommandKind::Search));

    rw_vim::open_help(&ctx);
    let (mode, help) = rw_vim::with_state(&ctx, |state| (state.mode, state.help));
    assert_eq!(mode, Mode::Help);
    assert!(help);
}

#[test]
fn command_line_history_walks_backwards_and_forwards() {
    let mut command = CommandLineState::new(CommandKind::Command);
    assert_eq!(command.prompt(), ":");
    assert_eq!(CommandLineState::new(CommandKind::Search).prompt(), "/");
    assert_eq!(CommandLineState::new(CommandKind::Help).prompt(), ":help ");

    command.previous_history();
    assert_eq!(command.text, "", "empty history is a no-op");

    command.history = vec!["help".into(), "set novim".into()];
    command.previous_history();
    assert_eq!(command.text, "set novim");
    assert_eq!(command.history_index, Some(1));
    command.previous_history();
    assert_eq!(command.text, "help");
    assert_eq!(command.history_index, Some(0));
    command.previous_history();
    assert_eq!(command.text, "help", "clamps at the oldest entry");
    command.next_history();
    assert_eq!(command.text, "set novim");
    command.next_history();
    assert_eq!(command.text, "", "past the newest entry clears the line");
    assert_eq!(command.history_index, None);
}

#[test]
fn mode_and_scope_labels_and_predicates() {
    let cases = [
        (Mode::Normal, "NORMAL"),
        (Mode::Insert, "INSERT"),
        (Mode::Visual, "VISUAL"),
        (Mode::VisualLine, "V-LINE"),
        (Mode::VisualBlock, "V-BLOCK"),
        (Mode::Command, "COMMAND"),
        (Mode::Search, "SEARCH"),
        (Mode::Help, "HELP"),
        (Mode::Pointer, "POINTER"),
        (Mode::StageInput, "STAGE"),
    ];
    for (mode, label) in cases {
        assert_eq!(mode.label(), label);
    }
    assert!(Mode::Visual.is_visual());
    assert!(Mode::VisualLine.is_visual());
    assert!(Mode::VisualBlock.is_visual());
    assert!(!Mode::Normal.is_visual());

    assert_eq!(Scope::Editor.label(), "editor");
    assert_eq!(Scope::SpriteList.label(), "sprites");
    assert_eq!(Scope::StageSelector.label(), "backdrops");
    assert_eq!(Scope::CommandLine.label(), "command");
}

#[test]
fn state_count_helpers_consume_the_count() {
    let mut state = VimState {
        count: Some(4),
        ..VimState::default()
    };
    assert_eq!(state.take_count(), Some(4));
    assert_eq!(state.take_count(), None);

    state.count = Some(3);
    assert_eq!(state.count_or(1), 3);
    assert_eq!(state.count_or(1), 1);

    state.count = Some(2);
    state.pending = "d".into();
    state.clear_pending();
    assert_eq!(state.pending, "");
    assert_eq!(state.count, None);
}

#[test]
fn timed_messages_expire() {
    let message = Message::timed("saved", 2.0, 10.0);
    assert!(message.visible(10.0));
    assert!(message.visible(12.0));
    assert!(!message.visible(12.001));

    let message = Message::new("persistent");
    assert!(message.visible(f64::MAX));
}

#[test]
fn help_table_covers_the_documented_keys() {
    let keys: Vec<_> = rw_vim::hud::help_rows()
        .iter()
        .map(|row| row.keys)
        .collect();
    for expected in [
        "j / k",
        "x / dd",
        "u / Ctrl+r",
        ":help",
        ":set vim / novim",
        "gt / gT",
        "Esc",
    ] {
        assert!(
            keys.contains(&expected),
            "help table is missing {expected:?}"
        );
    }
}

#[test]
fn show_is_a_noop_without_the_ui_pass_when_disabled() {
    let ctx = Context::default();
    let theme = rw_theme::Theme::default();
    let mut events = None;
    let output = ctx.run_ui(RawInput::default(), |ui| {
        events = Some(rw_vim::show(ui.ctx(), &theme));
    });
    output.drop_without_applying_deltas();
    assert_eq!(events, Some(Vec::new()));
}

#[test]
fn show_draws_the_hud_without_panicking_when_enabled() {
    let ctx = Context::default();
    rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
    let theme = rw_theme::Theme::default();
    let mut events = None;
    let output = ctx.run_ui(RawInput::default(), |ui| {
        rw_vim::begin_frame(ui.ctx());
        events = Some(rw_vim::show(ui.ctx(), &theme));
    });
    output.drop_without_applying_deltas();
    assert_eq!(events, Some(Vec::new()));
}
