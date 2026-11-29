//! Stage, sprite and monitor keyboard control.
//!
//! Stage scope is entered with `gs`, the stage node, a sprite tile or `Tab`. Inside it:
//!
//! | Key | Action |
//! | --- | --- |
//! | `h` `j` `k` `l` / arrows | move the selected sprite by 1 px (Shift 10) |
//! | `,` / `.` | rotate by 15° (Shift 1°, Ctrl 45°) |
//! | `-` / `+` | scale by 1 % (Shift 10 %, Ctrl 1 %) |
//! | `Enter` | click the sprite (hats / `when this sprite clicked`) |
//! | `i` | hand the keyboard to the project (`StageInput`, `Esc` returns) |
//!
//! Monitors are focus nodes inside the stage scope: arrows move them, Shift+arrows resize them,
//! `m` cycles the mode, `h`/`l` adjust sliders and `Enter` opens a list for editing.

use egui::{Context, Id, Rect};
use rw_bridge::Runtime;
use rw_core::AppState;
use rw_vim::{FocusKind, VimKey, VimState};

use super::focus;

const MONITOR_CACHE_ID: &str = "rw-vim-monitors";

/// One visible stage monitor, cached after the native monitor layer draws it.
///
/// The Web build draws monitors as DOM elements, so the cache stays empty there and monitor
/// nodes are reached through the keyboard pointer instead.
#[derive(Clone, Debug)]
pub struct MonitorFocus {
    pub id: String,
    pub label: String,
    pub rect: Rect,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub mode: String,
    pub opcode: String,
    pub value: serde_json::Value,
    pub slider_min: f64,
    pub slider_max: f64,
    pub is_discrete: bool,
}

impl MonitorFocus {
    pub fn is_list(&self) -> bool {
        self.mode == "list"
    }

    pub fn is_slider(&self) -> bool {
        self.mode == "slider"
    }

    pub fn focus_kind(&self) -> FocusKind {
        if self.is_slider() {
            FocusKind::Range
        } else {
            FocusKind::Custom
        }
    }

    /// `web/monitors.js:180-181` `modes()`.
    fn next_mode(&self) -> &'static str {
        if self.is_list() {
            "list"
        } else if self.opcode == "data_variable" {
            match self.mode.as_str() {
                "default" => "large",
                "large" => "slider",
                _ => "default",
            }
        } else {
            match self.mode.as_str() {
                "default" => "large",
                _ => "default",
            }
        }
    }
}

/// Store the monitor rectangles the native monitor layer just laid out.
pub fn cache_monitors(ctx: &Context, monitors: Vec<MonitorFocus>) {
    ctx.data_mut(|data| data.insert_temp(Id::unique(MONITOR_CACHE_ID), monitors));
}

/// Monitors cached by the previous native frame.
pub fn cached_monitors(ctx: &Context) -> Vec<MonitorFocus> {
    ctx.data(|data| data.get_temp::<Vec<MonitorFocus>>(Id::unique(MONITOR_CACHE_ID)))
        .unwrap_or_default()
}

/// Keys handled while the stage, a sprite tile or a monitor has focus.
pub fn dispatch_key(
    ctx: &Context,
    vim: &mut VimState,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    key: &VimKey,
) -> bool {
    // The sprite list and stage selector are pure focus surfaces.
    if matches!(
        vim.scope,
        rw_vim::Scope::SpriteList | rw_vim::Scope::StageSelector
    ) {
        if let Some(direction) = direction_for(key) {
            let scope = vim.scope;
            return focus::move_spatial_in_scope(vim, direction, scope);
        }
        return false;
    }

    let active_monitor = active_monitor_id(vim);
    if let Some(id) = active_monitor {
        return monitor_key(ctx, state, rt, &id, key, vim);
    }

    // Stage canvas focus: move/rotate/scale the selected sprite.
    if vim.scope != rw_vim::Scope::Stage {
        return false;
    }
    sprite_key(ctx, state, rt, key)
}

fn active_monitor_id(vim: &VimState) -> Option<String> {
    let id = vim.focus.active_id()?;
    match id {
        rw_vim::FocusId::Item {
            scope: rw_vim::Scope::Stage,
            key,
        } => key.strip_prefix("monitor:").map(str::to_owned),
        _ => None,
    }
}

