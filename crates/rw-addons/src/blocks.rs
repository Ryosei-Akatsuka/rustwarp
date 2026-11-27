//! Tools shared by the block workspace, flyout and procedure editor.

use std::collections::BTreeSet;

use egui::{Color32, Context, Id, Key, Modifiers, Pos2, Rect, RichText, TextEdit, Ui, pos2, vec2};
use serde_json::json;

use crate::{Addons, SettingsStore};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Location {
    Block { target: String, block: String },
    Costume { target: String, index: usize },
    Sound { target: String, index: usize },
}

pub struct FindItem {
    pub label: String,
    pub detail: String,
    pub location: Location,
}

pub struct BlockChoice {
    pub label: String,
    pub opcode: String,
    pub category: String,
}

/// The workspace resolves a selected location after setting the editing target
/// and receiving the resulting workspace update.
#[derive(Clone, Debug, PartialEq)]
pub struct InsertBlock {
    pub opcode: String,
    pub screen_position: Pos2,
}

#[derive(Default)]
pub struct BlockAddons {
    find_query: String,
    show_find_results: bool,
    focus_find: bool,
    selected_find: usize,
    history: Vec<Location>,
    history_index: usize,
    insert: Option<InsertPopup>,
    generation: u32,
}

struct InsertPopup {
    position: Pos2,
    query: String,
    selected: usize,
    autofocus: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Workspace {
        has_clipboard: bool,
    },
    Block {
        is_shadow: bool,
        at_root: bool,
        is_reporter: bool,
    },
    Broadcast {
        has_variables: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockAction {
    Paste,
    CleanUpPlus,
    MakeSpace,
    CopyAll,
    CopyBlock,
    CutBlock,
    CopyReporter,
    SaveImage,
    RenameMessage,
}

impl BlockAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Paste => "Paste",
            Self::CleanUpPlus => "Clean up Blocks +",
            Self::MakeSpace => "Make Space",
            Self::CopyAll => "Copy All",
            Self::CopyBlock => "Copy Block",
            Self::CutBlock => "Cut Block",
            Self::CopyReporter => "Copy reporter",
            Self::SaveImage => "Save as image",
            Self::RenameMessage => "Rename message",
        }
    }
}

#[derive(Clone, Copy)]
pub struct DragGesture {
    pub modifiers: Modifiers,
    pub flyout: bool,
    pub context_menu_duplicate: bool,
    pub already_duplicating: bool,
    pub procedure_definition: bool,
    pub has_parent: bool,
    pub shadow: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragBehavior {
    pub duplicate: bool,
    pub single_block: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Zoom {
    pub min: f32,
    pub max: f32,
    pub start: f32,
    pub speed_multiplier: f32,
    pub autohide: bool,
}

pub struct Procedure<'a> {
    pub code: &'a str,
    pub block_id: &'a str,
}

impl Addons {
    pub fn blocks(&mut self) -> (&SettingsStore, &mut BlockAddons) {
        (&self.active, &mut self.blocks)
    }

    pub fn rename_broadcast(&self, id: &str, name: &str) -> Option<u64> {
        if !self.active.enabled("rename-broadcasts") {
            return None;
        }
        self.invoke("renameBroadcast", &json!({ "id": id, "name": name }))?
            .as_u64()
    }

    pub fn set_broadcast_redo(&self, token: u64, redo: bool) -> bool {
        self.invoke("setBroadcastRedo", &json!({ "token": token, "redo": redo }))
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
    }
}

impl SettingsStore {
    pub fn rename_broadcast_in_vm(&self, id: &str, name: &str) -> Option<u64> {
        if !self.enabled("rename-broadcasts") {
            return None;
        }
        crate::platform::Platform::new()
            .invoke("renameBroadcast", &json!({ "id": id, "name": name }))?
            .as_u64()
    }

