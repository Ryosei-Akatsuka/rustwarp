//! `components/tw-unknown-platform-modal/` implementation (GPL-3.0).

use std::time::Duration;

use egui::{Align2, Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use rw_bridge::Runtime;
use rw_core::{AppState, Command};
use rw_theme::{
    Theme,
    text::{self, Overflow, TextStyle},
};

use super::frame;

const WIDTH: f32 = 480.0;
const BUTTON_DELAY_SECS: f64 = 1.0;

fn platform_to_string(name: Option<&str>, url: Option<&str>) -> String {
    match (name.filter(|s| !s.is_empty()), url.filter(|s| !s.is_empty())) {
        (Some(n), Some(u)) => format!("\"{n} ({u})\""),
        (Some(n), None) => format!("\"{n}\""),
        (None, Some(u)) => format!("\"{u}\""),
        (None, None) => "\"(?)\"".to_owned(),
    }
}

pub fn show(ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    let Some(prompt_id) = state.modals.unknown_platform.as_ref().map(|s| s.id) else {
        state.modals.close();
        return;
    };

    let now = ctx.input(|i| i.time);
    let (can_close, details) = {
        let up = state.modals.unknown_platform.as_mut().expect("unknown_platform");
        let opened_at = *up.opened_at.get_or_insert(now);
        let elapsed = (now - opened_at).max(0.0);
        let ready = if elapsed < BUTTON_DELAY_SECS {
            ctx.request_repaint_after(Duration::from_secs_f64((BUTTON_DELAY_SECS - elapsed).max(0.02)));
            false
        } else {
            true
        };
        (ready, platform_to_string(up.name.as_deref(), up.url.as_deref()))
    };

    let pal = frame::palette(theme);
    let spec = frame::ModalSpec::new(rw_i18n::t("tw.unknownPlatform.title", "Unknown Platform"))
        .width(WIDTH)
        .top(50.0)
        .close_on_escape(can_close);

    let mut acknowledged = false;
    let frame_res = frame::modal(ctx, theme, "unknown-platform-modal", &spec, |ui, body| {
        let content = Rect::from_min_size(
            pos2(body.left() + 36.0, body.top() + 24.0),
            vec2((body.width() - 72.0).max(120.0), body.height() - 24.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
            ui.set_width(content.width());
            let mut y = content.top();

            let p1 = rw_i18n::t(
                "tw.unknownPlatform.1",
                "The project was made for a different platform:",
            );
            let g1 = text::layout(ui.ctx(), &p1, TextStyle::gui(15.0), Overflow::Wrap(content.width()));
            g1.paint(ui.painter(), pos2(content.left(), y), pal.text_primary);
            y += g1.size.y + 16.0;

            let details_galley = text::layout(
                ui.ctx(),
                &details,
                TextStyle::new(text::Font::Monospace, 14.0),
                Overflow::Ellipsis(content.width()),
            );
            details_galley.paint(ui.painter(), pos2(content.left(), y), pal.text_primary);
            y += details_galley.size.y + 16.0;

            let p2 = rw_i18n::t_args(
                "tw.unknownPlatform.2",
                "Compatibility with {APP_NAME} is not guaranteed. You can continue at your own risk, but we may not be able to help if you encounter any problems.",
                &[],
            );
            let g2 = text::layout(ui.ctx(), &p2, TextStyle::gui(15.0), Overflow::Wrap(content.width()));
            g2.paint(ui.painter(), pos2(content.left(), y), pal.text_primary);
            y += g2.size.y + 16.0;

            let label = rw_i18n::t("tw.unknownPlatform.continue", "I understand");
            let btn_rect = Rect::from_min_size(pos2(content.left(), y), vec2(content.width(), 44.0));
            let sense = if can_close { Sense::click() } else { Sense::hover() };
            let resp = ui
                .interact(btn_rect, ui.scope_id().with("unknown-platform-continue"), sense)
                .on_hover_cursor(if can_close { CursorIcon::PointingHand } else { CursorIcon::Default });
            let alpha = if can_close { 1.0 } else { 0.8 };
            ui.painter().rect(
                btn_rect,
                CornerRadius::same(4),
                pal.looks_secondary.gamma_multiply(alpha),
                Stroke::new(1.0, pal.ui_black_transparent),
                StrokeKind::Inside,
            );
            text::paint_aligned(
                ui.painter(),
                btn_rect.center(),
                Align2::CENTER_CENTER,
                &label,
                TextStyle::gui(14.0).bold(),
                Color32::WHITE.gamma_multiply(alpha),
            );
            if can_close && resp.clicked() {
                acknowledged = true;
            }

            ui.allocate_rect(
                Rect::from_min_size(content.min, vec2(content.width(), btn_rect.bottom() + 24.0 - content.top())),
                Sense::hover(),
            );
        });
    });

    if frame_res.close && can_close {
        acknowledged = true;
    }

    if acknowledged {
        rt.send(Command::Raw {
            method: "tw.unknownPlatformResponse".into(),
            args_json: format!("[{prompt_id}]"),
        });
        state.modals.close_unknown_platform(prompt_id);
    }
}
