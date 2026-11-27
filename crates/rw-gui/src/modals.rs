//! モーダル（設定、ライブラリ、拡張機能ライブラリ、読み込み中表示など）。
//! TODO: scratch-gui の各モーダルを 1:1 で再現する。

use rw_bridge::Runtime;
use rw_core::AppState;
use rw_theme::Theme;

/// 最前面に描くモーダル。開いていなければ何もしない。
pub fn show(ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    let _ = (ctx, state, rt, theme);
}