    pub fn block_menu(&self, menu: Menu) -> Vec<BlockAction> {
        let devtools = self.enabled("editor-devtools");
        let mut actions = Vec::new();
        match menu {
            Menu::Workspace { has_clipboard } => {
                if devtools {
                    if has_clipboard {
                        actions.push(BlockAction::Paste);
                    }
                    if self.bool_setting("editor-devtools", "enableCleanUpPlus") {
                        actions.push(BlockAction::CleanUpPlus);
                    }
                }
                if self.enabled("blocks2image") {
                    actions.push(BlockAction::SaveImage);
                }
            }
            Menu::Block {
                is_shadow: false,
                at_root,
                is_reporter,
            } => {
                if devtools {
                    if !at_root {
                        actions.push(BlockAction::MakeSpace);
                    }
                    actions.extend([
                        BlockAction::CopyAll,
                        BlockAction::CopyBlock,
                        BlockAction::CutBlock,
                    ]);
                }
                if is_reporter && self.enabled("copy-reporter") {
                    actions.push(BlockAction::CopyReporter);
                }
                if self.enabled("blocks2image") {
                    actions.push(BlockAction::SaveImage);
                }
            }
            Menu::Broadcast {
                has_variables: true,
            } if self.enabled("rename-broadcasts") => {
                actions.push(BlockAction::RenameMessage);
            }
            _ => {}
        }
        actions
    }

    pub fn paste_at_cursor(&self) -> bool {
        self.enabled("editor-devtools")
            && self.bool_setting("editor-devtools", "enablePasteBlocksAtMouse")
    }

    pub fn block_drag(&self, gesture: DragGesture) -> DragBehavior {
        let duplicate = self.enabled("block-duplicate")
            && gesture.modifiers.alt
            && !gesture.context_menu_duplicate
            && !gesture.flyout
            && !gesture.already_duplicating
            && !gesture.procedure_definition;
        let cherry = self.enabled("block-cherry-picking");
        let inverted = cherry
            && self.bool_setting("block-cherry-picking", "invertDrag")
            && !gesture.context_menu_duplicate
            && gesture.has_parent;
        let single_block = (cherry || duplicate)
            && !gesture.shadow
            && (gesture.modifiers.ctrl || gesture.modifiers.mac_cmd) != inverted;
        DragBehavior {
            duplicate,
            single_block,
        }
    }

    pub fn jump_to_definition<'a>(
        &self,
        trigger: bool,
        procedure: Option<&str>,
        definitions: &[Procedure<'a>],
    ) -> Option<&'a str> {
        if !trigger || !self.enabled("jump-to-def") {
            return None;
        }
        let code = procedure?;
        definitions
            .iter()
            .find(|def| def.code == code)
            .map(|def| def.block_id)
    }

    pub fn update_procedure_order<T>(&self, inputs: &mut Vec<T>, from: usize, to: usize) -> bool {
        if !self.enabled("reorder-custom-inputs")
            || from == to
            || from >= inputs.len()
            || to >= inputs.len()
        {
            return false;
        }
        let input = inputs.remove(from);
        inputs.insert(to, input);
        true
    }

    pub fn script_grid(&self) -> Option<f32> {
        self.enabled("script-snap")
            .then(|| self.number_setting("script-snap", "grid").max(1.0) as f32)
    }

    pub fn snap_script(&self, position: Pos2) -> Pos2 {
        let Some(grid) = self.script_grid() else {
            return position;
        };
        let snap = |coordinate: f32| ((coordinate / grid - 0.5) + 0.5).floor() * grid + grid / 2.0;
        pos2(snap(position.x), snap(position.y))
    }

    pub fn custom_zoom(&self) -> Option<Zoom> {
        if !self.enabled("custom-zoom") {
            return None;
        }
        let get = |key| (self.number_setting("custom-zoom", key) / 100.0) as f32;
        let min = get("minZoom").max(0.01);
        let max = get("maxZoom").max(min);
        Some(Zoom {
            min,
            max,
            start: get("startZoom").clamp(min, max),
            speed_multiplier: get("zoomSpeed"),
            autohide: self.bool_setting("custom-zoom", "autohide"),
        })
    }

