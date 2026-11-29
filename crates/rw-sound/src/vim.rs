//! Vim-style keyboard control for the sound editor (TurboWarp `sound-editor` / `audio-selector`).
//!
//! This module is compiled as `crate::editor::vim` (through `#[path]` in `editor/mod.rs`) so it
//! can reach the private editor state without widening the public struct. [`Editor::vim_input`]
//! drains the keys captured by `rw_vim` when the active scope is [`rw_vim::Scope::Sound`],
//! [`Editor::vim_focus`] registers the waveform and every toolbar button in the shared focus
//! graph, and [`vim_help`] is the surface-local `:help` table.
//!
//! Nothing here runs unless Vim is enabled and the sound scope is active. The default editor
//! (Vim off) keeps the same layout, pixels, mouse handling and shortcuts.

use egui::{Context, Key, Rect};
use rw_bridge::Runtime;
use rw_core::{AppState, ModalKind};
use rw_theme::Theme;
use rw_vim::{Direction, FocusId, FocusKind, FocusNode, Mode, Scope, VimKey, VimState};

use super::{EFFECTS, Editor, LoadedSound, format_time, send_json};
use crate::audio::AudioBuffer;
use crate::effects::Effect;
use crate::waveform::{VIEWBOX_HEIGHT, VIEWBOX_WIDTH, Waveform};

/// Highest zoom. One pixel of the 600px viewBox then covers a fraction of a sample.
const MAX_ZOOM: f64 = 512.0;
/// Normalised width of the visible waveform used when no layout has been measured yet.
const DEFAULT_WAVE_WIDTH: f32 = 598.0;

/// The last edit, replayed by `.`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    Delete,
    Crop,
    Silence,
    Paste,
    Effect(Effect),
}

/// Per-editor Vim state: waveform cursor, visual anchor, viewport and loop playback.
#[derive(Clone, Debug)]
pub(super) struct SoundVim {
    /// Cursor sample index (0..len).
    pub cursor: usize,
    /// Visual-mode anchor sample index.
    pub anchor: Option<usize>,
    /// Last visual selection in normalised time, used by `gv`.
    pub last_selection: Option<(f64, f64)>,
    /// 1.0 fits the whole sound; larger values zoom in.
    pub zoom: f64,
    /// Left edge of the viewport in normalised time when `zoom > 1`.
    pub view_start: f64,
    /// Measured waveform width in px, used for pixel-accurate `h`/`l`.
    pub wave_width: f32,
    /// Last change for `.`.
    last_change: Option<Change>,
    /// Loop preview between these normalised offsets.
    pub loop_enabled: bool,
    pub loop_range: Option<(f64, f64)>,
    /// Playhead saved by pause.
    pub paused_at: Option<f64>,
}

impl Default for SoundVim {
    fn default() -> Self {
        Self {
            cursor: 0,
            anchor: None,
            last_selection: None,
            zoom: 1.0,
            view_start: 0.0,
            wave_width: DEFAULT_WAVE_WIDTH,
            last_change: None,
            loop_enabled: false,
            loop_range: None,
            paused_at: None,
        }
    }
}

impl SoundVim {
    fn span(&self) -> f64 {
        (1.0 / self.zoom.max(1.0)).clamp(1.0e-6, 1.0)
    }

    fn view(&self) -> (f64, f64) {
        let span = self.span();
        if span >= 1.0 {
            (0.0, 1.0)
        } else {
            let start = self.view_start.clamp(0.0, 1.0 - span);
            (start, start + span)
        }
    }

    pub(super) fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.view_start = 0.0;
    }

    pub(super) fn reset_for_sound_change(&mut self) {
        self.cursor = 0;
        self.anchor = None;
        self.last_selection = None;
        self.last_change = None;
        self.loop_range = None;
        self.paused_at = None;
        self.reset_view();
    }

    /// Keep `cursor` inside the viewport, leaving `margin` of the visible span around it.
    fn ensure_visible(&mut self, cursor: f64, margin: f64) {
        let span = self.span();
        if span >= 1.0 {
            self.view_start = 0.0;
            return;
        }
        let margin = span * margin;
        let mut start = self.view_start.clamp(0.0, 1.0 - span);
        if cursor < start + margin {
            start = cursor - margin;
        }
        if cursor > start + span - margin {
            start = cursor + margin - span;
        }
        self.view_start = start.clamp(0.0, 1.0 - span);
    }

    fn center_on(&mut self, center: f64) {
        let span = self.span();
        self.view_start = (center - span / 2.0).clamp(0.0, (1.0 - span).max(0.0));
    }

    /// Samples moved by one `h`/`l` press. One waveform pixel at zoom 1, ten with Shift,
    /// a tenth with Ctrl (never below one sample).
    fn step_samples(&self, len: usize, shift: bool, ctrl: bool) -> usize {
        let visible = (len as f64 * self.span()).max(1.0);
        let pixels = f64::from(self.wave_width.max(1.0));
        let base = (visible / pixels).max(1.0);
        let multiplier = if shift {
            10.0
        } else if ctrl {
            0.1
        } else {
            1.0
        };
        (base * multiplier).round().max(1.0) as usize
    }
}

/// A waveform rasterised for the zoomed viewport.
pub(super) struct ZoomWaveform {
    start: usize,
    end: usize,
    len: usize,
    chunk: usize,
    waveform: Waveform,
}

/// Surface-local `:help` rows.
const VIM_HELP: &[(&str, &str)] = &[
    ("h / l", "cursor left / right by one waveform pixel"),
    ("Shift+h / l", "cursor ten pixels"),
    (
        "Ctrl+h / l",
        "cursor a tenth of a pixel (one sample minimum)",
    ),
    ("w / b", "next / previous zero crossing"),
    ("0 / $", "start / end of the sound"),
    ("gg / {n}gg", "start / n percent of the sound"),
    ("G / {n}G", "end / n percent of the sound"),
    ("M", "cursor at the middle of the view"),
    ("v", "start or end a visual selection at the cursor"),
    ("V", "select the whole sound"),
    ("Esc", "clear the selection"),
    ("gv", "reselect the last selection"),
    ("d / x / Del", "delete the selection"),
    ("D", "crop: delete everything outside the selection"),
    ("y", "copy the selection (or the whole sound)"),
    ("c", "cut the selection"),
    ("> / <", "louder / softer"),
    ("f / F", "fade in / fade out"),
    ("s", "silence the selection (or the whole sound)"),
    ("r", "reverse"),
    ("e", "echo"),
    ("B", "robot"),
    ("m", "mute"),
    (") / (", "faster / slower"),
    ("gr ge gf gF gm", "robot / echo / fade in / fade out / mute"),
    ("g> g< g) g(", "louder / softer / faster / slower"),
    ("gs", "silence"),
    ("u / Ctrl+r", "undo / redo (one undo step per command)"),
    (".", "repeat the last edit"),
    ("Space", "play / stop (previews the selection)"),
    ("Ctrl+p", "pause / resume playback"),
    ("gL", "toggle looped preview"),
    ("+ / - / =", "zoom in / out / in"),
    ("zf", "fit the whole sound"),
    (
        "zz / zt / zb",
        "center the cursor / put it at the top / bottom",
    ),
    ("zh / zl", "pan the view left / right"),
    ("Ctrl+d / Ctrl+u", "pan half a screen right / left"),
    ("Ctrl+f / Ctrl+b", "pan a full screen right / left"),
    ("Tab / Shift+Tab", "next / previous focused control"),
    ("j / k", "focus the control below / above"),
    (
        "h / l",
        "focus the control left / right (when a button is focused)",
    ),
    ("Enter / Space", "activate the focused control"),
    ("R", "record a sound (start / stop / add)"),
];

/// The sound editor's Vim help rows, appended to `:help` by the host.
pub fn vim_help() -> &'static [(&'static str, &'static str)] {
    VIM_HELP
}

fn focus_node(
    key: &str,
    rect: Rect,
    kind: FocusKind,
    label: impl Into<String>,
    order: usize,
    enabled: bool,
) -> FocusNode {
    let node = FocusNode::new(FocusId::item(Scope::Sound, key), rect, kind, label, order);
    if enabled { node } else { node.disabled() }
}

fn key_char(key: &VimKey) -> Option<char> {
    key.lower()
}

impl Editor {
    // ---------------------------------------------------------------- public API

