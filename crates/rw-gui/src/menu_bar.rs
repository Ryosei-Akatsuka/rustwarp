//! TODO: scratch-gui の対応コンポーネントを 1:1 で再現する（docs/ownership.md 参照）。

use rw_bridge::Runtime;
use rw_core::AppState;
use rw_theme::Theme;

pub fn show(ui: &mut egui::Ui, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
    let _ = (state, rt);
    ui.painter().rect_filled(ui.max_rect(), 0.0, theme.ui_white);
    ui.add(egui::Image::new(rw_theme::gui_asset!("components/menu-bar/tw-advanced.svg")).max_height(20.0));
}