    pub fn comment_delay(&self, is_procedure: bool) -> Option<f32> {
        let addon = "editor-comment-previews";
        let key = if is_procedure {
            "hover-view-procedure"
        } else {
            "hover-view-block"
        };
        if !self.enabled(addon)
            || !self.bool_setting(addon, "hover-view")
            || !self.bool_setting(addon, key)
        {
            return None;
        }
        Some(match self.string_setting(addon, "delay") {
            "none" => 0.0,
            "long" => 0.5,
            _ => 0.3,
        })
    }

    pub fn filter_dropdown<T>(
        &self,
        query: &str,
        choices: impl IntoIterator<Item = (T, String)>,
    ) -> Vec<(T, String)> {
        let query = query.to_lowercase();
        choices
            .into_iter()
            .filter(|(_, label)| {
                !self.enabled("editor-searchable-dropdowns")
                    || label.to_lowercase().contains(&query)
            })
            .collect()
    }

    pub fn step_number(&self, ui: &Ui, value: &mut String) -> bool {
        let addon = "editor-number-arrow-keys";
        let Some((current, places)) = decimal(value).filter(|_| self.enabled(addon)) else {
            return false;
        };
        let modifiers = ui.input(|input| input.modifiers);
        let mode = if modifiers.shift {
            "shift"
        } else if modifiers.alt {
            "alt"
        } else {
            "regular"
        };
        let step = if self.bool_setting(addon, "useCustom") {
            let number = self.string_setting(addon, &format!("{mode}Custom"));
            if number.is_empty() { "0" } else { number }
        } else {
            match self.string_setting(addon, mode) {
                "hundredth" => "0.01",
                "tenth" => "0.1",
                "one" => "1",
                "ten" => "10",
                _ => "0",
            }
        };
        let Some((step, step_places)) = decimal(step) else {
            return false;
        };
        let scale = step_places.max(places);
        let Some(current_factor) = 10_i128.checked_pow(scale - places) else {
            return false;
        };
        let Some(current) = current.checked_mul(current_factor) else {
            return false;
        };
        let Some(step_factor) = 10_i128.checked_pow(scale - step_places) else {
            return false;
        };
        let Some(step) = step.abs().checked_mul(step_factor) else {
            return false;
        };
        let Some(unit) = 10_u128.checked_pow(scale) else {
            return false;
        };
        let direction = ui.input_mut(|input| {
            if input.consume_key(modifiers, Key::ArrowUp) {
                1
            } else if input.consume_key(modifiers, Key::ArrowDown) {
                -1
            } else {
                0
            }
        });
        let Some(next) = current
            .checked_add(direction * step)
            .filter(|_| direction != 0)
        else {
            return false;
        };
        let magnitude = next.unsigned_abs();
        *value = format!("{}{}", if next < 0 { "-" } else { "" }, magnitude / unit);
        let remainder = magnitude % unit;
        if remainder != 0 {
            let decimal = format!("{remainder:0width$}", width = scale as usize);
            value.push('.');
            value.push_str(decimal.trim_end_matches('0'));
        }
        true
    }

