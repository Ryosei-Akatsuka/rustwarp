//! メニューバーのドロップダウン。`reference/scratch-gui/src/components/menu/menu.css` と
//! `components/menu-bar/menu-bar.css` の数値をそのまま使う。
//!
//! すべて自前の矩形で描画する（egui のメニューウィジェットは使わない）。

use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use super::assets::{self, Icon};
use super::{Action, SubMenuId};
use rw_theme::{
    Theme,
    text::{self, TextStyle},
};

/// `.menu { min-width: 186px }`.
// scratch-gui components/menu/menu.css:10,52
const MIN_WIDTH: f32 = 186.0;
/// `.menu-item { line-height: 34px }`.
// scratch-gui components/menu/menu.css:25
const ITEM_HEIGHT: f32 = 34.0;
/// `.menu-item { padding: 0 10px }`.
// scratch-gui components/menu/menu.css:27
const ITEM_PAD_X: f32 = 10.0;
/// `.menu { border: 1px solid $ui-black-transparent }`.
// scratch-gui components/menu/menu.css:5,45
const BORDER: f32 = 1.0;
/// `.menu { border-radius: 0 0 8px 8px }`, `.submenu > .menu { border-radius: 8px }`.
// scratch-gui components/menu/menu.css:6,55,71
const RADIUS: u8 = 8;
/// `.menu-item { font-size: .75rem; font-weight: bold }`.
// scratch-gui components/menu/menu.css:28,30
const MENU_FONT_SIZE: f32 = 0.75 * rw_theme::REM;
/// `.icon { width: 1.5rem }` = 24px.
// scratch-gui components/menu-bar/settings-menu.css:4
const SETTINGS_ICON_SIZE: f32 = 1.5 * rw_theme::REM;
/// `.option { gap: .5rem }` = 8px.
// scratch-gui components/menu-bar/settings-menu.css:14
const OPTION_GAP: f32 = 0.5 * rw_theme::REM;
/// `.check { margin: 0 .25rem 0 0 }` = 4px.
// scratch-gui components/menu-bar/settings-menu.css:18,23
const CHECK_MARGIN: f32 = 0.25 * rw_theme::REM;
/// `.language-menu-item { padding-right/left: 1rem }` = 16px.
// scratch-gui components/menu-bar/settings-menu.css:53,57
const LANGUAGE_EXTRA_PAD: f32 = rw_theme::REM;
/// `.disabled { opacity: 0.5 }` -> round(0.5 * 255) = 128.
// scratch-gui components/menu-bar/settings-menu.css:82, components/menu-bar/menu-bar.css:190
const DISABLED_ALPHA: u8 = 128;
/// `.submenu > .menu::-webkit-scrollbar { width: 12px }` and thumb `border: 3px`.
// scratch-gui components/menu/menu.css:85,95
const SCROLLBAR_WIDTH: f32 = 12.0;
const SCROLLBAR_THUMB_INSET: f32 = 3.0;

