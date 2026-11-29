//! Keyboard pointer: `Enter` click, `Space` press/release and modal pointer movement.
//!
//! The app queues [`rw_vim::PointerEvent`]s while drawing. eframe calls
//! [`raw_input_hook`](super::raw_input_hook) before the next pass, which appends synthetic
//! `egui::Event::PointerMoved` / `PointerButton` events. That is what makes `Enter` and `Space`
//! work on custom-painted rectangles that never created an egui widget.

use egui::{Context, Event, Key, Modifiers, Pos2, RawInput, Vec2};
use rw_core::AppState;
use rw_vim::{PointerEvent, VimState};

#[cfg(target_arch = "wasm32")]
use super::focus;
#[cfg(test)]
use egui::PointerButton;
/// eframe `raw_input_hook`: stage input escape handling plus pointer event injection.
pub fn raw_input_hook(ctx: &Context, raw_input: &mut RawInput) {
    handle_stage_input_escape(ctx, raw_input);
    inject(ctx, raw_input);
}

/// While `StageInput` is active the project owns the keyboard. `Esc` (and `Ctrl+[`) leaves the
/// mode before egui or the native host sees the key, so it does not leak into the project on the
/// native build.
pub fn handle_stage_input_escape(ctx: &Context, raw_input: &mut RawInput) {
    let stage_input = rw_vim::with_state(ctx, |state| {
        state.enabled && state.mode == rw_vim::Mode::StageInput
    });
    if !stage_input {
        return;
    }
    let escape = raw_input.events.iter().any(|event| match event {
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => *key == Key::Escape || (modifiers.ctrl && *key == Key::OpenBracket),
        _ => false,
    });
    if !escape {
        return;
    }
    raw_input.events.retain(|event| match event {
        Event::Key {
            key: Key::Escape, ..
        } => false,
        Event::Key {
            key: Key::OpenBracket,
            modifiers,
            ..
        } => !modifiers.ctrl,
        _ => true,
    });
    rw_vim::with_state(ctx, |state| {
        state.mode = rw_vim::Mode::Normal;
        state.set_message("Vim normal mode");
    });
    ctx.request_repaint();
}

