//! `components/prompt/` の再現。変数名・リスト名・任意のテキスト入力に使う。
//!
//! 結果は [`rw_core::Modals::take_prompt_result`] / `take_prompt_result_matching` で受け取る。

use egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use rw_bridge::Runtime;
use rw_core::{AppState, PromptKind, PromptOutcome, VariableScope};
use rw_theme::{
    TextInput, Theme,
    text::{self, Overflow, TextStyle},
};

use super::frame::{self, Palette};

pub const WIDTH: f32 = 360.0;
const PADDING_X: f32 = 36.0;
const PADDING_Y: f32 = 24.0;

/// プロンプトを 1 フレーム描く。
pub fn show(ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    let pal = frame::palette(theme);
    let Some(request) = state.modals.prompt.clone() else {
        state.modals.close();
        return;
    };
    let spec = frame::ModalSpec::new(request.title.clone()).width(WIDTH);

    let mut ok = false;
    let mut cancel = false;

    {
        let request = state.modals.prompt.as_mut().expect("prompt");
        let frame = frame::modal(ctx, theme, "prompt-modal", &spec, |ui, body| {
            let content = Rect::from_min_size(
                pos2(body.left() + PADDING_X, body.top() + PADDING_Y),
                vec2(body.width() - PADDING_X * 2.0, body.height() - PADDING_Y),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                ui.set_width(content.width());

                // ラベル
                let label_height = 19.0;
                text::paint_aligned(ui.painter(),
                    content.min,
                    Align2::LEFT_TOP,
                    &request.label,
                    TextStyle::gui(16.0).weight(text::Weight::Medium),
                    pal.text_primary,
                );
                let mut y = content.top() + label_height + 12.0;

                // 入力欄
                let input_rect = Rect::from_min_size(pos2(content.left(), y), vec2(content.width(), 48.0));
                ui.painter().rect(
                    input_rect,
                    CornerRadius::same(5),
                    pal.ui_white,
                    Stroke::new(1.0, pal.ui_black_transparent),
                    StrokeKind::Inside,
                );
                let response = ui.add(TextInput::unframed(&mut request.value, input_rect.shrink2(vec2(16.0, 0.0)), TextStyle::gui(14.0), pal.text_primary)
            .id(egui::Id::unique("prompt-input")));
                if !response.has_focus() && !response.lost_focus() && ui.memory(|m| !m.has_focus(egui::Id::unique("prompt-input"))) {
                    response.request_focus();
                }
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    ok = true;
                }
                y += 48.0 + 24.0;

                match &mut request.kind {
                    PromptKind::Text => {}
                    PromptKind::Variable {
                        show_variable_options,
                        is_stage,
                        show_list_message,
                        show_cloud_option,
                        can_add_cloud_variable,
                        is_adding_cloud_variable_scratch_safe,
                    } => {
                        if *show_variable_options {
                            if *is_stage {
                                let message = if *show_list_message {
                                    rw_i18n::t(
                                        "gui.gui.listPromptAllSpritesMessage",
                                        "This list will be available to all sprites.",
                                    )
                                } else {
                                    rw_i18n::t(
                                        "gui.gui.variablePromptAllSpritesMessage",
                                        "This variable will be available to all sprites.",
                                    )
                                };
                                y += info_message(ui, content, y, &message, &pal);
                            } else {
                                let row = Rect::from_min_size(
                                    pos2(content.left(), y),
                                    vec2(content.width(), 19.0),
                                );
                                radio(ui, pos2(row.left() + 7.0, row.center().y), request.global_selected, &pal, "prompt-global");
                                text::paint_aligned(ui.painter(),
                                    pos2(row.left() + 20.0, row.center().y),
                                    Align2::LEFT_CENTER,
                                    rw_i18n::t("gui.gui.variableScopeOptionAllSprites", "For all sprites"),
                                    TextStyle::gui(16.0),
                                    pal.text_primary,
                                );
                                let local_label =
                                    rw_i18n::t("gui.gui.variableScopeOptionSpriteOnly", "For this sprite only");
                                let width = text::measure(ui.ctx(), &local_label, TextStyle::gui(16.0)).x;
                                let local_x = row.right() - width - 20.0;
                                radio(ui, pos2(local_x + 7.0, row.center().y), !request.global_selected, &pal, "prompt-local");
                                text::paint_aligned(ui.painter(),
                                    pos2(local_x + 20.0, row.center().y),
                                    Align2::LEFT_CENTER,
                                    &local_label,
                                    TextStyle::gui(16.0),
                                    pal.text_primary,
                                );
                                if ui
                                    .interact(
                                        Rect::from_min_size(pos2(row.left(), y - 4.0), vec2(row.width() / 2.0, 30.0)),
                                        ui.scope_id().with("prompt-global-hit"),
                                        Sense::click(),
                                    )
                                    .clicked()
                                {
                                    request.global_selected = true;
                                }
                                if ui
                                    .interact(
                                        Rect::from_min_size(pos2(row.center().x, y - 4.0), vec2(row.width() / 2.0, 30.0)),
                                        ui.scope_id().with("prompt-local-hit"),
                                        Sense::click(),
                                    )
                                    .clicked()
                                {
                                    request.global_selected = false;
                                }
                                y += 19.0 + 24.0;
                            }
                        }

                        if *show_cloud_option {
                            let top = y;
                            ui.painter().line_segment(
                                [pos2(content.left(), top), pos2(content.right(), top)],
                                Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 38)),
                            );
                            y += 16.0;
                            let check_rect = Rect::from_center_size(
                                pos2(content.left() + 7.0, y + 7.0),
                                vec2(14.0, 14.0),
                            );
                            let can = *can_add_cloud_variable;
                            if frame::checkbox(ui, check_rect, request.cloud_selected && can, &pal, "prompt-cloud") && can {
                                request.cloud_selected = !request.cloud_selected;
                                if request.cloud_selected {
                                    request.global_selected = true;
                                }
                            }
                            let label = rw_i18n::t(
                                "gui.gui.cloudVariableOption",
                                "Cloud variable (stored on server)",
                            );
                            let color = if can {
                                pal.text_primary
                            } else {
                                Color32::from_rgba_unmultiplied(87, 94, 117, 128)
                            };
                            text::paint_aligned(ui.painter(),
                                pos2(check_rect.right() + 8.0, y),
                                Align2::LEFT_TOP,
                                &label,
                                TextStyle::gui(16.0),
                                color,
                            );
                            y += 20.0 + 16.0;

                            if request.cloud_selected && !*is_adding_cloud_variable_scratch_safe {
                                y += info_message(
                                    ui,
                                    content,
                                    y,
                                    &rw_i18n::t(
                                        "tw.scratchUnsafeCloud",
                                        "If you make this cloud variable, the project will exceed Scratch's limit of 10 variables, and some variables will not function if you upload the project to Scratch.",
                                    ),
                                    &pal,
                                );
                            } else if request.cloud_selected && can {
                                y += info_message(
                                    ui,
                                    content,
                                    y,
                                    &rw_i18n::t(
                                        "tw.cantUseCloud",
                                        "Although you can create cloud variables, they won't work unless this project is uploaded to Scratch or converted using a tool like the TurboWarp Packager.",
                                    ),
                                    &pal,
                                );
                            }
                        }
                    }
                }

                // ボタン
                let ok_label = rw_i18n::t("gui.prompt.ok", "OK");
                let cancel_label = rw_i18n::t("gui.prompt.cancel", "Cancel");
                let ok_width = 48.0;
                let cancel_width = 70.0;
                let button_y = content.top().max(y) + 1.0;
                let ok_rect = Rect::from_min_size(
                    pos2(content.right() - ok_width, button_y),
                    vec2(ok_width, 44.0),
                );
                let cancel_rect = Rect::from_min_size(
                    pos2(ok_rect.left() - 8.0 - cancel_width, button_y),
                    vec2(cancel_width, 44.0),
                );
                let ok_resp = ui.interact(ok_rect, ui.scope_id().with("prompt-ok"), Sense::click());
                ui.painter().rect_filled(ok_rect, CornerRadius::same(4), pal.looks_secondary);
                text::paint_aligned(ui.painter(),
                    ok_rect.center(),
                    Align2::CENTER_CENTER,
                    &ok_label,
                    TextStyle::gui(13.6).weight(text::Weight::SemiBold),
                    pal.ui_white,
                );
                let cancel_resp = ui.interact(cancel_rect, ui.scope_id().with("prompt-cancel"), Sense::click());
                ui.painter().rect(
                    cancel_rect,
                    CornerRadius::same(4),
                    pal.ui_white,
                    Stroke::new(1.0, pal.ui_black_transparent),
                    StrokeKind::Inside,
                );
                text::paint_aligned(ui.painter(),
                    cancel_rect.center(),
                    Align2::CENTER_CENTER,
                    &cancel_label,
                    TextStyle::gui(13.6).weight(text::Weight::SemiBold),
                    pal.text_primary,
                );
                if ok_resp.clicked() {
                    ok = true;
                }
                if cancel_resp.clicked() {
                    cancel = true;
                }
                let used_height = (button_y + 41.0 + 24.0 - content.top()).max(0.0);
                ui.allocate_rect(
                    Rect::from_min_size(content.min, vec2(content.width(), used_height)),
                    Sense::hover(),
                );
            });
        });
        if frame.close {
            cancel = true;
        }
    }

    if ok {
        if let Some(request) = state.modals.prompt.take() {
            let (scope, is_cloud) = match &request.kind {
                PromptKind::Text => (VariableScope::Global, false),
                PromptKind::Variable { .. } => (
                    if request.cloud_selected || request.global_selected {
                        VariableScope::Global
                    } else {
                        VariableScope::Local
                    },
                    request.cloud_selected,
                ),
            };
            state.modals.push_prompt_result(PromptOutcome {
                id: request.id,
                value: request.value,
                scope,
                is_cloud,
            });
        }
        state.modals.close();
        return;
    }
    if cancel {
        state.modals.close();
    }
    let _ = rt;
}

fn info_message(ui: &Ui, content: Rect, y: f32, text: &str, pal: &Palette) -> f32 {
    let galley = text::layout(
        ui.ctx(),
        &text,
        TextStyle::gui(14.0),
        Overflow::Wrap(content.width()),
    );
    let height = galley.size.y;
    galley.paint(
        ui.painter(),
        pos2(content.center().x - galley.size.x / 2.0, y),
        pal.text_primary,
    );
    height + 24.0
}

/// CSS のラジオボタン風。選択状態なら中心に点を描く。
fn radio(ui: &mut Ui, center: egui::Pos2, selected: bool, pal: &Palette, id: &str) {
    let _ = ui.interact(
        Rect::from_center_size(center, vec2(20.0, 20.0)),
        ui.scope_id().with(id),
        Sense::click(),
    );
    ui.painter().circle(
        center,
        7.0,
        pal.ui_white,
        Stroke::new(1.0, pal.ui_black_transparent),
    );
    if selected {
        ui.painter().circle_filled(center, 3.5, pal.looks_secondary);
    }
}
