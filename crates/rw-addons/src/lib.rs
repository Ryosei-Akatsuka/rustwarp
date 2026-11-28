//! TurboWarp addon settings and Rust editor hooks.

pub mod blocks;
pub mod catalog;
pub mod folders;
mod locales;
pub mod paint;
mod platform;
pub mod runtime;
mod settings;
mod settings_ui;
pub mod stage;
pub mod switches;
pub mod theme;
pub mod variable_manager;

use std::collections::BTreeSet;
use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
fn settings_route() -> egui::Id {
    egui::Id::unique("rw-addon-settings-route")
}

use rw_bridge::Runtime;
use rw_core::AppState;
use serde_json::Value;

pub use settings::{Capabilities, SettingChange, SettingsError, SettingsStore};

use platform::Platform;
use runtime::RuntimeState;

pub struct Addons {
    desired: SettingsStore,
    active: Arc<SettingsStore>,
    platform: Platform,
    reload_required: bool,
    dirty: BTreeSet<String>,
    runtime: RuntimeState,
    blocks: blocks::BlockAddons,
    paint: paint::PaintAddons,
    stage: stage::StageAddons,
    variables: variable_manager::VariableManager,
    page: settings_ui::SettingsPage,
}

impl Default for Addons {
    fn default() -> Self {
        let mut platform = Platform::new();
        let desired = platform.load();
        let active = Arc::new(desired.active_copy());
        Self {
            desired,
            active,
            platform,
            reload_required: false,
            page: settings_ui::SettingsPage::default(),
            dirty: BTreeSet::new(),
            blocks: blocks::BlockAddons::default(),
            paint: paint::PaintAddons::default(),
            stage: stage::StageAddons::default(),
            variables: variable_manager::VariableManager::default(),
            runtime: RuntimeState {
                volume: 1.0,
                ..RuntimeState::default()
            },
        }
    }
}

impl Addons {
    pub fn settings(&self) -> &SettingsStore {
        &self.desired
    }

    pub fn settings_mut(&mut self) -> &mut SettingsStore {
        &mut self.desired
    }

    pub fn active(&self) -> &SettingsStore {
        &self.active
    }

    /// The active settings for editor components in the current egui frame.
    pub fn settings_for(ctx: &egui::Context) -> Option<Arc<SettingsStore>> {
        ctx.data(|data| data.get_temp(egui::Id::unique("rw-active-addons")))
    }

    pub fn block_count_for(ctx: &egui::Context) -> Option<u32> {
        ctx.data(|data| data.get_temp(egui::Id::unique("rw-addon-block-count")))
            .flatten()
    }

    pub fn media_recorder_state_for(ctx: &egui::Context) -> runtime::MediaRecorderState {
        ctx.data(|data| data.get_temp(egui::Id::unique("rw-addon-media-recorder")))
            .unwrap_or_default()
    }

    pub fn open_media_recorder(ctx: &egui::Context) {
        ctx.data_mut(|data| {
            data.insert_temp(egui::Id::unique("rw-addon-media-recorder-open"), true);
        });
    }

    pub fn stop_media_recorder(ctx: &egui::Context) {
        ctx.data_mut(|data| {
            data.insert_temp(egui::Id::unique("rw-addon-media-recorder-stop"), true);
        });
    }

    pub fn runtime(&self) -> &RuntimeState {
        &self.runtime
    }

    pub fn reload_required(&self) -> bool {
        self.reload_required
            || self
                .desired
                .changes()
                .iter()
                .any(|change| change.reload_required)
    }

    /// Apply the capture profile without publishing to addon storage.
    pub fn test_state(&mut self, pause_enabled: bool) {
        let enabled = if pause_enabled { "pause" } else { "" };
        self.desired.force_enabled(enabled);
        Arc::make_mut(&mut self.active).force_enabled(enabled);
    }

