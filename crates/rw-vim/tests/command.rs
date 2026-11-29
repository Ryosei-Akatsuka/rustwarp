use egui::{Context, Event, Key, Modifiers, RawInput};
use rw_theme::Theme;
use rw_vim::{CommandEvent, CommandKind, CommandLineState, Mode, VimState, command};

fn enter_event() -> Event {
    Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn enter_submits_the_command_line_without_relying_on_widget_focus() {
    let ctx = Context::default();
    let mut input = RawInput::default();
    input.events.push(enter_event());
    let mut submitted = None;
    let mut output = ctx.run_ui(input, |ui| {
        let mut state = VimState {
            enabled: true,
            mode: Mode::Command,
            command: Some(CommandLineState::new(CommandKind::Command)),
            ..Default::default()
        };
        state.command.as_mut().unwrap().text = "help".into();
        if let Some(CommandEvent::Submit(text)) =
            command::show(ui.ctx(), &mut state, &Theme::default())
        {
            submitted = Some(text);
        }
        assert_eq!(state.mode, Mode::Normal);
        assert!(state.command.is_none());
    });
    output.textures_delta.clear();
    assert_eq!(submitted.as_deref(), Some("help"));
}

#[test]
fn escape_is_left_to_begin_frame() {
    let ctx = Context::default();
    let mut input = RawInput::default();
    input.events.push(Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    let mut output = ctx.run_ui(input, |ui| {
        let mut state = VimState {
            enabled: true,
            mode: Mode::Command,
            command: Some(CommandLineState::new(CommandKind::Command)),
            ..Default::default()
        };
        // The core `begin_frame` normally removes Esc before this runs; if it is still present,
        // the command line must not submit a command.
        let event = command::show(ui.ctx(), &mut state, &Theme::default());
        assert!(event.is_none());
    });
    output.textures_delta.clear();
}
