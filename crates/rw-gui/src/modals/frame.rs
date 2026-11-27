//! モーダルの共通フレーム。`components/modal/modal.css` の 1:1 再現。
//!
//! - オーバーレイ: `$ui-modal-overlay` = `var(--motion-primary-transparent)`
//! - 枠: 白 25% の 4px ボーダー、半径 8px、上から 100px
//! - ヘッダー: 高さ 50px、`$ui-modal-header-background`（= looks-secondary）、白文字 16px
//! - 左右のヘッダー項目は 20rem (320px) で、タイトルは画面中央

use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
    pos2, vec2,
};
use rw_theme::Theme;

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
    pub error_primary: Color32,
}

fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub fn palette(theme: &Theme) -> Palette {
    Palette {
        // --motion-primary-transparent: motion-primary の 90% (e6)
        overlay: Color32::from_rgba_unmultiplied(
            theme.motion_primary.r(),
            theme.motion_primary.g(),
            theme.motion_primary.b(),
            230,
        ),
        modal_background: hex(0xFFFFFF),
        modal_foreground: hex(0x575E75),
        header_background: theme.looks_secondary,
        header_foreground: hex(0xFFFFFF),
        ui_secondary: hex(0xE9F1FC),
        ui_tertiary: hex(0xD9E3F2),
        ui_white: hex(0xFFFFFF),
        ui_white_transparent: Color32::from_rgba_unmultiplied(255, 255, 255, 64),
        ui_black_transparent: theme.ui_black_transparent,
        looks_secondary: theme.looks_secondary,
        looks_transparent: theme.looks_transparent,
        looks_light_transparent: theme.looks_light_transparent,
        text_primary: theme.text_primary,
        data_primary: hex(0xFF8C1A),
        badge_background: hex(0xDBEBFF),
        badge_border: hex(0xB9D6FF),
        extensions_light: hex(0xF2C0B4),
        extensions_tertiary: hex(0xBD3F1F),
        error_primary: hex(0xFF8C1A),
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
        spec.width.unwrap_or(750.0) + BORDER * 2.0
    };
    let top = if fullscreen { 0.0 } else { spec.top };

    let area = if fullscreen {
        egui::Modal::default_area(Id::new(id)).anchor(Align2::LEFT_TOP, Vec2::ZERO)
    } else {
        egui::Modal::default_area(Id::new(id)).anchor(Align2::CENTER_TOP, vec2(0.0, top))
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

    let response = egui::Modal::new(Id::new(id))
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
            ui.painter().text(
                center,
                Align2::CENTER_CENTER,
                &spec.title,
                FontId::proportional(16.0),
                pal.header_foreground,
            );

            if fullscreen {
                // 左に「← Back」
                let button = Rect::from_min_size(
                    pos2(header.left() + 16.0, header.top()),
                    vec2(140.0, HEADER_HEIGHT),
                );
                let resp = ui.interact(button, ui.id().with("modal-back"), Sense::click());
                let icon_rect = Rect::from_center_size(
                    pos2(button.left() + 12.0, button.center().y),
                    vec2(24.0, 24.0),
                );
                egui::Image::new(rw_theme::gui_asset!("lib/assets/icon--back.svg"))
                    .paint_at(ui, icon_rect);
                ui.painter().text(
                    pos2(icon_rect.right() + 8.0, button.center().y),
                    Align2::LEFT_CENTER,
                    rw_i18n::t("gui.modal.back", "Back"),
                    FontId::proportional(16.0),
                    pal.header_foreground,
                );
                if resp.clicked() {
                    close = true;
                }
            } else {
                if spec.help {
                    let help_rect = Rect::from_min_size(
                        pos2(header.left() + 12.0, header.center().y - 12.0),
                        vec2(76.0, 24.0),
                    );
                    let resp = ui.interact(help_rect, ui.id().with("modal-help"), Sense::click());
                    egui::Image::new(rw_theme::gui_asset!("lib/assets/icon--help.svg")).paint_at(
                        ui,
                        Rect::from_center_size(
                            pos2(help_rect.left() + 12.0, help_rect.center().y),
                            vec2(24.0, 24.0),
                        ),
                    );
                    ui.painter().text(
                        pos2(help_rect.left() + 24.0, help_rect.center().y),
                        Align2::LEFT_CENTER,
                        rw_i18n::t("gui.modal.help", "Help"),
                        FontId::proportional(12.0),
                        pal.header_foreground,
                    );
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
        close = true;
    }

    ModalFrame {
        inner: Some(response.inner),
        close,
        help_clicked,
        body_rect,
    }
}

/// 右上の × ボタン。`components/close-button/close-button.css` の `large`。
pub fn close_button(ui: &mut Ui, pal: &Palette, header: Rect, id: &str) -> bool {
    let button = Rect::from_center_size(
        pos2(header.right() - 16.0 - 14.0, header.center().y),
        vec2(36.0, 36.0),
    );
    let resp = ui.interact(button, ui.id().with(id), Sense::click());
    let hovered = resp.hovered();
    let size = if hovered { 30.0 } else { 28.0 };
    let shadow = if hovered { 4.0 } else { 2.0 };
    let center = button.center();
    ui.painter()
        .circle_filled(center, size / 2.0 + shadow, pal.ui_black_transparent);
    ui.painter()
        .circle_filled(center, size / 2.0, pal.ui_black_transparent);

    // icon--close.svg は「＋」で、CSS で 45° 回転される。12x12 の × を直接描く。
    let r = 6.0;
    let stroke = Stroke::new(2.0, pal.ui_white);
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
    let resp = ui.interact(rect, ui.id().with(id), Sense::click());
    let stroke_color = if checked {
        pal.looks_secondary
    } else {
        pal.ui_black_transparent
    };
    let fill = if checked {
        pal.looks_secondary
    } else {
        pal.ui_white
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
            Stroke::new(2.0, pal.ui_white),
        ));
    }
    resp.clicked()
}

/// `text-overflow: ellipsis` 付きの 1 行テキスト。`max_width <= 0` なら切り詰めない。
pub fn ellipsized_galley(
    ui: &Ui,
    text: &str,
    size: f32,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let font = FontId::proportional(size);
    let full = ui
        .ctx()
        .fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font.clone(), color));
    if max_width <= 0.0 || full.size().x <= max_width {
        return full;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        let galley = ui
            .ctx()
            .fonts_mut(|f| f.layout_no_wrap(candidate, font.clone(), color));
        if galley.size().x <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut result: String = chars[..lo].iter().collect();
    result.push('…');
    ui.ctx()
        .fonts_mut(|f| f.layout_no_wrap(result, font, color))
}

/// 左揃え・縦中央でテキストを描く（必要なら省略記号で切る）。
pub fn text_left(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32) {
    let galley = ellipsized_galley(ui, text, size, color, rect.width());
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter().galley(pos2(rect.left(), y), galley, color);
}

/// 中央揃え・縦中央でテキストを描く。
pub fn text_center(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32) {
    let galley = ellipsized_galley(ui, text, size, color, rect.width());
    let pos = pos2(
        rect.center().x - galley.size().x / 2.0,
        rect.center().y - galley.size().y / 2.0,
    );
    ui.painter().galley(pos, galley, color);
}

/// 折り返しありのテキストを描き、使った高さを返す。
pub fn text_wrapped(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32) -> f32 {
    let font = FontId::proportional(size);
    let galley = ui
        .ctx()
        .fonts_mut(|f| f.layout(text.to_owned(), font, color, rect.width()));
    let height = galley.size().y;
    ui.painter().galley(rect.min, galley, color);
    height
}