/// メニュー項目のフォントサイズ `.75rem` = 12px, bold.
// scratch-gui components/menu/menu.css:28,30
pub(crate) fn menu_font() -> TextStyle {
    TextStyle::gui(MENU_FONT_SIZE).bold()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum MenuStyle {
    /// テキストだけのメニュー（File / Edit）。
    Plain,
    /// 設定メニュー（アイコン + ラベル + サブメニュー矢印）。
    Settings,
    /// 言語一覧（チェック + 言語名）。右パディングが 16px。
    Language,
    /// テーマ一覧（チェック + アイコン + ラベル）。
    Themed,
}

/// メニュー 1 行分。
pub(crate) struct Entry {
    pub label: String,
    pub action: Option<Action>,
    pub icon: Icon,
    pub checked: bool,
    pub disabled: bool,
    /// MenuSection の先頭なら上に 1px の区切り線を引く。
    pub section: bool,
    pub submenu: Option<Vec<Entry>>,
    pub sub_id: Option<SubMenuId>,
    /// "Customize in Addon Settings" の外部リンクアイコン。
    pub open_link: bool,
}

impl Entry {
    pub fn item(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            action: None,
            icon: Icon::None,
            checked: false,
            disabled: false,
            section: false,
            submenu: None,
            sub_id: None,
            open_link: false,
        }
    }

    pub fn action(label: impl Into<String>, action: Action) -> Self {
        Self {
            action: Some(action),
            ..Self::item(label)
        }
    }

    pub fn with_icon(mut self, icon: Icon) -> Self {
        self.icon = icon;
        self
    }

    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    pub fn section(mut self) -> Self {
        self.section = true;
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn submenu(mut self, id: SubMenuId, entries: Vec<Entry>) -> Self {
        self.sub_id = Some(id);
        self.submenu = Some(entries);
        self
    }
}

pub(crate) struct MenuLayout {
    pub rect: Rect,
    pub inner: Rect,
    /// 各区切り線を含めた行の矩形（スクロール前）。
    pub item_rects: Vec<Rect>,
    pub scrollable: bool,
    pub max_scroll: f32,
}

fn text_width(ctx: &egui::Context, text: &str) -> f32 {
    text::measure(ctx, text, menu_font()).x
}

fn content_width(ctx: &egui::Context, entry: &Entry, style: MenuStyle) -> f32 {
    let text = text_width(ctx, &entry.label);
    match style {
        MenuStyle::Plain => ITEM_PAD_X * 2.0 + text,
        MenuStyle::Settings => {
            ITEM_PAD_X * 2.0
                + SETTINGS_ICON_SIZE
                + OPTION_GAP
                + text
                + if entry.submenu.is_some() {
                    OPTION_GAP + 8.0
                } else {
                    0.0
                }
        }
        MenuStyle::Language => ITEM_PAD_X + 15.0 + CHECK_MARGIN + text + LANGUAGE_EXTRA_PAD,
        MenuStyle::Themed => {
            ITEM_PAD_X * 2.0
                + 15.0
                + CHECK_MARGIN
                + OPTION_GAP
                + SETTINGS_ICON_SIZE
                + OPTION_GAP
                + text
                + if entry.open_link {
                    OPTION_GAP + OPTION_GAP + 20.0
                } else {
                    0.0
                }
        }
    }
}

/// メニューの寸法を決める。`max_height` は枠の内側の高さ上限（言語メニューのみ）。
/// `align_right` が true のときは `pos.x` をメニュー右端として配置する（RTL 用）。
pub(crate) fn layout_aligned(
    ctx: &egui::Context,
    pos: Pos2,
    entries: &[Entry],
    style: MenuStyle,
    max_height: Option<f32>,
    align_right: bool,
) -> MenuLayout {
    let mut width = MIN_WIDTH;
    let mut height = 0.0;
    for entry in entries {
        width = width.max(content_width(ctx, entry, style));
        height += ITEM_HEIGHT + if entry.section { 1.0 } else { 0.0 };
    }
    let width = width + BORDER * 2.0;
    let inner_height = max_height.map_or(height, |max| height.min(max));
    let origin = if align_right {
        Pos2::new(pos.x - width, pos.y)
    } else {
        pos
    };
    let rect = Rect::from_min_size(origin, Vec2::new(width, inner_height + BORDER * 2.0));
    let inner = rect.shrink(BORDER);

    let mut item_rects = Vec::with_capacity(entries.len());
    let mut y = inner.top();
    for entry in entries {
        if entry.section {
            y += 1.0;
        }
        item_rects.push(Rect::from_min_size(
            Pos2::new(inner.left(), y),
            Vec2::new(inner.width(), ITEM_HEIGHT),
        ));
        y += ITEM_HEIGHT;
    }

    let scrollable = inner_height < height;
    MenuLayout {
        rect,
        inner,
        item_rects,
        scrollable,
        max_scroll: (height - inner_height).max(0.0),
    }
}

pub(crate) struct MenuInteraction {
    pub clicked_item: Option<usize>,
    pub clicked_sub: Option<usize>,
}

/// メニューを描画して入力を返す。`scroll` はスクロール可能なメニューの現在位置。
#[allow(clippy::too_many_arguments)]
pub(crate) fn show(
    ctx: &egui::Context,
    id: egui::Id,
    layout: &MenuLayout,
    entries: &[Entry],
    style: MenuStyle,
    theme: &Theme,
    scroll: &mut f32,
    expanded: Option<usize>,
    top_rounded: bool,
) -> MenuInteraction {
    let bg = theme.menu_bar_background;
    let fg = theme.menu_bar_foreground;
    let hover_bg = theme.ui_black_transparent;
    let border_color = theme.ui_black_transparent;

    egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(layout.rect.min)
        .constrain(false)
        .fade_in(false)
        .show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(layout.rect.size(), Sense::click());
            let painter = ui.painter();
            let corner = if top_rounded {
                CornerRadius::same(RADIUS)
            } else {
                CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: RADIUS,
                    se: RADIUS,
                }
            };

            // scratch-gui components/menu/menu.css:12 (box-shadow: 0 8px 8px 0 $shadow)
            painter.add(rw_theme::shadows::DROPDOWN.egui(theme.shadow).as_shape(rect, corner));
            painter.rect_filled(rect, corner, bg);
            painter.rect_stroke(
                rect,
                corner,
                Stroke::new(BORDER, border_color),
                StrokeKind::Inside,
            );

            let inner = layout.inner;
            let rtl = rw_i18n::is_rtl();
            // scratch-gui components/menu/menu.css:84-96 (::-webkit-scrollbar { width: 12px })
            let scrollbar_track = if layout.scrollable {
                let track = if rtl {
                    Rect::from_min_max(
                        inner.min,
                        Pos2::new(inner.left() + SCROLLBAR_WIDTH, inner.bottom()),
                    )
                } else {
                    Rect::from_min_max(
                        Pos2::new(inner.right() - SCROLLBAR_WIDTH, inner.top()),
                        inner.max,
                    )
                };
                Some(track)
            } else {
                None
            };

            let painter = painter.with_clip_rect(inner);

            let pointer = ctx.input(|i| i.pointer.hover_pos());
            let pointer_inside = pointer.is_some_and(|p| inner.contains(p));
            let pointer_on_scrollbar =
                scrollbar_track.is_some_and(|track| pointer.is_some_and(|p| track.contains(p)));
            if layout.scrollable {
                if pointer_inside {
                    let delta = ctx.input(|i| i.smooth_scroll_delta.y);
                    if delta != 0.0 {
                        *scroll = (*scroll - delta).clamp(0.0, layout.max_scroll);
                    }
                }
                *scroll = scroll.clamp(0.0, layout.max_scroll);
            }
            let offset = if layout.scrollable { -*scroll } else { 0.0 };

            let mut hovered_item = None;
            let mut clicked_item = None;

            for (index, entry) in entries.iter().enumerate() {
                let item = layout.item_rects[index].translate(Vec2::new(0.0, offset));
                if entry.section {
                    let y = item.top() - 1.0;
                    if y >= inner.top() - 1.0 && y <= inner.bottom() {
                        painter.line_segment(
                            [Pos2::new(inner.left(), y), Pos2::new(inner.right(), y)],
                            Stroke::new(1.0, border_color),
                        );
                    }
                }
                if !item.intersects(inner) {
                    continue;
                }
                let hovered = pointer_inside
                    && !pointer_on_scrollbar
                    && pointer.is_some_and(|p| item.contains(p));
                if hovered {
                    hovered_item = Some(index);
                    if !entry.disabled {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                }
                if hovered || expanded == Some(index) {
                    painter.rect_filled(item.intersect(inner), 0.0, hover_bg);
                }

                let color = if entry.disabled {
                    Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), DISABLED_ALPHA)
                } else {
                    fg
                };
                let tint = entry
                    .disabled
                    .then(|| Color32::from_white_alpha(DISABLED_ALPHA));
                let center_y = item.center().y;
                paint_entry(ui, &painter, item, entry, style, color, tint, center_y);
            }

            let mut scrollbar_interacted = false;
            if let Some(track) = scrollbar_track {
                let sb_resp = ui.interact(
                    track,
                    id.with("scrollbar"),
                    Sense::click_and_drag(),
                );
                let total_h = inner.height() + layout.max_scroll;
                let thumb_h = (inner.height() * (inner.height() / total_h.max(1.0)))
                    .clamp(24.0, inner.height());
                let travel = (inner.height() - thumb_h).max(1.0);
                if sb_resp.dragged() || sb_resp.clicked() {
                    scrollbar_interacted = true;
                    if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                        let ratio = ((pos.y - inner.top() - thumb_h * 0.5) / travel).clamp(0.0, 1.0);
                        *scroll = ratio * layout.max_scroll;
                    }
                }
                let ratio = (*scroll / layout.max_scroll.max(1.0)).clamp(0.0, 1.0);
                let thumb_y = inner.top() + ratio * travel;
                // scratch-gui components/menu/menu.css:92-96 (border-radius: 12px; border: 3px solid $menu-bar-background)
                let thumb_w = SCROLLBAR_WIDTH - SCROLLBAR_THUMB_INSET * 2.0;
                let thumb = Rect::from_min_size(
                    Pos2::new(track.left() + SCROLLBAR_THUMB_INSET, thumb_y),
                    Vec2::new(thumb_w, thumb_h),
                );
                let thumb_alpha = if sb_resp.dragged() || sb_resp.hovered() {
                    180
                } else {
                    120
                };
                painter.rect_filled(
                    thumb,
                    CornerRadius::same((thumb_w * 0.5) as u8),
                    Color32::from_white_alpha(thumb_alpha),
                );
            }

            if response.clicked()
                && !scrollbar_interacted
                && ctx.input(|i| {
                    i.pointer.interact_pos().is_some_and(|p| {
                        inner.contains(p) && !scrollbar_track.is_some_and(|t| t.contains(p))
                    })
                })
            {
                clicked_item = hovered_item.filter(|&i| !entries[i].disabled);
            }
            let clicked_sub = clicked_item.and_then(|i| entries[i].submenu.as_ref().map(|_| i));

            let _ = pointer_inside;
            MenuInteraction {
                clicked_item,
                clicked_sub,
            }
        })
        .inner
}

