//! テキスト描画の小さなヘルパー。
//!
//! フォント読み込みは rw-theme の担当。ここでは CSS のフォントサイズ・色・
//! 太字（疑似ボールド）だけを指定する。

use egui::{Align2, Color32, FontId, Painter, Pos2};

/// テキストを描く。`bold` は 0.35px ずらして 2 回描く疑似ボールド。
pub fn draw(
    painter: &Painter,
    pos: Pos2,
    anchor: Align2,
    text: &str,
    size: f32,
    color: Color32,
    bold: bool,
) {
    if text.is_empty() {
        return;
    }
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(size), color);
    let rect = anchor.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley.clone(), color);
    if bold {
        painter.galley(rect.min + egui::vec2(0.6, 0.0), galley, color);
    }
}
