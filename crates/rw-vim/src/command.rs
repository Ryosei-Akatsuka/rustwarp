//! `:` command line and `/` search line. Both use a real egui `TextEdit` so IME composition,
//! clipboard, selection and undo behave exactly like every other text field in the editor.

use egui::{FontId, Key, Order, TextEdit, Ui, vec2};
use rw_theme::Theme;

use crate::state::Mode;
use crate::state::VimState;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandKind {
    Command,
    Search,
    Help,
}

#[derive(Clone, Debug)]
pub struct CommandLineState {
    pub kind: CommandKind,
    pub text: String,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub request_focus: bool,
}

impl CommandLineState {
    pub fn new(kind: CommandKind) -> Self {
        Self {
            kind,
            text: String::new(),
            history: Vec::new(),
            history_index: None,
            request_focus: true,
        }
    }

    pub fn prompt(&self) -> &'static str {
        match self.kind {
            CommandKind::Command => ":",
            CommandKind::Search => "/",
            CommandKind::Help => ":help ",
        }
    }

    pub fn previous_history(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let index = match self.history_index {
            Some(0) => 0,
            Some(index) => index - 1,
            None => self.history.len() - 1,
        };
        self.history_index = Some(index);
        self.text.clone_from(&self.history[index]);
    }

    pub fn next_history(&mut self) {
        let Some(index) = self.history_index else {
            return;
        };
        if index + 1 >= self.history.len() {
            self.history_index = None;
            self.text.clear();
        } else {
            self.history_index = Some(index + 1);
            self.text.clone_from(&self.history[index + 1]);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandEvent {
    Submit(String),
    Cancel,
}

/// Draw the command/search line and return a submit/cancel event. The caller owns dispatch.
pub fn show(ctx: &egui::Context, state: &mut VimState, theme: &Theme) -> Option<CommandEvent> {
    let line = state.command.as_mut()?;
    let kind = line.kind;
    let id = egui::Id::unique(("rw-vim-command", kind));
    let width = (ctx.content_rect().width() * 0.7).clamp(320.0, 900.0);
    let pos = ctx.content_rect().center_bottom() - vec2(width * 0.5, 72.0);
    let mut event = None;
    let mut open = true;

    egui::Area::new(id.with("area"))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .interactable(true)
        .show(ctx, |ui: &mut Ui| {
            ui.set_width(width);
            let frame = egui::Frame::popup(ui.style())
                .fill(theme.ui_modal_background)
                .stroke(egui::Stroke::new(1.0, theme.ui_black_transparent))
                .inner_margin(egui::Margin::symmetric(10, 8));
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(line.prompt())
                            .font(FontId::monospace(14.0))
                            .color(theme.text_primary),
                    );
                    let response = ui.add(
                        TextEdit::singleline(&mut line.text)
                            .id(id.with("edit"))
                            .font(FontId::monospace(14.0))
                            .desired_width(width - 40.0)
                            .lock_focus(true)
                            .hint_text(match kind {
                                CommandKind::Command => "command",
                                CommandKind::Search => "search",
                                CommandKind::Help => "help topic",
                            }),
                    );
                    if line.request_focus {
                        response.request_focus();
                        line.request_focus = false;
                    }

                    // History navigation. The text edit owns Up/Down for cursor movement when it
                    // has focus, so only use them at the first/last line (single-line field means
                    // always safe).
                    if response.has_focus() {
                        if ui.input(|input| input.key_pressed(Key::ArrowUp)) {
                            line.previous_history();
                        } else if ui.input(|input| input.key_pressed(Key::ArrowDown)) {
                            line.next_history();
                        }
                    }
                    // A single-line command field owns Enter. `has_focus` can be false while the
                    // platform text agent is composing (IME), so submit from the frame input
                    // instead of gating on the widget response.
                    if ui.input(|input| input.key_pressed(Key::Enter)) {
                        event = Some(CommandEvent::Submit(line.text.clone()));
                        open = false;
                    }

                    if response.lost_focus() && ui.input(|input| input.key_pressed(Key::Escape)) {
                        event = Some(CommandEvent::Cancel);
                        open = false;
                    }
                });
            });
        });

    if let Some(CommandEvent::Submit(text)) = &event {
        state.last_command_kind = Some(kind);
        let line = state.command.as_mut().expect("command line exists");
        if !text.is_empty() && line.history.last() != Some(text) {
            line.history.push(text.clone());
        }
    }
    if !open {
        state.command = None;
        state.mode = Mode::Normal;
    }
    event
}

/// Draw a scrollable help overlay from the keymap table.
pub fn show_help(ctx: &egui::Context, state: &mut VimState, theme: &Theme) {
    if !state.help {
        return;
    }
    let screen = ctx.content_rect();
    let width = (screen.width() * 0.75).clamp(420.0, 980.0);
    let height = (screen.height() * 0.75).clamp(320.0, 760.0);
    let rect = egui::Rect::from_center_size(screen.center(), vec2(width, height));
    egui::Area::new(egui::Id::unique("rw-vim-help"))
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .interactable(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(theme.ui_modal_background)
                .stroke(egui::Stroke::new(1.0, theme.ui_black_transparent))
                .inner_margin(egui::Margin::same(16))
                .show(ui, |ui| {
                    ui.set_min_size(rect.size() - vec2(32.0, 32.0));
                    ui.horizontal(|ui| {
                        ui.heading("RustWarp Vim");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Close (Esc)").clicked() {
                                state.help = false;
                                state.mode = Mode::Normal;
                            }
                        });
                    });
                    ui.separator();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for row in crate::hud::help_rows() {
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [220.0, 18.0],
                                    egui::Label::new(egui::RichText::new(row.keys).monospace()),
                                );
                                ui.label(row.description);
                            });
                        }
                        for (keys, description) in &state.extra_help {
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [220.0, 18.0],
                                    egui::Label::new(egui::RichText::new(keys).monospace()),
                                );
                                ui.label(description);
                            });
                        }
                    });
                });
        });
}
