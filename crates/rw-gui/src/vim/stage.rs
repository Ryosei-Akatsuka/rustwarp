//! Stage header adapter: green flag, stop, stage size and fullscreen.
//!
//! Controls register `stage:{name}` nodes from `stage_header.rs` / `controls.rs`. `Enter` on a
//! focused control activates it (the button code runs its normal click path); the shortcuts here
//! act on the stage regardless of which control has the ring.

use egui::Context;
use rw_bridge::Runtime;
use rw_core::{AppState, Command, StageSizeMode};
use rw_vim::{Scope, VimKey, VimState};

use super::focused_key;

pub(crate) fn handle_key(
    ctx: &Context,
    vim: &mut VimState,
    app: &mut AppState,
    rt: &mut dyn Runtime,
    key: &VimKey,
) -> bool {
    let focused = focused_key(vim, Scope::StageHeader).unwrap_or("");

    match key.char() {
        Some('1') if !key.modifiers.ctrl => {
            app.stage_size = StageSizeMode::Small;
            vim.status = "small stage".to_owned();
            ctx.request_repaint();
            true
        }
        Some('2') if !key.modifiers.ctrl => {
            app.stage_size = StageSizeMode::Large;
            vim.status = "large stage".to_owned();
            ctx.request_repaint();
            true
        }
        Some('3') if !key.modifiers.ctrl => {
            app.stage_size = StageSizeMode::Full;
            vim.status = "full stage".to_owned();
            ctx.request_repaint();
            true
        }
        _ => match key.lower() {
            Some('r') if !key.modifiers.ctrl => {
                app.has_started = true;
                rt.send(Command::GreenFlag);
                vim.status = "run".to_owned();
                true
            }
            Some('s') if !key.modifiers.ctrl => {
                rt.send(Command::StopAll);
                vim.status = "stop".to_owned();
                true
            }
            Some('f') if !key.modifiers.ctrl => {
                app.fullscreen = !app.fullscreen;
                vim.status = if app.fullscreen {
                    "fullscreen".to_owned()
                } else {
                    "exit fullscreen".to_owned()
                };
                ctx.request_repaint();
                true
            }
            Some('p') if !key.modifiers.ctrl && focused == "green_flag" => {
                rt.send(Command::GreenFlag);
                true
            }
            _ => false,
        },
    }
}