    pub fn add_extra_keys(&self, opcode: &str, choices: &mut Vec<(String, String)>) {
        let addon = "editor-extra-keys";
        if !self.enabled(addon) || !matches!(opcode, "sensing_keyoptions" | "event_whenkeypressed")
        {
            return;
        }
        choices.insert(5.min(choices.len()), ("enter".into(), "enter".into()));
        let mut append = |keys: &[&str]| {
            choices.extend(keys.iter().map(|key| (key.to_string(), key.to_string())))
        };
        append(&["-", ",", "."]);
        if self.bool_setting(addon, "experimentalKeys") {
            append(&["`", "=", "[", "]", "\\", ";", "'", "/"]);
        }
        if opcode == "event_whenkeypressed" && self.bool_setting(addon, "shiftKeys") {
            append(&[
                "!", "@", "#", "$", "%", "^", "&", "*", "(", ")", "_", "+", "{", "}", "|", ":",
                "\"", "?", "<", ">", "~",
            ]);
        }
        if self.bool_setting(addon, "twKeys") {
            append(&[
                "backspace",
                "delete",
                "shift",
                "caps lock",
                "scroll lock",
                "control",
                "escape",
                "insert",
                "home",
                "end",
                "page up",
                "page down",
            ]);
        }
    }
}

