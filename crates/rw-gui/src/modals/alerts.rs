//! `components/alerts/` の再現。画面上部（メニューバーの下）に通知を積む。

use egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use rw_bridge::Runtime;
use rw_core::{Alert, AlertLevel, AppState};
use rw_theme::{
    Theme,
    text::{self, Overflow, TextStyle},
};

use super::frame::{self, Palette};

/// アラートを描く。モーダルより先に呼ぶこと。
pub fn show(ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    if state.modals.alerts.is_empty() {
        return;
    }
    let pal = frame::palette(theme);
    let screen = ctx.content_rect();
    let center_x = screen.center().x + 17.0;
    let width = state
        .modals
        .alerts
        .iter()
        .map(|alert| {
            let message = text::measure(ctx, &alert.message, TextStyle::gui(13.0).bold()).x;
            let icon = if crate::is_pixel_state(ctx, "alert-importing") {
                42.0
            } else if alert.level == AlertLevel::Success {
                36.0
            } else {
                0.0
            };
            let close = if alert.close_button { 30.0 } else { 0.0 };
            let action = if alert.action.is_some() { 117.0 } else { 0.0 };
            (message + icon + close + action + 76.0).clamp(234.0, 548.0)
        })
        .fold(234.0, f32::max)
        .min(screen.width());
    let pos = pos2(center_x - width / 2.0, 53.0);

    let mut close_index: Option<usize> = None;
    let mut clicked_action: Option<usize> = None;

    egui::Area::new(egui::Id::unique("alerts-bar"))
        .fixed_pos(pos)
        .order(egui::Order::Foreground)
        .interactable(true)
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for (index, alert) in state.modals.alerts.iter().enumerate() {
                let height = alert_height(ui, width, alert);
                let (rect, _) = ui.allocate_exact_size(vec2(width, height + 7.0), Sense::hover());
                let card = Rect::from_min_size(rect.min, vec2(width, height));
                alert_card(
                    ui,
                    card,
                    alert,
                    index,
                    &pal,
                    &mut close_index,
                    &mut clicked_action,
                );
            }
        });

    if let Some(index) = close_index {
        if index < state.modals.alerts.len() {
            state.modals.alerts.remove(index);
        }
    }
    if let Some(index) = clicked_action {
        if let Some(action) = state
            .modals
            .alerts
            .get(index)
            .and_then(|a| a.action.clone())
        {
            if let Some(command) = action.command {
                rt.send(command);
            }
        }
    }
}

fn alert_height(ui: &egui::Ui, width: f32, alert: &Alert) -> f32 {
    let has_button = alert.action.is_some();
    let text_width = width
        - 32.0
        - if alert.close_button { 38.0 } else { 0.0 }
        - if has_button { 118.0 } else { 0.0 };
    let galley = text::layout(
        ui.ctx(),
        &alert.message,
        TextStyle::gui(13.0).bold().line_height(14.0),
        Overflow::Wrap(text_width),
    );
    (galley.size.y + 30.0).max(if alert.action.is_some() {
        62.59375
    } else {
        54.0
    })
}

fn alert_card(
    ui: &mut egui::Ui,
    rect: Rect,
    alert: &Alert,
    index: usize,
    pal: &Palette,
    close_index: &mut Option<usize>,
    clicked_action: &mut Option<usize>,
) {
    let (bg, border, shadow) = match alert.level {
        AlertLevel::Warn => (
            Color32::from_rgb(0xFF, 0xF0, 0xDF),
            Color32::from_rgb(0xFF, 0x8C, 0x1A),
            Color32::from_rgba_unmultiplied(255, 140, 26, 64),
        ),
        AlertLevel::Success => (
            pal.extensions_light,
            pal.extensions_tertiary,
            pal.extensions_light,
        ),
        AlertLevel::Info => (pal.ui_white, pal.ui_tertiary, pal.ui_tertiary),
    };
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(2.0, shadow),
        StrokeKind::Outside,
    );
    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );

    let mut message_left = rect.left() + 17.0;
    if alert.level == AlertLevel::Success {
        let icon =
            Rect::from_min_size(pos2(message_left, rect.center().y - 12.0), vec2(24.0, 24.0));
        if crate::is_pixel_state(ui.ctx(), "alert-importing") {
            super::paint_spinner(
                ui.painter(),
                icon.center() + vec2(1.0, 0.0),
                26.0,
                pal.extensions_light,
                pal.extensions_tertiary,
            );
            message_left += 42.0;
        } else {
            frame::image_fit(
                ui,
                icon,
                rw_theme::gui_asset!("lib/assets/icon--success.svg"),
            );
            message_left += 36.0;
        }
    }
    let message_rect = Rect::from_min_max(
        pos2(message_left, rect.top() + 15.0),
        pos2(
            rect.right()
                - 24.0
                - if alert.close_button { 30.0 } else { 0.0 }
                - if alert.action.is_some() { 117.0 } else { 0.0 },
            rect.bottom() - 15.0,
        ),
    );
    let galley = text::layout(
        ui.ctx(),
        &alert.message,
        TextStyle::gui(13.0).bold().line_height(14.0),
        Overflow::Wrap(message_rect.width()),
    );
    galley.paint(
        ui.painter(),
        pos2(message_rect.left(), rect.center().y - galley.size.y / 2.0),
        Color32::from_rgb(0x55, 0x55, 0x55),
    );

    if alert.close_button {
        let button = Rect::from_center_size(
            pos2(rect.right() - 16.0 - 15.0, rect.center().y),
            vec2(30.0, 30.0),
        );
        let resp = ui.interact(
            button,
            ui.scope_id().with(("alert-close", index)),
            Sense::click(),
        );
        let color = match alert.level {
            AlertLevel::Warn => Color32::from_rgba_unmultiplied(255, 140, 26, 51),
            _ => pal.ui_black_transparent,
        };
        ui.painter().circle_filled(button.center(), 15.0, color);
        let c = button.center();
        let r = 6.0;
        let stroke = Stroke::new(2.0, pal.ui_white);
        ui.painter()
            .line_segment([c + vec2(-r, -r), c + vec2(r, r)], stroke);
        ui.painter()
            .line_segment([c + vec2(r, -r), c + vec2(-r, r)], stroke);
        if resp.clicked() {
            *close_index = Some(index);
        }
    }

    if let Some(action) = &alert.action {
        let button = Rect::from_min_size(
            pos2(rect.right() - 17.0 - 147.0, rect.center().y - 16.0),
            vec2(104.0, 32.0),
        );
        let resp = ui.interact(
            button,
            ui.scope_id().with(("alert-action", index)),
            Sense::click(),
        );
        ui.painter().rect_filled(
            button,
            CornerRadius::same(6),
            Color32::from_rgb(0xFF, 0x8C, 0x1A),
        );
        text::paint_aligned(
            ui.painter(),
            button.center(),
            Align2::CENTER_CENTER,
            &action.label,
            TextStyle::gui(12.32).bold(),
            pal.ui_white,
        );
        if resp.clicked() {
            *clicked_action = Some(index);
        }
    }
}
