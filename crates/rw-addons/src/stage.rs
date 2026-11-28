//! Stage controls and layout hooks for runtime-facing addons.

use egui::{Align2, Color32, FontId, Image, Rect, Sense, Ui, pos2, vec2};
use rw_core::{AppState, StageSizeMode};
use rw_theme::Theme;
use serde_json::json;

use crate::{Addons, SettingsStore, blocks::Location};

macro_rules! icon {
    ($name:literal, $extension:literal) => {
        Image::from_bytes(
            concat!("bytes://addon-stage/", $name, ".", $extension),
            include_bytes!(concat!("../assets/stage/", $name, ".", $extension)).as_slice(),
        )
    };
    ($name:literal) => {
        icon!($name, "svg")
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectMode {
    Editor,
    Player,
    Embedded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddAsset {
    Library,
    Paint,
    Record,
    Surprise,
    Upload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileDrop {
    Project,
    Sprite,
    Image { high_resolution: bool, is_gif: bool },
    Sound,
    Text,
}

#[derive(Default)]
pub(crate) struct StageAddons {
    debugger: bool,
    gamepad: bool,
    hide: bool,
    breakpoint_count: usize,
    controller: String,
}

impl SettingsStore {
    pub fn stage_on_left(&self) -> bool {
        self.enabled("editor-stage-left")
    }

    pub fn reverse_stage_controls(&self) -> bool {
        self.enabled("editor-buttons-reverse-order")
    }

    pub fn allow_dragging_sprite(&self, draggable: bool, running: bool, shift: bool) -> bool {
        draggable
            || shift
            || !self.enabled("disable-stage-drag-select")
            || (!running && self.bool_setting("disable-stage-drag-select", "drag_while_stopped"))
    }

    pub fn default_add_asset(&self, kind: &str) -> AddAsset {
        if !self.enabled("paint-by-default") {
            return AddAsset::Library;
        }
        match self.string_setting("paint-by-default", kind) {
            "paint" => AddAsset::Paint,
            "record" => AddAsset::Record,
            "surprise" => AddAsset::Surprise,
            "upload" => AddAsset::Upload,
            _ => AddAsset::Library,
        }
    }

    pub fn file_drop(&self, name: &str, mime: &str) -> Option<FileDrop> {
        if !self.enabled("drag-drop") {
            return None;
        }
        let extension = name
            .rsplit_once('.')
            .map_or("", |(_, ext)| ext)
            .to_ascii_lowercase();
        let mime_lower = mime.to_ascii_lowercase();
        if matches!(extension.as_str(), "sb" | "sb2" | "sb3")
            || mime_lower == "application/x.scratch.sb3"
            || mime_lower == "application/x-scratch-project"
        {
            return Some(FileDrop::Project);
        }
        if matches!(extension.as_str(), "sprite" | "sprite2" | "sprite3")
            || mime_lower == "application/x.scratch.sprite3"
            || mime_lower == "application/x-scratch-sprite"
            || mime_lower == "application/x-scratch2-sprite"
            || mime_lower == "application/x-scratch3-sprite"
        {
            return Some(FileDrop::Sprite);
        }
        if mime_lower.starts_with("image/")
            || matches!(
                extension.as_str(),
                "svg" | "png" | "jpeg" | "jpg" | "bmp" | "gif" | "webp"
            )
        {
            return Some(FileDrop::Image {
                high_resolution: self.enabled("better-img-uploads")
                    && self.bool_setting("drag-drop", "use-hd-upload"),
                is_gif: extension == "gif" || mime_lower == "image/gif",
            });
        }
        if mime_lower.starts_with("audio/")
            || matches!(
                extension.as_str(),
                "wav" | "mp3" | "ogg" | "flac" | "m4a" | "aac"
            )
        {
            return Some(FileDrop::Sound);
        }
        if mime_lower.starts_with("text/") || matches!(extension.as_str(), "txt" | "csv" | "tsv") {
            return Some(FileDrop::Text);
        }
        None
    }

    pub fn hd_upload_fitting(&self) -> &str {
        self.string_setting("better-img-uploads", "fitting")
    }
}

impl Addons {
    pub fn stage_hidden(&self) -> bool {
        self.active.enabled("hide-stage") && self.stage.hide
    }

    pub fn set_stage_hidden(&mut self, hidden: bool) {
        self.stage.hide = self.active.enabled("hide-stage") && hidden;
    }

    pub fn show_stage_hide_button(&mut self, ui: &mut Ui, theme: &Theme) {
        if self.active.enabled("hide-stage") {
            let label = if self.stage_hidden() {
                "Show Stage"
            } else {
                "Hide Stage"
            };
            if stage_icon(ui, theme, 34.0, 24.0, icon!("hide-stage"), label).clicked() {
                self.set_stage_hidden(!self.stage_hidden());
            }
        }
    }

    pub fn stage_tools_width(&self) -> f32 {
        (u8::from(self.active.enabled("debugger")) + u8::from(self.show_gamepad_button())) as f32
            * 32.0
    }

    fn show_gamepad_button(&self) -> bool {
        self.active.enabled("gamepad")
            && (self.runtime.gamepad.connected || !self.active.bool_setting("gamepad", "hide"))
    }

    pub fn block_count(&self) -> Option<u32> {
        self.active
            .enabled("block-count")
            .then_some(self.runtime.block_count)
    }

    pub fn show_feedback(&self) -> bool {
        !self.active.enabled("tw-remove-feedback")
    }

    pub fn show_backpack(&self) -> bool {
        !self.active.enabled("tw-remove-backpack")
    }

    pub fn asset_move_options(&self, index: usize, total: usize) -> [bool; 2] {
        let enabled = self.active.enabled("move-to-top-bottom") && index < total;
        [enabled && index > 0, enabled && index + 1 < total]
    }

    /// Call before handling a green flag click. Returns true when consumed.
    pub fn green_flag_click(&self, modifiers: egui::Modifiers) -> bool {
        if self.active.enabled("mute-project") && (modifiers.ctrl || modifiers.mac_cmd) {
            self.invoke("toggleMute", &json!({}));
            true
        } else {
            false
        }
    }

    /// Insert between green flag and stop in the stage controls.
    pub fn show_pause_button(&self, ui: &mut Ui, theme: &Theme) {
        if !self.active.enabled("pause") {
            return;
        }
        let label = if self.runtime.paused {
            "Resume"
        } else {
            "Pause"
        };
        let image = if self.runtime.paused {
            icon!("play")
        } else {
            icon!("pause")
        };
        if stage_icon(ui, theme, 32.0, 20.0, image, label).clicked() {
            self.invoke("togglePause", &json!({}));
        }
    }

    /// Insert after the stop control, before the stage size controls.
    pub fn show_stage_indicators(
        &self,
        ui: &mut Ui,
        _theme: &Theme,
        state: &AppState,
        mode: ProjectMode,
    ) {
        let small = state.stage_size == StageSizeMode::Small && !state.fullscreen;
        let vol_expanded = if self.active.enabled("vol-slider") {
            self.volume_slider(ui, small)
        } else {
            if self.active.enabled("mute-project") && self.runtime.volume == 0.0 {
                let (rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                icon!("mute").paint_at(ui, rect);
            }
            false
        };
        ui.ctx()
            .data_mut(|d| d.insert_temp(vol_slider_hover_id(), vol_expanded));
        if small {
            return;
        }
        if mode == ProjectMode::Editor && self.active.enabled("mouse-pos") {
            let (rect, _) = ui.allocate_exact_size(vec2(53.0, 24.0), Sense::hover());
            if !vol_expanded {
                let [x, y] = self.runtime.mouse.map(|value| (value + 0.5).floor() as i64);
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    format!("{x}, {y}"),
                    FontId::proportional(9.6),
                    Color32::from_rgb(0x5c, 0xb1, 0xd6),
                );
            }
        }
        let clones = self.runtime.clones;
        if clones > 0
            && self.active.enabled("clones")
            && (mode == ProjectMode::Editor || self.active.bool_setting("clones", "projectpage"))
        {
            let full = self.runtime.max_clones.is_some_and(|max| clones >= max);
            let icon = if full { icon!("300cats") } else { icon!("cat") };
            let color = if full {
                Color32::from_rgb(0xff, 0x66, 0x80)
            } else {
                Color32::from_rgb(0xa0, 0x65, 0xff)
            };
            let label = if self.active.bool_setting("clones", "showicononly") {
                clones.to_string()
            } else {
                format!("clones: {clones}")
            };
            let font = FontId::proportional(10.0);
            let galley = ui.painter().layout_no_wrap(label, font, color);
            let (rect, _) =
                ui.allocate_exact_size(vec2(36.0 + galley.size().x, 24.0), Sense::hover());
            if !vol_expanded {
                icon.paint_at(
                    ui,
                    Rect::from_min_size(rect.left_center() + vec2(8.0, -8.0), vec2(16.0, 16.0)),
                );
                ui.painter().galley(
                    rect.left_center() + vec2(28.0, -galley.size().y / 2.0),
                    galley,
                    color,
                );
            }
        }
    }

    /// True while the hover-mode volume slider is expanded over sibling indicators.
    pub fn vol_slider_hover_expanded(&self, ctx: &egui::Context) -> bool {
        self.active.enabled("vol-slider")
            && !self.active.bool_setting("vol-slider", "always")
            && ctx
                .data(|d| d.get_temp::<bool>(vol_slider_hover_id()))
                .unwrap_or(false)
    }

    fn volume_slider(&self, ui: &mut Ui, small: bool) -> bool {
        let volume = self.runtime.volume;
        if small && volume > 0.0 {
            return false;
        }
        let image = if volume == 0.0 {
            icon!("volume-mute")
        } else if volume < 0.5 {
            icon!("quiet")
        } else {
            icon!("loud")
        };
        let id = ui.scope_id().with("sa-vol-slider");
        let rtl = ui.layout().main_dir() == egui::Direction::RightToLeft;
        let height = ui.available_height().clamp(24.0, 32.0);
        let hover_only = !self.active.bool_setting("vol-slider", "always");

        if small {
            let (slot, _) = ui.allocate_exact_size(vec2(28.0, height), Sense::hover());
            let icon_rect = Rect::from_center_size(slot.center(), vec2(20.0, 20.0));
            image.paint_at(ui, icon_rect);
            let resp = ui
                .interact(icon_rect, id.with("icon"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                self.invoke("toggleMute", &json!({}));
            }
            return false;
        }

        if !hover_only {
            // `.sa-vol-slider`: 4px pad + 20px icon + 3px gap + 50px track + 4px pad = 81px
            let (slot, _) = ui.allocate_exact_size(vec2(81.0, height), Sense::hover());
            let (icon_rect, track_rect) = if rtl {
                let icon_rect = Rect::from_min_size(
                    pos2(slot.right() - 4.0 - 20.0, slot.center().y - 10.0),
                    vec2(20.0, 20.0),
                );
                let track_rect = Rect::from_min_max(
                    pos2(icon_rect.left() - 3.0 - 50.0, slot.top()),
                    pos2(icon_rect.left() - 3.0, slot.bottom()),
                );
                (icon_rect, track_rect)
            } else {
                let icon_rect = Rect::from_min_size(
                    pos2(slot.left() + 4.0, slot.center().y - 10.0),
                    vec2(20.0, 20.0),
                );
                let track_rect = Rect::from_min_max(
                    pos2(icon_rect.right() + 3.0, slot.top()),
                    pos2(icon_rect.right() + 3.0 + 50.0, slot.bottom()),
                );
                (icon_rect, track_rect)
            };
            image.paint_at(ui, icon_rect);
            let resp = ui
                .interact(icon_rect, id.with("icon"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                self.invoke("toggleMute", &json!({}));
            }
            self.volume_track(ui, track_rect, id, volume);
            return false;
        }

        // Hover mode: allocate 28px collapsed width (4px pad + 20px icon + 4px pad).
        // Expand track onto foreground layer with a seamless combined hit zone (zero deadzone).
        let (slot, _) = ui.allocate_exact_size(vec2(28.0, height), Sense::hover());
        let icon_rect = Rect::from_center_size(slot.center(), vec2(20.0, 20.0));
        image.paint_at(ui, icon_rect);
        let icon_resp = ui
            .interact(icon_rect, id.with("icon"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if icon_resp.clicked() {
            self.invoke("toggleMute", &json!({}));
        }

        let track_rect = if rtl {
            Rect::from_min_max(
                pos2(icon_rect.left() - 3.0 - 50.0, slot.top()),
                pos2(icon_rect.left() - 3.0, slot.bottom()),
            )
        } else {
            Rect::from_min_max(
                pos2(icon_rect.right() + 3.0, slot.top()),
                pos2(icon_rect.right() + 3.0 + 50.0, slot.bottom()),
            )
        };
        let hover_zone = slot.union(track_rect);
        let state_id = id.with("hover-state");
        let (was_open, was_dragging) = ui
            .ctx()
            .data(|d| d.get_temp::<(bool, bool)>(state_id))
            .unwrap_or((false, false));
        let pointer = ui.ctx().pointer_latest_pos();
        let over_icon = pointer.is_some_and(|p| slot.contains(p));
        let over_zone = pointer.is_some_and(|p| hover_zone.contains(p));
        let open = if was_open || was_dragging {
            over_zone || was_dragging
        } else {
            over_icon
        };

        let mut now_dragging = false;
        if open {
            now_dragging = ui
                .scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(track_rect)
                        .layer_id(egui::LayerId::new(
                            egui::Order::Foreground,
                            id.with("slider-layer"),
                        )),
                    |ui| self.volume_track(ui, track_rect, id, volume),
                )
                .inner;
        }

        let next_open = open && (over_zone || now_dragging);
        ui.ctx()
            .data_mut(|d| d.insert_temp(state_id, (next_open, now_dragging)));
        if next_open != was_open {
            ui.ctx().request_repaint();
        }
        open
    }

    fn volume_track(&self, ui: &mut Ui, rect: Rect, id: egui::Id, volume: f32) -> bool {
        let track = ui
            .interact(rect, id.with("volume-track"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let usable_min = rect.left() + 6.0;
        let usable_max = rect.right() - 6.0;
        let value_at = |x: f32| {
            let fraction = ((x - usable_min) / (usable_max - usable_min).max(1.0)).clamp(0.0, 1.0);
            (fraction * 50.0).round() / 50.0
        };

        let mut shown = volume.clamp(0.0, 1.0);
        if track.drag_stopped() {
            let value = track
                .interact_pointer_pos()
                .map(|p| value_at(p.x))
                .unwrap_or(shown);
            shown = value;
            self.invoke("setVolume", &json!({ "value": value, "commit": true }));
        } else if track.clicked() {
            if let Some(pointer) = track.interact_pointer_pos() {
                let value = value_at(pointer.x);
                shown = value;
                self.invoke("setVolume", &json!({ "value": value, "commit": true }));
            }
        } else if track.dragged()
            && let Some(pointer) = track.interact_pointer_pos()
        {
            let value = value_at(pointer.x);
            shown = value;
            self.invoke("setVolume", &json!({ "value": value, "commit": false }));
        }

        let bar = Rect::from_center_size(rect.center(), vec2(50.0, 6.0));
        ui.painter()
            .rect_filled(bar, 3, Color32::from_rgb(0xde, 0x91, 0xde));
        let thumb = pos2(egui::lerp(usable_min..=usable_max, shown), rect.center().y);
        ui.painter()
            .circle_filled(thumb, 6.0, Color32::from_rgb(0xc2, 0x34, 0xc2));
        track.dragged()
    }

    /// Add after the stage size and fullscreen controls.
    pub fn show_stage_tools(&mut self, ui: &mut Ui, theme: &Theme) {
        if self.active.enabled("debugger")
            && stage_icon(ui, theme, 32.0, 20.0, icon!("debug"), "Debugger").clicked()
        {
            self.stage.debugger = !self.stage.debugger;
        }
        if self.show_gamepad_button()
            && stage_icon(ui, theme, 32.0, 20.0, icon!("gamepad"), "Gamepad settings").clicked()
        {
            self.stage.gamepad = !self.stage.gamepad;
        }
    }

    pub fn show_stage_dialogs(&mut self, ctx: &egui::Context) -> Option<Location> {
        let mut location = None;
        let breakpoints = self
            .runtime
            .debugger
            .iter()
            .filter(|entry| entry.kind == "breakpoint")
            .count();
        if breakpoints > self.stage.breakpoint_count {
            self.stage.debugger = true;
        }
        self.stage.breakpoint_count = breakpoints;
        if self.active.enabled("debugger") && self.stage.debugger {
            let mut open = true;
            egui::Window::new("Debugger")
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .button(if self.runtime.paused {
                                "Resume"
                            } else {
                                "Pause"
                            })
                            .clicked()
                        {
                            self.invoke("togglePause", &json!({}));
                        }
                        if ui
                            .add_enabled(
                                self.runtime.paused,
                                egui::Button::image(
                                    icon!("step").fit_to_exact_size(vec2(16.0, 16.0)),
                                ),
                            )
                            .on_hover_text("Step")
                            .clicked()
                        {
                            self.invoke("singleStep", &json!({}));
                        }
                        if ui.button("Clear").clicked() {
                            self.invoke("clearDebugger", &json!({}));
                        }
                    });
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for entry in &self.runtime.debugger {
                                let label = if entry.message.is_empty() {
                                    &entry.kind
                                } else {
                                    &entry.message
                                };
                                if ui.selectable_label(false, label).clicked() {
                                    location = Some(Location::Block {
                                        target: entry.target.clone(),
                                        block: entry.block.clone(),
                                    });
                                }
                            }
                        });
                });
            self.stage.debugger = open;
        }
        if self.active.enabled("gamepad") && self.stage.gamepad {
            let mut open = true;
            self.show_gamepad_settings(ctx, &mut open);
            self.stage.gamepad = open;
        }
        location
    }

    fn show_gamepad_settings(&mut self, ctx: &egui::Context, open: &mut bool) {
        let state = &self.runtime.gamepad;
        if !state
            .controllers
            .iter()
            .any(|controller| controller.id == self.stage.controller)
        {
            self.stage.controller = state
                .controllers
                .first()
                .map_or_else(String::new, |controller| controller.id.clone());
        }
        let mut controller = self.stage.controller.clone();
        egui::Window::new("Gamepad settings")
            .open(open)
            .show(ctx, |ui| {
                if state.controllers.is_empty() {
                    ui.label("Connect a gamepad and press a button.");
                    return;
                }
                egui::ComboBox::from_id_salt("controller")
                    .selected_text(&controller)
                    .show_ui(ui, |ui| {
                        for option in &state.controllers {
                            ui.selectable_value(&mut controller, option.id.clone(), &option.id);
                        }
                    });
                let Some(config) = state
                    .controllers
                    .iter()
                    .find(|option| option.id == controller)
                else {
                    return;
                };
                ui.horizontal(|ui| {
                    if ui.button("Reset to default").clicked() {
                        self.invoke("resetGamepad", &json!({ "id": config.id }));
                    }
                    if ui.button("Clear all").clicked() {
                        self.invoke("clearGamepad", &json!({ "id": config.id }));
                    }
                });
                let mut stored = state.stored;
                if ui
                    .checkbox(&mut stored, "Store settings in project")
                    .changed()
                {
                    self.invoke(
                        "storeGamepad",
                        &json!({ "id": config.id, "enabled": stored }),
                    );
                }
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        for (axis, mappings) in [(false, &config.buttons), (true, &config.axes)] {
                            for (index, mapping) in mappings.iter().enumerate() {
                                let updated = ui
                                    .push_id((axis, index), |ui| {
                                        edit_mapping(ui, axis, index, mapping)
                                    })
                                    .inner;
                                if let Some(mapping) = updated {
                                    self.invoke("setGamepadMapping", &json!({
                                "id": config.id, "axis": axis, "index": index, "mapping": mapping,
                            }));
                                }
                            }
                        }
                    });
            });
        self.stage.controller = controller;
    }

    pub fn paint_gamepad_cursor(&self, ui: &Ui, stage: Rect, width: f32, height: f32) {
        if !self.active.enabled("gamepad") || width <= 0.0 || height <= 0.0 {
            return;
        }
        let Some(cursor) = &self.runtime.gamepad.cursor else {
            return;
        };
        let scale = vec2(stage.width() / width, stage.height() / height);
        let local = vec2(cursor.x * scale.x, -cursor.y * scale.y);
        let rect = Rect::from_center_size(stage.center() + local, 6.0 * scale);
        let image = if cursor.down {
            icon!("active", "png")
        } else {
            icon!("cursor", "png")
        };
        image.paint_at(ui, rect);
    }

    pub fn move_asset(&self, target: &str, index: usize, sound: bool, end: bool) -> bool {
        if !self.active.enabled("move-to-top-bottom") {
            return false;
        }
        self.invoke(
            "moveAsset",
            &json!({ "target": target, "index": index, "sound": sound, "end": end }),
        )
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
    }
}

fn edit_mapping(
    ui: &mut Ui,
    axis: bool,
    index: usize,
    mapping: &crate::runtime::Mapping,
) -> Option<crate::runtime::Mapping> {
    let mut value = mapping.clone();
    ui.horizontal(|ui| {
        ui.label(format!(
            "{} {}",
            if axis { "Axis" } else { "Button" },
            index + 1
        ));
        egui::ComboBox::from_id_salt("kind")
            .width(100.0)
            .selected_text(match value.kind.as_str() {
                "mousedown" => "Mouse button",
                "virtual_cursor" => "Virtual cursor",
                _ => "Keyboard",
            })
            .show_ui(ui, |ui| {
                for (kind, label) in [
                    ("key", "Keyboard"),
                    ("mousedown", "Mouse button"),
                    ("virtual_cursor", "Virtual cursor"),
                ] {
                    if kind != "virtual_cursor" || axis {
                        ui.selectable_value(&mut value.kind, kind.to_owned(), label);
                    }
                }
            });
        match value.kind.as_str() {
            "mousedown" => {
                ui.add(
                    egui::DragValue::new(&mut value.button)
                        .range(0..=2)
                        .prefix("Mouse "),
                );
            }
            "virtual_cursor" => {
                direction_picker(ui, &mut value.high, "Positive");
                direction_picker(ui, &mut value.low, "Negative");
                ui.add(
                    egui::DragValue::new(&mut value.sensitivity)
                        .range(0.1..=10.0)
                        .speed(0.05),
                );
            }
            _ => {
                mapping_key(ui, &mut value.high, "Key");
                if axis {
                    mapping_key(ui, &mut value.low, "Negative key");
                }
            }
        }
        if axis {
            ui.add(
                egui::DragValue::new(&mut value.dead_zone)
                    .range(0.0..=1.0)
                    .speed(0.01),
            )
            .on_hover_text("Dead zone");
        }
    });
    (value != *mapping).then_some(value)
}

fn direction_picker(ui: &mut Ui, direction: &mut Option<String>, label: &str) {
    egui::ComboBox::from_id_salt(label)
        .width(44.0)
        .selected_text(direction.as_deref().unwrap_or(label))
        .show_ui(ui, |ui| {
            ui.selectable_value(direction, None, "None");
            for choice in ["+x", "-x", "+y", "-y"] {
                ui.selectable_value(direction, Some(choice.to_owned()), choice);
            }
        });
}

fn mapping_key(ui: &mut Ui, key: &mut Option<String>, label: &str) {
    let mut text = key.clone().unwrap_or_default();
    let response = ui.add(
        egui::TextEdit::singleline(&mut text)
            .id_salt(label)
            .hint_text(label)
            .desired_width(64.0),
    );
    if response.changed() {
        *key = (!text.is_empty()).then_some(text);
    }
}

fn vol_slider_hover_id() -> egui::Id {
    egui::Id::unique("sa_vol_slider_hover_expanded")
}

fn stage_icon(
    ui: &mut Ui,
    theme: &Theme,
    size: f32,
    image_size: f32,
    image: Image<'_>,
    label: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 4, theme.looks_light_transparent);
    }
    image.paint_at(
        ui,
        Rect::from_center_size(rect.center(), vec2(image_size, image_size)),
    );
    response.on_hover_text(label)
}