pub fn set_broadcast_history(token: u64, redo: bool) -> bool {
    crate::platform::Platform::new()
        .invoke("setBroadcastRedo", &json!({ "token": token, "redo": redo }))
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

fn decimal(value: &str) -> Option<(i128, u32)> {
    if value.is_empty() || value.len() > 30 {
        return None;
    }
    let decimal_places = value
        .split_once('.')
        .map_or(0, |(_, rest)| rest.len() as u32);
    Some((value.replacen('.', "", 1).parse().ok()?, decimal_places))
}

impl BlockAddons {
    pub(crate) fn reset_for_project(&mut self, generation: u32) {
        if self.generation != generation {
            *self = Self {
                generation,
                ..Self::default()
            };
        }
    }

    pub fn show_find(
        &mut self,
        ui: &mut Ui,
        settings: &SettingsStore,
        items: &[FindItem],
    ) -> Option<Location> {
        if !settings.enabled("find-bar") {
            return None;
        }
        let id = ui.make_persistent_id("addon-find");
        let search = ui.add(
            TextEdit::singleline(&mut self.find_query)
                .id(id)
                .desired_width(160.0)
                .return_key(None)
                .hint_text("Find (Ctrl+F)"),
        );
        if self.focus_find
            || (!ui.ctx().egui_wants_keyboard_input()
                && ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::F)))
        {
            search.request_focus();
            self.focus_find = false;
        }
        if search.changed() || search.gained_focus() {
            self.show_find_results = true;
            self.selected_find = 0;
            ui.ctx().request_repaint();
        }
        if search.has_focus()
            && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.show_find_results = false;
            search.surrender_focus();
        }
        if !self.show_find_results {
            return None;
        }
        let choices = matching_find(&self.find_query, items);
        let mut chosen = choose_with_keys(
            ui.ctx(),
            &mut self.selected_find,
            &choices,
            search.has_focus(),
        );
        let result = egui::Area::new(id.with("results"))
            .order(egui::Order::Foreground)
            .fixed_pos(search.rect.left_bottom())
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(280.0)
                        .show(ui, |ui| {
                            for (index, item) in choices.iter().enumerate() {
                                let text = if item.detail.is_empty() {
                                    item.label.clone()
                                } else {
                                    format!("{}  {}", item.label, item.detail)
                                };
                                let item_response =
                                    ui.selectable_label(index == self.selected_find, text);
                                if item_response.clicked() {
                                    chosen = Some(*item);
                                }
                            }
                        });
                });
            });
        if ui.input(|input| input.pointer.any_click())
            && search.clicked_elsewhere()
            && result.response.clicked_elsewhere()
            && chosen.is_none()
        {
            self.show_find_results = false;
        }
        let location = chosen?.location.clone();
        self.show_find_results = false;
        search.surrender_focus();
        self.visit(location.clone());
        Some(location)
    }

    pub fn focus_find(&mut self) {
        self.focus_find = true;
    }

    pub fn find_is_open(&self) -> bool {
        self.show_find_results
    }

    pub fn visit(&mut self, location: Location) {
        if self.history.get(self.history_index) == Some(&location) {
            return;
        }
        self.history.truncate(self.history_index + 1);
        self.history.push(location);
        self.history_index = self.history.len() - 1;
    }

    pub fn find_history(&mut self, ctx: &Context, settings: &SettingsStore) -> Option<Location> {
        if !settings.enabled("find-bar")
            || self.history.len() < 2
            || ctx.egui_wants_keyboard_input()
        {
            return None;
        }
        let next = ctx.input_mut(|input| {
            if input.consume_key(Modifiers::CTRL, Key::ArrowLeft) {
                Some(self.history_index.saturating_sub(1))
            } else if input.consume_key(Modifiers::CTRL, Key::ArrowRight) {
                Some((self.history_index + 1).min(self.history.len() - 1))
            } else {
                None
            }
        })?;
        if next == self.history_index {
            return None;
        }
        self.history_index = next;
        self.history.get(next).cloned()
    }

    /// Feed shift-click and middle-click on the empty workspace after testing
    /// whether jump-to-definition consumed a block click.
    pub fn open_insert(&mut self, settings: &SettingsStore, screen_position: Pos2) {
        if settings.enabled("middle-click-popup") {
            self.insert = Some(InsertPopup {
                position: screen_position,
                query: String::new(),
                selected: 0,
                autofocus: true,
            });
        }
    }

    pub fn show_insert(
        &mut self,
        ctx: &Context,
        settings: &SettingsStore,
        canvas: Rect,
        choices: &[BlockChoice],
    ) -> Option<InsertBlock> {
        if !settings.enabled("middle-click-popup") {
            self.insert = None;
            return None;
        }
        if self.insert.is_none()
            && !ctx.egui_wants_keyboard_input()
            && ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::Space))
        {
            let pos = ctx
                .input(|input| input.pointer.hover_pos())
                .filter(|pos| canvas.contains(*pos));
            self.open_insert(settings, pos.unwrap_or(canvas.center()));
        }
        let popup = self.insert.as_mut()?;
        let opening = popup.autofocus;
        let id = Id::unique("addon-block-insert");
        let mut chosen = None;
        let mut closed = false;
        let result = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(popup.position)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let width = (settings
                        .number_setting("middle-click-popup", "popup_width")
                        .clamp(1.0, 100.0)
                        * 16.0) as f32;
                    ui.set_width(width);
                    let search = ui.add(
                        TextEdit::singleline(&mut popup.query)
                            .desired_width(width)
                            .return_key(None)
                            .lock_focus(true)
                            .hint_text("Start Typing..."),
                    );
                    if popup.autofocus {
                        search.request_focus();
                        popup.autofocus = false;
                    }
                    if search.changed() {
                        popup.selected = 0;
                    }
                    closed = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
                    let mut ranked: Vec<_> = choices
                        .iter()
                        .filter_map(|choice| {
                            match_score(
                                &popup.query,
                                [&choice.label[..], &choice.opcode[..], &choice.category[..]],
                            )
                            .map(|score| (choice, score))
                        })
                        .collect();
                    ranked.sort_by_key(|(_, score)| *score);
                    let items: Vec<_> = ranked.iter().take(50).map(|(choice, _)| *choice).collect();
                    chosen = choose_with_keys(ctx, &mut popup.selected, &items, search.has_focus());
                    if search.has_focus()
                        && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Tab))
                        && let Some(choice) = items.get(popup.selected)
                    {
                        popup.query.clone_from(&choice.label);
                    }
                    let max = (settings
                        .number_setting("middle-click-popup", "popup_max_height")
                        .clamp(1.0, 100.0)
                        * 16.0) as f32;
                    egui::ScrollArea::vertical().max_height(max).show(ui, |ui| {
                        for (i, choice) in items.iter().enumerate() {
                            let mut label = RichText::new(&choice.label);
                            if let Some(palette) = settings.block_colors(&choice.category, None) {
                                label = label.background_color(palette.primary).color(palette.text);
                            }
                            if ui.selectable_label(i == popup.selected, label).clicked() {
                                chosen = Some(*choice);
                            }
                        }
                    });
                });
            });
        let screen_position = popup.position;
        let consume = !opening
            && ctx.input(|input| input.pointer.any_click())
            && result.response.clicked_elsewhere();
        if closed || consume || (chosen.is_some() && !ctx.input(|input| input.modifiers.shift)) {
            self.insert = None;
        }
        Some(InsertBlock {
            opcode: chosen?.opcode.clone(),
            screen_position,
        })
    }

    pub fn needs_insert_choices(&self, ctx: &Context) -> bool {
        self.insert.is_some()
            || ctx.input(|input| input.modifiers.ctrl && input.key_pressed(Key::Space))
    }
}