    /// Handle the keys captured by `rw_vim` for the sound scope.
    ///
    /// Returns `true` when the keys were consumed by this surface (the scope is `Sound` and the
    /// editor is in Normal/Visual mode), `false` otherwise.
    pub fn vim_input(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        app: &AppState,
        rt: &mut dyn Runtime,
        theme: &Theme,
    ) -> bool {
        let _ = theme;
        if !vim.enabled || vim.scope != Scope::Sound {
            return false;
        }
        if !app.audio_supported || app.fullscreen {
            return false;
        }
        if app.modals.is_open(ModalKind::SoundRecorder) {
            // The recorder modal owns the keyboard. Only `R` (stop / add) is forwarded so the
            // recording can be finished without reaching for the mouse.
            let position = vim
                .keys
                .iter()
                .position(|key| key.is(Key::R) && key.is_shift());
            let Some(position) = position else {
                return false;
            };
            vim.keys.remove(position);
            return self.vim_record(vim, app, rt);
        }
        if app.modals.any_modal_open() {
            return false;
        }
        if !matches!(vim.mode, Mode::Normal | Mode::Visual | Mode::VisualLine) {
            return false;
        }
        // A pending operator from another scope (blocks, paint) must not leak into the waveform.
        if !matches!(vim.pending.as_str(), "" | "g" | "z") {
            vim.clear_pending();
        }
        let keys = std::mem::take(&mut vim.keys);
        if keys.is_empty() {
            return false;
        }
        let mut handled = false;
        for key in &keys {
            // In Normal/Visual mode egui also reports `Event::Text` for typos/IME. The sound
            // bindings are all physical keys, so the text payload would only duplicate them.
            if key.key.is_none() {
                continue;
            }
            handled |= self.vim_key(ctx, vim, app, rt, key);
        }
        self.vim_sync_cursor(vim);
        if handled {
            ctx.request_repaint();
        }
        handled
    }

    /// Register the waveform and toolbar controls in the shared focus graph.
    ///
    /// Called by the host after [`Editor::show`] has laid the editor out. Does nothing when Vim
    /// is off or another scope is active, so the graph never steals focus from a neighbour.
    pub fn vim_focus(&mut self, ctx: &Context, vim: &mut VimState) {
        let _ = ctx;
        if !vim.enabled || vim.scope != Scope::Sound {
            return;
        }
        let Some(layout) = self.vim_layout.clone() else {
            return;
        };
        if vim
            .focus
            .nodes()
            .iter()
            .any(|node| node.id == FocusId::item(Scope::Sound, "waveform"))
        {
            return;
        }
        self.vim.wave_width = layout.wave_inner.width().max(1.0);
        let mut order = 0usize;
        let mut register =
            |key: &str, rect: Rect, kind: FocusKind, label: String, enabled: bool| {
                vim.focus
                    .register(focus_node(key, rect, kind, label, order, enabled));
                order += 1;
            };
        register(
            "waveform",
            layout.wave_inner,
            FocusKind::Canvas,
            rw_i18n::t("gui.soundEditor.sound", "Sound"),
            true,
        );
        register(
            "undo",
            layout.undo_group,
            FocusKind::Button,
            rw_i18n::t("gui.soundEditor.undo", "Undo"),
            !self.undo_stack.is_empty(),
        );
        register(
            "redo",
            layout.undo_group,
            FocusKind::Button,
            rw_i18n::t("gui.soundEditor.redo", "Redo"),
            !self.redo_stack.is_empty(),
        );
        let tool_labels = [
            ("copy", rw_i18n::t("gui.soundEditor.copy", "Copy"), true),
            (
                "paste",
                rw_i18n::t("gui.soundEditor.paste", "Paste"),
                self.copy_buffer.is_some(),
            ),
            (
                "copy-new",
                rw_i18n::t("gui.soundEditor.copyToNew", "Copy to New"),
                true,
            ),
            (
                "delete",
                rw_i18n::t("gui.soundEditor.delete", "Delete"),
                self.trim_start.is_some(),
            ),
        ];
        for (index, (key, label, enabled)) in tool_labels.into_iter().enumerate() {
            let rect = if index < layout.tool_rects.len() {
                layout.tool_rects[index]
            } else {
                layout.delete
            };
            register(key, rect, FocusKind::Button, label, enabled);
        }
        register(
            "play",
            layout.play,
            FocusKind::Button,
            rw_i18n::t("gui.soundEditor.play", "Play"),
            true,
        );
        let loud = self.too_loud();
        for (index, (effect, _, id, default)) in EFFECTS.iter().enumerate() {
            let enabled = !(*effect == Effect::Louder && loud);
            register(
                &format!("effect:{index}"),
                layout.effect_rect(index),
                FocusKind::Button,
                rw_i18n::t(id, default),
                enabled,
            );
        }
        if vim.focus.active().is_none() {
            vim.focus.focus(FocusId::item(Scope::Sound, "waveform"));
        }
    }

    // ------------------------------------------------------------- play / loop

    /// Poll the preview player and restart looped playback when it reaches the end.
    pub(super) fn vim_update_playback(&mut self, ctx: &Context) {
        if self.player.is_playing() {
            self.playhead = self.player.poll();
            if self.player.is_playing() {
                ctx.request_repaint();
                return;
            }
            if self.vim_active
                && self.vim.loop_enabled
                && let Some((start, end)) = self.vim.loop_range
                && let Some(loaded) = self.loaded.as_ref()
                && end > start
            {
                self.player.play(&loaded.buffer, start, end);
                self.playhead = self.player.is_playing().then_some(start);
                ctx.request_repaint();
            }
        } else if self.playhead.is_some() {
            self.playhead = None;
        }
    }

    fn vim_play_from(&mut self, vim: &mut VimState, start: f64) {
        let Some(loaded) = self.loaded.as_ref() else {
            return;
        };
        let start = start.clamp(0.0, 1.0);
        let end = match self.trim_end {
            Some(end) if end > start => end,
            _ => 1.0,
        };
        if end <= start {
            vim.set_message("Nothing to play");
            return;
        }
        self.player.play(&loaded.buffer, start, end);
        self.playhead = self.player.is_playing().then_some(start);
        self.vim.paused_at = None;
        self.vim.loop_range = self.vim.loop_enabled.then_some((start, end));
        let selection = self.trim_start.is_some() && self.trim_end.is_some();
        vim.set_message(if selection {
            "Playing selection"
        } else {
            "Playing"
        });
    }

    fn vim_toggle_play(&mut self, vim: &mut VimState) {
        if self.player.is_playing() || self.playhead.is_some() {
            self.stop();
            vim.set_message("Stopped");
            return;
        }
        let start = self.trim_start.unwrap_or(0.0);
        self.vim_play_from(vim, start);
    }

    fn vim_pause(&mut self, vim: &mut VimState) {
        if self.player.is_playing() {
            let at = self.playhead.or(self.trim_start).unwrap_or(0.0);
            self.player.stop();
            self.playhead = None;
            self.vim.loop_range = None;
            self.vim.paused_at = Some(at);
            let seconds = self
                .loaded
                .as_ref()
                .map(|loaded| at * loaded.buffer.duration())
                .unwrap_or(0.0);
            vim.set_message(format!("Paused at {}", format_time(seconds)));
        } else if let Some(at) = self.vim.paused_at.take() {
            self.vim_play_from(vim, at);
        } else {
            vim.set_message("Not playing");
        }
    }

    fn vim_toggle_loop(&mut self, vim: &mut VimState) {
        self.vim.loop_enabled = !self.vim.loop_enabled;
        if !self.vim.loop_enabled {
            self.vim.loop_range = None;
        } else if self.player.is_playing() {
            let start = self.playhead.unwrap_or(0.0);
            let end = match self.trim_end {
                Some(end) if end > start => end,
                _ => 1.0,
            };
            self.vim.loop_range = Some((start, end));
        }
        vim.set_message(if self.vim.loop_enabled {
            "Loop on"
        } else {
            "Loop off"
        });
    }

    // ------------------------------------------------------------------- zoom

    fn vim_zoom(&mut self, vim: &mut VimState, factor: f64) {
        let Some(len) = self.vim_buffer_len() else {
            return;
        };
        let cursor = self.vim_cursor_norm(len);
        let zoom = (self.vim.zoom * factor).clamp(1.0, MAX_ZOOM);
        self.vim.zoom = zoom;
        if zoom <= 1.0 {
            self.vim.reset_view();
        } else {
            self.vim.center_on(cursor);
        }
        vim.set_message(format!("Zoom {:.2}x", self.vim.zoom));
        self.vim_update_status(vim);
    }

