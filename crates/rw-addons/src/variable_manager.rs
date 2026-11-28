//! Port of TurboWarp's `variable-manager` addon (`addons/variable-manager/userscript.js`).
//!
//! Copyright (C) 2021-2023 Scratch Addons contributors
//! SPDX-License-Identifier: GPL-3.0-only

use egui::{Align2, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use rw_core::AppState;
use rw_theme::{
    TextInput, Theme,
    text::{self, Overflow, TextStyle},
};
use serde::Deserialize;
use serde_json::json;

use crate::Addons;

#[derive(Default)]
pub(crate) struct VariableManager {
    search: String,
    rows: Vec<VarEntry>,
    editing: Option<EditingCell>,
    refresh_at: f64,
    dirty_version: u64,
    last_target: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VarEntry {
    id: String,
    name: String,
    #[serde(rename = "type")]
    kind: String,
    is_cloud: bool,
    is_local: bool,
    target_id: String,
    value: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct VariablesPayload {
    #[serde(default)]
    local: Vec<VarEntry>,
    #[serde(default)]
    global: Vec<VarEntry>,
}

fn parse_variables_payload(value: serde_json::Value) -> Option<Vec<VarEntry>> {
    if value.is_object() {
        let mut payload: VariablesPayload = serde_json::from_value(value).ok()?;
        let mut rows = Vec::with_capacity(payload.local.len() + payload.global.len());
        rows.append(&mut payload.local);
        rows.append(&mut payload.global);
        return Some(rows);
    }
    serde_json::from_value::<Vec<VarEntry>>(value).ok()
}

enum EditingCell {
    Name {
        key: String,
        target_id: String,
        id: String,
        draft: String,
        focus: bool,
    },
    Value {
        key: String,
        target_id: String,
        id: String,
        is_list: bool,
        draft: String,
        focus: bool,
    },
}

pub fn tab_icon() -> egui::Image<'static> {
    egui::Image::from_bytes(
        "bytes://addon-icons/variable-manager.svg",
        include_bytes!("../assets/icons/variable-manager.svg").as_slice(),
    )
}

impl Addons {
    pub fn variable_manager_enabled(&self) -> bool {
        self.active.enabled("variable-manager")
    }

    pub fn show_variable_manager(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        theme: &Theme,
    ) {
        let now = ui.input(|i| i.time);
        let editing_target = state.editing_target.clone();
        let target_changed = self.variables.last_target != editing_target;
        if target_changed {
            self.variables.last_target = editing_target;
            self.variables.editing = None;
            self.variables.refresh_at = 0.0;
        }
        let needs_poll = self.variables.rows.is_empty()
            || target_changed
            || now >= self.variables.refresh_at;
        if needs_poll {
            if let Some(value) = self.invoke("getVariables", &json!({}))
                && let Some(parsed) = parse_variables_payload(value)
            {
                self.variables.rows = parsed;
            }
            self.variables.refresh_at = now + if state.running { 0.2 } else { 0.5 };
        }
        if state.running {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }

        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0.0, theme.ui_white);

        // scratch-gui addons/variable-manager/style.css:20 (`.sa-var-manager { padding: 18px }`)
        let inner = area.shrink(18.0);
        if inner.width() < 40.0 || inner.height() < 40.0 {
            return;
        }
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.set_clip_rect(inner.intersect(child.clip_rect()));
        // scratch-gui addons/variable-manager/style.css:30 (heading margin 8px)
        child.spacing_mut().item_spacing = vec2(0.0, 8.0);

        // Search input (scratch-gui addons/variable-manager/style.css:107-115, `input.css` height 2rem = 32px)
        let search_id = Id::unique("sa-var-manager-search");
        let search_placeholder = rw_i18n::addon_msg_or("variable-manager/search", "Search");
        let search_h = 32.0; // scratch-gui components/forms/input.css:7 (height: 2rem)
        let (search_rect, _) =
            child.allocate_exact_size(vec2(inner.width(), search_h), Sense::hover());
        let search_resp = child.put(
            search_rect,
            TextInput::singleline(&mut self.variables.search, theme)
                .id(search_id)
                .width(search_rect.width()),
        );
        if self.variables.search.is_empty() {
            // scratch-gui addons/variable-manager/style.css:36 (font-size: 0.75rem = 12px), style.css:74 (padding: 8px)
            let clip = child.painter_at(search_rect.shrink2(vec2(8.0, 0.0)));
            text::paint_aligned(
                &clip,
                pos2(search_rect.left() + 8.0, search_rect.center().y),
                Align2::LEFT_CENTER,
                search_placeholder,
                TextStyle::gui(12.0),
                theme.text_primary.gamma_multiply(0.5),
            );
        }
        let _ = search_resp;

        let query = self.variables.search.trim().to_lowercase();
        let rows_snapshot = self.variables.rows.clone();
        let local_rows: Vec<&VarEntry> = rows_snapshot
            .iter()
            .filter(|r| r.is_local && (query.is_empty() || r.name.to_lowercase().contains(&query)))
            .collect();
        let stage_rows: Vec<&VarEntry> = rows_snapshot
            .iter()
            .filter(|r| !r.is_local && (query.is_empty() || r.name.to_lowercase().contains(&query)))
            .collect();

        let mut pending_rename: Option<(String, String, String)> = None;
        let mut pending_value: Option<(String, String, serde_json::Value)> = None;

        egui::ScrollArea::vertical()
            .id_salt("sa-var-manager-scroll")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.set_min_width(inner.width());
                // scratch-gui addons/variable-manager/style.css:113 (table border-spacing / row gap)
                ui.spacing_mut().item_spacing = vec2(0.0, 4.0);

                let sections = [
                    (
                        rw_i18n::addon_msg_or("variable-manager/for-this-sprite", "Variables for this sprite"),
                        &local_rows,
                    ),
                    (
                        rw_i18n::addon_msg_or("variable-manager/for-all-sprites", "Variables for all sprites"),
                        &stage_rows,
                    ),
                ];

                for (heading, entries) in sections {
                    // scratch-gui addons/variable-manager/style.css:30-31 (`.sa-var-manager-heading`, padding 8px 0)
                    let (hdr_rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                    text::paint_aligned(
                        ui.painter(),
                        pos2(hdr_rect.left(), hdr_rect.center().y),
                        Align2::LEFT_CENTER,
                        heading,
                        TextStyle::gui(12.0).bold(), // scratch-gui addons/variable-manager/style.css:36 (0.75rem)
                        theme.text_primary,
                    );
                    if entries.is_empty() {
                        let (empty_rect, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
                        let none_label =
                            rw_i18n::addon_msg_or("variable-manager/no-variables", "No variables");
                        text::paint_aligned(
                            ui.painter(),
                            pos2(empty_rect.left() + 8.0, empty_rect.center().y), // style.css:74 (padding: 8px)
                            Align2::LEFT_CENTER,
                            none_label,
                            TextStyle::gui(12.0), // style.css:36 (0.75rem)
                            theme.text_primary.gamma_multiply(0.55),
                        );
                        ui.add_space(8.0); // style.css:30 (margin: 8px 0)
                        continue;
                    }

                    for entry in entries.iter() {
                        let is_list = entry.kind == "list";
                        let key = format!("{}:{}", entry.target_id, entry.id);
                        // scratch-gui addons/variable-manager/style.css:74 (padding 8px + 12px line ≈ 28px; 2-line list row 56px)
                        let row_h = if is_list { 56.0 } else { 28.0 };
                        let (row_rect, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), row_h),
                            Sense::hover(),
                        );
                        ui.painter().rect(
                            row_rect,
                            CornerRadius::same(5), // scratch-gui addons/variable-manager/style.css:114 (border-radius: 5px)
                            theme.ui_secondary,
                            Stroke::new(1.0, theme.ui_black_transparent), // style.css:44 (1px solid)
                            StrokeKind::Inside,
                        );
                        // scratch-gui addons/variable-manager/style.css:67-69 (name width: 25%, value width: 75%)
                        let split_x = row_rect.left() + (row_rect.width() * 0.25).clamp(80.0, 260.0);
                        let name_rect = Rect::from_min_max(
                            row_rect.min,
                            pos2(split_x, row_rect.max.y),
                        );
                        let val_rect = Rect::from_min_max(
                            pos2(split_x, row_rect.min.y),
                            row_rect.max,
                        );
                        ui.painter().line_segment(
                            [pos2(split_x, row_rect.top()), pos2(split_x, row_rect.bottom())],
                            Stroke::new(1.0, theme.ui_black_transparent),
                        );

                        // Name cell
                        let editing_name = matches!(
                            &self.variables.editing,
                            Some(EditingCell::Name { key: k, .. }) if k == &key
                        );
                        if editing_name {
                            if let Some(EditingCell::Name {
                                target_id,
                                id,
                                draft,
                                focus,
                                ..
                            }) = &mut self.variables.editing
                            {
                                let cell_id = Id::unique(("sa-vm-name", &key));
                                let resp = ui.put(
                                    name_rect.shrink(2.0),
                                    egui::TextEdit::singleline(draft)
                                        .id(cell_id)
                                        .frame(egui::Frame::NONE)
                                        .font(egui::FontId::proportional(12.0))
                                        .text_color(theme.text_primary),
                                );
                                if *focus {
                                    resp.request_focus();
                                    *focus = false;
                                }
                                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                                if escape {
                                    self.variables.editing = None;
                                } else if enter || resp.lost_focus() {
                                    let trimmed = draft.trim().to_owned();
                                    if !trimmed.is_empty() && trimmed != entry.name {
                                        pending_rename =
                                            Some((target_id.clone(), id.clone(), trimmed));
                                    }
                                    self.variables.editing = None;
                                }
                            }
                        } else {
                            let display_name = if entry.is_cloud {
                                format!("☁ {}", entry.name)
                            } else if is_list {
                                format!("[{}] {}", entry.value.as_array().map_or(0, Vec::len), entry.name)
                            } else {
                                entry.name.clone()
                            };
                            let resp = ui
                                .interact(name_rect, Id::unique(("sa-vm-name-click", &key)), Sense::click())
                                .on_hover_cursor(egui::CursorIcon::Text);
                            let clip = ui.painter_at(name_rect.shrink2(vec2(8.0, 2.0)));
                            let layout = text::layout(
                                ui.ctx(),
                                &display_name,
                                TextStyle::gui(12.0).bold(),
                                Overflow::Ellipsis((name_rect.width() - 16.0).max(8.0)),
                            );
                            layout.paint(
                                &clip,
                                pos2(
                                    name_rect.left() + 8.0,
                                    name_rect.center().y - layout.size.y * 0.5,
                                ),
                                theme.text_primary,
                            );
                            if resp.clicked() {
                                self.variables.editing = Some(EditingCell::Name {
                                    key: key.clone(),
                                    target_id: entry.target_id.clone(),
                                    id: entry.id.clone(),
                                    draft: entry.name.clone(),
                                    focus: true,
                                });
                            }
                        }

                        // Value cell
                        let editing_val = matches!(
                            &self.variables.editing,
                            Some(EditingCell::Value { key: k, .. }) if k == &key
                        );
                        let formatted_val = format_var_value(&entry.value, is_list);
                        if editing_val {
                            if let Some(EditingCell::Value {
                                target_id,
                                id,
                                is_list,
                                draft,
                                focus,
                                ..
                            }) = &mut self.variables.editing
                            {
                                let cell_id = Id::unique(("sa-vm-val", &key));
                                let resp = if *is_list {
                                    ui.put(
                                        val_rect.shrink(2.0),
                                        egui::TextEdit::multiline(draft)
                                            .id(cell_id)
                                            .frame(egui::Frame::NONE)
                                            .font(egui::FontId::proportional(12.0))
                                            .text_color(theme.text_primary),
                                    )
                                } else {
                                    ui.put(
                                        val_rect.shrink(2.0),
                                        egui::TextEdit::singleline(draft)
                                            .id(cell_id)
                                            .frame(egui::Frame::NONE)
                                            .font(egui::FontId::proportional(12.0))
                                            .text_color(theme.text_primary),
                                    )
                                };
                                if *focus {
                                    resp.request_focus();
                                    *focus = false;
                                }
                                let enter = !*is_list && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                                if escape {
                                    self.variables.editing = None;
                                } else if enter || resp.lost_focus() {
                                    let next_val = if *is_list {
                                        if draft.is_empty() {
                                            json!([])
                                        } else {
                                            let items: Vec<&str> = draft.split('\n').collect();
                                            json!(items)
                                        }
                                    } else {
                                        json!(draft.as_str())
                                    };
                                    pending_value =
                                        Some((target_id.clone(), id.clone(), next_val));
                                    self.variables.editing = None;
                                }
                            }
                        } else {
                            let resp = ui
                                .interact(val_rect, Id::unique(("sa-vm-val-click", &key)), Sense::click())
                                .on_hover_cursor(egui::CursorIcon::Text);
                            let clip = ui.painter_at(val_rect.shrink2(vec2(8.0, 2.0)));
                            let preview = if is_list {
                                formatted_val.replace('\n', ", ")
                            } else {
                                formatted_val.clone()
                            };
                            let layout = text::layout(
                                ui.ctx(),
                                &preview,
                                TextStyle::gui(12.0),
                                Overflow::Ellipsis((val_rect.width() - 16.0).max(8.0)),
                            );
                            layout.paint(
                                &clip,
                                pos2(
                                    val_rect.left() + 8.0,
                                    val_rect.center().y - layout.size.y * 0.5,
                                ),
                                theme.text_primary,
                            );
                            if resp.clicked() {
                                self.variables.editing = Some(EditingCell::Value {
                                    key: key.clone(),
                                    target_id: entry.target_id.clone(),
                                    id: entry.id.clone(),
                                    is_list,
                                    draft: formatted_val,
                                    focus: true,
                                });
                            }
                        }
                    }
                    ui.add_space(8.0);
                }
            });

        if let Some((target_id, id, name)) = pending_rename {
            self.invoke(
                "renameVariable",
                &json!({ "targetId": target_id, "id": id, "name": name }),
            );
            self.variables.dirty_version = self.variables.dirty_version.wrapping_add(1);
            self.variables.refresh_at = 0.0;
        }
        if let Some((target_id, id, value)) = pending_value {
            self.invoke(
                "setVariableValue",
                &json!({ "targetId": target_id, "id": id, "value": value }),
            );
            self.variables.dirty_version = self.variables.dirty_version.wrapping_add(1);
            self.variables.refresh_at = 0.0;
        }
    }
}