/// 1 行を描画する。
#[allow(clippy::too_many_arguments)]
fn paint_entry(
    ui: &egui::Ui,
    painter: &egui::Painter,
    item: Rect,
    entry: &Entry,
    style: MenuStyle,
    color: Color32,
    tint: Option<Color32>,
    center_y: f32,
) {
    let icon_size = |icon: Icon| -> Vec2 {
        match icon {
            Icon::Blocks(theme) => match theme {
                super::BlockTheme::HighContrast => Vec2::new(24.0, 24.0),
                _ => Vec2::new(24.0, 24.0 * 26.0 / 27.0),
            },
            _ => Vec2::new(24.0, 24.0),
        }
    };

    let rtl = rw_i18n::is_rtl();
    match style {
        MenuStyle::Plain => {
            let (pos, align) = if rtl {
                (Pos2::new(item.right() - 10.0, center_y), Align2::RIGHT_CENTER)
            } else {
                (Pos2::new(item.left() + 10.0, center_y), Align2::LEFT_CENTER)
            };
            text::paint_aligned(painter, pos, align, &entry.label, menu_font(), color);
        }
        MenuStyle::Settings => {
            let size = icon_size(entry.icon);
            if rtl {
                let icon_rect =
                    Rect::from_center_size(Pos2::new(item.right() - 10.0 - 12.0, center_y), size);
                entry.icon.paint(ui, icon_rect, tint);
                let label_x = item.right() - 10.0 - 24.0 - 8.0;
                text::paint_aligned(
                    painter,
                    Pos2::new(label_x, center_y),
                    Align2::RIGHT_CENTER,
                    &entry.label,
                    menu_font(),
                    color,
                );
                if entry.submenu.is_some() {
                    assets::paint_submenu_caret(
                        painter,
                        Pos2::new(item.left() + 14.0, center_y),
                        color,
                        true,
                    );
                }
            } else {
                let icon_rect =
                    Rect::from_center_size(Pos2::new(item.left() + 10.0 + 12.0, center_y), size);
                entry.icon.paint(ui, icon_rect, tint);
                let label_x = item.left() + 10.0 + 24.0 + 8.0;
                text::paint_aligned(
                    painter,
                    Pos2::new(label_x, center_y),
                    Align2::LEFT_CENTER,
                    &entry.label,
                    menu_font(),
                    color,
                );
                if entry.submenu.is_some() {
                    assets::paint_submenu_caret(
                        painter,
                        Pos2::new(item.right() - 14.0, center_y),
                        color,
                        false,
                    );
                }
            }
        }
        MenuStyle::Language => {
            if rtl {
                let check_rect = Rect::from_min_size(
                    Pos2::new(item.right() - 10.0 - 15.0, center_y - 6.0),
                    Vec2::new(15.0, 12.0),
                );
                if entry.checked {
                    Icon::Check.paint(ui, check_rect, tint);
                }
                let label_x = item.right() - 10.0 - 15.0 - 4.0;
                text::paint_aligned(
                    painter,
                    Pos2::new(label_x, center_y),
                    Align2::RIGHT_CENTER,
                    &entry.label,
                    menu_font(),
                    color,
                );
            } else {
                let check_rect = Rect::from_min_size(
                    Pos2::new(item.left() + 10.0, center_y - 6.0),
                    Vec2::new(15.0, 12.0),
                );
                if entry.checked {
                    Icon::Check.paint(ui, check_rect, tint);
                }
                let label_x = item.left() + 10.0 + 15.0 + 4.0;
                text::paint_aligned(
                    painter,
                    Pos2::new(label_x, center_y),
                    Align2::LEFT_CENTER,
                    &entry.label,
                    menu_font(),
                    color,
                );
            }
        }
        MenuStyle::Themed => {
            let size = icon_size(entry.icon);
            if rtl {
                let check_rect = Rect::from_center_size(
                    Pos2::new(item.right() - 10.0 - 7.5, center_y),
                    Vec2::new(15.0, 12.0),
                );
                if entry.checked {
                    Icon::Check.paint(ui, check_rect, tint);
                }
                let icon_right = item.right() - 10.0 - 15.0 - 4.0 - 8.0;
                let icon_rect = Rect::from_min_size(
                    Pos2::new(icon_right - size.x, center_y - size.y / 2.0),
                    size,
                );
                entry.icon.paint(ui, icon_rect, tint);
                let label_x = icon_right - 24.0 - 8.0;
                text::paint_aligned(
                    painter,
                    Pos2::new(label_x, center_y),
                    Align2::RIGHT_CENTER,
                    &entry.label,
                    menu_font(),
                    color,
                );
                if entry.open_link {
                    let open_rect = Rect::from_center_size(
                        Pos2::new(item.left() + 10.0 + 10.0, center_y),
                        Vec2::new(20.0, 20.0),
                    );
                    Icon::OpenLink.paint(ui, open_rect, tint);
                }
            } else {
                let check_rect = Rect::from_center_size(
                    Pos2::new(item.left() + 10.0 + 7.5, center_y),
                    Vec2::new(15.0, 12.0),
                );
                if entry.checked {
                    Icon::Check.paint(ui, check_rect, tint);
                }
                let icon_left = item.left() + 10.0 + 15.0 + 4.0 + 8.0;
                let icon_rect =
                    Rect::from_min_size(Pos2::new(icon_left, center_y - size.y / 2.0), size);
                entry.icon.paint(ui, icon_rect, tint);
                let label_x = icon_left + 24.0 + 8.0;
                text::paint_aligned(
                    painter,
                    Pos2::new(label_x, center_y),
                    Align2::LEFT_CENTER,
                    &entry.label,
                    menu_font(),
                    color,
                );
                if entry.open_link {
                    let open_rect = Rect::from_center_size(
                        Pos2::new(item.right() - 10.0 - 10.0, center_y),
                        Vec2::new(20.0, 20.0),
                    );
                    Icon::OpenLink.paint(ui, open_rect, tint);
                }
            }
        }
    }
}
