//! サウンドエディタ（`components/sound-editor/sound-editor.jsx` + `containers/sound-editor.jsx`）。
//!
//! 数値は scratch-gui の CSS と、TurboWarp を 1280x720 で実測した DOM から取得している。
//! 右側のサウンド一覧（asset panel）は rw-gui の担当。このクレートは詳細ペインだけを描く。

mod icons;
mod text;

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Margin, Pos2, Rect, Sense, Stroke,
    StrokeKind, Vec2,
};
use rw_bridge::Runtime;
use rw_core::{AppState, Command, Event, TargetId};
use rw_theme::Theme;

use crate::audio::{AudioBuffer, SOUND_BYTE_LIMIT};
use crate::effects::{self, Effect};
use crate::player::Player;
use crate::waveform::Waveform;
use icons::{Icon, Icons};

/// 1rem = 16px。sound-editor.css と実測 DOM の値。
const ROW_HEIGHT: f32 = 46.0;
const NAME_INPUT_X: f32 = 38.58;
const NAME_INPUT_WIDTH: f32 = 139.0;
const NAME_INPUT_Y: f32 = 7.0;
const UNDO_GROUP_X: f32 = 193.58;
const UNDO_FIRST_WIDTH: f32 = 32.19;
const UNDO_SECOND_WIDTH: f32 = 33.19;
const DIVIDER_1_X: f32 = 275.95;
const TOOL_GROUP_X: f32 = 291.95;
const TOOL_BUTTON_WIDTH: f32 = 64.0;
const DIVIDER_2_X: f32 = 500.95;
const EFFECT_WIDTH: f32 = 60.0;
const EFFECT_HEIGHT: f32 = 42.0;
const PLAY_OUTER_WIDTH: f32 = 65.0;

const FONT_TINY: f32 = 10.0;
const FONT_BODY: f32 = 13.6;

const UNDO_STACK_SIZE: usize = 99;
const MAX_RMS: f32 = 1.2;

/// AudioSelector の `selection-background` は `$looks-secondary` を opacity 0.5 で重ねる。
const SELECTION_ALPHA: u8 = 128;

struct UndoItem {
    buffer: AudioBuffer,
    trim_start: Option<f32>,
    trim_end: Option<f32>,
}

struct LoadedSound {
    target: TargetId,
    index: usize,
    name: String,
    buffer: AudioBuffer,
    levels: Vec<f32>,
    waveform: Waveform,
    channels: u32,
    size: usize,
}

impl LoadedSound {
    fn new(target: TargetId, index: usize, name: String, buffer: AudioBuffer, channels: u32, size: usize) -> Self {
        let levels = buffer.chunk_levels(1024);
        let waveform =
            Waveform::from_levels(&levels, crate::waveform::VIEWBOX_WIDTH, crate::waveform::VIEWBOX_HEIGHT);
        Self { target, index, name, buffer, levels, waveform, channels, size }
    }

    fn set_buffer(&mut self, buffer: AudioBuffer) {
        self.levels = buffer.chunk_levels(1024);
        self.waveform =
            Waveform::from_levels(&self.levels, crate::waveform::VIEWBOX_WIDTH, crate::waveform::VIEWBOX_HEIGHT);
        self.size = buffer.wav_byte_len();
        self.buffer = buffer;
    }
}

#[derive(Clone, Debug)]
enum Drag {
    None,
    NewSelection { initial: f32, press_x: f32, press_ms: f64 },
    Handle { side: Side, initial_start: f32, initial_end: f32, press_x: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Start,
    End,
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Play,
    Stop,
    Undo,
    Redo,
    Copy,
    Paste,
    CopyToNew,
    Delete,
    DeleteInverse,
    SelectAll,
    ClearSelection,
    ApplyEffect(Effect),
    Rename,
}

#[derive(Clone, Copy, Debug)]
struct Layout {
    editor: Rect,
    content: Rect,
    row1: Rect,
    name_input: Rect,
    undo_group: Rect,
    divider_1_x: f32,
    tool_group: Rect,
    divider_2_x: f32,
    delete: Rect,
    wave_outer: Rect,
    wave_inner: Rect,
    row3: Rect,
    play: Rect,
    effects: Rect,
    effect_cols: usize,
    info: Rect,
}

impl Layout {
    fn new(editor: Rect) -> Self {
        let content = Rect::from_min_max(editor.min + Vec2::splat(16.0), editor.max - Vec2::splat(16.0));
        let row1 = Rect::from_min_size(content.min, Vec2::new(content.width(), ROW_HEIGHT));
        let name_input = Rect::from_min_size(
            Pos2::new(content.left() + NAME_INPUT_X, row1.top() + NAME_INPUT_Y),
            Vec2::new(NAME_INPUT_WIDTH, 32.0),
        );
        let undo_group = Rect::from_min_size(
            Pos2::new(content.left() + UNDO_GROUP_X, row1.top() + NAME_INPUT_Y),
            Vec2::new(UNDO_FIRST_WIDTH + UNDO_SECOND_WIDTH, 32.0),
        );
        let tool_group = Rect::from_min_size(
            Pos2::new(content.left() + TOOL_GROUP_X, row1.top()),
            Vec2::new(TOOL_BUTTON_WIDTH * 3.0 + 16.0, ROW_HEIGHT),
        );
        let delete = Rect::from_min_size(
            Pos2::new(content.left() + DIVIDER_2_X, row1.top()),
            Vec2::new(TOOL_BUTTON_WIDTH, ROW_HEIGHT),
        );

        let wave_width = content.width();
        let wave_height =
            (wave_width - 2.0) * crate::waveform::VIEWBOX_HEIGHT / crate::waveform::VIEWBOX_WIDTH + 2.0;
        let wave_outer = Rect::from_min_size(
            Pos2::new(content.left(), row1.bottom() + 16.0 + 20.0),
            Vec2::new(wave_width, wave_height),
        );
        let wave_inner = wave_outer.shrink(1.0);

        let effects_width = (content.width() - PLAY_OUTER_WIDTH).max(EFFECT_WIDTH);
        let effect_cols = ((effects_width / EFFECT_WIDTH).floor() as usize).max(1);
        let effect_rows = 10usize.div_ceil(effect_cols);
        let row3_height = (EFFECT_HEIGHT * effect_rows as f32).max(48.0);
        let row3 = Rect::from_min_size(
            Pos2::new(content.left(), wave_outer.bottom() + 20.0 + 16.0),
            Vec2::new(content.width(), row3_height),
        );
        let play =
            Rect::from_center_size(Pos2::new(row3.left() + 24.0, row3.center().y), Vec2::splat(48.0));
        let effects = Rect::from_min_size(
            Pos2::new(row3.left() + PLAY_OUTER_WIDTH, row3.top()),
            Vec2::new(effects_width, EFFECT_HEIGHT * effect_rows as f32),
        );
        let info = Rect::from_min_size(
            Pos2::new(content.left(), row3.bottom() + 16.0),
            Vec2::new(content.width(), 16.0),
        );

        Self {
            editor,
            content,
            row1,
            name_input,
            undo_group,
            divider_1_x: content.left() + DIVIDER_1_X,
            tool_group,
            divider_2_x: content.left() + DIVIDER_2_X,
            delete,
            wave_outer,
            wave_inner,
            row3,
            play,
            effects,
            effect_cols,
            info,
        }
    }