    pub fn open_settings(ctx: &egui::Context, addon: Option<&str>) {
        #[cfg(target_arch = "wasm32")]
        {
            let url = match addon {
                Some(id) => format!("addons.html#{id}"),
                None => "addons.html".into(),
            };
            let opened = web_sys::window().is_some_and(|window| {
                window
                    .open_with_url_and_target_and_features(&url, "_blank", "noopener")
                    .is_ok()
            });
            if !opened {
                ctx.open_url(egui::OpenUrl::new_tab(url));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        ctx.data_mut(|data| {
            data.insert_temp(settings_route(), addon.unwrap_or_default().to_owned())
        });
    }

    pub fn is_settings_page(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            self.platform.is_settings_page()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            false
        }
    }

    pub fn settings_visible(&self, ctx: &egui::Context) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ctx;
            self.is_settings_page()
        }
        #[cfg(not(target_arch = "wasm32"))]
        ctx.data(|data| data.get_temp::<String>(settings_route()).is_some())
    }

    /// Draw the entire addon settings page in the caller's central UI.
    pub fn show_settings(&mut self, ui: &mut egui::Ui, theme: &rw_theme::Theme, locale: &str) {
        self.platform.bind_context(ui.ctx());
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(query) = ui.data(|data| data.get_temp::<String>(settings_route())) {
            self.platform.set_search(query);
        }
        let closable = !self.is_settings_page();
        let outcome = self.page.show(
            ui,
            settings_ui::PageState {
                store: &mut self.desired,
                dirty: &self.dirty,
                reload_required: self.reload_required,
                closable,
                platform: &self.platform,
            },
            theme,
            locale,
        );
        self.commit_settings();
        if outcome.reload {
            self.reload();
        }
        if outcome.close {
            #[cfg(not(target_arch = "wasm32"))]
            ui.data_mut(|data| data.remove::<String>(settings_route()));
            self.page = settings_ui::SettingsPage::default();
            ui.ctx().request_repaint();
        }
    }

    pub fn reload(&mut self) {
        if !self.platform.reload() {
            self.active = Arc::new(self.desired.active_copy());
        }
        self.reload_required = false;
        self.dirty.clear();
    }

    pub fn commit_settings(&mut self) {
        let (modified, changes) = self.desired.take_changes();
        if !modified && changes.is_empty() {
            return;
        }
        let mut broadcast = false;
        for change in changes {
            self.dirty.insert(change.addon_id.clone());
            if change.reload_required {
                self.reload_required = true;
            } else {
                Arc::make_mut(&mut self.active).apply_live(&self.desired, &change);
                broadcast = true;
            }
        }
        self.platform
            .publish(&self.desired, &self.active, broadcast);
    }

    /// Lightweight per-frame synchronization for standalone `addons.html` (no VM/runtime polling).
    pub fn before_frame_settings(&mut self, ctx: &egui::Context) {
        self.platform.bind_context(ctx);
        self.commit_settings();
        for snapshot in self.platform.receive() {
            if let Some(snapshot) = snapshot.as_object() {
                Arc::make_mut(&mut self.active).apply_remote(snapshot);
                if let Some(stored) = self.platform.stored() {
                    self.desired = stored;
                }
                self.dirty.clear();
            }
        }
    }

    pub fn before_frame(
        &mut self,
        ctx: &egui::Context,
        state: &mut AppState,
        _: &mut dyn Runtime,
    ) {
        self.before_frame_settings(ctx);
        if !self.active.enabled("hide-stage") {
            self.stage.hide = false;
        }
        if !self.active.enabled("debugger") {
            self.stage.debugger = false;
        }
        if !self.active.enabled("gamepad") {
            self.stage.gamepad = false;
            self.stage.capturing_gamepad_key = None;
        }
        if !self.active.enabled("mediarecorder") {
            self.stage.media_recorder_modal = None;
        }
        if ctx
            .data_mut(|data| {
                let open = data
                    .get_temp::<bool>(egui::Id::unique("rw-addon-media-recorder-open"))
                    .unwrap_or(false);
                if open {
                    data.remove::<bool>(egui::Id::unique("rw-addon-media-recorder-open"));
                }
                open
            })
        {
            self.open_media_recorder_modal();
        }
        if ctx
            .data_mut(|data| {
                let stop = data
                    .get_temp::<bool>(egui::Id::unique("rw-addon-media-recorder-stop"))
                    .unwrap_or(false);
                if stop {
                    data.remove::<bool>(egui::Id::unique("rw-addon-media-recorder-stop"));
                }
                stop
            })
        {
            self.invoke("stopMediaRecorder", &serde_json::json!({}));
        }
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::unique("rw-active-addons"),
                Arc::clone(&self.active),
            )
        });
        if self.is_settings_page() {
            return;
        }
        if let Some(runtime) = self.platform.runtime_state() {
            self.blocks.reset_for_project(runtime.generation);
            self.runtime = runtime;
        }
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::unique("rw-addon-media-recorder"),
                self.runtime.media_recorder.clone(),
            )
        });
        // Only schedule periodic polling when live runtime metrics actually change:
        // running VM (clones/debugger/stepping/mouse-pos), connected gamepad, or active stage mouse movement.
        // Event-driven controls (`pause`, `mute-project`, `vol-slider`, `fullscreen`) wake via host.notify().
        let active_running_poll = state.running
            && ["clones", "debugger", "editor-stepping", "gamepad"]
                .iter()
                .any(|id| self.active.enabled(id));
        let gamepad_poll = self.active.enabled("gamepad") && self.runtime.gamepad.connected;
        let mouse_pos_poll = self.active.enabled("mouse-pos")
            && state.stage_rect.is_some_and(|[x, y, w, h]| {
                let rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h));
                ctx.input(|i| {
                    i.pointer.delta() != egui::Vec2::ZERO
                        && i.pointer.hover_pos().is_some_and(|p| rect.contains(p))
                })
            });
        if active_running_poll || gamepad_poll || mouse_pos_poll {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        ctx.data_mut(|data| {
            data.insert_temp(egui::Id::unique("rw-addon-block-count"), self.block_count())
        });
        #[cfg(not(target_arch = "wasm32"))]
        let wants_input = ctx.text_edit_focused();
        #[cfg(not(target_arch = "wasm32"))]
        if !wants_input
            && self.active.enabled("pause")
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::ALT, egui::Key::X))
        {
            self.invoke("togglePause", &serde_json::json!({}));
        }
    }

    pub fn on_event(&mut self, event: &rw_core::Event) {
        if matches!(event, rw_core::Event::ProjectLoaded) {
            self.blocks = blocks::BlockAddons::default();
        }
    }

    pub(crate) fn invoke(&self, method: &str, args: &Value) -> Option<Value> {
        self.platform.invoke(method, args)
    }

    pub fn move_sprite_to_front(ctx: &egui::Context, target: &str) {
        if Self::settings_for(ctx).is_some_and(|settings| settings.enabled("move-to-top-layer")) {
            Platform::new().invoke(
                "moveSpriteToFront",
                &serde_json::json!({ "target": target }),
            );
        }
    }

    pub fn set_current_folder(kind: &str, folder: Option<&str>) {
        Platform::new().invoke(
            "setCurrentFolder",
            &serde_json::json!({ "kind": kind, "folder": folder }),
        );
    }

    pub fn set_browser_fullscreen(&self, enabled: bool) {
        self.invoke(
            "browserFullscreen",
            &serde_json::json!({ "enabled": enabled }),
        );
    }
}
