//! The `:` command dispatcher for app-shell commands.
//!
//! Domain commands (`:mk`, `:rename`, `:define`, `:format`, block text) belong to the domain
//! adapters. This module owns the commands that only the application shell can perform:
//! window/runtime control, tabs, scopes, the theme, and the Vim settings themselves.

use egui::Context;
use rw_bridge::Runtime;
use rw_core::{AppState, EditorTab, ModalKind};
use rw_vim::{Mode, Scope};

use super::{focus, message, persist_now, set_enabled};

/// Execute one `:` command line (without the leading `:`) and report through the HUD.
pub fn run(ctx: &Context, state: &mut AppState, rt: &mut dyn Runtime, line: &str) -> bool {
    let line = line.trim().trim_start_matches(':').trim();
    if line.is_empty() {
        return false;
    }
    let (name, args) = line
        .split_once(char::is_whitespace)
        .map_or((line, ""), |(name, args)| (name, args.trim()));
    ctx.request_repaint();
    match name {
        "set" => {
            set(ctx, args);
            true
        }
        "help" => {
            open_help(ctx);
            true
        }
        "q" | "quit" => {
            quit(ctx);
            true
        }
        "run" => {
            rt.send(rw_core::Command::GreenFlag);
            message(ctx, "green flag");
            true
        }
        "stop" => {
            rt.send(rw_core::Command::StopAll);
            message(ctx, "stop all");
            true
        }
        "pause" => {
            rt.send(raw("tw.pause", "[]"));
            message(ctx, "paused");
            true
        }
        "resume" => {
            rt.send(raw("tw.resume", "[]"));
            message(ctx, "resumed");
            true
        }
        "broadcast" => {
            broadcast(ctx, rt, args);
            true
        }
        "theme" => {
            theme(ctx, state, args);
            true
        }
        "addons" => {
            state.addon_settings = Some(rw_core::AddonSettingsRequest::All);
            message(ctx, "addons");
            true
        }
        "sprites" => {
            focus::focus_scope(ctx, Scope::SpriteList);
            true
        }
        "tabs" => {
            // The one explicit way to ask for the tab bar; digits still move into the pane.
            focus::focus_scope(ctx, Scope::Tabs);
            true
        }
        "menu" => {
            focus::focus_scope(ctx, Scope::MenuBar);
            true
        }
        "paint" | "costumes" => {
            state.tab = EditorTab::Costumes;
            if state
                .editing()
                .is_some_and(|target| !target.costumes.is_empty())
            {
                focus::focus_scope(ctx, Scope::Paint);
            } else {
                // An empty costume pane would be a blank editor; land on the asset list that can
                // add the first costume instead.
                focus::focus_scope(ctx, Scope::AssetList);
                message(ctx, "no costumes");
            }
            true
        }
        "sound" | "sounds" => {
            state.tab = EditorTab::Sounds;
            if state
                .editing()
                .is_some_and(|target| !target.sounds.is_empty())
            {
                focus::focus_scope(ctx, Scope::Sound);
            } else {
                focus::focus_scope(ctx, Scope::AssetList);
                message(ctx, "no sounds");
            }
            true
        }
        "assets" => {
            if state.tab == EditorTab::Code {
                state.tab = EditorTab::Costumes;
            }
            focus::focus_scope(ctx, Scope::AssetList);
            true
        }
        "blocks" => {
            state.tab = EditorTab::Code;
            focus::focus_scope(ctx, Scope::Workspace);
            true
        }
        "stage" => {
            focus::focus_scope(ctx, Scope::Stage);
            true
        }
        "settings" => {
            state.modals.open(ModalKind::Settings);
            message(ctx, "settings");
            true
        }
        "restore" | "restore-points" => {
            state.modals.open(ModalKind::RestorePoints);
            message(ctx, "restore points");
            true
        }
        "vim" => {
            set_enabled(ctx, true);
            true
        }
        "novim" => {
            set_enabled(ctx, false);
            true
        }
        _ => false,
    }
}

fn raw(method: &str, args_json: &str) -> rw_core::Command {
    rw_core::Command::Raw {
        method: method.into(),
        args_json: args_json.into(),
    }
}

