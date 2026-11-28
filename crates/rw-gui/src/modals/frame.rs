//! モーダルの共通フレーム。`components/modal/modal.css` の 1:1 再現。
//!
//! - オーバーレイ: `$ui-modal-overlay` = `var(--motion-primary-transparent)`
//! - 枠: 白 25% の 4px ボーダー、半径 8px、上から 100px
//! - ヘッダー: 高さ 50px、`$ui-modal-header-background`（= looks-secondary）、白文字 16px
//! - 左右のヘッダー項目は 20rem (320px) で、タイトルは画面中央

use egui::{
    Align2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use rw_theme::{
    Theme,
    text::{self, Overflow, TextStyle},
};

/// `$library-header-height` (3.125rem)
pub const HEADER_HEIGHT: f32 = 50.0;
/// `$space` (0.5rem)
pub const SPACE: f32 = 8.0;
/// `.modal-content` の border 幅
pub const BORDER: f32 = 4.0;
/// `.modal-content` の `margin-top`
pub const TOP_MARGIN: f32 = 100.0;

/// scratch-gui の CSS 変数のうち `rw_theme::Theme` にまだ無いもの。
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub overlay: Color32,
    pub modal_background: Color32,
    pub modal_foreground: Color32,
    pub header_background: Color32,
    pub header_foreground: Color32,
    pub ui_secondary: Color32,
    pub ui_tertiary: Color32,
    pub ui_white: Color32,
    pub input_background: Color32,
    pub ui_white_transparent: Color32,
    pub ui_black_transparent: Color32,
    pub looks_secondary: Color32,
    pub looks_transparent: Color32,
    pub looks_light_transparent: Color32,
    pub text_primary: Color32,
    pub data_primary: Color32,
    pub badge_background: Color32,
    pub badge_border: Color32,
    pub extensions_light: Color32,
    pub extensions_tertiary: Color32,
    pub extensions_transparent: Color32,
    pub error_primary: Color32,
    pub link_color: Color32,
}

pub fn palette(theme: &Theme) -> Palette {
    Palette {
        overlay: theme.ui_modal_overlay,
        modal_background: theme.ui_modal_background,
        modal_foreground: theme.ui_modal_foreground,
        header_background: theme.ui_modal_header_background,
        header_foreground: theme.ui_modal_header_foreground,
        ui_secondary: theme.ui_secondary,
        ui_tertiary: theme.ui_tertiary,
        ui_white: theme.ui_white,
        input_background: theme.input_background,
        ui_white_transparent: theme.ui_white_transparent,
        ui_black_transparent: theme.ui_black_transparent,
        looks_secondary: theme.looks_secondary,
        looks_transparent: theme.looks_transparent,
        looks_light_transparent: theme.looks_light_transparent,
        text_primary: theme.text_primary,
        data_primary: theme.data_primary,
        badge_background: theme.badge_background,
        badge_border: theme.badge_border,
        extensions_light: theme.extensions_light,
        extensions_tertiary: theme.extensions_tertiary,
        extensions_transparent: theme.extensions_transparent,
        error_primary: theme.error_primary,
        link_color: theme.link_color,
    }
}

/// モーダルの見た目の指定。
pub struct ModalSpec {
    pub title: String,
    /// CSS の `max-width`。ボーダー 4px×2 は外側に足される。
    pub width: Option<f32>,
    /// `.modal-content.full-screen`
    pub fullscreen: bool,
    /// ヘッダー左の「Help」ボタンを出すか（`onHelp`）。
    pub help: bool,
    /// 背景（フルスクリーン時は `$ui-secondary`、通常は白）。
    pub body_fill: Option<Color32>,
    /// 上端の余白。既定は `.modal-content` の `margin-top: 100px`。
    pub top: f32,
    /// Whether pressing Escape closes this modal.
    pub close_on_escape: bool,
}

