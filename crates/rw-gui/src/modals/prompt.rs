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

pub const WIDTH: f32 = 360.0; // scratch-gui components/prompt/prompt.css:5 (width: 360px)
const PADDING_X: f32 = 36.0; // scratch-gui components/prompt/prompt.css:10 (padding: 1.5rem 2.25rem -> 2.25rem = 36px)
const PADDING_Y: f32 = 24.0; // scratch-gui components/prompt/prompt.css:10 (1.5rem = 24px)
const LABEL_MARGIN_BOTTOM: f32 = 12.0; // scratch-gui components/prompt/prompt.css:20 (margin: 0 0 0.75rem = 12px)
const INPUT_HEIGHT: f32 = 48.0; // scratch-gui components/prompt/prompt.css:33 (height: 3rem = 48px)
const INPUT_MARGIN_BOTTOM: f32 = 24.0; // scratch-gui components/prompt/prompt.css:28 (margin-bottom: 1.5rem = 24px)
const INPUT_PAD_X: f32 = 16.0; // scratch-gui components/prompt/prompt.css:32 (padding: 0 1rem = 16px)
const INPUT_RADIUS: u8 = 5; // scratch-gui components/prompt/prompt.css:31 (border-radius: 5px)
const INPUT_FONT_SIZE: f32 = 14.0; // scratch-gui components/prompt/prompt.css:36 (font-size: .875rem = 14px)
const INFO_FONT_SIZE: f32 = 14.0; // scratch-gui components/prompt/prompt.css:41 (font-size: .875rem = 14px)
const SECTION_MARGIN_BOTTOM: f32 = 24.0; // scratch-gui components/prompt/prompt.css:42,50 (margin-bottom: 1.5rem = 24px)
const BUTTON_FONT_SIZE: f32 = 13.6; // scratch-gui components/prompt/prompt.css:65 (font-size: 0.85rem = 13.6px)
const BUTTON_RADIUS: u8 = 4; // scratch-gui components/prompt/prompt.css:60 (border-radius: 0.25rem = 4px)
const BUTTON_GAP: f32 = 8.0; // scratch-gui components/prompt/prompt.css:75,79 (margin-left/right: 0.5rem = 8px)
/// `<input type="radio">` is 13px wide with `margin: 3px` on each side (scratch-gui
/// components/prompt/prompt.css:15-17), and the text is painted 20px into the label box
/// (see the `+ 20.0` text offsets below, which leave 1px of slack after the control).
const SCOPE_TEXT_INSET: f32 = 20.0;

/// `.options-row { display: flex; justify-content: space-between; margin-bottom: 1.5rem }`
/// (scratch-gui components/prompt/prompt.css:44-49) with two `<label>` children that each hold a
/// radio input and its text (scratch-gui components/prompt/prompt.jsx:88-107).
///
/// Returns the two label columns (height 0; the caller sets the row height) and the width each
/// label's text may occupy. Flex items keep their content width and the row's free space lands
/// between them; only when the two labels cannot fit side by side do they shrink and wrap.
fn scope_option_columns(
    ctx: &egui::Context,
    content: Rect,
    global_label: &str,
    local_label: &str,
    style: TextStyle,
    rtl: bool,
) -> (Rect, Rect, f32) {
    let global_text = text::measure_width(ctx, global_label, style);
    let local_text = text::measure_width(ctx, local_label, style);
    let global_w = SCOPE_TEXT_INSET + global_text;
    let local_w = SCOPE_TEXT_INSET + local_text;
    if global_w + local_w <= content.width() + 0.5 {
        let (gx, lx) = if rtl {
            (content.right() - global_w, content.left())
        } else {
            (content.left(), content.right() - local_w)
        };
        (
            Rect::from_min_size(pos2(gx, content.top()), vec2(global_w, 0.0)),
            Rect::from_min_size(pos2(lx, content.top()), vec2(local_w, 0.0)),
            global_text.max(local_text) + 0.5,
        )
    } else {
        // Column split used when a translation is too long for one line.
        let col_gap = 12.0;
        let half_w = ((content.width() - col_gap) / 2.0).max(40.0);
        let (gx, lx) = if rtl {
            (content.right() - half_w, content.left())
        } else {
            (content.left(), content.left() + half_w + col_gap)
        };
        (
            Rect::from_min_size(pos2(gx, content.top()), vec2(half_w, 0.0)),
            Rect::from_min_size(pos2(lx, content.top()), vec2(half_w, 0.0)),
            (half_w - 22.0).max(30.0),
        )
    }
}

