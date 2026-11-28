//! TurboWarp custom fonts modal (`components/tw-fonts-modal/`).

use egui::{Align2, Color32, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use rw_bridge::Runtime;
use rw_core::{AppState, Command, FontsModalScreen};
use rw_i18n::t;
use rw_theme::{
    TextInput, Theme,
    text::{self, Overflow, TextStyle},
};
use serde_json::json;

use super::frame::{self, ModalSpec};

const FALLBACKS: [&str; 5] = ["sans-serif", "serif", "monospace", "cursive", "fantasy"];

pub fn show(ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    let spec = ModalSpec::new(t("tw.fonts.title", "Fonts")).width(480.0);
    let pal = frame::palette(theme);
    let mut should_close = false;

    let result = frame::modal(ctx, theme, "tw-fonts-modal", &spec, |ui, _| {
        ui.spacing_mut().item_spacing = vec2(0.0, 12.0);
        let pad = 20.0;
        let inner_w = (ui.available_width() - pad * 2.0).max(200.0);
        egui::Frame::NONE
            .inner_margin(egui::Margin::same(pad as i8))
            .show(ui, |ui| {
                ui.set_width(inner_w);
                match state.modals.fonts.screen {
                    FontsModalScreen::Main => show_main(ui, state, rt, theme, &pal, inner_w),
                    FontsModalScreen::System => {
                        show_system(ui, state, rt, theme, &pal, inner_w);
                    }
                    FontsModalScreen::Custom => {
                        state.modals.fonts.screen = FontsModalScreen::Main;
                    }
                }
            });
    });

    if result.close {
        if state.modals.fonts.screen != FontsModalScreen::Main {
            state.modals.fonts.screen = FontsModalScreen::Main;
        } else {
            should_close = true;
        }
    }
    if should_close {
        state.modals.close();
    }
}

fn show_main(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    pal: &frame::Palette,
    width: f32,
) {
    if action_card(
        ui,
        width,
        &t("tw.fonts.system1", "Add a system font"),
        &t(
            "tw.fonts.system2",
            "May work in Scratch, but will not appear correctly for everyone.",
        ),
        pal,
    ) {
        state.modals.fonts.name.clear();
        state.modals.fonts.fallback = "sans-serif".into();
        state.modals.fonts.screen = FontsModalScreen::System;
    }

    if action_card(
        ui,
        width,
        &t("tw.fonts.custom1", "Add font from a file"),
        &t(
            "tw.fonts.custom2",
            "Usually will not work in Scratch. Supported formats: .ttf, .otf, .woff, .woff2.",
        ),
        pal,
    ) {
        rt.send(Command::Raw {
            method: "pickCustomFontFile".into(),
            args_json: "[]".into(),
        });
    }

    if state.costume_fonts.is_empty() {
        return;
    }

    ui.add_space(4.0);
    let mut delete_index = None;
    egui::ScrollArea::vertical()
        .max_height(220.0)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 8.0);
            for (index, font) in state.costume_fonts.iter().enumerate() {
                let (row, _) = ui.allocate_exact_size(vec2(width, 52.0), Sense::hover());
                ui.painter().rect(
                    row,
                    6.0,
                    pal.ui_white,
                    Stroke::new(1.0, pal.ui_black_transparent),
                    StrokeKind::Inside,
                );
                let name_style = TextStyle::custom_family(&font.family, 15.0);
                let max_name_w = (width - 90.0).max(60.0);
                let layout = text::layout(ui.ctx(), &font.name, name_style, Overflow::Ellipsis(max_name_w));
                layout.paint(
                    ui.painter(),
                    pos2(row.left() + 12.0, row.top() + 8.0),
                    theme.text_primary,
                );
                let detail = if font.system {
                    t("tw.fonts.system", "System font")
                } else {
                    let approx_bytes = font.data.as_deref().map_or(0, |b64| b64.len() * 3 / 4);
                    format_bytes(approx_bytes)
                };
                text::paint_aligned(
                    ui.painter(),
                    pos2(row.left() + 12.0, row.bottom() - 12.0),
                    Align2::LEFT_CENTER,
                    &detail,
                    TextStyle::gui(11.0),
                    theme.text_primary.gamma_multiply(0.65),
                );
                let del_rect = Rect::from_min_size(
                    pos2(row.right() - 68.0, row.center().y - 14.0),
                    vec2(58.0, 28.0),
                );
                let del_resp = ui
                    .interact(del_rect, ui.scope_id().with(("font-del", index)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                ui.painter().rect(
                    del_rect,
                    4.0,
                    if del_resp.hovered() {
                        pal.error_primary.gamma_multiply(0.15)
                    } else {
                        pal.ui_secondary
                    },
                    Stroke::new(1.0, pal.ui_black_transparent),
                    StrokeKind::Inside,
                );
                text::paint_aligned(
                    ui.painter(),
                    del_rect.center(),
                    Align2::CENTER_CENTER,
                    &t("paint.modeTools.delete", "Delete"),
                    TextStyle::gui(11.0).bold(),
                    pal.error_primary,
                );
                if del_resp.clicked() {
                    delete_index = Some(index);
                }
            }
        });
    if let Some(index) = delete_index {
        rt.send(Command::Raw {
            method: "deleteFont".into(),
            args_json: json!([index]).to_string(),
        });
    }
}