fn open_help(ctx: &Context) {
    rw_vim::with_state(ctx, |state| {
        state.mode = Mode::Help;
        state.help = true;
        state.command = None;
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn quit(ctx: &Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
}

#[cfg(target_arch = "wasm32")]
fn quit(ctx: &Context) {
    message(ctx, ":q is only available in the desktop app");
}

fn broadcast(ctx: &Context, rt: &mut dyn Runtime, args: &str) {
    let name = args.trim().trim_matches(|c| c == '"' || c == '\'');
    if name.is_empty() {
        message(ctx, "usage: :broadcast <name>");
        return;
    }
    let args_json = serde_json::json!([
        "event_whenbroadcastreceived",
        { "BROADCAST_OPTION": name }
    ])
    .to_string();
    rt.send(raw("startHats", &args_json));
    message(ctx, format!("broadcast \"{name}\""));
}

fn theme(ctx: &Context, state: &mut AppState, args: &str) {
    let dark = match args {
        "dark" => true,
        "light" => false,
        "" => !matches!(ctx.theme(), egui::Theme::Dark),
        other => {
            message(ctx, format!("unknown theme: {other}"));
            return;
        }
    };
    state.gui_dark = Some(dark);
    message(ctx, if dark { "dark theme" } else { "light theme" });
}

fn set(ctx: &Context, args: &str) {
    let (name, value) = args
        .split_once('=')
        .map_or((args, ""), |(name, value)| (name.trim(), value.trim()));
    let (name, negated) = match name {
        "novim" | "no-vim" => ("vim", true),
        "nohud" => ("hud", true),
        "nowhichkey" | "nowhich-key" => ("whichkey", true),
        "nostatusline" | "nostatus-line" => ("statusline", true),
        "nopointer" | "nopointerfallback" => ("pointer", true),
        other => (other, false),
    };
    match (name, negated) {
        ("vim", false) => {
            if value.is_empty() {
                set_enabled(ctx, true);
            } else {
                set_enabled(ctx, super::parse_flag(value).unwrap_or(true));
            }
        }
        ("vim", true) => set_enabled(ctx, false),
        ("hud", _) => set_flag(ctx, negated, |settings| &mut settings.hud),
        ("whichkey", _) | ("which-key", _) => {
            set_flag(ctx, negated, |settings| &mut settings.which_key)
        }
        ("statusline", _) | ("status-line", _) => {
            set_flag(ctx, negated, |settings| &mut settings.status_line)
        }
        ("pointer", _) | ("pointerfallback", _) => {
            set_flag(ctx, negated, |settings| &mut settings.pointer_fallback)
        }
        ("scrolloff", _) => {
            let Ok(off) = value.parse::<f32>() else {
                message(ctx, "usage: :set scrolloff=0.25");
                return;
            };
            rw_vim::with_state(ctx, |state| {
                state.settings.scroll_off = off.clamp(0.0, 0.5);
            });
            persist_now(ctx);
        }
        ("navigation", _) => match value {
            "preorder" | "pre-order" | "pre" => {
                rw_vim::with_state(ctx, |state| {
                    state.settings.navigation = rw_vim::Navigation::PreOrder;
                });
                persist_now(ctx);
            }
            "stack" => {
                rw_vim::with_state(ctx, |state| {
                    state.settings.navigation = rw_vim::Navigation::Stack;
                });
                persist_now(ctx);
            }
            _ => message(ctx, "usage: :set navigation=preorder|stack"),
        },
        ("", _) => {}
        _ => message(ctx, format!("unknown option: {name}")),
    }
}

fn set_flag(ctx: &Context, negated: bool, field: fn(&mut rw_vim::VimSettings) -> &mut bool) {
    rw_vim::with_state(ctx, |state| {
        *field(&mut state.settings) = !negated;
    });
    persist_now(ctx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Id;

    fn enabled_ctx() -> Context {
        let ctx = Context::default();
        rw_vim::apply_settings(&ctx, rw_vim::VimSettings::default().with_enabled(true));
        // Never touch the real settings file from a unit test.
        ctx.data_mut(|data| {
            data.insert_temp(Id::unique(super::super::PERSIST_OFF_ID), true);
        });
        ctx
    }

    #[derive(Default)]
    struct RecordingRuntime {
        commands: Vec<rw_core::Command>,
    }

    impl Runtime for RecordingRuntime {
        fn send(&mut self, cmd: rw_core::Command) {
            self.commands.push(cmd);
        }
        fn poll(&mut self) -> Vec<rw_core::Event> {
            Vec::new()
        }
        fn set_stage_rect(&mut self, _rect: Option<[f32; 4]>) {}
    }

    #[test]
    fn runtime_commands_are_forwarded() {
        let ctx = enabled_ctx();
        let mut state = AppState::default();
        let mut rt = RecordingRuntime::default();
        run(&ctx, &mut state, &mut rt, "run");
        run(&ctx, &mut state, &mut rt, "stop");
        run(&ctx, &mut state, &mut rt, "pause");
        run(&ctx, &mut state, &mut rt, "resume");
        run(&ctx, &mut state, &mut rt, "broadcast \"wave 2\"");
        assert!(matches!(rt.commands[0], rw_core::Command::GreenFlag));
        assert!(matches!(rt.commands[1], rw_core::Command::StopAll));
        assert!(matches!(
            &rt.commands[2],
            rw_core::Command::Raw { method, .. } if method == "tw.pause"
        ));
        assert!(matches!(
            &rt.commands[3],
            rw_core::Command::Raw { method, .. } if method == "tw.resume"
        ));
        assert!(matches!(
            &rt.commands[4],
            rw_core::Command::Raw { method, args_json }
                if method == "startHats"
                    && args_json.contains("\"event_whenbroadcastreceived\"")
                    && args_json.contains("\"BROADCAST_OPTION\":\"wave 2\"")
        ));
    }

    #[test]
    fn set_vim_and_novim_toggle_the_live_state() {
        let ctx = enabled_ctx();
        let mut state = AppState::default();
        let mut rt = rw_bridge::NullRuntime::default();

        run(&ctx, &mut state, &mut rt, "set novim");
        assert!(!rw_vim::with_state(&ctx, |vim| vim.enabled));
        assert!(!rw_vim::with_state(&ctx, |vim| vim.settings.enabled));

        run(&ctx, &mut state, &mut rt, "set vim");
        assert!(rw_vim::with_state(&ctx, |vim| vim.enabled));
        assert!(rw_vim::with_state(&ctx, |vim| vim.settings.enabled));

        run(&ctx, &mut state, &mut rt, "set nohud");
        assert!(!rw_vim::with_state(&ctx, |vim| vim.settings.hud));
        run(&ctx, &mut state, &mut rt, "set hud");
        assert!(rw_vim::with_state(&ctx, |vim| vim.settings.hud));
    }

    #[test]
    fn player_pages_refuse_to_enable_vim() {
        let ctx = Context::default();
        rw_vim::apply_settings(&ctx, rw_vim::VimSettings::default());
        ctx.data_mut(|data| {
            data.insert_temp(Id::unique(super::super::FORCE_OFF_ID), true);
            data.insert_temp(Id::unique(super::super::PERSIST_OFF_ID), true);
        });
        let mut state = AppState::default();
        let mut rt = rw_bridge::NullRuntime::default();
        run(&ctx, &mut state, &mut rt, "set vim");
        assert!(!rw_vim::with_state(&ctx, |vim| vim.enabled));
        assert!(!rw_vim::with_state(&ctx, |vim| vim.settings.enabled));
    }

    #[test]
    fn scope_and_tab_commands_change_the_app_state() {
        let ctx = enabled_ctx();
        let mut state = AppState::default();
        let mut rt = rw_bridge::NullRuntime::default();

        run(&ctx, &mut state, &mut rt, "blocks");
        assert_eq!(state.tab, EditorTab::Code);
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.scope), Scope::Workspace);

        run(&ctx, &mut state, &mut rt, "assets");
        assert_eq!(state.tab, EditorTab::Costumes);
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.scope), Scope::AssetList);

        run(&ctx, &mut state, &mut rt, "theme dark");
        assert_eq!(state.gui_dark, Some(true));
        run(&ctx, &mut state, &mut rt, "theme light");
        assert_eq!(state.gui_dark, Some(false));

        state.addon_settings = None;
        run(&ctx, &mut state, &mut rt, "addons");
        assert!(matches!(
            state.addon_settings,
            Some(rw_core::AddonSettingsRequest::All)
        ));
    }

    fn project_with(costumes: usize, sounds: usize) -> AppState {
        let mut state = AppState::default();
        let mut target = rw_core::Target {
            id: "sprite1".into(),
            ..Default::default()
        };
        target
            .costumes
            .extend((0..costumes).map(|_| rw_core::Costume::default()));
        target
            .sounds
            .extend((0..sounds).map(|_| rw_core::Sound::default()));
        state.targets.push(target);
        state.editing_target = Some("sprite1".into());
        state
    }

    #[test]
    fn paint_and_sound_clear_the_previous_pane_status() {
        let ctx = enabled_ctx();
        let mut state = project_with(1, 1);
        let mut rt = rw_bridge::NullRuntime::default();
        rw_vim::with_state(&ctx, |vim| {
            vim.scope = Scope::Paint;
            vim.status = "paint: Brush 481,361".into();
        });

        run(&ctx, &mut state, &mut rt, "sound");
        assert_eq!(state.tab, EditorTab::Sounds);
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.scope), Scope::Sound);
        assert!(rw_vim::with_state(&ctx, |vim| vim.status.is_empty()));
        assert!(rw_vim::with_state(&ctx, |vim| vim.message.is_none()));
    }

    #[test]
    fn sound_without_assets_lands_on_the_asset_list_with_an_empty_state() {
        let ctx = enabled_ctx();
        let mut state = project_with(1, 0);
        let mut rt = rw_bridge::NullRuntime::default();
        run(&ctx, &mut state, &mut rt, "sound");
        assert_eq!(state.tab, EditorTab::Sounds);
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.scope), Scope::AssetList);
        assert_eq!(
            rw_vim::with_state(&ctx, |vim| vim
                .message
                .as_ref()
                .map(|message| message.text.clone())),
            Some("no sounds".into())
        );
    }

    #[test]
    fn paint_without_costumes_lands_on_the_asset_list_with_an_empty_state() {
        let ctx = enabled_ctx();
        let mut state = project_with(0, 0);
        let mut rt = rw_bridge::NullRuntime::default();
        run(&ctx, &mut state, &mut rt, "paint");
        assert_eq!(state.tab, EditorTab::Costumes);
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.scope), Scope::AssetList);
        assert_eq!(
            rw_vim::with_state(&ctx, |vim| vim
                .message
                .as_ref()
                .map(|message| message.text.clone())),
            Some("no costumes".into())
        );
    }

    #[test]
    fn pane_messages_do_not_follow_the_user_into_another_scope() {
        let ctx = enabled_ctx();
        let mut state = project_with(1, 0);
        let mut rt = rw_bridge::NullRuntime::default();
        run(&ctx, &mut state, &mut rt, "sound");
        assert!(rw_vim::with_state(&ctx, |vim| vim.message.is_some()));

        run(&ctx, &mut state, &mut rt, "blocks");
        assert_eq!(rw_vim::with_state(&ctx, |vim| vim.scope), Scope::Workspace);
        assert!(rw_vim::with_state(&ctx, |vim| vim.message.is_none()));
    }

    #[test]
    fn settings_and_restore_commands_open_their_modals() {
        let ctx = enabled_ctx();
        let mut state = AppState::default();
        let mut rt = rw_bridge::NullRuntime::default();
        assert!(run(&ctx, &mut state, &mut rt, "settings"));
        assert!(state.modals.is_open(rw_core::ModalKind::Settings));
        assert!(run(&ctx, &mut state, &mut rt, "restore-points"));
        assert!(state.modals.is_open(rw_core::ModalKind::RestorePoints));
    }

    #[test]
    fn unknown_commands_fall_through_without_a_message() {
        let ctx = enabled_ctx();
        let mut state = AppState::default();
        let mut rt = rw_bridge::NullRuntime::default();
        assert!(!run(&ctx, &mut state, &mut rt, "frobnicate"));
        let message = rw_vim::with_state(&ctx, |vim| {
            vim.message.as_ref().map(|message| message.text.clone())
        });
        assert_eq!(message, None);
        // The host's domain fallback is responsible for reporting an unknown command.
    }
}