/// Drain the pointer events queued during the previous frame into synthetic egui events.
pub fn inject(ctx: &Context, raw_input: &mut RawInput) {
    let mut vim = rw_vim::take_state(ctx);
    let events = if vim.enabled {
        vim.pointer.take_events()
    } else {
        vim.pointer.pending.clear();
        Vec::new()
    };
    rw_vim::set_state(ctx, vim);

    if events.is_empty() {
        return;
    }

    #[cfg(target_arch = "wasm32")]
    let stage_rect = focus::cached_stage_rect(ctx);

    for event in events {
        #[cfg(target_arch = "wasm32")]
        if let Some(stage) = stage_rect {
            let forwarded = match &event {
                PointerEvent::Move(pos) if stage.contains(*pos) => Some((*pos, "move")),
                PointerEvent::Button {
                    pos, pressed: true, ..
                } if stage.contains(*pos) => Some((*pos, "down")),
                PointerEvent::Button {
                    pos,
                    pressed: false,
                    ..
                } if stage.contains(*pos) => Some((*pos, "up")),
                _ => None,
            };
            if let Some((pos, action)) = forwarded {
                // The stage canvas is a DOM element below the egui canvas, so egui events alone
                // can never reach the project on the Web build.
                send_vim_pointer(pos, action);
            }
        }

        match event {
            PointerEvent::Move(pos) => raw_input.events.push(Event::PointerMoved(pos)),
            PointerEvent::Button {
                pos,
                button,
                pressed,
            } => raw_input.events.push(Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            }),
            PointerEvent::Scroll(delta) => raw_input.events.push(Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            }),
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn send_vim_pointer(pos: Pos2, action: &str) {
    use wasm_bindgen::{JsCast, JsValue};
    let Some(window) = web_sys::window() else {
        return;
    };
    let Ok(host) = js_sys::Reflect::get(&window, &JsValue::from_str("rustwarpHost")) else {
        return;
    };
    if host.is_undefined() {
        return;
    }
    let Ok(send) = js_sys::Reflect::get(&host, &JsValue::from_str("send")) else {
        return;
    };
    let Ok(send) = send.dyn_into::<js_sys::Function>() else {
        return;
    };
    let args = serde_json::json!([pos.x, pos.y, action]).to_string();
    let json = serde_json::json!({
        "type": "raw",
        "method": "vimPointer",
        "args_json": args,
    })
    .to_string();
    let _ = send.call1(&host, &JsValue::from_str(&json));
}

/// `Enter` on the focused node: place the pointer at its center and click.
pub fn click_at(ctx: &Context, vim: &mut VimState, pos: Pos2) -> bool {
    let _ = ctx;
    vim.pointer.enter(pos);
    vim.pointer.click();
    true
}

/// `Space` on the focused node: begin or finish a drag at its center.
pub fn press_active(ctx: &Context, vim: &mut VimState) -> bool {
    let Some(rect) = vim.focus.active().map(|node| node.rect) else {
        return false;
    };
    let pos = rect.center();
    if !vim.pointer.visible {
        vim.pointer.enter(pos);
    }
    if vim.pointer.down {
        vim.pointer.release();
    } else {
        vim.pointer.press();
    }
    let _ = ctx;
    true
}

/// Pointer-mode key handling. Returns whether a key was consumed.
pub fn dispatch(
    ctx: &Context,
    vim: &mut VimState,
    keys: &[rw_vim::VimKey],
    _state: &mut AppState,
) -> bool {
    let mut handled = false;
    for key in keys {
        let step = vim.pointer.step_for(key.is_shift(), key.is_ctrl());
        let delta = match key.key {
            Some(Key::ArrowLeft) => Some(Vec2::new(-step, 0.0)),
            Some(Key::ArrowRight) => Some(Vec2::new(step, 0.0)),
            Some(Key::ArrowUp) => Some(Vec2::new(0.0, -step)),
            Some(Key::ArrowDown) => Some(Vec2::new(0.0, step)),
            _ => match key.lower() {
                Some('h') => Some(Vec2::new(-step, 0.0)),
                Some('l') => Some(Vec2::new(step, 0.0)),
                Some('k') => Some(Vec2::new(0.0, -step)),
                Some('j') => Some(Vec2::new(0.0, step)),
                _ => None,
            },
        };
        if let Some(delta) = delta {
            vim.pointer.move_by(delta);
            handled = true;
            continue;
        }
        match key.key {
            Some(Key::Enter) => {
                vim.pointer.click();
                handled = true;
            }
            Some(Key::Space) => {
                if vim.pointer.down {
                    vim.pointer.release();
                } else {
                    vim.pointer.press();
                }
                handled = true;
            }
            _ => {}
        }
    }
    if handled {
        ctx.request_repaint();
    }
    handled
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;
    use rw_vim::VimSettings;

    fn enabled_ctx() -> Context {
        let ctx = Context::default();
        rw_vim::apply_settings(&ctx, VimSettings::default().with_enabled(true));
        ctx
    }

    #[test]
    fn queued_pointer_events_become_synthetic_egui_events() {
        let ctx = enabled_ctx();
        rw_vim::with_state(&ctx, |state| {
            state.pointer.enter(pos2(10.0, 20.0));
            state.pointer.click();
        });
        let mut raw = RawInput::default();
        inject(&ctx, &mut raw);
        assert_eq!(raw.events.len(), 3, "{:?}", raw.events);
        assert!(matches!(&raw.events[0], Event::PointerMoved(p) if *p == pos2(10.0, 20.0)));
        assert!(matches!(
            &raw.events[1],
            Event::PointerButton {
                pressed: true,
                pos,
                button: PointerButton::Primary,
                ..
            } if *pos == pos2(10.0, 20.0)
        ));
        assert!(matches!(
            &raw.events[2],
            Event::PointerButton { pressed: false, .. }
        ));

        // The queue is drained: the next frame injects nothing.
        let mut next = RawInput::default();
        inject(&ctx, &mut next);
        assert!(next.events.is_empty());
    }

    #[test]
    fn enter_on_a_focus_node_clicks_at_its_center() {
        let ctx = enabled_ctx();
        let mut vim = rw_vim::with_state(&ctx, |state| {
            state.focus.register(rw_vim::FocusNode::new(
                rw_vim::FocusId::item(rw_vim::Scope::Tabs, "tab:0"),
                egui::Rect::from_min_size(pos2(0.0, 10.0), egui::vec2(40.0, 20.0)),
                rw_vim::FocusKind::Tab,
                "Code",
                0,
            ));
            state.focus.focus_first();
            state.clone()
        });
        assert!(press_active(&ctx, &mut vim));
        assert!(vim.pointer.down);
        let pending = vim.pointer.take_events();
        assert!(matches!(pending.first(), Some(PointerEvent::Move(p)) if *p == pos2(20.0, 20.0)));
        assert!(matches!(
            pending.last(),
            Some(PointerEvent::Button { pressed: true, .. })
        ));
        assert!(press_active(&ctx, &mut vim));
        assert!(!vim.pointer.down);
    }

    #[test]
    fn stage_input_escape_is_removed_before_egui_sees_it() {
        let ctx = enabled_ctx();
        rw_vim::with_state(&ctx, |state| state.mode = rw_vim::Mode::StageInput);
        let mut raw = RawInput::default();
        raw.events.push(Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        raw.events.push(Event::Text("a".into()));
        handle_stage_input_escape(&ctx, &mut raw);
        assert_eq!(raw.events.len(), 1);
        assert!(matches!(&raw.events[0], Event::Text(text) if text == "a"));
        assert_eq!(
            rw_vim::with_state(&ctx, |state| state.mode),
            rw_vim::Mode::Normal
        );
    }
}
