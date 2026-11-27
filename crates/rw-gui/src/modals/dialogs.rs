//! 確認ダイアログ、Invalid project、Restore Points、About。

use egui::{
    Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use rw_bridge::Runtime;
use rw_core::{AppState, Command, ModalKind};
use rw_theme::Theme;

use super::frame::{self, Palette};

/// これらのモーダルはすべてこの関数で描く。
pub fn show(
    ctx: &egui::Context,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    kind: ModalKind,
) {
    match kind {
        ModalKind::Confirm => confirm(ctx, state, theme),
        ModalKind::InvalidProject => invalid_project(ctx, state, rt, theme),
        ModalKind::RestorePoints => restore_points(ctx, state, rt, theme),
        ModalKind::About => about(ctx, state, rt, theme),
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Confirm
// ---------------------------------------------------------------------------

fn confirm(ctx: &egui::Context, state: &mut AppState, theme: &Theme) {
    let pal = frame::palette(theme);
    let Some(request) = state.modals.confirm.clone() else {
        state.modals.close();
        return;
    };
    let spec = frame::ModalSpec::new(request.title.clone()).width(480.0);
    let mut confirmed: Option<bool> = None;
    {
        let frame = frame::modal(ctx, theme, "confirm-modal", &spec, |ui, body| {
            let content = Rect::from_min_size(
                pos2(body.left() + 36.0, body.top() + 24.0),
                vec2(body.width() - 72.0, body.height() - 24.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                ui.set_width(content.width());
                let galley = ui.ctx().fonts_mut(|f| {
                    f.layout(
                        request.message.clone(),
                        FontId::proportional(16.0),
                        Color32::WHITE,
                        content.width(),
                    )
                });
                let height = galley.size().y;
                ui.painter().galley(content.min, galley, pal.text_primary);
                let y = content.top() + height + 24.0;

                let ok_width = 80.0;
                let cancel_width = 80.0;
                let ok =
                    Rect::from_min_size(pos2(content.right() - ok_width, y), vec2(ok_width, 44.0));
                let cancel = Rect::from_min_size(
                    pos2(ok.left() - 8.0 - cancel_width, y),
                    vec2(cancel_width, 44.0),
                );
                let ok_resp = ui.interact(ok, ui.id().with("confirm-ok"), Sense::click());
                let fill = if request.danger {
                    pal.data_primary
                } else {
                    pal.looks_secondary
                };
                ui.painter().rect_filled(ok, CornerRadius::same(4), fill);
                ui.painter().text(
                    ok.center(),
                    Align2::CENTER_CENTER,
                    &request.confirm_label,
                    FontId::proportional(13.6),
                    pal.ui_white,
                );
                let cancel_resp =
                    ui.interact(cancel, ui.id().with("confirm-cancel"), Sense::click());
                ui.painter().rect(
                    cancel,
                    CornerRadius::same(4),
                    pal.ui_white,
                    Stroke::new(1.0, pal.ui_black_transparent),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    cancel.center(),
                    Align2::CENTER_CENTER,
                    rw_i18n::t("gui.prompt.cancel", "Cancel"),
                    FontId::proportional(13.6),
                    pal.text_primary,
                );
                if ok_resp.clicked() {
                    confirmed = Some(true);
                }
                if cancel_resp.clicked() {
                    confirmed = Some(false);
                }
                ui.allocate_rect(
                    Rect::from_min_size(
                        content.min,
                        vec2(content.width(), y + 44.0 + 24.0 - content.top()),
                    ),
                    Sense::hover(),
                );
            });
        });
        if frame.close {
            confirmed = Some(false);
        }
    }

    if let Some(value) = confirmed {
        state.modals.push_confirm_result(rw_core::ConfirmOutcome {
            id: request.id,
            confirmed: value,
        });
        state.modals.close();
    }
}

// ---------------------------------------------------------------------------
// Invalid project
// ---------------------------------------------------------------------------

fn invalid_project(ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    let pal = frame::palette(theme);
    let message = state.modals.invalid_project.clone().unwrap_or_default();
    let spec = frame::ModalSpec::new(rw_i18n::t("tw.invalidProject.title", "Error"))
        .width(480.0)
        .top(50.0);
    let mut close = false;
    let mut restore = false;
    {
        let frame = frame::modal(ctx, theme, "invalid-project-modal", &spec, |ui, body| {
            let content = Rect::from_min_size(
                pos2(body.left() + 36.0, body.top() + 24.0),
                vec2(body.width() - 72.0, body.height() - 48.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                ui.set_width(content.width());
                let mut y = content.top();
                y += paragraph(ui, content, y, &rw_i18n::t("tw.invalidProject.error", "Could not load project:"), &pal);

                let error_rect = Rect::from_min_size(pos2(content.left(), y), vec2(content.width(), 125.0));
                ui.painter().rect(
                    error_rect,
                    CornerRadius::same(8),
                    pal.ui_white,
                    Stroke::new(1.0, pal.ui_black_transparent),
                    StrokeKind::Inside,
                );
                let mut error_text = message.clone();
                if error_text.len() > 4000 {
                    error_text.truncate(4000);
                }
                ui.put(
                    error_rect.shrink(8.0),
                    egui::TextEdit::multiline(&mut error_text.as_str())
                        .id(egui::Id::new("invalid-project-error"))
                        .frame(egui::Frame::NONE)
                        .font(FontId::monospace(14.0))
                        .text_color(pal.text_primary)
                        .interactive(false)
                        .margin(egui::Margin::ZERO),
                );
                y += 125.0 + 16.0;

                if message.contains("Corrupted zip") || message.contains("uncompressed data size mismatch") {
                    y += paragraph(
                        ui,
                        content,
                        y,
                        &rw_i18n::t(
                            "tw.invalidProject.zipCorruption",
                            "This error often means that the file was corrupted, possibly due to a faulty storage device, power outage, or unplugging a USB drive without ejecting. Try using sb3fix to recover your project as it can fix this type of error.",
                        ),
                        &pal,
                    );
                } else if message.contains("validationError") {
                    y += paragraph(
                        ui,
                        content,
                        y,
                        &rw_i18n::t(
                            "tw.invalidProject.validationError",
                            "This error often means that a small part of the project has been corrupted, but that it is otherwise valid. This can be easy to fix, so please report it.",
                        ),
                        &pal,
                    );
                }

                y += paragraph(
                    ui,
                    content,
                    y,
                    &rw_i18n::t(
                        "tw.invalidProject.options",
                        "You may be able to recover an older version of the project from automatic restore points or other backups.",
                    ),
                    &pal,
                );

                let button = Rect::from_min_size(pos2(content.left(), y), vec2(190.0, 44.0));
                let resp = ui.interact(button, ui.id().with("view-restore-points"), Sense::click());
                ui.painter().rect_filled(button, CornerRadius::same(4), pal.looks_secondary);
                ui.painter().text(
                    button.center(),
                    Align2::CENTER_CENTER,
                    rw_i18n::t("tw.invalidProject.restorePoints", "View Restore Points"),
                    FontId::proportional(13.6),
                    pal.ui_white,
                );
                if resp.clicked() {
                    restore = true;
                }
                ui.allocate_rect(
                    Rect::from_min_size(content.min, vec2(content.width(), button.bottom() + 24.0 - content.top())),
                    Sense::hover(),
                );
            });
        });
        if frame.close {
            close = true;
        }
    }
    if restore {
        state.modals.close();
        state.modals.open(ModalKind::RestorePoints);
    } else if close {
        state.modals.close();
    }
    let _ = rt;
}

// ---------------------------------------------------------------------------
// Restore points
// ---------------------------------------------------------------------------

fn restore_points(ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    let pal = frame::palette(theme);
    let spec = frame::ModalSpec::new(rw_i18n::t("tw.restorePoints.title", "Restore Points"))
        .width(600.0)
        .top(50.0);
    let mut close = false;
    let mut create = false;
    let mut new_interval = state.modals.restore_points.interval_minutes;
    let mut delete_all = false;
    let mut load_index: Option<usize> = None;
    let mut delete_index: Option<usize> = None;
    let mut export_index: Option<usize> = None;
    {
        let points = state.modals.restore_points.clone();
        let frame = frame::modal(ctx, theme, "restore-points-modal", &spec, |ui, body| {
            let content = Rect::from_min_size(
                pos2(body.left() + 36.0, body.top() + 24.0),
                vec2(body.width() - 72.0, body.height() - 48.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                egui::ScrollArea::vertical()
                    .max_height((body.height() - 48.0).max(100.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(content.width());
                        let mut y = content.top();
                        y += paragraph(
                            ui,
                            content,
                            y,
                            &rw_i18n::t(
                                "tw.restorePoints.description",
                                "TurboWarp periodically saves restore points on your computer to help recover your project if you forget to save. This is intended as a last resort for recovery. Your computer may silently delete these restore points at any time. DO NOT rely on this feature.",
                            ),
                            &pal,
                        );
                        let interval_rect = Rect::from_min_size(
                            pos2(content.left(), y),
                            vec2(content.width(), 32.0),
                        );
                        ui.scope_builder(egui::UiBuilder::new().max_rect(interval_rect), |ui| {
                            ui.horizontal(|ui| {
                                ui.label(rw_i18n::t("tw.restorePoints.intervalOption", "Restore points are created"));
                                egui::ComboBox::from_id_salt("restore-point-interval")
                                    .selected_text(restore_interval_label(new_interval))
                                    .show_ui(ui, |ui| {
                                        for minutes in [1, 5, 10, 15, 30, 0] {
                                            ui.selectable_value(&mut new_interval, minutes, restore_interval_label(minutes));
                                        }
                                    });
                            });
                        });
                        y += 40.0;

                        let create_rect = Rect::from_min_size(
                            pos2(content.left(), y),
                            vec2(160.0, 32.0),
                        );
                        create = ui.put(
                            create_rect,
                            egui::Button::new(rw_i18n::t("tw.restorePoints.create", "Create Restore Point")),
                        ).clicked();
                        y += 44.0;

                        if points.points.is_empty() {
                            let _ = paragraph(
                                ui,
                                content,
                                y,
                                &rw_i18n::t("tw.restorePoints.empty", "No restore points found."),
                                &pal,
                            );
                        } else {
                            for (index, point) in points.points.iter().enumerate() {
                                let row = Rect::from_min_size(pos2(content.left(), y), vec2(content.width(), 91.0));
                                let hovered = ui.rect_contains_pointer(row);
                                ui.painter().rect(
                                    row,
                                    CornerRadius::same(8),
                                    pal.ui_white,
                                    Stroke::new(
                                        2.0,
                                        if hovered { pal.looks_secondary } else { pal.ui_black_transparent },
                                    ),
                                    StrokeKind::Inside,
                                );
                                // サムネイル（4:3 のプレースホルダ）
                                let thumb = Rect::from_min_size(
                                    pos2(row.left() + 8.0, row.top() + 8.0),
                                    vec2(100.0, 75.0),
                                );
                                ui.painter().rect_filled(thumb, CornerRadius::same(4), pal.ui_tertiary);
                                ui.painter().text(
                                    thumb.center(),
                                    Align2::CENTER_CENTER,
                                    "🐱",
                                    FontId::proportional(32.0),
                                    pal.text_primary,
                                );
                                let title = Rect::from_min_size(
                                    pos2(thumb.right() + 8.0, row.top() + 8.0),
                                    vec2(row.width() - 124.0, 24.0),
                                );
                                frame::text_left(ui, title, &point.label, 16.0, pal.text_primary);
                                let size = Rect::from_min_size(
                                    pos2(title.left(), title.bottom() + 4.0),
                                    vec2(title.width(), 20.0),
                                );
                                frame::text_left(ui, size, &format_bytes(point.size_bytes), 12.0, pal.text_primary);

                                // Load / Export / Delete
                                let buttons = [
                                    ("restore-load", "Load", pal.looks_secondary),
                                    ("restore-export", "Export", pal.ui_tertiary),
                                    ("restore-delete", "Delete", pal.data_primary),
                                ];
                                let mut bx = row.right() - 8.0 - 70.0;
                                for (id, label, _) in buttons.iter().rev() {
                                    let button = Rect::from_min_size(pos2(bx, row.center().y - 16.0), vec2(62.0, 32.0));
                                    let resp = ui.interact(
                                        button,
                                        ui.id().with((*id, index)),
                                        Sense::click(),
                                    );
                                    ui.painter().rect(
                                        button,
                                        CornerRadius::same(4),
                                        pal.ui_white,
                                        Stroke::new(1.0, pal.ui_black_transparent),
                                        StrokeKind::Inside,
                                    );
                                    frame::text_center(ui, button, label, 12.0, pal.text_primary);
                                    if resp.clicked() {
                                        match *id {
                                            "restore-load" => load_index = Some(index),
                                            "restore-export" => export_index = Some(index),
                                            _ => delete_index = Some(index),
                                        }
                                    }
                                    bx -= 62.0 + 8.0;
                                }
                                y += 91.0 + 8.0;
                            }

                            let total = points.total_size;
                            y += paragraph(
                                ui,
                                content,
                                y,
                                &format!(
                                    "{} {}",
                                    rw_i18n::t("tw.restorePoints.size", "Estimated storage used:"),
                                    format_bytes(total)
                                ),
                                &pal,
                            );
                            let delete_all_rect =
                                Rect::from_min_size(pos2(content.right() - 110.0, y), vec2(110.0, 40.0));
                            let resp = ui.interact(
                                delete_all_rect,
                                ui.id().with("restore-delete-all"),
                                Sense::click(),
                            );
                            ui.painter()
                                .rect_filled(delete_all_rect, CornerRadius::same(4), pal.data_primary);
                            ui.painter().text(
                                delete_all_rect.center(),
                                Align2::CENTER_CENTER,
                                rw_i18n::t("tw.restorePoints.deleteAll", "Delete All"),
                                FontId::proportional(13.6),
                                pal.ui_white,
                            );
                            if resp.clicked() {
                                delete_all = true;
                            }
                        }
                        ui.allocate_rect(
                            Rect::from_min_size(content.min, vec2(content.width(), y + 40.0 + 24.0 - content.top())),
                            Sense::hover(),
                        );
                    });
            });
        });
        if frame.close {
            close = true;
        }
    }

    if new_interval != state.modals.restore_points.interval_minutes {
        state.modals.restore_points.interval_minutes = new_interval;
        send(rt, "restorePoints.setInterval", serde_json::json!([new_interval]));
    }
    if create {
        send(rt, "restorePoints.create", serde_json::json!([]));
    }
    let action = load_index.map(|index| ("restorePoints.load", index))
        .or_else(|| export_index.map(|index| ("restorePoints.export", index)))
        .or_else(|| delete_index.map(|index| ("restorePoints.delete", index)));
    if let Some((method, index)) = action
        && let Some(point) = state.modals.restore_points.points.get(index)
    {
        send(rt, method, serde_json::json!([point.id]));
        close |= method == "restorePoints.load";
    }
    if delete_all {
        send(rt, "restorePoints.deleteAll", serde_json::json!([]));
    }
    if close {
        state.modals.close();
    }
}

fn restore_interval_label(minutes: u32) -> String {
    match minutes {
        0 => rw_i18n::t("tw.restorePoints.never", "never"),
        1 => rw_i18n::t("tw.restorePoints.1minute", "every minute"),
        n => format!("every {n} minutes"),
    }
}

fn send(rt: &mut dyn Runtime, method: &str, args: serde_json::Value) {
    rt.send(Command::Raw {
        method: method.into(),
        args_json: serde_json::to_string(&args).unwrap_or_default(),
    });
}

fn format_bytes(bytes: usize) -> String {
    const UNITS: [&str; 5] = ["B", "kB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

// ---------------------------------------------------------------------------
// About / Credits
// ---------------------------------------------------------------------------

fn about(ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    let pal = frame::palette(theme);
    let spec = frame::ModalSpec::new(rw_i18n::t("gui.menuBar.about", "About")).width(600.0);
    let mut close = false;
    let mut open: Option<&'static str> = None;
    {
        let frame = frame::modal(ctx, theme, "about-modal", &spec, |ui, body| {
            let content = Rect::from_min_size(
                pos2(body.left() + 36.0, body.top() + 24.0),
                vec2(body.width() - 72.0, body.height() - 48.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                ui.set_width(content.width());
                let mut y = content.top();
                y += paragraph(
                    ui,
                    content,
                    y,
                    "RustWarp is a Rust rewrite of the TurboWarp editor. TurboWarp is a Scratch mod that compiles projects to JavaScript to make them run fast.",
                    &pal,
                );
                y += paragraph(
                    ui,
                    content,
                    y,
                    "Scratch is a project of the Scratch Foundation, in collaboration with the Lifelong Kindergarten Group at the MIT Media Lab. It is available for free at scratch.mit.edu.",
                    &pal,
                );
                y += paragraph(
                    ui,
                    content,
                    y,
                    "RustWarp and TurboWarp are free software licensed under the GNU General Public License v3.0. This program comes with absolutely no warranty.",
                    &pal,
                );
                y += paragraph(ui, content, y, "Credits:", &pal);
                for line in [
                    "TurboWarp — GarboMuffin and contributors (turbowarp.org)",
                    "Scratch — Scratch Foundation and MIT Media Lab",
                    "egui / eframe — Emil Ernerfeldt and contributors",
                ] {
                    let rect = Rect::from_min_size(pos2(content.left() + 16.0, y), vec2(content.width() - 16.0, 22.0));
                    frame::text_left(ui, rect, line, 16.0, pal.text_primary);
                    y += 22.0;
                }
                y += 8.0;
                for (label, url) in [
                    ("turbowarp.org", "https://turbowarp.org/"),
                    ("github.com/TurboWarp/scratch-gui", "https://github.com/TurboWarp/scratch-gui"),
                    ("scratch.mit.edu", "https://scratch.mit.edu/"),
                ] {
                    let rect = Rect::from_min_size(pos2(content.left() + 16.0, y), vec2(content.width() - 16.0, 22.0));
                    let resp = ui.interact(rect, ui.id().with(("about-link", url)), Sense::click());
                    frame::text_left(ui, rect, label, 16.0, Color32::from_rgb(0x22, 0x55, 0xDD));
                    if resp.clicked() {
                        open = Some(url);
                    }
                    y += 22.0;
                }
                ui.allocate_rect(
                    Rect::from_min_size(content.min, vec2(content.width(), y + 24.0 - content.top())),
                    Sense::hover(),
                );
            });
        });
        if frame.close {
            close = true;
        }
    }
    if let Some(url) = open {
        send(rt, "openURL", serde_json::json!([url]));
    }
    if close {
        state.modals.close();
    }
}

fn paragraph(ui: &Ui, content: Rect, y: f32, text: &str, pal: &Palette) -> f32 {
    let galley = ui.ctx().fonts_mut(|f| {
        f.layout(
            text.to_owned(),
            FontId::proportional(16.0),
            pal.text_primary,
            content.width(),
        )
    });
    let height = galley.size().y;
    ui.painter()
        .galley(pos2(content.left(), y), galley, pal.text_primary);
    height + 16.0
}

/// About モーダルを開く。
pub fn open_about(state: &mut AppState) {
    state.modals.open(ModalKind::About);
}
