//! ターゲットペインとアセット一覧で共有する描画ヘルパー。
//!
//! 数値はすべて TurboWarp の CSS（`reference/scratch-gui/src/components/...`）から取っている。
//! scratch-gui は `1rem = 16px`、`box-sizing: border-box`。

use std::borrow::Cow;

use egui::load::Bytes;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, ImageSource, Key, Layout, Margin, Painter,
    Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};
use rw_bridge::Runtime;
use rw_core::Command;
use rw_theme::{Accent, REM, Theme};

// ---------------------------------------------------------------------------
// CSS の数値
// ---------------------------------------------------------------------------

pub const MAIN_BUTTON: f32 = 2.75 * REM; // 44px
pub const MORE_BUTTON: f32 = 2.25 * REM; // 36px

/// `.input-form` の高さ (2rem)。
pub const INPUT_HEIGHT: f32 = 2.0 * REM;
/// `.input-small` の幅 (3rem)。
pub const INPUT_SMALL_WIDTH: f32 = 3.0 * REM;
/// `.sprite-input` の幅 (8rem)。
pub const SPRITE_NAME_WIDTH: f32 = 8.0 * REM;
/// `.larger-input input` の幅 (4rem)。
pub const LARGER_INPUT_WIDTH: f32 = 4.0 * REM;
/// `.toggle-buttons .button` の一辺。
pub const TOGGLE_SIZE: f32 = 34.0;

// ---------------------------------------------------------------------------
// 色
// ---------------------------------------------------------------------------

/// `hsla(0, 42%, 51%, 1)` など、アクセントごとの `looks-secondary-dark`。
pub fn looks_secondary_dark(theme: &Theme) -> Color32 {
    match theme.accent {
        Accent::Red | Accent::Rainbow => Color32::from_rgb(0xB7, 0x4E, 0x4E),
        Accent::Purple => Color32::from_rgb(0x71, 0x4E, 0xB6),
        Accent::Blue => Color32::from_rgb(0x33, 0x73, 0xCC),
    }
}

/// アクションのホバー色。red/rainbow アクセントだけ `hsla(10, 85%, 65%, 1)`。
pub fn extensions_primary(theme: &Theme) -> Color32 {
    match theme.accent {
        Accent::Red | Accent::Rainbow => Color32::from_rgb(0xF2, 0x73, 0x5A),
        _ => Color32::from_rgb(0x0F, 0xBD, 0x8C),
    }
}

/// `$data-primary` / `$error-primary`。
pub fn data_primary() -> Color32 {
    Color32::from_rgb(0xFF, 0x8C, 0x1A)
}

/// `$input-background` と `$assets-background` はライトテーマでは白。
pub fn assets_background(theme: &Theme) -> Color32 {
    theme.ui_white
}

/// CSS の `filter: grayscale(100%)`（Rec.601）。
pub fn grayscale(color: Color32) -> Color32 {
    let l = 0.299 * color.r() as f32 + 0.587 * color.g() as f32 + 0.114 * color.b() as f32;
    let l = l.round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(l, l, l)
}

/// `$ui-black-transparent`（15% の黒）。
pub fn black_transparent(theme: &Theme) -> Color32 {
    theme.ui_black_transparent
}

/// `$looks-transparent`（アクセント 35%）。テーマ側の値を使う。
pub fn looks_transparent(theme: &Theme) -> Color32 {
    theme.looks_transparent
}

pub fn looks_light_transparent(theme: &Theme) -> Color32 {
    theme.looks_light_transparent
}

// ---------------------------------------------------------------------------
// テキスト
// ---------------------------------------------------------------------------

/// CSS の px を egui のフォントサイズにそのまま使う。
pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// 太字はフォントを持たないので、半ピクセルずらして二度描きして近似する。
pub fn draw_text(
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    size: f32,
    color: Color32,
    bold: bool,
) {
    if text.is_empty() {
        return;
    }
    let galley = painter.layout_no_wrap(text.to_owned(), font(size), color);
    let size_v = galley.size();
    let offset = Vec2::new(
        -align.x().to_factor() * size_v.x,
        -align.y().to_factor() * size_v.y,
    );
    let mut at = pos + offset;
    at.x = at.x.round();
    at.y = at.y.round();
    if bold {
        let mut shadow = at;
        shadow.x += 0.5;
        painter.galley(shadow, galley.clone(), color);
    }
    painter.galley(at, galley, color);
}