    fn vim_fit(&mut self, vim: &mut VimState) {
        self.vim.reset_view();
        vim.set_message("Zoom fit");
        self.vim_update_status(vim);
    }

    fn vim_pan(&mut self, vim: &mut VimState, spans: f64) {
        let span = self.vim.span();
        if span >= 1.0 {
            vim.set_message("Zoomed out");
            return;
        }
        self.vim.view_start = (self.vim.view_start + spans * span).clamp(0.0, 1.0 - span);
        vim.set_message(format!("View {:.0}%", self.vim.view_start * 100.0));
        self.vim_update_status(vim);
    }

    fn vim_center_cursor(&mut self, vim: &mut VimState) {
        let Some(len) = self.vim_buffer_len() else {
            return;
        };
        let cursor = self.vim_cursor_norm(len);
        self.vim.center_on(cursor);
        self.vim_update_status(vim);
    }

    // --------------------------------------------------------------- motions

    fn vim_move(
        &mut self,
        vim: &mut VimState,
        delta_steps: isize,
        shift: bool,
        ctrl: bool,
        count: usize,
    ) {
        let Some(len) = self.vim_buffer_len() else {
            return;
        };
        let step = self
            .vim
            .step_samples(len, shift, ctrl)
            .saturating_mul(count.max(1));
        let current = self.vim.cursor.min(len - 1) as isize;
        let next = current.saturating_add(delta_steps.saturating_mul(step as isize));
        let next = next.clamp(0, len.saturating_sub(1) as isize) as usize;
        self.vim_set_cursor_index(vim, next);
    }

    fn vim_zero_crossing(&mut self, vim: &mut VimState, count: usize, forward: bool) {
        let Some(len) = self.vim_buffer_len() else {
            return;
        };
        let mut index = self.vim.cursor.min(len - 1);
        for _ in 0..count.max(1) {
            let found = {
                let Some(loaded) = self.loaded.as_ref() else {
                    return;
                };
                let samples = &loaded.buffer.samples;
                if forward {
                    let mut found = None;
                    let mut i = index + 1;
                    while i < len {
                        let a = samples[i - 1];
                        let b = samples[i];
                        if (a <= 0.0 && b > 0.0) || (a >= 0.0 && b < 0.0) {
                            found = Some(i);
                            break;
                        }
                        i += 1;
                    }
                    found
                } else {
                    let mut found = None;
                    let mut i = index;
                    while i > 0 {
                        let a = samples[i - 1];
                        let b = samples[i];
                        if (a <= 0.0 && b > 0.0) || (a >= 0.0 && b < 0.0) {
                            found = Some(i);
                            break;
                        }
                        i -= 1;
                    }
                    found
                }
            };
            match found {
                Some(next) => index = next,
                None => {
                    // No crossing left: prefer the selection boundary, then the buffer edge.
                    index = match self.vim_selection() {
                        Some((_, end)) if forward => {
                            let end = self.vim_index(end - f64::EPSILON);
                            if end > index { end } else { len - 1 }
                        }
                        Some((start, _)) if start * len as f64 > index as f64 => {
                            self.vim_index(start)
                        }
                        _ => {
                            if forward {
                                len - 1
                            } else {
                                0
                            }
                        }
                    };
                    break;
                }
            }
        }
        self.vim_set_cursor_index(vim, index);
    }

    fn vim_goto_norm(&mut self, vim: &mut VimState, time: f64) {
        let index = self.vim_index(time);
        self.vim_set_cursor_index(vim, index);
    }