    fn effect_rect(&self, index: usize) -> Rect {
        let col = index % self.effect_cols;
        let row = index / self.effect_cols;
        Rect::from_min_size(
            Pos2::new(
                self.effects.left() + col as f32 * EFFECT_WIDTH,
                self.effects.top() + row as f32 * EFFECT_HEIGHT,
            ),
            Vec2::new(EFFECT_WIDTH, EFFECT_HEIGHT),
        )
    }
}

struct SoundInfo {
    target_id: TargetId,
    index: usize,
    name: String,
    demo: bool,
}

/// エフェクトボタンの並び（sound-editor.jsx と同じ順）。
const EFFECTS: [(Effect, Icon, &str, &str); 10] = [
    (Effect::Faster, Icon::Faster, "gui.soundEditor.faster", "Faster"),
    (Effect::Slower, Icon::Slower, "gui.soundEditor.slower", "Slower"),
    (Effect::Louder, Icon::Louder, "gui.soundEditor.louder", "Louder"),
    (Effect::Softer, Icon::Softer, "gui.soundEditor.softer", "Softer"),
    (Effect::Mute, Icon::Mute, "gui.soundEditor.mute", "Mute"),
    (Effect::FadeIn, Icon::FadeIn, "gui.soundEditor.fadeIn", "Fade in"),
    (Effect::FadeOut, Icon::FadeOut, "gui.soundEditor.fadeOut", "Fade out"),
    (Effect::Reverse, Icon::Reverse, "gui.soundEditor.reverse", "Reverse"),
    (Effect::Robot, Icon::Robot, "gui.soundEditor.robot", "Robot"),
    (Effect::Echo, Icon::Echo, "gui.soundEditor.echo", "Echo"),
];

pub struct Editor {
    icons: Icons,
    selected: usize,
    loaded: Option<LoadedSound>,
    copy_buffer: Option<AudioBuffer>,
    undo_stack: Vec<UndoItem>,
    redo_stack: Vec<UndoItem>,
    trim_start: Option<f32>,
    trim_end: Option<f32>,
    playhead: Option<f32>,
    player: Player,
    drag: Drag,
    name_buffer: String,
    /// 直前に表示していた (target, sound index)。切り替えで undo 等をリセットする。
    last_key: Option<(TargetId, usize)>,
    requested: Option<(TargetId, usize)>,
    demo_enabled: bool,
    name_input_id: Id,
    #[cfg(target_arch = "wasm32")]
    test_load_sound: bool,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            icons: Icons::default(),
            selected: 0,
            loaded: None,
            copy_buffer: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            trim_start: None,
            trim_end: None,
            playhead: None,
            player: Player::default(),
            drag: Drag::None,
            name_buffer: String::new(),
            last_key: None,
            requested: None,
            demo_enabled: demo_enabled_by_env(),
            name_input_id: Id::unique("rw_sound_name_input"),
            #[cfg(target_arch = "wasm32")]
            test_load_sound: false,
        }
    }
}

fn demo_enabled_by_env() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var_os("RW_SOUND_DEMO").is_some_and(|v| !v.is_empty() && v != "0")
    }
    #[cfg(target_arch = "wasm32")]
    {
        false
    }
}

