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
    /// Folder / member tile background tint (`hsla(hue, 100%, 85%, 0.5)`).
    pub background_tint: Option<Color32>,
    /// Optional 2x2 collage thumbnails for collapsed folder tiles (up to 4 items).
    pub collage: Option<[Option<ImageSource<'static>>; 4]>,
    /// Optional hover fill override (e.g., Backpack keeps `$ui-primary` on hover).
    pub hover_fill: Option<Color32>,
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

    let fill = if selected {
        theme.ui_white
    } else if hovered {
        options.hover_fill.unwrap_or(theme.ui_white)
    } else {
        Color32::TRANSPARENT
    };
    let border = if selected || hovered {
        theme.looks_secondary
    } else {
        black_transparent(theme)
    };
    painter.rect_filled(rect, 8.0, fill);
    if let Some(tint) = options.background_tint {
        painter.rect_filled(rect, 8.0, tint);
    }

    let inner = rect.shrink(2.0);
    // `.sprite-info`: padding 0.25rem (4px) + 10px line (~12px) = 20px;
    // with `.sprite-details` (+2px gap + 8px line ~10px) = 32px.
    let info_h = if options.details.is_some() { 32.0 } else { 20.0 };
    let image_area = Rect::from_min_max(
        inner.min,
        Pos2::new(inner.right(), (inner.bottom() - info_h).max(inner.top())),
    );
    let info_area = Rect::from_min_max(Pos2::new(inner.left(), image_area.bottom()), inner.max);

    // サムネイル（最大 32x32、中央）または折りたたみフォルダの 2x2 コラージュ
    let image_size = thumbnail_limit.map_or(image_area.size() * 0.95, |limit| {
        image_area.size().min(Vec2::splat(limit))
    });
    let image_rect = Rect::from_center_size(image_area.center(), image_size);
    if let Some(collage) = &options.collage {
        let side = image_rect.width().min(image_rect.height());
        if side > 1.0 {
            let grid = Rect::from_center_size(image_area.center(), Vec2::splat(side));
            let half = side * 0.5;
            let offsets = [(0.0, 0.0), (half, 0.0), (0.0, half), (half, half)];
            for (slot, (dx, dy)) in collage.iter().zip(offsets) {
                if let Some(source) = slot.clone() {
                    let quad =
                        Rect::from_min_size(grid.min + Vec2::new(dx, dy), Vec2::splat(half));
                    widgets::paint_image_contained_in(painter, quad, source);
                }
            }
        }
    } else if let Some(source) = options.thumbnail.clone() {
        if image_rect.width() > 0.0 && image_rect.height() > 0.0 {
            widgets::paint_image_contained_with_shadow(
                painter,
                image_rect,
                source,
                selected || hovered,
            );
        }
    } else if let Some(placeholder) = options.placeholder.clone() {
        if image_rect.width() > 0.0 && image_rect.height() > 0.0 {
            widgets::paint_image_contained_in(painter, image_rect, placeholder);
        }
    } else {
        // サムネイルが届くまでのプレースホルダー。
        let ph = Rect::from_center_size(
            image_area.center(),
            Vec2::new(32.0, 32.0).min(image_area.size()),
        );
        painter.rect_filled(ph, 4.0, theme.ui_tertiary);
    }

    // 情報行（下部の角丸と 2px 外枠の間に白の AA 隙間が出ないよう 1px 重ねて塗る）
    if selected {
        let info_fill = Rect::from_min_max(
            Pos2::new(rect.left() + 1.0, image_area.bottom()),
            Pos2::new(rect.right() - 1.0, rect.bottom() - 1.0),
        );
        painter.rect_filled(
            info_fill,
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: 7,
                se: 7,
            },
            theme.looks_secondary,
        );
    }
    painter.rect_stroke(rect, 8.0, Stroke::new(2.0, border), StrokeKind::Inside);

    let text_color = if selected {
        Color32::WHITE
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
            Color32::WHITE
        } else {
            theme.text_primary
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

    // 削除ボタン（選択中だけ。padding box 基準で `top: -0.625rem (-10px)`、
    // LTR は `right: -0.625rem`、RTL は `left: -0.625rem`、サイズ `1.75rem (28px)`）
    let mut delete_clicked = false;
    if selected && options.show_delete {
        const BUTTON_SIZE: f32 = 28.0;
        const OFFSET: f32 = 10.0;
        let del_x = if rtl {
            (inner.left() - OFFSET).floor()
        } else {
            (inner.right() + OFFSET - BUTTON_SIZE).floor()
        };
        let del_y = (inner.top() - OFFSET).floor();
        let visible = Rect::from_min_size(Pos2::new(del_x, del_y), Vec2::splat(BUTTON_SIZE));
        let hit_rect = visible.intersect(painter.clip_rect());
        if hit_rect.is_positive() {
            let delete_id = id.with("delete");
            let delete_response = ui.interact(hit_rect, delete_id, Sense::click());
            if delete_response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if delete_response.clicked() {
                delete_clicked = true;
            }
        }
        painter.circle_filled(visible.center(), 14.0 + 2.0, looks_transparent(theme));
        painter.circle_filled(visible.center(), 14.0, theme.looks_secondary);
        widgets::paint_icon_in(
            painter,
            Rect::from_center_size(visible.center(), Vec2::splat(20.0)),
            rw_theme::gui_asset!("components/delete-button/icon--delete.svg"),
        );
    }

    ItemResponse {
        response,
        delete_clicked,
    }
}
