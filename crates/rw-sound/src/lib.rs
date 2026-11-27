//! TODO: docs/ownership.md の担当範囲を実装する。

use rw_bridge::Runtime;
use rw_core::AppState;
use rw_theme::Theme;

#[derive(Default)]
pub struct Editor {}

impl Editor {
    pub fn show(&mut self, ui: &mut egui::Ui, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
        let _ = (state, rt);
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme.ui_white);
    }

    /// ランタイムからの通知を受け取る。
    pub fn on_event(&mut self, ev: &rw_core::Event) {
        let _ = ev;
    }
}