impl Editor {
    /// Load the same sound as the upstream capture, using the normal VM asset path.
    #[cfg(target_arch = "wasm32")]
    pub fn test_state(&mut self, name: &str, state: &AppState, rt: &mut dyn Runtime) {
        self.selected = 0;
        self.last_key = None;
        self.reset_for_sound_change(false);
        self.copy_buffer = None;
        self.test_load_sound =
            matches!(name, "sounds" | "context-sound") || name.starts_with("sounds-hover-");
        if self.test_load_sound {
            let bytes = include_bytes!("../../../../tools/pixeldiff/fixtures/Pixel tone.wav");
            send_json(rt, "addSound", &serde_json::json!([
                {"name": "Pixel tone", "dataFormat": "wav", "bytes": bytes.as_slice()},
                state.editing_target,
            ]));
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn test_ready(&self) -> bool {
        !self.test_load_sound || self.loaded.is_some()
    }

    pub fn selected_index(&self) -> usize {
        self.selected
    }

    /// サウンド一覧から選択が変わったときに呼ぶ。undo/redo・選択範囲をリセットする。
    pub fn set_selected_index(&mut self, index: usize) {
        if index == self.selected {
            return;
        }
        self.selected = index;
        self.reset_for_sound_change(false);
        self.last_key = None;
    }

    /// 選択範囲を設定する（0..1）。`trimEnd > trimStart` に正規化する。
    /// 主にプレビュー・テスト用。UI 上ではマウス操作で設定される。
    pub fn set_trim(&mut self, start: f32, end: f32) {
        let start = start.clamp(0.0, 1.0);
        let end = end.clamp(0.0, 1.0);
        let (start, end) = if end < start { (end, start) } else { (start, end) };
        self.trim_start = Some(start);
        self.trim_end = Some(end);
        self.stop();
    }

    pub fn clear_trim(&mut self) {
        self.trim_start = None;
        self.trim_end = None;
        self.stop();
    }

    pub fn on_event(&mut self, ev: &Event) {
        if let Event::SoundData { target, index, name, samples, rate, channels, size } = ev {
            let matches_current = self.selected == *index
                && self.last_key.as_ref().map(|(id, _)| id == target).unwrap_or(true);
            if !matches_current {
                return;
            }
            let buffer = AudioBuffer::new(samples.clone(), *rate);
            self.loaded =
                Some(LoadedSound::new(target.clone(), *index, name.clone(), buffer, *channels, *size));
            self.player.stop();
            self.playhead = None;
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, state: &mut AppState, rt: &mut dyn Runtime, theme: &Theme) {
        let editor_rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(editor_rect, 0.0, theme.ui_white);

        if self.player.is_playing() {
            self.playhead = self.player.poll();
            if self.player.is_playing() {
                ui.ctx().request_repaint();
            }
        }

        let Some(sound) = self.resolve_sound(state) else {
            self.last_key = None;
            return;
        };
        if sound.index != self.selected {
            self.selected = sound.index;
        }
        let key = (sound.target_id.clone(), sound.index);
        if self.last_key.as_ref() != Some(&key) {
            let keep_loaded =
                self.loaded.as_ref().is_some_and(|l| l.target == key.0 && l.index == key.1);
            self.reset_for_sound_change(keep_loaded);
            self.last_key = Some(key.clone());
            self.name_buffer = sound.name.clone();
        }

        if sound.demo {
            let needs_buffer =
                self.loaded.as_ref().map(|l| l.target != key.0 || l.index != key.1).unwrap_or(true);
            if needs_buffer {
                let buffer = crate::demo::buffer();
                let size = buffer.wav_byte_len();
                self.loaded =
                    Some(LoadedSound::new(key.0.clone(), key.1, sound.name.clone(), buffer, 1, size));
                self.requested = None;
            }
        }

        let loaded_matches =
            self.loaded.as_ref().is_some_and(|l| l.target == key.0 && l.index == key.1);
        if !loaded_matches {
            if !sound.demo && self.requested.as_ref() != Some(&key) {
                send_json(rt, "getSoundBuffer", &serde_json::json!([key.1]));
                self.requested = Some(key.clone());
            }
            return;
        }

        if !self.name_input_focused(ui) && self.name_buffer != sound.name {
            self.name_buffer = sound.name.clone();
        }

        let layout = Layout::new(editor_rect);
        if layout.content.width() < 100.0 || layout.content.height() < 100.0 {
            return;
        }

        let alerts = self.alert_rects(&layout);
        self.handle_pointer(ui, &layout, &alerts);
        let mut actions: Vec<Action> = Vec::new();
        if let Some(action) = self.handle_keyboard(ui, state) {
            actions.push(action);
        }

        let painter = ui.painter().clone();
        // 1 行目: 名前 + undo/redo + ツール
        text::draw(
            &painter,
            Pos2::new(layout.content.left(), layout.row1.center().y),
            Align2::LEFT_CENTER,
            &rw_i18n::t("gui.soundEditor.sound", "Sound"),
            FONT_TINY,
            theme.text_primary,
            true,
        );
        if let Some(action) = self.draw_name_input(ui, &layout, theme) {
            actions.push(action);
        }
        if let Some(action) = self.draw_undo_group(ui, &layout, theme) {
            actions.push(action);
        }
        if let Some(action) = self.draw_tool_group(ui, &layout, theme) {
            actions.push(action);
        }
        if let Some(action) = self.draw_delete_button(ui, &layout, theme) {
            actions.push(action);
        }
        for x in [layout.divider_1_x, layout.divider_2_x] {
            painter.extend(egui::Shape::dashed_line(
                &[Pos2::new(x, layout.row1.top()), Pos2::new(x, layout.row1.bottom())],
                Stroke::new(1.0, theme.ui_black_transparent),
                3.0,
                2.0,
            ));
        }

        // 2 行目: 波形と選択
        self.draw_waveform(ui, &layout, theme);

        // 3 行目: 再生 + エフェクト
        painter.extend(egui::Shape::dashed_line(
            &[
                Pos2::new(layout.row3.left() + 64.0, layout.row3.top()),
                Pos2::new(layout.row3.left() + 64.0, layout.row3.bottom()),
            ],
            Stroke::new(1.0, theme.ui_black_transparent),
            3.0,
            2.0,
        ));
        let playing = self.playhead.is_some() || self.player.is_playing();
        if self.draw_play_button(ui, &layout, theme, playing) {
            actions.push(if playing { Action::Stop } else { Action::Play });
        }
        if let Some(effect) = self.draw_effects(ui, &layout, theme) {
            actions.push(Action::ApplyEffect(effect));
        }

        // 情報行 + 警告
        if let Some(loaded) = self.loaded.as_ref() {
            let duration = loaded.buffer.duration();
            let duration_text =
                format_duration(self.playhead, self.trim_start, self.trim_end, duration);
            text::draw(
                &painter,
                Pos2::new(layout.info.left(), layout.info.center().y),
                Align2::LEFT_CENTER,
                &duration_text,
                FONT_BODY,
                Color32::BLACK,
                true,
            );
            let channels = if loaded.channels == 1 {
                rw_i18n::t("tw.mono", "Mono")
            } else {
                rw_i18n::t("tw.stereo", "Stereo")
            };
            let advanced = format!("{} ({})", channels, format_sound_size(loaded.size));
            text::draw(
                &painter,
                Pos2::new(layout.info.right(), layout.info.center().y),
                Align2::RIGHT_CENTER,
                &advanced,
                FONT_BODY,
                Color32::BLACK,
                false,
            );

            if loaded.size >= SOUND_BYTE_LIMIT && let Some(rect) = alerts.first() {
                paint_alert(
                    &painter,
                    *rect,
                    Color32::from_rgba_unmultiplied(0xFF, 0x77, 0x00, 76),
                    Color32::from_rgb(0xFF, 0x77, 0x00),
                    &rw_i18n::t("tw.tooLarge", "This sound may be too large to upload to Scratch."),
                    theme,
                );
            }
            if loaded.channels != 1 && let Some(rect) = alerts.last() {
                paint_alert(
                    &painter,
                    *rect,
                    Color32::from_rgba_unmultiplied(0x91, 0x91, 0xFF, 76),
                    Color32::from_rgb(0x91, 0x91, 0xFF),
                    &rw_i18n::t(
                        "tw.stereoAlert",
                        "Editing this stereo sound will irreversibly convert it to mono.",
                    ),
                    theme,
                );
            }
        }

        for action in actions {
            self.apply_action(action, state, rt);
        }
    }

    fn alert_rects(&self, layout: &Layout) -> Vec<Rect> {
        let Some(loaded) = self.loaded.as_ref() else { return Vec::new() };
        let mut out = Vec::new();
        let mut y = layout.info.bottom() + 16.0;
        if loaded.size >= SOUND_BYTE_LIMIT {
            out.push(Rect::from_min_size(
                Pos2::new(layout.content.left(), y),
                Vec2::new(layout.content.width(), 34.0),
            ));
            y += 34.0 + 16.0;
        }
        if loaded.channels != 1 {
            out.push(Rect::from_min_size(
                Pos2::new(layout.content.left(), y),
                Vec2::new(layout.content.width(), 34.0),
            ));
        }
        out
    }

    fn name_input_focused(&self, ui: &egui::Ui) -> bool {
        ui.memory(|m| m.has_focus(self.name_input_id))
    }

    fn resolve_sound(&self, state: &AppState) -> Option<SoundInfo> {
        if let Some(target) = state.editing() && !target.sounds.is_empty() {
            let index = self.selected.min(target.sounds.len() - 1);
            let sound = &target.sounds[index];
            return Some(SoundInfo {
                target_id: target.id.clone(),
                index,
                name: sound.name.clone(),
                demo: false,
            });
        }
        if self.demo_enabled {
            let demo = crate::demo::target();
            return Some(SoundInfo {
                target_id: demo.id,
                index: 0,
                name: demo.sounds[0].name.clone(),
                demo: true,
            });
        }
        None
    }

    fn reset_for_sound_change(&mut self, keep_loaded: bool) {
        self.player.stop();
        self.playhead = None;
        self.trim_start = None;
        self.trim_end = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        if !keep_loaded {
            self.loaded = None;
        }
        self.requested = None;
        self.drag = Drag::None;
    }

    fn current_undo_item(&self) -> Option<UndoItem> {
        self.loaded.as_ref().map(|loaded| UndoItem {
            buffer: loaded.buffer.clone(),
            trim_start: self.trim_start,
            trim_end: self.trim_end,
        })
    }

    fn submit_new_samples(
        &mut self,
        samples: Vec<f32>,
        rate: u32,
        skip_undo: bool,
        state: &mut AppState,
        rt: &mut dyn Runtime,
    ) {
        let Some(loaded) = self.loaded.as_ref() else { return };
        let index = loaded.index;
        let target = loaded.target.clone();
        let buffer = AudioBuffer::new(samples, rate).downsample_if_needed();

        if !skip_undo {
            self.redo_stack.clear();
            if self.undo_stack.len() >= UNDO_STACK_SIZE {
                self.undo_stack.remove(0);
            }
            if let Some(item) = self.current_undo_item() {
                self.undo_stack.push(item);
            }
        }
        if let Some(loaded) = self.loaded.as_mut() {
            loaded.set_buffer(buffer);
            // 編集結果はモノラルで書き戻すので、ステレオ警告は消える。
            loaded.channels = 1;
        }
        self.player.stop();
        self.playhead = None;

        let Some(loaded) = self.loaded.as_ref() else { return };
        send_update_sound(rt, index, &loaded.buffer.samples, loaded.buffer.sample_rate);
        self.update_state_metadata(state, &target, index);
    }

    fn update_state_metadata(&self, state: &mut AppState, target: &TargetId, index: usize) {
        let Some(loaded) = self.loaded.as_ref() else { return };
        let sample_count = loaded.buffer.samples.len() as u32;
        let rate = loaded.buffer.sample_rate;
        let name = loaded.name.clone();
        for t in &mut state.targets {
            if &t.id != target {
                continue;
            }
            if let Some(sound) = t.sounds.get_mut(index) {
                sound.sample_count = sample_count;
                sound.rate = rate;
                sound.name = name.clone();
            }
        }
    }

    fn play(&mut self) {
        let Some(loaded) = self.loaded.as_ref() else { return };
        let start = self.trim_start.unwrap_or(0.0);
        let end = self.trim_end.unwrap_or(1.0);
        self.player.play(&loaded.buffer, start, end);
        self.playhead = Some(start);
    }

    fn stop(&mut self) {
        self.player.stop();
        self.playhead = None;
    }

    fn apply_action(&mut self, action: Action, state: &mut AppState, rt: &mut dyn Runtime) {
        match action {
            Action::Play => self.play(),
            Action::Stop => self.stop(),
            Action::Undo => self.undo(state, rt),
            Action::Redo => self.redo(state, rt),
            Action::Copy => self.copy(),
            Action::Paste => self.paste(state, rt),
            Action::CopyToNew => self.copy_to_new(rt),
            Action::Delete => self.delete_selection(false, state, rt),
            Action::DeleteInverse => self.delete_selection(true, state, rt),
            Action::SelectAll => {
                self.trim_start = Some(0.0);
                self.trim_end = Some(1.0);
                self.stop();
            }
            Action::ClearSelection => {
                self.trim_start = None;
                self.trim_end = None;
                self.stop();
            }
            Action::ApplyEffect(effect) => self.apply_effect(effect, state, rt),
            Action::Rename => self.rename(state, rt),
        }
    }

    fn undo(&mut self, state: &mut AppState, rt: &mut dyn Runtime) {
        let Some(item) = self.undo_stack.pop() else { return };
        if let Some(current) = self.current_undo_item() {
            self.redo_stack.push(current);
        }
        self.submit_new_samples(item.buffer.samples.clone(), item.buffer.sample_rate, true, state, rt);
        self.trim_start = item.trim_start;
        self.trim_end = item.trim_end;
        self.play();
    }

    fn redo(&mut self, state: &mut AppState, rt: &mut dyn Runtime) {
        let Some(item) = self.redo_stack.pop() else { return };
        if let Some(current) = self.current_undo_item() {
            self.undo_stack.push(current);
        }
        self.submit_new_samples(item.buffer.samples.clone(), item.buffer.sample_rate, true, state, rt);
        self.trim_start = item.trim_start;
        self.trim_end = item.trim_end;
        self.play();
    }

    fn copy(&mut self) {
        let Some(loaded) = self.loaded.as_ref() else { return };
        let len = loaded.buffer.samples.len();
        let start = slice_index(self.trim_start.unwrap_or(0.0), len);
        let end = slice_index(self.trim_end.unwrap_or(1.0), len);
        let samples = loaded.buffer.samples[start..end.max(start)].to_vec();
        self.copy_buffer = Some(AudioBuffer::new(samples, loaded.buffer.sample_rate));
    }

    fn copy_to_new(&mut self, rt: &mut dyn Runtime) {
        self.copy();
        let Some(copy) = self.copy_buffer.as_ref() else { return };
        let Some(loaded) = self.loaded.as_ref() else { return };
        send_add_sound(rt, &loaded.name, &copy.samples, copy.sample_rate);
    }

    fn paste(&mut self, state: &mut AppState, rt: &mut dyn Runtime) {
        let Some(copy) = self.copy_buffer.clone() else { return };
        let Some(loaded) = self.loaded.as_ref() else { return };
        let current_rate = loaded.buffer.sample_rate;
        let copy = if copy.sample_rate != current_rate {
            let resampled = copy.resample_to(current_rate);
            self.copy_buffer = Some(resampled.clone());
            resampled
        } else {
            copy
        };

        let samples = loaded.buffer.samples.clone();
        let len = samples.len();
        if self.trim_start.is_none() {
            let mut new_samples = samples;
            new_samples.extend_from_slice(&copy.samples);
            self.submit_new_samples(new_samples, current_rate, false, state, rt);
            self.play();
        } else {
            let start_f = self.trim_start.unwrap_or(0.0) as f64 * len as f64;
            let end_f = self.trim_end.unwrap_or(1.0) as f64 * len as f64;
            let start = slice_index_f(start_f, len);
            let end = slice_index_f(end_f, len);
            let mut new_samples = Vec::with_capacity(start + copy.samples.len() + len.saturating_sub(end));
            new_samples.extend_from_slice(&samples[..start]);
            new_samples.extend_from_slice(&copy.samples);
            new_samples.extend_from_slice(&samples[end..]);

            let trim_start_seconds = start_f / current_rate as f64;
            let trim_end_seconds = trim_start_seconds + copy.samples.len() as f64 / copy.sample_rate as f64;
            let new_duration_seconds = new_samples.len() as f64 / copy.sample_rate as f64;
            let adjusted_start =
                if new_duration_seconds > 0.0 { trim_start_seconds / new_duration_seconds } else { 0.0 };
            let adjusted_end =
                if new_duration_seconds > 0.0 { trim_end_seconds / new_duration_seconds } else { 0.0 };
            self.submit_new_samples(new_samples, current_rate, false, state, rt);
            self.trim_start = Some(adjusted_start as f32);
            self.trim_end = Some(adjusted_end as f32);
            self.play();
        }
    }

    fn delete_selection(&mut self, inverse: bool, state: &mut AppState, rt: &mut dyn Runtime) {
        let Some(loaded) = self.loaded.as_ref() else { return };
        let samples = loaded.buffer.samples.clone();
        let rate = loaded.buffer.sample_rate;
        let len = samples.len();
        let start = (self.trim_start.unwrap_or(0.0) as f64 * len as f64).floor().max(0.0) as usize;
        let end = (self.trim_end.unwrap_or(0.0) as f64 * len as f64).floor().max(0.0) as usize;
        let start = start.min(len);
        let end = end.clamp(start, len);

        let new_samples = if inverse {
            let clipped = &samples[start..end];
            if clipped.is_empty() { vec![0.0] } else { clipped.to_vec() }
        } else {
            let mut out = Vec::with_capacity(start + len - end);
            out.extend_from_slice(&samples[..start]);
            out.extend_from_slice(&samples[end..]);
            if out.is_empty() {
                out.push(0.0);
            }
            out
        };
        self.submit_new_samples(new_samples, rate, false, state, rt);
        self.trim_start = None;
        self.trim_end = None;
    }

    fn apply_effect(&mut self, effect: Effect, state: &mut AppState, rt: &mut dyn Runtime) {
        let Some(loaded) = self.loaded.as_ref() else { return };
        let trim_start = self.trim_start.unwrap_or(0.0);
        let trim_end = self.trim_end.unwrap_or(1.0);
        let Some(processed) =
            effects::apply(effect, &loaded.buffer, trim_start as f64, trim_end as f64)
        else {
            return;
        };
        let rate = processed.buffer.sample_rate;
        self.submit_new_samples(processed.buffer.samples, rate, false, state, rt);
        if self.trim_start.is_some() {
            self.trim_start = Some(processed.adjusted_trim_start as f32);
            self.trim_end = Some(processed.adjusted_trim_end as f32);
        }
        self.play();
    }

    fn rename(&mut self, state: &mut AppState, rt: &mut dyn Runtime) {
        let name = self.name_buffer.clone();
        let Some(loaded) = self.loaded.as_ref() else { return };
        let index = loaded.index;
        let unchanged = state
            .editing()
            .and_then(|t| t.sounds.get(index))
            .map(|s| s.name == name)
            .unwrap_or(true);
        if unchanged {
            return;
        }
        send_json(rt, "renameSound", &serde_json::json!([index, name.clone()]));
        if let Some(loaded) = self.loaded.as_mut() {
            loaded.name = name.clone();
        }
        if let Some(target_id) = state.editing_target.clone() {
            for target in &mut state.targets {
                if target.id == target_id && let Some(sound) = target.sounds.get_mut(index) {
                    sound.name = name.clone();
                }
            }
        }
    }

    fn handle_keyboard(&self, ui: &mut egui::Ui, state: &AppState) -> Option<Action> {
        if state.fullscreen || self.name_input_focused(ui) {
            return None;
        }
        let modifiers = ui.input(|i| i.modifiers);
        let command = modifiers.command || modifiers.ctrl;
        let shift = modifiers.shift;
        let mut action = None;

        if ui.input(|i| i.key_pressed(egui::Key::Space)) {
            action = Some(if self.playhead.is_some() || self.player.is_playing() {
                Action::Stop
            } else {
                Action::Play
            });
        }
        if ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)) {
            action = Some(if shift { Action::DeleteInverse } else { Action::Delete });
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            action = Some(Action::ClearSelection);
        }
        if command {
            if shift && ui.input(|i| i.key_pressed(egui::Key::Z)) {
                if !self.redo_stack.is_empty() {
                    action = Some(Action::Redo);
                }
            } else if ui.input(|i| i.key_pressed(egui::Key::Z)) {
                if !self.undo_stack.is_empty() {
                    action = Some(Action::Undo);
                }
            } else if ui.input(|i| i.key_pressed(egui::Key::C)) {
                action = Some(Action::Copy);
            } else if ui.input(|i| i.key_pressed(egui::Key::V)) {
                action = Some(Action::Paste);
            } else if ui.input(|i| i.key_pressed(egui::Key::A)) {
                action = Some(Action::SelectAll);
            }
        }
        action
    }

    fn handle_pointer(&mut self, ui: &mut egui::Ui, layout: &Layout, alerts: &[Rect]) {
        let (pressed, released, down, pointer) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.primary_down(),
                i.pointer.interact_pos(),
            )
        });
        let inner = layout.wave_inner;

        if pressed && let Some(pos) = pointer {
            if layout.editor.contains(pos) && !layout.name_input.contains(pos) {
                ui.memory_mut(|m| m.surrender_focus(self.name_input_id));
                self.name_buffer = self.name_buffer.trim_end().to_string();
            }
            if let Some(side) = self.handle_hit(inner, pos) {
                self.drag = Drag::Handle {
                    side,
                    initial_start: self.trim_start.unwrap_or(0.0),
                    initial_end: self.trim_end.unwrap_or(1.0),
                    press_x: pos.x,
                };
            } else if inner.contains(pos) {
                self.stop();
                let initial = ((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0);
                self.trim_start = Some(initial);
                self.trim_end = Some(initial);
                self.drag = Drag::NewSelection { initial, press_x: pos.x, press_ms: now_ms() };
            } else if is_container_click(layout, alerts, pos) {
                if self.trim_start.is_some() {
                    self.trim_start = None;
                    self.trim_end = None;
                }
                self.stop();
            }
        }

        if down && let Some(pos) = pointer {
            let width = inner.width().max(1.0);
            match self.drag {
                Drag::NewSelection { initial, press_x, .. } => {
                    let delta = (pos.x - press_x) / width;
                    let (start, end) = drag_new_selection(initial, delta);
                    self.trim_start = Some(start);
                    self.trim_end = Some(end);
                }
                Drag::Handle { side, initial_start, initial_end, press_x } => {
                    let delta = (pos.x - press_x) / width;
                    let (start, end) = match side {
                        Side::Start => drag_start_handle(initial_start, initial_end, delta),
                        Side::End => drag_end_handle(initial_start, initial_end, delta),
                    };
                    self.trim_start = Some(start);
                    self.trim_end = Some(end);
                }
                Drag::None => {}
            }
        }

        if released {
            if let Drag::NewSelection { press_ms, .. } = self.drag {
                let too_fast = (now_ms() - press_ms) < 500.0;
                let too_short =
                    (self.trim_end.unwrap_or(0.0) - self.trim_start.unwrap_or(0.0)) < 0.01;
                if too_fast && too_short {
                    self.trim_start = None;
                    self.trim_end = None;
                }
                self.stop();
            } else if let Drag::Handle { .. } = self.drag {
                self.stop();
            }
            self.drag = Drag::None;
        }

        if let Some(pos) = pointer
            && (inner.contains(pos) || self.handle_hit(inner, pos).is_some())
        {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
    }

    fn handle_hit(&self, inner: Rect, pos: Pos2) -> Option<Side> {
        let (Some(start), Some(end)) = (self.trim_start, self.trim_end) else { return None };
        let x0 = inner.left() + start * inner.width();
        let x1 = inner.left() + end * inner.width();
        let top = inner.top() - 26.0;
        let bottom = inner.bottom() - 4.0;
        let left_line =
            Rect::from_min_max(Pos2::new(x0 - 1.0, inner.top()), Pos2::new(x0 + 1.0, inner.bottom()));
        let right_line =
            Rect::from_min_max(Pos2::new(x1 - 1.0, inner.top()), Pos2::new(x1 + 1.0, inner.bottom()));
        let left_top = Rect::from_min_size(Pos2::new(x0 - 30.0, top), Vec2::splat(30.0));
        let left_bottom = Rect::from_min_size(Pos2::new(x0 - 30.0, bottom), Vec2::splat(30.0));
        let right_top = Rect::from_min_size(Pos2::new(x1, top), Vec2::splat(30.0));
        let right_bottom = Rect::from_min_size(Pos2::new(x1, bottom), Vec2::splat(30.0));
        if left_line.contains(pos) || left_top.contains(pos) || left_bottom.contains(pos) {
            Some(Side::Start)
        } else if right_line.contains(pos) || right_top.contains(pos) || right_bottom.contains(pos) {
            Some(Side::End)
        } else {
            None
        }
    }

    fn draw_name_input(&mut self, ui: &mut egui::Ui, layout: &Layout, theme: &Theme) -> Option<Action> {
        let rect = layout.name_input;
        let focused = self.name_input_focused(ui);
        let hovered = ui.rect_contains_pointer(rect);
        let border = if focused || hovered { theme.looks_secondary } else { theme.ui_black_transparent };
        let painter = ui.painter().clone();
        if focused {
            painter.rect(
                rect.expand(4.0),
                CornerRadius::same(20),
                theme.looks_transparent,
                Stroke::NONE,
                StrokeKind::Inside,
            );
        }
        painter.rect(
            rect,
            CornerRadius::same(16),
            theme.ui_white,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );

        let inner = rect.shrink(1.0);
        let response = ui.put(
            inner,
            egui::TextEdit::singleline(&mut self.name_buffer)
                .id(self.name_input_id)
                .font(FontId::proportional(FONT_TINY))
                .text_color(theme.text_primary)
                .frame(egui::Frame::NONE)
                .margin(Margin::symmetric(11, 0))
                .align(Align2::LEFT_CENTER)
                .min_size(inner.size())
                .desired_width(inner.width()),
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Text);
        }
        let enter = response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if enter {
            response.surrender_focus();
        }
        if enter || response.lost_focus() {
            return Some(Action::Rename);
        }
        None
    }

    fn draw_undo_group(&mut self, ui: &mut egui::Ui, layout: &Layout, theme: &Theme) -> Option<Action> {
        let rect = layout.undo_group;
        let first = Rect::from_min_size(rect.min, Vec2::new(UNDO_FIRST_WIDTH, rect.height()));
        let second = Rect::from_min_size(
            Pos2::new(rect.left() + UNDO_FIRST_WIDTH, rect.top()),
            Vec2::new(UNDO_SECOND_WIDTH, rect.height()),
        );
        let can_undo = !self.undo_stack.is_empty();
        let can_redo = !self.redo_stack.is_empty();
        let mut r1 =
            ui.interact(first, Id::unique("rw_sound_undo"), if can_undo { Sense::click() } else { Sense::hover() });
        let mut r2 =
            ui.interact(second, Id::unique("rw_sound_redo"), if can_redo { Sense::click() } else { Sense::hover() });
        if can_undo {
            r1 = r1
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(rw_i18n::t("gui.soundEditor.undo", "Undo"));
        }
        if can_redo {
            r2 = r2
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(rw_i18n::t("gui.soundEditor.redo", "Redo"));
        }

        let painter = ui.painter().clone();
        if can_undo && r1.is_pointer_button_down_on() {
            painter.rect(
                first,
                CornerRadius { nw: 8, ne: 0, sw: 0, se: 8 },
                theme.looks_transparent,
                Stroke::NONE,
                StrokeKind::Inside,
            );
        }
        if can_redo && r2.is_pointer_button_down_on() {
            painter.rect(
                second,
                CornerRadius { nw: 0, ne: 8, sw: 8, se: 0 },
                theme.looks_transparent,
                Stroke::NONE,
                StrokeKind::Inside,
            );
        }
        painter.rect(
            rect,
            CornerRadius::same(8),
            Color32::TRANSPARENT,
            Stroke::new(1.0, theme.ui_black_transparent),
            StrokeKind::Inside,
        );
        painter.line_segment(
            [
                Pos2::new(rect.left() + UNDO_FIRST_WIDTH, rect.top() + 1.0),
                Pos2::new(rect.left() + UNDO_FIRST_WIDTH, rect.bottom() - 1.0),
            ],
            Stroke::new(1.0, theme.ui_black_transparent),
        );
        self.icons.paint(
            ui,
            Icon::Undo,
            Rect::from_center_size(
                Pos2::new(rect.left() + 6.59 + 10.0, rect.top() + 6.59 + 9.405),
                Vec2::splat(18.81),
            ),
            theme.looks_secondary,
            if can_undo { 1.0 } else { 0.25 },
            false,
            false,
        );
        self.icons.paint(
            ui,
            Icon::Redo,
            Rect::from_center_size(
                Pos2::new(rect.left() + UNDO_FIRST_WIDTH + 6.59 + 10.0, rect.top() + 6.59 + 9.405),
                Vec2::splat(18.81),
            ),
            theme.looks_secondary,
            if can_redo { 1.0 } else { 0.25 },
            false,
            false,
        );

        if r1.clicked() {
            Some(Action::Undo)
        } else if r2.clicked() {
            Some(Action::Redo)
        } else {
            None
        }
    }

    fn draw_tool_group(&mut self, ui: &mut egui::Ui, layout: &Layout, theme: &Theme) -> Option<Action> {
        let buttons = [
            (Icon::Copy, "gui.soundEditor.copy", "Copy", true, Action::Copy),
            (Icon::Paste, "gui.soundEditor.paste", "Paste", self.copy_buffer.is_some(), Action::Paste),
            (
                Icon::CopyToNew,
                "gui.soundEditor.copyToNew",
                "Copy to New",
                true,
                Action::CopyToNew,
            ),
        ];
        let mut action = None;
        for (i, (icon, id, default, enabled, act)) in buttons.into_iter().enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(layout.tool_group.left() + i as f32 * TOOL_BUTTON_WIDTH, layout.tool_group.top()),
                Vec2::new(TOOL_BUTTON_WIDTH, ROW_HEIGHT),
            );
            if draw_tool_button(
                &mut self.icons,
                ui,
                rect,
                icon,
                &rw_i18n::t(id, default),
                enabled,
                Id::unique(("rw_sound_tool", i)),
                theme,
            ) {
                action = action.or(Some(act));
            }
        }
        action
    }

    fn draw_delete_button(&mut self, ui: &mut egui::Ui, layout: &Layout, theme: &Theme) -> Option<Action> {
        let enabled = self.trim_start.is_some();
        if draw_tool_button(
            &mut self.icons,
            ui,
            layout.delete,
            Icon::Delete,
            &rw_i18n::t("gui.soundEditor.delete", "Delete"),
            enabled,
            Id::unique("rw_sound_delete"),
            theme,
        ) {
            Some(Action::Delete)
        } else {
            None
        }
    }

    fn draw_play_button(&mut self, ui: &mut egui::Ui, layout: &Layout, theme: &Theme, playing: bool) -> bool {
        let rect = layout.play;
        let response = ui.interact(rect, Id::unique("rw_sound_play"), Sense::click());
        let title = if playing {
            rw_i18n::t("gui.soundEditor.stop", "Stop")
        } else {
            rw_i18n::t("gui.soundEditor.play", "Play")
        };
        let response = response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(title);
        let painter = ui.painter().clone();
        painter.circle_filled(rect.center(), 24.0, theme.looks_secondary);
        let icon = if playing { Icon::Stop } else { Icon::Play };
        let icon_rect = if playing {
            Rect::from_center_size(rect.center(), Vec2::splat(24.0))
        } else {
            Rect::from_center_size(rect.center(), Vec2::new(22.61, 24.0))
        };
        self.icons.paint(ui, icon, icon_rect, theme.looks_secondary, 1.0, false, false);
        response.clicked()
    }

    fn draw_effects(&mut self, ui: &mut egui::Ui, layout: &Layout, theme: &Theme) -> Option<Effect> {
        let loud = self.too_loud();
        let mut action = None;
        for (i, (effect, icon, id, default)) in EFFECTS.iter().enumerate() {
            let enabled = !(*effect == Effect::Louder && loud);
            let rect = layout.effect_rect(i);
            if draw_effect_button(
                &mut self.icons,
                ui,
                rect,
                *icon,
                &rw_i18n::t(id, default),
                enabled,
                Id::unique(("rw_sound_effect", i)),
                theme,
            ) {
                action = action.or(Some(*effect));
            }
        }
        action
    }

    fn too_loud(&self) -> bool {
        let Some(loaded) = self.loaded.as_ref() else { return false };
        too_loud(&loaded.levels, self.trim_start, self.trim_end)
    }

    fn draw_waveform(&mut self, ui: &mut egui::Ui, layout: &Layout, theme: &Theme) {
        let painter = ui.painter().clone();
        let wave_bg = Color32::from_rgba_unmultiplied(0xCF, 0x63, 0xCF, 38);
        painter.rect(
            layout.wave_outer,
            CornerRadius::same(5),
            wave_bg,
            Stroke::new(1.0, theme.ui_black_transparent),
            StrokeKind::Inside,
        );
        if let Some(loaded) = self.loaded.as_ref() {
            let clipped = painter.with_clip_rect(layout.wave_inner);
            loaded.waveform.paint(&clipped, layout.wave_inner);
        }

        if let (Some(start), Some(end)) = (self.trim_start, self.trim_end) {
            let inner = layout.wave_inner;
            let x0 = inner.left() + start * inner.width();
            let x1 = inner.left() + end * inner.width();
            let selection = Color32::from_rgba_unmultiplied(
                theme.looks_secondary.r(),
                theme.looks_secondary.g(),
                theme.looks_secondary.b(),
                SELECTION_ALPHA,
            );
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(x0, inner.top()), Pos2::new(x1, inner.bottom())),
                0.0,
                selection,
            );
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(x0 - 1.0, inner.top()), Pos2::new(x0 + 1.0, inner.bottom())),
                0.0,
                theme.looks_secondary,
            );
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(x1 - 1.0, inner.top()), Pos2::new(x1 + 1.0, inner.bottom())),
                0.0,
                theme.looks_secondary,
            );

            // SelectionHandle: 上は scaleY(-1)、右側は親の scaleX(-1) も受ける。
            let top_y = inner.top() - 26.0;
            let bottom_y = inner.bottom() - 4.0;
            let accent = theme.looks_secondary;
            self.icons.paint(
                ui,
                Icon::Handle,
                Rect::from_min_size(Pos2::new(x0 - 25.5, top_y), Vec2::splat(30.0)),
                accent,
                1.0,
                false,
                true,
            );
            self.icons.paint(
                ui,
                Icon::Handle,
                Rect::from_min_size(Pos2::new(x0 - 25.5, bottom_y), Vec2::splat(30.0)),
                accent,
                1.0,
                false,
                false,
            );
            self.icons.paint(
                ui,
                Icon::Handle,
                Rect::from_min_size(Pos2::new(x1 - 4.5, top_y), Vec2::splat(30.0)),
                accent,
                1.0,
                true,
                true,
            );
            self.icons.paint(
                ui,
                Icon::Handle,
                Rect::from_min_size(Pos2::new(x1 - 4.5, bottom_y), Vec2::splat(30.0)),
                accent,
                1.0,
                true,
                false,
            );
        }

        if let Some(playhead) = self.playhead {
            let inner = layout.wave_inner;
            let x = inner.left() + playhead.clamp(0.0, 1.0) * inner.width();
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(x, inner.top()), Pos2::new(x + 1.0, inner.bottom())),
                0.0,
                theme.looks_secondary,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_tool_button(
    icons: &mut Icons,
    ui: &egui::Ui,
    rect: Rect,
    icon: Icon,
    title: &str,
    enabled: bool,
    id: Id,
    theme: &Theme,
) -> bool {
    let mut response =
        ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    if enabled {
        response = response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(title);
    }
    let painter = ui.painter();
    if enabled && response.is_pointer_button_down_on() {
        painter.rect(
            rect,
            CornerRadius::same(8),
            theme.looks_light_transparent,
            Stroke::NONE,
            StrokeKind::Inside,
        );
    }
    let opacity = if enabled { 1.0 } else { 0.5 };
    // img の CSS は 64x24 だが、SVG は preserveAspectRatio=xMidYMid meet なので
    // 内容は 24x24 で中央に描かれる（ブラウザと同じ）。
    icons.paint(
        ui,
        icon,
        Rect::from_center_size(
            Pos2::new(rect.center().x, rect.top() + 16.0),
            Vec2::splat(24.0),
        ),
        theme.looks_secondary,
        opacity,
        false,
        false,
    );
    text::draw(
        painter,
        Pos2::new(rect.center().x, rect.top() + 36.0),
        Align2::CENTER_CENTER,
        title,
        FONT_TINY,
        theme.text_primary.gamma_multiply(opacity),
        false,
    );
    enabled && response.clicked()
}