/// プロンプトを 1 フレーム描く。
pub fn show(ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    let pal = frame::palette(theme);
    let Some(request) = state.modals.prompt.clone() else {
        state.modals.close();
        return;
    };
    let spec = frame::ModalSpec::new(request.title.clone()).width(WIDTH - 2.0 * frame::BORDER);
    // scratch-gui containers/blocks.jsx:602 gates the cloud option on `props.canUseCloud`, which is
    // false when the cloud host is unavailable or cloud variables are disabled. The
    // `tw-disable-cloud-variables` addon clears both flags in `Addons::before_frame_settings`
    // (`crates/rw-addons/src/lib.rs`), so this also hides the checkbox for that addon.
    let cloud_disabled = !state.can_use_cloud_variables || !state.cloud_variables_enabled;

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

                // scratch-gui components/prompt/prompt.css:18-21 (.label)
                let label_height = 19.0;
                text::paint_aligned(ui.painter(),
                    content.min,
                    Align2::LEFT_TOP,
                    &request.label,
                    TextStyle::gui(16.0).weight(text::Weight::Medium),
                    pal.text_primary,
                );
                let mut y = content.top() + label_height + LABEL_MARGIN_BOTTOM;

                // scratch-gui components/prompt/prompt.css:27-37 (.variable-name-text-input)
                let input_rect = Rect::from_min_size(pos2(content.left(), y), vec2(content.width(), INPUT_HEIGHT));
                let input_id = ui.scope_id().with(("prompt-input", request.id));
                crate::vim::register_text(
                    ui.ctx(),
                    crate::vim::id(rw_vim::Scope::Modal, "prompt:input"),
                    input_id,
                    input_rect,
                    request.label.clone(),
                    0,
                );
                let first_frame = !ui.ctx().data_mut(|data| {
                    data.get_temp::<bool>(input_id).unwrap_or(false)
                });
                let focused = first_frame || ui.memory(|memory| memory.has_focus(input_id));
                ui.painter().rect(
                    input_rect,
                    CornerRadius::same(INPUT_RADIUS),
                    theme.input_background,
                    if focused {
                        Stroke::new(2.0, pal.looks_secondary)
                    } else {
                        Stroke::new(1.0, pal.ui_black_transparent)
                    },
                    StrokeKind::Inside,
                );
                let response = ui.add(TextInput::unframed(
                    &mut request.value,
                    input_rect.shrink2(vec2(INPUT_PAD_X, 0.0)),
                    TextStyle::gui(INPUT_FONT_SIZE),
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
                y += INPUT_HEIGHT + INPUT_MARGIN_BOTTOM;

                let rtl = rw_i18n::is_rtl();
                let focus_ring = Stroke::new(2.0, pal.looks_secondary);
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
                                let global_label = rw_i18n::t(
                                    "gui.gui.variableScopeOptionAllSprites",
                                    "For all sprites",
                                );
                                let local_label = rw_i18n::t(
                                    "gui.gui.variableScopeOptionSpriteOnly",
                                    "For this sprite only",
                                );
                                let scope_style = TextStyle::gui(16.0);
                                let (global_col, local_col, text_w) = scope_option_columns(
                                    ui.ctx(),
                                    Rect::from_min_size(pos2(content.left(), y), vec2(content.width(), 0.0)),
                                    &global_label,
                                    &local_label,
                                    scope_style,
                                    rtl,
                                );
                                let global_galley = text::layout(
                                    ui.ctx(),
                                    &global_label,
                                    scope_style,
                                    Overflow::Wrap(text_w),
                                );
                                let local_galley = text::layout(
                                    ui.ctx(),
                                    &local_label,
                                    scope_style,
                                    Overflow::Wrap(text_w),
                                );
                                let row_h = global_galley.size.y.max(local_galley.size.y).max(19.0);
                                let global_col = Rect::from_min_size(global_col.min, vec2(global_col.width(), row_h));
                                let local_col = Rect::from_min_size(local_col.min, vec2(local_col.width(), row_h));

                                let global_resp = ui
                                    .interact(
                                        global_col.expand2(vec2(0.0, 4.0)),
                                        ui.scope_id().with("prompt-global-hit"),
                                        Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                let global_focus =
                                    crate::vim::id(rw_vim::Scope::Modal, "prompt:global");
                                if crate::vim::registering(ui.ctx()) {
                                    crate::vim::register(
                                        ui.ctx(),
                                        rw_vim::FocusNode::new(
                                            global_focus.clone(),
                                            global_col,
                                            rw_vim::FocusKind::Toggle,
                                            global_label.clone(),
                                            1,
                                        ),
                                    );
                                }
                                let mut local_resp = ui.interact(
                                    local_col.expand2(vec2(0.0, 4.0)),
                                    ui.scope_id().with("prompt-local-hit"),
                                    Sense::click(),
                                );
                                let local_focus =
                                    crate::vim::id(rw_vim::Scope::Modal, "prompt:local");
                                if crate::vim::registering(ui.ctx()) {
                                    let node = rw_vim::FocusNode::new(
                                        local_focus.clone(),
                                        local_col,
                                        rw_vim::FocusKind::Toggle,
                                        local_label.clone(),
                                        2,
                                    );
                                    crate::vim::register(
                                        ui.ctx(),
                                        if request.cloud_selected {
                                            node.disabled()
                                        } else {
                                            node
                                        },
                                    );
                                }
                                if !request.cloud_selected {
                                    local_resp =
                                        local_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                }
                                let space_pressed = ui.input(|i| i.key_pressed(egui::Key::Space));
                                if global_resp.clicked()
                                    || (global_resp.has_focus() && space_pressed)
                                    || crate::vim::activate(ui.ctx(), &global_focus)
                                {
                                    request.global_selected = true;
                                }
                                if ((local_resp.clicked()
                                    || (local_resp.has_focus() && space_pressed))
                                    || crate::vim::activate(ui.ctx(), &local_focus))
                                    && !request.cloud_selected
                                {
                                    request.global_selected = false;
                                }

                                let global_radio_center = if rtl {
                                    pos2(global_col.right() - 9.5, global_col.top() + 9.5)
                                } else {
                                    pos2(global_col.left() + 9.5, global_col.top() + 9.5)
                                };
                                radio(ui, global_radio_center, request.global_selected, true, &pal);
                                if global_resp.has_focus() {
                                    ui.painter().circle_stroke(global_radio_center, 9.0, focus_ring);
                                }
                                let global_text_x = if rtl {
                                    global_col.right() - 20.0 - global_galley.size.x
                                } else {
                                    global_col.left() + 20.0
                                };
                                global_galley.paint(ui.painter(), pos2(global_text_x, global_col.top()), pal.text_primary);

                                let local_radio_center = if rtl {
                                    pos2(local_col.right() - 9.5, local_col.top() + 9.5)
                                } else {
                                    pos2(local_col.left() + 9.5, local_col.top() + 9.5)
                                };
                                radio(
                                    ui,
                                    local_radio_center,
                                    !request.global_selected,
                                    !request.cloud_selected,
                                    &pal,
                                );
                                if local_resp.has_focus() {
                                    ui.painter().circle_stroke(local_radio_center, 9.0, focus_ring);
                                }
                                let local_text_x = if rtl {
                                    local_col.right() - 20.0 - local_galley.size.x
                                } else {
                                    local_col.left() + 20.0
                                };
                                local_galley.paint(
                                    ui.painter(),
                                    pos2(local_text_x, local_col.top()),
                                    pal.text_primary.gamma_multiply(if request.cloud_selected { 0.5 } else { 1.0 }),
                                );

                                y += row_h + 24.0;
                            }
                        }

                        if cloud_disabled {
                            request.cloud_selected = false;
                        }
                        if *show_cloud_option && !cloud_disabled {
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
                            let label_style = TextStyle::gui(16.0);
                            let width = 19.0 + text::measure(ui.ctx(), &label, label_style).x;
                            let (check_rect, label_pos, label_align, target) = if rtl {
                                let chk = Rect::from_min_size(pos2(content.right() - 16.0, y + 20.0), vec2(13.0, 13.0));
                                let tgt = Rect::from_min_size(pos2(content.right() - width.min(content.width()), y + 17.0), vec2(width.min(content.width()), 20.0));
                                (chk, pos2(content.right() - 19.0, y + 26.5), Align2::RIGHT_CENTER, tgt)
                            } else {
                                let chk = Rect::from_min_size(pos2(content.left() + 3.0, y + 20.0), vec2(13.0, 13.0));
                                let tgt = Rect::from_min_size(pos2(content.left(), y + 17.0), vec2(width.min(content.width()), 20.0));
                                (chk, pos2(content.left() + 19.0, y + 26.5), Align2::LEFT_CENTER, tgt)
                            };
                            let mut cloud_resp =
                                ui.interact(target, ui.scope_id().with("prompt-cloud"), Sense::click());
                            if can {
                                cloud_resp =
                                    cloud_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            }
                            let cloud_focus =
                                crate::vim::id(rw_vim::Scope::Modal, "prompt:cloud");
                            if crate::vim::registering(ui.ctx()) {
                                let node = rw_vim::FocusNode::new(
                                    cloud_focus.clone(),
                                    target,
                                    rw_vim::FocusKind::Toggle,
                                    label.clone(),
                                    3,
                                );
                                crate::vim::register(
                                    ui.ctx(),
                                    if can { node } else { node.disabled() },
                                );
                            }
                            if ((cloud_resp.clicked()
                                || (cloud_resp.has_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Space)))
                                || crate::vim::activate(ui.ctx(), &cloud_focus))
                                && can)
                            {
                                request.cloud_selected = !request.cloud_selected;
                                if request.cloud_selected {
                                    request.global_selected = true;
                                }
                            }
                            if cloud_resp.has_focus() {
                                ui.painter().rect_stroke(check_rect.expand(2.0), CornerRadius::same(3), focus_ring, StrokeKind::Outside);
                            }
                            ui.painter().rect(
                                check_rect, 2.0,
                                if request.cloud_selected { pal.looks_secondary } else { pal.input_background },
                                Stroke::new(1.0, if request.cloud_selected { pal.looks_secondary } else { pal.ui_black_transparent }),
                                StrokeKind::Inside,
                            );
                            if request.cloud_selected {
                                ui.painter().add(egui::Shape::line(
                                    vec![check_rect.min + vec2(3.0, 7.0), check_rect.min + vec2(5.5, 9.5), check_rect.min + vec2(10.0, 4.0)],
                                    Stroke::new(1.5, Color32::WHITE),
                                ));
                            }
                            text::paint_aligned(ui.painter(), label_pos, label_align, &label, label_style,
                                pal.text_primary.gamma_multiply(if can { 1.0 } else { 0.5 }));
                            y += 52.0;

                            if request.cloud_selected && !*is_adding_cloud_variable_scratch_safe {
                                y += info_message(
                                    ui,
                                    content,
                                    y,
                                    &rw_i18n::t_args(
                                        "tw.scratchUnsafeCloud",
                                        "If you make this cloud variable, the project will exceed Scratch's limit of {number} variables, and some variables will not function if you upload the project to Scratch.",
                                        &[("number", "10")],
                                    ),
                                    &pal,
                                );
                            } else if request.cloud_selected && can {
                                y += info_message(
                                    ui,
                                    content,
                                    y,
                                    &rw_i18n::t_args(
                                        "tw.cantUseCloud",
                                        "Although you can create cloud variables, they won't work unless this project is uploaded to Scratch or converted using a tool like the {packager}.",
                                        &[("packager", "TurboWarp Packager")],
                                    ),
                                    &pal,
                                );
                            }
                        }
                    }
                }

                // ボタン（Tab順: Cancel -> OK）
                // scratch-gui components/prompt/prompt.css:58-80 (padding: 0.75rem 1rem, border-radius: 0.25rem, font-weight: 600, font-size: 0.85rem, gap: 0.5rem)
                let ok_label = rw_i18n::t("gui.prompt.ok", "OK");
                let cancel_label = rw_i18n::t("gui.prompt.cancel", "Cancel");
                let button_style = TextStyle::gui(BUTTON_FONT_SIZE).weight(text::Weight::SemiBold);
                let ok_width = text::measure(ui.ctx(), &ok_label, button_style).x + 32.0;
                let cancel_width = text::measure(ui.ctx(), &cancel_label, button_style).x + 34.0;
                let button_y = content.top().max(y) + 1.0;
                let (cancel_rect, ok_rect) = if rtl {
                    let ok_r = Rect::from_min_size(pos2(content.left(), button_y), vec2(ok_width, 40.0));
                    let cancel_r = Rect::from_min_size(pos2(ok_r.right() + BUTTON_GAP, button_y - 1.0), vec2(cancel_width, 42.0));
                    (cancel_r, ok_r)
                } else {
                    let ok_r = Rect::from_min_size(pos2(content.right() - ok_width, button_y), vec2(ok_width, 40.0));
                    let cancel_r = Rect::from_min_size(pos2(ok_r.left() - BUTTON_GAP - cancel_width, button_y - 1.0), vec2(cancel_width, 42.0));
                    (cancel_r, ok_r)
                };

                let cancel_resp = ui
                    .interact(cancel_rect, ui.scope_id().with("prompt-cancel"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let cancel_id = crate::vim::id(rw_vim::Scope::Modal, "prompt:cancel");
                if crate::vim::registering(ui.ctx()) {
                    crate::vim::register(
                        ui.ctx(),
                        rw_vim::FocusNode::new(
                            cancel_id.clone(),
                            cancel_rect,
                            rw_vim::FocusKind::Button,
                            cancel_label.clone(),
                            1,
                        ),
                    );
                }
                ui.painter().rect(
                    cancel_rect,
                    CornerRadius::same(BUTTON_RADIUS),
                    pal.input_background,
                    Stroke::new(1.0, pal.ui_black_transparent),
                    StrokeKind::Inside,
                );
                if cancel_resp.has_focus() {
                    ui.painter().rect_stroke(cancel_rect, CornerRadius::same(BUTTON_RADIUS), focus_ring, StrokeKind::Outside);
                }
                text::paint_aligned(ui.painter(),
                    cancel_rect.center(),
                    Align2::CENTER_CENTER,
                    &cancel_label,
                    button_style,
                    pal.text_primary,
                );

                let ok_resp = ui
                    .interact(ok_rect, ui.scope_id().with("prompt-ok"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let ok_id = crate::vim::id(rw_vim::Scope::Modal, "prompt:ok");
                if crate::vim::registering(ui.ctx()) {
                    let node = rw_vim::FocusNode::new(
                        ok_id.clone(),
                        ok_rect,
                        rw_vim::FocusKind::Button,
                        ok_label.clone(),
                        2,
                    );
                    crate::vim::register(
                        ui.ctx(),
                        if request.value.trim().is_empty() {
                            node.disabled()
                        } else {
                            node
                        },
                    );
                }
                ui.painter().rect_filled(ok_rect, CornerRadius::same(BUTTON_RADIUS), pal.looks_secondary);
                if ok_resp.has_focus() {
                    ui.painter().rect_stroke(ok_rect, CornerRadius::same(BUTTON_RADIUS), focus_ring, StrokeKind::Outside);
                }
                text::paint_aligned(ui.painter(),
                    ok_rect.center(),
                    Align2::CENTER_CENTER,
                    &ok_label,
                    button_style,
                    Color32::WHITE,
                );

                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                let space = ui.input(|i| i.key_pressed(egui::Key::Space));
                if ok_resp.clicked()
                    || crate::vim::activate(ui.ctx(), &ok_id)
                    || (ok_resp.has_focus() && (enter || space))
                    || (enter && !cancel_resp.has_focus() && !request.value.trim().is_empty())
                {
                    ok = true;
                }
                if cancel_resp.clicked()
                    || crate::vim::activate(ui.ctx(), &cancel_id)
                    || (cancel_resp.has_focus() && (enter || space))
                {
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

// scratch-gui components/prompt/prompt.css:39-44 (.info-message: font-size: .875rem; margin-bottom: 1.5rem)
fn info_message(ui: &Ui, content: Rect, y: f32, text: &str, pal: &Palette) -> f32 {
    let galley = text::layout(
        ui.ctx(),
        text,
        TextStyle::gui(INFO_FONT_SIZE),
        Overflow::Wrap(content.width()),
    );
    let height = galley.size.y;
    galley.paint(
        ui.painter(),
        pos2(content.center().x - galley.size.x / 2.0, y),
        pal.text_primary,
    );
    height + SECTION_MARGIN_BOTTOM
}

/// CSS のラジオボタン風。選択状態なら中心に点を描く。
fn radio(ui: &Ui, center: egui::Pos2, selected: bool, enabled: bool, pal: &Palette) {
    let accent = pal.looks_secondary;
    let outline = if selected {
        accent
    } else if enabled {
        pal.ui_black_transparent
    } else {
        pal.ui_black_transparent.gamma_multiply(0.5)
    };
    ui.painter()
        .circle(center, 6.5, pal.input_background, Stroke::new(1.0, outline));
    if selected {
        ui.painter().circle_filled(center, 3.5, accent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rw_bridge::NullRuntime;
    use rw_core::PromptRequest;

    fn make_variable_prompt(cloud_selected: bool) -> PromptRequest {
        PromptRequest {
            id: 1,
            title: "New Variable".into(),
            label: "New variable name:".into(),
            default_value: String::new(),
            value: String::new(),
            global_selected: true,
            cloud_selected,
            kind: PromptKind::Variable {
                show_variable_options: true,
                is_stage: false,
                show_list_message: false,
                show_cloud_option: true,
                can_add_cloud_variable: true,
                is_adding_cloud_variable_scratch_safe: true,
            },
        }
    }

    #[test]
    fn cloud_option_only_renders_when_cloud_variables_are_usable() {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 720.0));

        fn count_dashes(shape: &egui::Shape) -> usize {
            match shape {
                egui::Shape::Path(_) | egui::Shape::LineSegment { .. } => 1,
                egui::Shape::Vec(v) => v.iter().map(count_dashes).sum(),
                _ => 0,
            }
        }
        let count_line_segments =
            |shapes: &[egui::epaint::ClippedShape]| -> usize {
                shapes.iter().map(|cs| count_dashes(&cs.shape)).sum()
            };

        let run_prompt = |can_use: bool, enabled: bool| -> (bool, usize, f32) {
            let ctx = egui::Context::default();
            let theme = Theme::default();
            theme.install(&ctx);
            let mut rt = NullRuntime::default();
            let mut state = AppState {
                can_use_cloud_variables: can_use,
                cloud_variables_enabled: enabled,
                ..Default::default()
            };
            state.modals.prompt = Some(make_variable_prompt(true));
            state.modals.open(rw_core::ModalKind::Prompt);
            let mut dashes = 0;
            // Run 2 frames so anchored egui::Modal completes its sizing pass and paints.
            for _ in 0..2 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| {
                        show(ui.ctx(), &mut state, &mut rt, &theme);
                    },
                );
                dashes = count_line_segments(&out.shapes);
                out.textures_delta.clear();
            }
            let height = ctx
                .memory(|m| m.area_rect(egui::Id::unique("prompt-modal")))
                .map_or(0.0, |r| r.height());
            let cloud_selected = state.modals.prompt.as_ref().unwrap().cloud_selected;
            (cloud_selected, dashes, height)
        };

        // Cloud variables usable: checkbox section renders and keeps the selection.
        let (on_selected, on_dashes, on_height) = run_prompt(true, true);
        assert!(on_selected, "cloud_selected must survive when cloud variables are usable");
        assert!(
            on_dashes > 10,
            "cloud section dashed divider must render when cloud variables are usable (dashes={on_dashes})"
        );

        // `can_use_cloud_variables == false` (e.g. tw-disable-cloud-variables addon).
        let (unavailable_selected, unavailable_dashes, unavailable_height) = run_prompt(false, true);
        assert!(
            !unavailable_selected,
            "hidden cloud option must force cloud_selected = false"
        );
        assert!(
            on_dashes >= unavailable_dashes + 30,
            "cloud section must be omitted when cloud variables are unavailable \
             (on={on_dashes}, off={unavailable_dashes})"
        );
        assert!(
            unavailable_height + 40.0 < on_height,
            "modal must shrink when the cloud section is omitted \
             (on={unavailable_height}, off={on_height})"
        );

        // `cloud_variables_enabled == false` (user disabled cloud variables in the Edit menu).
        let (disabled_selected, disabled_dashes, _) = run_prompt(true, false);
        assert!(
            !disabled_selected,
            "disabled cloud variables must force cloud_selected = false"
        );
        assert!(
            on_dashes >= disabled_dashes + 30,
            "cloud section must be omitted when cloud variables are disabled \
             (on={on_dashes}, off={disabled_dashes})"
        );
    }

    /// Runs one egui frame (text measurement needs a live font atlas) and lets `f` inspect the
    /// rendered context.
    fn run_frame(ctx: &egui::Context, f: impl FnOnce(&egui::Context)) {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 720.0));
        let mut f = Some(f);
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                if let Some(f) = f.take() {
                    f(ui.ctx());
                }
            },
        )
        .drop_without_applying_deltas();
    }

    #[test]
    fn scope_options_keep_both_labels_on_one_line() {
        let _locale = crate::target_pane::locale_test_guard();
        let ctx = egui::Context::default();
        let theme = Theme::default();
        theme.install(&ctx);
        // .body padding 1.5rem 2.25rem inside the 360px prompt (prompt.css:5,10) minus borders.
        let content = Rect::from_min_size(pos2(496.0, 300.0), vec2(WIDTH - 2.0 * 36.0, 0.0));
        let style = TextStyle::gui(16.0);
        let global = "For all sprites";
        let local = "For this sprite only";

        run_frame(&ctx, |ctx| {
            let (global_col, local_col, wrap) =
                scope_option_columns(ctx, content, global, local, style, false);
            assert_eq!(
                global_col.left(),
                content.left(),
                "first label starts at the row's left edge"
            );
            assert!(
                (local_col.right() - content.right()).abs() <= 0.5,
                "second label is right-aligned by justify-content: space-between, got {local_col:?}"
            );
            let lines = |value: &str, wrap: f32| {
                text::layout(ctx, value, style, Overflow::Wrap(wrap)).lines.len()
            };
            assert_eq!(lines(global, wrap), 1, "For all sprites must stay on one line");
            assert_eq!(
                lines(local, wrap),
                1,
                "For this sprite only must stay on one line (wrap width {wrap})"
            );
            // Sanity: the same text still wraps when the available width is small, so the
            // single-line result above is not an artifact of layout never wrapping.
            assert!(lines(local, 60.0) > 1);
        });
    }

    #[test]
    fn scope_options_fall_back_to_wrapped_half_columns_when_too_long() {
        let _locale = crate::target_pane::locale_test_guard();
        let ctx = egui::Context::default();
        let theme = Theme::default();
        theme.install(&ctx);
        let content = Rect::from_min_size(pos2(496.0, 300.0), vec2(WIDTH - 2.0 * 36.0, 0.0));
        let style = TextStyle::gui(16.0);
        run_frame(&ctx, |ctx| {
            let (global_col, local_col, wrap) = scope_option_columns(
                ctx,
                content,
                "For all sprites in this project",
                "For this sprite only in this project",
                style,
                false,
            );
            assert_eq!(global_col.left(), content.left());
            assert!(
                (global_col.right() - local_col.left()).abs() <= 12.5,
                "half columns keep the 12px gap"
            );
            assert!(wrap < content.width() / 2.0, "wrapped columns get half the row width");
        });
    }
}