/// 一行で省略記号付きのテキスト。`rect` の左端から描き、縦は中央。
pub fn draw_text_truncated(
    painter: &Painter,
    rect: Rect,
    text: &str,
    size: f32,
    color: Color32,
    bold: bool,
) {
    if text.is_empty() || rect.width() <= 0.0 {
        return;
    }
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id: font(size),
            color,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping {
        max_width: rect.width(),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    let mut at = Pos2::new(
        rect.left(),
        (rect.center().y - galley.size().y / 2.0).round(),
    );
    if bold {
        let mut shadow = at;
        shadow.x += 0.5;
        painter.galley(shadow, galley.clone(), color);
    }
    at.y = at.y.round();
    painter.galley(at, galley, color);
}

// ---------------------------------------------------------------------------
// アイコン
// ---------------------------------------------------------------------------

/// `tw-recolor` と同じく `#855CD6`（旧 looks-secondary）をアクセント色に置き換える。
/// 白いアイコン（action-menu / asset-panel）は `gui_asset!` をそのまま使う。
pub fn recolored_svg(bytes: &'static [u8], name: &str, color: Color32) -> ImageSource<'static> {
    // URI に `#` を入れるとフラグメント扱いになるので、色は # 抜きで入れる。
    let hex = format!("{:02x}{:02x}{:02x}", color.r(), color.g(), color.b());
    let source = std::str::from_utf8(bytes).unwrap_or_default();
    let recolored = source
        .replace("#855CD6", &format!("#{hex}"))
        .replace("#855cd6", &format!("#{hex}"));
    ImageSource::Bytes {
        uri: Cow::Owned(format!("bytes://recolor/{name}-{hex}.svg")),
        bytes: Bytes::Shared(recolored.into_bytes().into()),
    }
}

/// 元の縦横比を保ったまま `rect` に収める。
pub fn paint_image_contained(ui: &Ui, rect: Rect, source: ImageSource<'static>) {
    let image = egui::Image::new(source);
    if let Ok(egui::load::TexturePoll::Ready { texture }) =
        image.load_for_size(ui.ctx(), rect.size())
    {
        if texture.size.x <= 0.0 || texture.size.y <= 0.0 {
            return;
        }
        let scale = (rect.width() / texture.size.x)
            .min(rect.height() / texture.size.y)
            .min(1.0);
        let dst = Rect::from_center_size(rect.center(), texture.size * scale);
        egui::Image::new(ImageSource::Texture(texture)).paint_at(ui, dst);
    }
}

/// 枠にぴったり（アスペクト比は無視）。
pub fn paint_icon(ui: &Ui, rect: Rect, source: ImageSource<'static>) {
    egui::Image::new(source).paint_at(ui, rect);
}

// ---------------------------------------------------------------------------
// BufferedInput
// ---------------------------------------------------------------------------

/// `components/forms/input.css` の見た目。
#[derive(Clone, Copy)]
pub struct InputStyle {
    pub width: f32,
    pub height: f32,
    pub font_size: f32,
    pub padding: f32,
    pub centered: bool,
}

impl InputStyle {
    pub const NORMAL: Self = Self {
        width: SPRITE_NAME_WIDTH,
        height: INPUT_HEIGHT,
        font_size: 10.0,
        padding: 12.0,
        centered: false,
    };
    pub const SMALL: Self = Self {
        width: INPUT_SMALL_WIDTH,
        height: INPUT_HEIGHT,
        font_size: 10.0,
        padding: 8.0,
        centered: true,
    };
    pub const LARGER: Self = Self {
        width: LARGER_INPUT_WIDTH,
        ..Self::SMALL
    };
}

pub struct InputEvents {
    /// Enter かフォーカス喪失で確定した文字列。
    pub submitted: Option<String>,
    pub focus_gained: bool,
    pub clicked: bool,
}

/// フォーカスが外れるか Enter で `submitted` を返す入力欄。
///
/// `display` は編集していないときに表示する値（数値欄は丸めた文字列を渡す）。
/// 編集中の文字列は egui の一時データに保持する。
#[allow(clippy::too_many_arguments)]
pub fn buffered_input(
    ui: &mut Ui,
    id: egui::Id,
    rect: Rect,
    display: &str,
    placeholder: &str,
    style: InputStyle,
    disabled: bool,
    theme: &Theme,
) -> InputEvents {
    let had_focus = ui.memory(|m| m.has_focus(id));
    let mut buffer = ui
        .data_mut(|d| d.get_temp::<String>(id))
        .unwrap_or_default();
    if !had_focus {
        buffer = if disabled {
            String::new()
        } else {
            display.to_owned()
        };
    }

    // 背景・枠
    let radius = style.height / 2.0;
    let border = if disabled {
        black_transparent(theme)
    } else if had_focus || ui.rect_contains_pointer(rect) {
        theme.looks_secondary
    } else {
        black_transparent(theme)
    };
    ui.painter().rect(
        rect,
        radius,
        assets_background(theme),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if had_focus {
        // `.input-form:focus { box-shadow: 0 0 0 0.25rem $looks-transparent; }`
        let ring = Rect::from_center_size(rect.center(), rect.size() + Vec2::splat(8.0));
        ui.painter().rect_stroke(
            ring,
            radius + 4.0,
            Stroke::new(4.0, looks_transparent(theme)),
            StrokeKind::Middle,
        );
    }

    let inner = rect.shrink2(Vec2::new(style.padding, 1.0));
    let text_color = if disabled {
        Color32::from_rgba_unmultiplied(
            theme.text_primary.r(),
            theme.text_primary.g(),
            theme.text_primary.b(),
            128,
        )
    } else {
        theme.text_primary
    };

    let mut edit = egui::TextEdit::singleline(&mut buffer)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(Margin::ZERO)
        .font(font(style.font_size))
        .text_color(text_color)
        .hint_text(placeholder)
        .desired_width(inner.width())
        .align(if style.centered {
            Align2::CENTER_CENTER
        } else {
            Align2::LEFT_CENTER
        });
    if disabled {
        edit = edit.interactive(false);
    }

    let response = ui
        .scope_builder(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::centered_and_justified(egui::Direction::TopDown)),
            |ui| {
                ui.style_mut().visuals.selection.bg_fill = theme.looks_secondary;
                ui.style_mut().visuals.selection.stroke = Stroke::new(1.0, theme.ui_white);
                ui.style_mut().visuals.text_cursor.stroke = Stroke::new(1.0, theme.text_primary);
                ui.put(inner, edit)
            },
        )
        .inner;

    // 入力欄の余白（丸い端）をクリックしてもフォーカスする。
    if !disabled
        && ui.rect_contains_pointer(rect)
        && ui.input(|i| i.pointer.primary_clicked())
        && !response.has_focus()
    {
        response.request_focus();
    }

    let entered = response.has_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if entered {
        response.surrender_focus();
    }
    let lost = response.lost_focus() && !entered;
    let submitted = if !disabled && (entered || lost) {
        Some(buffer.clone())
    } else {
        None
    };
    if submitted.is_some() {
        buffer = if disabled {
            String::new()
        } else {
            display.to_owned()
        };
    }
    ui.data_mut(|d| d.insert_temp(id, buffer));

    InputEvents {
        focus_gained: response.gained_focus(),
        clicked: response.clicked(),
        submitted,
    }
}

/// 数値欄の表示文字列（scratch-gui と同じく四捨五入）。
pub fn rounded(value: f64) -> String {
    format!("{}", value.round() as i64)
}

/// `Label`（`forms/label.css`）。入力欄の左に置く 10px のラベル。
pub fn draw_label(
    painter: &Painter,
    right_x: f32,
    center_y: f32,
    text: &str,
    theme: &Theme,
    secondary: bool,
) {
    let color = if secondary {
        Color32::from_rgba_unmultiplied(
            theme.text_primary.r(),
            theme.text_primary.g(),
            theme.text_primary.b(),
            204,
        )
    } else {
        theme.text_primary
    };
    draw_text(
        painter,
        Pos2::new(right_x, center_y),
        Align2::RIGHT_CENTER,
        text,
        10.0,
        color,
        !secondary,
    );
}

/// ラベルの幅（右マージン 8px を除く）。
pub fn label_width(ui: &Ui, text: &str, secondary: bool) -> f32 {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font(10.0), Color32::WHITE);
    let bold = if secondary { 0.0 } else { 0.5 };
    galley.size().x + bold
}

// ---------------------------------------------------------------------------
// ToggleButtons
// ---------------------------------------------------------------------------

pub struct ToggleButton {
    /// ブラウザの `title` 属性相当（スクリーンリーダー / ツールチップ用）。
    #[allow(dead_code)]
    pub title: String,
    pub icon: ImageSource<'static>,
    pub selected: bool,
}

/// `components/toggle-buttons`。34x34 のボタンを横に並べ、外側の角だけ丸める。
/// 戻り値はクリックされたインデックス。
pub fn toggle_buttons(
    ui: &mut Ui,
    rect: Rect,
    buttons: &[ToggleButton],
    icon_size: f32,
    disabled: bool,
    theme: &Theme,
) -> Option<usize> {
    let mut clicked = None;
    let painter = ui.painter().with_clip_rect(rect);
    let stroke = Stroke::new(1.0, black_transparent(theme));
    // 外枠は全体で 1 つの角丸矩形（最初と最後の外側の角だけ丸い）。
    painter.rect_stroke(rect, 4.0, stroke, StrokeKind::Inside);
    for i in 1..buttons.len() {
        let x = rect.left() + i as f32 * TOGGLE_SIZE;
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            stroke,
        );
    }
    for (i, button) in buttons.iter().enumerate() {
        let b = Rect::from_min_size(
            Pos2::new(rect.left() + i as f32 * TOGGLE_SIZE, rect.top()),
            Vec2::new(TOGGLE_SIZE, TOGGLE_SIZE),
        );
        let id = ui.make_persistent_id(("toggle", rect.left() as i32, rect.top() as i32, i));
        let response = ui.interact(
            b,
            id,
            if disabled {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        if response.hovered() && !disabled {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if button.selected {
            let last = i + 1 == buttons.len();
            painter.rect_filled(
                b.shrink(1.0),
                CornerRadius {
                    nw: if i == 0 { 4 } else { 0 },
                    sw: if i == 0 { 4 } else { 0 },
                    ne: if last { 4 } else { 0 },
                    se: if last { 4 } else { 0 },
                },
                looks_light_transparent(theme),
            );
        }
        let icon_rect = Rect::from_center_size(b.center(), Vec2::splat(icon_size));
        paint_icon(ui, icon_rect, button.icon.clone());
        if response.clicked() && !disabled {
            clicked = Some(i);
        }
    }
    clicked
}

// ---------------------------------------------------------------------------
// コンテキストメニュー
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct ContextMenuItem {
    pub label: String,
    pub dangerous: bool,
    pub bordered: bool,
    pub command: Command,
}

#[derive(Clone)]
struct OpenContextMenu {
    pos: Pos2,
    pass: u64,
    items: Vec<ContextMenuItem>,
}

pub fn open_context_menu(ui: &Ui, id: egui::Id, pos: Pos2, items: Vec<ContextMenuItem>) {
    // `data_mut` の中から Context を触るとデッドロックするので先に取る。
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| {
        d.insert_temp(
            id,
            OpenContextMenu {
                pos: pos + Vec2::new(0.0, 2.0),
                pass,
                items,
            },
        )
    });
}

/// 開いていればメニューを描く。クリックされたコマンドはここで送る。
pub fn show_context_menu(ui: &Ui, id: egui::Id, theme: &Theme, rt: &mut dyn Runtime) {
    let Some(menu) = ui.data(|d| d.get_temp::<OpenContextMenu>(id)) else {
        return;
    };
    let ctx = ui.ctx().clone();
    let mut close = false;
    let area = egui::Area::new(id.with("area"))
        .order(egui::Order::Foreground)
        .fixed_pos(menu.pos)
        .show(&ctx, |ui| {
            // `.context-menu { min-width: 130px; }`。Area の available_width は
            // egui の既定サイズ (600px) になるので、中身の幅から決める。
            let text_width = menu
                .items
                .iter()
                .map(|item| {
                    ui.painter()
                        .layout_no_wrap(item.label.clone(), font(13.6), theme.text_primary)
                        .size()
                        .x
                })
                .fold(0.0_f32, f32::max);
            let width = (text_width + 24.0).max(130.0);
            ui.set_min_width(width);
            egui::Frame::NONE
                .fill(theme.ui_white)
                .stroke(Stroke::new(1.0, black_transparent(theme)))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 0],
                    blur: 5,
                    spread: 1,
                    color: theme.ui_black_transparent,
                })
                .corner_radius(4.0)
                .inner_margin(Margin {
                    left: 0,
                    right: 0,
                    top: 5,
                    bottom: 5,
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    for item in &menu.items {
                        let (rect, response) =
                            ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
                        if item.bordered {
                            ui.painter().line_segment(
                                [rect.left_top(), rect.right_top()],
                                Stroke::new(1.0, black_transparent(theme)),
                            );
                        }
                        if response.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            let bg = if item.dangerous {
                                data_primary()
                            } else {
                                theme.looks_secondary
                            };
                            ui.painter().rect_filled(rect, 0.0, bg);
                        }
                        let color = if response.hovered() {
                            theme.ui_white
                        } else {
                            theme.text_primary
                        };
                        draw_text(
                            ui.painter(),
                            Pos2::new(rect.left() + 12.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            &item.label,
                            13.6,
                            color,
                            false,
                        );
                        if response.clicked() {
                            rt.send(item.command.clone());
                            close = true;
                        }
                    }
                });
        });
    let menu_rect = area.response.rect;
    let pass = ctx.cumulative_pass_nr();
    if close {
        ui.data_mut(|d| d.remove::<OpenContextMenu>(id));
        return;
    }
    // 開いたフレームのクリックでは閉じない。
    if pass > menu.pass {
        let pressed_outside = ctx.input(|i| {
            i.pointer.any_click()
                && i.pointer
                    .interact_pos()
                    .map(|p| !menu_rect.expand(2.0).contains(p))
                    .unwrap_or(false)
        });
        if pressed_outside || ctx.input(|i| i.key_pressed(Key::Escape)) {
            ui.data_mut(|d| d.remove::<OpenContextMenu>(id));
        }
    }
}