    fn vim_goto_count(&mut self, vim: &mut VimState, count: Option<u32>) {
        let time = count
            .map(|count| (f64::from(count) / 100.0).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        self.vim_goto_norm(vim, time);
    }

    fn vim_goto_last(&mut self, vim: &mut VimState, count: Option<u32>) {
        let time = count
            .map(|count| (f64::from(count) / 100.0).clamp(0.0, 1.0))
            .unwrap_or(1.0);
        self.vim_goto_norm(vim, time);
    }

    fn vim_set_cursor_index(&mut self, vim: &mut VimState, index: usize) {
        let Some(len) = self.vim_buffer_len() else {
            return;
        };
        self.vim.cursor = index.min(len - 1);
        let cursor = self.vim_cursor_norm(len);
        self.vim.ensure_visible(cursor, 0.1);
        if vim.is_visual() {
            self.vim_sync_selection(vim);
        }
        self.vim_update_status(vim);
    }

    fn vim_sync_cursor(&mut self, _vim: &mut VimState) {
        let Some(len) = self.vim_buffer_len() else {
            self.vim.cursor = 0;
            return;
        };
        self.vim.cursor = self.vim.cursor.min(len - 1);
        self.vim.ensure_visible(self.vim_cursor_norm(len), 0.1);
    }

    // ------------------------------------------------------------- selection

    fn vim_visual(&mut self, vim: &mut VimState) {
        if vim.is_visual() {
            self.vim_store_selection();
            vim.mode = Mode::Normal;
            self.vim.anchor = None;
            self.vim_update_status(vim);
            return;
        }
        let Some(len) = self.vim_buffer_len() else {
            return;
        };
        self.vim.anchor = Some(self.vim.cursor.min(len - 1));
        vim.mode = Mode::Visual;
        self.vim_sync_selection(vim);
        vim.set_message("Visual: move the cursor to size the selection");
    }

    fn vim_visual_all(&mut self, vim: &mut VimState) {
        let Some(len) = self.vim_buffer_len() else {
            return;
        };
        self.vim.anchor = Some(0);
        self.vim.cursor = len - 1;
        vim.mode = Mode::VisualLine;
        self.vim_sync_selection(vim);
        vim.set_message("Selected the whole sound");
    }

    fn vim_reselect(&mut self, vim: &mut VimState) {
        let Some(len) = self.vim_buffer_len() else {
            return;
        };
        let (start, end) = self.vim.last_selection.unwrap_or((0.0, 1.0));
        self.trim_start = Some(start);
        self.trim_end = Some(end);
        self.vim.anchor = Some(self.vim_index(start));
        self.vim.cursor = self.vim_index(end - 1.0 / len as f64);
        vim.mode = Mode::Visual;
        self.vim_update_status(vim);
        vim.set_message("Reselected");
    }

    fn vim_clear_selection(&mut self, vim: &mut VimState) {
        self.vim_store_selection();
        let had_selection = self.trim_start.is_some();
        self.trim_start = None;
        self.trim_end = None;
        self.player.stop();
        self.playhead = None;
        self.vim.anchor = None;
        vim.mode = Mode::Normal;
        vim.clear_pending();
        if had_selection {
            vim.set_message("Selection cleared");
        }
        self.vim_update_status(vim);
    }

    fn vim_store_selection(&mut self) {
        if let (Some(start), Some(end)) = (self.trim_start, self.trim_end)
            && end > start
        {
            self.vim.last_selection = Some((start, end));
        }
    }

    fn vim_sync_selection(&mut self, vim: &mut VimState) {
        let Some(len) = self.vim_buffer_len() else {
            return;
        };
        let anchor = self.vim.anchor.unwrap_or(self.vim.cursor).min(len - 1);
        let cursor = self.vim.cursor.min(len - 1);
        let (first, last) = if anchor <= cursor {
            (anchor, cursor)
        } else {
            (cursor, anchor)
        };
        let start = first as f64 / len as f64;
        let end = ((last + 1) as f64 / len as f64).min(1.0);
        self.trim_start = Some(start);
        self.trim_end = Some(end);
        self.vim.last_selection = Some((start, end));
        self.player.stop();
        self.playhead = None;
        vim.status = self.vim_status_text_len(len);
    }

    fn vim_selection(&self) -> Option<(f64, f64)> {
        match (self.trim_start, self.trim_end) {
            (Some(start), Some(end)) if end > start + f64::EPSILON => Some((start, end)),
            _ => None,
        }
    }

    // ------------------------------------------------------------------ edits

    fn vim_delete(&mut self, vim: &mut VimState, rt: &mut dyn Runtime) -> bool {
        let Some((start, end)) = self.vim_selection() else {
            vim.set_message("No selection (press v, then move)");
            return false;
        };
        self.vim_store_selection();
        let index = self.vim_index(start);
        let seconds = self
            .loaded
            .as_ref()
            .map(|loaded| (end - start) * loaded.buffer.duration())
            .unwrap_or(0.0);
        self.delete_selection(false, rt);
        if let Some(len) = self.vim_buffer_len() {
            self.vim.cursor = index.min(len - 1);
        }
        self.vim.anchor = None;
        vim.mode = Mode::Normal;
        self.vim.last_change = Some(Change::Delete);
        self.vim_waveform = None;
        vim.set_message(format!("Deleted {}", format_time(seconds)));
        self.vim_update_status(vim);
        true
    }

    fn vim_crop(&mut self, vim: &mut VimState, rt: &mut dyn Runtime) -> bool {
        if self.vim_selection().is_none() {
            vim.set_message("No selection (press v, then move)");
            return false;
        }
        self.vim_store_selection();
        self.delete_selection(true, rt);
        self.vim.cursor = 0;
        self.vim.anchor = None;
        vim.mode = Mode::Normal;
        self.vim.last_change = Some(Change::Crop);
        self.vim_waveform = None;
        vim.set_message("Cropped to the selection");
        self.vim_update_status(vim);
        true
    }

    fn vim_silence(&mut self, vim: &mut VimState, rt: &mut dyn Runtime) -> bool {
        let Some(len) = self.vim_buffer_len() else {
            return false;
        };
        let (start, end) = match self.vim_selection() {
            Some((start, end)) => (
                self.vim_index(start),
                ((end * len as f64).ceil() as usize).clamp(1, len),
            ),
            None => (0, len),
        };
        let Some(loaded) = self.loaded.as_ref() else {
            return false;
        };
        let rate = loaded.buffer.sample_rate;
        let mut samples = loaded.buffer.samples.clone();
        let end = end.max(start + 1).min(samples.len());
        if start >= samples.len() || start >= end {
            vim.set_message("Nothing to silence");
            return false;
        }
        for sample in &mut samples[start..end] {
            *sample = 0.0;
        }
        if self.submit_new_samples(samples, rate, false, rt) {
            self.vim.last_change = Some(Change::Silence);
            self.vim_waveform = None;
            self.vim.anchor = None;
            vim.mode = Mode::Normal;
            vim.set_message("Silenced");
            self.vim_update_status(vim);
            true
        } else {
            false
        }
    }

    fn vim_effect(&mut self, vim: &mut VimState, rt: &mut dyn Runtime, effect: Effect) -> bool {
        if effect == Effect::Louder && self.too_loud() {
            vim.set_message("Already too loud");
            return false;
        }
        if self.loaded.is_none() {
            return false;
        }
        let selection = self.vim_selection();
        let undo_before = self.undo_stack.len();
        self.vim_store_selection();
        self.apply_effect(effect, rt);
        let applied = self.undo_stack.len() > undo_before;
        if applied {
            self.vim.last_change = Some(Change::Effect(effect));
            self.vim_waveform = None;
        }
        self.vim.anchor = None;
        vim.mode = Mode::Normal;
        if applied
            && let Some((start, _)) = selection
            && let Some(len) = self.vim_buffer_len()
        {
            self.vim.cursor = self
                .vim_index(self.trim_start.unwrap_or(start))
                .min(len - 1);
        }
        if applied {
            vim.set_message(format!("Effect: {}", effect_label(effect)));
        } else {
            vim.set_message(format!("Could not apply {}", effect_label(effect)));
        }
        self.vim_update_status(vim);
        applied
    }

    fn vim_copy(&mut self, vim: &mut VimState) -> bool {
        if self.loaded.is_none() {
            return false;
        }
        self.vim_store_selection();
        self.copy();
        self.vim.anchor = None;
        vim.mode = Mode::Normal;
        let samples = self
            .copy_buffer
            .as_ref()
            .map(|buffer| buffer.samples.len())
            .unwrap_or(0);
        vim.set_message(format!("Copied {samples} samples"));
        true
    }

    fn vim_cut(&mut self, vim: &mut VimState, rt: &mut dyn Runtime) -> bool {
        if self.vim_selection().is_none() {
            vim.set_message("No selection (press v, then move)");
            return false;
        }
        self.vim_copy(vim);
        self.vim_delete(vim, rt)
    }

    fn vim_paste(&mut self, vim: &mut VimState, rt: &mut dyn Runtime) -> bool {
        let Some(copy) = self.copy_buffer.clone() else {
            vim.set_message("Clipboard is empty");
            return false;
        };
        let Some(loaded) = self.loaded.as_ref() else {
            return false;
        };
        let rate = loaded.buffer.sample_rate;
        let copy = if copy.sample_rate != rate {
            let resampled = copy.resample_to(rate);
            self.copy_buffer = Some(resampled.clone());
            resampled
        } else {
            copy
        };
        if copy.samples.is_empty() {
            vim.set_message("Clipboard is empty");
            return false;
        }
        if self.vim_selection().is_some() {
            self.vim_store_selection();
            self.paste(rt);
            self.vim.cursor = self.vim_index(self.trim_start.unwrap_or(0.0));
            self.vim.last_change = Some(Change::Paste);
            self.vim_waveform = None;
            self.vim.anchor = None;
            vim.mode = Mode::Normal;
            vim.set_message("Pasted over the selection");
            self.vim_update_status(vim);
            return true;
        }
        let len = loaded.buffer.samples.len();
        let at = self.vim.cursor.min(len);
        let mut samples = Vec::with_capacity(len + copy.samples.len());
        samples.extend_from_slice(&loaded.buffer.samples[..at]);
        samples.extend_from_slice(&copy.samples);
        samples.extend_from_slice(&loaded.buffer.samples[at..]);
        if self.submit_new_samples(samples, rate, false, rt) {
            let new_len = self.vim_buffer_len().unwrap_or(1);
            let inserted_end = (at + copy.samples.len()).min(new_len);
            self.trim_start = Some(at as f64 / new_len as f64);
            self.trim_end = Some(inserted_end as f64 / new_len as f64);
            self.vim.cursor = inserted_end.saturating_sub(1);
            self.vim.last_change = Some(Change::Paste);
            self.vim_waveform = None;
            self.vim.anchor = None;
            vim.mode = Mode::Normal;
            vim.set_message(format!("Pasted {} samples", copy.samples.len()));
            self.vim_update_status(vim);
            true
        } else {
            false
        }
    }

    fn vim_undo(&mut self, vim: &mut VimState, rt: &mut dyn Runtime) -> bool {
        if self.undo_stack.is_empty() {
            vim.set_message("Already at the oldest change");
            return false;
        }
        self.undo(rt);
        self.vim.last_change = None;
        self.vim_waveform = None;
        self.vim.anchor = None;
        vim.mode = Mode::Normal;
        vim.set_message("Undo");
        self.vim_update_status(vim);
        true
    }

    fn vim_redo(&mut self, vim: &mut VimState, rt: &mut dyn Runtime) -> bool {
        if self.redo_stack.is_empty() {
            vim.set_message("Already at the newest change");
            return false;
        }
        self.redo(rt);
        self.vim.last_change = None;
        self.vim_waveform = None;
        self.vim.anchor = None;
        vim.mode = Mode::Normal;
        vim.set_message("Redo");
        self.vim_update_status(vim);
        true
    }

    fn vim_repeat(&mut self, vim: &mut VimState, rt: &mut dyn Runtime) -> bool {
        match self.vim.last_change {
            Some(Change::Delete) => self.vim_delete(vim, rt),
            Some(Change::Crop) => self.vim_crop(vim, rt),
            Some(Change::Silence) => self.vim_silence(vim, rt),
            Some(Change::Paste) => self.vim_paste(vim, rt),
            Some(Change::Effect(effect)) => self.vim_effect(vim, rt, effect),
            None => {
                vim.set_message("No change to repeat");
                false
            }
        }
    }

    fn vim_record(&mut self, vim: &mut VimState, app: &AppState, rt: &mut dyn Runtime) -> bool {
        if app.modals.is_open(ModalKind::SoundRecorder) {
            let recorder = &app.modals.recorder;
            if recorder.recording {
                send_json(rt, "soundRecorder.stop", &serde_json::json!([]));
                vim.set_message("Recording stopped");
            } else if recorder.has_samples {
                let name = self
                    .loaded
                    .as_ref()
                    .map(|loaded| format!("{} recording", loaded.name))
                    .unwrap_or_else(|| "recording1".into());
                send_json(
                    rt,
                    "soundRecorder.encode",
                    &serde_json::json!([{
                        "name": name,
                        "trimStart": recorder.trim_start,
                        "trimEnd": recorder.trim_end,
                        "add": true,
                    }]),
                );
                vim.set_message("Added the recording");
            } else if recorder.ready {
                send_json(rt, "soundRecorder.start", &serde_json::json!([]));
                vim.set_message("Recording");
            } else {
                vim.set_message("Microphone is not ready");
                return false;
            }
        } else {
            send_json(rt, "recordSound", &serde_json::json!([]));
            vim.set_message("Recording…");
        }
        true
    }

    // -------------------------------------------------------------- focus

    fn vim_focus_is_waveform(vim: &VimState) -> bool {
        match vim.focus.active_id() {
            None => true,
            Some(FocusId::Item { key, .. }) => key == "waveform",
            Some(FocusId::Scope(_)) => true,
        }
    }

    fn vim_move_focus(&mut self, vim: &mut VimState, direction: Direction) {
        if vim.focus.move_spatial(direction) {
            let label = vim
                .focus
                .active()
                .map(|node| node.label.clone())
                .unwrap_or_default();
            vim.set_message(label);
        }
    }

    fn vim_cycle_focus(&mut self, vim: &mut VimState, delta: isize) {
        if vim.focus.move_order(delta) {
            let label = vim
                .focus
                .active()
                .map(|node| node.label.clone())
                .unwrap_or_default();
            vim.set_message(label);
        } else {
            vim.set_message("No focusable controls");
        }
    }

    fn vim_enter(&mut self, ctx: &Context, vim: &mut VimState, rt: &mut dyn Runtime) -> bool {
        let Some(id) = vim.focus.activate() else {
            self.vim_toggle_play(vim);
            return true;
        };
        let FocusId::Item { key, .. } = id else {
            self.vim_toggle_play(vim);
            return true;
        };
        self.vim_activate(ctx, vim, rt, &key)
    }

    fn vim_activate(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        rt: &mut dyn Runtime,
        key: &str,
    ) -> bool {
        let _ = ctx;
        if let Some(index) = key.strip_prefix("effect:") {
            let Ok(index) = index.parse::<usize>() else {
                return false;
            };
            let Some((effect, _, _, _)) = EFFECTS.get(index) else {
                return false;
            };
            return self.vim_effect(vim, rt, *effect);
        }
        match key {
            "waveform" => {
                self.vim_toggle_play(vim);
                true
            }
            "undo" => self.vim_undo(vim, rt),
            "redo" => self.vim_redo(vim, rt),
            "copy" => self.vim_copy(vim),
            "paste" => self.vim_paste(vim, rt),
            "copy-new" => {
                if self.copy_buffer.is_none() && self.loaded.is_some() {
                    self.copy();
                }
                self.copy_to_new(rt);
                vim.set_message("Copied to a new sound");
                true
            }
            "delete" => self.vim_delete(vim, rt),
            "play" => {
                self.vim_toggle_play(vim);
                true
            }
            _ => false,
        }
    }

    // ------------------------------------------------------------- key router

    fn vim_key(
        &mut self,
        ctx: &Context,
        vim: &mut VimState,
        app: &AppState,
        rt: &mut dyn Runtime,
        key: &VimKey,
    ) -> bool {
        if key.is_escape() {
            self.vim_clear_selection(vim);
            return true;
        }
        if key.is_ctrl() {
            match key.key {
                Some(Key::R) => return self.vim_redo(vim, rt),
                Some(Key::D) => {
                    self.vim_pan(vim, 0.5);
                    return true;
                }
                Some(Key::U) => {
                    self.vim_pan(vim, -0.5);
                    return true;
                }
                Some(Key::F) => {
                    self.vim_pan(vim, 1.0);
                    return true;
                }
                Some(Key::B) => {
                    self.vim_pan(vim, -1.0);
                    return true;
                }
                Some(Key::P) => {
                    self.vim_pause(vim);
                    return true;
                }
                _ => {}
            }
        }
        // `$`, `(`/`)`, `>`/`<` are shifted digits/punctuation, not counts.
        if key.is_shift() {
            match key.key {
                Some(Key::Num4) => {
                    self.vim_goto_last(vim, None);
                    return true;
                }
                Some(Key::Num9) => return self.vim_effect(vim, rt, Effect::Slower),
                Some(Key::Num0) => return self.vim_effect(vim, rt, Effect::Faster),
                Some(Key::Period) => return self.vim_effect(vim, rt, Effect::Louder),
                Some(Key::Comma) => return self.vim_effect(vim, rt, Effect::Softer),
                _ => {}
            }
        }
        if let Some(digit) = key.is_digit()
            && !key.is_shift()
        {
            if digit == 0 && vim.count.is_none() && vim.pending.is_empty() {
                self.vim_goto_norm(vim, 0.0);
            } else {
                let count = vim
                    .count
                    .unwrap_or(0)
                    .saturating_mul(10)
                    .saturating_add(digit)
                    .min(9999);
                vim.count = Some(count);
            }
            return true;
        }
        if vim.pending == "g" {
            vim.pending.clear();
            return self.vim_g(vim, rt, key);
        }
        if vim.pending == "z" {
            vim.pending.clear();
            return self.vim_z(vim, key);
        }
        if key.is(Key::Tab) {
            self.vim_cycle_focus(vim, if key.is_shift() { -1 } else { 1 });
            vim.count = None;
            return true;
        }
        if key.is_enter() {
            vim.count = None;
            return self.vim_enter(ctx, vim, rt);
        }
        if key.is(Key::Space) {
            vim.count = None;
            if Self::vim_focus_is_waveform(vim) {
                self.vim_toggle_play(vim);
            } else {
                self.vim_enter(ctx, vim, rt);
            }
            return true;
        }
        if key.is(Key::Backspace) || key.is(Key::Delete) {
            return self.vim_delete(vim, rt);
        }
        let Some(ch) = key_char(key) else {
            return false;
        };
        let explicit_count = vim.count;
        let count = vim.count.take().unwrap_or(1).max(1) as usize;
        let shift = key.is_shift();
        let ctrl = key.is_ctrl();
        if shift {
            match ch {
                'g' => {
                    self.vim_goto_last(vim, explicit_count);
                    return true;
                }
                'm' => {
                    let (start, end) = self.vim.view();
                    self.vim_goto_norm(vim, (start + end) / 2.0);
                    return true;
                }
                'v' => {
                    self.vim_visual_all(vim);
                    return true;
                }
                'd' => return self.vim_crop(vim, rt),
                'p' => return self.vim_paste(vim, rt),
                's' => return self.vim_effect(vim, rt, Effect::Slower),
                'f' => return self.vim_effect(vim, rt, Effect::FadeOut),
                'e' => return self.vim_effect(vim, rt, Effect::Echo),
                'b' => return self.vim_effect(vim, rt, Effect::Robot),
                'r' => return self.vim_record(vim, app, rt),
                'u' => return self.vim_undo(vim, rt),
                'z' => {
                    vim.pending.push('z');
                    vim.count = explicit_count;
                    return true;
                }
                _ => {}
            }
        }
        match ch {
            'h' => {
                if Self::vim_focus_is_waveform(vim) {
                    self.vim_move(vim, -1, shift, ctrl, count);
                } else {
                    self.vim_move_focus(vim, Direction::Left);
                }
                true
            }
            'l' => {
                if Self::vim_focus_is_waveform(vim) {
                    self.vim_move(vim, 1, shift, ctrl, count);
                } else {
                    self.vim_move_focus(vim, Direction::Right);
                }
                true
            }
            'j' => {
                self.vim_move_focus(vim, Direction::Down);
                true
            }
            'k' => {
                self.vim_move_focus(vim, Direction::Up);
                true
            }
            'w' => {
                self.vim_zero_crossing(vim, count, true);
                true
            }
            'b' => {
                self.vim_zero_crossing(vim, count, false);
                true
            }
            'v' => {
                self.vim_visual(vim);
                true
            }
            'y' => self.vim_copy(vim),
            'd' | 'x' => self.vim_delete(vim, rt),
            'c' => self.vim_cut(vim, rt),
            'p' => self.vim_paste(vim, rt),
            'u' => self.vim_undo(vim, rt),
            's' => self.vim_silence(vim, rt),
            'r' => self.vim_effect(vim, rt, Effect::Reverse),
            'f' => self.vim_effect(vim, rt, Effect::FadeIn),
            'm' => self.vim_effect(vim, rt, Effect::Mute),
            'e' => self.vim_effect(vim, rt, Effect::Echo),
            'g' => {
                vim.pending.push('g');
                vim.count = explicit_count;
                true
            }
            'z' => {
                vim.pending.push('z');
                vim.count = explicit_count;
                true
            }
            '+' | '=' => {
                self.vim_zoom(vim, 2.0);
                true
            }
            '-' => {
                self.vim_zoom(vim, 0.5);
                true
            }
            '.' => self.vim_repeat(vim, rt),
            _ => false,
        }
    }

    fn vim_g(&mut self, vim: &mut VimState, rt: &mut dyn Runtime, key: &VimKey) -> bool {
        let count = vim.count.take();
        let Some(ch) = key_char(key) else {
            vim.set_message("Unknown g command");
            return false;
        };
        if key.is_shift() {
            match ch {
                '.' => return self.vim_effect(vim, rt, Effect::Louder),
                ',' => return self.vim_effect(vim, rt, Effect::Softer),
                '9' => return self.vim_effect(vim, rt, Effect::Slower),
                '0' => return self.vim_effect(vim, rt, Effect::Faster),
                'f' => return self.vim_effect(vim, rt, Effect::FadeOut),
                's' => return self.vim_silence(vim, rt),
                'l' => {
                    self.vim_toggle_loop(vim);
                    return true;
                }
                _ => {}
            }
        }
        match ch {
            'g' => {
                self.vim_goto_count(vim, count);
                true
            }
            'v' => {
                self.vim_reselect(vim);
                true
            }
            'r' => self.vim_effect(vim, rt, Effect::Robot),
            'e' => self.vim_effect(vim, rt, Effect::Echo),
            'f' => self.vim_effect(vim, rt, Effect::FadeIn),
            'm' => self.vim_effect(vim, rt, Effect::Mute),
            's' => self.vim_silence(vim, rt),
            _ => {
                vim.set_message("Unknown g command");
                false
            }
        }
    }

    fn vim_z(&mut self, vim: &mut VimState, key: &VimKey) -> bool {
        vim.count = None;
        match key_char(key) {
            Some('z') => {
                self.vim_center_cursor(vim);
                vim.set_message("Centered on the cursor");
                true
            }
            Some('t') => {
                self.vim_focus_edge(vim, true);
                true
            }
            Some('b') => {
                self.vim_focus_edge(vim, false);
                true
            }
            Some('h') => {
                self.vim_pan(vim, -0.25);
                true
            }
            Some('l') => {
                self.vim_pan(vim, 0.25);
                true
            }
            Some('f') => {
                self.vim_fit(vim);
                true
            }
            Some('i') => {
                self.vim_zoom(vim, 2.0);
                true
            }
            Some('o') => {
                self.vim_zoom(vim, 0.5);
                true
            }
            _ => {
                vim.set_message("Unknown z command");
                false
            }
        }
    }

    fn vim_focus_edge(&mut self, vim: &mut VimState, top: bool) {
        let Some(len) = self.vim_buffer_len() else {
            return;
        };
        let span = self.vim.span();
        if span >= 1.0 {
            self.vim_goto_norm(vim, if top { 0.0 } else { 1.0 });
            return;
        }
        let cursor = self.vim_cursor_norm(len);
        self.vim.view_start = if top {
            cursor.clamp(0.0, 1.0 - span)
        } else {
            (cursor - span).clamp(0.0, 1.0 - span)
        };
        self.vim_update_status(vim);
    }

    // --------------------------------------------------------------- status

    fn vim_buffer_len(&self) -> Option<usize> {
        self.loaded
            .as_ref()
            .map(|loaded| loaded.buffer.samples.len())
            .filter(|len| *len > 0)
    }

    pub(super) fn vim_cursor_norm(&self, len: usize) -> f64 {
        if len == 0 {
            0.0
        } else {
            (self.vim.cursor.min(len - 1) as f64 / len as f64).clamp(0.0, 1.0)
        }
    }

    pub(super) fn vim_index(&self, time: f64) -> usize {
        let Some(len) = self.vim_buffer_len() else {
            return 0;
        };
        ((time.clamp(0.0, 1.0) * len as f64).floor() as usize).min(len - 1)
    }

    pub(super) fn wave_view(&self) -> (f64, f64) {
        if self.vim_active {
            self.vim.view()
        } else {
            (0.0, 1.0)
        }
    }

    pub(super) fn time_to_x(&self, inner: Rect, time: f64) -> f32 {
        let (start, end) = self.wave_view();
        let span = (end - start).max(f64::MIN_POSITIVE);
        inner.left() + (((time - start) / span) * f64::from(inner.width())) as f32
    }

    pub(super) fn x_to_time(&self, inner: Rect, x: f32) -> f64 {
        let (start, end) = self.wave_view();
        let fraction =
            (f64::from(x - inner.left()) / f64::from(inner.width().max(1.0))).clamp(0.0, 1.0);
        (start + fraction * (end - start)).clamp(0.0, 1.0)
    }

    fn vim_status_text(&self, loaded: &LoadedSound) -> String {
        self.vim_status_text_len(loaded.buffer.samples.len())
    }

    fn vim_status_text_len(&self, len: usize) -> String {
        if len == 0 {
            return "empty sound".into();
        }
        let Some(loaded) = self.loaded.as_ref() else {
            return String::new();
        };
        let index = self.vim.cursor.min(len - 1);
        let rate = loaded.buffer.sample_rate.max(1);
        let seconds = index as f64 / f64::from(rate);
        let amplitude = loaded.buffer.samples.get(index).copied().unwrap_or(0.0);
        let mut text = format!(
            "{}  amp {:+.2}  {:.0}%",
            format_time(seconds),
            amplitude,
            index as f64 / len as f64 * 100.0
        );
        if let Some((start, end)) = self.vim_selection() {
            let duration = loaded.buffer.duration();
            text.push_str(&format!(
                "  sel {}-{} ({})",
                format_time(start * duration),
                format_time(end * duration),
                format_time((end - start) * duration)
            ));
        } else {
            text.push_str("  no selection");
        }
        if self.vim.zoom > 1.0 {
            let (start, end) = self.vim.view();
            text.push_str(&format!(
                "  view {:.0}-{:.0}% zoom {:.2}x",
                start * 100.0,
                end * 100.0,
                self.vim.zoom
            ));
        }
        if self.vim.loop_enabled {
            text.push_str("  loop");
        }
        text
    }

    fn vim_update_status(&self, vim: &mut VimState) {
        vim.status = match self.loaded.as_ref() {
            Some(loaded) => self.vim_status_text(loaded),
            None => String::new(),
        };
    }

    /// Refresh `vim.status` from `show` (the host owns the state between frames).
    pub(super) fn vim_refresh_status(&mut self, ctx: &Context) {
        if !self.vim_active {
            return;
        }
        let Some(loaded) = self.loaded.as_ref() else {
            return;
        };
        let status = self.vim_status_text(loaded);
        let len = loaded.buffer.samples.len();
        if len > 0 {
            self.vim.cursor = self.vim.cursor.min(len - 1);
        }
        rw_vim::with_state(ctx, |vim| vim.status = status);
    }

    // ------------------------------------------------------- zoomed waveform

    /// Build (or reuse) the waveform for the currently visible time range.
    pub(super) fn vim_zoomed_waveform(&mut self, view: (f64, f64)) -> Option<&Waveform> {
        let loaded = self.loaded.as_ref()?;
        let len = loaded.buffer.samples.len();
        if len == 0 {
            return None;
        }
        let start = ((view.0 * len as f64).floor() as usize).min(len - 1);
        let end = (((view.1 * len as f64).ceil() as usize).clamp(start + 1, len)).min(len);
        let visible = end.saturating_sub(start).max(1);
        let chunk = (visible as f64 / f64::from(VIEWBOX_WIDTH)).ceil().max(1.0) as usize;
        let needs_rebuild = self.vim_waveform.as_ref().is_none_or(|cache| {
            cache.start != start || cache.end != end || cache.len != len || cache.chunk != chunk
        });
        if needs_rebuild {
            // The old texture is forgotten through `last_zoom_uri` when it is replaced.
            self.vim_waveform = None;
            let levels = AudioBuffer::new(
                loaded.buffer.samples[start..end].to_vec(),
                loaded.buffer.sample_rate,
            )
            .chunk_levels(chunk);
            let waveform = Waveform::from_levels(&levels, VIEWBOX_WIDTH, VIEWBOX_HEIGHT);
            self.vim_waveform = Some(ZoomWaveform {
                start,
                end,
                len,
                chunk,
                waveform,
            });
        }
        self.vim_waveform.as_ref().map(|cache| &cache.waveform)
    }
}

fn effect_label(effect: Effect) -> &'static str {
    match effect {
        Effect::Robot => "robot",
        Effect::Reverse => "reverse",
        Effect::Louder => "louder",
        Effect::Softer => "softer",
        Effect::Faster => "faster",
        Effect::Slower => "slower",
        Effect::Echo => "echo",
        Effect::FadeIn => "fade in",
        Effect::FadeOut => "fade out",
        Effect::Mute => "mute",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;
    use rw_core::{Command, Event, Sound, Target};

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

    fn setup() -> (Editor, AppState, Recorder, Context, Theme) {
        let target = Target {
            id: "t1".into(),
            name: "Sprite1".into(),
            sounds: vec![Sound {
                name: "tone".into(),
                asset_id: "asset".into(),
                sound_id: "s1".into(),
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
        let mut editor = Editor {
            demo_enabled: false,
            last_key: Some(("t1".into(), 0)),
            requested: Some(("t1".into(), 0)),
            editing_target: Some("t1".into()),
            asset_id: Some("asset".into()),
            sound_id: Some("s1".into()),
            sound_count: 1,
            ..Default::default()
        };
        editor.on_event(&Event::SoundData {
            target: "t1".into(),
            index: 0,
            name: "tone".into(),
            samples: vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
            rate: 6,
            channels: 1,
            size: 56,
        });
        let theme = Theme::default();
        let ctx = Context::default();
        theme.install(&ctx);
        (
            editor,
            state,
            Recorder {
                commands: Vec::new(),
            },
            ctx,
            theme,
        )
    }

    fn vim_state() -> VimState {
        VimState {
            enabled: true,
            scope: Scope::Sound,
            ..Default::default()
        }
    }

    fn key(key: Key) -> VimKey {
        VimKey::from_key(key, Modifiers::NONE, false)
    }

    fn shift(key: Key) -> VimKey {
        VimKey::from_key(key, Modifiers::SHIFT, false)
    }

    fn ctrl(key: Key) -> VimKey {
        VimKey::from_key(key, Modifiers::CTRL, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn press(
        editor: &mut Editor,
        vim: &mut VimState,
        state: &AppState,
        rt: &mut Recorder,
        ctx: &Context,
        theme: &Theme,
        keys: &[VimKey],
    ) -> bool {
        vim.keys = keys.to_vec();
        editor.vim_input(ctx, vim, state, rt, theme)
    }

    fn samples(editor: &Editor) -> Vec<f32> {
        editor.loaded.as_ref().unwrap().buffer.samples.clone()
    }

    fn raw_commands(recorder: &Recorder) -> Vec<(&str, &str)> {
        recorder
            .commands
            .iter()
            .filter_map(|command| match command {
                Command::Raw { method, args_json } => Some((method.as_str(), args_json.as_str())),
                _ => None,
            })
            .collect()
    }

    fn draw(
        editor: &mut Editor,
        vim_state: &VimState,
        state: &AppState,
        rt: &mut Recorder,
        ctx: &Context,
        theme: &Theme,
    ) {
        rw_vim::set_state(ctx, vim_state.clone());
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                editor.show(ui, state, rt, theme);
            });
        });
        output.textures_delta.clear();
    }

    #[test]
    fn scope_and_master_switch_guard_the_surface() {
        let (mut editor, state, mut rt, ctx, theme) = setup();
        let mut normal = vim_state();
        normal.scope = Scope::Editor;
        normal.keys = vec![key(Key::L)];
        assert!(!editor.vim_input(&ctx, &mut normal, &state, &mut rt, &theme));
        assert_eq!(editor.vim.cursor, 0);

        let mut off = vim_state();
        off.enabled = false;
        off.keys = vec![key(Key::L)];
        assert!(!editor.vim_input(&ctx, &mut off, &state, &mut rt, &theme));
        assert_eq!(editor.vim.cursor, 0);

        let mut wrong_scope = vim_state();
        wrong_scope.scope = Scope::Workspace;
        wrong_scope.keys = vec![key(Key::L)];
        assert!(!editor.vim_input(&ctx, &mut wrong_scope, &state, &mut rt, &theme));
        assert_eq!(editor.vim.cursor, 0);
    }

    #[test]
    fn h_l_move_by_pixels_and_zero_crossings() {
        let (mut editor, state, mut rt, ctx, theme) = setup();
        let mut vim = vim_state();
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::L)],
        );
        assert_eq!(editor.vim.cursor, 1);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::H)],
        );
        assert_eq!(editor.vim.cursor, 0);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Num3), key(Key::L)],
        );
        assert_eq!(editor.vim.cursor, 3);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[shift(Key::Num4)],
        );
        assert_eq!(editor.vim.cursor, 5);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Num0)],
        );
        assert_eq!(editor.vim.cursor, 0);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[shift(Key::G)],
        );
        assert_eq!(editor.vim.cursor, 5);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Num0)],
        );
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[shift(Key::L)],
        );
        assert_eq!(editor.vim.cursor, 5, "Shift+l jumps ten pixels");
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::G)],
        );
        assert_eq!(
            editor.vim.cursor, 5,
            "lowercase g is a prefix, not a motion"
        );
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::G)],
        );
        assert_eq!(editor.vim.cursor, 0);

        // Zero crossings: 1,2,3,4,5,6 has none, so w lands on the last sample.
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::W)],
        );
        assert_eq!(editor.vim.cursor, 5);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::B)],
        );
        assert_eq!(editor.vim.cursor, 0);
    }

    #[test]
    fn visual_selection_esc_and_gv() {
        let (mut editor, state, mut rt, ctx, theme) = setup();
        let mut vim = vim_state();
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::L)],
        );
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::V)],
        );
        assert_eq!(vim.mode, Mode::Visual);
        assert_eq!(editor.trim_start, Some(1.0 / 6.0));
        assert_eq!(editor.trim_end, Some(2.0 / 6.0));
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::L)],
        );
        assert_eq!(editor.trim_start, Some(1.0 / 6.0));
        assert_eq!(editor.trim_end, Some(3.0 / 6.0));

        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Escape)],
        );
        assert_eq!(vim.mode, Mode::Normal);
        assert!(editor.trim_start.is_none());
        assert_eq!(editor.vim.last_selection, Some((1.0 / 6.0, 3.0 / 6.0)));

        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::G), key(Key::V)],
        );
        assert_eq!(vim.mode, Mode::Visual);
        assert_eq!(editor.trim_start, Some(1.0 / 6.0));
        assert_eq!(editor.trim_end, Some(3.0 / 6.0));

        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[shift(Key::V)],
        );
        assert_eq!(vim.mode, Mode::VisualLine);
        assert_eq!(editor.trim_start, Some(0.0));
        assert_eq!(editor.trim_end, Some(1.0));
    }

    #[test]
    fn delete_and_undo_are_one_step_each() {
        let (mut editor, state, mut rt, ctx, theme) = setup();
        let mut vim = vim_state();
        editor.set_trim(2.0 / 6.0, 4.0 / 6.0);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::D)],
        );
        assert_eq!(samples(&editor), vec![1.0, 2.0, 5.0, 6.0]);
        assert_eq!(editor.undo_stack.len(), 1);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::U)],
        );
        assert_eq!(samples(&editor), vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!(editor.redo_stack.len(), 1);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[ctrl(Key::R)],
        );
        assert_eq!(samples(&editor), vec![1.0, 2.0, 5.0, 6.0]);

        // `x` without a selection is a no-op that does not push undo.
        let (mut editor, state, mut rt, ctx, theme) = setup();
        let mut vim = vim_state();
        editor.clear_trim();
        let before = editor.undo_stack.len();
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::X)],
        );
        assert_eq!(editor.undo_stack.len(), before);
        assert_eq!(samples(&editor), vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    }

    #[test]
    fn crop_silence_effects_and_repeat() {
        let (mut editor, state, mut rt, ctx, theme) = setup();
        let mut vim = vim_state();
        editor.set_trim(2.0 / 6.0, 4.0 / 6.0);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[shift(Key::D)],
        );
        assert_eq!(samples(&editor), vec![3.0, 4.0]);
        assert_eq!(editor.undo_stack.len(), 1);

        let (mut editor, state, mut rt, ctx, theme) = setup();
        let mut vim = vim_state();
        editor.set_trim(2.0 / 6.0, 4.0 / 6.0);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::S)],
        );
        assert_eq!(samples(&editor), vec![1.0, 2.0, 0.0, 0.0, 5.0, 6.0]);
        assert_eq!(editor.undo_stack.len(), 1);

        let (mut editor, state, mut rt, ctx, theme) = setup();
        let mut vim = vim_state();
        editor.set_trim(0.0, 1.0);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::F)],
        );
        assert_eq!(editor.undo_stack.len(), 1);
        assert_ne!(samples(&editor), vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        let after_first = samples(&editor);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Period)],
        );
        assert_eq!(editor.undo_stack.len(), 2);
        assert_ne!(samples(&editor), after_first);
    }

    #[test]
    fn copy_paste_at_cursor() {
        let (mut editor, state, mut rt, ctx, theme) = setup();
        let mut vim = vim_state();
        editor.set_trim(0.0, 2.0 / 6.0);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Y)],
        );
        assert_eq!(editor.copy_buffer.as_ref().unwrap().samples, vec![1.0, 2.0]);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Escape)],
        );
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Num0)],
        );
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::P)],
        );
        assert_eq!(
            samples(&editor),
            vec![1.0, 2.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
        );
        assert_eq!(editor.undo_stack.len(), 1);
    }

    #[test]
    fn play_stop_pause_and_loop() {
        let (mut editor, state, mut rt, ctx, theme) = setup();
        let mut vim = vim_state();
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Space)],
        );
        assert!(editor.player.is_playing());
        assert!(editor.playhead.is_some());
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Space)],
        );
        assert!(!editor.player.is_playing());
        assert!(editor.playhead.is_none());

        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Space)],
        );
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[ctrl(Key::P)],
        );
        assert!(!editor.player.is_playing());
        assert!(editor.vim.paused_at.is_some());
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[ctrl(Key::P)],
        );
        assert!(editor.player.is_playing());
        assert!(editor.vim.paused_at.is_none());

        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::G), shift(Key::L)],
        );
        assert!(editor.vim.loop_enabled);
        assert!(editor.vim.loop_range.is_some());
    }

    #[test]
    fn zoom_fit_and_coordinate_mapping() {
        let (mut editor, state, mut rt, ctx, theme) = setup();
        let mut vim = vim_state();
        editor.vim_active = true;
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Num3), key(Key::L)],
        );
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Plus)],
        );
        assert!((editor.vim.zoom - 2.0).abs() < 1e-9);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Z), key(Key::Z)],
        );
        let (start, end) = editor.vim.view();
        assert!((end - start - 0.5).abs() < 1e-9);
        assert!((editor.vim_cursor_norm(6) - 0.5).abs() < 1e-9);
        assert!((start - 0.25).abs() < 1e-9, "view {start}..{end}");

        let inner =
            Rect::from_min_size(egui::Pos2::new(100.0, 200.0), egui::Vec2::new(400.0, 160.0));
        let x = editor.time_to_x(inner, 0.5);
        assert!((x - 300.0).abs() < 0.01, "x = {x}");
        assert!((editor.x_to_time(inner, 300.0) - 0.5).abs() < 1e-9);

        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Z), key(Key::F)],
        );
        assert!((editor.vim.zoom - 1.0).abs() < 1e-9);
        assert_eq!(editor.wave_view(), (0.0, 1.0));
    }

    #[test]
    fn focus_registers_toolbar_and_activates() {
        let (mut editor, state, mut rt, ctx, theme) = setup();
        let vim_state = vim_state();
        draw(&mut editor, &vim_state, &state, &mut rt, &ctx, &theme);
        let mut vim = vim_state.clone();
        editor.vim_focus(&ctx, &mut vim);
        let nodes = vim.focus.nodes();
        assert!(
            nodes
                .iter()
                .any(|node| node.id == FocusId::item(Scope::Sound, "waveform"))
        );
        assert!(
            nodes
                .iter()
                .any(|node| node.id == FocusId::item(Scope::Sound, "play"))
        );
        assert_eq!(
            nodes
                .iter()
                .filter(|node| matches!(&node.id, FocusId::Item { key, .. } if key.starts_with("effect:")))
                .count(),
            10
        );
        let undo = nodes
            .iter()
            .find(|node| node.id == FocusId::item(Scope::Sound, "undo"))
            .unwrap();
        assert!(!undo.enabled, "undo must be disabled without history");

        vim.focus.focus(FocusId::item(Scope::Sound, "play"));
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Enter)],
        );
        assert!(editor.player.is_playing());
    }

    #[test]
    fn focus_cycle_and_spatial_moves() {
        let (mut editor, state, mut rt, ctx, theme) = setup();
        let vim_state = vim_state();
        draw(&mut editor, &vim_state, &state, &mut rt, &ctx, &theme);
        let mut vim = vim_state.clone();
        editor.vim_focus(&ctx, &mut vim);
        // Undo/redo are disabled without history, so Tab skips them.
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::Tab)],
        );
        assert_eq!(
            vim.focus.active_id(),
            Some(&FocusId::item(Scope::Sound, "copy"))
        );
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[shift(Key::Tab)],
        );
        assert_eq!(
            vim.focus.active_id(),
            Some(&FocusId::item(Scope::Sound, "waveform"))
        );
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::J)],
        );
        assert!(vim.focus.active_id() != Some(&FocusId::item(Scope::Sound, "waveform")));
    }

    #[test]
    fn record_sends_the_recorder_command() {
        let (mut editor, state, mut rt, ctx, theme) = setup();
        let mut vim = vim_state();
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[shift(Key::R)],
        );
        let commands = raw_commands(&rt);
        assert_eq!(commands[0].0, "recordSound");
    }

    #[test]
    fn status_reports_time_amplitude_and_selection() {
        let (mut editor, state, mut rt, ctx, theme) = setup();
        let mut vim = vim_state();
        editor.set_trim(2.0 / 6.0, 4.0 / 6.0);
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[key(Key::L)],
        );
        assert!(vim.status.contains("amp"), "{}", vim.status);
        assert!(vim.status.contains("sel"), "{}", vim.status);
    }

    #[test]
    fn zoomed_waveform_renders_and_caches() {
        let (mut editor, state, mut rt, ctx, theme) = setup();
        let vim_state = vim_state();
        draw(&mut editor, &vim_state, &state, &mut rt, &ctx, &theme);
        assert!(editor.vim_active);
        editor.vim.zoom = 8.0;
        editor.vim.view_start = 0.25;
        draw(&mut editor, &vim_state, &state, &mut rt, &ctx, &theme);
        assert!(editor.vim_waveform.is_some());
        let first = editor.vim_waveform.as_ref().unwrap().start;
        draw(&mut editor, &vim_state, &state, &mut rt, &ctx, &theme);
        assert_eq!(editor.vim_waveform.as_ref().unwrap().start, first);
        // Vim off drops the zoom and paints the original full waveform again.
        let mut off = vim_state.clone();
        off.enabled = false;
        draw(&mut editor, &off, &state, &mut rt, &ctx, &theme);
        assert!(!editor.vim_active);
        assert_eq!(editor.vim.zoom, 1.0);
    }

    #[test]
    fn recorder_modal_consumes_r_to_stop_and_encode() {
        let (mut editor, mut state, mut rt, ctx, theme) = setup();
        state.modals.open(ModalKind::SoundRecorder);
        state.modals.recorder.recording = true;
        let mut vim = vim_state();
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[shift(Key::R)],
        );
        assert_eq!(raw_commands(&rt)[0].0, "soundRecorder.stop");

        let (mut editor, mut state, mut rt, ctx, theme) = setup();
        state.modals.open(ModalKind::SoundRecorder);
        state.modals.recorder.has_samples = true;
        state.modals.recorder.trim_start = 0.1;
        state.modals.recorder.trim_end = 0.9;
        let mut vim = vim_state();
        press(
            &mut editor,
            &mut vim,
            &state,
            &mut rt,
            &ctx,
            &theme,
            &[shift(Key::R)],
        );
        let commands = raw_commands(&rt);
        assert_eq!(commands[0].0, "soundRecorder.encode");
        let args: serde_json::Value = serde_json::from_str(commands[0].1).unwrap();
        assert_eq!(args[0]["add"], true);
        assert_eq!(args[0]["name"], "tone recording");
    }

    #[test]
    fn help_rows_are_documented() {
        let rows = vim_help();
        assert!(rows.len() > 30);
        assert!(
            rows.iter()
                .all(|(keys, text)| !keys.is_empty() && !text.is_empty())
        );
        assert!(rows.iter().any(|(keys, _)| *keys == "d / x / Del"));
        assert!(rows.iter().any(|(keys, _)| *keys == "R"));
    }
}