pub fn paint_comment_preview(ui: &Ui, anchor: Rect, text: &str, opaque: bool) {
    let fill = Color32::from_rgba_unmultiplied(255, 235, 150, if opaque { 255 } else { 222 });
    let text_color = Color32::from_gray(42);
    let galley = ui.painter().layout(
        text.to_owned(),
        egui::FontId::proportional(12.0),
        text_color,
        240.0,
    );
    let position = anchor.right_top() + vec2(6.0, 0.0);
    let rect = Rect::from_min_size(position, galley.size() + vec2(16.0, 12.0));
    let painter = ui
        .ctx()
        .layer_painter(egui::LayerId::new(egui::Order::Tooltip, ui.scope_id()));
    painter.rect_filled(rect, 4, fill);
    painter.galley(position + vec2(8.0, 6.0), galley, text_color);
}

pub fn flyout_lock_icon(locked: bool) -> egui::Image<'static> {
    if locked {
        egui::Image::from_bytes(
            "bytes://addons/flyout-lock.svg",
            include_bytes!("../assets/icons/flyout-lock.svg").as_slice(),
        )
    } else {
        egui::Image::from_bytes(
            "bytes://addons/flyout-unlock.svg",
            include_bytes!("../assets/icons/flyout-unlock.svg").as_slice(),
        )
    }
}

/// Returns unused local variable/list IDs after the workspace supplies the
/// references from the selected sprite's complete block graph.
pub fn unused_locals<'a>(
    local_ids: impl IntoIterator<Item = &'a str>,
    referenced: &BTreeSet<&str>,
) -> Vec<&'a str> {
    local_ids
        .into_iter()
        .filter(|id| !referenced.contains(id))
        .collect()
}

fn matching_find<'a>(query: &str, items: &'a [FindItem]) -> Vec<&'a FindItem> {
    let mut ranked: Vec<_> = items
        .iter()
        .filter_map(|item| {
            match_score(query, [&item.label[..], &item.detail[..]]).map(|score| (item, score))
        })
        .collect();
    ranked.sort_by_key(|(_, score)| *score);
    ranked.into_iter().take(50).map(|(item, _)| item).collect()
}

fn match_score<'a>(query: &str, values: impl IntoIterator<Item = &'a str>) -> Option<usize> {
    let terms: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
    let values: Vec<_> = values.into_iter().map(str::to_lowercase).collect();
    terms
        .iter()
        .map(|term| values.iter().filter_map(|value| value.find(term)).min())
        .sum()
}

fn choose_with_keys<'a, T>(
    ctx: &Context,
    selected: &mut usize,
    choices: &[&'a T],
    focused: bool,
) -> Option<&'a T> {
    if !focused || choices.is_empty() {
        return None;
    }
    ctx.input_mut(|input| {
        if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
            *selected = (*selected + 1) % choices.len();
        } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
            *selected = (*selected + choices.len() - 1) % choices.len();
        }
        input
            .consume_key(Modifiers::NONE, Key::Enter)
            .then(|| choices[*selected % choices.len()])
    })
}

pub struct ScriptBounds<'a> {
    pub id: &'a str,
    pub position: Pos2,
    pub size: egui::Vec2,
    pub width_with_comments: f32,
    pub orphan_reporter: bool,
}