fn show_system(
    ui: &mut Ui,
    state: &mut AppState,
    rt: &mut dyn Runtime,
    theme: &Theme,
    pal: &frame::Palette,
    width: f32,
) {
    let info = t(
        "tw.fonts.system.name",
        "Type in the name of any font built in to your computer. The font may not appear correctly for everyone.",
    );
    let info_layout = text::layout(ui.ctx(), &info, TextStyle::gui(12.0), Overflow::Wrap(width));
    let (info_rect, _) = ui.allocate_exact_size(vec2(width, info_layout.size.y), Sense::hover());
    info_layout.paint(ui.painter(), info_rect.min, theme.text_primary);

    let (input_rect, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
    ui.painter().rect(
        input_rect,
        6.0,
        theme.input_background,
        Stroke::new(1.0, pal.ui_black_transparent),
        StrokeKind::Inside,
    );
    let mut input_ui = ui.new_child(egui::UiBuilder::new().max_rect(input_rect));
    input_ui.add(
        TextInput::unframed(
            &mut state.modals.fonts.name,
            input_rect.shrink2(vec2(10.0, 0.0)),
            TextStyle::gui(13.0),
            theme.text_primary,
        )
        .id(ui.scope_id().with("tw-fonts-system-name")),
    );

    if !state.modals.fonts.name.trim().is_empty() {
        let preview_family = format!(
            "{}, {}",
            state.modals.fonts.name.trim(),
            state.modals.fonts.fallback
        );
        let (prev_rect, _) = ui.allocate_exact_size(vec2(width, 48.0), Sense::hover());
        ui.painter().rect(
            prev_rect,
            6.0,
            pal.ui_secondary,
            Stroke::new(1.0, pal.ui_black_transparent),
            StrokeKind::Inside,
        );
        let prev_layout = text::layout(
            ui.ctx(),
            "The quick brown fox jumps over the lazy dog",
            TextStyle::custom_family(&preview_family, 16.0),
            Overflow::Ellipsis(width - 20.0),
        );
        prev_layout.paint(
            ui.painter(),
            pos2(prev_rect.left() + 10.0, prev_rect.center().y - prev_layout.size.y / 2.0),
            theme.text_primary,
        );
    }

    // Fallback family selector
    let (fb_row, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    let mut x = fb_row.left();
    for fallback in FALLBACKS {
        let style = TextStyle::gui(11.0).bold();
        let w = text::measure(ui.ctx(), fallback, style).x + 16.0;
        let rect = Rect::from_min_size(pos2(x, fb_row.top()), vec2(w, 26.0));
        let selected = state.modals.fonts.fallback == fallback;
        let resp = ui
            .interact(rect, ui.scope_id().with(("fb", fallback)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().rect(
            rect,
            4.0,
            if selected {
                pal.looks_secondary
            } else {
                pal.ui_secondary
            },
            Stroke::new(1.0, pal.ui_black_transparent),
            StrokeKind::Inside,
        );
        text::paint_aligned(
            ui.painter(),
            rect.center(),
            Align2::CENTER_CENTER,
            fallback,
            style,
            if selected {
                Color32::WHITE
            } else {
                theme.text_primary
            },
        );
        if resp.clicked() {
            state.modals.fonts.fallback = fallback.into();
        }
        x += w + 6.0;
    }

    // Action buttons (Back / Add)
    let (btn_row, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
    let can_add = !state.modals.fonts.name.trim().is_empty();
    let add_rect = Rect::from_min_size(pos2(btn_row.right() - 88.0, btn_row.top()), vec2(88.0, 34.0));
    let back_rect = Rect::from_min_size(pos2(add_rect.left() - 96.0, btn_row.top()), vec2(88.0, 34.0));

    let back_resp = ui
        .interact(back_rect, ui.scope_id().with("tw-fonts-back"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect(
        back_rect,
        4.0,
        pal.ui_secondary,
        Stroke::new(1.0, pal.ui_black_transparent),
        StrokeKind::Inside,
    );
    text::paint_aligned(
        ui.painter(),
        back_rect.center(),
        Align2::CENTER_CENTER,
        &t("gui.prompt.cancel", "Cancel"),
        TextStyle::gui(12.0).bold(),
        theme.text_primary,
    );
    if back_resp.clicked() {
        state.modals.fonts.screen = FontsModalScreen::Main;
    }

    let add_resp = ui.interact(
        add_rect,
        ui.scope_id().with("tw-fonts-add"),
        if can_add { Sense::click() } else { Sense::hover() },
    );
    let add_resp = if can_add {
        add_resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        add_resp
    };
    ui.painter().rect_filled(
        add_rect,
        4.0,
        pal.looks_secondary
            .gamma_multiply(if can_add { 1.0 } else { 0.45 }),
    );
    text::paint_aligned(
        ui.painter(),
        add_rect.center(),
        Align2::CENTER_CENTER,
        &t("tw.fonts.add", "Add"),
        TextStyle::gui(12.0).bold(),
        Color32::WHITE,
    );
    if can_add && add_resp.clicked() {
        rt.send(Command::Raw {
            method: "addSystemFont".into(),
            args_json: json!([state.modals.fonts.name.trim(), state.modals.fonts.fallback]).to_string(),
        });
        state.modals.fonts.name.clear();
        state.modals.fonts.screen = FontsModalScreen::Main;
    }
}

fn action_card(
    ui: &mut Ui,
    width: f32,
    title: &str,
    subtitle: &str,
    pal: &frame::Palette,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 64.0), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect(
        rect,
        8.0,
        if response.hovered() {
            pal.looks_transparent
        } else {
            pal.ui_secondary
        },
        Stroke::new(
            1.0,
            if response.hovered() {
                pal.looks_secondary
            } else {
                pal.ui_black_transparent
            },
        ),
        StrokeKind::Inside,
    );
    text::paint_aligned(
        ui.painter(),
        pos2(rect.left() + 14.0, rect.top() + 20.0),
        Align2::LEFT_CENTER,
        title,
        TextStyle::gui(14.0).bold(),
        pal.text_primary,
    );
    let sub_layout = text::layout(
        ui.ctx(),
        subtitle,
        TextStyle::gui(11.0),
        Overflow::Ellipsis(width - 28.0),
    );
    sub_layout.paint(
        ui.painter(),
        pos2(rect.left() + 14.0, rect.top() + 36.0),
        pal.text_primary.gamma_multiply(0.75),
    );
    response.clicked()
}

fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}