// ---------------------------------------------------------------------------
// ツールチップ（react-tooltip の solid テーマ）
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TooltipPlace {
    Left,
    Right,
}

/// ボタンの脇にツールチップを描く。`rect` は対象ボタン。
pub fn draw_tooltip(ui: &Ui, rect: Rect, text: &str, place: TooltipPlace, theme: &Theme) {
    if text.is_empty() {
        return;
    }
    let ctx = ui.ctx().clone();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::unique(("rw_tooltip", rect.left() as i32, rect.top() as i32)),
    ));
    let galley = painter.layout_no_wrap(text.to_owned(), font(12.0), theme.ui_white);
    let padding = Vec2::new(8.0, 5.0);
    let size = galley.size() + padding * 2.0;
    let arrow = 8.0;
    let gap = 8.0;
    let body = match place {
        TooltipPlace::Left => Rect::from_min_size(
            Pos2::new(
                rect.left() - gap - arrow - size.x,
                rect.center().y - size.y / 2.0,
            ),
            size,
        ),
        TooltipPlace::Right => Rect::from_min_size(
            Pos2::new(rect.right() + gap + arrow, rect.center().y - size.y / 2.0),
            size,
        ),
    };
    let bg = extensions_primary(theme);
    painter.rect(
        body,
        4.0,
        bg,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 25)),
        StrokeKind::Inside,
    );
    // 矢印（45 度回した四角）
    let center = match place {
        TooltipPlace::Left => Pos2::new(body.right() + arrow / 2.0, body.center().y),
        TooltipPlace::Right => Pos2::new(body.left() - arrow / 2.0, body.center().y),
    };
    let mut square = Vec::with_capacity(4);
    let r = arrow / 2.0 * std::f32::consts::SQRT_2;
    // 単純なひし形で近似する。
    square.push(Pos2::new(center.x - r * 0.7, center.y));
    square.push(Pos2::new(center.x, center.y - r * 0.7));
    square.push(Pos2::new(center.x + r * 0.7, center.y));
    square.push(Pos2::new(center.x, center.y + r * 0.7));
    painter.add(egui::Shape::convex_polygon(square, bg, Stroke::NONE));
    painter.galley(body.min + padding, galley, theme.ui_white);
}

