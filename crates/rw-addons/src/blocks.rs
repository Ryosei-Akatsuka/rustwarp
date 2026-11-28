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
    Sprite { target: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindKind {
    Event,
    Define,
    Variable,
    List,
    Broadcast,
    Block,
    Costume,
    Sound,
    Sprite,
}

impl FindKind {
    fn color(self) -> Color32 {
        match self {
            Self::Event | Self::Broadcast => Color32::from_rgb(0xFF, 0xBF, 0x00),
            Self::Define => Color32::from_rgb(0xFF, 0x66, 0x80),
            Self::Variable => Color32::from_rgb(0xFF, 0x8C, 0x1A),
            Self::List => Color32::from_rgb(0xFF, 0x66, 0x1A),
            Self::Block => Color32::from_rgb(0x4C, 0x97, 0xFF),
            Self::Costume => Color32::from_rgb(0x99, 0x66, 0xFF),
            Self::Sound => Color32::from_rgb(0xCF, 0x63, 0xCF),
            Self::Sprite => Color32::from_rgb(0x4D, 0x97, 0xFF),
        }
    }
}

pub struct FindItem {
    pub label: String,
    pub detail: String,
    pub kind: FindKind,
    pub location: Location,
    pub instances: Vec<Location>,
}

#[derive(Clone, Debug)]
pub enum ChoicePart {
    Literal(String),
    Input {
        name: String,
        default: String,
        options: Vec<String>,
    },
}

pub struct BlockChoice {
    pub label: String,
    pub opcode: String,
    pub category: String,
    pub parts: Vec<ChoicePart>,
    pub aliases: Vec<String>,
}

/// The workspace resolves a selected location after setting the editing target
/// and receiving the resulting workspace update.
#[derive(Clone, Debug, PartialEq)]
pub struct InsertBlock {
    pub opcode: String,
    pub screen_position: Pos2,
    pub args: Vec<(String, String)>,
}

struct FindCarousel {
    label: String,
    instances: Vec<Location>,
    index: usize,
}

#[derive(Default)]
pub struct BlockAddons {
    find_query: String,
    show_find_results: bool,
    find_was_focused: bool,
    focus_find: bool,
    select_all_find: bool,
    selected_find: usize,
    carousel: Option<FindCarousel>,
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
            Menu::Workspace { .. } => {
                if devtools {
                    actions.push(BlockAction::Paste);
                }
                if self.enabled("blocks2image") {
                    actions.push(BlockAction::SaveImage);
                }
            }
            Menu::Block {
                is_shadow: false,
                is_reporter,
                ..
            } => {
                if devtools {
                    actions.push(BlockAction::MakeSpace);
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

    pub fn reorder_custom_inputs(&self) -> bool {
        self.enabled("reorder-custom-inputs")
    }

    pub fn insert_custom_inputs_after(&self) -> bool {
        self.enabled("reorder-custom-inputs")
            && self.bool_setting("reorder-custom-inputs", "InsertInputsAfter")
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
        let Some((current, places)) = decimal(value.trim()).filter(|_| self.enabled(addon)) else {
            return false;
        };
        let Some((direction, mode)) = ui.input_mut(|input| {
            if input.consume_key(Modifiers::SHIFT, Key::ArrowUp) {
                Some((1_i128, "shift"))
            } else if input.consume_key(Modifiers::SHIFT, Key::ArrowDown) {
                Some((-1_i128, "shift"))
            } else if input.consume_key(Modifiers::ALT, Key::ArrowUp) {
                Some((1_i128, "alt"))
            } else if input.consume_key(Modifiers::ALT, Key::ArrowDown) {
                Some((-1_i128, "alt"))
            } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                Some((1_i128, "regular"))
            } else if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                Some((-1_i128, "regular"))
            } else {
                None
            }
        }) else {
            return false;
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
        let Some(next) = current.checked_add(direction * step) else {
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
        self.show_find_gated(ui, settings, items, true)
    }

    pub fn show_find_gated(
        &mut self,
        ui: &mut Ui,
        settings: &SettingsStore,
        items: &[FindItem],
        allow_shortcuts: bool,
    ) -> Option<Location> {
        if !settings.enabled("find-bar") {
            self.show_find_results = false;
            self.carousel = None;
            return None;
        }
        let id = ui.make_persistent_id("addon-find");
        // egui's Context::begin_pass surrenders focus on Key::Escape before widgets run, so we
        // track `find_was_focused` from the previous frame to handle two-stage Escape reliably!
        let had_focus = ui.memory(|m| m.has_focus(id)) || self.find_was_focused;
        // Stage 1: non-empty query -> clear query, keep focus & dropdown open (shows full list).
        // Stage 2: empty query -> close dropdown & surrender focus.
        let escape_stage = if allow_shortcuts
            && (had_focus || self.show_find_results)
            && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            if !self.find_query.is_empty() {
                self.find_query.clear();
                self.selected_find = 0;
                self.carousel = None;
                self.show_find_results = true;
                self.focus_find = true;
                1
            } else {
                self.show_find_results = false;
                self.carousel = None;
                self.find_was_focused = false;
                ui.memory_mut(|m| m.surrender_focus(id));
                2
            }
        } else {
            0
        };

        // Ctrl/Cmd+F (strictly without Shift/Alt!) focuses find bar and selects all existing text.
        // Ignored while a modal blocks editor input so Find Bar never steals focus over a modal.
        let shortcut_find = allow_shortcuts
            && (!ui.ctx().text_edit_focused() || had_focus)
            && ui.input_mut(|input| {
                let mut matched = false;
                input.events.retain(|event| {
                    if !matched
                        && let egui::Event::Key {
                            key: Key::F,
                            pressed: true,
                            modifiers,
                            ..
                        } = event
                        && modifiers.matches_exact(Modifiers::COMMAND)
                    {
                        matched = true;
                        false
                    } else {
                        true
                    }
                });
                matched
            });
        if shortcut_find {
            self.focus_find = true;
            self.select_all_find = true;
        }

        let search = ui.add(
            TextEdit::singleline(&mut self.find_query)
                .id(id)
                .desired_width(160.0)
                .return_key(None)
                .hint_text("Find (Ctrl+F)"),
        );
        if self.focus_find && escape_stage != 2 {
            search.request_focus();
            if self.select_all_find {
                if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(self.find_query.chars().count()),
                    )));
                    TextEdit::store_state(ui.ctx(), id, state);
                }
                self.select_all_find = false;
            }
            self.focus_find = false;
            self.show_find_results = true;
            ui.ctx().request_repaint();
        }
        let is_focused = (search.has_focus() || escape_stage == 1) && escape_stage != 2;
        self.find_was_focused = is_focused;
        if search.changed() {
            self.show_find_results = true;
            self.selected_find = 0;
            self.carousel = None;
            ui.ctx().request_repaint();
        } else if search.gained_focus() && escape_stage != 2 {
            self.show_find_results = true;
            ui.ctx().request_repaint();
        }
        if rw_theme::popups_dismissed(ui.ctx()) {
            self.show_find_results = false;
            self.carousel = None;
        }
        if !self.show_find_results {
            return None;
        }

        let choices = matching_find(&self.find_query, items);
        if choices.is_empty() {
            // Match upstream find-bar: when no items match on the active tab, all <li> are
            // display:none so no empty popup box is drawn.
            self.selected_find = 0;
            if ui.input(|input| input.pointer.any_click()) && search.clicked_elsewhere() {
                self.show_find_results = false;
                self.carousel = None;
            }
            return None;
        }
        self.selected_find = self.selected_find.min(choices.len() - 1);

        // If a multi-instance carousel is active, Left/Right arrows step through instances.
        let mut carousel_jump: Option<Location> = None;
        if let Some(carousel) = &mut self.carousel
            && is_focused
            && !carousel.instances.is_empty()
        {
            let dir = ui.input_mut(|input| {
                if input.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                    Some(-1_isize)
                } else if input.consume_key(Modifiers::NONE, Key::ArrowRight) {
                    Some(1_isize)
                } else {
                    None
                }
            });
            if let Some(delta) = dir {
                let len = carousel.instances.len() as isize;
                carousel.index = ((carousel.index as isize + delta).rem_euclid(len)) as usize;
                carousel_jump = Some(carousel.instances[carousel.index].clone());
            }
        }

        let mut chosen = choose_with_keys(
            ui.ctx(),
            &mut self.selected_find,
            &choices,
            is_focused,
        );
        let mut carousel_btn_dir: Option<(String, isize)> = None;
        let result = egui::Area::new(id.with("results"))
            .order(egui::Order::Foreground)
            .fixed_pos(search.rect.left_bottom() + vec2(0.0, 2.0))
            .constrain(true)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let drop_w = 280.0_f32;
                    ui.set_min_width(drop_w);
                    ui.set_max_width(420.0);
                    ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
                    egui::ScrollArea::vertical()
                        .max_height(280.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_min_width(drop_w);
                            if choices.is_empty() {
                                ui.add_space(6.0);
                                ui.label(RichText::new("No results").weak().italics());
                                ui.add_space(6.0);
                                return;
                            }
                            for (index, item) in choices.iter().enumerate() {
                                let row_w = ui.available_width().max(drop_w);
                                let is_selected = index == self.selected_find;
                                let active_carousel = self
                                    .carousel
                                    .as_ref()
                                    .filter(|c| c.label == item.label && c.instances.len() > 1);
                                let (rect, row_resp) = ui.allocate_exact_size(
                                    vec2(row_w, 24.0),
                                    egui::Sense::click(),
                                );
                                if is_selected || row_resp.hovered() {
                                    let bg = if is_selected {
                                        ui.visuals().selection.bg_fill.gamma_multiply(0.35)
                                    } else {
                                        Color32::from_black_alpha(18)
                                    };
                                    ui.painter().rect_filled(rect, 3.0, bg);
                                }
                                // Category color indicator bar
                                let bar = Rect::from_min_size(
                                    pos2(rect.left() + 2.0, rect.top() + 3.0),
                                    vec2(4.0, rect.height() - 6.0),
                                );
                                ui.painter().rect_filled(bar, 2.0, item.kind.color());

                                let mut right_edge = rect.right() - 6.0;
                                if let Some(carousel) = active_carousel {
                                    // Draw `◀ idx/N ▶` interactive carousel controls on the right
                                    let count_text =
                                        format!("{}/{}", carousel.index + 1, carousel.instances.len());
                                    let right_btn = Rect::from_min_size(
                                        pos2(right_edge - 18.0, rect.top() + 2.0),
                                        vec2(18.0, rect.height() - 4.0),
                                    );
                                    let count_w = (count_text.len() as f32 * 6.5).max(24.0);
                                    let count_rect = Rect::from_min_size(
                                        pos2(right_btn.left() - count_w - 2.0, rect.top()),
                                        vec2(count_w, rect.height()),
                                    );
                                    let left_btn = Rect::from_min_size(
                                        pos2(count_rect.left() - 20.0, rect.top() + 2.0),
                                        vec2(18.0, rect.height() - 4.0),
                                    );
                                    right_edge = left_btn.left() - 6.0;

                                    let l_resp = ui.interact(
                                        left_btn,
                                        id.with(("carousel-l", index)),
                                        egui::Sense::click(),
                                    );
                                    let r_resp = ui.interact(
                                        right_btn,
                                        id.with(("carousel-r", index)),
                                        egui::Sense::click(),
                                    );
                                    let fg = ui.visuals().text_color();
                                    ui.painter().text(
                                        left_btn.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "◀",
                                        egui::FontId::proportional(11.0),
                                        fg,
                                    );
                                    ui.painter().text(
                                        count_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        &count_text,
                                        egui::FontId::proportional(11.0),
                                        fg,
                                    );
                                    ui.painter().text(
                                        right_btn.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "▶",
                                        egui::FontId::proportional(11.0),
                                        fg,
                                    );
                                    if l_resp.clicked() {
                                        carousel_btn_dir = Some((item.label.clone(), -1));
                                    } else if r_resp.clicked() {
                                        carousel_btn_dir = Some((item.label.clone(), 1));
                                    }
                                } else {
                                    let badge = if item.instances.len() > 1 {
                                        format!("{} ({})", item.detail, item.instances.len())
                                    } else {
                                        item.detail.clone()
                                    };
                                    if !badge.is_empty() {
                                        let galley = ui.painter().layout_no_wrap(
                                            badge,
                                            egui::FontId::proportional(11.0),
                                            ui.visuals().weak_text_color(),
                                        );
                                        let bw = galley.size().x;
                                        ui.painter().galley(
                                            pos2(
                                                right_edge - bw,
                                                rect.center().y - galley.size().y * 0.5,
                                            ),
                                            galley,
                                            ui.visuals().weak_text_color(),
                                        );
                                        right_edge -= bw + 8.0;
                                    }
                                }

                                let text_left = rect.left() + 12.0;
                                let max_label_w = (right_edge - text_left).max(40.0);
                                let clipped = ui.painter().with_clip_rect(Rect::from_min_max(
                                    pos2(text_left, rect.top()),
                                    pos2(text_left + max_label_w, rect.bottom()),
                                ));
                                let galley = clipped.layout_no_wrap(
                                    item.label.clone(),
                                    egui::FontId::proportional(12.5),
                                    ui.visuals().text_color(),
                                );
                                clipped.galley(
                                    pos2(text_left, rect.center().y - galley.size().y * 0.5),
                                    galley,
                                    ui.visuals().text_color(),
                                );

                                if row_resp.clicked() && carousel_btn_dir.is_none() {
                                    self.selected_find = index;
                                    chosen = Some(*item);
                                }
                            }
                        });
                });
            });

        if let Some((label, dir)) = carousel_btn_dir
            && let Some(carousel) = &mut self.carousel
            && carousel.label == label
            && !carousel.instances.is_empty()
        {
            let len = carousel.instances.len() as isize;
            carousel.index = ((carousel.index as isize + dir).rem_euclid(len)) as usize;
            let loc = carousel.instances[carousel.index].clone();
            self.visit(loc.clone());
            return Some(loc);
        }

        if let Some(loc) = carousel_jump {
            self.visit(loc.clone());
            return Some(loc);
        }

        if ui.input(|input| input.pointer.any_click())
            && search.clicked_elsewhere()
            && result.response.clicked_elsewhere()
            && chosen.is_none()
        {
            self.show_find_results = false;
            self.carousel = None;
        } else {
            rw_theme::register_foreground_popup(ui.ctx(), result.response.rect);
        }

        let item = chosen?;
        if item.instances.len() > 1 {
            if let Some(carousel) = &mut self.carousel
                && carousel.label == item.label
            {
                carousel.index = (carousel.index + 1) % carousel.instances.len();
                let loc = carousel.instances[carousel.index].clone();
                self.visit(loc.clone());
                return Some(loc);
            }
            let loc = item.instances[0].clone();
            self.carousel = Some(FindCarousel {
                label: item.label.clone(),
                instances: item.instances.clone(),
                index: 0,
            });
            self.visit(loc.clone());
            return Some(loc);
        }

        let location = item.location.clone();
        self.show_find_results = false;
        self.carousel = None;
        search.surrender_focus();
        self.visit(location.clone());
        Some(location)
    }

    pub fn focus_find(&mut self) {
        self.focus_find = true;
        self.select_all_find = true;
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
            || ctx.text_edit_focused()
        {
            return None;
        }
        let next = ctx.input_mut(|input| {
            if input.consume_key(Modifiers::COMMAND, Key::ArrowLeft)
                || input.consume_key(Modifiers::CTRL, Key::ArrowLeft)
            {
                Some(self.history_index.saturating_sub(1))
            } else if input.consume_key(Modifiers::COMMAND, Key::ArrowRight)
                || input.consume_key(Modifiers::CTRL, Key::ArrowRight)
            {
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
            && !ctx.text_edit_focused()
            && ctx.input_mut(|input| {
                input.consume_key(Modifiers::COMMAND, Key::Space)
                    || input.consume_key(Modifiers::CTRL, Key::Space)
            })
        {
            let pos = ctx
                .input(|input| input.pointer.hover_pos())
                .filter(|pos| canvas.contains(*pos));
            self.open_insert(settings, pos.unwrap_or(canvas.center()));
        }
        if rw_theme::popups_dismissed(ctx) {
            self.insert = None;
            return None;
        }
        let popup = self.insert.as_mut()?;
        let opening = popup.autofocus;
        let id = Id::unique("addon-block-insert");
        let viewport = ctx.content_rect();
        let width_pct = settings
            .number_setting("middle-click-popup", "popup_width")
            .clamp(1.0, 100.0) as f32;
        let max_height_pct = settings
            .number_setting("middle-click-popup", "popup_max_height")
            .clamp(1.0, 100.0) as f32;
        let scale_pct = settings
            .number_setting("middle-click-popup", "popup_scale")
            .clamp(1.0, 200.0) as f32;
        let width = (viewport.width() * width_pct / 100.0).clamp(180.0, (viewport.width() - 16.0).max(180.0));
        let max_height = (viewport.height() * max_height_pct / 100.0).clamp(120.0, (viewport.height() - 60.0).max(120.0));
        let preview_scale = (viewport.width() * 0.00005 + scale_pct / 100.0).clamp(0.5, 2.0);
        let font_size = (12.5 * preview_scale).clamp(10.0, 22.0);
        let clamped_pos = pos2(
            popup
                .position
                .x
                .clamp(viewport.left() + 8.0, (viewport.right() - width - 16.0).max(viewport.left() + 8.0)),
            popup
                .position
                .y
                .clamp(viewport.top() + 8.0, (viewport.bottom() - max_height - 48.0).max(viewport.top() + 8.0)),
        );

        let mut chosen: Option<(&BlockChoice, Vec<(String, String)>)> = None;
        let mut closed = false;
        let result = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(clamped_pos)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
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
                    let mut ranked: Vec<RankedChoice<'_>> = choices
                        .iter()
                        .filter_map(|choice| {
                            match_block_choice(&popup.query, choice).map(|m| RankedChoice {
                                choice,
                                score: m.score,
                                args: m.args,
                                preview: m.preview,
                            })
                        })
                        .collect();
                    ranked.sort_by_key(|r| r.score);
                    ranked.truncate(50);
                    if !ranked.is_empty() {
                        popup.selected = popup.selected.min(ranked.len() - 1);
                    } else {
                        popup.selected = 0;
                    }
                    if search.has_focus() && !ranked.is_empty() {
                        ctx.input_mut(|input| {
                            if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                                popup.selected = (popup.selected + 1) % ranked.len();
                            } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                                popup.selected = (popup.selected + ranked.len() - 1) % ranked.len();
                            }
                            if input.consume_key(Modifiers::NONE, Key::Enter) {
                                let item = &ranked[popup.selected];
                                chosen = Some((item.choice, item.args.clone()));
                            } else if input.consume_key(Modifiers::NONE, Key::Tab) {
                                popup.query.clone_from(&ranked[popup.selected].preview);
                            }
                        });
                    }
                    egui::ScrollArea::vertical()
                        .max_height(max_height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_min_width(width);
                            for (i, item) in ranked.iter().enumerate() {
                                let mut label = RichText::new(&item.preview).size(font_size);
                                if let Some(palette) = settings.block_colors(&item.choice.category, None) {
                                    label = label.background_color(palette.primary).color(palette.text);
                                }
                                if ui.selectable_label(i == popup.selected, label).clicked() {
                                    chosen = Some((item.choice, item.args.clone()));
                                }
                            }
                        });
                });
            });
        let screen_position = popup.position;
        let consume = !opening
            && ctx.input(|input| input.pointer.any_click())
            && result.response.clicked_elsewhere();
        let shift_held = ctx.input(|input| input.modifiers.shift);
        if closed || consume || (chosen.is_some() && !shift_held) {
            self.insert = None;
        } else {
            rw_theme::register_foreground_popup(ctx, result.response.rect);
        }
        let (choice, args) = chosen?;
        Some(InsertBlock {
            opcode: choice.opcode.clone(),
            screen_position,
            args,
        })
    }

    pub fn needs_insert_choices(&self, ctx: &Context) -> bool {
        self.insert.is_some()
            || ctx.input(|input| {
                input.events.iter().any(|ev| {
                    matches!(
                        ev,
                        egui::Event::Key {
                            key: Key::Space,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.command || modifiers.ctrl
                    )
                })
            })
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

fn tokenize_query(query: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for ch in query.chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
                tokens.push(std::mem::take(&mut current));
            } else {
                current.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            quote = Some(ch);
        } else if ch.is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

struct ChoiceMatch {
    score: usize,
    args: Vec<(String, String)>,
    preview: String,
}

struct RankedChoice<'a> {
    choice: &'a BlockChoice,
    score: usize,
    args: Vec<(String, String)>,
    preview: String,
}

fn match_block_choice(query: &str, choice: &BlockChoice) -> Option<ChoiceMatch> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Some(ChoiceMatch {
            score: 0,
            args: Vec::new(),
            preview: choice.label.clone(),
        });
    }

    let tokens = tokenize_query(trimmed);
    if tokens.is_empty() {
        return Some(ChoiceMatch {
            score: 0,
            args: Vec::new(),
            preview: choice.label.clone(),
        });
    }

    // 1. Try structured template matching (supports arguments like "move 42", "say hello for 3",
    // "turn right 90", "turn ↻ 90", "set x to -50").
    if !choice.parts.is_empty() {
        // Flatten literals into word-level expectations while keeping Input slots intact.
        enum Slot<'a> {
            Word(String),
            Input {
                name: &'a str,
                options: &'a [String],
            },
        }
        let mut slots: Vec<Slot<'_>> = Vec::new();
        for part in &choice.parts {
            match part {
                ChoicePart::Literal(lit) => {
                    for w in lit.split_whitespace() {
                        slots.push(Slot::Word(w.to_lowercase()));
                    }
                }
                ChoicePart::Input { name, options, .. } => {
                    slots.push(Slot::Input {
                        name: name.as_str(),
                        options: options.as_slice(),
                    });
                }
            }
        }
        let lower_aliases: Vec<String> = choice.aliases.iter().map(|a| a.to_lowercase()).collect();

        let mut token_idx = 0usize;
        let mut slot_idx = 0usize;
        let mut args: Vec<(String, String)> = Vec::new();
        let mut literal_matches = 0usize;
        let mut score = 0usize;

        while token_idx < tokens.len() && slot_idx < slots.len() {
            let tok = &tokens[token_idx];
            let tok_lower = tok.to_lowercase();
            match &slots[slot_idx] {
                Slot::Word(word) => {
                    let alias_hit = (word == "↻" || word == "↺" || word == "green" || word == "flag")
                        && lower_aliases
                            .iter()
                            .any(|a| a == &tok_lower || a.starts_with(&tok_lower));
                    if word == &tok_lower || alias_hit {
                        literal_matches += 1;
                        token_idx += 1;
                        slot_idx += 1;
                    } else if word.starts_with(&tok_lower) {
                        literal_matches += 1;
                        score += 2;
                        token_idx += 1;
                        slot_idx += 1;
                    } else if word.contains(&tok_lower) {
                        literal_matches += 1;
                        score += 5;
                        token_idx += 1;
                        slot_idx += 1;
                    } else {
                        // Allow skipping an optional literal word only if a later slot matches.
                        slot_idx += 1;
                        score += 4;
                    }
                }
                Slot::Input { name, options } => {
                    // Check if this token actually matches the NEXT literal word instead of being an argument
                    let matches_next_word = slots.get(slot_idx + 1).is_some_and(|next| {
                        matches!(next, Slot::Word(w) if w == &tok_lower || w.starts_with(&tok_lower))
                    });
                    if matches_next_word {
                        slot_idx += 1;
                        continue;
                    }
                    // If this is a dropdown with options, resolve prefix/contains match if possible
                    let resolved = if !options.is_empty() {
                        options
                            .iter()
                            .find(|opt| opt.eq_ignore_ascii_case(tok))
                            .or_else(|| {
                                options
                                    .iter()
                                    .find(|opt| opt.to_lowercase().starts_with(&tok_lower))
                            })
                            .or_else(|| {
                                options
                                    .iter()
                                    .find(|opt| opt.to_lowercase().contains(&tok_lower))
                            })
                            .cloned()
                            .unwrap_or_else(|| tok.clone())
                    } else {
                        tok.clone()
                    };
                    args.push(((*name).to_owned(), resolved));
                    token_idx += 1;
                    slot_idx += 1;
                    score += 1;
                }
            }
        }

        // If extra tokens remain after filling a string/text input at the end (e.g. "say hello world"),
        // append them to the last argument if there are no remaining literal words matching them.
        if token_idx < tokens.len() && literal_matches > 0 && !args.is_empty() {
            let last_name = args.last().map(|(n, _)| n.clone());
            if let Some(last_name) = last_name {
                let is_text_input = choice.parts.iter().any(|p| {
                    matches!(p, ChoicePart::Input { name, options, .. } if name == &last_name && options.is_empty())
                });
                if is_text_input {
                    let extra = tokens[token_idx..].join(" ");
                    if let Some((_, val)) = args.last_mut() {
                        val.push(' ');
                        val.push_str(&extra);
                    }
                    token_idx = tokens.len();
                }
            }
        }

        if token_idx == tokens.len() && literal_matches > 0 {
            let preview = format_choice_preview(choice, &args);
            return Some(ChoiceMatch {
                score,
                args,
                preview,
            });
        }
    }

    // 2. Fallback: fuzzy substring match across label, aliases, opcode, and category.
    let mut search_fields: Vec<&str> = vec![
        choice.label.as_str(),
        choice.opcode.as_str(),
        choice.category.as_str(),
    ];
    for alias in &choice.aliases {
        search_fields.push(alias.as_str());
    }
    match_score(trimmed, search_fields).map(|s| ChoiceMatch {
        score: s + 20,
        args: Vec::new(),
        preview: choice.label.clone(),
    })
}

fn format_choice_preview(choice: &BlockChoice, args: &[(String, String)]) -> String {
    if choice.parts.is_empty() || args.is_empty() {
        return choice.label.clone();
    }
    choice
        .parts
        .iter()
        .map(|part| match part {
            ChoicePart::Literal(text) => text.clone(),
            ChoicePart::Input { name, default, .. } => {
                let val = args
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, v)| v.as_str())
                    .unwrap_or(default.as_str());
                if val.is_empty() {
                    "()".to_owned()
                } else {
                    format!("({val})")
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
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
        .horizontal(|ui| {
            let (swatch, _) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::hover());
            ui.painter().rect(
                swatch,
                4.0,
                color,
                egui::Stroke::new(1.0, Color32::from_black_alpha(64)),
                egui::StrokeKind::Inside,
            );
            ui.add(
                TextEdit::singleline(&mut draft)
                    .id(id)
                    .desired_width(72.0)
                    .font(egui::TextStyle::Monospace),
            )
            .on_hover_text("Hex color")
        })
        .inner;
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