impl ModalSpec {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            width: None,
            fullscreen: false,
            help: false,
            body_fill: None,
            top: TOP_MARGIN,
            close_on_escape: true,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn fullscreen(mut self) -> Self {
        self.fullscreen = true;
        self
    }

    pub fn top(mut self, top: f32) -> Self {
        self.top = top;
        self
    }

    pub fn close_on_escape(mut self, allow: bool) -> Self {
        self.close_on_escape = allow;
        self
    }
}

/// モーダルの描画結果。
#[allow(dead_code)]
pub struct ModalFrame<R> {
    pub inner: Option<R>,
    /// × / ← / Escape / 背景クリックで閉じる要求があった。
    pub close: bool,
    pub help_clicked: bool,
    /// ヘッダーを除いた本文の領域。
    pub body_rect: Rect,
}

/// 共通フレームを描く。`content` はヘッダーの下に描画する。
pub fn modal<R>(
    ctx: &egui::Context,
    theme: &Theme,
    id: &str,
    spec: &ModalSpec,
    content: impl FnOnce(&mut Ui, Rect) -> R,
) -> ModalFrame<R> {
    let pal = palette(theme);
    let screen = ctx.content_rect();
    let fullscreen = spec.fullscreen;
    let width = if fullscreen {
        screen.width()
    } else {
        (spec.width.unwrap_or(750.0) + BORDER * 2.0)
            .min((screen.width() - BORDER * 2.0).max(120.0))
    };
    let top = if fullscreen {
        0.0
    } else if screen.height() <= 600.0 {
        spec.top.min(40.0)
    } else {
        spec.top
    };

    let area = if fullscreen {
        egui::Modal::default_area(Id::unique(id)).anchor(Align2::LEFT_TOP, Vec2::ZERO)
    } else {
        egui::Modal::default_area(Id::unique(id)).anchor(Align2::CENTER_TOP, vec2(0.0, top))
    };
    let frame = if fullscreen {
        egui::Frame::NONE.fill(spec.body_fill.unwrap_or(pal.ui_secondary))
    } else {
        egui::Frame::NONE
            .fill(spec.body_fill.unwrap_or(pal.modal_background))
            .stroke(Stroke::new(BORDER, pal.ui_white_transparent))
            .corner_radius(CornerRadius::same(SPACE as u8))
    };

    let mut close = false;
    let mut help_clicked = false;
    let mut body_rect = Rect::NOTHING;

    let response = egui::Modal::new(Id::unique(id))
        .area(area)
        .frame(frame)
        .backdrop_color(pal.overlay)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.set_width(width);
            if fullscreen {
                ui.set_min_height(screen.height());
            }

            let header = ui
                .allocate_exact_size(vec2(ui.available_width(), HEADER_HEIGHT), Sense::hover())
                .0;

            // 上端だけ角を丸める（外枠の半径 8 - border 4 = 4）
            let radius = if fullscreen {
                CornerRadius::ZERO
            } else {
                CornerRadius {
                    nw: 4,
                    ne: 4,
                    sw: 0,
                    se: 0,
                }
            };
            ui.painter()
                .rect_filled(header, radius, pal.header_background);

            let center = pos2(header.center().x, header.center().y);

            // タイトル（左右 320px を無視して画面中央に置く）
            text::paint_aligned(
                ui.painter(),
                center,
                Align2::CENTER_CENTER,
                &spec.title,
                TextStyle::gui(16.0),
                pal.header_foreground,
            );

            let rtl = rw_i18n::is_rtl();
            if fullscreen {
                // LTR: 左に「← Back」、RTL: 右に「Back →」（アイコン反転）
                let button = if rtl {
                    Rect::from_min_size(
                        pos2(header.right() - 16.0 - 140.0, header.top()),
                        vec2(140.0, HEADER_HEIGHT),
                    )
                } else {
                    Rect::from_min_size(
                        pos2(header.left() + 16.0, header.top()),
                        vec2(140.0, HEADER_HEIGHT),
                    )
                };
                let resp = ui
                    .interact(button, ui.scope_id().with("modal-back"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if rtl {
                    let icon_rect = Rect::from_center_size(
                        pos2(button.right() - 12.0, button.center().y),
                        vec2(24.0, 24.0),
                    );
                    crate::stage_header::icons::paint_image_flipped(
                        ui,
                        egui::Image::new(rw_theme::gui_asset!("lib/assets/icon--back.svg")),
                        icon_rect,
                        Color32::WHITE,
                    );
                    text::paint_aligned(
                        ui.painter(),
                        pos2(icon_rect.left() - 8.0, button.center().y),
                        Align2::RIGHT_CENTER,
                        rw_i18n::t("gui.modal.back", "Back"),
                        TextStyle::gui(16.0),
                        pal.header_foreground,
                    );
                } else {
                    let icon_rect = Rect::from_center_size(
                        pos2(button.left() + 12.0, button.center().y),
                        vec2(24.0, 24.0),
                    );
                    egui::Image::new(rw_theme::gui_asset!("lib/assets/icon--back.svg"))
                        .paint_at(ui, icon_rect);
                    text::paint_aligned(
                        ui.painter(),
                        pos2(icon_rect.right() + 8.0, button.center().y),
                        Align2::LEFT_CENTER,
                        rw_i18n::t("gui.modal.back", "Back"),
                        TextStyle::gui(16.0),
                        pal.header_foreground,
                    );
                }
                if resp.clicked() {
                    close = true;
                }
            } else {
                if spec.help {
                    let help_rect = if rtl {
                        Rect::from_min_size(
                            pos2(header.right() - 12.0 - 76.0, header.center().y - 12.0),
                            vec2(76.0, 24.0),
                        )
                    } else {
                        Rect::from_min_size(
                            pos2(header.left() + 12.0, header.center().y - 12.0),
                            vec2(76.0, 24.0),
                        )
                    };
                    let resp = ui
                        .interact(help_rect, ui.scope_id().with("modal-help"), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if rtl {
                        egui::Image::new(rw_theme::gui_asset!("lib/assets/icon--help.svg"))
                            .paint_at(
                                ui,
                                Rect::from_center_size(
                                    pos2(help_rect.right() - 12.0, help_rect.center().y),
                                    vec2(24.0, 24.0),
                                ),
                            );
                        text::paint_aligned(
                            ui.painter(),
                            pos2(help_rect.right() - 24.0, help_rect.center().y),
                            Align2::RIGHT_CENTER,
                            rw_i18n::t("gui.modal.help", "Help"),
                            TextStyle::gui(12.0),
                            pal.header_foreground,
                        );
                    } else {
                        egui::Image::new(rw_theme::gui_asset!("lib/assets/icon--help.svg"))
                            .paint_at(
                                ui,
                                Rect::from_center_size(
                                    pos2(help_rect.left() + 12.0, help_rect.center().y),
                                    vec2(24.0, 24.0),
                                ),
                            );
                        text::paint_aligned(
                            ui.painter(),
                            pos2(help_rect.left() + 24.0, help_rect.center().y),
                            Align2::LEFT_CENTER,
                            rw_i18n::t("gui.modal.help", "Help"),
                            TextStyle::gui(12.0),
                            pal.header_foreground,
                        );
                    }
                    if resp.clicked() {
                        help_clicked = true;
                    }
                }
                close |= close_button(ui, &pal, header, "modal-close");
            }

            // Area の前フレームの矩形に引きずられないよう、本文の領域は画面から計算する。
            let rect = Rect::from_min_max(
                pos2(header.left(), header.bottom()),
                pos2(header.right(), screen.bottom()),
            );
            body_rect = rect;
            content(ui, rect)
        });

    if response.should_close() {
        let escape_pressed = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if spec.close_on_escape || !escape_pressed {
            close = true;
        }
    }

    ModalFrame {
        inner: Some(response.inner),
        close,
        help_clicked,
        body_rect,
    }
}

/// 右上（RTL では左上）の × ボタン。`components/close-button/close-button.css` の `large`。
pub fn close_button(ui: &mut Ui, pal: &Palette, header: Rect, id: &str) -> bool {
    let cx = if rw_i18n::is_rtl() {
        header.left() + 16.0 + 14.0
    } else {
        header.right() - 16.0 - 14.0
    };
    let button = Rect::from_center_size(pos2(cx, header.center().y), vec2(36.0, 36.0));
    let resp = ui
        .interact(button, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = resp.hovered();
    let size = if hovered { 30.0 } else { 28.0 };
    let center = button.center();
    ui.painter()
        .circle_filled(center, size / 2.0, pal.ui_black_transparent);
    if hovered {
        ui.painter().circle_stroke(
            center,
            size / 2.0 + 2.0,
            Stroke::new(2.0, pal.ui_black_transparent),
        );
    }

    // icon--close.svg は「＋」で、CSS で 45° 回転される。12x12 の × を直接描く。
    let r = 6.0;
    let stroke = Stroke::new(2.0, pal.header_foreground);
    ui.painter()
        .line_segment([center + vec2(-r, -r), center + vec2(r, r)], stroke);
    ui.painter()
        .line_segment([center + vec2(r, -r), center + vec2(-r, r)], stroke);
    resp.clicked()
}

/// 画像を rect にぴったり収める（縦横比は維持せず、CSS の `max-width/height: 100%` 相当）。
pub fn image_fit(ui: &Ui, rect: Rect, source: egui::ImageSource<'static>) {
    egui::Image::new(source).paint_at(ui, rect);
}

/// TurboWarp の丸いチェックボックス（`tw-fancy-checkbox/checkbox.css`）。
pub fn checkbox(ui: &mut Ui, rect: Rect, checked: bool, pal: &Palette, id: &str) -> bool {
    let resp = ui
        .interact(rect, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let stroke_color = if checked {
        pal.looks_secondary
    } else {
        pal.ui_black_transparent
    };
    let fill = if checked {
        pal.looks_secondary
    } else {
        pal.input_background
    };
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(
            rect.expand(2.0),
            CornerRadius::same(5),
            Color32::from_rgba_unmultiplied(
                pal.looks_transparent.r(),
                pal.looks_transparent.g(),
                pal.looks_transparent.b(),
                60,
            ),
        );
    }
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        fill,
        Stroke::new(1.0, stroke_color),
        StrokeKind::Inside,
    );
    if checked {
        // checkbox.svg 相当（白いチェック）
        let s = rect.width();
        let p = |x: f32, y: f32| pos2(rect.left() + x * s, rect.top() + y * s);
        ui.painter().add(egui::Shape::line(
            vec![p(0.22, 0.52), p(0.42, 0.72), p(0.78, 0.30)],
            Stroke::new(2.0, Color32::WHITE),
        ));
    }
    resp.clicked()
}

pub fn text_left(ui: &Ui, rect: Rect, value: &str, size: f32, color: Color32) {
    let layout = text::layout(
        ui.ctx(),
        value,
        TextStyle::gui(size),
        Overflow::Ellipsis(rect.width()),
    );
    layout.paint(
        ui.painter(),
        pos2(rect.left(), rect.center().y - layout.size.y / 2.0),
        color,
    );
}

pub fn text_center(ui: &Ui, rect: Rect, value: &str, size: f32, color: Color32) {
    let layout = text::layout(
        ui.ctx(),
        value,
        TextStyle::gui(size),
        Overflow::Ellipsis(rect.width()),
    );
    layout.paint(ui.painter(), rect.center() - layout.size / 2.0, color);
}

pub fn text_wrapped(ui: &Ui, rect: Rect, value: &str, size: f32, color: Color32) -> f32 {
    let layout = text::layout(
        ui.ctx(),
        value,
        TextStyle::gui(size),
        Overflow::Wrap(rect.width()),
    );
    layout.paint(ui.painter(), rect.min, color);
    layout.size.y
}