// ---------------------------------------------------------------------------
// ユーティリティ
// ---------------------------------------------------------------------------

/// JSON 文字列リテラル（引用符込み）。`Command::Raw` の引数を組み立てるのに使う。
pub fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `Command::Raw` を作る。ホストは位置引数の JSON 配列を受け取る（docs/bridge.md）ので、
/// オブジェクト1つだけを渡されたら、それを唯一の引数として配列に包む。
pub fn raw(method: &str, args_json: String) -> Command {
    let args_json = if args_json.trim_start().starts_with('{') {
        format!("[{args_json}]")
    } else {
        args_json
    };
    Command::Raw {
        method: method.to_owned(),
        args_json,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_string_escapes() {
        assert_eq!(json_string("a\"b"), "\"a\\\"b\"");
        assert_eq!(json_string("a\\b"), "\"a\\\\b\"");
        assert_eq!(json_string("a\nb"), "\"a\\nb\"");
    }

    #[test]
    fn grayscale_uses_rec601_weights() {
        assert_eq!(grayscale(Color32::WHITE), Color32::from_rgb(255, 255, 255));
        assert_eq!(grayscale(Color32::BLACK), Color32::from_rgb(0, 0, 0));
    }

    #[test]
    fn rounded_matches_javascript() {
        assert_eq!(rounded(89.5), "90");
        assert_eq!(rounded(-89.5), "-90");
        assert_eq!(rounded(90.4), "90");
    }
}
