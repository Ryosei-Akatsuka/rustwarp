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
    let spec = frame::ModalSpec::new(request.title.clone()).width(WIDTH - 2.0 * frame::BORDER);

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
                let input_id = ui.scope_id().with(("prompt-input", request.id));
                let first_frame = !ui.ctx().data_mut(|data| {
                    data.get_temp::<bool>(input_id).unwrap_or(false)
                });
                let focused = first_frame || ui.memory(|memory| memory.has_focus(input_id));
                ui.painter().rect(
                    input_rect,
                    CornerRadius::same(5),
                    theme.input_background,
                    if focused {
                        Stroke::new(2.0, Color32::from_rgb(0, 95, 204))
                    } else {
                        Stroke::new(1.0, pal.ui_black_transparent)
                    },
                    StrokeKind::Inside,
                );
                let response = ui.add(TextInput::unframed(
                    &mut request.value,
                    input_rect.shrink2(vec2(16.0, 0.0)),
                    TextStyle::gui(14.0),
                    pal.text_primary,
                ).id(input_id));
                if first_frame {
                    ui.ctx().data_mut(|data| data.insert_temp(input_id, true));
                    response.request_focus();
                    if let Some(mut edit) = egui::TextEdit::load_state(ui.ctx(), input_id) {
                        edit.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(request.value.chars().count()),
                        )));
                        egui::TextEdit::store_state(ui.ctx(), input_id, edit);
                    }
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
                                radio(ui, pos2(row.left() + 9.5, row.center().y), request.global_selected, true);
                                text::paint_aligned(ui.painter(),
                                    pos2(row.left() + 19.0, row.center().y + 0.5),
                                    Align2::LEFT_CENTER,
                                    rw_i18n::t("gui.gui.variableScopeOptionAllSprites", "For all sprites"),
                                    TextStyle::gui(16.0),
                                    pal.text_primary,
                                );
                                let local_label =
                                    rw_i18n::t("gui.gui.variableScopeOptionSpriteOnly", "For this sprite only");
                                let width = text::measure(ui.ctx(), &local_label, TextStyle::gui(16.0)).x;
                                let local_x = row.right() - width - 19.0;
                                radio(ui, pos2(local_x + 9.5, row.center().y), !request.global_selected, !request.cloud_selected);
                                text::paint_aligned(ui.painter(),
                                    pos2(local_x + 19.0, row.center().y + 0.5),
                                    Align2::LEFT_CENTER,
                                    &local_label,
                                    TextStyle::gui(16.0),
                                    pal.text_primary.gamma_multiply(if request.cloud_selected { 0.5 } else { 1.0 }),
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
                                    .clicked() && !request.cloud_selected
                                {
                                    request.global_selected = false;
                                }
                                y += 19.0 + 24.0;
                            }
                        }

                        if *show_cloud_option {
                            for dash in egui::Shape::dashed_line(
                                &[pos2(content.left(), y + 0.5), pos2(content.right(), y + 0.5)],
                                Stroke::new(1.0, pal.ui_black_transparent),
                                3.0,
                                2.0,
                            ) {
                                ui.painter().add(dash);
                            }
                            let can = *can_add_cloud_variable;
                            let label = rw_i18n::t(
                                "gui.gui.cloudVariableOption",
                                "Cloud variable (stored on server)",
                            );
                            let check_rect = Rect::from_min_size(pos2(content.left() + 3.0, y + 20.0), vec2(13.0, 13.0));
                            let label_pos = pos2(content.left() + 19.0, y + 26.5);
                            let label_style = TextStyle::gui(16.0);
                            let width = 19.0 + text::measure(ui.ctx(), &label, label_style).x;
                            let target = Rect::from_min_size(pos2(content.left(), y + 17.0), vec2(width, 19.0));
                            if ui.interact(target, ui.scope_id().with("prompt-cloud"), Sense::click()).clicked() && can {
                                request.cloud_selected = !request.cloud_selected;
                                if request.cloud_selected {
                                    request.global_selected = true;
                                }
                            }
                            let blue = Color32::from_rgb(0, 117, 255);
                            ui.painter().rect(
                                check_rect, 2.0,
                                if request.cloud_selected { blue } else { Color32::WHITE },
                                Stroke::new(1.0, Color32::from_gray(if can { 118 } else { 180 })),
                                StrokeKind::Inside,
                            );
                            if request.cloud_selected {
                                ui.painter().add(egui::Shape::line(
                                    vec![check_rect.min + vec2(3.0, 7.0), check_rect.min + vec2(5.5, 9.5), check_rect.min + vec2(10.0, 4.0)],
                                    Stroke::new(1.5, Color32::WHITE),
                                ));
                            }
                            text::paint_aligned(ui.painter(), label_pos, Align2::LEFT_CENTER, &label, label_style,
                                pal.text_primary.gamma_multiply(if can { 1.0 } else { 0.5 }));
                            y += 52.0;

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
                let button_style = TextStyle::gui(13.6).weight(text::Weight::SemiBold);
                let ok_width = text::measure(ui.ctx(), &ok_label, button_style).x + 32.0;
                let cancel_width = text::measure(ui.ctx(), &cancel_label, button_style).x + 34.0;
                let button_y = content.top().max(y) + 1.0;
                let ok_rect = Rect::from_min_size(
                    pos2(content.right() - ok_width, button_y),
                    vec2(ok_width, 40.0),
                );
                let cancel_rect = Rect::from_min_size(
                    pos2(ok_rect.left() - 8.0 - cancel_width, button_y - 1.0),
                    vec2(cancel_width, 42.0),
                );
                let ok_resp = ui.interact(ok_rect, ui.scope_id().with("prompt-ok"), Sense::click());
                ui.painter().rect_filled(ok_rect, CornerRadius::same(4), pal.looks_secondary);
                text::paint_aligned(ui.painter(),
                    ok_rect.center(),
                    Align2::CENTER_CENTER,
                    &ok_label,
                    button_style,
                    Color32::WHITE,
                );
                let cancel_resp = ui.interact(cancel_rect, ui.scope_id().with("prompt-cancel"), Sense::click());
                ui.painter().rect(
                    cancel_rect,
                    CornerRadius::same(4),
                    Color32::WHITE,
                    Stroke::new(1.0, pal.ui_black_transparent),
                    StrokeKind::Inside,
                );
                text::paint_aligned(ui.painter(),
                    cancel_rect.center(),
                    Align2::CENTER_CENTER,
                    &cancel_label,
                    button_style,
                    Color32::BLACK,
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
fn radio(ui: &Ui, center: egui::Pos2, selected: bool, enabled: bool) {
    let blue = Color32::from_rgb(0, 117, 255);
    let outline = if selected {
        blue
    } else {
        Color32::from_gray(if enabled { 118 } else { 180 })
    };
    ui.painter()
        .circle(center, 6.5, Color32::WHITE, Stroke::new(1.0, outline));
    if selected {
        ui.painter().circle_filled(center, 3.5, blue);
    }
}