pub struct CleanUp<'a> {
    pub moves: Vec<(&'a str, Pos2)>,
    pub orphan_reporters: Vec<&'a str>,
}

/// Compute the developer tools cleanup from world-coordinate stack bounds.
/// When orphan reporters are kept they get their own leftmost column.
pub fn clean_up<'a>(
    scripts: &[ScriptBounds<'a>],
    make_space_for: Option<&str>,
    keep_orphans: bool,
) -> CleanUp<'a> {
    let mut orphans = Vec::new();
    let mut columns: Vec<(f32, Vec<&ScriptBounds<'a>>)> = Vec::new();
    for script in scripts {
        if script.orphan_reporter {
            orphans.push(script);
            continue;
        }
        let x = script.position.x;
        let nearest = columns
            .iter_mut()
            .filter(|(center, _)| (*center - x).abs() < 256.0)
            .min_by(|(a, _), (b, _)| (*a - x).abs().total_cmp(&(*b - x).abs()));
        if let Some((center, column)) = nearest {
            *center += (x - *center) / (column.len() + 1) as f32;
            column.push(script);
        } else {
            columns.push((x, vec![script]));
        }
    }
    columns.sort_by(|(a, _), (b, _)| a.total_cmp(b));
    let calculate = columns.into_iter().map(|(_, mut column)| {
        column.sort_by(|a, b| a.position.y.total_cmp(&b.position.y));
        column
    });
    let first_column = (keep_orphans && !orphans.is_empty()).then(|| orphans.clone());
    let mut x = 48.0;
    let mut moves = Vec::with_capacity(scripts.len());
    for column in first_column.into_iter().chain(calculate) {
        let mut y = 64.0;
        let mut width: f32 = 0.0;
        for script in column {
            let space = Some(script.id) == make_space_for;
            moves.push((script.id, pos2(x, y)));
            y += script.size.y + if space { 480.0 } else { 72.0 };
            let extra_width = if space { 380.0 } else { 0.0 };
            width = width.max((script.size.x + extra_width).max(script.width_with_comments));
        }
        x += width + 96.0;
    }
    CleanUp {
        moves,
        orphan_reporters: orphans.into_iter().map(|script| script.id).collect(),
    }
}

/// Draw below the Scratch hue, saturation and brightness controls. The caller
/// applies the returned input with the same change event as a slider edit.
pub fn hex_color_input(ui: &mut Ui, settings: &SettingsStore, color: Color32) -> Option<Color32> {
    if !settings.enabled("color-picker") {
        return None;
    }
    let id = ui.make_persistent_id("hex-color");
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    let mut draft = ui
        .data_mut(|data| data.get_temp::<String>(id))
        .unwrap_or_else(|| format!("#{r:02x}{g:02x}{b:02x}"));
    let response = ui
        .add(
            TextEdit::singleline(&mut draft)
                .id(id)
                .desired_width(72.0)
                .font(egui::TextStyle::Monospace),
        )
        .on_hover_text("Hex color");
    if response.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, draft.clone()));
    } else {
        ui.data_mut(|data| data.remove::<String>(id));
    }
    response
        .lost_focus()
        .then(|| parse_hex_color(&draft))
        .flatten()
}

fn parse_hex_color(value: &str) -> Option<Color32> {
    let value = value.trim().trim_start_matches('#');
    let rgb = u32::from_str_radix(value, 16).ok()?;
    match value.len() {
        3 => Some(Color32::from_rgb(
            ((rgb >> 8) as u8) * 17,
            (((rgb >> 4) & 15) as u8) * 17,
            ((rgb & 15) as u8) * 17,
        )),
        6 => Some(Color32::from_rgb(
            (rgb >> 16) as u8,
            (rgb >> 8) as u8,
            rgb as u8,
        )),
        _ => None,
    }
}