#[allow(clippy::too_many_arguments)]
fn draw_effect_button(
    icons: &mut Icons,
    ui: &egui::Ui,
    rect: Rect,
    icon: Icon,
    title: &str,
    enabled: bool,
    id: Id,
    theme: &Theme,
) -> bool {
    let mut response =
        ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    if enabled {
        response = response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(title);
    }
    let painter = ui.painter();
    if enabled && response.is_pointer_button_down_on() {
        painter.rect(
            rect,
            CornerRadius::same(8),
            theme.looks_light_transparent,
            Stroke::NONE,
            StrokeKind::Inside,
        );
    }
    let opacity = if enabled { 1.0 } else { 0.5 };
    icons.paint(
        ui,
        icon,
        Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 14.0), Vec2::splat(20.0)),
        theme.looks_secondary,
        opacity,
        false,
        false,
    );
    text::draw(
        painter,
        Pos2::new(rect.center().x, rect.top() + 32.0),
        Align2::CENTER_CENTER,
        title,
        FONT_TINY,
        theme.text_primary.gamma_multiply(opacity),
        false,
    );
    enabled && response.clicked()
}

fn paint_alert(
    painter: &egui::Painter,
    rect: Rect,
    fill: Color32,
    border: Color32,
    message: &str,
    _theme: &Theme,
) {
    painter.rect(
        rect,
        CornerRadius::same(5),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    text::draw(
        painter,
        Pos2::new(rect.left() + 9.0, rect.center().y),
        Align2::LEFT_CENTER,
        message,
        FONT_BODY,
        Color32::BLACK,
        false,
    );
}

fn is_container_click(layout: &Layout, alerts: &[Rect], pos: Pos2) -> bool {
    if !layout.editor.contains(pos) {
        return false;
    }
    let wave_row = Rect::from_min_max(
        Pos2::new(layout.content.left(), layout.wave_outer.top() - 20.0),
        Pos2::new(layout.content.right(), layout.wave_outer.bottom() + 20.0),
    );
    let mut children = vec![layout.row1, wave_row, layout.row3, layout.info];
    children.extend_from_slice(alerts);
    !children.iter().any(|r| r.contains(pos))
}

fn drag_new_selection(initial: f32, delta: f32) -> (f32, f32) {
    let new_trim = (initial + delta).clamp(0.0, 1.0);
    if new_trim < initial { (new_trim, initial) } else { (initial, new_trim) }
}

fn drag_start_handle(initial_start: f32, initial_end: f32, delta: f32) -> (f32, f32) {
    let new_trim = (initial_start + delta).clamp(0.0, 1.0);
    if new_trim > initial_end { (initial_end, new_trim) } else { (new_trim, initial_end) }
}

fn drag_end_handle(initial_start: f32, initial_end: f32, delta: f32) -> (f32, f32) {
    let new_trim = (initial_end + delta).clamp(0.0, 1.0);
    if new_trim < initial_start { (new_trim, initial_start) } else { (initial_start, new_trim) }
}

/// `formatTime`。
fn format_time(seconds: f64) -> String {
    let minutes = (seconds / 60.0).floor();
    let seconds = seconds % 60.0;
    format!("{:02}:{:05.2}", minutes as i64, seconds)
}

/// `formatDuration`。
fn format_duration(
    playhead: Option<f32>,
    trim_start: Option<f32>,
    trim_end: Option<f32>,
    duration: f64,
) -> String {
    let trim_start = trim_start.unwrap_or(0.0);
    let trim_end = trim_end.unwrap_or(1.0);
    let playhead = playhead.unwrap_or(trim_start);
    let size = {
        let size = trim_end - trim_start;
        if size == 0.0 { 1.0 } else { size }
    };
    let trim_duration = size as f64 * duration;
    let progress = (playhead - trim_start) / size;
    let current = progress as f64 * trim_duration;
    format!("{} / {}", format_time(current), format_time(trim_duration))
}

/// `formatSoundSize`。
fn format_sound_size(bytes: usize) -> String {
    if bytes > 1000 * 1000 {
        format!("{:.2}MB", bytes as f64 / 1000.0 / 1000.0)
    } else {
        format!("{:.2}KB", bytes as f64 / 1000.0)
    }
}

/// `tooLoud`。選択チャンクの最大 RMS が 1.2 を超えるか。
fn too_loud(levels: &[f32], trim_start: Option<f32>, trim_end: Option<f32>) -> bool {
    let num_chunks = levels.len();
    if num_chunks == 0 {
        return false;
    }
    let start = trim_start.map(|t| (t * num_chunks as f32).floor() as usize).unwrap_or(0).min(num_chunks);
    let end = trim_end
        .map(|t| (t * num_chunks as f32).ceil() as usize)
        .unwrap_or(num_chunks - 1)
        .min(num_chunks);
    if start >= end {
        return false;
    }
    levels[start..end].iter().copied().fold(0.0, f32::max) > MAX_RMS
}

fn slice_index(trim: f32, len: usize) -> usize {
    ((trim as f64 * len as f64) as usize).min(len)
}

fn slice_index_f(value: f64, len: usize) -> usize {
    if value.is_nan() || value <= 0.0 {
        0
    } else if value >= len as f64 {
        len
    } else {
        value as usize
    }
}

fn now_ms() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
    }
}