fn format_var_value(value: &serde_json::Value, is_list: bool) -> String {
    if is_list {
        value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|v| match v {
                        serde_json::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default()
    } else {
        match value {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Null => String::new(),
            other => other.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_variables_payload_accepts_object_and_flat_array() {
        let obj = json!({
            "local": [{
                "id": "v1",
                "name": "local_var",
                "type": "",
                "isCloud": false,
                "isLocal": true,
                "targetId": "sprite1",
                "value": 42
            }],
            "global": [{
                "id": "v2",
                "name": "my variable",
                "type": "",
                "isCloud": false,
                "isLocal": false,
                "targetId": "stage",
                "value": 0
            }]
        });
        let rows = parse_variables_payload(obj).expect("object payload must parse");
        assert_eq!(rows.len(), 2);
        assert!(rows[0].is_local);
        assert_eq!(rows[0].name, "local_var");
        assert!(!rows[1].is_local);
        assert_eq!(rows[1].name, "my variable");

        let flat = json!([{
            "id": "v3",
            "name": "legacy",
            "type": "list",
            "isCloud": false,
            "isLocal": false,
            "targetId": "stage",
            "value": ["a", "b"]
        }]);
        let rows = parse_variables_payload(flat).expect("flat array fallback must parse");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "legacy");
        assert_eq!(rows[0].kind, "list");
    }
}
