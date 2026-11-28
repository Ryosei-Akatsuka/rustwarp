//! `components/loader/` の再現。プロジェクト読み込み中の全画面表示。
//!
//! 参考実装にはランダムなメッセージは無い（`gui.loader.headline` /
//! `gui.loader.creating` と進捗メッセージのみ）ため、ここでも追加していない。

use egui::{Align2, Color32, Rect, pos2, vec2};
use rw_core::{AppState, LoaderTitle};
use rw_theme::{
    Theme,
    text::{self, TextStyle},
};

pub fn show(ctx: &egui::Context, state: &AppState, theme: &Theme) {
    let loader = &state.modals.loader;
    if !loader.visible {
        return;
    }
    let screen = ctx.content_rect();
    let background = theme.menu_bar_background;
    let capture = crate::is_pixel_state(ctx, "loading-project");
    let time = ctx.input(|i| i.time);

    egui::Area::new(egui::Id::unique("loader-overlay"))
        .fixed_pos(screen.min)
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_width(screen.width());
            ui.set_height(screen.height());
            ui.painter().rect_filled(screen, 0, background);
            let container = Rect::from_center_size(screen.center(), vec2(250.0, 246.0))
                .translate(vec2(0.0, 23.0));

            // ブロックアニメーション（1.5s ease のループ）
            let animation = Rect::from_min_size(
                pos2(container.center().x - 62.5, container.top()),
                vec2(125.0, 150.0),
            );
            let phase = if capture {
                1499.0 / 1500.0
            } else {
                (time / 1.5) % 1.0
            };
            let blocks = [
                (
                    rw_theme::gui_asset!("components/loader/top-block.svg"),
                    123.421875,
                    0.0,
                    0.33,
                ),
                (
                    rw_theme::gui_asset!("components/loader/middle-block.svg"),
                    87.421875,
                    0.33,
                    0.66,
                ),
                (
                    rw_theme::gui_asset!("components/loader/bottom-block.svg"),
                    109.28125,
                    0.66,
                    1.0,
                ),
            ];
            let rtl = rw_i18n::is_rtl();
            for (index, (source, width, start, end)) in blocks.into_iter().enumerate() {
                let t = ((phase - start) / (end - start)).clamp(0.0, 1.0);
                let dy = 50.0 * (1.0 - t);
                let alpha = (t * 255.0) as u8;
                let x = if rtl {
                    animation.right() - width
                } else {
                    animation.left()
                };
                let block = Rect::from_min_size(
                    pos2(x, animation.top() + index as f32 * 41.0 + dy as f32),
                    vec2(width, 45.0),
                );
                let tint = Color32::from_rgba_unmultiplied(255, 255, 255, alpha);
                if rtl {
                    crate::stage_header::icons::paint_image_flipped(
                        ui,
                        egui::Image::new(source).show_loading_spinner(false),
                        block,
                        tint,
                    );
                } else {
                    egui::Image::new(source)
                        .tint(tint)
                        .show_loading_spinner(false)
                        .paint_at(ui, block);
                }
            }

            let title = match loader.title {
                LoaderTitle::LoadingProject => rw_i18n::t("gui.loader.headline", "Loading Project"),
                LoaderTitle::CreatingProject => {
                    rw_i18n::t("gui.loader.creating", "Creating Project")
                }
            };
            let title_y = animation.bottom() + 12.0;
            text::paint_aligned(
                ui.painter(),
                pos2(container.center().x, title_y),
                Align2::CENTER_TOP,
                &title,
                TextStyle::gui(32.0).bold(),
                Color32::WHITE,
            );
            text::paint_aligned(
                ui.painter(),
                pos2(container.center().x, title_y + 51.0),
                Align2::CENTER_TOP,
                &loader.message,
                TextStyle::gui(16.0),
                Color32::WHITE,
            );

            let bar = Rect::from_min_size(
                pos2(container.center().x - 125.0, title_y + 51.0 + 25.0),
                vec2(250.0, 8.0),
            );
            ui.painter().rect_filled(
                bar,
                egui::CornerRadius::same(8),
                Color32::from_rgba_unmultiplied(255, 255, 255, 64),
            );
            let filled =
                Rect::from_min_size(bar.min, vec2(bar.width() * loader.progress, bar.height()));
            ui.painter()
                .rect_filled(filled, egui::CornerRadius::same(8), Color32::WHITE);
        });
    if !capture {
        ctx.request_repaint();
    }
}