fn send_json(rt: &mut dyn Runtime, method: &str, args: &serde_json::Value) {
    rt.send(Command::Raw { method: method.to_string(), args_json: args.to_string() });
}

fn send_update_sound(rt: &mut dyn Runtime, index: usize, samples: &[f32], rate: u32) {
    #[derive(serde::Serialize)]
    struct Args<'a> {
        index: usize,
        samples: &'a [f32],
        #[serde(rename = "sampleRate")]
        sample_rate: u32,
    }
    let args = Args { index, samples, sample_rate: rate };
    if let Ok(args_json) = serde_json::to_string(&args) {
        rt.send(Command::Raw { method: "updateSoundBuffer".to_string(), args_json });
    }
}

fn send_add_sound(rt: &mut dyn Runtime, name: &str, samples: &[f32], rate: u32) {
    #[derive(serde::Serialize)]
    struct Args<'a> {
        name: &'a str,
        samples: &'a [f32],
        #[serde(rename = "sampleRate")]
        sample_rate: u32,
    }
    let args = Args { name, samples, sample_rate: rate };
    if let Ok(args_json) = serde_json::to_string(&args) {
        rt.send(Command::Raw { method: "addSound".to_string(), args_json });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rw_core::{Sound, Target};

    struct Recorder {
        commands: Vec<Command>,
    }

    impl Runtime for Recorder {
        fn send(&mut self, cmd: Command) {
            self.commands.push(cmd);
        }
        fn poll(&mut self) -> Vec<Event> {
            Vec::new()
        }
        fn set_stage_rect(&mut self, _rect: Option<[f32; 4]>) {}
    }

    fn setup() -> (Editor, AppState, Recorder) {
        let target = Target {
            id: "t1".into(),
            name: "Sprite1".into(),
            sounds: vec![Sound {
                name: "tone".into(),
                asset_id: "asset".into(),
                data_format: "wav".into(),
                rate: 6,
                sample_count: 6,
            }],
            ..Default::default()
        };
        let state = AppState {
            editing_target: Some("t1".into()),
            targets: vec![target],
            ..Default::default()
        };
        let mut editor = Editor { demo_enabled: false, ..Default::default() };
        editor.on_event(&Event::SoundData {
            target: "t1".into(),
            index: 0,
            name: "tone".into(),
            samples: vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
            rate: 6,
            channels: 1,
            size: 56,
        });
        (editor, state, Recorder { commands: Vec::new() })
    }

    fn raw_commands(recorder: &Recorder) -> Vec<(&str, &str)> {
        recorder
            .commands
            .iter()
            .filter_map(|c| match c {
                Command::Raw { method, args_json } => Some((method.as_str(), args_json.as_str())),
                _ => None,
            })
            .collect()
    }

    fn samples(editor: &Editor) -> Vec<f32> {
        editor.loaded.as_ref().unwrap().buffer.samples.clone()
    }

    #[test]
    fn delete_selection_and_undo_round_trip() {
        let (mut editor, mut state, mut rt) = setup();
        editor.set_trim(2.0 / 6.0, 4.0 / 6.0);
        editor.delete_selection(false, &mut state, &mut rt);
        assert_eq!(samples(&editor), vec![1.0, 2.0, 5.0, 6.0]);
        assert_eq!(editor.undo_stack.len(), 1);
        assert_eq!(raw_commands(&rt)[0].0, "updateSoundBuffer");

        editor.undo(&mut state, &mut rt);
        assert_eq!(samples(&editor), vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!(editor.redo_stack.len(), 1);
        assert_eq!(editor.trim_start, Some(2.0 / 6.0));

        editor.redo(&mut state, &mut rt);
        assert_eq!(samples(&editor), vec![1.0, 2.0, 5.0, 6.0]);
    }

    #[test]
    fn delete_inverse_keeps_selection_only() {
        let (mut editor, mut state, mut rt) = setup();
        editor.set_trim(2.0 / 6.0, 4.0 / 6.0);
        editor.delete_selection(true, &mut state, &mut rt);
        assert_eq!(samples(&editor), vec![3.0, 4.0]);
        assert_eq!(editor.trim_start, None);
    }

    #[test]
    fn copy_and_paste_appends_without_selection() {
        let (mut editor, mut state, mut rt) = setup();
        editor.set_trim(0.5, 1.0);
        editor.copy();
        assert_eq!(editor.copy_buffer.as_ref().unwrap().samples, vec![4.0, 5.0, 6.0]);
        editor.clear_trim();
        editor.paste(&mut state, &mut rt);
        assert_eq!(samples(&editor), vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 4.0, 5.0, 6.0]);
    }

    #[test]
    fn paste_replaces_selection_and_adjusts_trim() {
        let (mut editor, mut state, mut rt) = setup();
        editor.set_trim(0.5, 1.0);
        editor.copy();
        editor.set_trim(0.0, 2.0 / 6.0);
        editor.paste(&mut state, &mut rt);
        // [] + [4,5,6] + [3,4,5,6]
        assert_eq!(samples(&editor), vec![4.0, 5.0, 6.0, 3.0, 4.0, 5.0, 6.0]);
        let start = editor.trim_start.unwrap();
        let end = editor.trim_end.unwrap();
        assert!((start - 0.0).abs() < 1e-6);
        // (3 / 6) / (7 / 6) = 3/7
        assert!((end - 3.0 / 7.0).abs() < 1e-5, "{end}");
    }

    #[test]
    fn reverse_effect_adjusts_trim_and_keeps_stack() {
        let (mut editor, mut state, mut rt) = setup();
        editor.set_trim(1.0 / 6.0, 4.0 / 6.0);
        editor.apply_effect(Effect::Reverse, &mut state, &mut rt);
        assert_eq!(samples(&editor), vec![1.0, 4.0, 3.0, 2.0, 5.0, 6.0]);
        assert_eq!(editor.undo_stack.len(), 1);
        assert!((editor.trim_start.unwrap() - 1.0 / 6.0).abs() < 1e-6);
        assert!((editor.trim_end.unwrap() - 4.0 / 6.0).abs() < 1e-6);
    }

    #[test]
    fn rename_sends_command_and_updates_metadata() {
        let (mut editor, mut state, mut rt) = setup();
        editor.name_buffer = "new name".into();
        editor.rename(&mut state, &mut rt);
        let commands = raw_commands(&rt);
        assert_eq!(commands[0].0, "renameSound");
        assert_eq!(commands[0].1, r#"[0,"new name"]"#);
        assert_eq!(state.targets[0].sounds[0].name, "new name");
        assert_eq!(editor.loaded.as_ref().unwrap().name, "new name");
    }

    #[test]
    fn copy_to_new_sends_samples() {
        let (mut editor, _state, mut rt) = setup();
        editor.set_trim(0.0, 0.5);
        editor.copy_to_new(&mut rt);
        let commands = raw_commands(&rt);
        assert_eq!(commands[0].0, "addSound");
        let args: serde_json::Value = serde_json::from_str(commands[0].1).unwrap();
        assert_eq!(args["name"], "tone");
        assert_eq!(args["sampleRate"], 6);
        assert_eq!(args["samples"], serde_json::json!([1.0, 2.0, 3.0]));
    }

    #[test]
    fn show_requests_samples_for_selected_sound() {
        let target = Target {
            id: "t1".into(),
            name: "Sprite1".into(),
            sounds: vec![Sound {
                name: "tone".into(),
                asset_id: "asset".into(),
                data_format: "wav".into(),
                rate: 44_100,
                sample_count: 44_100,
            }],
            ..Default::default()
        };
        let mut state = AppState {
            editing_target: Some("t1".into()),
            targets: vec![target],
            ..Default::default()
        };
        let mut editor = Editor { demo_enabled: false, ..Default::default() };
        let mut rt = Recorder { commands: Vec::new() };
        let theme = Theme::default();
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                editor.show(ui, &mut state, &mut rt, &theme);
            });
        });
        output.textures_delta.clear();
        let commands = raw_commands(&rt);
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].0, "getSoundBuffer");
        assert_eq!(commands[0].1, "[0]");
    }

    #[test]
    fn show_renders_headlessly_with_selection() {
        let (mut editor, mut state, mut rt) = setup();
        editor.set_trim(0.2, 0.5);
        let theme = Theme::default();
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    editor.show(ui, &mut state, &mut rt, &theme);
                });
            });
            output.textures_delta.clear();
        }
        assert!(editor.loaded.is_some());
    }

    #[test]
    fn format_time_matches_javascript() {
        assert_eq!(format_time(0.0), "00:00.00");
        assert_eq!(format_time(1.0), "00:01.00");
        assert_eq!(format_time(61.234), "01:01.23");
        assert_eq!(format_time(59.999), "00:60.00");
        assert_eq!(format_time(3600.0), "60:00.00");
    }

    #[test]
    fn format_duration_uses_selection() {
        assert_eq!(format_duration(Some(0.5), None, None, 2.0), "00:01.00 / 00:02.00");
        assert_eq!(format_duration(Some(0.75), Some(0.5), Some(1.0), 2.0), "00:00.50 / 00:01.00");
        // playhead null -> trim start
        assert_eq!(format_duration(None, Some(0.5), Some(1.0), 2.0), "00:00.00 / 00:01.00");
        // zero-length selection behaves as the whole sound
        assert_eq!(format_duration(None, Some(0.4), Some(0.4), 2.0), "00:00.00 / 00:02.00");
    }

    #[test]
    fn format_sound_size_matches_javascript() {
        assert_eq!(format_sound_size(88_244), "88.24KB");
        assert_eq!(format_sound_size(1_000_000), "1000.00KB");
        assert_eq!(format_sound_size(1_500_000), "1.50MB");
    }

    #[test]
    fn too_loud_uses_selected_chunks() {
        let levels = vec![0.5, 1.3, 0.4, 1.4];
        assert!(too_loud(&levels, None, None));
        assert!(!too_loud(&levels, Some(0.0), Some(0.25)));
        assert!(too_loud(&levels, Some(0.75), Some(1.0)));
    }

    #[test]
    fn drag_helpers_match_audio_selector() {
        let close = |a: (f32, f32), b: (f32, f32)| {
            (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
        };
        assert!(close(drag_new_selection(0.5, 0.1), (0.5, 0.6)));
        assert!(close(drag_new_selection(0.5, -0.1), (0.4, 0.5)));
        assert!(close(drag_start_handle(0.3, 0.6, 0.5), (0.6, 0.8)));
        assert!(close(drag_start_handle(0.3, 0.6, -0.1), (0.2, 0.6)));
        assert!(close(drag_end_handle(0.3, 0.6, -0.5), (0.1, 0.3)));
        assert!(close(drag_end_handle(0.3, 0.6, 0.1), (0.3, 0.7)));
    }
}
