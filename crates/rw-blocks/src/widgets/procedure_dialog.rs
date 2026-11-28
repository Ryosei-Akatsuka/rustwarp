use super::*;
use crate::definitions::Shape;
use crate::geometry::{NOTCH_HEIGHT, Outline, STACK_HEIGHT};

const PREVIEW_SCALE: f32 = 0.9;

impl Editor {
    pub(super) fn show_procedure_dialog(
        &mut self,
        ui: &egui::Ui,
        theme: &Theme,
        procedure: &mut Procedure,
    ) -> (bool, bool) {
        let id = WidgetId::unique((&self.instance_key, "procedure-dialog"));
        let screen = ui.ctx().content_rect();
        let width = 700.0_f32.min(screen.width() - 8.0).max(1.0);
        let area = egui::Modal::default_area(id)
            .anchor(Align2::CENTER_TOP, vec2(0.0, 50.0))
            .fade_in(false);
        let frame = Frame::NONE
            .stroke(Stroke::new(4.0, theme.ui_white_transparent))
            .corner_radius(8);
        let response = egui::Modal::new(id)
            .area(area)
            .frame(frame)
            .backdrop_color(theme.ui_modal_overlay)
            .show(ui.ctx(), |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let (rect, _) = ui.allocate_exact_size(vec2(width, 523.0), Sense::hover());
                let header = Rect::from_min_size(rect.min, vec2(width, 50.0));
                ui.painter().rect_filled(
                    header,
                    egui::CornerRadius {
                        nw: 4,
                        ne: 4,
                        ..Default::default()
                    },
                    theme.ui_modal_header_background,
                );
                let title = rw_i18n::t("gui.customProcedures.myblockModalTitle", "Make a Block");
                dialog_text(
                    ui,
                    header.center(),
                    &title,
                    TextStyle::gui(16.0),
                    theme.ui_modal_header_foreground,
                );
                let close_center = header.right_center() - vec2(30.0, 0.0);
                let close_rect = Rect::from_center_size(close_center, Vec2::splat(28.0));
                let close = ui
                    .interact(close_rect, id.with("close"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let shadow = if close.hovered() { 4.0 } else { 2.0 };
                let radius = if close.hovered() { 15.4 } else { 14.0 };
                ui.painter()
                    .circle_filled(close_center, radius, theme.ui_black_transparent);
                ui.painter().circle_stroke(
                    close_center,
                    radius + shadow / 2.0,
                    Stroke::new(shadow, theme.ui_black_transparent),
                );
                let cross = Stroke::new(2.5, theme.ui_modal_header_foreground);
                for y in [-3.0, 3.0] {
                    let offset = vec2(3.0, y);
                    ui.painter()
                        .line_segment([close_center - offset, close_center + offset], cross);
                }

                let preview = Rect::from_min_size(header.left_bottom(), vec2(width, 200.0));
                ui.painter().rect_filled(preview, 0.0, theme.ui_primary);
                let enter = self.draw_procedure_preview(ui, preview, procedure, theme);

                let body = Rect::from_min_max(preview.left_bottom(), rect.max);
                ui.painter().rect_filled(
                    body,
                    egui::CornerRadius {
                        sw: 4,
                        se: 4,
                        ..Default::default()
                    },
                    theme.ui_modal_background,
                );
                let inset = 36.0_f32.min(width * 0.1);
                let content = body.shrink2(vec2(inset, 24.0));
                let card_width = ((content.width() - 32.0) / 3.0).max(1.0);
                for (i, (label_id, label, detail_id, detail, icon)) in [
                    (
                        "gui.customProcedures.addAnInputNumberText",
                        "Add an input",
                        "gui.customProcedures.numberTextType",
                        "number or text",
                        rw_theme::gui_asset!("components/custom-procedures/icon--text-input.svg"),
                    ),
                    (
                        "gui.customProcedures.addAnInputBoolean",
                        "Add an input",
                        "gui.customProcedures.booleanType",
                        "boolean",
                        rw_theme::gui_asset!(
                            "components/custom-procedures/icon--boolean-input.svg"
                        ),
                    ),
                    (
                        "gui.customProcedures.addALabel",
                        "Add a label",
                        "",
                        "",
                        rw_theme::gui_asset!("components/custom-procedures/icon--label.svg"),
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    let card = Rect::from_min_size(
                        content.min + vec2(i as f32 * (card_width + 16.0), 0.0),
                        vec2(card_width, 132.0),
                    );
                    let response = ui
                        .interact(card, id.with(("add", i)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.hovered() {
                        ui.painter()
                            .rect_filled(card.expand(4.0), 12.0, theme.looks_transparent);
                    }
                    ui.painter().rect(
                        card,
                        8.0,
                        theme.ui_white,
                        Stroke::new(
                            2.0,
                            if response.hovered() {
                                theme.looks_secondary
                            } else {
                                theme.ui_black_transparent
                            },
                        ),
                        StrokeKind::Inside,
                    );
                    image(
                        ui.painter(),
                        icon,
                        Rect::from_center_size(
                            card.center_top() + vec2(0.0, 42.0),
                            vec2(48.0 * 50.0 / 43.0, 48.0),
                        ),
                    );
                    #[cfg(target_arch = "wasm32")]
                    if i == 2 {
                        // The SVG loader lacks the browser's Helvetica Neue.
                        dialog_text(
                            ui,
                            card.center_top() + vec2(0.0, 41.0),
                            "text",
                            TextStyle::gui(12.0 * 48.0 / 49.0).bold(),
                            Color32::WHITE,
                        );
                    }
                    dialog_text(
                        ui,
                        card.center_top() + vec2(0.0, 86.5),
                        &rw_i18n::t(label_id, label),
                        TextStyle::gui(16.0).bold(),
                        theme.ui_modal_foreground,
                    );
                    if !detail_id.is_empty() {
                        dialog_text(
                            ui,
                            card.center_top() + vec2(0.0, 105.0),
                            &rw_i18n::t(detail_id, detail),
                            TextStyle::gui(16.0),
                            theme.ui_modal_foreground,
                        );
                    }
                    if response.clicked() {
                        let new_part = match i {
                            0 | 1 => Part::Input {
                                kind: if i == 0 { 's' } else { 'b' },
                                name: rw_i18n::t(detail_id, detail),
                                id: self.new_id(),
                            },
                            _ => Part::Label("label text".into()),
                        };
                        let insert_after = self
                            .addon_settings
                            .as_deref()
                            .is_some_and(rw_addons::SettingsStore::insert_custom_inputs_after);
                        let insert_at = if insert_after {
                            procedure
                                .selected_part
                                .map_or(procedure.parts.len(), |sel| {
                                    (sel + 1).min(procedure.parts.len())
                                })
                        } else {
                            procedure.parts.len()
                        };
                        procedure.parts.insert(insert_at, new_part);
                        procedure.focus_part = Some(insert_at);
                        procedure.selected_part = Some(insert_at);
                    }
                }

                let checkbox =
                    Rect::from_min_size(content.min + vec2(3.0, 151.0), Vec2::splat(13.0));
                let label = rw_i18n::t(
                    "gui.customProcedures.runWithoutScreenRefresh",
                    "Run without screen refresh",
                );
                let label_style = TextStyle::gui(16.0);
                let label_width = rw_theme::text::measure(ui.ctx(), &label, label_style).x;
                let mut checkbox_target = checkbox.expand(3.0);
                checkbox_target.extend_with_x(checkbox.right() + 3.0 + label_width);
                if ui
                    .interact(checkbox_target, id.with("warp"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    procedure.warp = !procedure.warp;
                }
                ui.painter().rect(
                    checkbox,
                    2.0,
                    if procedure.warp {
                        theme.looks_secondary
                    } else {
                        theme.input_background
                    },
                    Stroke::new(
                        1.0,
                        if procedure.warp {
                            Color32::TRANSPARENT
                        } else {
                            theme.ui_black_transparent
                        },
                    ),
                    StrokeKind::Inside,
                );
                if procedure.warp {
                    ui.painter().add(egui::Shape::line(
                        vec![
                            checkbox.min + vec2(3.0, 7.0),
                            checkbox.min + vec2(5.5, 9.5),
                            checkbox.min + vec2(10.0, 4.0),
                        ],
                        Stroke::new(1.5, Color32::WHITE),
                    ));
                }
                render::paint_text(
                    ui.painter(),
                    checkbox.right_center() + vec2(3.0, 0.0),
                    Align2::LEFT_CENTER,
                    &label,
                    label_style,
                    theme.ui_modal_foreground,
                );

                let ok = rw_i18n::t("gui.customProcedures.ok", "OK");
                let cancel = rw_i18n::t("gui.customProcedures.cancel", "Cancel");
                let style = TextStyle::gui(13.6).bold();
                let ok_width = rw_theme::text::measure(ui.ctx(), &ok, style).x + 32.0;
                let cancel_width = rw_theme::text::measure(ui.ctx(), &cancel, style).x + 34.0;
                let ok_rect = Rect::from_min_size(
                    pos2(content.right() - ok_width, content.bottom() - 41.0),
                    vec2(ok_width, 40.0),
                );
                let cancel_rect = Rect::from_min_size(
                    pos2(ok_rect.left() - 8.0 - cancel_width, ok_rect.top() - 1.0),
                    vec2(cancel_width, 42.0),
                );
                ui.painter()
                    .rect_filled(ok_rect, 4.0, theme.looks_secondary);
                ui.painter().rect(
                    cancel_rect,
                    4.0,
                    Color32::WHITE,
                    Stroke::new(1.0, theme.ui_black_transparent),
                    StrokeKind::Inside,
                );
                dialog_text(ui, ok_rect.center(), &ok, style, Color32::WHITE);
                dialog_text(ui, cancel_rect.center(), &cancel, style, Color32::BLACK);
                // Tab order: Cancel before OK (matching scratch-gui custom-procedures.jsx).
                let cancel_clicked = ui
                    .interact(cancel_rect, id.with("cancel"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked();
                let ok_clicked = ui
                    .interact(ok_rect, id.with("ok"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked();
                (enter || ok_clicked, close.clicked() || cancel_clicked)
            });
        (
            response.inner.0,
            response.inner.1 || response.should_close(),
        )
    }

    fn draw_procedure_preview(
        &self,
        ui: &mut egui::Ui,
        preview: Rect,
        procedure: &mut Procedure,
        theme: &Theme,
    ) -> bool {
        let id = WidgetId::unique((&self.instance_key, "procedure-dialog"));
        let palette = Palette::new(
            theme,
            self.options.dark_blocks || theme.blocks == BlockTheme::Dark,
            self.options.high_contrast_blocks || theme.blocks == BlockTheme::HighContrast,
        );
        let colors = palette.category("more");
        let scale = PREVIEW_SCALE;
        let style = TextStyle::new(Font::Blocks, 16.0 * scale).weight(Weight::Medium);
        let fields: Vec<_> = procedure
            .parts
            .iter()
            .map(|part| {
                let (name, padding) = match part {
                    Part::Label(name) => (name, 22.0),
                    Part::Input {
                        name, kind: 'b', ..
                    } => (name, 52.0),
                    Part::Input { name, .. } => (name, 34.0),
                };
                (rw_theme::text::measure(ui.ctx(), name, style).x / scale + padding).max(40.0)
            })
            .collect();
        let width =
            (56.0 + fields.iter().sum::<f32>() + fields.len().saturating_sub(1) as f32 * 6.0)
                .max(64.0);
        let height = STACK_HEIGHT + NOTCH_HEIGHT;
        let scaled_size = vec2(width, height) * scale;
        let painter = ui.painter().with_clip_rect(preview);
        // The declaration editor uses Scratch Blocks' 0.9 workspace scale.
        let start = preview.min + (preview.size() * scale - scaled_size) / 2.0;
        let start = pos2(start.x.min(preview.right() - scaled_size.x - 12.0), start.y);
        let content = Rect::from_min_size((start - preview.min).to_pos2(), scaled_size);
        procedure.pan = preview_scrollbars(ui, id, preview, content, procedure.pan, palette);
        let origin = start + procedure.pan;
        let view = View {
            origin,
            zoom: scale,
        };
        let outline = Outline {
            size: vec2(width, STACK_HEIGHT),
            shape: Shape::Stack,
            mouths: Vec::new(),
            define_hat: false,
            rtl: rw_i18n::is_rtl(),
            scale: rw_addons::theme::ShapeScale::DEFAULT,
            cat_ears: false,
        };
        let path: Vec<_> = outline
            .points()
            .into_iter()
            .map(|point| view.point(point))
            .collect();
        let mut mesh = egui::Mesh::default();
        layout::tessellate(
            &mut mesh,
            &path,
            Vec2::ZERO,
            colors[0],
            Stroke::new(scale, colors[2]),
        );
        painter.add(egui::Shape::mesh(mesh));

        let reorder_enabled = self
            .addon_settings
            .as_deref()
            .is_some_and(rw_addons::SettingsStore::reorder_custom_inputs);
        let hover = ui.ctx().pointer_hover_pos();
        let mut left = 48.0;
        let mut remove = None;
        let mut shift: Option<(usize, usize)> = None;
        let mut enter = false;
        let part_count = procedure.parts.len();
        let focus_part = procedure.focus_part.take();
        if procedure
            .selected_part
            .is_some_and(|sel| sel >= part_count)
        {
            procedure.selected_part = part_count.checked_sub(1);
        }
        for (index, (part, width)) in procedure.parts.iter_mut().zip(fields).enumerate() {
            let field = view.rect(Rect::from_min_size(pos2(left, 8.0), vec2(width, 32.0)));
            left += width + 6.0;
            let part_id = id.with(("part", index));
            let has_edit_focus =
                focus_part == Some(index) || ui.memory(|memory| memory.has_focus(part_id));
            if has_edit_focus {
                procedure.selected_part = Some(index);
            }
            let active = has_edit_focus || procedure.selected_part == Some(index);
            let focused = has_edit_focus;
            let (name, shape) = match part {
                Part::Label(name) => (name, None),
                Part::Input {
                    name, kind: 'b', ..
                } => (name, Some(Shape::Boolean)),
                Part::Input { name, .. } => (name, Some(Shape::Round)),
            };
            let radius = if shape == Some(Shape::Round) {
                16.0 * scale
            } else {
                4.0 * scale
            };
            if focused || shape != Some(Shape::Boolean) {
                if focused {
                    painter.rect_stroke(
                        field.expand(3.0 * scale),
                        radius + 2.0 * scale,
                        Stroke::new(2.0 * scale, colors[2]),
                        StrokeKind::Middle,
                    );
                }
                painter.rect(
                    field,
                    radius,
                    if focused {
                        theme.input_background
                    } else {
                        colors[2]
                    },
                    Stroke::new(scale, colors[2]),
                    StrokeKind::Outside,
                );
            } else {
                let outline = Outline {
                    size: field.size(),
                    shape: Shape::Boolean,
                    mouths: Vec::new(),
                    define_hat: false,
                    rtl: false,
                    scale: rw_addons::theme::ShapeScale::DEFAULT,
                    cat_ears: false,
                };
                let mut mesh = egui::Mesh::default();
                layout::tessellate(
                    &mut mesh,
                    &outline.points(),
                    field.min.to_vec2(),
                    colors[2],
                    Stroke::NONE,
                );
                painter.add(egui::Shape::mesh(mesh));
            }
            if field.intersects(preview) {
                let edit = rw_theme::TextInput::unframed(
                    name,
                    field.shrink2(vec2(4.0, 0.0)),
                    style,
                    if focused {
                        theme.text_primary
                    } else {
                        palette.get("text").gamma_multiply(0.95)
                    },
                )
                .id(part_id)
                .centered(true);
                let response = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(preview), |ui| {
                        ui.set_clip_rect(preview);
                        ui.visuals_mut().selection.bg_fill = Color32::from_rgb(179, 215, 255);
                        ui.add(edit)
                    })
                    .inner;
                if focus_part == Some(index) {
                    response.request_focus();
                    if let Some(mut edit_state) = egui::TextEdit::load_state(ui.ctx(), response.id)
                    {
                        edit_state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                egui::text::CCursor::new(name.chars().count()),
                            )));
                        egui::TextEdit::store_state(ui.ctx(), response.id, edit_state);
                    }
                }
                if response.has_focus() || response.gained_focus() {
                    procedure.selected_part = Some(index);
                }
                enter |= response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            }
            let controls_y = field.top() - 28.0;
            let delete = Rect::from_center_size(
                pos2(field.center().x, controls_y),
                Vec2::splat(24.0 * scale),
            );
            if part_count > 1 {
                let button = ui
                    .interact(delete, id.with(("remove", index)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if active || button.hovered() || hover.is_some_and(|point| field.contains(point)) {
                    render::paint_media(&painter, "icons/remove.svg", delete);
                }
                if button.clicked() {
                    remove = Some(index);
                }
            }
            if reorder_enabled && part_count > 1 && active {
                let arrow_dx = 24.0;
                let arrow_size = vec2(24.0, 28.0);
                let orange = Color32::from_rgb(0xFF, 0x66, 0x1A);

                let left_rect = Rect::from_center_size(
                    pos2(field.center().x - arrow_dx, controls_y),
                    arrow_size,
                );
                let can_left = index > 0;
                let left_btn = ui.interact(
                    left_rect,
                    id.with(("shift-left", index)),
                    if can_left {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                if can_left && left_btn.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let left_color = if can_left {
                    orange
                } else {
                    orange.gamma_multiply(0.35)
                };
                let lc = left_rect.center();
                painter.add(egui::Shape::line(
                    vec![
                        lc + vec2(4.0, -8.5),
                        lc + vec2(-4.0, -0.5),
                        lc + vec2(4.0, 8.5),
                    ],
                    Stroke::new(2.0, left_color),
                ));
                if can_left && left_btn.clicked() {
                    shift = Some((index, index - 1));
                }

                let right_rect = Rect::from_center_size(
                    pos2(field.center().x + arrow_dx, controls_y),
                    arrow_size,
                );
                let can_right = index + 1 < part_count;
                let right_btn = ui.interact(
                    right_rect,
                    id.with(("shift-right", index)),
                    if can_right {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                if can_right && right_btn.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let right_color = if can_right {
                    orange
                } else {
                    orange.gamma_multiply(0.35)
                };
                let rc = right_rect.center();
                painter.add(egui::Shape::line(
                    vec![
                        rc + vec2(-4.0, -8.5),
                        rc + vec2(4.0, -0.5),
                        rc + vec2(-4.0, 8.5),
                    ],
                    Stroke::new(2.0, right_color),
                ));
                if can_right && right_btn.clicked() {
                    shift = Some((index, index + 1));
                }
            }
        }
        if let Some(index) = remove {
            procedure.parts.remove(index);
            procedure.selected_part = None;
            procedure.focus_part = None;
        } else if let Some((from, to)) = shift
            && let Some(settings) = self.addon_settings.as_deref()
            && settings.update_procedure_order(&mut procedure.parts, from, to)
        {
            procedure.focus_part = Some(to);
            procedure.selected_part = Some(to);
            ui.ctx().request_repaint();
        }
        enter
    }
}

fn preview_scrollbars(
    ui: &egui::Ui,
    id: WidgetId,
    preview: Rect,
    content: Rect,
    mut pan: Vec2,
    palette: Palette,
) -> Vec2 {
    if preview.width() <= 12.0 {
        return pan;
    }
    let (min, max) = input::scroll_limits(content, preview.size());
    pan = pan.clamp(min, max);
    for horizontal in [true, false] {
        let axis = usize::from(!horizontal);
        let track = if horizontal {
            Rect::from_min_max(
                preview.left_bottom() + vec2(0.5, -11.5),
                preview.right_bottom() - vec2(11.5, 0.5),
            )
        } else {
            Rect::from_min_max(
                preview.right_top() + vec2(-11.5, 0.5),
                preview.right_bottom() - vec2(0.5, 11.5),
            )
        };
        let limit = max[axis] - min[axis];
        let bar = input::Scrollbar::new(
            track,
            horizontal,
            false,
            limit,
            preview.size()[axis],
            max[axis] - pan[axis],
        );
        let handle = ui.interact(bar.handle, id.with(("scroll-handle", axis)), Sense::drag());
        if handle.dragged() {
            let travel = (bar.track.size()[axis] - bar.handle.size()[axis]).max(1.0);
            pan[axis] = (pan[axis]
                - ui.input(|input| input.pointer.delta()[axis]) * limit / travel)
                .clamp(min[axis], max[axis]);
        }
        let color = palette.get(if handle.hovered() {
            "scrollbarHover"
        } else {
            "scrollbar"
        });
        ui.painter().rect_filled(bar.handle, 3.0, color);
    }
    pan
}

fn dialog_text(ui: &egui::Ui, center: Pos2, value: &str, style: TextStyle, color: Color32) {
    render::paint_text(
        ui.painter(),
        center,
        Align2::CENTER_CENTER,
        value,
        style,
        color,
    );
}