fn direction_for(key: &VimKey) -> Option<rw_vim::Direction> {
    match key.key {
        Some(egui::Key::ArrowLeft) => Some(rw_vim::Direction::Left),
        Some(egui::Key::ArrowRight) => Some(rw_vim::Direction::Right),
        Some(egui::Key::ArrowUp) => Some(rw_vim::Direction::Up),
        Some(egui::Key::ArrowDown) => Some(rw_vim::Direction::Down),
        _ => match key.lower() {
            Some('h') => Some(rw_vim::Direction::Left),
            Some('l') => Some(rw_vim::Direction::Right),
            Some('k') => Some(rw_vim::Direction::Up),
            Some('j') => Some(rw_vim::Direction::Down),
            _ => None,
        },
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MonitorChange {
    Move,
    Resize,
    Mode,
    Value,
}

fn monitor_key(
    ctx: &Context,
    _state: &mut AppState,
    rt: &mut dyn Runtime,
    id: &str,
    key: &VimKey,
    vim: &mut VimState,
) -> bool {
    let mut monitors = cached_monitors(ctx);
    let Some(index) = monitors.iter().position(|monitor| monitor.id == id) else {
        return false;
    };
    let mut monitor = monitors[index].clone();
    let mut change = None;
    let step = if key.is_shift() { 1.0 } else { 10.0 };

    // A slider owns `h`/`l` for its value; arrows and Shift+arrows keep moving/resizing it.
    let slider_key =
        !key.is_shift() && monitor.is_slider() && matches!(key.lower(), Some('h') | Some('l'));
    if slider_key {
        let delta = if monitor.is_discrete {
            1.0
        } else {
            ((monitor.slider_max - monitor.slider_min) / 100.0).max(0.01)
        };
        let current = monitor.value.as_f64().unwrap_or(0.0);
        let next = if key.lower() == Some('h') {
            current - delta
        } else {
            current + delta
        }
        .clamp(monitor.slider_min, monitor.slider_max);
        monitor.value = serde_json::json!(next);
        change = Some(MonitorChange::Value);
    } else if let Some(direction) = direction_for(key) {
        if key.is_shift() {
            match direction {
                rw_vim::Direction::Left => monitor.width = (monitor.width - step).max(50.0),
                rw_vim::Direction::Right => monitor.width += step,
                rw_vim::Direction::Up => monitor.height = (monitor.height - step).max(19.0),
                rw_vim::Direction::Down => monitor.height += step,
            }
            monitor.width = monitor.width.round();
            monitor.height = monitor.height.round();
            change = Some(MonitorChange::Resize);
        } else {
            match direction {
                rw_vim::Direction::Left => monitor.x -= step,
                rw_vim::Direction::Right => monitor.x += step,
                rw_vim::Direction::Up => monitor.y -= step,
                rw_vim::Direction::Down => monitor.y += step,
            }
            change = Some(MonitorChange::Move);
        }
    } else {
        match key.lower() {
            Some('m') => {
                monitor.mode = monitor.next_mode().to_owned();
                change = Some(MonitorChange::Mode);
            }
            Some('e') if monitor.is_list() => {
                // List editing needs the painted list's inline editor, which the keyboard
                // pointer reaches like a mouse click.
                super::pointer::click_at(ctx, vim, monitor.rect.center());
                return true;
            }
            _ => {}
        }
    }

    let Some(change) = change else {
        return false;
    };

    monitors[index] = monitor.clone();
    cache_monitors(ctx, monitors);
    let fields = match change {
        MonitorChange::Move => serde_json::json!({
            "x": monitor.x.round(),
            "y": monitor.y.round(),
        }),
        MonitorChange::Resize => serde_json::json!({
            "width": monitor.width.round(),
            "height": monitor.height.round(),
        }),
        MonitorChange::Mode => serde_json::json!({ "mode": monitor.mode }),
        MonitorChange::Value => serde_json::json!({}),
    };
    let args = if change == MonitorChange::Value {
        let value = monitor.value.as_f64().unwrap_or(0.0);
        serde_json::json!([id, value])
    } else {
        serde_json::json!([id, fields])
    };
    let method = if change == MonitorChange::Value {
        "setStageMonitorValue"
    } else {
        "updateStageMonitor"
    };
    rt.send(raw(method, &args.to_string()));
    ctx.request_repaint();
    true
}

/// `Enter` on a monitor node: cycle the mode, or open a list for editing.
pub fn activate_monitor(
    ctx: &Context,
    vim: &mut VimState,
    _state: &mut AppState,
    rt: &mut dyn Runtime,
    key: &str,
) -> bool {
    let Some(id) = key.strip_prefix("monitor:") else {
        return false;
    };
    let Some(monitor) = cached_monitors(ctx)
        .into_iter()
        .find(|monitor| monitor.id == id)
    else {
        return false;
    };
    if monitor.is_list() {
        return super::pointer::click_at(ctx, vim, monitor.rect.center());
    }
    let mut monitors = cached_monitors(ctx);
    if let Some(entry) = monitors.iter_mut().find(|entry| entry.id == id) {
        entry.mode = entry.next_mode().to_owned();
        let mode = entry.mode.clone();
        cache_monitors(ctx, monitors);
        rt.send(raw(
            "updateStageMonitor",
            &serde_json::json!([id, { "mode": mode }]).to_string(),
        ));
        true
    } else {
        false
    }
}

fn sprite_key(_ctx: &Context, state: &mut AppState, rt: &mut dyn Runtime, key: &VimKey) -> bool {
    if let Some(direction) = direction_for(key) {
        // Default 1 px, `Shift` 10 px, `Ctrl` keeps the fine 1 px step.
        let step = if key.is_shift() { 10.0 } else { 1.0 };
        let (dx, dy) = match direction {
            rw_vim::Direction::Left => (-step, 0.0),
            rw_vim::Direction::Right => (step, 0.0),
            rw_vim::Direction::Up => (0.0, step),
            rw_vim::Direction::Down => (0.0, -step),
        };
        return move_editing_target(rt, state, dx, dy);
    }
    match key.lower() {
        Some(',') | Some('.') => {
            let step = if key.is_shift() {
                1.0
            } else if key.is_ctrl() {
                45.0
            } else {
                15.0
            };
            let delta = if key.lower() == Some(',') {
                -step
            } else {
                step
            };
            return rotate_editing_target(rt, state, delta);
        }
        Some('-') | Some('+') => {
            let step = if key.is_shift() { 10.0 } else { 1.0 };
            let delta = if key.lower() == Some('-') {
                -step
            } else {
                step
            };
            return scale_editing_target(rt, state, delta);
        }
        _ => {}
    }
    false
}

/// Click the selected sprite so hats such as `when this sprite clicked` fire.
pub fn click_stage(ctx: &Context, vim: &mut VimState, state: &AppState) {
    let Some(stage) = focus::cached_stage_rect(ctx) else {
        return;
    };
    let scale_x = stage.width() / state.custom_stage_size.width.max(1.0);
    let scale_y = stage.height() / state.custom_stage_size.height.max(1.0);
    let (x, y) = state
        .editing()
        .map(|target| (target.x, target.y))
        .unwrap_or((0.0, 0.0));
    let pos = egui::pos2(
        stage.center().x + x as f32 * scale_x,
        stage.center().y - y as f32 * scale_y,
    );
    super::pointer::click_at(ctx, vim, pos);
}

fn move_editing_target(rt: &mut dyn Runtime, state: &AppState, dx: f64, dy: f64) -> bool {
    let Some(target) = state.editing() else {
        return false;
    };
    let fields = serde_json::json!({
        "x": target.x + dx,
        "y": target.y + dy,
        "force": true,
    });
    rt.send(raw(
        "postSpriteInfo",
        &serde_json::json!([fields]).to_string(),
    ));
    true
}

fn rotate_editing_target(rt: &mut dyn Runtime, state: &AppState, delta: f64) -> bool {
    let Some(target) = state.editing() else {
        return false;
    };
    let mut direction = target.direction + delta;
    while direction > 180.0 {
        direction -= 360.0;
    }
    while direction < -179.0 {
        direction += 360.0;
    }
    let fields = serde_json::json!({ "direction": direction });
    rt.send(raw(
        "postSpriteInfo",
        &serde_json::json!([fields]).to_string(),
    ));
    true
}

fn scale_editing_target(rt: &mut dyn Runtime, state: &AppState, delta: f64) -> bool {
    let Some(target) = state.editing() else {
        return false;
    };
    let size = (target.size + delta).clamp(0.0, 1000.0);
    let fields = serde_json::json!({ "size": size });
    rt.send(raw(
        "postSpriteInfo",
        &serde_json::json!([fields]).to_string(),
    ));
    true
}

fn raw(method: &str, args_json: &str) -> rw_core::Command {
    rw_core::Command::Raw {
        method: method.into(),
        args_json: args_json.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;
    use rw_core::{Command, Event};

    #[derive(Default)]
    struct RecordingRuntime {
        commands: Vec<Command>,
    }

    impl Runtime for RecordingRuntime {
        fn send(&mut self, cmd: Command) {
            self.commands.push(cmd);
        }
        fn poll(&mut self) -> Vec<Event> {
            Vec::new()
        }
        fn set_stage_rect(&mut self, _rect: Option<[f32; 4]>) {}
    }

    fn monitor(mode: &str, opcode: &str) -> MonitorFocus {
        MonitorFocus {
            id: "var1".into(),
            label: "score".into(),
            rect: Rect::from_min_size(pos2(100.0, 100.0), egui::vec2(100.0, 24.0)),
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 24.0,
            mode: mode.into(),
            opcode: opcode.into(),
            value: serde_json::json!(5.0),
            slider_min: 0.0,
            slider_max: 100.0,
            is_discrete: false,
        }
    }

    fn key(ch: char, shift: bool) -> VimKey {
        let key = match ch {
            'h' => egui::Key::H,
            'j' => egui::Key::J,
            'k' => egui::Key::K,
            'l' => egui::Key::L,
            'm' => egui::Key::M,
            _ => egui::Key::A,
        };
        let mut modifiers = egui::Modifiers::NONE;
        modifiers.shift = shift;
        VimKey::from_key(key, modifiers, false)
    }

    fn stage_state() -> AppState {
        AppState {
            custom_stage_size: rw_core::StageSize {
                width: 480.0,
                height: 360.0,
            },
            editing_target: Some("cat".into()),
            targets: vec![rw_core::Target {
                id: "cat".into(),
                name: "Cat".into(),
                x: 0.0,
                y: 0.0,
                size: 100.0,
                direction: 90.0,
                visible: true,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn monitor_modes_cycle_like_the_context_menu() {
        assert_eq!(monitor("default", "data_variable").next_mode(), "large");
        assert_eq!(monitor("large", "data_variable").next_mode(), "slider");
        assert_eq!(monitor("slider", "data_variable").next_mode(), "default");
        assert_eq!(monitor("default", "motion_xposition").next_mode(), "large");
        assert_eq!(monitor("large", "motion_xposition").next_mode(), "default");
        assert_eq!(monitor("list", "data_listcontents").next_mode(), "list");
    }

    #[test]
    fn monitor_arrows_send_update_commands() {
        let ctx = Context::default();
        cache_monitors(&ctx, vec![monitor("default", "data_variable")]);
        let mut state = AppState::default();
        let mut rt = RecordingRuntime::default();
        let mut vim = VimState::default();
        vim.focus.register(rw_vim::FocusNode::new(
            rw_vim::FocusId::item(rw_vim::Scope::Stage, "monitor:var1"),
            Rect::from_min_size(pos2(100.0, 100.0), egui::vec2(100.0, 24.0)),
            FocusKind::Custom,
            "score",
            0,
        ));
        vim.focus
            .focus(rw_vim::FocusId::item(rw_vim::Scope::Stage, "monitor:var1"));
        vim.scope = rw_vim::Scope::Stage;

        assert!(monitor_key(
            &ctx,
            &mut state,
            &mut rt,
            "var1",
            &key('l', false),
            &mut vim
        ));
        let entries = cached_monitors(&ctx);
        assert_eq!(entries[0].x, 20.0);
        assert!(matches!(
            &rt.commands[0],
            Command::Raw { method, args_json }
                if method == "updateStageMonitor" && args_json.contains("\"x\":20")
        ));
    }

    #[test]
    fn slider_h_and_l_write_the_variable_value() {
        let ctx = Context::default();
        cache_monitors(&ctx, vec![monitor("slider", "data_variable")]);
        let mut state = AppState::default();
        let mut rt = RecordingRuntime::default();
        let mut vim = VimState::default();
        vim.focus.register(rw_vim::FocusNode::new(
            rw_vim::FocusId::item(rw_vim::Scope::Stage, "monitor:var1"),
            Rect::from_min_size(pos2(100.0, 100.0), egui::vec2(100.0, 24.0)),
            FocusKind::Range,
            "score",
            0,
        ));
        vim.focus
            .focus(rw_vim::FocusId::item(rw_vim::Scope::Stage, "monitor:var1"));
        vim.scope = rw_vim::Scope::Stage;
        assert!(monitor_key(
            &ctx,
            &mut state,
            &mut rt,
            "var1",
            &key('l', false),
            &mut vim
        ));
        assert!(matches!(
            &rt.commands[0],
            Command::Raw { method, args_json }
                if method == "setStageMonitorValue" && args_json == "[\"var1\",6.0]"
        ));
    }

    #[test]
    fn sprite_arrows_move_rotate_and_scale_the_editing_target() {
        let state = stage_state();
        let mut rt = RecordingRuntime::default();

        assert!(move_editing_target(&mut rt, &state, 10.0, 0.0));
        assert!(rotate_editing_target(&mut rt, &state, 15.0));
        assert!(scale_editing_target(&mut rt, &state, 10.0));
        assert_eq!(rt.commands.len(), 3);
        let args: Vec<&str> = rt
            .commands
            .iter()
            .filter_map(|command| match command {
                Command::Raw { method, args_json } if method == "postSpriteInfo" => {
                    Some(args_json.as_str())
                }
                _ => None,
            })
            .collect();
        assert!(args[0].contains("\"x\":10.0"));
        assert!(args[1].contains("\"direction\":105.0"));
        assert!(args[2].contains("\"size\":110.0"));
    }

    #[test]
    fn sprites_without_a_selection_do_not_panic() {
        let mut rt = RecordingRuntime::default();
        assert!(!move_editing_target(
            &mut rt,
            &AppState::default(),
            1.0,
            0.0
        ));
    }
}
