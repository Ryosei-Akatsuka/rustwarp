//! `components/sprite-selector-item` の共通部分。
//!
//! スプライトのタイルと、コスチューム / サウンドのアセットタイルは同じ見た目
//! （番号、サムネイル、名前、詳細行、選択ハイライト、削除ボタン）を使う。

use egui::{
    Align2, Color32, CornerRadius, ImageSource, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};
use rw_theme::Theme;

use super::widgets::{self, black_transparent, draw_text, draw_text_truncated, looks_transparent};

pub struct ItemOptions<'a> {
    pub name: &'a str,
    pub details: Option<&'a str>,
    pub number: Option<usize>,
    pub selected: bool,
    pub show_delete: bool,
    pub thumbnail: Option<ImageSource<'static>>,
    /// サムネイルが無いときの代わり。`None` なら灰色の四角。
    pub placeholder: Option<ImageSource<'static>>,
}

pub struct ItemResponse {
    pub response: Response,
    pub delete_clicked: bool,
}

pub fn draw(
    ui: &mut Ui,
    painter: &egui::Painter,
    rect: Rect,
    id: egui::Id,
    options: &ItemOptions<'_>,
    theme: &Theme,
) -> ItemResponse {
    draw_with_thumbnail_limit(ui, painter, rect, id, options, theme, Some(32.0))
}

pub(crate) fn draw_with_thumbnail_limit(
    ui: &mut Ui,
    painter: &egui::Painter,
    rect: Rect,
    id: egui::Id,
    options: &ItemOptions<'_>,
    theme: &Theme,
    thumbnail_limit: Option<f32>,
) -> ItemResponse {
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let hovered = response.hovered();
    let selected = options.selected;
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    // 選択時の外側 4px のリング
    if selected {
        painter.rect_filled(
            rect.expand(4.0),
            CornerRadius::same(12),
            looks_transparent(theme),
        );
    }

    let fill = if selected || hovered {
        theme.ui_white
    } else {
        Color32::TRANSPARENT
    };
    let border = if selected || hovered {
        theme.looks_secondary
    } else {
        black_transparent(theme)
    };
    painter.rect(
        rect,
        8.0,
        fill,
        Stroke::new(2.0, border),
        StrokeKind::Inside,
    );

    let inner = rect.shrink(2.0);
    let info_h = 32.0;
    let image_area = Rect::from_min_max(
        inner.min,
        Pos2::new(inner.right(), (inner.bottom() - info_h).max(inner.top())),
    );
    let info_area = Rect::from_min_max(Pos2::new(inner.left(), image_area.bottom()), inner.max);

    // サムネイル（最大 32x32、中央）
    let image_size = thumbnail_limit.map_or(image_area.size() * 0.95, |limit| {
        image_area.size().min(Vec2::splat(limit))
    });
    let image_rect = Rect::from_center_size(image_area.center(), image_size);
    if let Some(source) = options.thumbnail.clone() {
        if image_rect.width() > 0.0 && image_rect.height() > 0.0 {
            widgets::paint_image_contained(ui, image_rect, source);
        }
    } else if let Some(placeholder) = options.placeholder.clone() {
        if image_rect.width() > 0.0 && image_rect.height() > 0.0 {
            widgets::paint_image_contained(ui, image_rect, placeholder);
        }
    } else {
        // サムネイルが届くまでのプレースホルダー。
        let ph = Rect::from_center_size(
            image_area.center(),
            Vec2::new(32.0, 32.0).min(image_area.size()),
        );
        painter.rect_filled(ph, 4.0, theme.ui_tertiary);
    }

    // 情報行
    if selected {
        painter.rect_filled(
            info_area,
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: 4,
                se: 4,
            },
            theme.looks_secondary,
        );
    }
    let text_color = if selected {
        theme.ui_white
    } else {
        theme.text_primary
    };
    let padding = 4.0;
    let name_rect = Rect::from_min_max(
        Pos2::new(info_area.left() + padding, info_area.top() + padding),
        Pos2::new(info_area.right() - padding, info_area.bottom() - padding),
    );
    if let Some(details) = options.details {
        let name_line = Rect::from_min_max(
            name_rect.min,
            Pos2::new(name_rect.right(), name_rect.top() + 12.0),
        );
        draw_text_truncated(painter, name_line, options.name, 10.0, text_color, false);
        let detail_line = Rect::from_min_max(
            Pos2::new(name_rect.left(), name_line.bottom() + 2.0),
            Pos2::new(name_rect.right(), name_line.bottom() + 12.0),
        );
        let detail_color = if selected {
            theme.ui_white
        } else {
            Color32::from_rgba_unmultiplied(
                theme.text_primary.r(),
                theme.text_primary.g(),
                theme.text_primary.b(),
                204,
            )
        };
        draw_text_truncated(painter, detail_line, details, 8.0, detail_color, false);
    } else {
        draw_text_truncated(painter, name_rect, options.name, 10.0, text_color, false);
    }

    let rtl = rw_i18n::is_rtl();
    // 番号（アセット一覧のみ）。LTR は左上、RTL は右上（`[dir="rtl"] .number { right: 0.25rem }`）。
    if let Some(number) = options.number {
        let number_color = theme.text_primary;
        let (pos, align) = if rtl {
            (Pos2::new(rect.right() - 4.4, rect.top() + 2.4), Align2::RIGHT_TOP)
        } else {
            (Pos2::new(rect.left() + 4.4, rect.top() + 2.4), Align2::LEFT_TOP)
        };
        draw_text(painter, pos, align, &number.to_string(), 10.0, number_color, true);
    }

    // 削除ボタン（選択中だけ、LTR は右上、RTL は左上 `[dir="rtl"] .delete-button { left: -10px }`）
    let mut delete_clicked = false;
    if selected && options.show_delete {
        let del_x = if rtl {
            rect.left() - 10.0
        } else {
            rect.right() - 10.0 - 28.0
        };
        let visible = Rect::from_min_size(Pos2::new(del_x, rect.top() - 10.0), Vec2::splat(28.0));
        let delete_id = id.with("delete");
        let delete_response = ui.interact(visible, delete_id, Sense::click());
        if delete_response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        // スクロール領域のクリップを避けるため、ui 全体の painter で描く。
        let overlay = ui.painter();
        overlay.circle_filled(visible.center(), 14.0 + 2.0, looks_transparent(theme));
        overlay.circle_filled(visible.center(), 14.0, theme.looks_secondary);
        widgets::paint_icon(
            ui,
            Rect::from_center_size(visible.center(), Vec2::splat(16.0)),
            rw_theme::gui_asset!("components/delete-button/icon--delete.svg"),
        );
        if delete_response.clicked() {
            delete_clicked = true;
        }
    }

    ItemResponse {
        response,
        delete_clicked,
    }
}
