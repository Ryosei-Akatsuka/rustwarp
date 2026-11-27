//! TurboWarp に同梱されている Scratch Addons の再実装と、その設定。
//! TODO(addons 担当): docs/addons.md の方針で実装する。

use rw_bridge::Runtime;
use rw_core::AppState;

#[derive(Default)]
pub struct Addons {}

impl Addons {
    /// 毎フレーム、各 UI を描く前に呼ぶ。
    pub fn before_frame(&mut self, ctx: &egui::Context, state: &mut AppState, rt: &mut dyn Runtime) {
        let _ = (ctx, state, rt);
    }
    pub fn on_event(&mut self, ev: &rw_core::Event) {
        let _ = ev;
    }
}
