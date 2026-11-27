use egui::{self, Rect, Sense, pos2, vec2};
use rw_bridge::Runtime;
use rw_core::{AppState, Command};
use rw_theme::Theme;
use serde_json::{Value, json};

use super::frame;

pub fn show(ctx: &egui::Context, app: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    let state = &mut app.modals.recorder;
    let spec = frame::ModalSpec::new(rw_i18n::t("gui.recordModal.title", "Record Sound"))
        .width(600.0);
    let mut command = None;
    let modal = frame::modal(ctx, theme, "record-sound", &spec, |ui, body| {
        let bounds = body.shrink(16.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(bounds), |ui| {
            if let Some(error) = &state.error {
                ui.label(error);
                if ui.button("Try again").clicked() {
                    command = Some(("soundRecorder.listen", json!([])));
                }
            } else if state.has_samples {
                let (rect, _) = ui.allocate_exact_size(vec2(bounds.width(), 180.0), Sense::hover());
                let step = rect.width() / state.levels.len().max(1) as f32;
                for (index, &level) in state.levels.iter().enumerate() {
                    let height = (level * rect.height()).clamp(1.0, rect.height());
                    let x = rect.left() + index as f32 * step;
                    ui.painter().rect_filled(
                        Rect::from_min_size(pos2(x, rect.center().y - height / 2.0), vec2(step, height)),
                        0.0,
                        theme.looks_secondary,
                    );
                }
                ui.add(egui::Slider::new(&mut state.trim_start, 0.0..=state.trim_end).text("Trim start"));
                ui.add(egui::Slider::new(&mut state.trim_end, state.trim_start..=1.0).text("Trim end"));
                let trim = json!({"trimStart": state.trim_start, "trimEnd": state.trim_end});
                ui.horizontal(|ui| {
                    if ui.button("Re-record").clicked() {
                        command = Some(("soundRecorder.listen", json!([])));
                    }
                    if ui.button("Play").clicked() {
                        command = Some(("soundRecorder.play", json!([trim])));
                    }
                    if ui.add_enabled(!state.encoding && state.trim_start < state.trim_end, egui::Button::new("Save")).clicked() {
                        state.encoding = true;
                        command = Some(("soundRecorder.encode", json!([{
                            "trimStart": state.trim_start, "trimEnd": state.trim_end, "add": true
                        }])));
                    }
                });
            } else {
                ui.add(egui::ProgressBar::new(state.level.clamp(0.0, 1.0)));
                if state.recording {
                    if ui.button("Stop recording").clicked() {
                        state.recording = false;
                        command = Some(("soundRecorder.stop", json!([])));
                    }
                } else if ui.add_enabled(state.ready, egui::Button::new("Record")).clicked() {
                    state.recording = true;
                    command = Some(("soundRecorder.start", json!([])));
                }
            }
        });
    });

    if modal.close {
        app.modals.close();
        send(rt, "soundRecorder.cancel", json!([]));
    } else if let Some((method, args)) = command {
        send(rt, method, args);
    }
}

fn send(rt: &mut dyn Runtime, method: &str, args: Value) {
    rt.send(Command::Raw { method: method.into(), args_json: args.to_string() });
}
